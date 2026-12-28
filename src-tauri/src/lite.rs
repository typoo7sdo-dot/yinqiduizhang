//! Independent statement-only workspace. Account identities and format mappings
//! belong to the project, each view operates on one month's statements.
use crate::{engine::Res, matching::amount, norm};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[cfg(test)]
mod bank_tests;
mod collection;
mod learning;
mod maturity;
pub(crate) mod scripts;
pub(crate) use infer::regional::html_text;
pub(crate) fn is_html(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".htm") || lower.ends_with(".html")
}
#[cfg(test)]
mod acceptance;
#[cfg(test)]
mod field_test;
mod identity_register;
pub(crate) mod import_progress;
mod infer;
mod proof;
use proof::Proof;
#[cfg(test)]
mod multilingual_tests;
mod output;
mod project;
mod register_excel;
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
                ) || (label.len() <= 160
                    && !label.trim_start().starts_with(|c: char| c.is_ascii_digit())
                    && infer::polyglot::account_label(label))
                {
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
use collection::Collection;
#[cfg(feature = "desktop")]
pub(crate) use collection::RegisterPreview;
pub(crate) use project::LiteProject;
#[cfg(feature = "desktop")]
pub(crate) use store::{inventory, ReadResult, Receipt};
pub(crate) use store::{selected_files, Library};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Row {
    pub proof: Proof,
    /// Observed facts, never used to transfer amounts or bind an account.
    pub language: String,
    pub ocr_profile: String,
    pub identifiers: Vec<String>,
    pub learnable: bool,
    #[serde(skip)]
    pub contributors: Vec<String>,
    #[serde(skip)]
    pub source_company: String,
    pub daily: bool,
    pub opening: String,
    pub sequence: String,
    pub month_end: String,
    pub end_confirmed: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub anchors: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub template_ids: Vec<String>,
    pub id: String,
    pub source: String,
    pub file: String,
    pub period: String,
    pub folder_hint: String,
    pub company: String,
    pub account_issue: String,
    pub page: usize,
    pub end_page: usize,
    pub pages: usize,
    pub raw_bank: String,
    pub bank: String,
    pub currency: String,
    pub raw_account: String,
    pub account: String,
    pub date: String,
    pub confirmed_month: String,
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

fn legacy_source() -> String {
    "原有账号".into()
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Account {
    #[serde(default)]
    pub aliases: Vec<String>,
    pub id: String,
    pub account: String,
    // Stable source name. 0.1.0 accounts use their old display name until edited.
    #[serde(default)]
    pub origin_bank: String,
    pub bank: String,
    pub currency: String,
    pub note: String,
    #[serde(default)]
    pub company: String,
    #[serde(default)]
    pub short_name: String,
    #[serde(default)]
    pub closed: bool,
    #[serde(default = "legacy_source")]
    pub source: String,
    #[serde(default)]
    pub first_month: String,
    #[serde(default)]
    pub last_month: String,
    #[serde(skip_deserializing)]
    pub folder_hint: String,
    #[serde(skip_deserializing)]
    pub used: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Rule {
    #[serde(default)]
    pub labels: learning::Labels,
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
    pub aliases: Vec<String>,
    pub confirm_end: bool,
    pub labels: Option<learning::Labels>,
    pub apply_similar: bool,
    pub action: String,
    pub account_id: String,
    pub ids: Vec<String>,
    pub company: String,
    pub short_name: String,
    pub closed: bool,
    pub month: String,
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
    pub allow_missing_bank: bool,
    pub confirm_period: bool,
}

#[derive(Serialize)]
pub struct Snapshot {
    pub root: String,
    pub month: String,
    pub allow_missing_bank: bool,
    pub rev: i64,
    pub rows: Vec<Row>,
    pub accounts: Vec<Account>,
    pub rules: Vec<Rule>,
    pub receipts: Vec<Collection>,
    pub pending: Vec<Row>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Entry {
    raw: Row,
    review: Option<Row>,
    excluded: bool,
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Book {
    pub(super) allow_missing_bank: bool,
    #[serde(default)]
    month: String,
    entries: Vec<Entry>,
    accounts: Vec<Account>,
    rules: Vec<Rule>,
    scopes: HashMap<String, Vec<String>>,
    initial_scopes: HashSet<String>,
    closed_links: HashMap<String, String>,
    #[serde(skip)]
    used_elsewhere: HashSet<String>,
    // Only an untouched, single-source auto registration may be corrected
    // from that very statement. User edits permanently revoke this privilege.
    auto_created: HashMap<String, String>,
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
            origin_bank: String::new(),
            bank: bank_name(&self.bank)?,
            account: account_no(&self.account)?,
            aliases: learning::aliases(&self.aliases, &self.account)?,
            currency,
            note: field(&self.note, "备注", 250)?,
            company: field(&self.company, "开户单位", 200)?,
            short_name: field(&self.short_name, "单位简称", 80)?,
            closed: self.closed,
            source: "手工新增".into(),
            ..Default::default()
        })
    }
}

fn bank_name(s: &str) -> Res<String> {
    let s = field(s, "开户行", 100)?;
    if !s.is_empty() && !s.chars().any(char::is_alphabetic) {
        return Err("请填写开户行名称".into());
    }
    Ok(s)
}

fn bank_id(s: &str) -> String {
    let key = crate::matching::bank_key(s);
    match key.as_str() {
        "ECOBANKGHANA" | "ECOBANKGHANALIMITED" | "ECOBANKGHANALTD" => "ECOBANK".into(),
        "中国农业银行股份有限公司" | "农业银行" | "农行" | "AGRICULTURALBANKOFCHINA" => {
            "中国农业银行".into()
        }
        _ => key,
    }
}

impl Account {
    fn origin(&self) -> &str {
        if self.origin_bank.is_empty() {
            &self.bank
        } else {
            &self.origin_bank
        }
    }

    fn matches_bank(&self, bank: &str) -> bool {
        let key = bank_id(bank);
        !key.is_empty() && (key == bank_id(self.origin()) || key == bank_id(&self.bank))
    }
}

fn outside_month(date: &str, month: &str) -> bool {
    !month.is_empty() && date.get(..7).is_some_and(|prefix| prefix != month)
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
        for e in &self.entries {
            let mut row = self.identify(e);
            proof::describe(&mut row, &e.raw, e.review.is_some());
            row.period.clone_from(&self.month);
            if e.review.is_none() && row.issues.is_empty() {
                for check in [
                    account_no(&row.account),
                    balance(&row.balance),
                    date(&row.date),
                ] {
                    if let Err(issue) = check {
                        row.issues.push(issue)
                    }
                }
            }
            if row.bank.trim().is_empty() {
                if !self.allow_missing_bank {
                    row.issues.push("未找到唯一的开户行，请补充银行名称".into());
                }
            } else if let Err(issue) = bank_name(&row.bank) {
                row.issues.push(issue);
            }
            if outside_month(&row.date, &self.month) && row.confirmed_month != self.month {
                row.issues.push(format!(
                    "对账单日期与当前月份 {} 不符，请核实日期、重新归月或明确确认跨期归档",
                    self.month
                ));
            }
            if !row.issues.is_empty() {
                row.status = "pending".into();
            }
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
            let mut banks = std::collections::BTreeMap::<String, Vec<usize>>::new();
            let mut unknown = false;
            for &i in ids {
                let r = &rows[i];
                let display = bank_id(&r.bank);
                unknown |= display.is_empty();
                if let Some(account) = self.accounts.iter().find(|a| a.id == r.matched) {
                    let origin = bank_id(account.origin());
                    if !origin.is_empty() && origin != display {
                        banks.entry(origin).or_default().push(i);
                    }
                }
                banks.entry(display).or_default().push(i);
            }
            // A blank bank is never evidence that two numbers belong to different banks.
            if unknown {
                for &i in ids {
                    rows[i].conflict =
                        "同一账号和日期有未明确开户行的记录，请核对或排除多余记录".into();
                }
                continue;
            }
            for members in banks.values().filter(|v| v.len() > 1) {
                let first = amount(&rows[members[0]].balance);
                let equal =
                    first.is_some() && members.iter().all(|&i| amount(&rows[i].balance) == first);
                let kind = if equal {
                    "重复记录"
                } else {
                    "余额冲突"
                };
                let msg = format!(
                    "同一开户行、账号和日期有 {} 条{kind}，请更正或排除多余记录",
                    members.len()
                );
                for &i in members {
                    rows[i].conflict.clone_from(&msg);
                }
            }
        }
        maturity::summarize(&mut rows, &self.month);
        Snapshot {
            rev,
            root,
            month: self.month,
            allow_missing_bank: self.allow_missing_bank,
            rows,
            accounts: self.accounts,
            rules: self.rules,
            receipts: vec![],
            pending: vec![],
        }
    }

    fn forget_account(&mut self, id: &str) {
        self.rules.retain(|r| r.account_id != id);
        let valid: HashSet<_> = self.rules.iter().map(|r| r.id.as_str()).collect();
        self.taught.retain(|_, rule| valid.contains(rule.as_str()));
    }

    fn edit_account(&mut self, mut a: Account) -> Res<()> {
        learning::validate_aliases(&a, &self.accounts)?;
        if self.accounts.iter().any(|other| {
            other.id != a.id
                && norm(&other.account) == norm(&a.account)
                && norm(&other.currency) == norm(&a.currency)
                && (other.matches_bank(&a.bank) || bank_id(&other.bank) == bank_id(&a.bank))
        }) {
            return Err("台账中已有同一银行、币种和账号".into());
        }
        if a.id.is_empty() {
            a.id = self.next();
            if a.source.is_empty() {
                a.source = "手工新增".into();
            }
            if a.first_month.is_empty() {
                a.first_month.clone_from(&self.month);
            }
            self.accounts.push(a);
        } else {
            let i = self
                .accounts
                .iter()
                .position(|v| v.id == a.id)
                .ok_or("账号已不存在，请刷新")?;
            let prior = &self.accounts[i];
            self.auto_created.remove(&a.id);
            a.source.clone_from(&prior.source);
            a.first_month.clone_from(&prior.first_month);
            a.last_month.clone_from(&prior.last_month);
            if norm(&prior.account) != norm(&a.account)
                || prior.currency != a.currency
                || prior.aliases != a.aliases
            {
                self.forget_account(&a.id)
            } else {
                a.origin_bank = prior.origin().to_owned();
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

    fn remember(&mut self, raw: &Row, mut a: Account, selected: &str) -> Res<String> {
        if raw.format.is_empty() {
            return Err("该条记录没有可复用的原件版式".into());
        }
        let candidates: Vec<_> = self
            .accounts
            .iter()
            .enumerate()
            .filter(|(_, known)| {
                norm(&known.account) == norm(&a.account)
                    && (known.origin().is_empty()
                        || (a.bank.is_empty() && raw.bank.is_empty())
                        || known.matches_bank(&a.bank)
                        || known.matches_bank(&raw.bank))
                    && (known.currency.is_empty()
                        || a.currency.is_empty()
                        || known.currency == a.currency)
            })
            .map(|(i, _)| i)
            .collect();
        let exact = candidates.iter().copied().find(|&i| {
            let known = &self.accounts[i];
            bank_id(&known.bank) == bank_id(&a.bank) && known.currency == a.currency
        });
        let provisional = self.provisional(raw);
        let account_id = if !selected.is_empty() {
            selected.to_owned()
        } else if let Some(i) = exact.or_else(|| match candidates.as_slice() {
            [i] => Some(*i),
            _ => None,
        }) {
            let known = &self.accounts[i];
            if known.closed {
                return Err("该账户已销户，请先恢复账户或取消格式记忆".into());
            }
            if !known.company.is_empty()
                && !raw.company.is_empty()
                && norm(&known.company) != norm(&raw.company)
            {
                return Err("原件开户单位与台账不符，请核对后明确选择账户".into());
            }
            known.id.clone()
        } else if !candidates.is_empty() {
            return Err("台账内有多个同号账户，请选择对应账户后再记忆".into());
        } else {
            if a.bank.is_empty() || a.currency.is_empty() {
                return Err("请先补齐开户行和币种再记忆，或取消格式记忆后提交复核".into());
            }
            a.closed = false;
            a.origin_bank.clone_from(&raw.bank);
            a.first_month.clone_from(&self.month);
            if norm(&a.account) == norm(&raw.raw_account) {
                a.company.clone_from(&raw.company);
            }
            if let Some(idx) = provisional {
                let old = &self.accounts[idx];
                a.id.clone_from(&old.id);
                a.company.clone_from(&old.company);
                a.first_month.clone_from(&old.first_month);
                a.source.clone_from(&old.source);
                self.accounts[idx] = a;
                self.accounts[idx].id.clone()
            } else {
                a.id = self.next();
                let id = a.id.clone();
                self.accounts.push(a);
                id
            }
        };
        if let Some(idx) = provisional {
            let previous = &self.accounts[idx].id;
            self.auto_created.remove(previous);
            if previous != &account_id {
                if let Some(ids) = self.scopes.get_mut(&self.month) {
                    ids.retain(|v| v != previous);
                }
                self.accounts.remove(idx);
            }
        }
        let mut rule = Rule {
            id: String::new(),
            account_id: account_id.clone(),
            format: raw.format.clone(),
            format_name: raw.format_name.clone(),
            bank: raw.bank.clone(),
            currency: raw.currency.clone(),
            raw_account: raw.raw_account.clone(),
            hint: raw.hint.clone(),
            labels: Default::default(),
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
            "settings" => self.allow_missing_bank = op.allow_missing_bank,
            "clear" | "remove" => {
                if op.action == "remove" && !self.entries.iter().any(|e| e.raw.source == op.source)
                {
                    return Err("原件已移除".into());
                }
                let removed: HashSet<_> = self
                    .entries
                    .iter()
                    .filter(|e| op.action == "clear" || e.raw.source == op.source)
                    .map(|e| e.raw.id.clone())
                    .collect();
                self.closed_links.retain(|k, _| !removed.contains(k));
                self.auto_created.retain(|_, v| !removed.contains(v));
                self.entries.retain(|e| !removed.contains(&e.raw.id));
            }
            "account" => self.edit_account(op.info()?)?,
            "company" => self.assign_company(&op)?,
            "delete_account" => {
                self.accounts.retain(|a| a.id != op.id);
                self.auto_created.remove(&op.id);
                self.closed_links.retain(|_, v| v != &op.id);
                for ids in self.scopes.values_mut() {
                    ids.retain(|v| v != &op.id);
                }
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
                if !op.account_id.is_empty() {
                    let selected = self
                        .accounts
                        .iter()
                        .find(|x| x.id == op.account_id)
                        .ok_or("所选台账账户已不存在，请重新选择")?;
                    let unchanged = op.action == "review"
                        && self.entries[i].review.as_ref().is_some_and(|old| {
                            old.matched == op.account_id
                                && norm(&old.account) == norm(&a.account)
                                && norm(&selected.account) == norm(&a.account)
                                && old.bank == a.bank
                                && (selected.currency.is_empty() || selected.currency == a.currency)
                        });
                    if !unchanged && !selected.accepts(&a.account, &a.bank, &a.currency) {
                        return Err("账号、开户行或币种与所选台账账户不符，请重新选择".into());
                    }
                    if op.remember && selected.closed {
                        return Err("已销户账户不能新增格式记忆，请先恢复账户或取消记忆".into());
                    }
                }
                if a.bank.is_empty() && !self.allow_missing_bank {
                    return Err("请填写开户行，或在项目设置中允许开户行为空".into());
                }
                let mut raw = self.entries[i].raw.clone();
                if !raw.raw_bank.is_empty() {
                    raw.bank.clone_from(&raw.raw_bank);
                }
                if op.action == "append" {
                    if op.page == 0 || op.page > raw.pages {
                        return Err("请选择原件页码".into());
                    }
                    raw = Row {
                        id: format!("manual:{}", self.next()),
                        file: raw.file,
                        folder_hint: raw.folder_hint,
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
                r.end_confirmed = op.confirm_end;
                if outside_month(&r.date, &self.month) {
                    if !op.confirm_period {
                        return Err(format!(
                            "对账单日期与所选月份 {} 不符，请明确确认跨期归档",
                            self.month
                        ));
                    }
                    r.confirmed_month.clone_from(&self.month);
                } else {
                    r.confirmed_month.clear();
                }
                r.raw_bank.clone_from(&raw.bank);
                r.balance = balance(&op.balance)?;
                r.account.clone_from(&a.account);
                if norm(&r.account) != norm(&raw.raw_account) {
                    r.company.clear();
                }
                r.bank.clone_from(&a.bank);
                r.currency.clone_from(&a.currency);
                r.issues.clear();
                r.suggested.clear();
                r.account_issue.clear();
                r.matched.clone_from(&op.account_id);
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
                            || (!op.account_id.is_empty() && old.matched != op.account_id)
                    });
                    if !changed && op.account_id.is_empty() {
                        if let Some(old) = &self.entries[i].review {
                            r.matched.clone_from(&old.matched);
                        }
                    }
                    let previous = self
                        .taught
                        .get(&raw.id)
                        .and_then(|id| self.rules.iter().find(|r| &r.id == id))
                        .map(|r| r.labels.clone());
                    if changed {
                        self.unteach(&raw.id)
                    }
                    if op.remember {
                        r.matched = self.remember(&raw, a, &op.account_id)?;
                        self.teach_fields(&raw, &r, op.labels.or(previous), op.apply_similar)?;
                    }
                    self.entries[i].review = Some(r);
                }
            }
            _ => return Err("不支持该操作".into()),
        }
        Ok(())
    }
}
