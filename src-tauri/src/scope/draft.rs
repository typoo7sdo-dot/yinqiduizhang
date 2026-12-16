//! A live proposal from this month's evidence. Only explicit decisions are
//! persisted. Reading a project (including an older sealed month) never writes it.
use super::*;
use crate::pairing;
use std::collections::HashMap;

#[derive(Serialize, Debug)]
pub struct Suggestion {
    pub account: Account,
    pub record: String,
    pub statements: usize,
    pub forms: usize,
    pub warning: String,
    pub deferred: bool,
}

pub(crate) fn discover(
    store: &Store,
    t: &Task,
    pairs: &[pairing::Candidate],
) -> Res<Vec<Suggestion>> {
    if t.closing.closed || t.rows.is_empty() {
        return Ok(vec![]);
    }
    let end = month_end(&t.month)?;
    let registered: HashSet<_> = t.scope.accounts.iter().map(Account::key).collect();
    let pending_pairs: HashSet<_> = pairs
        .iter()
        .filter(|p| p.state == "pending")
        .flat_map(|p| [&p.bank_id, &p.form_id])
        .collect();
    let mut items: Vec<Suggestion> = Vec::new();
    let mut index = HashMap::new();
    for r in &t.rows {
        let Some(doc) = t.docs.get(r.source) else {
            continue;
        };
        if !doc.selected
            || !doc.done
            || r.state == "excluded"
            || !matches!(doc.kind.as_str(), "bank" | "form")
        {
            continue;
        }
        let mut a = Account {
            company: doc.company.clone(),
            bank: r.bank.clone(),
            account: r.account.clone(),
            currency: r.currency.clone(),
            source: "本月原件".into(),
            ..Default::default()
        };
        if a.validate().is_err() || registered.contains(&a.key()) {
            continue;
        }
        let key = a.key();
        let deferred = t.deferred_accounts.contains(&a.id);
        let masked = a.account.contains(['*', '＊', '•', '…']) || norm(&a.account).contains("XXX");
        let i = *index.entry(key).or_insert_with(|| {
            items.push(Suggestion {
                account: a,
                record: r.id.clone(),
                statements: 0,
                forms: 0,
                warning: String::new(),
                deferred,
            });
            items.len() - 1
        });
        let item = &mut items[i];
        if doc.kind == "bank" {
            item.statements += 1;
        } else {
            item.forms += 1;
        }
        let warning = if !r.conflict.is_empty() {
            match r.conflict_kind.as_str() {
                "duplicate" => "记录重复，待合并",
                "balance" => "余额冲突",
                _ => "多条记录待核实",
            }
        } else if pending_pairs.contains(&r.id) {
            "请核对长短账号"
        } else if masked {
            "请核实完整账号"
        } else if r.date != end {
            "核实账期或销户日"
        } else if !r.ready() || !doc.error.is_empty() {
            "原件待复核"
        } else {
            continue;
        };
        if item.warning.is_empty() || !r.conflict.is_empty() {
            item.warning = warning.into();
            item.record = r.id.clone();
        }
    }
    if !items.is_empty() {
        let closed = closed_before(store, &t.month)?;
        for item in &mut items {
            if let Some(date) = closed.get(&item.account.key()) {
                item.warning = format!("{date} 已销户，需核实");
            }
        }
    }
    items.sort_by(|a, b| {
        (
            a.deferred,
            !a.warning.is_empty(),
            &a.account.company,
            &a.account.bank,
            &a.account.account,
            &a.account.currency,
        )
            .cmp(&(
                b.deferred,
                !b.warning.is_empty(),
                &b.account.company,
                &b.account.bank,
                &b.account.account,
                &b.account.currency,
            ))
    });
    Ok(items)
}

pub(super) fn current(store: &Store, t: &Task) -> Res<Vec<Suggestion>> {
    let pairs = pairing::candidates(t, &matching::reconcile(t));
    discover(store, t, &pairs)
}

/// Rebuild and validate the selected identities in the same write transaction.
/// The UI supplies IDs, never trusted balances, cutoff dates or bank names.
pub(super) fn selected(store: &Store, t: &Task, ids: Vec<String>) -> Res<Vec<Account>> {
    let count = ids.len();
    let wanted: HashSet<_> = ids.into_iter().collect();
    let mut added = Vec::new();
    for item in current(store, t)? {
        if wanted.contains(&item.account.id) && !item.deferred && item.warning.is_empty() {
            added.push(item.account);
        }
    }
    if added.is_empty() || added.len() != count {
        return Err("候选账户已变化或原件仍需复核，请刷新并核实后再纳入".into());
    }
    Ok(added)
}
