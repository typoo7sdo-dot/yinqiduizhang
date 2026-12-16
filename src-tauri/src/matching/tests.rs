use super::*;
use crate::{storage::Store, Doc, Record};
use std::path::Path;
fn sample() -> Task {
    let record = Record {
        date: "2026-11-30".into(),
        bank: "GT BANK".into(),
        account: "0001".into(),
        currency: "USD".into(),
        state: "auto".into(),
        page: 1,
        end_page: 1,
        ..Default::default()
    };
    let doc = Doc {
        selected: true,
        done: true,
        count: 1,
        company: "A".into(),
        ..Default::default()
    };
    let mut task = Task {
        month: "2026-11".into(),
        id: "qa".into(),
        docs: vec![
            Doc {
                kind: "bank".into(),
                ..doc.clone()
            },
            Doc {
                kind: "form".into(),
                ..doc
            },
        ],
        rows: vec![
            Record {
                id: "b".into(),
                amounts: vec!["120.00".into()],
                ..record.clone()
            },
            Record {
                id: "f".into(),
                bank: "GT".into(),
                amounts: ["100.00", "120", "130", "130.00"]
                    .map(String::from)
                    .to_vec(),
                adjustments: ["45", "15", "20", "10"].map(|v| Some(v.into())).to_vec(),
                source: 1,
                ..record
            },
        ],
        ..Default::default()
    };
    task.conflicts();
    task
}
fn check(t: &Task) -> Check {
    let c = reconcile(t);
    assert_eq!(c.len(), 1);
    let c = c.into_iter().next().unwrap();
    assert_eq!(c.next_action == NextAction::Done, c.passed());
    assert!(!c.reason.is_empty());
    c
}
#[test]
fn compare_before_reconciliation() {
    let mut t = sample();
    t.rows[1].amounts[0] = "120".into();
    t.rows[1].adjustments.clear();
    let c = check(&t);
    assert_eq!(c.status, OK);
    assert_eq!(c.initial_diff, "0");
    assert!(c.calc_book.is_empty());
}
#[test]
fn both_sides_and_signs() {
    let mut t = sample();
    let c = check(&t);
    assert_eq!(c.status, BALANCED);
    assert_eq!(c.initial_diff, "-20");
    assert_eq!(c.calc_book, "130");
    assert_eq!(c.calc_bank, "130");
    assert_eq!(c.final_diff, "0");
    t.rows[1].amounts[0] = "-25.01".into();
    t.rows[1].adjustments[0] = Some("170.01".into());
    assert_eq!(check(&t).status, BALANCED);
}
#[test]
fn printed_totals_alone_are_insufficient() {
    let mut t = sample();
    t.rows[1].adjustments[3] = Some("10.01".into());
    let c = check(&t);
    assert_eq!(c.status, WRONG);
    assert_eq!(c.next_action, NextAction::Investigate);
    assert_eq!(c.final_diff, "0.01");
    assert!(c.reason.contains("银行方"));
    t.rows[1].adjustments[3] = None;
    assert_eq!(check(&t).status, MANUAL);
    assert_eq!(check(&t).next_action, NextAction::Adjust);
    t.rows[1].adjustments[3] = Some("-".into());
    assert_eq!(check(&t).status, MANUAL);
    t.rows[1].adjustments = vec![Some("0".into()); 4];
    assert!(check(&t).reason.contains("无调节项目"));
    assert_eq!(check(&t).next_action, NextAction::Investigate);
}
#[test]
fn form_cannot_substitute_for_original() {
    let mut t = sample();
    t.rows[1].amounts[1] = "121".into();
    let c = check(&t);
    assert!(c.reason.contains("调节表所列银行余额"));
    assert_eq!(c.status, WRONG);
    assert_eq!(c.next_action, NextAction::Investigate);
    assert_eq!(c.calc_bank, "130");
    assert_eq!(c.final_diff, "0");
    t.rows[1].amounts[0] = "120".into();
    let c = check(&t);
    assert_eq!(c.status, MANUAL);
    assert_eq!(c.next_action, NextAction::Investigate);
    assert_eq!(c.initial_diff, "0");
    assert!(c.calc_bank.is_empty());
    t.rows[0].state = "excluded".into();
    let c = check(&t);
    assert_eq!(c.status, MANUAL);
    assert!(c.statement.is_empty());
    assert_eq!(c.next_action, NextAction::Statement);
}

#[test]
fn conflict_across_companies_preserves_separate_groups() {
    let mut t = sample();
    t.docs.push(Doc {
        company: "B".into(),
        ..t.docs[0].clone()
    });
    t.rows.push(Record {
        id: "other".into(),
        source: 2,
        ..t.rows[0].clone()
    });
    t.conflicts();
    let checks = reconcile(&t);
    assert_eq!(checks.len(), 2);
    assert!(checks.iter().all(|c| c.status == MANUAL
        && c.next_action == NextAction::Conflict
        && c.initial_diff.is_empty()));
    assert_eq!(checks[0].banks, ["b"]);
    assert_eq!(checks[1].banks, ["other"]);
    t.rows[2].state = "excluded".into();
    t.conflicts();
    assert_eq!(check(&t).status, BALANCED);
}
#[test]
fn mismatched_dates_companies_and_keys_never_match() {
    for v in 0..4 {
        let mut t = sample();
        match v {
            0 => t.docs[1].company = "B".into(),
            1 => t.rows[1].date = "2026-10-31".into(),
            2 => t.rows[1].account = "1".into(),
            _ => t.rows[1].currency = "NGN".into(),
        }
        let checks = reconcile(&t);
        assert_eq!(checks.len(), 2);
        assert!(checks.iter().all(|c| c.status == MANUAL));
    }
    let mut t = sample();
    t.rows[0].bank = "OTHER".into();
    assert_eq!(check(&t).status, MANUAL);
    assert_eq!(check(&t).next_action, NextAction::Review);
}
#[test]
fn pending_and_duplicates_block_success() {
    let mut t = sample();
    t.rows[1].state = "pending".into();
    assert_eq!(check(&t).status, MANUAL);
    t.rows.push(Record {
        id: "f2".into(),
        ..t.rows[1].clone()
    });
    t.conflicts();
    assert_eq!(check(&t).status, MANUAL);
    assert!(check(&t).journal.is_empty())
}
#[test]
fn missing_form_and_supplement() {
    let s = Store::open(Path::new(":memory:")).unwrap();
    let mut t = sample();
    s.save(&mut t).unwrap();
    assert!(s
        .supplement("qa", &t.updated, "b", vec!["100".into()])
        .is_err());
    t.rows.pop();
    s.save(&mut t).unwrap();
    assert_eq!(check(&t).status, MANUAL);
    assert_eq!(check(&t).next_action, NextAction::Journal);
    let t = s
        .supplement("qa", &t.updated, "b", vec!["100".into()])
        .unwrap();
    let c = check(&t);
    assert_eq!(c.status, MANUAL);
    assert_eq!(c.initial_diff, "-20");
    assert!(c.reason.contains("未匹配到余额调节表"));
    assert_eq!(c.next_action, NextAction::Form);
    let t = s
        .supplement("qa", &t.updated, "b", vec!["120".into()])
        .unwrap();
    assert_eq!(check(&t).status, OK);
    let t = s
        .supplement("qa", &t.updated, "b", vec!["".into()])
        .unwrap();
    assert_eq!(check(&t).status, MANUAL);
}
#[test]
fn approved_scan_needs_project_review() {
    let s = Store::open(Path::new(":memory:")).unwrap();
    let mut t = sample();
    t.docs[1].scanned.push(1);
    t.rows[1].state = "confirmed".into();
    s.save(&mut t).unwrap();
    assert_eq!(check(&t).status, MANUAL);
    assert_eq!(check(&t).next_action, NextAction::Adjust);
    assert!(s
        .supplement("qa", &t.updated, "f", vec!["".into(); 4])
        .is_err());
    let t = s
        .supplement(
            "qa",
            &t.updated,
            "f",
            ["45", "15", "20", "10"].map(String::from).to_vec(),
        )
        .unwrap();
    assert_eq!(check(&t).status, BALANCED);
}

#[test]
fn action_order_follows_source_repairs() {
    let mut t = sample();
    t.rows[0].state = "excluded".into();
    t.rows[1].state = "draft".into();
    t.rows.push(Record {
        id: "alt".into(),
        ..t.rows[1].clone()
    });
    t.conflicts();
    let c = check(&t);
    assert_eq!(c.next_action, NextAction::Conflict);
    assert!(c.reason.contains("未匹配到银行原始对账单"));
    assert!(c.reason.contains("尚未通过复核"));
    assert!(c.initial_diff.is_empty() && c.journal.is_empty());
    t.rows[2].state = "excluded".into();
    t.conflicts();
    assert_eq!(check(&t).next_action, NextAction::Review);
    t.rows[1].state = "confirmed".into();
    assert_eq!(check(&t).next_action, NextAction::Statement);
    t.rows[0].state = "confirmed".into();
    assert_eq!(check(&t).next_action, NextAction::Adjust);
    t.rows[1].adjustments_confirmed = true;
    assert_eq!(check(&t).next_action, NextAction::Done);
}

#[test]
fn only_missing_forms_permit_manual_journal_and_the_form_takes_precedence() {
    let mut t = sample();
    t.rows[0].journal = Some("120".into());
    let c = check(&t);
    assert_eq!(c.status, BALANCED);
    assert_eq!(c.journal_source, "余额调节表");
    t.rows[1].amounts[0].clear();
    let c = check(&t);
    assert!(c.journal.is_empty());
    assert_eq!(c.next_action, NextAction::Review);
    assert_eq!(c.status, MANUAL);
    t.rows[1].state = "excluded".into();
    let c = check(&t);
    assert_eq!(c.journal_source, "手工补录");
    assert_eq!(c.status, OK);
}

#[test]
fn exact_differences_and_incomplete_printed_totals_are_never_auto_passed() {
    let mut t = sample();
    t.rows[1].amounts[2].clear();
    let c = check(&t);
    assert_eq!(c.status, MANUAL);
    assert_eq!(c.next_action, NextAction::Review);
    assert_eq!(c.final_diff, "0");
    t.rows[1].amounts[3] = "130.01".into();
    let c = check(&t);
    assert_eq!(c.status, WRONG);
    assert_eq!(c.next_action, NextAction::Investigate);
    t.rows[1].amounts[0] = rust_decimal::Decimal::MAX.to_string();
    t.rows[0].amounts[0] = "-0.01".into();
    let c = check(&t);
    assert_eq!(c.status, MANUAL);
    assert_eq!(c.next_action, NextAction::Investigate);
    assert!(c.initial_diff.is_empty());
    assert!(c.reason.contains("精度"));
}

#[test]
fn action_keys_are_stable_for_the_desktop() {
    for (action, key) in [
        (NextAction::Done, "done"),
        (NextAction::Conflict, "conflict"),
        (NextAction::Review, "review"),
        (NextAction::Statement, "statement"),
        (NextAction::Journal, "journal"),
        (NextAction::Form, "form"),
        (NextAction::Adjust, "adjust"),
        (NextAction::Investigate, "investigate"),
    ] {
        let value = serde_json::to_value(Check {
            next_action: action,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(value["next_action"], key);
        assert!(!action.label().is_empty());
    }
}
