//! Retire only the evidence belonging to the withdrawn originals. The intake
//! transaction archives and removes their rows *after* both sides of each
//! relationship have been inspected here. Never compact document indices.
use crate::{
    engine::{err, Res},
    manual, matching, pairing,
    storage::Store,
    Record, Task,
};
use std::collections::HashSet;

struct Affected {
    ids: HashSet<String>,
    forms: HashSet<String>,
    journals: HashSet<String>,
}

fn affected(t: &Task, indices: &[usize]) -> Affected {
    let mut ids = HashSet::new();
    let mut forms = HashSet::new();
    let mut journals = HashSet::new();
    for r in t.rows.iter().filter(|r| indices.contains(&r.source)) {
        ids.insert(r.id.clone());
        if t.docs[r.source].kind == "form" {
            forms.insert(r.id.clone());
        }
    }
    for check in matching::reconcile(t) {
        // A missing bank statement also invalidates the verified subtotals
        // used to create tracking entries, even if the form itself remains.
        if check.banks.iter().any(|id| ids.contains(id)) {
            forms.extend(check.forms.iter().cloned());
        }
        if check.forms.iter().any(|id| ids.contains(id)) {
            journals.extend(check.banks);
        }
    }
    Affected {
        ids,
        forms,
        journals,
    }
}

pub fn impact(t: &Task, indices: &[usize]) -> (usize, usize, usize) {
    let a = affected(t, indices);
    (
        t.manual_links.iter().filter(|l| l.touches(indices)).count()
            + t.combined
                .iter()
                .filter(|link| link.touches(t, indices))
                .count(),
        pairing::impact(t, &a.ids),
        crate::tracking::affected(t, &a.forms).len(),
    )
}

// The 0.8 review log records peer exclusions immediately before a "choose"
// action. A standalone exclusion must stay excluded. Scan newest first so a
// later explicit decision wins over an earlier conflict resolution.
fn chosen_peers(store: &Store, t: &Task, ids: &HashSet<String>) -> Res<HashSet<String>> {
    let mut peers = HashSet::new();
    let mut unresolved: HashSet<_> = t
        .rows
        .iter()
        .filter(|r| r.state == "excluded" && r.duplicate_of.is_empty() && !ids.contains(&r.id))
        .map(|r| r.id.clone())
        .collect();
    if unresolved.is_empty() {
        return Ok(peers);
    }
    let mut stmt = store.0.prepare(
        "SELECT action,payload FROM logs WHERE task=? AND action IN ('choose','exclude') ORDER BY rowid DESC"
    ).map_err(err)?;
    let mut logs = stmt.query([&t.id]).map_err(err)?;
    while let Some(log) = logs.next().map_err(err)? {
        let action: String = log.get(0).map_err(err)?;
        let payload: String = log.get(1).map_err(err)?;
        let Ok((old, _)) = serde_json::from_str::<(Record, Record)>(&payload) else {
            continue;
        };
        if action == "exclude" {
            unresolved.remove(&old.id);
        } else if ids.contains(&old.id) {
            for peer in old.conflict {
                if unresolved.remove(&peer) {
                    peers.insert(peer);
                }
            }
        }
        if unresolved.is_empty() {
            break;
        }
    }
    Ok(peers)
}

pub fn apply(store: &Store, t: &mut Task, indices: &[usize]) -> Res<()> {
    if t.closing.closed {
        return Err("本月已月结，请确认重开后再撤下单据".into());
    }
    if indices.is_empty()
        || indices
            .iter()
            .any(|&i| !t.docs.get(i).is_some_and(|d| d.selected))
    {
        return Err("原件已撤下或不存在，请刷新后重试".into());
    }
    let a = affected(t, indices);
    let peers = chosen_peers(store, t, &a.ids)?;
    let pending = crate::tracking::affected(t, &a.forms);
    if !pending.is_empty() {
        store.log(&t.id, "未达来源变更待核实", &pending)?;
        t.tracking.pending.extend(pending);
    }
    let before = t.rows.clone();
    pairing::withdraw(store, t, &a.ids)?;
    manual::withdraw(store, t, indices)?;
    crate::combined::withdraw(store, t, indices)?;
    for (old, r) in before.iter().zip(t.rows.iter_mut()) {
        if !a.ids.contains(&r.id) {
            if peers.contains(&r.id) {
                r.state = "pending".into();
                r.retain_separate = true;
                r.issues
                    .insert(0, "此前选用的原件已撤下，请重新核实本条记录".into());
            }
            if a.journals.contains(&r.id) && r.journal.is_some() {
                // A previously hidden journal supplement would otherwise
                // instantly replace a removed form, potentially passing checks.
                store.log(&t.id, "撤下调节表归档原日记账补录", &*r)?;
                r.journal = None;
                r.journal_note.clear();
                r.journal_evidence.clear();
            }
            if old != r {
                store.log(&t.id, "撤下单据更新关联记录", (old, &*r))?;
            }
        }
        if a.ids.contains(&r.id) || old != r || old.conflict.iter().any(|id| a.ids.contains(id)) {
            if let Some(draft) = store.read_draft(&t.id, &old.id)? {
                store.log(&t.id, "撤下单据归档复核草稿", (old, draft))?;
            }
            store.clear_draft(&t.id, &old.id)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
