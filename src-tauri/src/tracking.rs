//! Follow-up ledger. Suggestions read verified form subtotals. No operation in
//! this module changes a balance, a form adjustment or a reconciliation result.
use crate::{
    engine::{err, Res},
    matching::{self, amount, Check},
    norm,
    storage::Store,
    Task,
};
use chrono::{Local, NaiveDate};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Tracking {
    pub prior: String,
    pub items: Vec<Item>,
    // None identifies legacy tasks where local edits cannot be distinguished
    // from inherited items. Some(empty) is an explicitly empty carry.
    pub baseline: Option<BTreeMap<String, String>>,
    // Item ID and this month's allocation key. Keep the review request in
    // the affected month, even if next month's ledger has already been seeded.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub pending: BTreeSet<(String, String)>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Source {
    pub key: String,
    pub month: String,
    pub form: String,
    pub location: String,
    pub company: String,
    pub bank: String,
    pub account: String,
    pub currency: String,
    pub direction: usize,
    pub total: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub source: Source,
    pub amount: String,
    pub left: String,
    pub first: String,
    pub detail: String,
    pub owner: String,
    pub plan: String,
    pub links: Vec<Link>,
    pub payments: Vec<Payment>,
    pub voided: String,
    // Do not change fingerprints of earlier untouched carryovers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reviews: Vec<SourceReview>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SourceReview {
    pub previous: Source,
    pub replacement: Option<Source>,
    pub evidence: String,
    pub at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Link {
    pub source: Source,
    pub amount: String,
    pub evidence: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Payment {
    pub date: String,
    pub month: String,
    pub amount: String,
    pub evidence: String,
}

impl Item {
    fn open(&self) -> bool {
        self.voided.is_empty() && amount(&self.left) != Some(Decimal::ZERO)
    }

    fn independent(&self, key: &str) -> bool {
        self.reviews
            .iter()
            .any(|r| r.previous.key == key && r.replacement.is_none())
    }

    fn allocations(&self) -> impl Iterator<Item = (&Source, &String)> {
        std::iter::once((&self.source, &self.amount))
            .chain(self.links.iter().map(|l| (&l.source, &l.amount)))
            .filter(|(s, _)| !self.independent(&s.key))
    }
}

pub(crate) fn affected(t: &Task, forms: &HashSet<String>) -> BTreeSet<(String, String)> {
    let mut pending = BTreeSet::new();
    for item in t.tracking.items.iter().filter(|i| i.voided.is_empty()) {
        for (s, _) in item.allocations() {
            if s.month == t.month && forms.contains(&s.form) {
                pending.insert((item.id.clone(), s.key.clone()));
            }
        }
    }
    pending
}

#[derive(Default, Debug, Serialize)]
pub struct Summary {
    pub open: usize,
    pub overdue: usize,
    pub unassigned: usize,
    pub carried: usize,
    pub late: Vec<String>,
    pub repeated: Vec<String>,
    pub absent: Vec<String>,
    pub changed: Vec<String>,
    pub changes: Vec<SourceChange>,
    pub suggestions: Vec<Suggestion>,
}

#[derive(Debug, Serialize)]
pub struct SourceChange {
    pub id: String,
    pub source: Source,
    pub amount: String,
    pub choices: Vec<Source>,
    pub waiting: bool,
}

#[derive(Debug, Serialize)]
pub struct Suggestion {
    pub source: Source,
    pub remaining: String,
    pub candidates: Vec<String>,
    pub held: bool,
}

pub fn seed(store: &Store, t: &mut Task) -> Res<()> {
    if t.tracking.baseline.is_some() || !t.tracking.prior.is_empty() || !t.tracking.items.is_empty()
    {
        return Ok(());
    }
    let prior = crate::monthly::predecessor(store, &t.month)?;
    refresh_prior(t, prior.as_ref());
    Ok(())
}

fn fingerprint(item: &Item) -> String {
    blake3::hash(&serde_json::to_vec(item).expect("serializable tracking item"))
        .to_hex()
        .to_string()
}

fn open_items(prior: Option<&Task>) -> impl Iterator<Item = &Item> {
    prior
        .into_iter()
        .flat_map(|p| p.tracking.items.iter())
        .filter(|item| item.open())
}

fn fingerprints(prior: Option<&Task>) -> BTreeMap<String, String> {
    open_items(prior)
        .map(|item| (item.id.clone(), fingerprint(item)))
        .collect()
}

/// Only a change to the set or contents of outstanding items invalidates the
/// carry. Changing the selected task ID, its timestamps, or its order does not.
pub fn prior_changed(t: &Task, prior: Option<&Task>) -> bool {
    let incoming = fingerprints(prior);
    if let Some(last) = &t.tracking.baseline {
        return *last != incoming;
    }
    // For legacy ledgers require confirmation if any carried item disagrees.
    // Never use the current month's new entries to infer the old baseline.
    let legacy: BTreeMap<_, _> = t
        .tracking
        .items
        .iter()
        .filter(|i| i.source.month != t.month && i.open())
        .map(|i| (i.id.clone(), fingerprint(i)))
        .collect();
    legacy != incoming
}

/// Merge an explicitly acknowledged predecessor into the current ledger.
/// Locally edited or unprovable rows win, including locally recorded payments.
pub fn refresh_prior(t: &mut Task, prior: Option<&Task>) {
    let incoming: BTreeMap<_, _> = open_items(prior).map(|i| (i.id.as_str(), i)).collect();
    let last = t.tracking.baseline.as_ref();
    let mut present = HashSet::new();
    t.tracking.items.retain_mut(|item| {
        let untouched = item.source.month != t.month
            && last
                .and_then(|m| m.get(&item.id))
                .is_some_and(|original| original == &fingerprint(item));
        if untouched && prior.is_some() {
            // An absent predecessor is not proof that a particular item
            // cleared. A present predecessor with that item closed is.
            let Some(replacement) = incoming.get(item.id.as_str()) else {
                return false;
            };
            *item = (*replacement).clone();
        }
        present.insert(item.id.clone());
        true
    });
    for item in open_items(prior) {
        if present.insert(item.id.clone()) {
            t.tracking.items.push(item.clone())
        }
    }
    t.tracking.prior = prior.map(|p| p.id.clone()).unwrap_or_default();
    t.tracking.baseline = Some(fingerprints(prior));
}

fn direction_matches(a: &Source, b: &Source) -> bool {
    a.direction == b.direction
        && norm(&a.account) == norm(&b.account)
        && norm(&a.company) == norm(&b.company)
        && matching::bank_key(&a.bank) == matching::bank_key(&b.bank)
        && a.currency == b.currency
}

fn proposals(t: &Task, checks: &[Check]) -> Vec<Source> {
    let mut all = vec![];
    for c in checks.iter().filter(|c| c.passed() && c.forms.len() == 1) {
        let Some(row) = t.rows.iter().find(|r| r.id == c.forms[0]) else {
            continue;
        };
        let Some(doc) = t.docs.get(row.source) else {
            continue;
        };
        for (direction, v) in c.adjustments.iter().take(4).enumerate() {
            let Some(n) = amount(v).filter(|a| *a > Decimal::ZERO) else {
                continue;
            };
            let total = n.normalize().to_string();
            let identity = (
                &t.month,
                &row.id,
                &doc.hash,
                row.page,
                row.end_page,
                &c.company,
                &c.bank,
                &c.account,
                &c.currency,
                &c.date,
                direction,
                &total,
            );
            let key = blake3::hash(&serde_json::to_vec(&identity).expect("source identity"))
                .to_hex()
                .to_string();
            all.push(Source {
                key,
                month: t.month.clone(),
                form: row.id.clone(),
                location: c.form_source.clone(),
                company: c.company.clone(),
                bank: c.bank.clone(),
                account: c.account.clone(),
                currency: c.currency.clone(),
                direction,
                total,
            });
        }
    }
    all
}

// rust_decimal can otherwise silently round the result of subtracting two
// values of very different magnitudes. Refuse an unrepresentable remainder.
fn subtract(left: Decimal, v: Decimal) -> Res<Decimal> {
    if v <= Decimal::ZERO || v > left {
        return Err("请输入大于零且不超过剩余金额的原币金额".into());
    }
    let rest = left.checked_sub(v).ok_or("金额超出可精确计算范围")?;
    let scale = left.scale().max(v.scale());
    let aligned = |n: Decimal| {
        n.mantissa()
            .checked_mul(10_i128.pow(scale - n.scale()))
            .ok_or("请检查金额精度")
    };
    if aligned(left)?.checked_sub(aligned(v)?) != Some(aligned(rest)?) {
        return Err("金额精度过高，无法准确保留余额".into());
    }
    Ok(rest)
}

pub fn summarize(t: &Task, checks: &[Check]) -> Summary {
    let mut out = Summary::default();
    let today = Local::now().date_naive().to_string();
    let sources = proposals(t, checks);
    // While a replacement is merely proposed, the old evidence is suspended,
    // not discarded. Do not offer to detach a valid allocation prematurely.
    let suspended: HashSet<_> = t
        .rows
        .iter()
        .filter(|r| t.docs[r.source].selected && t.docs[r.source].pending_replace)
        .map(|r| &r.id)
        .collect();
    let waiting: HashSet<_> = checks
        .iter()
        .filter(|c| {
            c.forms
                .iter()
                .chain(&c.banks)
                .any(|id| suspended.contains(id))
        })
        .flat_map(|c| &c.forms)
        .collect();
    for item in t.tracking.items.iter().filter(|i| i.voided.is_empty()) {
        // Include paid entries and allocations against prior-month items.
        // Neither a payment nor a new statement proves the old source valid.
        let start = out.changes.len();
        for (s, amount) in item.allocations().filter(|(s, _)| s.month == t.month) {
            if t.tracking
                .pending
                .contains(&(item.id.clone(), s.key.clone()))
                || !sources.iter().any(|active| active.key == s.key)
            {
                out.changes.push(SourceChange {
                    id: item.id.clone(),
                    source: s.clone(),
                    amount: amount.clone(),
                    choices: vec![],
                    waiting: waiting.contains(&s.form),
                });
            }
        }
        if out.changes.len() != start {
            out.changed.push(item.id.clone());
        }
        if !item.open() {
            continue;
        }
        out.open += 1;
        if item.owner.trim().is_empty() || date(&item.plan).is_err() {
            out.unassigned += 1
        } else if item.plan < today {
            out.late.push(item.id.clone());
        }
        if item.source.month != t.month {
            out.carried += 1;
            if sources.iter().any(|s| direction_matches(&item.source, s)) {
                out.repeated.push(item.id.clone())
            } else {
                out.absent.push(item.id.clone())
            }
        }
    }
    out.overdue = out.late.len();
    for source in sources {
        let mut remaining = amount(&source.total).unwrap();
        let mut candidates = vec![];
        for item in t.tracking.items.iter().filter(|i| i.voided.is_empty()) {
            let allocated = item
                .allocations()
                .find(|(s, _)| {
                    s.key == source.key
                        && !t
                            .tracking
                            .pending
                            .contains(&(item.id.clone(), s.key.clone()))
                })
                .map(|(_, v)| v);
            if let Some(val) = allocated {
                if let Some(next) = amount(val).and_then(|a| subtract(remaining, a).ok()) {
                    remaining = next
                }
            } else if item.source.month != t.month
                && item.open()
                && !item.independent(&source.key)
                && !out.changed.contains(&item.id)
                && direction_matches(&item.source, &source)
            {
                candidates.push(item.id.clone());
            }
        }
        if !remaining.is_zero() {
            // Do not count or offer the same new subtotal twice. Resolve the
            // previous allocation before registering a similar new suggestion.
            let mut held = false;
            for change in out
                .changes
                .iter_mut()
                .filter(|c| direction_matches(&c.source, &source))
            {
                held = true;
                let already_linked =
                    t.tracking
                        .items
                        .iter()
                        .filter(|i| i.id == change.id)
                        .any(|i| {
                            i.independent(&source.key)
                                || (change.source.key != source.key
                                    && i.allocations().any(|(s, _)| s.key == source.key))
                        });
                if !already_linked
                    && amount(&change.amount).is_some_and(|v| subtract(remaining, v).is_ok())
                {
                    change.choices.push(source.clone());
                }
            }
            out.suggestions.push(Suggestion {
                source,
                remaining: remaining.normalize().to_string(),
                candidates,
                held,
            });
        }
    }
    let available = out.suggestions.iter().filter(|s| !s.held).count();
    out.open += available;
    out.unassigned += available;
    out
}

fn date(value: &str) -> Res<NaiveDate> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .ok()
        .filter(|v| v.to_string() == value)
        .ok_or_else(|| "请填写有效日期".into())
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Input {
    action: String,
    id: String,
    key: String,
    owner: String,
    plan: String,
    first: String,
    detail: String,
    amount: String,
    date: String,
    evidence: String,
    replacement: String,
}

pub fn apply(_store: &Store, t: &mut Task, payload: serde_json::Value) -> Res<()> {
    let p: Input = serde_json::from_value(payload).map_err(err)?;
    let evidence = p.evidence.trim().to_string();
    let owner = p.owner.trim().to_string();
    if matches!(p.action.as_str(), "register" | "assign") {
        if owner.is_empty() {
            return Err("请填写跟进负责人".into());
        }
        date(&p.plan)?;
    }
    if matches!(
        p.action.as_str(),
        "link" | "clear" | "void" | "verify_source"
    ) && evidence.is_empty()
    {
        return Err("请填写凭证号、银行入账原文或核实说明".into());
    }
    if p.action == "verify_source" {
        if t.closing.closed {
            return Err("本月已月结，请先确认重开本月".into());
        }
        let change = summarize(t, &matching::reconcile(t))
            .changes
            .into_iter()
            .find(|c| c.id == p.id && c.source.key == p.key)
            .ok_or("待核实来源已变化，请刷新")?;
        if change.waiting {
            return Err("原件待换新，请先在文件清单替换或确认继续使用旧版".into());
        }
        let replacement = if p.replacement == "independent" {
            None
        } else {
            Some(
                change
                    .choices
                    .into_iter()
                    .find(|s| s.key == p.replacement)
                    .ok_or("请选择同一账户、币种和方向且可用金额足够的小计，或明确独立保留")?,
            )
        };
        let item = t
            .tracking
            .items
            .iter_mut()
            .find(|i| i.id == p.id)
            .ok_or("未找到原事项")?;
        let target = if item.source.key == p.key {
            &mut item.source
        } else {
            &mut item
                .links
                .iter_mut()
                .find(|l| l.source.key == p.key)
                .ok_or("原关联已变化")?
                .source
        };
        if let Some(s) = &replacement {
            *target = s.clone();
        }
        item.reviews.push(SourceReview {
            previous: change.source,
            replacement,
            evidence,
            at: crate::storage::now(),
        });
        t.tracking.pending.remove(&(p.id, p.key));
        return Ok(());
    }
    if p.action == "clear"
        && summarize(t, &matching::reconcile(t))
            .changed
            .contains(&p.id)
    {
        return Err("未达来源已变化，请重新核实后再核销".into());
    }
    if matches!(p.action.as_str(), "register" | "link") {
        let s = summarize(t, &matching::reconcile(t))
            .suggestions
            .into_iter()
            .find(|s| !s.held && s.source.key == p.key)
            .ok_or("调节项目已变更或已登记完毕")?;
        let n = amount(&p.amount).ok_or("请核对本次登记金额")?;
        let rest = subtract(amount(&s.remaining).ok_or("待登记金额无效")?, n)?;
        let value = n.normalize().to_string();
        if p.action == "link" {
            if !s.candidates.contains(&p.id) {
                return Err("只能关联同账户同币种同方向的上月未结事项".into());
            }
            let old = t
                .tracking
                .items
                .iter_mut()
                .find(|i| i.id == p.id)
                .ok_or("记录不存在")?;
            subtract(amount(&old.left).ok_or("余额无效")?, n)?;
            old.links.push(Link {
                source: s.source,
                amount: value,
                evidence,
            });
            return Ok(());
        }
        let detail = p.detail.trim().to_string();
        if detail.is_empty() {
            if !p.first.is_empty() || !rest.is_zero() {
                return Err("缺少逐笔凭证时请按剩余小计汇总登记，勿推算交易日期".into());
            }
        } else if date(&p.first)? > date(&crate::month_end(&t.month)?)? {
            return Err("首次出现日不可晚于本期末".into());
        } else if p.plan < p.first {
            return Err("跟进日不能早于首次出现日".into());
        }
        // Removing settled carryovers can make the current length an index
        // already used by a detail row of the same form.
        let mut index = t.tracking.items.len();
        let id = loop {
            let id = format!("{}:{index}", s.source.key);
            if !t.tracking.items.iter().any(|i| i.id == id) {
                break id;
            }
            index += 1;
        };
        t.tracking.items.push(Item {
            id,
            source: s.source,
            amount: value.clone(),
            left: value,
            first: p.first,
            detail,
            owner,
            plan: p.plan,
            links: vec![],
            payments: vec![],
            voided: String::new(),
            reviews: vec![],
        });
        return Ok(());
    }
    let i = t
        .tracking
        .items
        .iter_mut()
        .find(|i| i.id == p.id && i.open())
        .ok_or("事项已结束或不存在")?;
    match p.action.as_str() {
        "assign" => {
            if !i.first.is_empty() && p.plan < i.first {
                return Err("跟进日不能早于首次出现日".into());
            }
            i.owner = owner;
            i.plan = p.plan;
        }
        "void" if i.source.month == t.month && i.payments.is_empty() => {
            t.tracking.pending.retain(|(id, _)| id != &p.id);
            i.voided = evidence;
        }
        "clear" => {
            let when = date(&p.date)?;
            let cutoff = date(&crate::month_end(&i.source.month)?)?;
            if when <= cutoff || when > Local::now().date_naive() {
                return Err("核销凭证日期应在首次未达月末之后且不晚于今天".into());
            }
            if i.payments
                .iter()
                .any(|v| v.date == p.date && v.evidence == evidence)
            {
                return Err("该日的同一凭证已用于此事项，不能重复核销".into());
            }
            let n = amount(&p.amount).ok_or("请核对核销金额")?;
            let new = subtract(amount(&i.left).ok_or("原币余额无效")?, n)?;
            i.left = new.normalize().to_string();
            i.payments.push(Payment {
                month: t.month.clone(),
                date: p.date,
                amount: n.normalize().to_string(),
                evidence,
            });
        }
        _ => return Err("当前事项不能执行此操作".into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests;
