use super::*;
use crate::{Doc, Record};
use serde_json::json;
use std::path::Path;

fn task(month: &str) -> Task {
    let r = Record {
        bank: "GT".into(),
        account: "0001".into(),
        currency: "USD".into(),
        date: crate::month_end(month).unwrap(),
        state: "auto".into(),
        page: 1,
        end_page: 1,
        ..Default::default()
    };
    Task {
        month: month.into(),
        id: month.into(),
        docs: ["bank", "form"]
            .map(|kind| Doc {
                kind: kind.into(),
                company: "甲".into(),
                selected: true,
                done: true,
                count: 1,
                ..Default::default()
            })
            .to_vec(),
        rows: vec![
            Record {
                id: "b".into(),
                amounts: vec!["103.20".into()],
                ..r.clone()
            },
            Record {
                id: "f".into(),
                source: 1,
                amounts: ["100", "103.20", "103.20", "103.2"]
                    .map(String::from)
                    .to_vec(),
                adjustments: ["3.20", "0", "0", "0"].map(|v| Some(v.into())).to_vec(),
                ..r
            },
        ],
        ..Default::default()
    }
}
fn state(t: &Task) -> Summary {
    summarize(t, &matching::reconcile(t))
}

#[test]
fn stale_carry_blocks_repeat_payment_before_and_after_acknowledgement() {
    let store = Store::open(Path::new(":memory:")).unwrap();
    let mut prior = task("2020-03");
    let id = setup(&store, &mut prior);
    store.save(&mut prior).unwrap();
    let mut current = task("2020-04");
    seed(&store, &mut current).unwrap();
    store.save(&mut current).unwrap();
    let pay = json!({"action":"clear","id":id,"date":"2020-04-04","amount":"1.20","evidence":"voucher A"});
    crate::monthly::apply(&store, &prior.id, &prior.updated, "tracking", pay.clone()).unwrap();
    let error = crate::monthly::apply(
        &store,
        &current.id,
        &current.updated,
        "tracking",
        pay.clone(),
    )
    .unwrap_err();
    assert!(error.contains("上月"));
    let notice = crate::monthly::check_prior(&store, &current)
        .unwrap()
        .unwrap();
    let refreshed = crate::monthly::apply(
        &store,
        &current.id,
        &current.updated,
        "refresh_prior",
        json!({"token":notice.token,"note":"已核对上月凭证"}),
    )
    .unwrap();
    assert_eq!(refreshed.tracking.items[0].left, "2");
    let repeat = crate::monthly::apply(&store, &current.id, &refreshed.updated, "tracking", pay)
        .unwrap_err();
    assert!(repeat.contains("重复"));
}

#[test]
fn prior_refresh_detects_partial_and_final_clear_without_reusing_detail_ids() {
    let store = Store::open(Path::new(":memory:")).unwrap();
    let mut prior = task("2020-03");
    let id = setup(&store, &mut prior);
    let mut current = task("2020-04");
    refresh_prior(&mut current, None);
    assert!(!prior_changed(&current, None));
    assert!(prior_changed(&current, Some(&prior)));
    refresh_prior(&mut current, Some(&prior));
    prior.updated = "different timestamp".into();
    prior.rows[0].note = "unrelated comment".into();
    prior.id = "copy".into();
    assert!(!prior_changed(&current, Some(&prior)));
    apply(
        &store,
        &mut prior,
        json!({"action":"clear","id":id,"amount":"2","date":"2020-04-03","evidence":"receipt 1"}),
    )
    .unwrap();
    assert!(prior_changed(&current, Some(&prior)));
    refresh_prior(&mut current, Some(&prior));
    assert_eq!(current.tracking.items[0].left, "1.2");
    assert_eq!(current.tracking.items[0].payments.len(), 1);
    let key = state(&current).suggestions[0].source.key.clone();
    let mut add = json!({"action":"register","key":key,"amount":"1","detail":"receipt A","first":"2020-04-01","owner":"A","plan":"2020-04-22"});
    apply(&store, &mut current, add.clone()).unwrap();
    let original = current.tracking.items[1].id.clone();
    apply(
        &store,
        &mut prior,
        json!({"action":"clear","id":id,"amount":"1.2","date":"2020-04-04","evidence":"receipt 2"}),
    )
    .unwrap();
    assert!(prior_changed(&current, Some(&prior)));
    refresh_prior(&mut current, Some(&prior));
    assert_eq!(current.tracking.items.len(), 1);
    assert_eq!(current.tracking.items[0].id, original);
    assert!(!prior_changed(&current, Some(&prior)));
    add["detail"] = json!("receipt B");
    apply(&store, &mut current, add).unwrap();
    assert_ne!(current.tracking.items[1].id, original);
}

#[test]
fn refresh_keeps_local_changes_and_legacy_history_and_appends_new_once() {
    let store = Store::open(Path::new(":memory:")).unwrap();
    let mut prior = task("2020-03");
    let id = setup(&store, &mut prior);
    let mut current = task("2020-04");
    refresh_prior(&mut current, Some(&prior));
    apply(&store,&mut current,json!({"action":"clear","id":id,"date":"2020-04-05","amount":"1.2","evidence":"local proof"})).unwrap();
    assert!(!prior_changed(&current, Some(&prior)));
    let mut extra = prior.tracking.items[0].clone();
    extra.id = "new-prior-item".into();
    prior.tracking.items.push(extra);
    prior.tracking.items[0].owner = "changed upstream".into();
    assert!(prior_changed(&current, Some(&prior)));
    for _ in 0..2 {
        refresh_prior(&mut current, Some(&prior));
    }
    assert_eq!(current.tracking.items.len(), 2);
    assert_eq!(current.tracking.items[0].left, "2");
    assert_eq!(
        current.tracking.items[0].payments[0].evidence,
        "local proof"
    );
    assert!(!prior_changed(&current, Some(&prior)));
    let mut data = serde_json::to_value(&current.tracking).unwrap();
    data.as_object_mut().unwrap().remove("baseline");
    current.tracking = serde_json::from_value(data).unwrap();
    prior.tracking.items.clear();
    assert!(prior_changed(&current, Some(&prior)));
    refresh_prior(&mut current, Some(&prior));
    assert_eq!(current.tracking.items.len(), 2);
    assert!(!prior_changed(&current, Some(&prior)));
}
fn setup(s: &Store, t: &mut Task) -> String {
    let before = state(t);
    assert_eq!((before.open, before.unassigned), (1, 1));
    let key = before.suggestions[0].source.key.clone();
    let payload =
        json!({"action":"register","key":key,"amount":"3.20","owner":"A","plan":"2020-04-20"});
    apply(s, t, payload.clone()).unwrap();
    assert!(apply(s, t, payload).is_err());
    let after = state(t);
    assert_eq!((after.open, after.unassigned, after.overdue), (1, 0, 1));
    t.tracking.items[0].id.clone()
}

#[test]
fn requires_evidence_retains_exact_remainder_and_keeps_adjustments() {
    let store = Store::open(Path::new(":memory:")).unwrap();
    let mut t = task("2020-03");
    let original = t.rows.clone();
    let id = setup(&store, &mut t);
    for (n, d, proof) in [
        ("4", "2020-04-01", "证据"),
        ("0", "2020-04-01", "证据"),
        ("1", "2020-03-31", "证据"),
        ("1", "2020-04-01", " "),
    ] {
        assert!(apply(
            &store,
            &mut t,
            json!({"action":"clear","id":id,"date":d,"amount":n,"evidence":proof})
        )
        .is_err())
    }
    let partial =
        json!({"action":"clear","id":id,"date":"2020-04-01","amount":"1.01","evidence":"凭证 1"});
    apply(&store, &mut t, partial.clone()).unwrap();
    assert_eq!(t.tracking.items[0].left, "2.19");
    assert!(apply(&store, &mut t, partial).is_err());
    apply(
        &store,
        &mut t,
        json!({"action":"clear","id":id,"date":"2020-04-01","amount":"2.19","evidence":"凭证 2"}),
    )
    .unwrap();
    assert_eq!(state(&t).open, 0);
    assert_eq!(t.rows, original);
    assert_eq!(matching::reconcile(&t)[0].status, matching::BALANCED);
    store.save(&mut t).unwrap();
    let mut next = task("2020-04");
    seed(&store, &mut next).unwrap();
    assert!(next.tracking.items.is_empty());
}

#[test]
fn cross_month_carry_uses_one_closed_version_and_never_matches_by_amount_alone() {
    let store = Store::open(Path::new(":memory:")).unwrap();
    let mut old = task("2020-03");
    let id = setup(&store, &mut old);
    store.save(&mut old).unwrap();
    // Simulate a previously sealed period without exercising the independent
    // monthly close workflow. Loading older backups preserves their flags.
    old.closing.closed = true;
    store
        .0
        .execute(
            "UPDATE tasks SET data=? WHERE id=?",
            rusqlite::params![serde_json::to_string(&old).unwrap(), &old.id],
        )
        .unwrap();
    let mut other = task("2020-03");
    other.id = "second".into();
    store.save(&mut other).unwrap();
    let mut next = task("2020-04");
    let original = next.rows.clone();
    seed(&store, &mut next).unwrap();
    seed(&store, &mut next).unwrap();
    assert_eq!(next.tracking.prior, old.id);
    assert_eq!(next.tracking.items.len(), 1);
    let status = state(&next);
    assert_eq!(
        (status.open, status.unassigned, status.repeated.len()),
        (2, 1, 1)
    );
    let key = &status.suggestions[0].source.key;
    assert!(apply(
        &store,
        &mut next,
        json!({"action":"link","key":key,"id":id,"amount":"3.2"})
    )
    .is_err());
    next.rows.iter_mut().for_each(|r| r.currency = "NGN".into());
    let separate = state(&next);
    assert_eq!(separate.absent.len(), 1);
    assert!(separate.suggestions[0].candidates.is_empty());
    next.rows = original.clone();
    apply(
        &store,
        &mut next,
        json!({"action":"link","key":key,"id":id,"amount":"3.20","evidence":"同一未入账凭证 A1"}),
    )
    .unwrap();
    assert_eq!(state(&next).open, 1);
    assert_eq!(state(&next).unassigned, 0);
    assert_eq!(next.rows, original);
    assert_eq!(next.tracking.items[0].left, "3.2");
}
#[test]
fn split_needs_source_detail_and_changed_subtotals_reopen_the_gate() {
    let store = Store::open(Path::new(":memory:")).unwrap();
    let mut t = task("2020-03");
    let key = state(&t).suggestions[0].source.key.clone();
    let mut p =
        json!({"action":"register","key":key,"amount":"1.45","owner":"A","plan":"2020-04-20"});
    assert!(apply(&store, &mut t, p.clone()).is_err());
    p["detail"] = json!("银行回单 002");
    p["first"] = json!("2020-03-10");
    apply(&store, &mut t, p).unwrap();
    assert_eq!(state(&t).suggestions[0].remaining, "1.75");
    t.docs[1].hash = "new".into();
    assert_eq!(state(&t).changed.len(), 1);
    assert_eq!(state(&t).suggestions[0].remaining, "3.2");
    t.rows[1].state = "pending".into();
    assert!(state(&t).suggestions.is_empty());
}
#[test]
fn refuses_rounding_and_cross_precision_overflow() {
    assert!(subtract(
        Decimal::MAX,
        amount("0.0000000000000000000000000001").unwrap()
    )
    .is_err());
    assert!(subtract(Decimal::MAX, amount("0.1").unwrap()).is_err());
}

#[test]
fn monthly_actions_persist_and_cannot_overwrite_a_newer_revision() {
    let store = Store::open(Path::new(":memory:")).unwrap();
    let mut t = task("2020-03");
    store.save(&mut t).unwrap();
    let key = state(&t).suggestions[0].source.key.clone();
    let register =
        json!({"action":"register","key":key,"amount":"3.2","plan":"2020-04-20","owner":"经办人"});
    let saved =
        crate::monthly::apply(&store, &t.id, &t.updated, "tracking", register.clone()).unwrap();
    assert!(crate::monthly::apply(&store, &t.id, &t.updated, "tracking", register).is_err());
    let id = saved.tracking.items[0].id.clone();
    let assigned = crate::monthly::apply(
        &store,
        &t.id,
        &saved.updated,
        "tracking",
        json!({"action":"assign","id":id,"owner":"B","plan":"2020-05-10"}),
    )
    .unwrap();
    assert_eq!(assigned.tracking.items[0].owner, "B");
    let cancelled = crate::monthly::apply(
        &store,
        &t.id,
        &assigned.updated,
        "tracking",
        json!({"action":"void","id":id,"evidence":"登记类型错误，改按凭证明细登记"}),
    )
    .unwrap();
    let summary = state(&cancelled);
    assert_eq!(summary.unassigned, 1);
    assert_eq!(summary.suggestions[0].remaining, "3.2");
    assert_eq!(store.load(&t.id).unwrap().rows, t.rows);
}
