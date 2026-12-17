//! Independent statement-only workspace. No Task, reconciliation or monthly
//! data is opened by this variant. Only immutable extraction facts are reused.
use crate::{engine::Res, matching::amount, norm};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

mod infer;
mod output;
mod store;
#[cfg(test)]
mod tests;
/// Excel stores numbers with a limited precision. Values in numeric account
/// cells may have been rounded or lost leading zeros even if they look valid.
pub(crate) fn numeric_account(range: &calamine::Range<calamine::Data>) -> bool {
    use calamine::Data;
    let mut columns = HashSet::new();
    for row in range.rows() {
        for (i, cell) in row.iter().enumerate() {
            if matches!(cell, Data::Int(_) | Data::Float(_)) && columns.contains(&i) {
                return true;
            }
            if let Data::String(label) = cell {
                let key = norm(label);
                if matches!(
                    key.trim_end_matches([':', '：']),
                    "银行账号"
                        | "账号"
                        | "帐号"
                        | "账户号"
                        | "卡号"
                        | "ACCOUNTNUMBER"
                        | "ACCOUNTNO"
                        | "ACCOUNTNO."
                ) {
                    columns.insert(i);
                    if matches!(row.get(i + 1), Some(Data::Int(_) | Data::Float(_))) {
                        return true;
                    }
                }
            }
        }
    }
    false
}
pub(crate) use store::{selected_files, Library};
#[cfg(feature = "desktop")]
pub(crate) use store::{ReadResult, Receipt};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Row {
    pub id: String,
    pub source: String,
    pub file: String,
    pub page: usize,
    pub end_page: usize,
    pub pages: usize,
    pub bank: String,
    pub currency: String,
    pub raw_account: String,
    pub account: String,
    pub date: String,
    pub balance: String,
    pub format: String,
    pub format_name: String,
    pub evidence: Vec<String>,
    pub candidates: Vec<String>,
    pub issues: Vec<String>,
    pub status: String,
    pub matched: String,
    pub suggested: Vec<String>,
    pub conflict: String,
    pub hint: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Account {
    pub id: String,
    pub account: String,
    pub bank: String,
    pub currency: String,
    pub note: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Rule {
    pub id: String,
    pub format: String,
    pub format_name: String,
    pub raw_account: String,
    pub bank: String,
    pub currency: String,
    pub account_id: String,
    pub hint: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Action {
    pub action: String,
    pub id: String,
    pub source: String,
    pub bank: String,
    pub currency: String,
    pub account: String,
    pub note: String,
    pub page: usize,
    pub balance: String,
    pub date: String,
    pub remember: bool,
}

#[derive(Serialize)]
pub struct Snapshot {
    pub root: String,
    pub rev: i64,
    pub rows: Vec<Row>,
    pub accounts: Vec<Account>,
    pub rules: Vec<Rule>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Entry {
    raw: Row,
    review: Option<Row>,
    excluded: bool,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Book {
    entries: Vec<Entry>,
    accounts: Vec<Account>,
    rules: Vec<Rule>,
    // Each explicitly remembered row contributes only one mapping. Correcting
    // it must not delete corroborating references from other statements.
    taught: HashMap<String, String>,
    seq: u64,
}

fn field(s: &str, label: &str, max: usize) -> Res<String> {
    let s = s.trim();
    if s.chars().any(char::is_control) || s.chars().count() > max {
        return Err(format!("{label}过长或含非法字符"));
    }
    Ok(s.to_owned())
}

fn account_no(s: &str) -> Res<String> {
    let value = field(s, "账号", 80)?;
    if value.is_empty()
        || value.starts_with(['+', '-', '=', '@'])
        || !value.chars().any(|c| c.is_ascii_alphanumeric())
        || !value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '.' | '/' | '_'))
        || norm(&value).contains("XXX")
    {
        return Err("请填写完整银行账号，保留前导零，不要使用掩码".into());
    }
    Ok(value)
}

fn balance(s: &str) -> Res<String> {
    static VALID: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^[+-]?(?:[0-9]+|[0-9]{1,3}(?:,[0-9]{3})+)(?:\.[0-9]{1,28})?$").unwrap()
    });
    let s = s.trim();
    let raw = s.replace(',', "");
    if s.len() > 80 || !VALID.is_match(s) || amount(&raw).is_none() {
        return Err("请核实余额，示例为 1,234.56、-20.00 或 0".into());
    }
    Ok(raw)
}

fn date(s: &str) -> Res<String> {
    let d = s.trim();
    if d.len() != 10
        || d < "1900-01-01"
        || !NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok_and(|v| v.to_string() == d)
    {
        return Err("请填写有效的对账单日期，格式为 年-月-日".into());
    }
    Ok(d.to_owned())
}

impl Action {
    fn info(&self) -> Res<Account> {
        let currency = norm(&self.currency);
        if !currency.is_empty()
            && (currency.len() != 3 || !currency.bytes().all(|b| b.is_ascii_uppercase()))
        {
            return Err("币种请使用三位字母代码，也可以留空".into());
        }
        Ok(Account {
            id: self.id.clone(),
            bank: field(&self.bank, "银行", 100)?,
            account: account_no(&self.account)?,
            currency,
            note: field(&self.note, "备注", 250)?,
        })
    }
}

fn identity(a: &Account) -> (String, String, String) {
    (norm(&a.account), norm(&a.bank), norm(&a.currency))
}

impl Book {
    fn next(&mut self) -> String {
        self.seq += 1;
        self.seq.to_string()
    }

    fn view(self, root: String, rev: i64) -> Snapshot {
        let mut rows = Vec::<Row>::with_capacity(self.entries.len());
        // Currency and company are deliberately absent in this export, so
        // even cross-currency duplicates must be resolved before publishing.
        let mut groups = HashMap::<(String, String), Vec<usize>>::new();
        for e in self.entries {
            let mut row = if let Some(mut r) = e.review {
                if !self
                    .accounts
                    .iter()
                    .any(|a| a.id == r.matched && norm(&a.account) == norm(&r.account))
                {
                    r.matched.clear()
                }
                r
            } else {
                let mut raw = e.raw;
                infer::suggest(&mut raw, &self.accounts, &self.rules);
                if raw.issues.is_empty() {
                    for check in [
                        account_no(&raw.account),
                        balance(&raw.balance),
                        date(&raw.date),
                    ] {
                        if let Err(issue) = check {
                            raw.issues.push(issue)
                        }
                    }
                }
                if !raw.issues.is_empty() {
                    raw.status = "pending".into();
                }
                raw
            };
            row.conflict.clear();
            if e.excluded {
                row.status = "excluded".into()
            } else if !row.account.is_empty() && !row.date.is_empty() {
                groups
                    .entry((norm(&row.account), row.date.clone()))
                    .or_default()
                    .push(rows.len());
            }
            rows.push(row)
        }
        for ids in groups.values().filter(|v| v.len() > 1) {
            let first = amount(&rows[ids[0]].balance);
            let equal = first.is_some() && ids.iter().all(|&i| amount(&rows[i].balance) == first);
            let kind = if equal {
                "重复记录"
            } else {
                "余额冲突"
            };
            let msg = format!(
                "同一账号和日期有 {} 条{kind}，请更正或排除多余记录",
                ids.len()
            );
            for &i in ids {
                rows[i].conflict = msg.clone();
            }
        }
        Snapshot {
            rev,
            root,
            rows,
            accounts: self.accounts,
            rules: self.rules,
        }
    }

    fn forget_account(&mut self, id: &str) {
        self.rules.retain(|r| r.account_id != id);
        let valid: HashSet<_> = self.rules.iter().map(|r| r.id.as_str()).collect();
        self.taught.retain(|_, rule| valid.contains(rule.as_str()));
    }

    fn edit_account(&mut self, mut a: Account) -> Res<()> {
        if self
            .accounts
            .iter()
            .any(|other| other.id != a.id && identity(other) == identity(&a))
        {
            return Err("账号簿中已有同一银行、币种和账号".into());
        }
        if a.id.is_empty() {
            a.id = self.next();
            self.accounts.push(a);
        } else {
            let i = self
                .accounts
                .iter()
                .position(|v| v.id == a.id)
                .ok_or("账号已不存在，请刷新")?;
            if identity(&self.accounts[i]) != identity(&a) {
                self.forget_account(&a.id)
            }
            self.accounts[i] = a;
        }
        Ok(())
    }

    fn unteach(&mut self, id: &str) {
        if let Some(old) = self.taught.remove(id) {
            if !self.taught.values().any(|r| r == &old) {
                self.rules.retain(|r| r.id != old)
            }
        }
    }

    fn remember(&mut self, raw: &Row, mut a: Account) -> Res<String> {
        if raw.format.is_empty() {
            return Err("该条记录没有可复用的原件版式".into());
        }
        let candidates: Vec<_> = self
            .accounts
            .iter()
            .filter(|known| {
                norm(&known.account) == norm(&a.account)
                    && (known.bank.is_empty()
                        || a.bank.is_empty()
                        || norm(&known.bank) == norm(&a.bank))
                    && (known.currency.is_empty()
                        || a.currency.is_empty()
                        || known.currency == a.currency)
            })
            .collect();
        let existing = candidates
            .iter()
            .find(|v| identity(v) == identity(&a))
            .copied();
        let account_id = if let Some(known) = existing.or_else(|| {
            if candidates.len() == 1 {
                Some(candidates[0])
            } else {
                None
            }
        }) {
            known.id.clone()
        } else if !candidates.is_empty() {
            return Err("账号簿内有多个同号账户，请补充银行或币种后再记忆".into());
        } else {
            a.id = self.next();
            let id = a.id.clone();
            self.accounts.push(a);
            id
        };
        let mut rule = Rule {
            id: String::new(),
            account_id: account_id.clone(),
            format: raw.format.clone(),
            format_name: raw.format_name.clone(),
            bank: raw.bank.clone(),
            currency: raw.currency.clone(),
            raw_account: raw.raw_account.clone(),
            hint: raw.hint.clone(),
        };
        let rule_id = if let Some(r) = self.rules.iter().find(|r| {
            r.format == rule.format
                && norm(&r.raw_account) == norm(&rule.raw_account)
                && r.hint == rule.hint
                && r.account_id == account_id
                && r.bank == rule.bank
                && r.currency == rule.currency
        }) {
            r.id.clone()
        } else {
            rule.id = self.next();
            let id = rule.id.clone();
            self.rules.push(rule);
            id
        };
        self.taught.insert(raw.id.clone(), rule_id);
        Ok(account_id)
    }

    fn apply(&mut self, op: Action) -> Res<()> {
        match op.action.as_str() {
            "clear" => self.entries.clear(),
            "remove" => {
                if !self.entries.iter().any(|e| e.raw.source == op.source) {
                    return Err("原件已移除".into());
                }
                self.entries.retain(|e| e.raw.source != op.source)
            }
            "account" => self.edit_account(op.info()?)?,
            "delete_account" => {
                self.accounts.retain(|a| a.id != op.id);
                self.forget_account(&op.id);
            }
            "forget" => {
                self.rules.retain(|r| r.id != op.id);
                self.taught.retain(|_, rule| rule != &op.id)
            }
            "exclude" | "restore" | "review" | "append" => {
                let i = self
                    .entries
                    .iter()
                    .position(|e| e.raw.id == op.id)
                    .ok_or("记录已变更，请刷新")?;
                if op.action == "exclude" || op.action == "restore" {
                    self.entries[i].excluded = op.action == "exclude";
                    return Ok(());
                }
                if self.entries[i].excluded {
                    return Err("请先恢复该条记录".into());
                }
                let a = op.info()?;
                let mut raw = self.entries[i].raw.clone();
                if op.action == "append" {
                    if op.page == 0 || op.page > raw.pages {
                        return Err("请选择原件页码".into());
                    }
                    raw = Row {
                        id: format!("manual:{}", self.next()),
                        file: raw.file,
                        source: raw.source,
                        page: op.page,
                        end_page: op.page,
                        pages: raw.pages,
                        format_name: "人工补录".into(),
                        ..Default::default()
                    };
                }
                let mut r = raw.clone();
                r.date = date(&op.date)?;
                r.balance = balance(&op.balance)?;
                r.account.clone_from(&a.account);
                r.bank.clone_from(&a.bank);
                r.currency.clone_from(&a.currency);
                r.issues.clear();
                r.suggested.clear();
                r.matched.clear();
                r.status = "confirmed".into();
                if op.action == "append" {
                    self.entries.push(Entry {
                        raw,
                        review: Some(r),
                        excluded: false,
                    });
                } else {
                    let changed = self.entries[i].review.as_ref().is_some_and(|old| {
                        norm(&old.account) != norm(&r.account)
                            || norm(&old.bank) != norm(&r.bank)
                            || old.currency != r.currency
                    });
                    if op.remember || changed {
                        self.unteach(&raw.id)
                    }
                    if op.remember {
                        r.matched = self.remember(&raw, a)?
                    }
                    self.entries[i].review = Some(r);
                }
            }
            _ => return Err("不支持该操作".into()),
        }
        Ok(())
    }
}
