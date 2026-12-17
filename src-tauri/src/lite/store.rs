use super::*;
use crate::{
    changes,
    engine::{err, Pages},
    project,
    workspace::output::{next_name, write_checked},
    Doc,
};
use rusqlite::{params, Connection, TransactionBehavior};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

const INPUT: &str = "01_对账单原件";
const OUTPUT: &str = "02_导出结果";
const DATABASE: &str = "对账单数据.sqlite";

#[derive(Serialize)]
pub(crate) struct ReadResult {
    pub added: usize,
    pub message: String,
}
impl ReadResult {
    fn skip(message: &str) -> Self {
        Self {
            added: 0,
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
        || matches!(
            n.as_str(),
            "03_账户台账"
                | "04_导出结果"
                | "05_历史版本"
                | "06_已移除文件"
                | "导出结果"
                | "项目备份"
                | "NODE_MODULES"
                | "TARGET"
                | "DIST"
        )
}

pub(crate) fn selected_files(roots: &[PathBuf], library: &Path) -> Res<Vec<PathBuf>> {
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
                    && !blocked(&e.file_name().to_string_lossy())
                    && !(e.file_type().is_dir()
                        && (path.join(DATABASE).is_file()
                            || path == library
                            || matches!(e.file_name().to_str(), Some(INPUT | OUTPUT))))
            })
        {
            let e = item.map_err(|e| format!("无法扫描该目录，请检查读取权限。{e}"))?;
            if !e.file_type().is_file() {
                continue;
            }
            if !matches!(
                e.path()
                    .extension()
                    .and_then(|v| v.to_str())
                    .unwrap_or_default()
                    .to_ascii_lowercase()
                    .as_str(),
                "pdf" | "xlsx"
            ) {
                continue;
            }
            if seen.insert(e.path().to_owned()) {
                files.push(e.into_path())
            }
        }
    }
    if files.is_empty() && !roots.is_empty() {
        return Err("没有可读取的对账单。请选择 PDF、XLSX 或包含它们的文件夹。".into());
    }
    Ok(files)
}

pub(crate) struct Library {
    pub root: PathBuf,
}
impl Library {
    pub fn new(root: PathBuf) -> Res<Self> {
        fs::create_dir_all(&root).map_err(|e| format!("无法创建对账单数据目录。{e}"))?;
        project::subdir(&root, INPUT)?;
        project::subdir(&root, OUTPUT)?;
        Ok(Self { root })
    }
    fn db(&self) -> Res<Connection> {
        let db = Connection::open(project::resolve(&self.root, DATABASE)?).map_err(err)?;
        db.busy_timeout(Duration::from_secs(5)).map_err(err)?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS lite_book(
            id INTEGER PRIMARY KEY CHECK(id=1), rev INTEGER NOT NULL, data TEXT NOT NULL);
            INSERT OR IGNORE INTO lite_book VALUES(1,0,'{}');",
        )
        .map_err(err)?;
        Ok(db)
    }
    fn load(db: &Connection, expected: Option<i64>) -> Res<(i64, Book)> {
        let (rev, data): (i64, String) = db
            .query_row("SELECT rev,data FROM lite_book WHERE id=1", [], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })
            .map_err(err)?;
        if expected.is_some_and(|v| v != rev) {
            return Err("数据已更新，请刷新后重试".into());
        }
        Ok((rev, serde_json::from_str(&data).map_err(err)?))
    }
    fn save(db: &Connection, rev: i64, book: &Book) -> Res<i64> {
        if db
            .execute(
                "UPDATE lite_book SET rev=rev+1, data=? WHERE id=1 AND rev=?",
                params![serde_json::to_string(book).map_err(err)?, rev],
            )
            .map_err(err)?
            != 1
        {
            return Err("本批记录已更新，请刷新".into());
        }
        Ok(rev + 1)
    }
    pub fn snapshot(&self) -> Res<Snapshot> {
        let (rev, book) = Self::load(&self.db()?, None)?;
        Ok(book.view(self.root.display().to_string(), rev))
    }
    pub fn action(&self, rev: i64, op: Action) -> Res<Snapshot> {
        let mut db = self.db()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(err)?;
        let (_, mut book) = Self::load(&tx, Some(rev))?;
        if matches!(op.action.as_str(), "review" | "append") {
            let raw = &book
                .entries
                .iter()
                .find(|e| e.raw.id == op.id)
                .ok_or("未找到该记录")?
                .raw;
            self.verify(raw)?;
        }
        book.apply(op)?;
        let next = Self::save(&tx, rev, &book)?;
        tx.commit().map_err(err)?;
        Ok(book.view(self.root.display().to_string(), next))
    }

    // Store original names under content-addressed subdirectories. A file
    // replaced externally must never silently change a saved preview.
    fn archived(&self, source: &str, file: &str) -> Res<PathBuf> {
        if source.len() != 64 || !source.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("无效的来源标识".into());
        }
        project::component(file)?;
        project::resolve(&self.root, &format!("{INPUT}/{}/{file}", &source[..20]))
    }
    fn verify(&self, row: &Row) -> Res<Vec<u8>> {
        let path = self.archived(&row.source, &row.file)?;
        let b = fs::read(&path)
            .map_err(|_| format!("缺少原件 {}，请恢复后重试或移除再导入", row.file))?;
        if blake3::hash(&b).to_hex().as_str() != row.source {
            return Err(format!("原件 {} 已变更，请核对并重新导入", row.file));
        }
        Ok(b)
    }
    pub fn preview(&self, source: &str, page: usize) -> Res<(Vec<u8>, bool)> {
        let (_, book) = Self::load(&self.db()?, None)?;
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
            self.verify(row)?,
            row.file.to_ascii_lowercase().ends_with(".xlsx"),
        ))
    }
    pub fn read(&self, path: &Path, extract: impl FnOnce(&Doc) -> Res<Pages>) -> Res<ReadResult> {
        let file = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("文件名编码无效")?;
        project::component(file)?;
        if blocked(file) {
            return Ok(ReadResult::skip("跳过非对账单文件"));
        }
        changes::check_type(path)?;
        let bytes = fs::read(path).map_err(err)?;
        let hash = blake3::hash(&bytes).to_hex().to_string();
        let mut db = self.db()?;
        let (rev, book) = Self::load(&db, None)?;
        if book.entries.iter().any(|e| e.raw.source == hash) {
            return Ok(ReadResult::skip("相同内容已在本批次中"));
        }
        drop(book);
        let doc = Doc {
            path: path.to_str().ok_or("文件路径编码无效")?.into(),
            hash: hash.clone(),
            kind: "bank".into(),
            selected: true,
            ..Default::default()
        };
        let pages = extract(&doc)?;
        let rows = infer::extract(&doc, &pages)?;
        if rows.is_empty() {
            return Ok(ReadResult::skip("内容不属于银行对账单"));
        }
        let added = rows.len();
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(err)?;
        let (_, mut book) = Self::load(&tx, Some(rev))?;
        let dir = project::subdir(&self.root, INPUT)?;
        project::subdir(&dir, &hash[..20])?;
        let dest = self.archived(&hash, file)?;
        let pending = if dest.try_exists().map_err(err)? {
            if fs::read(&dest).map_err(err)? != bytes {
                return Err("同名留存原件内容已变更，请先核实原件目录".into());
            }
            None
        } else {
            Some(write_checked(&dest, &bytes)?)
        };
        for (index, mut row) in rows.into_iter().enumerate() {
            row.pages = pages.texts.len();
            if row.page == 0 || row.page > row.end_page || row.end_page > row.pages {
                return Err("无法核实原件页码范围".into());
            }
            row.id = format!("{hash}:{index}");
            row.file = file.to_owned();
            row.source = hash.clone();
            book.entries.push(Entry {
                raw: row,
                ..Default::default()
            })
        }
        Self::save(&tx, rev, &book)?;
        tx.commit().map_err(err)?;
        if let Some(f) = pending {
            f.finish()
        }
        Ok(ReadResult {
            added,
            message: String::new(),
        })
    }
    pub fn export(&self, rev: i64, partial: bool) -> Res<Receipt> {
        let mut db = self.db()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(err)?;
        let (_, book) = Self::load(&tx, Some(rev))?;
        let view = book.view(String::new(), rev);
        let rows: Vec<_> = view
            .rows
            .iter()
            .filter(|r| matches!(r.status.as_str(), "auto" | "confirmed") && r.conflict.is_empty())
            .collect();
        let skipped = rows.len() != view.rows.len();
        if !partial && skipped {
            return Err("本批仍有待复核或已排除的记录，请确认只导出可用记录".into());
        }
        let mut seen = HashSet::new();
        for r in &rows {
            if seen.insert(&r.source) {
                self.verify(r)?;
            }
        }
        let bytes = output::workbook(&rows)?;
        let dir = project::subdir(&self.root, OUTPUT)?;
        let name = format!(
            "对账单提取_{}{}.xlsx",
            chrono::Local::now().format("%Y%m%d"),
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
    pub fn export_folder(&self) -> Res<PathBuf> {
        project::subdir(&self.root, OUTPUT)
    }
}
