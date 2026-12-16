use super::*;
use crate::{matching, Doc};

fn sample() -> Task {
    let doc = Doc {
        kind: "bank".into(),
        company: "示例公司".into(),
        hash: "source".into(),
        count: 15,
        selected: true,
        done: true,
        ..Default::default()
    };
    let r = Record {
        id: "manual:1".into(),
        page: 13,
        end_page: 13,
        bank: "BCI".into(),
        account: "001234".into(),
        currency: "USD".into(),
        date: "2026-11-30".into(),
        state: "confirmed".into(),
        amounts: vec!["123456.78".into()],
        ..Default::default()
    };
    let scan = Record {
        id: "original".into(),
        raw_account: r.account.clone(),
        evidence: vec!["第13页 期末余额".into()],
        opening_balance: Some("100".into()),
        amounts: vec!["123456.780".into()],
        ..r.clone()
    };
    let mut t = Task {
        month: "2026-11".into(),
        docs: vec![
            doc.clone(),
            Doc {
                hash: "other".into(),
                ..doc
            },
        ],
        rows: vec![r, scan],
        ..Default::default()
    };
    t.conflicts();
    t
}

fn apply(t: &mut Task) -> Vec<(String, String)> {
    t.conflicts();
    let results = fold(t, &HashSet::new());
    t.conflicts();
    results
}

#[test]
fn keeps_original_and_two_auditable_copies_regardless_of_input_order() {
    let mut t = sample();
    t.rows.push(Record {
        id: "manual:2".into(),
        note: "1".into(),
        ..t.rows[0].clone()
    });
    t.conflicts();
    assert!(t
        .rows
        .iter()
        .all(|r| r.conflict_kind == "duplicate" && !r.ready()));
    let pairs = apply(&mut t);
    assert_eq!(pairs.len(), 2);
    assert!(pairs.iter().all(|(_, id)| id == "original"));
    assert_eq!(t.rows[2].note, "1");
    assert!(t.rows[1].ready());
    for i in [0, 2] {
        assert_eq!(t.rows[i].duplicate_of, "original");
        assert_eq!(t.rows[i].state, "excluded");
    }
    assert!(t
        .rows
        .iter()
        .all(|r| r.conflict.is_empty() && r.conflict_kind.is_empty()));
    assert!(apply(&mut t).is_empty());
    assert_eq!(matching::reconcile(&t)[0].banks, ["original"]);
}

#[test]
fn different_files_and_other_page_ranges_require_a_choice() {
    for n in 0..3 {
        let mut t = sample();
        t.rows[1].opening_balance = None;
        match n {
            0 => t.rows[0].source = 1,
            1 => t.rows[0].end_page = 14,
            _ => t.rows[0].page = 12,
        }
        assert!(apply(&mut t).is_empty());
        assert!(t
            .rows
            .iter()
            .all(|r| r.conflict_kind == "duplicate" && !r.ready()));
    }
}

#[test]
fn one_source_does_not_fold_copies_in_another_file_or_hide_missing_journal() {
    let mut t = sample();
    t.rows[1].opening_balance = None;
    for i in 0..2 {
        t.rows.push(Record {
            id: format!("other:{i}"),
            source: 1,
            journal: Some("2".into()),
            ..t.rows[i].clone()
        });
    }
    t.conflicts();
    assert!(t.rows.iter().all(|r| r.conflict_kind == "verify"));
    assert!(fold_source(&mut t, &HashSet::from(["other:0".into()]), Some(0)).is_empty());
    assert_eq!(fold_source(&mut t, &HashSet::new(), Some(0)).len(), 1);
    t.conflicts();
    assert!(t.rows[2..]
        .iter()
        .all(|r| r.state == "confirmed" && r.conflict_kind == "verify"));
}

#[test]
fn mixed_group_never_hides_the_actual_difference() {
    let mut t = sample();
    t.rows.push(Record {
        id: "third".into(),
        amounts: vec!["123456.7800000000000000001".into()],
        ..t.rows[0].clone()
    });
    assert_eq!(apply(&mut t).len(), 1);
    assert_eq!(t.rows[1].conflict, ["third"]);
    assert_eq!(t.rows[2].conflict_kind, "balance");
    assert!(!t.rows[1].ready());
}

#[test]
fn identity_and_evidence_are_required_but_a_second_account_on_the_same_page_is_valid() {
    for n in 0..11 {
        let mut t = sample();
        match n {
            0 => t.rows[0].date = "2026-10-31".into(),
            1 => t.rows[0].bank.clear(),
            2 => t.rows[0].bank = "OTHER".into(),
            3 => {
                t.rows[0].source = 1;
                t.docs[1].company = "乙".into();
            }
            4 => t.rows[0].state = "draft".into(),
            5 => t.rows[0].state = "pending".into(),
            6 => t.rows[0].amounts[0] = "-".into(),
            7 => t.rows[0].amounts[0].clear(),
            8 => t.rows.iter_mut().for_each(|r| r.account = "***123".into()),
            9 => t.rows.iter_mut().for_each(|r| r.currency = "UNK".into()),
            _ => t.rows.iter_mut().for_each(|r| r.date.clear()),
        }
        assert!(apply(&mut t).is_empty(), "{n}");
        assert!(
            t.rows
                .iter()
                .all(|r| r.conflict_kind == "verify" && !r.ready()),
            "{n}"
        );
    }
    for n in 0..2 {
        let mut t = sample();
        if n == 0 {
            t.rows[0].account = "1234".into();
        } else {
            t.rows[0].currency = "CNY".into();
        }
        assert!(apply(&mut t).is_empty());
        assert!(t.rows.iter().all(Record::ready));
    }
}

#[test]
fn compares_all_four_form_amounts_and_keeps_supplements() {
    let mut t = sample();
    t.docs[0].kind = "form".into();
    for r in &mut t.rows {
        r.amounts = vec!["0".into(); 4];
    }
    for k in 0..4 {
        let mut different = t.clone();
        different.rows[0].amounts[k] = "0.01".into();
        assert!(apply(&mut different).is_empty());
        assert_eq!(different.rows[1].conflict_kind, "balance");
    }
    let mut blank = t.clone();
    blank.rows[0].amounts[3].clear();
    blank.rows[0].blanks = vec![false, false, false, true];
    assert!(apply(&mut blank).is_empty());
    assert_eq!(blank.rows[0].conflict_kind, "verify");
    let mut adjusted = t.clone();
    adjusted.rows[0].adjustments = vec![Some("10".into()); 4];
    adjusted.rows[1].adjustments = vec![Some("11".into()); 4];
    assert!(apply(&mut adjusted).is_empty());
    assert_eq!(adjusted.rows[1].conflict_kind, "verify");
    assert_eq!(apply(&mut t).len(), 1);
}

#[test]
fn never_folds_a_protected_closed_or_differently_supplemented_record() {
    for n in 0..8 {
        let mut t = sample();
        let mut protected = HashSet::new();
        match n {
            0 => t.closing.closed = true,
            1 => {
                protected.insert(t.rows[0].id.clone());
            }
            2 => {
                protected.insert(t.rows[1].id.clone());
            }
            3 => t.rows[0].journal = Some("1".into()),
            4 => t.rows[0].opening_balance = Some("99".into()),
            5 => t.rows[0].adjustments_confirmed = true,
            6 => t.rows[0].raw_account = "OTHER".into(),
            _ => t.docs[0].error = "未能读取原件".into(),
        }
        let original = t.rows.clone();
        assert!(fold(&mut t, &protected).is_empty(), "{n}");
        assert_eq!(original, t.rows);
    }
}
