use super::*;
use crate::{monthly, workspace, Doc};
use serde_json::{json, Value};
use std::path::Path;

fn setup() -> (Store, Task) {
    let s = Store::open(Path::new(":memory:")).unwrap();
    let bank = Record {
        id: "b".into(),
        page: 1,
        end_page: 1,
        bank: "示例银行".into(),
        currency: "CNY".into(),
        state: "pending".into(),
        amounts: vec!["102.30".into()],
        issues: vec!["请核对末笔交易".into()],
        ..Default::default()
    };
    let form = Record {
        id: "f".into(),
        source: 1,
        bank: "示例银行南城支行".into(),
        account: "00012345".into(),
        raw_account: "00012345".into(),
        date: "2026-11-30".into(),
        amounts: vec!["102.30".into(); 4],
        ..bank.clone()
    };
    let mut t = Task {
        id: "m".into(),
        month: "2026-11".into(),
        docs: ["bank", "form"]
            .map(|k| Doc {
                hash: format!("doc-{k}"),
                kind: k.into(),
                selected: true,
                done: true,
                count: 1,
                company: "子公司甲".into(),
                ..Default::default()
            })
            .to_vec(),
        rows: vec![bank, form],
        ..Default::default()
    };
    s.save(&mut t).unwrap();
    (s, t)
}
fn payload(action: &str) -> Value {
    json!({"action":action,"bank_id":"b","form_id":"f","bank":"示例银行南城支行","account":"00012345",
        "date":"2026-11-30","currency":"CNY","identity_verified":true,"period_verified":true,"note":"已核对开户资料及银行查询期间"})
}
fn act(s: &Store, t: &Task, op: Value) -> Res<Task> {
    monthly::apply(s, &t.id, &t.updated, "manual", op)
}
fn snap(s: &Store, t: &Task) -> workspace::Snapshot {
    workspace::snapshot(s, &t.id, &t.updated).unwrap()
}

#[test]
fn missing_header_needs_verification_then_undo_restores_both_sources() {
    let (s, t) = setup();
    assert_eq!(snap(&s, &t).manual.recommendations.len(), 1);
    let held = act(&s, &t, payload("defer")).unwrap();
    assert_eq!(held.rows, t.rows);
    assert!(snap(&s, &held).manual.recommendations.is_empty());
    assert!(act(&s, &held, payload("link")).is_err());
    let restored = act(&s, &held, payload("undo")).unwrap();
    assert_eq!(snap(&s, &restored).manual.recommendations.len(), 1);
    let linked = act(&s, &restored, payload("link")).unwrap();
    assert!(act(&s, &restored, payload("undo")).is_err());
    assert!(act(&s, &linked, payload("link")).is_err());
    let saved = s.load(&t.id).unwrap();
    let state = snap(&s, &saved);
    assert_eq!(state.manual.links[0].original_bank, t.rows[0]);
    assert_eq!(state.manual.links[0].original_form, t.rows[1]);
    assert!(state.manual.banks.is_empty() && state.manual.forms.is_empty());
    assert_eq!(state.checks.len(), 1);
    let c = &state.checks[0];
    assert_eq!(c.account, "00012345");
    assert!(c.note.contains("手工匹配") && c.note.contains("银行查询期间"));
    assert_eq!(c.status, matching::MANUAL);
    assert_eq!(state.export.bank, 0);
    let unlinked = act(&s, &saved, payload("undo")).unwrap();
    assert_eq!(unlinked.rows, t.rows);
    assert_eq!(snap(&s, &unlinked).checks.len(), 2);
    assert_eq!(
        s.0.query_row("SELECT count(*) FROM logs WHERE action='manual'", [], |r| r
            .get::<_, usize>(0))
            .unwrap(),
        4
    );
    assert!(s.rules().unwrap().accounts.is_empty());
}
#[test]
fn incomplete_month_requires_explicit_cutoff_and_retains_original_period() {
    let (s, mut t) = setup();
    t.rows[0].date = t.month.clone();
    s.save(&mut t).unwrap();
    assert_eq!(snap(&s, &t).manual.recommendations.len(), 1);
    let mut missing = payload("link");
    missing["date"] = json!("2026-11");
    assert!(act(&s, &t, missing).is_err());
    let linked = act(&s, &t, payload("link")).unwrap();
    assert_eq!(linked.rows[0].date, "2026-11-30");
    assert_eq!(linked.rows[0].state, "pending");
    assert_eq!(act(&s, &linked, payload("undo")).unwrap().rows, t.rows);
}

#[test]
fn later_balance_change_survives_undo_and_is_never_approved_for_a_blank_identity() {
    let (s, t) = setup();
    let linked = act(&s, &t, payload("link")).unwrap();
    let mut x = linked.rows[0].clone();
    x.account = "different".into();
    assert!(s.review("m", &linked.updated, x, "confirm", false).is_err());
    assert!(s
        .review(
            "m",
            &linked.updated,
            linked.rows[1].clone(),
            "exclude",
            false
        )
        .is_err());
    let mut checked = linked;
    for i in [0, 1] {
        checked = s
            .review(
                "m",
                &checked.updated,
                checked.rows[i].clone(),
                "confirm",
                false,
            )
            .unwrap();
    }
    assert!(snap(&s, &checked).checks[0].passed());
    let mut edited = checked.rows[0].clone();
    edited.amounts[0] = "102.31".into();
    edited.note = "修正末笔余额".into();
    let changed = s
        .review("m", &checked.updated, edited, "confirm", false)
        .unwrap();
    assert!(!snap(&s, &changed).checks[0].passed());
    let undo = act(&s, &changed, payload("undo")).unwrap();
    assert!(undo.rows[0].account.is_empty() && !undo.rows[0].ready());
    assert_eq!(undo.rows[0].amounts[0], "102.31");
    assert_eq!(undo.rows[0].note, "修正末笔余额");
    assert_eq!(undo.rows[1].state, "confirmed");
}
#[test]
fn guard_rejects_cross_company_currency_period_duplicates_and_unverified_input() {
    let (s, t) = setup();
    for (field, bad) in [
        ("identity_verified", json!(false)),
        ("period_verified", json!(false)),
        ("note", json!(" ")),
        ("bank", json!("")),
        ("account", json!("***123")),
        ("currency", json!("USD")),
        ("date", json!("2026-11-10")),
        ("form_id", json!("b")),
        ("bank_id", json!("unknown")),
    ] {
        let mut op = payload("link");
        op[field] = bad;
        assert!(act(&s, &t, op).is_err(), "{field}");
    }
    for i in 0..6 {
        let mut bad = t.clone();
        match i {
            0 => bad.docs[0].company = "乙".into(),
            1 => bad.rows[0].currency = "USD".into(),
            2 => bad.rows[0].date = "2026-10-31".into(),
            3 => bad.rows[0].state = "excluded".into(),
            4 => bad.rows.push(Record {
                id: "third".into(),
                ..bad.rows[1].clone()
            }),
            _ => bad.closing.closed = true,
        }
        bad.conflicts();
        assert!(apply(&s, &mut bad, payload("link")).is_err(), "{i}");
    }
    let mut draft = t.rows[0].clone();
    draft.note = "暂存".into();
    s.write_draft(&t.id, &t.rows[0], Some(&draft)).unwrap();
    assert!(act(&s, &t, payload("link")).is_err());
    assert_eq!(s.read_draft(&t.id, "b").unwrap(), Some(draft));
    assert_eq!(s.load("m").unwrap().updated, t.updated);
}
#[test]
fn manual_selection_works_without_a_recommendation_and_does_not_tolerate_one_cent() {
    let (s, mut t) = setup();
    t.rows[0].account = "AB00012345".into();
    t.rows[0].date = "2026-11-30".into();
    for r in &mut t.rows {
        r.state = "auto".into();
        r.issues.clear();
    }
    t.rows[0].amounts[0] = "102.31".into();
    s.save(&mut t).unwrap();
    assert!(snap(&s, &t).manual.recommendations.is_empty());
    let linked = act(&s, &t, payload("link")).unwrap();
    let snap = snap(&s, &linked);
    assert_eq!(snap.checks.len(), 1);
    assert_eq!(snap.checks[0].initial_diff, "-0.01");
    assert!(!snap.checks[0].passed());
    let mut locked = linked.clone();
    locked.closing.closed = true;
    assert!(apply(&s, &mut locked, payload("undo")).is_err());
    assert_eq!(act(&s, &linked, payload("undo")).unwrap().rows, t.rows);
}
