use super::*;
use crate::{Doc, Record};
use rust_xlsxwriter::Workbook;
use serde_json::json;
use std::path::Path;

fn sample() -> Task {
    Task {
        month: "2026-11".into(),
        id: "sample".into(),
        docs: vec![Doc {
            kind: "bank".into(),
            company: "示例".into(),
            done: true,
            selected: true,
            ..Default::default()
        }],
        rows: vec![Record {
            id: "b".into(),
            account: "0002".into(),
            bank: "GT Bank".into(),
            currency: "USD".into(),
            date: "2026-11-30".into(),
            amounts: vec!["0".into()],
            journal: Some("0".into()),
            state: "auto".into(),
            page: 1,
            end_page: 1,
            ..Default::default()
        }],
        ..Default::default()
    }
}
fn account(value: &str) -> Account {
    Account {
        account: value.into(),
        company: "示例".into(),
        bank: "GT".into(),
        currency: "USD".into(),
        ..Default::default()
    }
}
fn store() -> Store {
    Store::open(Path::new(":memory:")).unwrap()
}
fn summary(t: &Task) -> Summary {
    summarize(t, &mut matching::reconcile(t))
}

fn combined_fixture() -> (Task, Check) {
    let mut t = sample();
    t.scope.confirmed = true;
    t.scope.accounts = vec![account("0002"), account("0003")];
    t.docs.push(Doc {
        kind: "form".into(),
        ..t.docs[0].clone()
    });
    t.rows[0].amounts = vec!["70".into()];
    t.rows.push(Record {
        id: "other".into(),
        account: "0003".into(),
        amounts: vec!["30".into()],
        ..t.rows[0].clone()
    });
    t.rows.push(Record {
        id: "sheet".into(),
        source: 1,
        amounts: vec!["100".into(); 4],
        ..t.rows[0].clone()
    });
    // Physical rows may occur in a different order than the register. The
    // form's main account is not necessarily the first bank ID in the check.
    let c = Check {
        company: "示例".into(),
        bank: "GT BANK".into(),
        currency: "USD".into(),
        account: "0002".into(),
        date: "2026-11-30".into(),
        banks: vec!["other".into(), "b".into()],
        forms: vec!["sheet".into()],
        combined_accounts: vec!["0003".into(), "0002".into()],
        combined_balances: vec!["30".into(), "70".into()],
        statement: "100".into(),
        journal_source: "余额调节表".into(),
        status: matching::OK.into(),
        next_action: NextAction::Done,
        ..Default::default()
    };
    (t, c)
}

#[test]
fn combined_check_covers_each_member_with_one_shared_form() {
    let (mut t, c) = combined_fixture();
    let mut checks = vec![c];
    let s = summarize(&t, &mut checks);
    assert_eq!(
        (s.total, s.covered, s.matched, s.missing, s.outside),
        (2, 2, 2, 0, 0)
    );
    assert_eq!(checks.len(), 1);
    assert_eq!(checks[0].forms, ["sheet"]);
    assert!(s
        .positions
        .iter()
        .all(|p| p.bank == "已核实" && p.form == "合并表 · 已核实" && p.status == matching::OK));
    assert!(
        crate::monthly::gate(&t, &checks, &s, &Default::default(), vec![])
            .issues
            .is_empty()
    );

    t.rows[1].state = "pending".into();
    checks[0].status = matching::MANUAL.into();
    let s = summarize(&t, &mut checks);
    assert_eq!((s.covered, s.matched, s.missing), (1, 0, 0));
    assert_eq!(s.positions[0].bank, "已核实");
    assert_eq!(s.positions[1].bank, "待复核");
}

#[test]
fn combined_check_reports_each_unregistered_member_and_requires_full_waiver() {
    let (mut t, mut c) = combined_fixture();
    for i in 0..2 {
        let mut partial = t.clone();
        let omitted = partial.scope.accounts.remove(i);
        let mut checks = vec![c.clone()];
        let s = summarize(&partial, &mut checks);
        assert_eq!(
            (s.total, s.covered, s.matched, s.outside, s.missing),
            (1, 1, 1, 1, 0)
        );
        assert_eq!(s.outside_accounts[0].account, omitted.account);
        assert_eq!(s.outside_accounts[0].source, c.date);
        assert_eq!(checks.len(), 1);
        assert!(
            !crate::monthly::gate(&partial, &checks, &s, &Default::default(), vec![])
                .issues
                .is_empty()
        );
    }
    t.scope.accounts[0].waiver = "仅主户".into();
    c.status = matching::MANUAL.into();
    c.next_action = NextAction::Investigate;
    assert!(!is_waived(&t, &c));
    let mut checks = vec![c.clone()];
    let s = summarize(&t, &mut checks);
    assert_eq!((s.total, s.waived, s.covered, s.matched), (1, 1, 1, 0));
    assert!(
        crate::monthly::gate(&t, &checks, &s, &Default::default(), vec![])
            .issues
            .iter()
            .any(|s| s.contains("组仍待确认"))
    );
    t.scope.accounts[1].waiver = "另一户".into();
    assert!(is_waived(&t, &c));
    checks[0].status = matching::WRONG.into();
    let s = summarize(&t, &mut checks);
    assert!(
        crate::monthly::gate(&t, &checks, &s, &Default::default(), vec![])
            .issues
            .iter()
            .any(|s| s.contains("调节不符"))
    );
}

#[test]
fn termination_cutoff_requires_a_confirmed_date_and_exact_identity() {
    let mut t = sample();
    assert!(valid_cutoff(&t, &t.rows[0]));
    t.scope.accounts = vec![Account {
        closed: "2026-11-15".into(),
        ..account("0002")
    }];
    t.rows[0].date = "2026-11-15".into();
    assert!(!valid_cutoff(&t, &t.rows[0]));
    t.scope.confirmed = true;
    assert!(valid_cutoff(&t, &t.rows[0]));
    for mismatch in [
        "company", "bank", "account", "currency", "date", "month", "source",
    ] {
        let mut other = t.clone();
        match mismatch {
            "company" => other.docs[0].company = "其他".into(),
            "bank" => other.rows[0].bank = "ECO".into(),
            "account" => other.rows[0].account = "2".into(),
            "currency" => other.rows[0].currency = "EUR".into(),
            "date" => other.rows[0].date = "2026-11-14".into(),
            "month" => other.month = "2026-12".into(),
            _ => other.rows[0].source = 9,
        }
        assert!(!valid_cutoff(&other, &other.rows[0]), "{mismatch}");
    }
    t.scope.accounts[0].closed = "2026-11-31".into();
    t.rows[0].date = "2026-11-31".into();
    assert!(!valid_cutoff(&t, &t.rows[0]));
}

#[test]
fn missing_pair_only_after_confirmation_and_excluded_rows_are_not_coverage() {
    let mut t = sample();
    t.scope.accounts = vec![
        account("0002"),
        account("0003"),
        Account {
            currency: "NGN".into(),
            ..account("0002")
        },
    ];
    let mut checks = matching::reconcile(&t);
    let s = summarize(&t, &mut checks);
    assert_eq!((s.total, s.covered, s.missing, checks.len()), (0, 0, 0, 1));
    apply(&store(), &mut t, json!({"op":"confirm"})).unwrap();
    let s = summarize(&t, &mut checks);
    assert_eq!(
        (s.total, s.covered, s.matched, s.missing, s.outside),
        (3, 1, 1, 2, 0)
    );
    assert_eq!(checks.len(), 3);
    assert!(checks.iter().skip(1).all(|c| c.status == matching::MANUAL
        && c.banks.is_empty()
        && c.forms.is_empty()
        && c.statement.is_empty()
        && c.initial_diff.is_empty()));
    t.rows[0].state = "excluded".into();
    let s = summary(&t);
    assert_eq!((s.covered, s.missing), (0, 3));
}

#[test]
fn identity_conflicts_unknown_sources_and_unrelated_accounts() {
    let mut t = sample();
    t.scope.accounts = vec![account("0002")];
    t.scope.confirmed = true;
    for field in ["company", "bank", "account", "currency", "date"] {
        let mut bad = t.clone();
        match field {
            "company" => bad.docs[0].company = "另一公司".into(),
            "bank" => bad.rows[0].bank = "ECO".into(),
            "account" => bad.rows[0].account = "2".into(),
            "currency" => bad.rows[0].currency = "NGN".into(),
            _ => bad.rows[0].date = "2026-10-31".into(),
        }
        let s = summary(&bad);
        assert_eq!((s.missing, s.outside, s.covered), (1, 1, 0));
    }
    t.rows[0].state = "pending".into();
    let s = summary(&t);
    assert_eq!((s.missing, s.outside, s.covered), (0, 0, 0));
    t.rows[0].state = "auto".into();
    t.rows.push(Record {
        id: "b2".into(),
        ..t.rows[0].clone()
    });
    t.conflicts();
    let s = summary(&t);
    assert_eq!((s.total, s.covered, s.matched), (1, 0, 0));
}

#[test]
fn mid_month_termination_and_waiver_expiry() {
    let store = store();
    let mut t = sample();
    for a in [
        Account {
            waiver: "临时说明".into(),
            ..account("0002")
        },
        Account {
            opened: "2026-11-10".into(),
            closed: "2026-11-15".into(),
            ..account("0003")
        },
        Account {
            opened: "2026-12-01".into(),
            ..account("0004")
        },
        Account {
            closed: "2026-10-31".into(),
            ..account("0005")
        },
    ] {
        apply(&store, &mut t, json!({"op":"upsert","account":a})).unwrap()
    }
    apply(&store, &mut t, json!({"op":"confirm"})).unwrap();
    assert!(!t.scope.accounts[0].waived_at.is_empty());
    let mut checks = matching::reconcile(&t);
    let s = summarize(&t, &mut checks);
    assert_eq!(
        (s.total, s.covered, s.matched, s.missing, s.waived, s.outside),
        (1, 0, 0, 1, 1, 0)
    );
    assert_eq!(checks[1].date, "2026-11-15");
    assert!(is_waived(&t, &checks[0]));
    assert!(!is_waived(&t, &checks[1]));
    store.save(&mut t).unwrap();
    let mut next = Task {
        month: "2026-12".into(),
        ..Default::default()
    };
    seed(&store, &mut next).unwrap();
    assert!(!next.scope.confirmed);
    assert_eq!(next.scope.from_month, "2026-11");
    assert_eq!(next.scope.accounts.len(), 2);
    assert!(next.scope.accounts[0].waiver.is_empty());
    assert_eq!(next.scope.accounts[0].id, t.scope.accounts[0].id);
    assert!(next.rows.is_empty());
}

fn draft(s: &Store, t: &Task) -> Vec<draft::Suggestion> {
    crate::workspace::snapshot(s, &t.id, &t.updated)
        .unwrap()
        .scope
        .suggestions
}

#[test]
fn draft_is_automatic_scoped_deduplicated_and_reversible() {
    let s = store();
    let mut t = sample();
    t.docs.push(Doc {
        kind: "form".into(),
        ..t.docs[0].clone()
    });
    t.rows.push(Record {
        source: 1,
        id: "form".into(),
        bank: "GT".into(),
        amounts: vec!["0".into(); 4],
        ..t.rows[0].clone()
    });
    t.rows.push(Record {
        id: "different-currency".into(),
        currency: "EUR".into(),
        ..t.rows[0].clone()
    });
    t.rows.push(Record {
        id: "ignored".into(),
        account: "0008".into(),
        state: "excluded".into(),
        ..t.rows[0].clone()
    });
    s.save(&mut t).unwrap();
    let suggestions = draft(&s, &t);
    assert_eq!(suggestions.len(), 2);
    assert!(suggestions.iter().all(|x| x.warning.is_empty()));
    assert_eq!(suggestions[1].statements, 1);
    assert_eq!(suggestions[1].forms, 1);
    assert!(s.load(&t.id).unwrap().scope.accounts.is_empty());
    let id = suggestions[1].account.id.clone();
    let action = |a: &Task, data| crate::monthly::apply(&s, &a.id, &a.updated, "scope", data);
    let hold = action(&t, json!({"op":"defer","id":id,"deferred":true})).unwrap();
    assert!(draft(&s, &hold)[1].deferred);
    assert!(action(&hold, json!({"op":"adopt","ids":[id]})).is_err());
    let restored = action(&hold, json!({"op":"defer","id":id,"deferred":false})).unwrap();
    assert!(action(&t, json!({"op":"adopt","ids":[id]})).is_err());
    let a = action(&restored, json!({"op":"confirm","include":[id]})).unwrap();
    assert_eq!(a.scope.accounts.len(), 1);
    assert_eq!(a.scope.accounts[0].account, "0002");
    assert!(a.scope.confirmed);
    assert_eq!(draft(&s, &a).len(), 1);
    assert!(action(&a, json!({"op":"reopen","reason":" "})).is_err());
    assert!(action(&a, json!({"op":"remove","id":id})).is_err());
    let unlocked = action(&a, json!({"op":"reopen","reason":"更正"})).unwrap();
    let removed = action(&unlocked, json!({"op":"remove","id":id})).unwrap();
    assert!(removed.scope.accounts.is_empty());
    assert!(draft(&s, &removed)
        .iter()
        .any(|d| d.account.id == id && d.deferred));
    assert_eq!(removed.rows.len(), t.rows.len());
}

#[test]
fn uncertain_or_closed_accounts_are_never_bulk_accepted() {
    let s = store();
    let mut past = sample();
    past.id = "prior".into();
    past.month = "2026-10".into();
    past.scope.accounts = vec![Account {
        closed: "2026-10-29".into(),
        ..account("0002")
    }];
    past.scope.confirmed = true;
    s.save(&mut past).unwrap();
    let mut t = sample();
    for (number, state, date) in [
        ("0003", "pending", "2026-11-30"),
        ("0004", "auto", "2026-10-31"),
        ("00**12", "auto", "2026-11-30"),
        ("", "auto", "2026-11-30"),
        ("0006", "auto", "2026-11-30"),
        ("0007", "auto", "2026-11-30"),
    ] {
        t.rows.push(Record {
            id: format!("item-{number}"),
            account: number.into(),
            state: state.into(),
            date: date.into(),
            ..t.rows[0].clone()
        });
    }
    t.rows.push(Record {
        id: "conflict".into(),
        account: "0006".into(),
        amounts: vec!["100".into()],
        ..t.rows[0].clone()
    });
    s.save(&mut t).unwrap();
    let items = draft(&s, &t);
    assert_eq!(items.len(), 6);
    let safe = &items[0].account.id;
    assert_eq!(items[0].account.account, "0007");
    assert!(items[0].warning.is_empty());
    assert!(items.iter().any(|d| d.warning.contains("已销户")));
    for x in &items[1..] {
        assert!(!x.warning.is_empty());
        assert!(apply(
            &s,
            &mut t,
            json!({"op":"confirm","include":[safe,x.account.id]})
        )
        .is_err());
        assert!(t.scope.accounts.is_empty() && !t.scope.confirmed);
    }
    assert!(apply(&s, &mut t, json!({"op":"adopt","ids":[safe,safe]})).is_err());
    assert!(apply(&s, &mut t, json!({"op":"adopt","ids":["foreign"]})).is_err());
    t.rows
        .iter_mut()
        .find(|r| r.account == "0007")
        .unwrap()
        .state = "excluded".into();
    s.save(&mut t).unwrap();
    assert!(!draft(&s, &t).iter().any(|x| x.account.id == *safe));
}

#[test]
fn new_evidence_does_not_change_confirmed_register_or_leak_into_another_month() {
    let s = store();
    let mut t = sample();
    apply(&s, &mut t, json!({"op":"upsert","account":account("0099")})).unwrap();
    s.save(&mut t).unwrap();
    let snap = crate::workspace::snapshot(&s, &t.id, &t.updated).unwrap();
    assert_eq!(snap.scope.draft_missing, 1);
    assert_eq!(snap.scope.missing, 0);
    assert_eq!(snap.scope.suggestions.len(), 1);
    apply(&s, &mut t, json!({"op":"confirm"})).unwrap();
    s.save(&mut t).unwrap();
    let x = draft(&s, &t);
    assert_eq!(x.len(), 1);
    assert!(apply(&s, &mut t, json!({"op":"adopt","ids":[x[0].account.id]})).is_err());
    let mut next = Task {
        month: "2026-12".into(),
        ..Default::default()
    };
    seed(&s, &mut next).unwrap();
    assert_eq!(next.scope.accounts.len(), 1);
    assert_eq!(next.scope.accounts[0].account, "0099");
    let mut first = sample();
    first.month = "2026-10".into();
    seed(&s, &mut first).unwrap();
    assert!(first.scope.accounts.is_empty());
}

#[test]
fn correcting_an_identity_requires_explicit_restore_of_the_old_spelling() {
    let s = store();
    let mut t = sample();
    let id = draft::current(&s, &t).unwrap()[0].account.id.clone();
    apply(&s, &mut t, json!({"op":"adopt","ids":[id]})).unwrap();
    let mut corrected = t.scope.accounts[0].clone();
    corrected.account = "0003".into();
    apply(&s, &mut t, json!({"op":"upsert","account":corrected})).unwrap();
    assert!(draft::current(&s, &t).unwrap()[0].deferred);
    assert!(apply(&s, &mut t, json!({"op":"confirm","include":[id]})).is_err());
    apply(&s, &mut t, json!({"op":"defer","id":id,"deferred":false})).unwrap();
    apply(&s, &mut t, json!({"op":"adopt","ids":[id]})).unwrap();
    assert_eq!(t.scope.accounts.len(), 2);
}

fn xlsx(kind: &str) -> Vec<u8> {
    let mut book = Workbook::new();
    let sheet = book.add_worksheet();
    sheet
        .write_row(
            2,
            1,
            ["子公司", "银行", "本地账号", "币种", "启用日期", "销户日期"],
        )
        .unwrap();
    sheet
        .write_row(
            3,
            1,
            ["示例", "GT", "00012345678901234567", "usd", "2025/1/1", ""],
        )
        .unwrap();
    match kind {
        "number" => {
            sheet.write_number(3, 3, 123.0).unwrap();
        }
        "formula" => {
            sheet.write_formula(3, 3, "=1+1").unwrap();
        }
        "dates" => {
            sheet.write_string(3, 6, "2023-01-01").unwrap();
        }
        "duplicate" => {
            sheet
                .write_row(4, 1, ["示例", "GT Bank", "00012345678901234567", "USD"])
                .unwrap();
        }
        _ => {}
    }
    book.save_to_buffer().unwrap()
}
#[test]
fn register_preserves_text_and_rejects_ambiguous_inputs() {
    let a = read_register(&xlsx("ok")).unwrap();
    assert_eq!(a[0].account, "00012345678901234567");
    assert_eq!(a[0].currency, "USD");
    assert_eq!(a[0].opened, "2025-01-01");
    for kind in ["number", "formula", "dates", "duplicate"] {
        assert!(read_register(&xlsx(kind)).is_err(), "{kind}")
    }
    let mut t = sample();
    let store = store();
    apply(&store, &mut t, json!({"op":"import","accounts":a})).unwrap();
    assert_eq!(t.scope.accounts.len(), 1);
    assert!(!t.scope.confirmed);
    let mut changed = a[0].clone();
    changed.closed = "2026-11-01".into();
    assert!(apply(
        &store,
        &mut t,
        json!({"op":"import","accounts":[account("005"),changed]})
    )
    .is_err());
    assert_eq!(t.scope.accounts.len(), 1);
}
