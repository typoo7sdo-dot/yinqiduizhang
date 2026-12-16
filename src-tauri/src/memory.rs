//! A project-local catalogue of confirmed account identities. Dates, monetary
//! values and review status are never persisted in the matching catalogue.
use crate::{
    engine::{err, Res},
    manual::Link,
    matching::bank_key,
    norm,
    project::Project,
    storage::{encode, now, Store},
    Doc, Record, Task,
};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
mod inference;
pub use inference::{on_import, suggest, Hint};
#[cfg(test)]
mod tests;

#[derive(Serialize)]
pub struct Pair {
    pub bank_id: String,
    pub form_id: String,
}

#[derive(Serialize, Deserialize, Clone, Default)]
struct Book {
    revision: String,
    rules: Vec<Rule>,
}
#[derive(Serialize, Deserialize, Clone)]
struct Rule {
    id: String,
    company: String,
    bank: String,
    account: String,
    currency: String,
    month: String,
    enabled: bool,
    source_bank: String,
    source_account: String,
    layout: String,
    uses: usize,
    format: String,
    form_bank: String,
    form_account: String,
    refs: BTreeMap<String, String>,
}
impl Rule {
    fn identity(&self) -> [String; 4] {
        [
            norm(&self.company),
            bank_key(&self.bank),
            norm(&self.account),
            norm(&self.currency),
        ]
    }
    fn same(&self, other: &Rule) -> bool {
        self.identity() == other.identity()
            && bank_key(&self.source_bank) == bank_key(&other.source_bank)
            && norm(&self.source_account) == norm(&other.source_account)
            && self.format == other.format
            && bank_key(&self.form_bank) == bank_key(&other.form_bank)
            && norm(&self.form_account) == norm(&other.form_account)
    }
    fn update(&mut self) {
        self.uses = self.refs.len();
        self.month = self.refs.values().max().cloned().unwrap_or_default();
    }
    // Each ref is a separately confirmed link. Never treat this month's
    // own confirmation or an automatic import as independent evidence.
    fn evidence_month(&self, month: &str) -> Option<&str> {
        let sources = self.refs.values().map(String::as_str);
        sources
            .clone()
            .filter(|m| *m < month)
            .max()
            .or_else(|| sources.filter(|m| *m > month).min())
    }
}

#[derive(Serialize)]
pub struct List {
    revision: String,
    rules: Vec<Rule>,
    available: Vec<Rule>,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Action {
    action: String,
    revision: String,
    id: String,
    ids: Vec<String>,
    account: String,
    bank: String,
}

fn key(t: &Task, l: &Link) -> String {
    let bytes = serde_json::to_vec(&(&t.id, &l.at, &l.bank_id, &l.form_id)).unwrap();
    blake3::hash(&bytes).to_hex().to_string()
}
fn valid_account(s: &str) -> bool {
    let n = norm(s);
    !n.is_empty()
        && n.chars().any(|c| c.is_ascii_alphanumeric())
        && !s.contains(['*', '＊', '•', '…'])
        && !n.contains("XXX")
        && s.chars().count() <= 255
        && !s.chars().any(char::is_control)
}
fn valid_bank(s: &str) -> bool {
    !matches!(
        bank_key(s).as_str(),
        "" | "银行" | "未知" | "待核实" | "未知银行" | "UNKNOWN" | "BANK"
    ) && s.chars().count() <= 255
        && !s.chars().any(char::is_control)
}
fn format(d: &Doc, r: &Record) -> String {
    let kind = if !d.sheets.is_empty() || d.path.to_ascii_lowercase().ends_with(".xlsx") {
        "Excel"
    } else if d.scanned.iter().any(|n| *n >= r.page && *n <= r.end_page) {
        "扫描 PDF"
    } else {
        "文字 PDF"
    };
    format!("{kind}|{}", r.layout)
}
fn from_link(t: &Task, l: &Link) -> Res<Rule> {
    if l.state != "linked"
        || !l.current(t)
        || !valid_bank(&l.bank)
        || !valid_account(&l.account)
        || l.currency.len() != 3
        || !l.currency.bytes().all(|c| c.is_ascii_uppercase())
        || matches!(l.currency.as_str(), "XXX" | "UNK")
    {
        return Err("仅能保存账户身份完整且原件有效的匹配".into());
    }
    let b = &l.original_bank;
    let f = &l.original_form;
    let d = &t.docs[b.source];
    let current = t
        .rows
        .iter()
        .find(|r| r.id == l.bank_id)
        .ok_or("找不到对账单")?;
    if !crate::scope::valid_cutoff(t, current)
        || t.rows
            .iter()
            .any(|r| (r.id == l.bank_id || r.id == l.form_id) && !r.conflict.is_empty())
    {
        return Err("请核实截止日并处理原件冲突后再记忆".into());
    }
    let id = key(t, l);
    let format = format(d, b);
    let source_account = b.raw_account.trim().to_owned();
    let layout = if b.layout.is_empty() {
        if source_account.is_empty() {
            "无账号流水"
        } else {
            "有账号对账单"
        }
    } else {
        &b.layout
    };
    Ok(Rule {
        id: id.clone(),
        company: d.company.clone(),
        bank: l.bank.clone(),
        account: l.account.clone(),
        currency: l.currency.clone(),
        month: t.month.clone(),
        enabled: true,
        source_bank: b.bank.trim().to_string(),
        source_account,
        layout: format!("{} · {layout}", format.split('|').next().unwrap()),
        uses: 1,
        format,
        form_bank: f.bank.trim().into(),
        form_account: f.raw_account.trim().into(),
        refs: BTreeMap::from([(id, t.month.clone())]),
    })
}
fn read(store: &Store) -> Res<Option<Book>> {
    let data: Option<String> = store
        .0
        .query_row("SELECT data FROM config WHERE id=2", [], |row| row.get(0))
        .optional()
        .map_err(err)?;
    data.map(|d| serde_json::from_str(&d).map_err(err))
        .transpose()
}
fn save(store: &Store, book: &mut Book) -> Res<()> {
    book.revision = blake3::hash(encode((&book.revision, &book.rules, now()))?.as_bytes())
        .to_hex()
        .to_string();
    store
        .0
        .execute(
            "INSERT OR REPLACE INTO config(id,data) VALUES(2,?)",
            [encode(&*book)?],
        )
        .map_err(err)?;
    Ok(())
}
impl Book {
    fn remembers(&self, id: &str) -> bool {
        self.rules.iter().any(|r| r.refs.contains_key(id))
    }
    fn add(&mut self, rule: Rule) -> Res<bool> {
        if self.remembers(&rule.id) {
            return Ok(false);
        }
        if let Some(old) = self.rules.iter_mut().find(|r| r.same(&rule)) {
            if !old.enabled {
                return Err("这条匹配记忆已停用，请先启用或取消选择这次匹配".into());
            }
            old.refs.extend(rule.refs);
            old.update();
        } else {
            self.rules.push(rule);
        }
        Ok(true)
    }
}
pub fn remember(store: &Store, t: &Task, l: &Link) -> Res<()> {
    let rule = from_link(t, l)?;
    let mut book = read(store)?.unwrap_or_default();
    if book.add(rule.clone())? {
        save(store, &mut book)?;
        store.log(&t.id, "保存匹配记忆", &rule)?;
    }
    Ok(())
}
pub fn forget_link(store: &Store, t: &Task, l: &Link) -> Res<()> {
    let Some(mut book) = read(store)? else {
        return Ok(());
    };
    let id = key(t, l);
    if let Some(r) = book.rules.iter_mut().find(|r| r.refs.contains_key(&id)) {
        r.refs.remove(&id);
        r.update();
        book.rules.retain(|r| !r.refs.is_empty());
        save(store, &mut book)?;
        store.log(&t.id, "解除匹配并撤回记忆依据", id)?;
    }
    Ok(())
}

// Only read months that have links. Do not reopen, reclassify or save historical tasks.
fn history(store: &Store, book: &Book, p: Option<&Project>, checked_only: bool) -> Res<Vec<Rule>> {
    let mut stmt=store.0.prepare("SELECT id FROM tasks WHERE json_array_length(data,'$.manual_links')>0 ORDER BY json_extract(data,'$.month') DESC").map_err(err)?;
    let ids = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    let mut options = vec![];
    for id in ids {
        let t = store.load(&id)?;
        let mut verified = BTreeMap::new();
        for l in &t.manual_links {
            if book.remembers(&key(&t, l)) {
                continue;
            }
            let Ok(r) = from_link(&t, l) else { continue };
            let rows: Vec<_> = t
                .rows
                .iter()
                .filter(|r| r.id == l.bank_id || r.id == l.form_id)
                .collect();
            if rows.len() != 2 || checked_only && !rows.iter().all(|x| x.ready()) {
                continue;
            }
            let mut valid = true;
            for x in rows {
                if store.read_draft(&id, &x.id)?.is_some() {
                    valid = false;
                    break;
                }
                if let Some(project) = p {
                    if !*verified.entry(x.source).or_insert_with(|| {
                        crate::projects::source(project, &t.docs[x.source])
                            .and_then(|d| crate::engine::bytes(&d))
                            .is_ok()
                    }) {
                        valid = false;
                        break;
                    }
                }
            }
            if valid {
                options.push(r)
            }
        }
    }
    Ok(options)
}

/// A single catalogue row also marks completion of legacy migration. Deleting
/// the last memory or unchecking the box must survive closing the project.
pub fn initialize(store: &Store, p: Option<&Project>) -> Res<()> {
    if read(store)?.is_some() {
        return Ok(());
    }
    let tx =
        rusqlite::Transaction::new_unchecked(&store.0, rusqlite::TransactionBehavior::Immediate)
            .map_err(err)?;
    // Another window may have completed migration while we waited for the writer.
    if read(store)?.is_some() {
        return Ok(());
    }
    let mut book = Book::default();
    let legacy = history(store, &book, p, true)?;
    for r in &legacy {
        book.add(r.clone())?;
    }
    save(store, &mut book)?;
    if !legacy.is_empty() {
        store.log("", "导入已核实的历史匹配", &legacy)?;
    }
    tx.commit().map_err(err)
}

fn listed(store: &Store, book: Book) -> Res<List> {
    let available = history(store, &book, None, false)?;
    let revision = blake3::hash(encode((&book.revision, &available))?.as_bytes())
        .to_hex()
        .to_string();
    Ok(List {
        revision,
        rules: book.rules,
        available,
    })
}
pub fn manage(store: &Store, p: Option<&Project>, payload: serde_json::Value) -> Res<List> {
    let op: Action = serde_json::from_value(payload).map_err(err)?;
    initialize(store, p)?;
    let tx = store.0.unchecked_transaction().map_err(err)?;
    let mut book = read(store)?.ok_or("匹配记忆未初始化")?;
    let list = listed(store, book.clone())?;
    if op.action == "list" {
        return Ok(list);
    }
    if op.revision != list.revision {
        return Err("匹配记忆或历史来源已变化，请刷新后重试".into());
    }
    let before = book.clone();
    match op.action.as_str() {
        "import" => {
            let ids: HashSet<_> = op.ids.iter().collect();
            if ids.is_empty() || ids.len() != op.ids.len() {
                return Err("请重新选择历史匹配".into());
            }
            let sources = history(store, &book, p, false)?;
            for id in ids {
                let r = sources
                    .iter()
                    .find(|r| &r.id == id)
                    .ok_or("匹配已变化或原件校验失败，请核对来源")?;
                book.add(r.clone())?;
            }
        }
        "enable" | "disable" | "delete" | "edit" => {
            let i = book
                .rules
                .iter()
                .position(|r| r.id == op.id)
                .ok_or("找不到匹配记忆")?;
            match op.action.as_str() {
                "delete" => {
                    book.rules.remove(i);
                }
                "edit" => {
                    let (bank, account) = (op.bank.trim(), op.account.trim());
                    if !valid_bank(bank) || !valid_account(account) {
                        return Err("请填写开户银行和完整本地账号".into());
                    }
                    book.rules[i].bank = bank.into();
                    book.rules[i].account = account.into();
                    if book
                        .rules
                        .iter()
                        .enumerate()
                        .any(|(j, r)| i != j && book.rules[i].same(r))
                    {
                        return Err("已存在相同的匹配记忆".into());
                    }
                }
                _ => book.rules[i].enabled = op.action == "enable",
            }
        }
        _ => return Err("不支持的匹配记忆操作".into()),
    }
    save(store, &mut book)?;
    store.log("", "管理匹配记忆", (&op.action, &before, &book))?;
    let out = listed(store, book)?;
    tx.commit().map_err(err)?;
    Ok(out)
}
