//! The link associates two records for this month. Optional identity memory
//! belongs to the project and cannot transfer a balance or period.
//! Suggestions have no effect on grouping, balances, rules or source approval.
use crate::{
    engine::{err, Res},
    matching, norm, scope,
    storage::{now, Store},
    Record, Task,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
mod recommend;
#[cfg(test)]
mod tests;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Link {
    pub bank_id: String,
    pub form_id: String,
    pub account: String,
    pub bank: String,
    pub currency: String,
    pub date: String,
    pub note: String,
    pub at: String,
    pub state: String,
    pub original_bank: Record,
    pub original_form: Record,
    /// Reproduce the exact confirmed row on undo. Later edits must survive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    adopted_available: Option<String>,
    bank_hash: String,
    form_hash: String,
    company: String,
}

#[derive(Serialize)]
pub struct Recommendation {
    pub bank_id: String,
    pub form_id: String,
    pub reason: String,
}
#[derive(Serialize, Default)]
pub struct Data {
    pub hints: Vec<crate::memory::Hint>,
    pub remembered: Vec<crate::memory::Pair>,
    pub banks: Vec<String>,
    pub forms: Vec<String>,
    pub recommendations: Vec<Recommendation>,
    pub links: Vec<Link>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Action {
    remember: bool,
    action: String,
    bank_id: String,
    form_id: String,
    account: String,
    bank: String,
    currency: String,
    date: String,
    note: String,
    identity_verified: bool,
    period_verified: bool,
}

impl Link {
    pub(crate) fn touches(&self, indices: &[usize]) -> bool {
        indices.contains(&self.original_bank.source) || indices.contains(&self.original_form.source)
    }

    fn side(&self, t: &Task, bank: bool) -> Option<usize> {
        let (r, hash, kind) = if bank {
            (&self.original_bank, &self.bank_hash, "bank")
        } else {
            (&self.original_form, &self.form_hash, "form")
        };
        let i = t.rows.iter().position(|v| v.id == r.id)?;
        let row = &t.rows[i];
        let doc = t.docs.get(row.source)?;
        if doc.kind != kind
            || !doc.selected
            || !doc.done
            || &doc.hash != hash
            || norm(&doc.company) != self.company
            || row.source != r.source
            || row.page != r.page
            || row.end_page != r.end_page
            || row.state == "excluded"
        {
            return None;
        }
        if self.state == "linked" {
            if row.bank != self.bank
                || row.account != self.account
                || row.currency != self.currency
                || row.date != self.date
            {
                return None;
            }
        } else if row != r {
            return None;
        }
        Some(i)
    }

    pub(crate) fn current(&self, t: &Task) -> bool {
        self.side(t, true).is_some() && self.side(t, false).is_some()
    }

    fn assign(&self, r: &mut Record) {
        if let Some(value) = &self.adopted_available {
            if r.id == self.bank_id {
                r.amounts = vec![value.clone()];
                r.blanks = vec![false];
                r.state = "confirmed".into();
            }
        }
        if self.account != r.account
            || self.bank != r.bank
            || self.date != r.date
            || self.currency != r.currency
        {
            r.bank = self.bank.clone();
            r.account = self.account.clone();
            r.date = self.date.clone();
            r.currency = self.currency.clone();
            // Never apply a previous manual journal to a corrected identity.
            r.journal = None;
            r.memory_note.clear();
            r.journal_evidence.clear();
            r.journal_note.clear();
            r.adjustments_confirmed = false;
        }
    }

    fn restore(&self, r: &mut Record, original: &Record) {
        let mut old = original.clone();
        self.assign(&mut old);
        // Ignore regenerated conflict pointers when comparing later edits.
        old.conflict = r.conflict.clone();
        old.conflict_kind = r.conflict_kind.clone();
        if old == *r {
            *r = original.clone();
        } else if old.account != original.account
            || old.bank != original.bank
            || old.currency != original.currency
            || old.date != original.date
        {
            // Reviewers may have fixed the amount after matching. Keep that
            // correction and its note, but recheck them against the original identity.
            r.account = original.account.clone();
            r.bank = original.bank.clone();
            r.date = original.date.clone();
            r.currency = original.currency.clone();
            r.journal = original.journal.clone();
            r.memory_note = original.memory_note.clone();
            r.journal_evidence = original.journal_evidence.clone();
            r.journal_note = original.journal_note.clone();
            r.adjustments_confirmed = false;
            r.state = "pending".into();
            r.issues
                .push("手工匹配已解除，请按原账号复核更正后的记录".into());
        }
    }
}

pub fn linked(t: &Task, id: &str) -> bool {
    t.manual_links
        .iter()
        .any(|l| l.state == "linked" && (l.bank_id == id || l.form_id == id))
}

pub fn guard(t: &Task) -> Res<()> {
    if t.manual_links
        .iter()
        .any(|l| l.state == "linked" && !l.current(t))
    {
        return Err(
            "该记录已手工匹配，请先在「账户核对 → 手工匹配」中解除，再更正身份、页码或排除记录"
                .into(),
        );
    }
    Ok(())
}

fn single(t: &Task, checks: &[matching::Check]) -> (Vec<String>, Vec<String>) {
    let mut banks = Vec::new();
    let mut forms = Vec::new();
    // A complete allocation already has a dedicated confirmation flow.
    // Do not propose one of its members for an unrelated one-to-one link.
    let combined = crate::combined::data(t);
    let reserved: HashSet<&str> = combined
        .groups
        .iter()
        .filter(|g| g.warning.is_empty())
        .flat_map(|g| g.bank_ids.iter().chain([&g.form_id]))
        .map(String::as_str)
        .collect();
    let rows: std::collections::HashMap<_, _> = t.rows.iter().map(|r| (r.id.as_str(), r)).collect();
    for c in checks {
        let (id, dest) = match (c.banks.as_slice(), c.forms.as_slice()) {
            ([id], []) => (id, &mut banks),
            ([], [id]) => (id, &mut forms),
            _ => continue,
        };
        let Some(r) = rows.get(id.as_str()) else {
            continue;
        };
        let d = &t.docs[r.source];
        if !reserved.contains(id.as_str())
            && d.selected
            && d.done
            && d.error.is_empty()
            && !norm(&d.company).is_empty()
            && r.conflict.is_empty()
            && !linked(t, id)
        {
            dest.push(id.clone());
        }
    }
    (banks, forms)
}
pub fn view(t: &Task, checks: &[matching::Check]) -> Data {
    let (banks, forms) = single(t, checks);
    let mut links = t.manual_links.clone();
    let mut skipped = HashSet::new();
    for link in &mut links {
        if !link.current(t) {
            link.state = "stale".into();
        }
        if link.state == "deferred" {
            skipped.insert((link.bank_id.clone(), link.form_id.clone()));
        }
    }
    links.reverse();
    let recommendations = recommend::rank(t, &banks, &forms, &skipped);
    Data {
        banks,
        forms,
        links,
        recommendations,
        ..Default::default()
    }
}

fn valid_text(s: &str) -> bool {
    !s.is_empty() && s.chars().count() <= 255 && !s.chars().any(char::is_control)
}

fn validate(t: &Task, link: &Link, op: &Action) -> Res<()> {
    if !op.identity_verified || !op.period_verified {
        return Err("请核实两份资料属于同一账户，并确认账期覆盖截止日".into());
    }
    if !valid_text(&link.bank)
        || matching::bank_key(&link.bank).is_empty()
        || !valid_text(&link.account)
        || link.account.contains(['*', '＊', '•', '…'])
        || norm(&link.account).contains("XXX")
        || !link.account.chars().any(|x| x.is_ascii_alphanumeric())
    {
        return Err("请核实开户银行和完整的本地收付款账号".into());
    }
    if link.currency.len() != 3
        || !link.currency.bytes().all(|b| b.is_ascii_uppercase())
        || matches!(link.currency.as_str(), "XXX" | "UNK")
    {
        return Err("请核实三位币种代码".into());
    }
    if link.note.chars().count() > 1000 {
        return Err("核实说明不能超过 1000 字".into());
    }
    for r in [&link.original_bank, &link.original_form] {
        if !r.currency.trim().is_empty() && norm(&r.currency) != link.currency {
            return Err("币种不同，请先核实原件币种".into());
        }
        if !r.date.is_empty() && r.date != t.month && !r.date.starts_with(&format!("{}-", t.month))
        {
            return Err("原件不在当前账期，请先核实原件的截止日期".into());
        }
        if link.note.is_empty()
            && (norm(&r.account) != norm(&link.account)
                || norm(&r.bank) != norm(&link.bank)
                || norm(&r.currency) != link.currency
                || r.date != link.date)
        {
            return Err("原件字段缺失或写法不同，请填写账户归属及截止日的核实依据".into());
        }
        let mut checked = r.clone();
        link.assign(&mut checked);
        if !scope::valid_cutoff(t, &checked) {
            return Err("截止日期须为本月月末或该账户已核定的当月销户日".into());
        }
    }
    if t.rows.iter().any(|r| {
        r.id != link.bank_id
            && r.id != link.form_id
            && r.state != "excluded"
            && norm(&r.account) == norm(&link.account)
            && norm(&r.currency) == link.currency
    }) {
        return Err("该账号及币种还存在其他记录，请先处理重复或冲突".into());
    }
    Ok(())
}

fn clear_to_change(store: &Store, t: &Task, link: &Link) -> Res<()> {
    for id in [&link.bank_id, &link.form_id] {
        if store.read_draft(&t.id, id)?.is_some() {
            return Err("这组资料有未提交的复核草稿，请先保存或撤销草稿".into());
        }
    }
    Ok(())
}

// Keep the original sides available until both the catalogue reference and
// any identity copied onto the surviving document have been rolled back.
fn unlink(store: &Store, t: &mut Task, index: usize) -> Res<()> {
    let link = t.manual_links.remove(index);
    if link.state == "linked" {
        crate::memory::forget_link(store, t, &link)?;
        for (bank, original) in [(true, &link.original_bank), (false, &link.original_form)] {
            if let Some(i) = link.side(t, bank) {
                link.restore(&mut t.rows[i], original);
            }
        }
    }
    Ok(())
}

pub(crate) fn withdraw(store: &Store, t: &mut Task, indices: &[usize]) -> Res<()> {
    for index in (0..t.manual_links.len()).rev() {
        let link = &t.manual_links[index];
        if link.touches(indices) {
            store.log(&t.id, "撤下原件解除手工匹配", link)?;
            unlink(store, t, index)?;
        }
    }
    Ok(())
}

// monthly::apply already owns the write transaction, log and task revision.
pub fn apply(store: &Store, t: &mut Task, payload: serde_json::Value) -> Res<()> {
    if t.closing.closed {
        return Err("本月已完成核对，请先重开本月".into());
    }
    let op: Action = serde_json::from_value(payload).map_err(err)?;
    let prior = t
        .manual_links
        .iter()
        .position(|p| p.bank_id == op.bank_id && p.form_id == op.form_id);
    if op.action == "remember" {
        let link = &t.manual_links[prior.ok_or("匹配记录已变更，请刷新")?];
        clear_to_change(store, t, link)?;
        return crate::memory::remember(store, t, link);
    }
    if op.action == "undo" {
        let index = prior.ok_or("手工匹配记录已变更，请刷新")?;
        let link = &t.manual_links[index];
        if link.state == "linked" {
            clear_to_change(store, t, link)?;
        }
        unlink(store, t, index)?;
        t.conflicts();
        return Ok(());
    }
    if !matches!(op.action.as_str(), "link" | "defer") {
        return Err("未知手工匹配操作".into());
    }
    if prior.is_some() {
        return Err("该组合已有决定，请先解除或恢复".into());
    }
    let (banks, forms) = single(t, &matching::reconcile(t));
    if !banks.contains(&op.bank_id) || !forms.contains(&op.form_id) {
        return Err("仅能选择当前月份未匹配、没有冲突的一条对账单和一条调节表".into());
    }
    associate(store, t, op, None)
}

// Only called for a fresh server-side proposal after explicit review.
// Keep the same reversible reference to both originals as a manual pairing.
pub(crate) fn accept_intraday(store: &Store, t: &mut Task, check: &matching::Check) -> Res<()> {
    let p = check
        .intraday
        .as_ref()
        .filter(|p| p.agrees)
        .ok_or("请单独核实有差异的余额")?;
    let ([bank], [form]) = (check.banks.as_slice(), check.forms.as_slice()) else {
        return Err("同一账户的原件不唯一".into());
    };
    let note = format!("按完整账号自动配对，已核实 {} 日间报告可用余额 {} 可作为 {} 月末账面余额，币种和截止日来自调节表", p.report_date, p.available, check.date);
    associate(
        store,
        t,
        Action {
            bank_id: bank.clone(),
            form_id: form.clone(),
            action: "link".into(),
            account: check.account.clone(),
            bank: check.bank.clone(),
            currency: check.currency.clone(),
            date: check.date.clone(),
            note,
            identity_verified: true,
            period_verified: true,
            remember: false,
        },
        Some(p.available.clone()),
    )?;
    let row = t
        .rows
        .iter()
        .find(|r| &r.id == bank)
        .ok_or("找不到银行对账单")?;
    if !row.errors(&t.month, "bank").is_empty() || !row.ready() {
        return Err("请单独核实该账户原件".into());
    }
    Ok(())
}

fn associate(
    store: &Store,
    t: &mut Task,
    op: Action,
    adopted_available: Option<String>,
) -> Res<()> {
    let find = |id: &str| {
        t.rows
            .iter()
            .position(|r| r.id == id)
            .ok_or("找不到所选原件")
    };
    let b = find(&op.bank_id)?;
    let f = find(&op.form_id)?;
    let bank = &t.rows[b];
    let form = &t.rows[f];
    let bd = &t.docs[bank.source];
    let fd = &t.docs[form.source];
    if norm(&bd.company) != norm(&fd.company) {
        return Err("不同子公司的原件不能匹配".into());
    }
    if !bank.currency.trim().is_empty()
        && !form.currency.trim().is_empty()
        && norm(&bank.currency) != norm(&form.currency)
    {
        return Err("不同币种不能匹配，请先核实原件".into());
    }
    let mut link = Link {
        adopted_available,
        bank_id: bank.id.clone(),
        form_id: form.id.clone(),
        original_bank: bank.clone(),
        original_form: form.clone(),
        bank_hash: bd.hash.clone(),
        form_hash: fd.hash.clone(),
        company: norm(&bd.company),
        at: now(),
        account: op.account.trim().into(),
        bank: op.bank.trim().into(),
        currency: norm(&op.currency),
        date: op.date.trim().into(),
        note: op.note.trim().into(),
        state: "deferred".into(),
    };
    if op.action == "link" {
        validate(t, &link, &op)?;
        clear_to_change(store, t, &link)?;
        link.state = "linked".into();
        link.assign(&mut t.rows[b]);
        link.assign(&mut t.rows[f]);
        // A choice supersedes obsolete deferrals for the same source.
        t.manual_links.retain(|l| {
            l.state != "deferred" || (l.bank_id != link.bank_id && l.form_id != link.form_id)
        });
    }
    if op.action == "link" && op.remember {
        crate::memory::remember(store, t, &link)?;
    }
    t.manual_links.push(link);
    t.conflicts();
    Ok(())
}
