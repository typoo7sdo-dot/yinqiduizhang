use super::*;
use crate::Doc;
use serde_json::json;
use std::path::Path;

fn fixture() -> Task {
    let mut t = Task {
        id: "test".into(),
        month: "2026-11".into(),
        ..Default::default()
    };
    for (i, (kind, bank, account)) in [
        ("bank", "Example Bank", "00123000"),
        ("form", "示例银行", "AB-00123000/7"),
    ]
    .into_iter()
    .enumerate()
    {
        t.docs.push(Doc {
            company: "甲".into(),
            kind: kind.into(),
            selected: true,
            done: true,
            count: 1,
            hash: i.to_string(),
            ..Default::default()
        });
        t.rows.push(Record {
            id: kind.into(),
            source: i,
            page: 1,
            end_page: 1,
            bank: bank.into(),
            raw_account: account.into(),
            account: account.into(),
            currency: "USD".into(),
            date: "2026-11-30".into(),
            state: if i == 0 {
                "pending".into()
            } else {
                "auto".into()
            },
            amounts: if i == 0 {
                vec!["100.000".into()]
            } else {
                ["110", "100", "100", "100"].map(String::from).to_vec()
            },
            ..Default::default()
        });
    }
    t
}
fn pairs(t: &Task) -> Vec<Candidate> {
    candidates(t, &matching::reconcile(t))
}
fn op(action: &str) -> serde_json::Value {
    json!({"action":action,"bank_id":"bank","form_id":"form","bank_verified":true,"local_account":"00123000","verified_bank":"Example Bank","remember":true})
}

#[test]
fn require_both_structural_and_financial_evidence() {
    let t = fixture();
    assert_eq!(pairs(&t).len(), 1);
    for i in 0..10 {
        let mut t = t.clone();
        match i {
            0 => t.docs[1].company = "乙".into(),
            1 => t.rows[1].currency = "GHS".into(),
            2 => t.rows[1].date = "2026-10-31".into(),
            3 => t.rows[1].amounts[1] = "100.0000000000000001".into(),
            4 => t.rows[1].account = "773000".into(),
            5 => t.rows[1].account = "****00123000".into(),
            6 => {
                t.rows[1].amounts[1] = "0".into();
                t.rows[0].amounts[0] = "0.00".into()
            }
            7 => t.rows[0].state = "excluded".into(),
            8 => t.rows[0].conflict.push("duplicate".into()),
            _ => {
                let mut extra = t.rows[1].clone();
                extra.id = "ambiguous".into();
                extra.account = "ABC/00123000/9".into();
                extra.amounts[1] = "876".into();
                t.rows.push(extra)
            }
        };
        assert!(pairs(&t).is_empty(), "unexpected suggestion for case {i}");
    }
}

#[test]
fn confirmation_does_not_approve_sources_and_can_be_undone_after_reload() {
    let mut t = fixture();
    let store = Store::open(Path::new(":memory:")).unwrap();
    let mut bad = op("confirm");
    bad["bank_verified"] = json!(false);
    assert!(apply(&store, &mut t, bad).is_err());
    let mut bad = op("confirm");
    bad["local_account"] = json!("98765432");
    assert!(apply(&store, &mut t, bad).is_err());
    t.rows[1].adjustments_confirmed = true;
    apply(&store, &mut t, op("confirm")).unwrap();
    assert_eq!(t.rows[1].account, "00123000");
    assert_eq!(t.rows[1].raw_account, "AB-00123000/7");
    assert!(!t.rows[1].adjustments_confirmed);
    assert_eq!(t.rows[0].state, "pending");
    let c = matching::reconcile(&t);
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].status, matching::MANUAL);
    assert_eq!(pairs(&t)[0].state, "confirmed");
    store.save(&mut t).unwrap();
    let mut restored = store.load("test").unwrap();
    let rules = store.rules().unwrap();
    let mut next = fixture();
    next.rows[1].apply(&next.docs[1], &rules, &next.month);
    assert_eq!(next.rows[1].account, "00123000");
    restored.rows[1].note = "后续核实说明".into();
    apply(&store, &mut restored, op("undo")).unwrap();
    assert_eq!(restored.rows[1].account, "AB-00123000/7");
    assert_eq!(restored.rows[1].note, "后续核实说明");
    assert_eq!(pairs(&restored)[0].state, "pending");
    assert!(store.rules().unwrap().accounts.is_empty());
}

#[test]
fn reject_is_scoped_to_evidence_and_undo_preserves_other_rules() {
    let store = Store::open(Path::new(":memory:")).unwrap();
    let mut t = fixture();
    let original = t.rows.clone();
    apply(&store, &mut t, op("reject")).unwrap();
    assert_eq!(pairs(&t)[0].state, "rejected");
    assert_eq!(original, t.rows);
    assert!(apply(&store, &mut t, op("confirm")).is_err());
    apply(&store, &mut t, op("undo")).unwrap();
    let key = rule_key(&t.docs[0], &t.rows[0], "00123000");
    let mut rules = store.rules().unwrap();
    rules.accounts.insert(key.clone(), "999".into());
    store.set_rules(&rules).unwrap();
    assert!(apply(&store, &mut t, op("confirm")).is_err());
    assert_eq!(original, t.rows);
    rules.accounts.insert(key, "00123000".into());
    store.set_rules(&rules).unwrap();
    apply(&store, &mut t, op("confirm")).unwrap();
    apply(&store, &mut t, op("undo")).unwrap();
    assert_eq!(store.rules().unwrap().accounts, rules.accounts);
    apply(&store, &mut t, op("reject")).unwrap();
    t.docs[0].hash = "different".into();
    assert_eq!(pairs(&t)[0].state, "pending");
    assert!(apply(&store, &mut t, op("undo")).is_err());
}

#[test]
fn switching_to_the_other_number_invalidates_old_manual_journal() {
    let store = Store::open(Path::new(":memory:")).unwrap();
    let mut t = fixture();
    t.rows[0].journal = Some("100".into());
    t.rows[0].journal_note = "旧备注".into();
    t.rows[0].journal_evidence = "旧依据".into();
    let mut confirm = op("confirm");
    confirm["local_account"] = json!("AB-00123000/7");
    apply(&store, &mut t, confirm).unwrap();
    assert!(
        t.rows[0].journal.is_none()
            && t.rows[0].journal_note.is_empty()
            && t.rows[0].journal_evidence.is_empty()
    );
}

#[test]
fn monthly_action_revalidates_revision_and_recomputes_from_evidence() {
    let store = Store::open(Path::new(":memory:")).unwrap();
    let mut t = fixture();
    store.save(&mut t).unwrap();
    let paired =
        crate::monthly::apply(&store, &t.id, &t.updated, "pairing", op("confirm")).unwrap();
    assert!(crate::monthly::apply(&store, &t.id, &t.updated, "pairing", op("undo")).is_err());
    let snapshot = crate::workspace::snapshot(&store, &t.id, &paired.updated).unwrap();
    assert_eq!(snapshot.pairs[0].state, "confirmed");
    assert_eq!(snapshot.checks.len(), 1);
    assert_eq!(snapshot.checks[0].next_action, matching::NextAction::Review);
    assert_eq!(snapshot.export.bank, 0);
    assert_eq!(snapshot.export.form, 1);
    let undone =
        crate::monthly::apply(&store, &t.id, &paired.updated, "pairing", op("undo")).unwrap();
    let snapshot = crate::workspace::snapshot(&store, &t.id, &undone.updated).unwrap();
    assert_eq!(snapshot.checks.len(), 2);
    assert_eq!(snapshot.pairs[0].state, "pending");
}
