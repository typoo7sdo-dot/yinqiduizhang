//! Explicit, month-local many-to-one reconciliations. Never synthesize a
//! bank record from a form or put the combination into identity memory.
use crate::{
    bank,
    engine::{err, Res},
    matching::{amount, bank_key, exact},
    month_end, norm,
    storage::Store,
    Record, Task,
};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

mod notes;
pub use notes::{extract, Allocation};
mod actions;
pub use actions::{apply, guard, verify_sources, withdraw, Link};
mod upgrade;
pub use upgrade::upgrade;
#[cfg(test)]
mod tests;

#[derive(Default, Serialize)]
pub struct Data {
    pub banks: Vec<Member>,
    pub forms: Vec<Member>,
    pub groups: Vec<Group>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Group {
    pub form_id: String,
    pub bank_ids: Vec<String>,
    pub note: String,
    pub confirmed: bool,
    pub warning: String,
}
#[derive(Debug, Serialize)]
pub struct Member {
    pub id: String,
    pub account: String,
    pub bank: String,
    pub company: String,
    pub currency: String,
    pub date: String,
    pub amount: String,
    pub opening: bool,
    pub report_date: String,
}

impl Member {
    fn same_scope(&self, other: &Self) -> bool {
        norm(&self.company) == norm(&other.company)
            && self.bank == other.bank
            && self.currency == other.currency
            && self.date == other.date
    }
}

pub fn linked(t: &Task, id: &str) -> bool {
    t.combined.iter().any(|l| l.contains(id))
}

fn member(t: &Task, r: &Record, cutoff: &str) -> Option<Member> {
    let d = t.docs.get(r.source)?;
    let account = norm(&r.account);
    let bank = bank_key(&r.bank);
    if !d.selected
        || !d.done
        || d.pending_replace
        || !d.error.is_empty()
        || !r.conflict.is_empty()
        || r.state == "excluded"
        || !matches!(d.kind.as_str(), "bank" | "form")
        || norm(&d.company).is_empty()
        || bank.is_empty()
        || r.journal.is_some()
        || account.contains(['*', '＊', '•', '…'])
        || account.contains("XXX")
        || !account.chars().any(|c| c.is_ascii_alphanumeric())
        || r.currency.len() != 3
        || !r.currency.bytes().all(|b| b.is_ascii_uppercase())
        || matches!(r.currency.as_str(), "UNK" | "XXX")
        || crate::manual::linked(t, &r.id)
        || crate::pairing::decided(t, &r.id)
    {
        return None;
    }
    let statement = d.kind == "bank";
    let opening = statement && r.layout == bank::ECOBANK_OPENING && r.state == "pending";
    let (date, value) = if opening {
        // A subsequent balance report is NOT a dated month-end statement.
        // This is only an offer to verify it, never an automatic adoption.
        let report = chrono::NaiveDate::parse_from_str(&r.report_date, "%Y-%m-%d").ok()?;
        let next_month = chrono::NaiveDate::parse_from_str(cutoff, "%Y-%m-%d")
            .ok()?
            .succ_opt()?;
        if report.format("%Y-%m").to_string() != next_month.format("%Y-%m").to_string()
            || r.issues.len() != 1
            || !r.date.is_empty()
            || r.account != r.raw_account
            || r.candidates.len() != 1
            || !r.amounts.first()?.is_empty()
            || !d.scanned.is_empty()
        {
            return None;
        }
        (cutoff, &r.candidates[0])
    } else {
        if !r.ready() || !crate::scope::valid_cutoff(t, r) {
            return None;
        }
        (r.date.as_str(), r.amounts.get(usize::from(!statement))?)
    };
    amount(value)?;
    Some(Member {
        id: r.id.clone(),
        account: r.account.clone(),
        company: d.company.clone(),
        bank,
        currency: r.currency.clone(),
        date: date.into(),
        amount: value.clone(),
        opening,
        report_date: r.report_date.clone(),
    })
}

pub fn data(t: &Task) -> Data {
    let mut result = Data::default();
    let Ok(end) = month_end(&t.month) else {
        return result;
    };
    let mut forms = Vec::new();
    for r in &t.rows {
        if let Some(v) = member(t, r, &end) {
            if t.docs[r.source].kind == "bank" {
                result.banks.push(v);
            } else {
                if let Some(allocation) = &r.allocation {
                    forms.push((result.forms.len(), allocation));
                }
                result.forms.push(v);
            }
        }
    }
    result
        .groups
        .extend(t.combined.iter().map(|l| l.group.clone()));
    for (index, allocation) in forms {
        let form = &result.forms[index];
        if linked(t, &form.id) {
            continue;
        }
        let mut g = Group {
            form_id: form.id.clone(),
            bank_ids: vec![],
            note: allocation.note.clone(),
            confirmed: false,
            warning: String::new(),
        };
        let mut seen = HashSet::new();
        let mut warnings = vec![];
        for part in &allocation.items {
            if !seen.insert(part.account.as_str()) {
                warnings.push(format!("备注中账号 {} 重复", part.account));
                continue;
            }
            if !part.currency.is_empty() && part.currency != form.currency {
                warnings.push(format!("账号 {} 的备注币种与调节表不同", part.account));
                continue;
            }
            let mut matches = result.banks.iter().filter(|b| {
                b.same_scope(form) && norm(&b.account) == part.account && !linked(t, &b.id)
            });
            let Some(b) = matches.next() else {
                warnings.push(format!("请补充或复核 {} 的银行原件", part.account));
                continue;
            };
            if matches.next().is_some() {
                warnings.push(format!("账号 {} 有多份银行原件", part.account));
                continue;
            }
            if amount(&b.amount) != amount(&part.amount) {
                warnings.push(format!("账号 {} 的原件金额与备注不符", part.account));
            }
            g.bank_ids.push(b.id.clone());
        }
        if !seen.contains(norm(&form.account).as_str()) {
            warnings.push("备注没有列出调节表主账号".into());
        }
        if warnings.is_empty() {
            if let Err(e) = validate_set(&result, form, &g.bank_ids) {
                warnings.push(e);
            }
        }
        g.warning = warnings.join("，");
        result.groups.push(g);
    }
    result
}

fn validate_set<'a>(data: &'a Data, form: &Member, ids: &[String]) -> Res<Vec<&'a Member>> {
    if ids.len() < 2 || ids.len() > data.banks.len() {
        return Err("请选择至少两个不同的银行账户".into());
    }
    let mut seen = HashSet::new();
    let mut list = vec![];
    for id in ids {
        let b = data
            .banks
            .iter()
            .find(|b| &b.id == id)
            .ok_or("未找到可用的银行原件，请先完成原件复核")?;
        if !b.same_scope(form) {
            return Err("仅能合并同公司、银行、币种和截止日的账户".into());
        }
        if !seen.insert(norm(&b.account)) {
            return Err("同一个账户不能重复计算".into());
        }
        if data
            .forms
            .iter()
            .any(|f| f.id != form.id && b.same_scope(f) && norm(&f.account) == norm(&b.account))
        {
            return Err(format!("账号 {} 已有单独的调节表，请先核实", b.account));
        }
        list.push(b);
    }
    if !seen.contains(&norm(&form.account)) {
        return Err("所选账户中须包含调节表主账号".into());
    }
    sum(list.iter().map(|b| b.amount.as_str())).ok_or("金额合计超出可用精度")?;
    Ok(list)
}

pub fn sum<'a>(values: impl Iterator<Item = &'a str>) -> Option<Decimal> {
    values
        .into_iter()
        .try_fold(Decimal::ZERO, |acc, v| exact(acc, amount(v)?, true))
}
