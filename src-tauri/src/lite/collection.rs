//! Monthly checklists are snapshots of account IDs. Receipt is always derived
//! from statements, never kept as a flag that can survive a move or exclusion.
use super::*;
use crate::{
    engine::err,
    project as fsx,
    workspace::output::{next_name, write_checked},
};
use register_excel::ImportLine;
use rusqlite::{Connection, TransactionBehavior};
use std::{
    fs,
    path::{Path, PathBuf},
};
use store::Receipt;

const LEDGER: &str = "账户台账";
const TEMPLATE: &str = "账户台账模板.xlsx";

pub(super) fn register_dirs(root: &Path) -> Res<PathBuf> {
    let dir = fsx::subdir(root, LEDGER)?;
    fsx::subdir(&dir, "导入原表")?;
    fsx::subdir(&dir, "导出台账")?;
    let path = fsx::resolve(&dir, TEMPLATE)?;
    if !path.try_exists().map_err(err)? {
        write_checked(&path, &register_excel::template()?)?.finish();
    }
    Ok(dir)
}

#[derive(Default, Serialize)]
pub struct Collection {
    pub month_end: String,
    pub account_id: String,
    pub expected: bool,
    pub received: bool,
    pub pending: bool,
    pub reason: String,
}

impl Collection {
    fn issue(&mut self, msg: &str) {
        self.pending = true;
        if !msg.is_empty() && !self.reason.contains(msg) {
            if !self.reason.is_empty() {
                self.reason.push_str("；");
            }
            self.reason.push_str(msg);
        }
    }
}

impl Book {
    pub(super) fn ensure_scope(&mut self, month: &str) {
        if self.scopes.contains_key(month) {
            return;
        }
        let prior = self
            .scopes
            .keys()
            .filter(|m| m.as_str() < month)
            .max()
            .map(|m| &self.scopes[m]);
        if prior.is_none() {
            self.initial_scopes.insert(month.to_owned());
        }
        let ids = self
            .accounts
            .iter()
            .filter(|a| !a.closed && prior.is_none_or(|list| list.contains(&a.id)))
            .map(|a| a.id.clone())
            .collect();
        self.scopes.insert(month.to_owned(), ids);
    }

    pub(super) fn update_scope(&mut self, ids: Vec<String>) -> Res<()> {
        if self.month.is_empty() {
            return Err("请先选择月份".into());
        }
        let current: HashSet<_> = self.accounts.iter().map(|a| &a.id).collect();
        if ids.iter().any(|v| !current.contains(v))
            || ids.iter().collect::<HashSet<_>>().len() != ids.len()
        {
            return Err("选中的账户已变化或重复，请刷新后重试".into());
        }
        self.initial_scopes.remove(&self.month);
        self.scopes.insert(self.month.clone(), ids);
        Ok(())
    }

    // Only the active, never-confirmed initial list grows automatically. A
    // deliberately empty checklist must survive both reopening and inheritance.
    pub(super) fn add_initial(&mut self, prior: usize) {
        if self.initial_scopes.contains(&self.month) {
            let scope = self.scopes.entry(self.month.clone()).or_default();
            for a in self.accounts.iter().skip(prior).filter(|a| !a.closed) {
                if !scope.contains(&a.id) {
                    scope.push(a.id.clone());
                }
            }
        }
    }

    fn other_months(&self, db: &Connection, mut visit: impl FnMut(Book) -> Res<()>) -> Res<()> {
        let mut q=db.prepare("SELECT month,entries FROM lite_month WHERE month<>?1 AND entries<>'[]' ORDER BY month DESC").map_err(err)?;
        let mut it = q.query([&self.month]).map_err(err)?;
        while let Some(row) = it.next().map_err(err)? {
            let month: String = row.get(0).map_err(err)?;
            crate::month_end(&month)?;
            let entries: String = row.get(1).map_err(err)?;
            let b = Book {
                month,
                entries: serde_json::from_str(&entries).map_err(err)?,
                accounts: self.accounts.clone(),
                rules: self.rules.clone(),
                closed_links: self.closed_links.clone(),
                allow_missing_bank: self.allow_missing_bank,
                ..Default::default()
            };
            visit(b)?;
        }
        Ok(())
    }

    pub(super) fn protect_links(
        &mut self,
        db: &Connection,
        closing: &HashSet<String>,
        review: bool,
        delete: Option<&str>,
    ) -> Res<()> {
        if closing.is_empty() && !review && delete.is_none() {
            return Ok(());
        }
        let mut used = HashSet::new();
        let mut links = Vec::new();
        let mut inspect = |s: Snapshot, other: bool| -> Res<()> {
            for row in s.rows {
                if row.matched.is_empty() {
                    continue;
                }
                if delete == Some(row.matched.as_str()) {
                    return Err("该账户已关联对账单。请标记为已销户，历史记录会保留。".into());
                }
                if closing.contains(&row.matched) && row.account_issue.is_empty() {
                    links.push((row.id, row.matched.clone()));
                }
                if other && review {
                    used.insert(row.matched);
                }
            }
            Ok(())
        };
        self.other_months(db, |b| inspect(b.view(String::new(), 0), true))?;
        if !closing.is_empty() || delete.is_some() {
            inspect(self.clone().view(String::new(), 0), false)?;
        }
        self.used_elsewhere = used;
        self.closed_links.extend(links);
        Ok(())
    }
}

fn valid_period(row: &Row, month: &str) -> bool {
    date(&row.date).is_ok() && (!outside_month(&row.date, month) || row.confirmed_month == month)
}

impl Library {
    pub(super) fn overview(&self, db: &Connection, book: Book, rev: i64) -> Res<Snapshot> {
        let expected: HashSet<_> = book
            .scopes
            .get(&book.month)
            .into_iter()
            .flatten()
            .cloned()
            .collect();
        let mut receipts = Vec::new();
        // Folder labels are display hints only. Do not use them as evidence
        // for identity, company, remembered rules or exported ownership.
        let hints = {
            let mut q = db
                .prepare("SELECT source,path FROM lite_source")
                .map_err(err)?;
            let rows = q
                .query_map([], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
                .map_err(err)?;
            let mut by_source = HashMap::new();
            for item in rows {
                let (id, path) = item.map_err(err)?;
                if let Some(name) = Path::new(&path)
                    .parent()
                    .and_then(|p| p.file_name())
                    .and_then(|n| n.to_str())
                    .filter(|n| *n != fsx::BANK)
                {
                    by_source.insert(id, name.to_owned());
                }
            }
            by_source
        };
        let mut suggestions = HashMap::<usize, HashSet<String>>::new();
        let mut positions = HashMap::new();
        let mut accounts = book.accounts.clone();
        for (index, a) in accounts.iter_mut().enumerate() {
            a.last_month.clear();
            a.folder_hint.clear();
            a.used = false;
            positions.insert(a.id.clone(), index);
            if !self.month.is_empty() {
                receipts.push(Collection {
                    account_id: a.id.clone(),
                    expected: expected.contains(&a.id),
                    ..Default::default()
                });
            }
        }
        let mut pending = vec![];
        let mut gather = |s: &mut Snapshot, active: bool| -> Res<()> {
            let lib = Library {
                project: self.project.clone(),
                month: s.month.clone(),
            };
            let mut checks = HashMap::new();
            for r in &mut s.rows {
                let index = positions.get(&r.matched).copied();
                if let Some(i) = index {
                    accounts[i].used = true;
                }
                if matches!(r.status.as_str(), "excluded" | "history") {
                    continue;
                }
                if let Some(hint) = hints.get(&r.source) {
                    r.folder_hint.clone_from(hint);
                    if let Some(i) = index.filter(|_| r.account_issue.is_empty()) {
                        suggestions.entry(i).or_default().insert(hint.clone());
                    }
                }
                if active {
                    if let Err(msg) = checks
                        .entry(r.source.clone())
                        .or_insert_with(|| lib.verify_digest(db, r))
                    {
                        r.issues.push(msg.clone());
                        r.status = "pending".into();
                    }
                }
                if !r.account_issue.is_empty() {
                    let mut p = r.clone();
                    p.period = s.month.clone();
                    pending.push(p);
                }
                let Some(i) = index else {
                    if active && !r.account_issue.is_empty() {
                        for id in &r.suggested {
                            if let Some(&i) = positions.get(id) {
                                receipts[i].issue(&r.account_issue);
                            }
                        }
                    }
                    continue;
                };
                let a = &mut accounts[i];
                if !r.account_issue.is_empty() {
                    if active {
                        receipts[i].issue(&r.account_issue);
                    }
                    continue;
                }
                if a.first_month.is_empty() || a.first_month > s.month {
                    a.first_month.clone_from(&s.month);
                }
                if !valid_period(r, &s.month) {
                    if active {
                        receipts[i].issue("对账单日期缺失或尚未确认归月");
                    }
                    continue;
                }
                // Descending traversal lets earlier months skip file reads once a
                // later, verified receipt for the same account is known.
                if !active && a.last_month >= s.month {
                    continue;
                }
                let result = checks
                    .entry(r.source.clone())
                    .or_insert_with(|| lib.verify_digest(db, r));
                if let Err(msg) = result {
                    if active {
                        receipts[i].issue(msg);
                    }
                    continue;
                }
                if s.month > a.last_month {
                    a.last_month.clone_from(&s.month);
                }
                if active {
                    let item = &mut receipts[i];
                    item.received = true;
                    if item.month_end.is_empty() || r.status == "pending" || !r.conflict.is_empty()
                    {
                        item.month_end.clone_from(&r.month_end);
                    }
                    if !r.conflict.is_empty() {
                        item.issue(&r.conflict);
                    }
                    if r.status == "pending" {
                        item.issue(&r.issues.join("、"));
                    }
                }
            }
            Ok(())
        };
        let mut shared = book;
        let entries = std::mem::take(&mut shared.entries);
        let mut s = Book {
            entries,
            ..shared.clone()
        }
        .view(self.project.root.display().to_string(), rev);
        gather(&mut s, true)?;
        shared.other_months(db, |b| gather(&mut b.view(String::new(), rev), false))?;
        for (index, names) in suggestions {
            if names.len() == 1 && accounts[index].company.is_empty() {
                accounts[index].folder_hint = names.into_iter().next().unwrap_or_default();
            }
        }
        for r in &s.rules {
            if let Some(&i) = positions.get(&r.account_id) {
                accounts[i].used = true;
            }
        }
        s.pending = pending;
        s.receipts = receipts;
        s.accounts = accounts;
        Ok(s)
    }

    pub(super) fn verify_digest(&self, db: &Connection, row: &Row) -> Res<()> {
        for source in &row.contributors {
            self.verify_digest(
                db,
                &Row {
                    source: source.clone(),
                    file: "历史日结单".into(),
                    ..Default::default()
                },
            )
            .map_err(|_| "日结单链中的原件缺失或已变更，请核对历史日结".to_string())?;
        }
        let path = self.archived(db, &row.source)?;
        let mut hasher = blake3::Hasher::new();
        fs::File::open(path)
            .and_then(|f| hasher.update_reader(f))
            .map_err(|_| format!("原件缺失或无法读取，请核实 {}", row.file))?;
        if hasher.finalize().to_hex().as_str() != row.source {
            return Err(format!("原件已变更，请核实 {}", row.file));
        }
        Ok(())
    }
}

// The renderer only receives a token and display data. Never accept merged
// account values, filesystem paths or import classifications back from it.
#[derive(Serialize)]
pub(crate) struct RegisterPreview {
    pub token: String,
    pub file: String,
    pub lines: Vec<ImportLine>,
    #[serde(skip)]
    rev: i64,
    #[serde(skip)]
    month: String,
    #[serde(skip)]
    source: Option<(PathBuf, blake3::Hash)>,
    #[serde(skip)]
    evidence: Vec<(String, Row)>,
    #[serde(skip)]
    origin: HashMap<usize, String>,
}

fn excel_bytes(path: &Path) -> Res<Vec<u8>> {
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("xlsx"))
    {
        return Err("请选择 .xlsx 账户台账".into());
    }
    let meta = fs::symlink_metadata(path).map_err(err)?;
    if !meta.is_file() || meta.len() > 32 * 1024 * 1024 {
        return Err("请选择不超过 32 MB 的台账工作簿".into());
    }
    fs::read(path).map_err(err)
}

impl Library {
    pub fn register_preview(&self, rev: i64, path: Option<&Path>) -> Res<RegisterPreview> {
        let db = self.project.db()?;
        let (_, mut book) = self.load(&db, Some(rev))?;
        let mut result = RegisterPreview {
            token: format!(
                "{}-{rev}",
                chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
            ),
            file: "历史对账单".into(),
            lines: vec![],
            rev,
            month: self.month.clone(),
            source: None,
            evidence: vec![],
            origin: HashMap::new(),
        };
        if let Some(path) = path {
            let bytes = excel_bytes(path)?;
            result.file = path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or("原表文件名无效")?
                .to_string();
            fsx::component(&result.file)?;
            result.source = Some((path.to_owned(), blake3::hash(&bytes)));
            result.lines = register_excel::preview(&bytes, &book.accounts)?;
            return Ok(result);
        }

        // A dry run uses verified, archived rows (including human corrections).
        // Neither OCR nor historical statement reviews are rewritten here.
        let mut months = Vec::new();
        book.other_months(&db, |b| {
            months.push((b.month, b.entries));
            Ok(())
        })?;
        months.push((self.month.clone(), std::mem::take(&mut book.entries)));
        months.sort_by(|a, b| a.0.cmp(&b.0));
        let original = book.accounts.clone();
        for (month, entries) in months {
            let lib = Library {
                project: self.project.clone(),
                month: month.clone(),
            };
            book.month = month;
            let mut checks = HashMap::new();
            book.entries = entries
                .into_iter()
                .filter(|e| {
                    !e.excluded
                        && *checks.entry(e.raw.source.clone()).or_insert_with(|| {
                            if lib.verify_digest(&db, &e.raw).is_ok() {
                                result.evidence.push((book.month.clone(), e.raw.clone()));
                                true
                            } else {
                                false
                            }
                        })
                })
                .collect();
            let ids = book.entries.iter().map(|e| e.raw.id.clone()).collect();
            book.collect_accounts(&ids);
        }
        for mut account in book.accounts {
            let current = original.iter().find(|a| a.id == account.id).cloned();
            if current.as_ref() == Some(&account) {
                continue;
            }
            let line = result.lines.len() + 1;
            let kind = if current.is_none() {
                if let Some(row_id) = book.auto_created.get(&account.id) {
                    result.origin.insert(line, row_id.clone());
                }
                account.id.clear();
                "new"
            } else {
                "fill"
            };
            result.lines.push(ImportLine {
                line,
                kind: kind.into(),
                reason: format!("历史对账单 {}", account.first_month),
                account,
                current,
            });
        }
        Ok(result)
    }

    pub fn register_commit(&self, rev: i64, p: &RegisterPreview, lines: &[usize]) -> Res<Snapshot> {
        if p.rev != rev || p.month != self.month {
            return Err("预览已过期，请重新预览".into());
        }
        let wanted: HashSet<_> = lines.iter().copied().collect();
        let selected: Vec<_> = p
            .lines
            .iter()
            .filter(|r| wanted.contains(&r.line))
            .collect();
        if selected.is_empty()
            || selected.len() != lines.len()
            || selected.iter().any(|v| {
                !matches!(v.kind.as_str(), "new" | "fill" | "conflict")
                    || (v.kind != "new" && v.current.is_none())
            })
        {
            return Err("请勾选可导入的有效行，冲突行需要逐项确认".into());
        }
        let mut db = self.project.db()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(err)?;
        let (_, mut book) = self.load(&tx, Some(rev))?;
        let mut pending = None;
        if let Some((path, hash)) = &p.source {
            let bytes = excel_bytes(path)?;
            if blake3::hash(&bytes) != *hash {
                return Err("原表已变更，请重新预览后再导入".into());
            }
            let dir = fsx::subdir(&register_dirs(&self.project.root)?, "导入原表")?;
            pending = store::archived_copy(&dir, Path::new(""), &p.file, &bytes)?.1;
        } else {
            for (month, r) in &p.evidence {
                Library {
                    project: self.project.clone(),
                    month: month.clone(),
                }
                .verify_digest(&tx, r)?;
            }
        }
        let closing = selected
            .iter()
            .filter(|v| v.account.closed && v.current.as_ref().is_some_and(|a| !a.closed))
            .map(|v| v.account.id.clone())
            .collect();
        book.protect_links(&tx, &closing, false, None)?;
        let before = book.accounts.len();
        for v in selected {
            book.edit_account(v.account.clone())?;
            if let (Some(raw), Some(a)) = (p.origin.get(&v.line), book.accounts.last()) {
                book.auto_created.insert(a.id.clone(), raw.clone());
            }
        }
        book.add_initial(before);
        let next = Self::save(&tx, rev, &mut book)?;
        let view = self.overview(&tx, book, next)?;
        tx.commit().map_err(err)?;
        if let Some(file) = pending {
            file.finish();
        }
        Ok(view)
    }

    pub fn report(&self, rev: i64, partial: bool, kind: &str) -> Res<Receipt> {
        match kind {
            "standard" => return self.export(rev, partial),
            "details" => return self.export_statements(rev, partial, true),
            "checklist" if self.month.is_empty() => return Err("请先选择月份".into()),
            "ledger" | "template" | "checklist" => (),
            _ => return Err("导出类型无效".into()),
        }
        let db = self.project.db()?;
        let (_, book) = self.load(&db, Some(rev))?;
        let (path, bytes, count) = if kind == "template" {
            let dir = register_dirs(&self.project.root)?;
            (next_name(&dir, TEMPLATE)?, register_excel::template()?, 0)
        } else {
            let s = self.overview(&db, book, rev)?;
            if kind == "ledger" {
                let dir = fsx::subdir(&register_dirs(&self.project.root)?, "导出台账")?;
                (
                    next_name(&dir, "账户台账.xlsx")?,
                    register_excel::ledger(&s.accounts)?,
                    s.accounts.len(),
                )
            } else {
                let name = format!(
                    "月度收件清单_{}年{}月.xlsx",
                    &self.month[..4],
                    &self.month[5..]
                );
                (
                    next_name(&self.export_folder()?, &name)?,
                    register_excel::checklist(&s.receipts, &s.accounts)?,
                    s.receipts.len(),
                )
            }
        };
        write_checked(&path, &bytes)?.finish();
        Ok(Receipt {
            path: path.display().to_string(),
            count,
        })
    }
}
