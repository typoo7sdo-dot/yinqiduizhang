use chrono::{Months, NaiveDate};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Record {
    pub page: usize,
    pub end_page: usize,
    pub bank: String,
    pub account: String,
    pub currency: String,
    pub date: String,
    pub amounts: Vec<String>,
    pub issues: Vec<String>,
    pub candidates: Vec<String>,
    pub aliases: Vec<String>,
    pub evidence: Vec<String>,
    pub layout: String,
    /// Publication day of an intraday report, never a statement cutoff.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub report_date: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allocation: Option<crate::combined::Allocation>,
    pub id: String,
    pub source: usize,
    pub state: String,
    pub conflict: Vec<String>,
    /// Derived from active peers. Empty fields must preserve earlier month-end seals.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub conflict_kind: String,
    /// Automatically folded copies remain in the original task and can be restored.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub duplicate_of: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub retain_separate: bool,
    pub raw_account: String,
    pub blanks: Vec<bool>,
    pub note: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub memory_note: String,
    pub dash: Vec<usize>,
    pub summary_hash: String,
    /// Enterprise plus/minus, bank plus/minus. Missing is never a zero.
    pub adjustments: Vec<Option<String>>,
    pub adjustment_notes: Vec<String>,
    pub adjustments_confirmed: bool,
    pub journal: Option<String>,
    pub journal_evidence: String,
    pub journal_note: String,
    pub opening_balance: Option<String>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Doc {
    /// Only set on the in-memory copy sent to the lightweight OCR worker.
    #[cfg(feature = "lite")]
    #[serde(skip_serializing_if = "String::is_empty")]
    pub ocr_profile: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub pending_replace: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous: Option<usize>,
    pub path: String,
    pub company: String,
    pub kind: String,
    pub hash: String,
    pub count: usize,
    pub scanned: Vec<usize>,
    pub error: String,
    pub done: bool,
    pub selected: bool,
    pub sheets: Vec<String>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub month: String,
    pub docs: Vec<Doc>,
    pub rows: Vec<Record>,
    pub updated: String,
    #[serde(default)]
    pub scope: crate::scope::Scope,
    // Per-month review decisions only. Excluded original records remain independent.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub deferred_accounts: std::collections::BTreeSet<String>,
    #[serde(default)]
    pub pairing: crate::pairing::Pairing,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub manual_links: Vec<crate::manual::Link>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub combined: Vec<crate::combined::Link>,
    #[serde(default)]
    pub tracking: crate::tracking::Tracking,
    #[serde(default)]
    pub closing: crate::monthly::Closing,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Rules {
    pub accounts: HashMap<String, String>,
    pub dash: HashMap<String, String>,
}
pub fn month_end(month: &str) -> Result<String, String> {
    let d = NaiveDate::parse_from_str(&format!("{month}-01"), "%Y-%m-%d")
        .map_err(|_| "请选择有效月份")?;
    if d.format("%Y-%m").to_string() != month || month < "1900-01" || month > "9999-12" {
        return Err("不支持的月份".into());
    }
    Ok((d + Months::new(1))
        .pred_opt()
        .ok_or("日期无效")?
        .to_string())
}
pub fn norm(s: &str) -> String {
    s.split_whitespace().collect::<String>().to_uppercase()
}
pub fn rule_key(d: &Doc, r: &Record, alias: &str) -> String {
    [
        d.company.clone(),
        norm(&r.bank),
        r.currency.clone(),
        norm(alias),
    ]
    .join(" · ")
}
pub fn dash_key(d: &Doc, r: &Record, i: usize) -> String {
    format!(
        "{} · {} · {}",
        d.company,
        r.layout,
        ["企业账面", "银行对账单", "企业调节后", "银行调节后"][i]
    )
}
impl Record {
    pub fn errors(&self, month: &str, kind: &str) -> Vec<String> {
        self.validate(month_end(month).as_ref() == Ok(&self.date), kind)
    }
    pub fn validate(&self, valid_date: bool, kind: &str) -> Vec<String> {
        let mut e = vec![];
        if self.account.trim().is_empty() {
            e.push("请补充收付款账号".into())
        }
        if self.currency.len() != 3 || !self.currency.bytes().all(|c| c.is_ascii_uppercase()) {
            e.push("请核实三位币种代码".into())
        }
        if !valid_date {
            e.push("请核实目标月末日期或已核定的销户日".into())
        }
        if self.amounts.len() != if kind == "bank" { 1 } else { 4 } {
            e.push("余额栏数量错误".into())
        }
        for (i, x) in self.amounts.iter().enumerate() {
            if x.is_empty() && kind == "form" && self.blanks.get(i) == Some(&true) {
                continue;
            }
            if x == "-" {
                e.push("请确认横杠表示零或留空".into())
            } else if Decimal::from_str_exact(x).is_err() || x.contains(['e', 'E', '_', ',']) {
                e.push("请补充或核实余额".into())
            }
        }
        e.sort();
        e.dedup();
        e
    }
    pub fn ready(&self) -> bool {
        matches!(self.state.as_str(), "auto" | "confirmed") && self.conflict.is_empty()
    }
    pub fn apply(&mut self, d: &Doc, rules: &Rules, month: &str) {
        self.blanks.resize(self.amounts.len(), false);
        if !self.bank.is_empty() && !self.currency.is_empty() {
            let mut hits = std::iter::once(&self.raw_account)
                .chain(&self.aliases)
                .filter(|s| !s.is_empty())
                .filter_map(|a| rules.accounts.get(&rule_key(d, self, a)))
                .collect::<Vec<_>>();
            hits.sort();
            hits.dedup();
            if hits.len() == 1 {
                self.account = hits[0].clone();
                self.issues
                    .retain(|s| s != "存在多种账号写法，请确认本地收付款账号");
            } else if hits.len() > 1 && !self.issues.iter().any(|v| v == "账户档案冲突") {
                self.issues.push("账户档案冲突".into())
            }
        }
        if d.kind == "form" && !self.layout.is_empty() {
            for &i in &self.dash {
                if self.amounts[i] != "-" {
                    continue;
                }
                match rules.dash.get(&dash_key(d, self, i)).map(String::as_str) {
                    Some("blank") => {
                        self.amounts[i].clear();
                        self.blanks[i] = true
                    }
                    Some("0") => self.amounts[i] = "0".into(),
                    _ => (),
                }
            }
        }
        self.state = if self.issues.is_empty() && self.errors(month, &d.kind).is_empty() {
            "auto"
        } else {
            "pending"
        }
        .into();
    }
}
impl Task {
    pub fn conflicts(&mut self) {
        let mut summaries = HashMap::<_, std::collections::HashSet<String>>::new();
        for r in &self.rows {
            if r.summary_hash.is_empty() || r.currency.is_empty() || r.state == "excluded" {
                continue;
            }
            summaries
                .entry((&self.docs[r.source].company, r.summary_hash.clone()))
                .or_default()
                .insert(r.currency.clone());
        }
        let mut groups = HashMap::<_, Vec<String>>::new();
        for r in &mut self.rows {
            r.conflict.clear();
            if !r.summary_hash.is_empty()
                && summaries
                    .get(&(&self.docs[r.source].company, r.summary_hash.clone()))
                    .is_some_and(|set| set.len() > 1)
            {
                let warning = "同银行不同币种的期初、收支和期末摘要完全重复，请核对明细";
                if !r.issues.iter().any(|s| s == warning) {
                    r.issues.push(warning.into())
                }
                if r.state == "auto" {
                    r.state = "pending".into()
                }
            }
            if r.state == "excluded" || r.account.is_empty() || r.currency.is_empty() {
                continue;
            }
            let d = &self.docs[r.source];
            // Conservative: export omits company and bank, so also catch collisions across companies.
            groups
                .entry((d.kind.clone(), norm(&r.account), norm(&r.currency)))
                .or_default()
                .push(r.id.clone());
        }
        let mut peers = HashMap::new();
        for ids in groups.values().filter(|v| v.len() > 1) {
            for id in ids {
                peers.insert(
                    id,
                    ids.iter().filter(|s| *s != id).cloned().collect::<Vec<_>>(),
                );
            }
        }
        for r in &mut self.rows {
            if let Some(p) = peers.remove(&r.id) {
                r.conflict = p
            }
        }
        crate::duplicates::classify(self);
    }
}
