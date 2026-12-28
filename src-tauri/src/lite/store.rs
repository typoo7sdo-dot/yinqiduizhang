use super::*;
use crate::{
    changes,
    engine::{err, Pages},
    project as fsx,
    workspace::output::{next_name, write_checked, Pending},
    Doc,
};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use std::{
    fs,
    path::{Path, PathBuf},
};

const INPUT: &str = "01_对账单原件";
use super::project::OUTPUT;

#[derive(Serialize)]
pub(crate) struct ReadResult {
    pub added: usize,
    pub source: String,
    pub message: String,
}
impl ReadResult {
    pub(super) fn skip(message: &str) -> Self {
        Self {
            added: 0,
            source: String::new(),
            message: message.into(),
        }
    }
}
#[derive(Serialize)]
pub(crate) struct Receipt {
    pub path: String,
    pub count: usize,
}

fn blocked(name: &str) -> bool {
    let n = norm(name);
    n.starts_with('.')
        || n.starts_with("~$")
        || n.contains("余额调节表")
        || n.contains("银行存款调节表")
        || n.contains("账户台账")
        || n.contains("账号台账")
        || n.starts_with("银企对账数据_")
        || n.starts_with("银企对账结果_")
        || n.starts_with("对账单提取_")
        || n.starts_with("对账单明细_")
        || n.starts_with("月度收件清单_")
        || matches!(
            n.as_str(),
            "03_账户台账"
                | "04_导出结果"
                | "05_历史版本"
                | "06_已移除文件"
                | "导出结果"
                | "项目备份"
                | "旧版资料归档"
                | "NODE_MODULES"
                | "TARGET"
                | "DIST"
        )
}

pub(crate) fn selected_files(roots: &[PathBuf], library: &Path) -> Res<Vec<PathBuf>> {
    let files: Vec<_> = inventory(roots, library)?
        .into_iter()
        .filter(|(_, why)| why.is_empty())
        .map(|(p, _)| p)
        .collect();
    if files.is_empty() && !roots.is_empty() && !roots.iter().all(|p| p.starts_with(library)) {
        return Err("没有可读取的对账单。请选择 PDF、XLSX、HTM 或 HTML 文件。".into());
    }
    Ok(files)
}

pub(crate) fn inventory(roots: &[PathBuf], library: &Path) -> Res<Vec<(PathBuf, String)>> {
    let mut files = vec![];
    let mut seen = HashSet::new();
    for root in roots {
        for item in walkdir::WalkDir::new(root)
            .sort_by_file_name()
            .follow_links(false)
            .follow_root_links(false)
            .into_iter()
            .filter_entry(|e| {
                let path = e.path();
                !e.file_type().is_symlink()
                    && !(e.file_type().is_dir() && {
                        let name = e.file_name().to_string_lossy();
                        blocked(&name)
                            && !name.contains("余额调节表")
                            && !name.contains("银行存款调节表")
                    })
                    && !(e.file_type().is_dir()
                        && (path == library
                            || path.join(".bankdesk").exists()
                            || matches!(e.file_name().to_str(), Some(INPUT | OUTPUT))))
            })
        {
            let e = item.map_err(|e| format!("无法扫描该目录，请检查读取权限。{e}"))?;
            if !e.file_type().is_file() {
                continue;
            }
            let name = e.file_name().to_string_lossy();
            let ext = e
                .path()
                .extension()
                .and_then(|v| v.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            let skip = if blocked(&name) {
                "已排除调节表、台账、历史结果或临时文件"
            } else if matches!(ext.as_str(), "pdf" | "xlsx" | "htm" | "html") {
                ""
            } else if ext == "zip" {
                "压缩包未展开，请仅导入解压后的原件"
            } else {
                "暂不支持该文件类型"
            };
            if seen.insert(e.path().to_owned()) {
                files.push((e.into_path(), skip.into()));
            }
        }
    }
    Ok(files)
}

pub(crate) struct Library {
    pub(super) project: LiteProject,
    pub(super) month: String,
}

pub(super) fn archived_copy(
    input: &Path,
    subdir: &Path,
    file: &str,
    bytes: &[u8],
) -> Res<(PathBuf, Option<Pending>)> {
    let mut dir = input.to_owned();
    for part in subdir.components() {
        let std::path::Component::Normal(s) = part else {
            return Err("原件相对目录无效".into());
        };
        dir = fsx::subdir(&dir, s.to_str().ok_or("原件目录编码无效")?)?;
    }
    let (stem, ext) = file.rsplit_once('.').ok_or("缺少原件扩展名")?;
    for n in 1..=10000 {
        let name = if n == 1 {
            file.to_owned()
        } else {
            format!("{stem}_V{n}.{ext}")
        };
        let target = fsx::resolve(&dir, &name)?;
        if !target.try_exists().map_err(err)? {
            let pending = write_checked(&target, bytes)?;
            return Ok((target, Some(pending)));
        }
        if target.is_file() && fs::read(&target).map_err(err)? == bytes {
            return Ok((target, None));
        }
    }
    Err("同名原件版本过多，请修改文件名".into())
}

impl Library {
    // Fingerprint the month's input tree before queuing OCR. Do not fill
    // "scan new" with success notices for files already in this project.
    pub fn scan(&self) -> Res<Vec<PathBuf>> {
        let input = self.input_folder()?;
        let paths = selected_files(std::slice::from_ref(&input), &self.project.root)?;
        let db = self.project.db()?;
        let mut check = db
            .prepare(
                "SELECT EXISTS(SELECT 1 FROM lite_source WHERE month=?1 AND source=?2 AND path=?3)
           OR EXISTS(SELECT 1 FROM lite_skipped WHERE month=?1 AND source=?2)",
            )
            .map_err(err)?;
        let mut pending = Vec::new();
        for path in paths {
            fsx::relative(&input, &path)?;
            let relative = fsx::relative(&self.project.root, &path)?;
            let digest = (|| -> std::io::Result<_> {
                let mut hash = blake3::Hasher::new();
                hash.update_reader(fs::File::open(&path)?)?;
                Ok(hash.finalize().to_hex().to_string())
            })();
            if let Ok(hash) = digest {
                if check
                    .query_row(params![self.month, hash, relative], |r| r.get::<_, bool>(0))
                    .map_err(err)?
                {
                    continue;
                }
            }
            pending.push(path);
        }
        Ok(pending)
    }

    pub fn input_folder(&self) -> Res<PathBuf> {
        Ok(project::month_dirs(&self.project.root, &self.month)?.0)
    }
    pub fn export_folder(&self) -> Res<PathBuf> {
        Ok(project::month_dirs(&self.project.root, &self.month)?.1)
    }
    pub(super) fn load(&self, db: &Connection, expected: Option<i64>) -> Res<(i64, Book)> {
        let (rev, shared, entries): (i64, String, String) = db
            .query_row(
                "SELECT rev,shared,CASE WHEN last='' THEN '[]' ELSE entries END
             FROM lite_project LEFT JOIN lite_month ON month=last WHERE last=?1",
                [&self.month],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(|_| "当前月份已切换或数据不可用，请重新打开项目")?;
        if expected.is_some_and(|v| v != rev) {
            return Err("数据已更新，请刷新后重试".into());
        }
        let mut book: Book = serde_json::from_str(&shared).map_err(err)?;
        book.entries = serde_json::from_str(&entries).map_err(err)?;
        book.month.clone_from(&self.month);
        Ok((rev, book))
    }
    pub(super) fn save(db: &Connection, rev: i64, book: &mut Book) -> Res<i64> {
        let entries = std::mem::take(&mut book.entries);
        let month = std::mem::take(&mut book.month);
        let shared = serde_json::to_string(book).map_err(err)?;
        book.entries = entries;
        book.month = month;
        if db
            .execute(
                "UPDATE lite_project SET rev=rev+1,shared=?1 WHERE rev=?2 AND last=?3",
                params![shared, rev, book.month],
            )
            .map_err(err)?
            != 1
            || !book.month.is_empty()
                && db
                    .execute(
                        "UPDATE lite_month SET entries=?1 WHERE month=?2",
                        params![
                            serde_json::to_string(&book.entries).map_err(err)?,
                            book.month
                        ],
                    )
                    .map_err(err)?
                    != 1
        {
            return Err("当前项目或月份已更新，请刷新".into());
        }
        Ok(rev + 1)
    }
    pub fn snapshot(&self) -> Res<Snapshot> {
        let db = self.project.db()?;
        let (rev, book) = self.load(&db, None)?;
        self.overview(&db, book, rev)
    }
    pub fn action(&self, rev: i64, op: Action) -> Res<Snapshot> {
        let mut db = self.project.db()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(err)?;
        let (_, mut book) = self.load(&tx, Some(rev))?;
        let mut pending = None;
        if self.month.is_empty()
            && !matches!(
                op.action.as_str(),
                "account" | "company" | "delete_account" | "forget" | "settings"
            )
        {
            return Err("请先选择月份".into());
        }
        let before = book.accounts.len();
        let is_review = matches!(op.action.as_str(), "review" | "append");
        let closing = book
            .accounts
            .iter()
            .filter(|a| op.action == "account" && op.closed && !a.closed && op.id == a.id)
            .map(|a| a.id.clone())
            .collect();
        let deleting = (op.action == "delete_account").then_some(op.id.as_str());
        if deleting.is_some_and(|id| book.rules.iter().any(|r| r.account_id == id)) {
            return Err("该账户有关联的格式记忆，请先核实或改为已销户".into());
        }
        book.protect_links(&tx, &closing, is_review, deleting)?;
        if is_review {
            let row = &book
                .entries
                .iter()
                .find(|e| e.raw.id == op.id)
                .ok_or("未找到该记录")?
                .raw;
            self.verify(&tx, row)?;
        }
        if op.action == "scope" {
            book.update_scope(op.ids)?;
        } else if op.action == "move" {
            pending = self.transfer(&tx, &mut book, &op.source, &op.month)?;
        } else {
            if matches!(op.action.as_str(), "clear" | "remove") {
                let only = if op.action == "remove" {
                    Some(&op.source)
                } else {
                    None
                };
                // Keep original copies but suppress unintentional re-import by scan.
                tx.execute(
                    "INSERT OR IGNORE INTO lite_skipped SELECT month,source FROM lite_source
                    WHERE month=?1 AND (?2 IS NULL OR source=?2)",
                    params![self.month, only],
                )
                .map_err(err)?;
                tx.execute(
                    "DELETE FROM lite_source WHERE month=?1 AND (?2 IS NULL OR source=?2)",
                    params![self.month, only],
                )
                .map_err(err)?;
            }
            let id = op.id.clone();
            let append = op.action == "append";
            book.apply(op)?;
            if is_review {
                let key = if append {
                    book.entries.last().unwrap().raw.id.clone()
                } else {
                    id
                };
                book.collect_accounts(&HashSet::from([key]));
            }
        }
        book.add_initial(before);
        let next = Self::save(&tx, rev, &mut book)?;
        let snapshot = self.overview(&tx, book, next)?;
        tx.commit().map_err(err)?;
        if let Some(f) = pending {
            f.finish()
        }
        Ok(snapshot)
    }

    fn transfer(
        &self,
        db: &Connection,
        book: &mut Book,
        source: &str,
        month: &str,
    ) -> Res<Option<Pending>> {
        crate::month_end(month)?;
        if month == self.month {
            return Err("请选择其他月份".into());
        }
        let data: String = db
            .query_row(
                "SELECT entries FROM lite_month WHERE month=?1",
                [month],
                |r| r.get(0),
            )
            .map_err(|_| "请先新建目标月份")?;
        let mut entries: Vec<Entry> = serde_json::from_str(&data).map_err(err)?;
        let raw = &book
            .entries
            .iter()
            .find(|e| e.raw.source == source)
            .ok_or("没有该原件")?
            .raw;
        let bytes = self.verify(db, raw)?;
        let old = self.archived(db, source)?;
        let parent = old
            .parent()
            .and_then(|p| p.strip_prefix(self.input_folder().ok()?).ok())
            .ok_or("原件目录无效")?;
        let (input, _) = project::month_dirs(&self.project.root, month)?;
        let (dest, pending) = archived_copy(&input, parent, &raw.file, &bytes)?;
        let name = dest
            .file_name()
            .and_then(|v| v.to_str())
            .ok_or("原件名称无效")?;
        let mut keep = Vec::new();
        for mut e in std::mem::take(&mut book.entries) {
            if e.raw.source == source {
                e.raw.file = name.into();
                if let Some(r) = &mut e.review {
                    r.file = name.into();
                    r.confirmed_month.clear();
                }
                entries.push(e)
            } else {
                keep.push(e)
            }
        }
        book.entries = keep;
        db.execute(
            "UPDATE lite_month SET entries=?1 WHERE month=?2",
            params![serde_json::to_string(&entries).map_err(err)?, month],
        )
        .map_err(err)?;
        db.execute(
            "INSERT OR IGNORE INTO lite_skipped VALUES(?1,?2)",
            params![self.month, source],
        )
        .map_err(err)?;
        db.execute(
            "DELETE FROM lite_skipped WHERE month=?1 AND source=?2",
            params![month, source],
        )
        .map_err(err)?;
        db.execute(
            "UPDATE lite_source SET month=?1,path=?2 WHERE source=?3",
            params![month, fsx::relative(&self.project.root, &dest)?, source],
        )
        .map_err(err)?;
        Ok(pending)
    }

    pub(super) fn archived(&self, db: &Connection, source: &str) -> Res<PathBuf> {
        let path: String = db
            .query_row(
                "SELECT path FROM lite_source WHERE month=?1 AND source=?2",
                params![self.month, source],
                |r| r.get(0),
            )
            .map_err(|_| "未找到当月原件索引")?;
        let dest = fsx::resolve(&self.project.root, &path)?;
        fsx::relative(&self.input_folder()?, &dest)?;
        Ok(dest)
    }
    fn verify(&self, db: &Connection, row: &Row) -> Res<Vec<u8>> {
        let path = self.archived(db, &row.source)?;
        let bytes = fs::read(&path)
            .map_err(|_| format!("缺少原件 {}，请恢复或移除后重新导入", row.file))?;
        if blake3::hash(&bytes).to_hex().as_str() != row.source {
            return Err(format!(
                "原件 {} 已变更，请核对并移除旧记录后重新导入",
                row.file
            ));
        }
        Ok(bytes)
    }
    pub fn original_name(&self, source: &str) -> Res<String> {
        let db = self.project.db()?;
        let file = self.archived(&db, source)?;
        Ok(file
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned())
    }

    /// Replace machine readings only. Materialise and validate all pages first;
    /// a failed parse or changed source never removes the previous result.
    pub fn reparse(
        &self,
        rev: i64,
        source: &str,
        extract: impl FnOnce(&Doc) -> Res<Pages>,
    ) -> Res<Snapshot> {
        let mut db = self.project.db()?;
        let (_, old) = self.load(&db, Some(rev))?;
        let prior: Vec<_> = old
            .entries
            .iter()
            .filter(|e| e.raw.source == source)
            .collect();
        if prior.is_empty() {
            return Err("原件已移除".into());
        }
        if prior
            .iter()
            .any(|e| e.excluded || e.review.is_some() || old.taught.contains_key(&e.raw.id))
        {
            return Err("此文件已有人工复核、补录或排除记录，已保留原结果".into());
        }
        self.verify(&db, &prior[0].raw)?;
        let doc = Doc {
            path: self.archived(&db, source)?.to_string_lossy().into_owned(),
            hash: source.to_owned(),
            kind: "bank".into(),
            selected: true,
            ..Default::default()
        };
        let pg = extract(&doc)?;
        let rows = infer::extract_month(&doc, &pg, &self.month)?;
        if rows.is_empty() {
            return Err("没有可用的新结果，已保留原记录".into());
        }
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(err)?;
        let (_, mut book) = self.load(&tx, Some(rev))?;
        self.verify(&tx, &prior[0].raw)?;
        book.protect_links(&tx, &HashSet::new(), true, None)?;
        // Remove only untouched provisional identities owned solely by this file.
        let mut prune = prior
            .iter()
            .filter_map(|e| book.provisional(&e.raw))
            .collect::<Vec<_>>();
        prune.sort();
        prune.dedup();
        for i in prune.into_iter().rev() {
            let acct = book.accounts.remove(i);
            book.auto_created.remove(&acct.id);
            for scope in book.scopes.values_mut() {
                scope.retain(|id| *id != acct.id)
            }
        }
        book.entries.retain(|e| e.raw.source != source);
        for e in prior.iter() {
            book.closed_links.remove(&e.raw.id);
        }
        let before = book.accounts.len();
        let mut ids = HashSet::new();
        for (j, mut r) in rows.into_iter().enumerate() {
            book.attach_templates(&mut r);
            r.id = format!("{source}:{j}");
            r.pages = pg.texts.len();
            r.source = source.into();
            r.file = prior[0].raw.file.clone();
            ids.insert(r.id.clone());
            book.entries.push(Entry {
                raw: r,
                ..Default::default()
            });
        }
        book.collect_accounts(&ids);
        book.add_initial(before);
        let next = Self::save(&tx, rev, &mut book)?;
        let view = self.overview(&tx, book, next)?;
        tx.commit().map_err(err)?;
        Ok(view)
    }

    pub fn preview(&self, source: &str, page: usize) -> Res<(Vec<u8>, bool)> {
        let db = self.project.db()?;
        let (_, book) = self.load(&db, None)?;
        let row = &book
            .entries
            .iter()
            .find(|e| e.raw.source == source)
            .ok_or("原件已移除")?
            .raw;
        if page == 0 || page > row.pages {
            return Err("无效的页码".into());
        }
        Ok((
            self.verify(&db, row)?,
            row.file.to_ascii_lowercase().ends_with(".xlsx"),
        ))
    }
    #[cfg(test)]
    pub fn read(&self, path: &Path, extract: impl FnOnce(&Doc) -> Res<Pages>) -> Res<ReadResult> {
        self.import(path, Path::new(""), false, extract)
    }

    #[cfg(test)]
    pub fn import(
        &self,
        path: &Path,
        subdir: &Path,
        scan: bool,
        extract: impl FnOnce(&Doc) -> Res<Pages>,
    ) -> Res<ReadResult> {
        self.import_checked(path, subdir, scan, extract, || Ok(()))
    }

    pub(super) fn import_checked(
        &self,
        path: &Path,
        subdir: &Path,
        scan: bool,
        extract: impl FnOnce(&Doc) -> Res<Pages>,
        before_write: impl FnOnce() -> Res<()>,
    ) -> Res<ReadResult> {
        let file = path
            .file_name()
            .and_then(|v| v.to_str())
            .ok_or("文件名编码无效")?;
        fsx::component(file)?;
        if blocked(file) {
            return Ok(ReadResult::skip("跳过非对账单文件"));
        }
        let input = self.input_folder()?;
        let in_place = path.starts_with(&input);
        if in_place {
            fsx::relative(&input, path)?;
        } else if scan || path.starts_with(&self.project.root) {
            return Err("仅允许读取当月的银行对账单目录或外部原件".into());
        }
        let html = is_html(file);
        if !html {
            if let Err(e) = changes::check_type(path) {
                if e.contains("E-SafeNet") {
                    return Ok(ReadResult::skip(
                        "待解密重测 · 文件受 E-SafeNet 保护，请导入有权读取的副本",
                    ));
                }
                if file.to_ascii_lowercase().ends_with(".xlsx") && e.contains("原件加密") {
                    use std::io::Read;
                    let mut signature = [0u8; 8];
                    if fs::File::open(path)
                        .and_then(|mut f| f.read_exact(&mut signature))
                        .is_ok()
                    {
                        if signature.starts_with(&[0x62, 0x14, 0x23, 0x65]) {
                            return Ok(ReadResult::skip(
                                "待解密重测 · 疑似受保护的工作簿，请核实并重新导入可读取的副本",
                            ));
                        }
                        if signature == [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1] {
                            return Ok(ReadResult::skip(
                                "待核实 · 疑似加密或旧版 Excel，请确认格式并重新导入可读取的 XLSX",
                            ));
                        }
                    }
                }
                return Err(e);
            }
        } else if path.metadata().map_err(err)?.len() > 16 * 1024 * 1024 {
            return Err("单个网页文件超过 16 MB，请分拆后重试".into());
        }
        let bytes = fs::read(path).map_err(err)?;
        let hash = blake3::hash(&bytes).to_hex().to_string();
        let mut db = self.project.db()?;
        let (rev, _) = self.load(&db, None)?;
        if scan
            && db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM lite_skipped WHERE month=?1 AND source=?2)",
                    params![self.month, hash],
                    |r| r.get::<_, bool>(0),
                )
                .map_err(err)?
        {
            return Ok(ReadResult::skip("已移除或转至其他月份，跳过留存原件"));
        }
        if in_place {
            let rel = fsx::relative(&self.project.root, path)?;
            let changed: bool = db
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM lite_source WHERE path=?1 AND source<>?2)",
                    params![rel, hash],
                    |r| r.get(0),
                )
                .map_err(err)?;
            if changed {
                return Err("原件已被覆盖，请核对并移除旧记录后重新扫描".into());
            }
        }
        if let Some(month) = db
            .query_row(
                "SELECT month FROM lite_source WHERE source=?1",
                [&hash],
                |r| r.get::<_, String>(0),
            )
            .optional()
            .map_err(err)?
        {
            if month == self.month {
                let archived = self.archived(&db, &hash)?;
                if !fs::read(&archived).is_ok_and(|b| b == bytes) {
                    if !archived.exists() && in_place {
                        before_write()?;
                        db.execute(
                            "UPDATE lite_source SET path=?1 WHERE source=?2",
                            params![fsx::relative(&self.project.root, path)?, hash],
                        )
                        .map_err(err)?;
                        return Ok(ReadResult::skip("已按指纹重新关联移动后的原件"));
                    }
                    return Err("留存原件缺失或指纹不一致，请恢复原件或移除后重新导入".into());
                }
                return Ok(ReadResult::skip("相同内容已在本月"));
            }
            return Ok(ReadResult::skip(&format!(
                "已收录在 {month}，如需调整请使用转到其他月份"
            )));
        }
        let doc = Doc {
            path: path.to_str().ok_or("文件路径编码无效")?.into(),
            hash: hash.clone(),
            kind: "bank".into(),
            selected: true,
            ..Default::default()
        };
        let pages = match extract(&doc) {
            Err(msg) if msg.starts_with("待解密重测") => return Ok(ReadResult::skip(&msg)),
            result => result?,
        };
        let rows = infer::extract_month(&doc, &pages, &self.month)?;
        if rows.is_empty() {
            return Ok(ReadResult::skip("内容不属于银行对账单"));
        }
        let added = rows.len();
        before_write()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(err)?;
        let (_, mut book) = self.load(&tx, Some(rev))?;
        let (dest, pending) = if in_place {
            if fs::read(path).map_err(err)? != bytes {
                return Err("识别期间原件已发生变化，请重试".into());
            }
            (path.to_owned(), None)
        } else {
            archived_copy(&input, subdir, file, &bytes)?
        };
        let display = dest
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("原件名称无效")?;
        tx.execute(
            "INSERT INTO lite_source VALUES(?1,?2,?3)",
            params![hash, self.month, fsx::relative(&self.project.root, &dest)?],
        )
        .map_err(err)?;
        tx.execute(
            "DELETE FROM lite_skipped WHERE month=?1 AND source=?2",
            params![self.month, hash],
        )
        .map_err(err)?;
        let mut new_ids = HashSet::new();
        for (index, mut row) in rows.into_iter().enumerate() {
            row.pages = pages.texts.len();
            if row.page == 0 || row.page > row.end_page || row.end_page > row.pages {
                return Err("无法核实原件页码范围".into());
            }
            book.attach_templates(&mut row);
            row.id = format!("{hash}:{index}");
            new_ids.insert(row.id.clone());
            row.file = display.into();
            row.source = hash.clone();
            book.entries.push(Entry {
                raw: row,
                ..Default::default()
            })
        }
        let before = book.accounts.len();
        book.collect_accounts(&new_ids);
        book.add_initial(before);
        Self::save(&tx, rev, &mut book)?;
        tx.commit().map_err(err)?;
        if let Some(f) = pending {
            f.finish()
        }
        Ok(ReadResult {
            added,
            source: hash,
            message: String::new(),
        })
    }
    pub fn export(&self, rev: i64, partial: bool) -> Res<Receipt> {
        self.export_statements(rev, partial, false)
    }
    pub(super) fn export_statements(&self, rev: i64, partial: bool, details: bool) -> Res<Receipt> {
        if self.month.is_empty() {
            return Err("请先选择月份".into());
        }
        let mut db = self.project.db()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(err)?;
        let (_, book) = self.load(&tx, Some(rev))?;
        let view = book.view(String::new(), rev);
        let mut rows: Vec<_> = view
            .rows
            .iter()
            .filter(|r| matches!(r.status.as_str(), "auto" | "confirmed") && r.conflict.is_empty())
            .collect();
        let mut checked = HashMap::new();
        for r in &rows {
            if let Err(reason) = checked
                .entry(&r.source)
                .or_insert_with(|| self.verify_digest(&tx, r))
            {
                if !partial {
                    return Err(reason.clone());
                }
            }
        }
        rows.retain(|r| checked[&r.source].is_ok());
        let skipped = rows.len() != view.rows.iter().filter(|r| r.status != "history").count();
        if !partial && skipped {
            return Err("本月仍有待复核或已排除的记录，请确认只导出可用记录".into());
        }
        let bytes = if details {
            register_excel::details(&rows, &view.accounts)?
        } else {
            output::workbook(&rows)?
        };
        let dir = self.export_folder()?;
        let name = format!(
            "{}_{}年{}月{}.xlsx",
            if details {
                "对账单明细"
            } else {
                "对账单提取"
            },
            &self.month[..4],
            &self.month[5..],
            if skipped { "_部分导出" } else { "" }
        );
        let path = next_name(&dir, &name)?;
        let file = write_checked(&path, &bytes)?;
        tx.commit().map_err(err)?;
        file.finish();
        Ok(Receipt {
            path: path.display().to_string(),
            count: rows.len(),
        })
    }
}
