//! Monthly register. Identity and dates are copied, never balances or waivers.
use crate::{
    engine::{err, Res},
    matching::{self, Check, NextAction},
    month_end, norm,
    storage::{now, Store},
    Task,
};
use chrono::{Months, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
mod coverage;
mod draft;
pub(crate) use draft::discover;
mod history;
mod register;
pub use coverage::{is_waived, summarize, Summary};
pub(crate) use history::closed_before;
pub use register::read_register;
#[cfg(test)]
mod tests;

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Scope {
    pub confirmed: bool,
    pub confirmed_at: String,
    pub from_month: String,
    pub accounts: Vec<Account>,
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    pub id: String,
    pub company: String,
    pub bank: String,
    pub account: String,
    pub currency: String,
    pub opened: String,
    pub closed: String,
    pub waiver: String,
    pub waived_at: String,
    pub source: String,
}

fn parse_date(value: &str) -> Res<NaiveDate> {
    let d = NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .map_err(|_| format!("日期 {value} 无效，请按 YYYY-MM-DD 填写"))?;
    if d.to_string() != value || value < "1900-01-01" || value > "9999-12-31" {
        return Err(format!("日期 {value} 超出支持范围或格式有误"));
    }
    Ok(d)
}
impl Account {
    fn key(&self) -> [String; 4] {
        [
            norm(&self.company),
            matching::bank_key(&self.bank),
            norm(&self.account),
            norm(&self.currency),
        ]
    }
    fn active(&self, start: &str, end: &str) -> bool {
        (self.opened.is_empty() || self.opened.as_str() <= end)
            && (self.closed.is_empty() || self.closed.as_str() >= start)
    }
    fn validate(&mut self) -> Res<()> {
        for s in [
            &mut self.company,
            &mut self.bank,
            &mut self.account,
            &mut self.currency,
            &mut self.opened,
            &mut self.closed,
            &mut self.waiver,
        ] {
            *s = s.trim().to_owned();
            if s.len() > 1024 || s.chars().any(char::is_control) {
                return Err("字段过长或含有换行等特殊字符".into());
            }
        }
        self.currency.make_ascii_uppercase();
        if self.key().iter().any(String::is_empty)
            || matches!(self.account.as_str(), "-" | "—" | "－")
        {
            return Err("请填写子公司、银行、本地账号和币种".into());
        }
        if self.currency.len() != 3 || !self.currency.bytes().all(|b| b.is_ascii_uppercase()) {
            return Err("币种需为三位英文字母".into());
        }
        for date in [&self.opened, &self.closed] {
            if !date.is_empty() {
                parse_date(date)?;
            }
        }
        if !self.closed.is_empty() && self.opened > self.closed {
            return Err("销户日期不能早于启用日期".into());
        }
        if self.id.is_empty() {
            // Dates and waivers do not change identity.
            self.id = blake3::hash(self.key().join("\u{1f}").as_bytes()).to_hex()[..24].into();
        }
        Ok(())
    }
    fn from_check(c: &Check, source: String) -> Self {
        Self {
            company: c.company.clone(),
            bank: c.bank.clone(),
            account: c.account.clone(),
            currency: c.currency.clone(),
            source,
            ..Default::default()
        }
    }
}

fn validate_all(rows: &mut [Account]) -> Res<()> {
    let mut keys = HashSet::new();
    let mut ids = HashSet::new();
    for (i, a) in rows.iter_mut().enumerate() {
        a.validate().map_err(|e| format!("第 {} 项，{e}", i + 1))?;
        if !keys.insert(a.key()) || !ids.insert(a.id.clone()) {
            return Err(format!("第 {} 项重复，请核查公司、银行、账号及币种", i + 1));
        }
    }
    Ok(())
}

pub(crate) fn previous(month: &str) -> Res<String> {
    let start = parse_date(&format!("{month}-01"))?;
    Ok(start
        .checked_sub_months(Months::new(1))
        .ok_or("无效月份")?
        .format("%Y-%m")
        .to_string())
}

/// The only exception to the normal month end is a confirmed termination
/// date belonging to this exact local account, bank, subsidiary and currency.
pub fn valid_cutoff(task: &Task, row: &crate::Record) -> bool {
    let Ok(end) = month_end(&task.month) else {
        return false;
    };
    if row.date == end {
        return true;
    }
    if !task.scope.confirmed
        || row.date > end
        || row.date < format!("{}-01", task.month)
        || parse_date(&row.date).is_err()
    {
        return false;
    }
    let Some(doc) = task.docs.get(row.source) else {
        return false;
    };
    let key = [
        norm(&doc.company),
        matching::bank_key(&row.bank),
        norm(&row.account),
        norm(&row.currency),
    ];
    if key.iter().any(String::is_empty) {
        return false;
    }
    task.scope
        .accounts
        .iter()
        .any(|a| a.closed == row.date && a.opened <= row.date && a.key() == key)
}

pub fn seed(store: &Store, t: &mut Task) -> Res<()> {
    if t.closing.closed
        || t.scope.confirmed
        || !t.scope.accounts.is_empty()
        || !t.scope.from_month.is_empty()
    {
        return Ok(());
    }
    if let Some((period, accounts)) = history::latest(store, &t.month)? {
        t.scope.from_month = period;
        let first = format!("{}-01", t.month);
        for mut a in accounts {
            if !a.closed.is_empty() && a.closed < first {
                continue;
            }
            a.waiver.clear();
            a.waived_at.clear();
            a.source = format!("沿用 {}", t.scope.from_month);
            t.scope.accounts.push(a);
        }
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum Action {
    Adopt {
        ids: Vec<String>,
    },
    Defer {
        id: String,
        deferred: bool,
    },
    Import {
        accounts: Vec<Account>,
    },
    Upsert {
        account: Account,
    },
    Remove {
        id: String,
    },
    Confirm {
        #[serde(default)]
        include: Vec<String>,
    },
    Reopen {
        reason: String,
    },
}
pub fn apply(store: &Store, task: &mut Task, payload: serde_json::Value) -> Res<()> {
    let action: Action = serde_json::from_value(payload).map_err(err)?;
    if task.closing.closed {
        return Err("请先重开本月核对".into());
    }
    let mut scope = task.scope.clone();
    let mut deferred = task.deferred_accounts.clone();
    if scope.confirmed && !matches!(action, Action::Reopen { .. }) {
        return Err("清单已核定，请先更正范围".into());
    }
    let today = now()[..10].to_owned();
    match action {
        Action::Reopen { reason } => {
            if !scope.confirmed || reason.trim().is_empty() {
                return Err("请先说明更正原因".into());
            }
            scope.confirmed = false;
            scope.confirmed_at.clear();
        }
        Action::Adopt { ids } => scope.accounts.extend(draft::selected(store, task, ids)?),
        Action::Defer { id, deferred: hold } => {
            if !draft::current(store, task)?
                .iter()
                .any(|a| a.account.id == id && a.deferred != hold)
            {
                return Err("账户候选已变化，请重新查看".into());
            }
            if hold {
                deferred.insert(id);
            } else {
                deferred.remove(&id);
            }
        }
        Action::Import { mut accounts } => {
            if accounts.is_empty() {
                return Err("账户台账为空".into());
            }
            for a in &mut accounts {
                a.id.clear();
                a.waiver.clear();
                a.waived_at.clear();
                a.source = "Excel 台账".into();
            }
            validate_all(&mut accounts)?;
            let existing = scope
                .accounts
                .iter()
                .map(|a| (a.key(), a))
                .collect::<std::collections::HashMap<_, _>>();
            let mut add = vec![];
            for (n, a) in accounts.into_iter().enumerate() {
                if let Some(old) = existing.get(&a.key()) {
                    if a.opened != old.opened || a.closed != old.closed {
                        return Err(format!(
                            "台账第 {} 项已存在且日期不同。请先核对并更正已有记录。",
                            n + 1
                        ));
                    }
                } else {
                    add.push(a)
                }
            }
            if add.is_empty() {
                return Err("台账中的账户已在清单中".into());
            }
            scope.accounts.extend(add);
        }
        Action::Upsert { mut account } => {
            account.waiver = account.waiver.trim().to_owned();
            account.waived_at = if account.waiver.is_empty() {
                String::new()
            } else {
                today
            };
            account.source = "手工维护".into();
            if account.id.is_empty() {
                scope.accounts.push(account)
            } else {
                let old = scope
                    .accounts
                    .iter_mut()
                    .find(|a| a.id == account.id)
                    .ok_or("需要编辑的账户已不存在")?;
                if old.waiver == account.waiver && account.key() == old.key() {
                    account.waived_at = old.waived_at.clone()
                }
                if old.key() != account.key() {
                    // A correction must not silently re-add the original spelling at confirmation.
                    let mut previous = old.clone();
                    previous.id.clear();
                    previous.validate()?;
                    deferred.insert(previous.id);
                    account.id.clear();
                }
                *old = account;
            }
        }
        Action::Remove { id } => {
            let i = scope
                .accounts
                .iter()
                .position(|a| a.id == id)
                .ok_or("清单中没有该账户")?;
            let mut removed = scope.accounts.remove(i);
            // An edited record may retain its original ID. Defer the actual current key.
            removed.id.clear();
            removed.validate()?;
            deferred.insert(removed.id);
        }
        Action::Confirm { include } => {
            if !include.is_empty() {
                scope
                    .accounts
                    .extend(draft::selected(store, task, include)?);
            }
            if scope.accounts.is_empty() {
                return Err("请先添加账户并核对清单".into());
            }
            scope.confirmed = true;
            scope.confirmed_at = now();
        }
    }
    validate_all(&mut scope.accounts)?;
    task.deferred_accounts = deferred;
    task.scope = scope;
    Ok(())
}
