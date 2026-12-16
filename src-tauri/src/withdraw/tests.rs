use super::*;
use crate::{memory, monthly, tracking, workspace, Doc};
use serde_json::json;
use std::path::Path;

fn fixture() -> (Store, Task) {
    let store = Store::open(Path::new(":memory:")).unwrap();
    let mut t = Task {
        id: "2020-03".into(),
        month: "2020-03".into(),
        ..Default::default()
    };
    add(&mut t, "bank", "00123000");
    add(&mut t, "form", "00123000");
    store.save(&mut t).unwrap();
    (store, t)
}

fn add(t: &mut Task, kind: &str, account: &str) {
    let source = t.docs.len();
    t.docs.push(Doc {
        company: "甲".into(),
        kind: kind.into(),
        hash: format!("hash{source}"),
        done: true,
        selected: true,
        count: 1,
        path: format!("{source}.pdf"),
        ..Default::default()
    });
    t.rows.push(Record {
        source,
        id: format!("{source}:0"),
        page: 1,
        end_page: 1,
        bank: "GT".into(),
        account: account.into(),
        raw_account: account.into(),
        currency: "USD".into(),
        date: crate::month_end(&t.month).unwrap(),
        state: "auto".into(),
        amounts: if kind == "bank" {
            vec!["103".into()]
        } else {
            ["100", "103", "103", "103"].map(String::from).to_vec()
        },
        adjustments: ["3", "0", "0", "0"].map(|a| Some(a.into())).to_vec(),
        ..Default::default()
    });
}

fn retire(s: &Store, t: &mut Task, indices: &[usize]) {
    let tx = s.0.unchecked_transaction().unwrap();
    apply(s, t, indices).unwrap();
    t.rows.retain(|r| !indices.contains(&r.source));
    for &i in indices {
        t.docs[i].selected = false;
    }
    s.save(t).unwrap();
    tx.commit().unwrap();
}

fn manual_match(s: &Store, t: &mut Task) {
    t.rows[0].raw_account = "AB-00123000".into();
    t.rows[0].account = "AB-00123000".into();
    let date = t.rows[1].date.clone();
    manual::apply(
        s,
        t,
        json!({
            "action":"link", "bank_id":"0:0", "form_id":"1:0", "account":"00123000",
            "bank":"GT", "currency":"USD", "date":date, "identity_verified":true,
            "period_verified":true, "note":"已核对账号", "remember":true
        }),
    )
    .unwrap();
    s.save(t).unwrap();
}

fn rules(s: &Store) -> serde_json::Value {
    serde_json::to_value(memory::manage(s, None, json!({"action":"list"})).unwrap()).unwrap()
        ["rules"]
        .clone()
}

#[test]
fn manual_withdrawal_restores_other_side_and_drops_only_its_reference_and_drafts() {
    let (s, mut t) = fixture();
    let mut prior = t.clone();
    prior.id = "2020-02".into();
    prior.month = prior.id.clone();
    for r in &mut prior.rows {
        r.date = "2020-02-29".into();
    }
    manual_match(&s, &mut prior);
    add(&mut t, "bank", "99999999");
    manual_match(&s, &mut t);
    for r in &t.rows {
        s.write_draft(&t.id, r, Some(r)).unwrap();
    }
    assert_eq!(rules(&s)[0]["uses"], 2);
    assert_eq!(impact(&t, &[1]), (1, 0, 0));
    retire(&s, &mut t, &[1]);
    assert!(t.manual_links.is_empty());
    assert_eq!(t.rows[0].account, "AB-00123000");
    assert_eq!(rules(&s)[0]["uses"], 1);
    assert_eq!(rules(&s)[0]["month"], "2020-02");
    assert!(s.read_draft(&t.id, "2:0").unwrap().is_some());
    assert_eq!(
        s.0.query_row("SELECT count(*) FROM drafts", [], |r| r.get::<_, usize>(0))
            .unwrap(),
        1
    );
    retire(&s, &mut prior, &[0, 1]);
    assert_eq!(rules(&s), json!([]));
}

#[test]
fn rollback_and_closed_month_preserve_original_link_and_memory() {
    let (s, mut t) = fixture();
    manual_match(&s, &mut t);
    t.closing.closed = true;
    assert!(apply(&s, &mut t, &[1]).is_err());
    t.closing.closed = false;
    let tx = s.0.unchecked_transaction().unwrap();
    apply(&s, &mut t, &[1]).unwrap();
    tx.rollback().unwrap();
    assert_eq!(rules(&s)[0]["uses"], 1);
    assert_eq!(s.load(&t.id).unwrap().manual_links.len(), 1);
}

#[test]
fn withdrawing_a_form_cannot_reuse_a_suppressed_journal_or_change_other_accounts() {
    let (s, mut t) = fixture();
    add(&mut t, "bank", "999999");
    for i in [0, 2] {
        t.rows[i].journal = Some("103".into());
        t.rows[i].journal_note = "旧意见".into();
        t.rows[i].journal_evidence = "旧凭证".into();
    }
    let other = t.rows[2].clone();
    retire(&s, &mut t, &[1]);
    assert!(t.rows[0].journal.is_none());
    assert_eq!(t.rows[1], other);
    let checks = matching::reconcile(&t);
    assert_eq!(checks[0].next_action, matching::NextAction::Journal);
    assert!(checks[1].passed());
}

#[test]
fn chosen_peers_reopen_without_restoring_explicit_exclusions() {
    let (s, mut t) = fixture();
    add(&mut t, "bank", "00123000");
    add(&mut t, "bank", "00123000");
    s.save(&mut t).unwrap();
    let t = s
        .review(&t.id, &t.updated, t.rows[3].clone(), "exclude", false)
        .unwrap();
    let mut t = s
        .review(&t.id, &t.updated, t.rows[0].clone(), "choose", false)
        .unwrap();
    assert_eq!(t.rows[2].state, "excluded");
    retire(&s, &mut t, &[0]);
    assert_eq!(t.rows[1].state, "pending");
    assert!(t.rows[1].retain_separate);
    assert_eq!(t.rows[2].state, "excluded");
}

#[test]
fn long_short_removes_only_owned_rules_and_restores_surviving_spelling() {
    let (s, mut t) = fixture();
    t.rows[1].account = "AB-00123000".into();
    t.rows[1].raw_account = t.rows[1].account.clone();
    let mut existing = s.rules().unwrap();
    let key = crate::rule_key(&t.docs[0], &t.rows[0], "00123000");
    existing.accounts.insert(key, "00123000".into());
    s.set_rules(&existing).unwrap();
    pairing::apply(
        &s,
        &mut t,
        json!({
            "action":"confirm","bank_id":"0:0","form_id":"1:0","bank_verified":true,
            "local_account":"00123000","verified_bank":"GT","remember":true
        }),
    )
    .unwrap();
    assert_eq!(impact(&t, &[0, 1]), (0, 1, 0));
    assert_eq!(s.rules().unwrap().accounts.len(), 2);
    retire(&s, &mut t, &[0]);
    assert_eq!(t.rows[0].account, "AB-00123000");
    assert_eq!(impact(&t, &[1]), (0, 0, 0));
    assert_eq!(s.rules().unwrap().accounts, existing.accounts);
}

fn register(s: &Store, t: &mut Task) -> (String, String) {
    let key = workspace::project(t).tracking.suggestions[0]
        .source
        .key
        .clone();
    tracking::apply(
        s,
        t,
        json!({
            "action":"register","key":key,"amount":"3","owner":"经办人","plan":"2020-04-15"
        }),
    )
    .unwrap();
    (t.tracking.items[0].id.clone(), key)
}

#[test]
fn fully_paid_history_survives_replacement_and_must_be_reverified() {
    let (s, mut t) = fixture();
    let (id, key) = register(&s, &mut t);
    tracking::apply(
        &s,
        &mut t,
        json!({
            "action":"clear","id":id,"date":"2020-04-01","amount":"3","evidence":"凭证A"
        }),
    )
    .unwrap();
    assert_eq!(impact(&t, &[0, 1]), (0, 0, 1));
    retire(&s, &mut t, &[1]);
    add(&mut t, "form", "00123000");
    let snap = workspace::project(&t);
    assert!(snap.gate.issues.iter().any(|x| x.contains("来源")));
    assert_eq!(snap.tracking.changed, vec![id.clone()]);
    assert_eq!(snap.tracking.open, 0);
    let replacement = &snap.tracking.changes[0].choices[0].key;
    assert!(tracking::apply(
        &s,
        &mut t,
        json!({
            "action":"register","key":replacement,"amount":"3","owner":"A","plan":"2020-04-15"
        })
    )
    .is_err());
    let op = json!({"action":"verify_source","id":id,"key":key,"replacement":replacement,"evidence":"已复核新版凭证"});
    for field in ["key", "replacement", "evidence"] {
        let mut bad = op.clone();
        bad[field] = json!("");
        assert!(tracking::apply(&s, &mut t, bad).is_err());
    }
    s.save(&mut t).unwrap();
    let t = monthly::apply(&s, &t.id, &t.updated, "tracking", op).unwrap();
    let item = &t.tracking.items[0];
    assert_eq!(item.left, "0");
    assert_eq!(item.payments[0].evidence, "凭证A");
    assert_eq!(item.reviews[0].previous.form, "1:0");
    assert_eq!(item.source.form, "2:0");
    assert!(t.tracking.pending.is_empty());
    let after = workspace::project(&t).tracking;
    assert!(after.changes.is_empty() && after.suggestions.is_empty());
}

#[test]
fn carried_links_require_evidence_and_do_not_erase_prior_allocations() {
    let (s, mut prior) = fixture();
    let (id, _) = register(&s, &mut prior);
    s.save(&mut prior).unwrap();
    let mut t = Task {
        id: "2020-04".into(),
        month: "2020-04".into(),
        ..Default::default()
    };
    add(&mut t, "bank", "00123000");
    add(&mut t, "form", "00123000");
    tracking::seed(&s, &mut t).unwrap();
    let key = workspace::project(&t).tracking.suggestions[0]
        .source
        .key
        .clone();
    tracking::apply(
        &s,
        &mut t,
        json!({
            "action":"link","id":id,"key":key,"amount":"3","evidence":"上月在途A"
        }),
    )
    .unwrap();
    assert_eq!(impact(&t, &[0]), (0, 0, 1));
    retire(&s, &mut t, &[0]);
    add(&mut t, "bank", "00123000");
    assert!(tracking::apply(
        &s,
        &mut t,
        json!({
            "action":"clear","id":id,"amount":"3","date":"2020-04-01","evidence":"A"
        })
    )
    .is_err());
    let next = Task {
        month: "2020-05".into(),
        ..Default::default()
    };
    assert!(
        !monthly::check_prior(&s, &next)
            .unwrap()
            .unwrap()
            .can_refresh
    );
    tracking::apply(&s,&mut t,json!({
        "action":"verify_source","id":id,"key":key,"replacement":"independent","evidence":"已查明本月为新事项"
    })).unwrap();
    let summary = workspace::project(&t).tracking;
    assert!(summary.changes.is_empty());
    assert_eq!(summary.suggestions[0].remaining, "3");
    assert!(!summary.suggestions[0].held);
    assert_eq!(t.tracking.items[0].links[0].evidence, "上月在途A");
    assert_eq!(t.tracking.items[0].source.month, "2020-03");
    assert_eq!(t.tracking.items[0].left, "3");
    assert!(s.load(&prior.id).unwrap().tracking.items[0]
        .links
        .is_empty());
}

#[test]
fn pending_replacement_blocks_close_only_while_selected() {
    let (_, mut t) = fixture();
    t.docs[0].pending_replace = true;
    assert!(workspace::project(&t)
        .gate
        .issues
        .iter()
        .any(|s| s.contains("换新")));
    t.docs[0].selected = false;
    assert!(!workspace::project(&t)
        .gate
        .issues
        .iter()
        .any(|s| s.contains("换新")));
}

#[test]
fn temporary_hold_cannot_detach_or_duplicate_a_live_allocation() {
    let (s, mut t) = fixture();
    let (id, key) = register(&s, &mut t);
    t.docs[0].pending_replace = true;
    let summary = workspace::project(&t).tracking;
    assert!(summary.changes[0].waiting);
    assert!(tracking::apply(&s, &mut t, json!({
        "action":"verify_source","id":id,"key":key,"replacement":"independent","evidence":"旧件还待核实"
    })).is_err());
    t.docs[0].pending_replace = false;
    let summary = workspace::project(&t).tracking;
    assert!(summary.changes.is_empty() && summary.suggestions.is_empty());
}

#[test]
fn independently_confirmed_mapping_in_another_month_survives_withdrawal() {
    let (s, mut t) = fixture();
    t.rows[1].account = "AB-00123000".into();
    t.rows[1].raw_account = t.rows[1].account.clone();
    pairing::apply(
        &s,
        &mut t,
        json!({
            "action":"confirm","bank_id":"0:0","form_id":"1:0","bank_verified":true,
            "local_account":"00123000","verified_bank":"GT","remember":true
        }),
    )
    .unwrap();
    let mut other = Task {
        id: "2020-04".into(),
        month: "2020-04".into(),
        ..Default::default()
    };
    add(&mut other, "form", "AB-00123000");
    other.rows[0].account = "00123000".into();
    other.rows[0].state = "confirmed".into();
    s.save(&mut other).unwrap();
    let shared = crate::rule_key(&other.docs[0], &other.rows[0], "AB-00123000");
    retire(&s, &mut t, &[1]);
    let rules = s.rules().unwrap();
    assert_eq!(rules.accounts.len(), 1);
    assert_eq!(rules.accounts[&shared], "00123000");
    assert_eq!(s.load(&other.id).unwrap().updated, other.updated);
}

#[test]
fn source_review_rejects_smaller_subtotal_and_empty_or_wrong_direction() {
    let (s, mut t) = fixture();
    let (id, key) = register(&s, &mut t);
    retire(&s, &mut t, &[1]);
    add(&mut t, "form", "00123000");
    let f = &mut t.rows[1];
    f.amounts[0] = "101".into();
    f.adjustments[0] = Some("2".into());
    let summary = workspace::project(&t).tracking;
    assert!(summary.changes[0].choices.is_empty());
    let replacement = &summary.suggestions[0].source.key;
    assert!(tracking::apply(&s,&mut t,json!({
        "action":"verify_source","id":id,"key":key,"replacement":replacement,"evidence":"新版小计不足"
    })).is_err());
    t.rows[1].amounts[0] = "106".into();
    t.rows[1].adjustments.swap(0, 1);
    t.rows[1].adjustments[1] = Some("3".into());
    let summary = workspace::project(&t).tracking;
    assert!(summary.changes[0].choices.is_empty());
    assert!(!summary.suggestions[0].held);
    let replacement = &summary.suggestions[0].source.key;
    assert!(tracking::apply(&s,&mut t,json!({
        "action":"verify_source","id":id,"key":key,"replacement":replacement,"evidence":"收入变为付出"
    })).is_err());
    tracking::apply(
        &s,
        &mut t,
        json!({
            "action":"void","id":id,"evidence":"误登记，无付款记录"
        }),
    )
    .unwrap();
    assert!(t.tracking.pending.is_empty());
    assert!(workspace::project(&t).tracking.changed.is_empty());
}
