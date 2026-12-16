//! Classify the existing export collision groups without relaxing their gates.
//! Only same-page copies can be excluded automatically. The caller persists
//! their full records and audit entries, then rebuilds the conflict lists.
use crate::{
    matching::{amount, bank_key},
    norm, pairing, scope, Record, Task,
};
use rust_decimal::Decimal;
use std::collections::{BTreeMap, HashMap, HashSet};

#[cfg(test)]
mod tests;

// Task::conflicts lists every other live member on each row. Using the least
// ID as a key preserves its exact scope, including cross-company collisions.
fn groups(t: &Task) -> Vec<Vec<usize>> {
    let mut index = HashMap::new();
    let mut result = Vec::new();
    for (i, row) in t.rows.iter().enumerate() {
        if row.conflict.is_empty() || row.state == "excluded" {
            continue;
        }
        let key = row.conflict.iter().fold(&row.id, std::cmp::min);
        let pos = *index.entry(key).or_insert_with(|| {
            result.push(Vec::new());
            result.len() - 1
        });
        result[pos].push(i);
    }
    result
}

// Neither a dash nor a blank is a verified zero. Preserve leading zeroes
// and masked accounts and require the same bank as the review action.
fn balances(t: &Task, group: &[usize]) -> Option<Vec<Vec<Decimal>>> {
    let first = t.rows.get(*group.first()?)?;
    let doc = t.docs.get(first.source)?;
    let company = norm(&doc.company);
    let bank = norm(&first.bank);
    let account = norm(&first.account);
    if company.is_empty()
        || matches!(
            bank_key(&bank).as_str(),
            "" | "银行" | "未知" | "未知银行" | "待核实" | "UNKNOWN" | "BANK"
        )
        || account.contains(['*', '＊', '•', '…'])
        || account.contains("XXX")
        || !account.bytes().any(|b| b.is_ascii_alphanumeric())
        || matches!(first.currency.as_str(), "XXX" | "UNK")
    {
        return None;
    }
    group
        .iter()
        .map(|&i| {
            let r = &t.rows[i];
            let d = t.docs.get(r.source)?;
            if !matches!(d.kind.as_str(), "bank" | "form")
                || d.kind != doc.kind
                || norm(&d.company) != company
                || norm(&r.bank) != bank
                || norm(&r.account) != account
                || r.currency != first.currency
                || r.date != first.date
                || r.blanks.iter().any(|x| *x)
                || !r.validate(scope::valid_cutoff(t, r), &d.kind).is_empty()
            {
                return None;
            }
            r.amounts.iter().map(|v| amount(v)).collect()
        })
        .collect()
}

fn reviewed(r: &Record) -> bool {
    matches!(r.state.as_str(), "confirmed" | "auto")
}

// Two equal published balances may still have contradictory journal
// entries or adjustment schedules. Require a human choice in that case.
fn compatible_supplements(t: &Task, group: &[usize]) -> bool {
    let first = &t.rows[group[0]];
    let page = |r: &Record| (r.source, r.page, r.end_page);
    if group.iter().all(|&i| page(&t.rows[i]) == page(first)) {
        return choose(t, group).is_some();
    }
    group.iter().all(|&i| {
        let r = &t.rows[i];
        covers_supplements(first, r) && covers_supplements(r, first)
    })
}

pub(crate) fn classify(t: &mut Task) {
    if t.closing.closed {
        return;
    }
    for row in &mut t.rows {
        row.conflict_kind.clear();
    }
    for group in groups(t) {
        let label = match balances(t, &group) {
            Some(values) if values.windows(2).any(|v| v[0] != v[1]) => "balance",
            Some(_)
                if group.iter().all(|&i| reviewed(&t.rows[i]))
                    && compatible_supplements(t, &group) =>
            {
                "duplicate"
            }
            _ => "verify",
        };
        for i in group {
            t.rows[i].conflict_kind = label.into();
        }
    }
}

// An original may have a statement opening balance or extracted adjustments
// that a manually added copy lacks. Never drop a distinct supplement, proof
// of a different account, or a later confirmation in favour of a bare copy.
fn covers_supplements(kept: &Record, other: &Record) -> bool {
    let includes = |a: &str, b: &str| b.is_empty() || a == b;
    let includes_amount = |a: Option<&str>, b: Option<&str>| {
        b.is_none()
            || a.and_then(amount)
                .zip(b.and_then(amount))
                .is_some_and(|(x, y)| x == y)
    };
    includes_amount(
        kept.opening_balance.as_deref(),
        other.opening_balance.as_deref(),
    ) && includes_amount(kept.journal.as_deref(), other.journal.as_deref())
        && includes(&kept.journal_evidence, &other.journal_evidence)
        && includes(&kept.journal_note, &other.journal_note)
        && (!other.adjustments_confirmed || kept.adjustments_confirmed)
        && (other.adjustment_notes.is_empty() || kept.adjustment_notes == other.adjustment_notes)
        && other.adjustments.iter().enumerate().all(|(i, v)| {
            includes_amount(
                kept.adjustments.get(i).and_then(Option::as_deref),
                v.as_deref(),
            )
        })
}

fn choose(t: &Task, indices: &[usize]) -> Option<usize> {
    let mut sorted = indices.to_vec();
    sorted.sort_by_key(|&i| {
        let r = &t.rows[i];
        (
            r.evidence.is_empty(),
            r.state != "confirmed",
            r.id.starts_with("manual:"),
        )
    });
    let keep = sorted[0];
    let kept = &t.rows[keep];
    sorted
        .iter()
        .all(|&i| {
            let other = &t.rows[i];
            (other.raw_account.is_empty() || norm(&kept.raw_account) == norm(&other.raw_account))
                && (other.summary_hash.is_empty() || kept.summary_hash == other.summary_hash)
                && covers_supplements(kept, other)
        })
        .then_some(keep)
}

pub(crate) fn fold(t: &mut Task, protected: &HashSet<String>) -> Vec<(String, String)> {
    fold_source(t, protected, None)
}

pub(crate) fn fold_source(
    t: &mut Task,
    protected: &HashSet<String>,
    source: Option<usize>,
) -> Vec<(String, String)> {
    if t.closing.closed || !t.rows.iter().any(|r| !r.conflict.is_empty()) {
        return Vec::new();
    }
    // Passing no open checks yields only existing decisions on long/short
    // accounts. Keep both ends available for the existing undo workflow.
    let mut linked: HashSet<_> = pairing::candidates(t, &[])
        .into_iter()
        .flat_map(|p| [p.bank_id, p.form_id])
        .collect();
    for p in &t.manual_links {
        linked.insert(p.bank_id.clone());
        linked.insert(p.form_id.clone());
    }
    let mut removed = Vec::new();
    for group in groups(t) {
        if group.iter().any(|&i| {
            let r = &t.rows[i];
            let d = &t.docs[r.source];
            !reviewed(r)
                || protected.contains(&r.id)
                || linked.contains(&r.id)
                || !d.done
                || !d.selected
                || !d.error.is_empty()
                || r.page == 0
                || r.page > r.end_page
                || r.end_page > d.count
        }) {
            continue;
        }
        let Some(values) = balances(t, &group) else {
            continue;
        };
        // One more source with a different amount must keep blocking export
        // even if same-page duplicates within a subset are collapsed.
        let mut copies = BTreeMap::new();
        for (i, amounts) in group.into_iter().zip(values) {
            let r = &t.rows[i];
            if source.is_some_and(|s| s != r.source) {
                continue;
            }
            copies
                .entry((r.source, r.page, r.end_page, amounts))
                .or_insert_with(Vec::new)
                .push(i);
        }
        for indices in copies.values().filter(|v| v.len() > 1) {
            let Some(keep) = choose(t, indices) else {
                continue;
            };
            let id = t.rows[keep].id.clone();
            for &i in indices {
                if i == keep {
                    continue;
                }
                let row = &mut t.rows[i];
                row.state = "excluded".into();
                row.duplicate_of = id.clone();
                removed.push((row.id.clone(), id.clone()));
            }
        }
    }
    removed
}
