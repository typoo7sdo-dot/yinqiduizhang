//! Recover only the two previously unreadable Ecobank layouts and the
//! account breakdown from a verified form. Existing rows keep their IDs.
use crate::{
    bank, changes,
    engine::{self, err, Res},
    matching::bank_key,
    project::{self, Project},
    storage::Store,
    Record, Task,
};
use std::collections::HashSet;

fn untouched(t: &Task, r: &Record) -> bool {
    let d = &t.docs[r.source];
    if !d.selected
        || !d.done
        || !d.error.is_empty()
        || d.pending_replace
        || bank_key(&r.bank) != "ECOBANK"
        || d.scanned.iter().any(|p| (r.page..=r.end_page).contains(p))
        || r.id.starts_with("manual:")
        || !r.conflict.is_empty()
        || r.retain_separate
        || !r.duplicate_of.is_empty()
        || r.account != r.raw_account
        || !r.aliases.is_empty()
        || !r.memory_note.is_empty()
        || !r.note.is_empty()
        || r.journal.is_some()
        || !r.journal_note.is_empty()
        || !r.journal_evidence.is_empty()
        || r.adjustments_confirmed
        || r.blanks.iter().any(|b| *b)
        || super::linked(t, &r.id)
        || crate::pairing::decided(t, &r.id)
        || t.manual_links
            .iter()
            .any(|l| l.bank_id == r.id || l.form_id == r.id)
    {
        return false;
    }
    match d.kind.as_str() {
        "bank" => {
            r.state == "pending"
                && r.date.is_empty()
                && r.layout.is_empty()
                && r.report_date.is_empty()
        }
        "form" => {
            r.state == "auto"
                && r.allocation.is_none()
                && crate::tracking::affected(t, &HashSet::from([r.id.clone()])).is_empty()
        }
        _ => false,
    }
}

// Only upgrade the precise unresolved states produced by the old parser.
// Any other warning, even on an otherwise usable original, needs review.
fn revision(old: &Record, new: &Record, kind: &str) -> Option<Record> {
    if old.id != new.id
        || old.source != new.source
        || old.page != new.page
        || old.end_page != new.end_page
        || new.raw_account != new.account
        || new.account.is_empty()
        || new.bank != old.bank
        || !new.aliases.is_empty()
        || !old.evidence.iter().all(|v| new.evidence.contains(v))
    {
        return None;
    }
    if kind == "bank" && new.layout == bank::ECOBANK_OPENING {
        return (old.account.is_empty()
            && old.currency.is_empty()
            && old.evidence.is_empty()
            && old.candidates.is_empty()
            && old.amounts == [""]
            && old.issues
                == [
                    "未找到明确的账号，请补录",
                    "未找到明确的币种，请确认",
                    "账期未明确覆盖目标月末，请确认截止日期",
                    "期末余额待确认",
                ]
            && new.state == "pending"
            && new.issues.len() == 1
            && new.date.is_empty()
            && new.amounts == [""]
            && new.candidates.len() == 1)
            .then(|| new.clone());
    }
    if new.state != "auto"
        || new.account != old.account
        || new.currency != old.currency
        || new.amounts != old.amounts
        || new.date.is_empty()
    {
        return None;
    }
    if kind == "bank" {
        return (old.issues == ["账期未明确覆盖目标月末，请确认截止日期"]
            && !old.evidence.is_empty()
            && new.layout.is_empty()
            && new
                .evidence
                .iter()
                .any(|v| v.contains("STATEMENT FROM DATE"))
            && new.evidence.iter().any(|v| v.contains("STATEMENT TO DATE")))
        .then(|| new.clone());
    }
    let note = new.allocation.as_ref()?;
    if new.date != old.date || old.amounts.len() != 4 {
        return None;
    }
    let mut amended = old.clone();
    if !amended.evidence.contains(&note.note) {
        amended.evidence.push(note.note.clone());
    }
    amended.allocation = Some(note.clone());
    Some(amended)
}

fn has_draft(s: &Store, t: &Task, r: &Record) -> Res<bool> {
    s.0.query_row(
        "SELECT EXISTS(SELECT 1 FROM drafts WHERE task=?1 AND record=?2)",
        [&t.id, &r.id],
        |row| row.get(0),
    )
    .map_err(err)
}

/// Keep the original in-memory snapshot until the backup, source checks,
/// row changes and audit entry have all succeeded. Missing files stay as-is.
pub fn upgrade(p: &Project, t: &mut Task) -> Res<()> {
    if t.closing.closed || t.docs.iter().any(|d| d.selected && !d.done) {
        return Ok(());
    }
    let s = p.db()?;
    let rules = s.rules()?;
    let mut updated = t.clone();
    let mut changed = Vec::new();
    let mut sources = HashSet::new();
    for (index, doc) in t.docs.iter().enumerate() {
        let positions = t
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.source == index && untouched(t, r))
            .map(|(pos, _)| pos)
            .collect::<Vec<_>>();
        if positions.is_empty() {
            continue;
        }
        let Some(pages) = s.cached_pages(doc)? else {
            continue;
        };
        let parsed = engine::rows(&mut doc.clone(), index, &t.month, Ok(pages), &rules);
        if doc.kind == "bank"
            && (parsed.len() != 1 || t.rows.iter().filter(|r| r.source == index).count() != 1)
        {
            continue;
        }
        for pos in positions {
            let old = &t.rows[pos];
            let Some(new) = parsed
                .iter()
                .find(|r| r.id == old.id)
                .and_then(|r| revision(old, r, &doc.kind))
            else {
                continue;
            };
            if has_draft(&s, t, old)? || changes::open_path(p, t, index).is_err() {
                continue;
            }
            // A newly found number or summary may collide with a peer. Do
            // not change any peer's status, including a confirmed record.
            let mut trial = updated.clone();
            trial.rows[pos] = new;
            trial.conflicts();
            if !trial.rows[pos].conflict.is_empty()
                || trial
                    .rows
                    .iter()
                    .zip(&updated.rows)
                    .enumerate()
                    .any(|(i, (a, b))| i != pos && a != b)
            {
                continue;
            }
            updated = trial;
            sources.insert(index);
            changed.push(pos);
        }
    }
    if changed.is_empty() {
        return Ok(());
    }
    s.require_current(&t.id, &t.updated)?;
    let backup = project::relative(&p.root, &p.backup()?)?;
    let tx = rusqlite::Transaction::new_unchecked(&s.0, rusqlite::TransactionBehavior::Immediate)
        .map_err(err)?;
    s.require_current(&t.id, &t.updated)?;
    let current = s.rules()?;
    if current.accounts != rules.accounts || current.dash != rules.dash {
        return Ok(());
    }
    for index in sources {
        if changes::open_path(p, t, index).is_err() {
            return Ok(());
        }
    }
    for &pos in &changed {
        if has_draft(&s, t, &t.rows[pos])? {
            return Ok(());
        }
    }
    s.save(&mut updated)?;
    let records: Vec<_> = changed
        .into_iter()
        .map(|i| (&t.rows[i], &updated.rows[i]))
        .collect();
    s.log(
        &t.id,
        "补全原件账期与合并备注",
        serde_json::json!({"backup":backup, "records":records}),
    )?;
    tx.commit().map_err(err)?;
    *t = updated;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Doc;

    fn legacy() -> Task {
        let doc = Doc {
            selected: true,
            done: true,
            kind: "bank".into(),
            ..Default::default()
        };
        let row = Record {
            id: "0:0".into(),
            page: 1,
            end_page: 3,
            account: "001234567".into(),
            raw_account: "001234567".into(),
            currency: "GHS".into(),
            bank: "ECOBANK".into(),
            amounts: vec!["125.80".into()],
            evidence: vec!["ACCOUNT NUMBER 001234567".into()],
            state: "pending".into(),
            issues: vec!["账期未明确覆盖目标月末，请确认截止日期".into()],
            ..Default::default()
        };
        Task {
            docs: vec![doc],
            rows: vec![row],
            ..Default::default()
        }
    }

    #[test]
    fn period_recovery_requires_the_original_source_range_amount_identity_and_date_labels() {
        let t = legacy();
        let old = &t.rows[0];
        assert!(untouched(&t, old));
        let mut parsed = old.clone();
        parsed.state = "auto".into();
        parsed.date = "2025-08-31".into();
        parsed.issues.clear();
        parsed
            .evidence
            .push("STATEMENT FROM DATE 01-08-2025 STATEMENT TO DATE 31-08-2025".into());
        assert_eq!(revision(old, &parsed, "bank").as_ref(), Some(&parsed));
        assert!(!untouched(&t, &parsed));
        for case in 0..9 {
            let mut edited = parsed.clone();
            match case {
                0 => edited.end_page = 2,
                1 => edited.source = 1,
                2 => edited.id = "0:1".into(),
                3 => edited.amounts[0] = "15.80".into(),
                4 => edited.currency = "USD".into(),
                5 => edited.account = "001234568".into(),
                6 => edited.evidence.truncate(1),
                7 => edited.evidence[0].clear(),
                _ => edited.layout = bank::INTRADAY.into(),
            }
            assert!(revision(old, &edited, "bank").is_none());
        }
    }

    #[test]
    fn never_revisit_human_decisions_replacement_files_or_intraday_pages() {
        for case in 0..11 {
            let mut t = legacy();
            let row = &mut t.rows[0];
            match case {
                0 => row.state = "confirmed".into(),
                1 => row.state = "excluded".into(),
                2 => row.state = "draft".into(),
                3 => row.memory_note = "已应用记忆".into(),
                4 => row.note = "人工修改".into(),
                5 => row.account = "1234567".into(),
                6 => row.journal = Some("123".into()),
                7 => row.layout = bank::INTRADAY.into(),
                8 => row.conflict = vec!["2:0".into()],
                9 => t.docs[0].pending_replace = true,
                _ => t.docs[0].scanned = vec![2],
            }
            assert!(!untouched(&t, &t.rows[0]));
        }
    }
}
