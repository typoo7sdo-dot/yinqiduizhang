use super::*;
use crate::{Doc, Record};
use std::path::Path;

fn adopt_draft(s: &Store, t: &Task) -> Task {
    let suggestions = snapshot(s, &t.id, &t.updated).unwrap().scope.suggestions;
    let ids = suggestions
        .iter()
        .map(|item| &item.account.id)
        .collect::<Vec<_>>();
    monthly::apply(
        s,
        &t.id,
        &t.updated,
        "scope",
        serde_json::json!({"op":"adopt","ids":ids}),
    )
    .unwrap()
}

fn fixture() -> (Store, Task) {
    let store = Store::open(Path::new(":memory:")).unwrap();
    let row = Record {
        id: "bank".into(),
        account: "0001".into(),
        currency: "USD".into(),
        bank: "Demo".into(),
        date: "2024-02-29".into(),
        amounts: vec!["1234567890123456".into()],
        page: 1,
        end_page: 1,
        state: "auto".into(),
        ..Default::default()
    };
    let mut task = Task {
        id: "monthly".into(),
        month: "2024-02".into(),
        docs: ["bank", "form"]
            .map(|kind| Doc {
                kind: kind.into(),
                selected: true,
                company: "Test".into(),
                count: 1,
                done: true,
                ..Default::default()
            })
            .to_vec(),
        rows: vec![
            row.clone(),
            Record {
                id: "form".into(),
                source: 1,
                amounts: ["1234567890123456", "1234567890123456", "0", "0"]
                    .map(String::from)
                    .to_vec(),
                ..row.clone()
            },
            Record {
                id: "pending".into(),
                account: "0002".into(),
                state: "pending".into(),
                ..row.clone()
            },
            Record {
                id: "excluded".into(),
                state: "excluded".into(),
                ..row
            },
        ],
        ..Default::default()
    };
    store.save(&mut task).unwrap();
    (store, task)
}

#[test]
fn month_close_requires_provenance_and_records_only_completed_versions() {
    use serde_json::json;
    let (s, mut t) = fixture();
    t.rows.truncate(1);
    t.docs.truncate(1);
    t.rows[0].amounts = vec!["123".into()];
    s.save(&mut t).unwrap();
    let action =
        |task: &Task, area: &str, data| monthly::apply(&s, &task.id, &task.updated, area, data);
    let close = |task: &Task| action(task, "close", json!({"operator":"复核人"}));
    assert!(close(&t).is_err());
    t = adopt_draft(&s, &t);
    t = action(&t, "scope", json!({"op":"confirm"})).unwrap();
    assert!(close(&t).is_err());
    t = s
        .supplement(&t.id, &t.updated, "bank", vec!["123".into()])
        .unwrap();
    assert!(close(&t).is_err(), "旧补录未记录依据，不能完成月结");
    t = s
        .supplement(
            &t.id,
            &t.updated,
            "bank",
            vec!["123".into(), "本月账簿第3页".into(), "核对无误".into()],
        )
        .unwrap();
    t = close(&t).unwrap();
    assert!(t.closing.closed);
    assert_eq!(t.closing.versions.len(), 1);
    let register = t.closing.versions[0].register.as_ref().unwrap();
    assert!(register.confirmed);
    assert_eq!(register.accounts[0].account, "0001");
    let mut legacy = serde_json::to_value(&t).unwrap();
    legacy["closing"]["versions"][0]
        .as_object_mut()
        .unwrap()
        .remove("register");
    let mut legacy: Task = serde_json::from_value(legacy).unwrap();
    monthly::check_seal(&mut legacy).unwrap();
    assert!(legacy.closing.closed && legacy.closing.versions[0].register.is_none());
    assert!(t.closing.versions[0].checks[0]
        .journal_source
        .contains("第3页"));
    assert!(close(&t).is_err());
    let mut next = Task {
        id: "next".into(),
        month: "2024-03".into(),
        docs: t.docs.clone(),
        rows: t.rows.clone(),
        ..Default::default()
    };
    next.rows[0].date = "2024-03-31".into();
    next.rows[0].opening_balance = Some("121".into());
    monthly::seed(&s, &mut next).unwrap();
    s.save(&mut next).unwrap();
    let state = project(&next);
    assert_eq!(state.checks[0].status, matching::MANUAL);
    let key = state.gate.continuity[0].key.clone();
    let verified = action(
        &next,
        "continuity",
        json!({"key":key,"note":"更正单据已核实"}),
    )
    .unwrap();
    assert_eq!(project(&verified).checks[0].status, matching::OK);
    let next = adopt_draft(&s, &verified);
    let next = action(&next, "scope", json!({"op":"confirm"})).unwrap();
    assert!(current_project(&s, &next).unwrap().gate.issues.is_empty());
    let reopened = s
        .supplement(&t.id, &t.updated, "bank", vec!["".into()])
        .unwrap();
    assert!(!reopened.closing.closed);
    assert_eq!(reopened.closing.versions[0].checks[0].journal, "123");
    assert_eq!(project(&reopened).gate.changed.len(), 1);
    let notice = current_project(&s, &next).unwrap().gate.prior.unwrap();
    assert!(!notice.can_refresh);
    assert!(close(&next).is_err());
    let mut corrected = reopened;
    corrected.rows[0].amounts = vec!["130".into()];
    s.save(&mut corrected).unwrap();
    let corrected = s
        .supplement(
            &corrected.id,
            &corrected.updated,
            "bank",
            vec!["130".into(), "更正账簿".into(), "已核对".into()],
        )
        .unwrap();
    close(&corrected).unwrap();
    assert!(close(&next).is_err());
    let notice = current_project(&s, &next).unwrap().gate.prior.unwrap();
    assert!(notice.can_refresh);
    assert!(action(&next, "refresh_prior", json!({"note":"核对","token":"old"})).is_err());
    let updated = action(
        &next,
        "refresh_prior",
        json!({"note":"核对上期更正凭证","token":notice.token}),
    )
    .unwrap();
    let state = current_project(&s, &updated).unwrap();
    assert!(state.gate.prior.is_none());
    assert_eq!(state.gate.continuity[0].previous, "130");
    assert!(state.gate.continuity[0].note.is_empty());
    assert!(close(&updated).is_err());
}

#[test]
fn adjusted_close_requires_assignment_but_not_later_payment() {
    use serde_json::json;
    let (s, mut t) = fixture();
    t.rows.truncate(2);
    t.rows[0].amounts = vec!["100".into()];
    t.rows[1].amounts = ["110", "100", "100", "100"].map(String::from).to_vec();
    t.rows[1].adjustments = ["0", "10", "0", "0"].map(|x| Some(x.to_owned())).to_vec();
    s.save(&mut t).unwrap();
    let apply = |task: &Task, area: &str, payload| {
        monthly::apply(&s, &task.id, &task.updated, area, payload)
    };
    t = adopt_draft(&s, &t);
    t = apply(&t, "scope", json!({"op":"confirm"})).unwrap();
    let state = project(&t);
    assert_eq!(state.scope.matched, 1);
    assert_eq!(state.tracking.unassigned, 1);
    let close = json!({"operator":"审核人"});
    assert!(apply(&t, "close", close.clone()).is_err());
    let p = &state.tracking.suggestions[0].source;
    t = apply(
        &t,
        "tracking",
        json!({"action":"register","key":p.key,"amount":"10","owner":"同事","plan":"2024-03-05"}),
    )
    .unwrap();
    t = apply(&t, "close", close).unwrap();
    assert!(t.closing.closed);
    assert_eq!(t.closing.versions[0].open, 1);
    let mut after = Task {
        id: "after".into(),
        month: "2024-03".into(),
        ..Default::default()
    };
    tracking::seed(&s, &mut after).unwrap();
    scope::seed(&s, &mut after).unwrap();
    assert_eq!(after.tracking.items.len(), 1);
    assert_eq!(after.scope.accounts.len(), 1);
    assert!(!after.scope.confirmed);
    assert!(matching::reconcile(&after).is_empty());
}

#[test]
fn late_form_takes_priority_without_losing_the_supplement_or_prior_review() {
    let (store, mut task) = fixture();
    task.docs.truncate(1);
    task.rows.truncate(1);
    task.rows[0].state = "confirmed".into();
    task.rows[0].amounts = vec!["100".into()];
    task.docs[0].hash = "original".into();
    store.save(&mut task).unwrap();
    let form = Doc {
        kind: "form".into(),
        hash: "new".into(),
        done: false,
        count: 0,
        ..task.docs[0].clone()
    };
    let saved = store
        .supplement(&task.id, &task.updated, "bank", vec!["90".into()])
        .unwrap();
    let check = |t: &Task| {
        snapshot(&store, &t.id, &t.updated)
            .unwrap()
            .checks
            .remove(0)
    };
    assert_eq!(check(&saved).next_action, matching::NextAction::Form);
    assert!(append_documents(&store, &task.id, &task.updated, vec![form.clone()]).is_err());
    let duplicate = Doc {
        hash: "original".into(),
        ..form.clone()
    };
    assert!(append_documents(&store, &saved.id, &saved.updated, vec![duplicate]).is_err());
    let pending = append_documents(&store, &saved.id, &saved.updated, vec![form]).unwrap();
    assert!(snapshot(&store, &pending.id, &pending.updated).is_err());
    let mut resumed = store.load(&task.id).unwrap();
    assert_eq!(resumed.rows, saved.rows);
    resumed.docs[1].done = true;
    resumed.docs[1].count = 1;
    resumed.rows.push(Record {
        id: "1:0".into(),
        source: 1,
        journal: None,
        state: "auto".into(),
        amounts: ["80", "100", "100", "100"].map(String::from).to_vec(),
        adjustments: ["20", "0", "0", "0"].map(|v| Some(v.into())).to_vec(),
        ..resumed.rows[0].clone()
    });
    store.save(&mut resumed).unwrap();
    let result = check(&resumed);
    assert_eq!(result.status, matching::BALANCED);
    assert_eq!(result.journal, "80");
    assert_eq!(resumed.rows[0].journal.as_deref(), Some("90"));
    let excluded = store
        .review(
            &resumed.id,
            &resumed.updated,
            resumed.rows[1].clone(),
            "exclude",
            false,
        )
        .unwrap();
    assert_eq!(check(&excluded).next_action, matching::NextAction::Form);
    assert_eq!(check(&excluded).journal, "90");
}

#[test]
fn snapshot_distinguishes_eligible_rows_from_checks() {
    let (store, task) = fixture();
    let snap = snapshot(&store, &task.id, &task.updated).unwrap();
    assert_eq!(snap.checks.len(), 2);
    assert_eq!(snap.checks[0].status, matching::OK);
    assert_eq!(snap.checks[1].status, matching::MANUAL);
    assert_eq!(
        serde_json::to_value(snap.export).unwrap(),
        serde_json::json!({
            "bank": 1, "form": 1, "excluded": 1, "text": 3
        })
    );
    assert!(export_book(
        &store,
        &task.id,
        &task.updated,
        ExportKind::Balances { partial: false },
        |_| panic!("unconfirmed rows")
    )
    .is_err());
    for kind in [ExportKind::Checks, ExportKind::Balances { partial: true }] {
        assert!(export_book(&store, &task.id, &task.updated, kind, |name| {
            assert!(name.contains("2024年02月"));
            None
        })
        .unwrap()
        .is_none());
    }
}

#[test]
fn incomplete_and_stale_revisions_block_reads_and_exports() {
    let (store, mut task) = fixture();
    let stale = task.updated.clone();
    task.docs[1].done = false;
    store.save(&mut task).unwrap();
    assert_ne!(stale, task.updated);
    for version in [&stale, &task.updated] {
        assert!(snapshot(&store, &task.id, version).is_err());
        for kind in [ExportKind::Checks, ExportKind::Balances { partial: true }] {
            assert!(export_book(&store, &task.id, version, kind, |_| panic!(
                "must fail before dialog"
            ))
            .is_err());
        }
    }
    assert!(store
        .review(&task.id, &stale, task.rows[0].clone(), "exclude", false)
        .is_err());
    assert_eq!(store.load(&task.id).unwrap().rows[0].state, "auto");
}

#[test]
fn a_review_during_save_dialog_blocks_each_export_and_its_log() {
    let (store, mut task) = fixture();
    for kind in [ExportKind::Checks, ExportKind::Balances { partial: true }] {
        let id = task.id.clone();
        let version = task.updated.clone();
        let error = export_book(&store, &id, &version, kind, |_| {
            task = store
                .review(&id, &version, task.rows[2].clone(), "draft", false)
                .unwrap();
            // The directory intentionally doesn't exist. No path should be opened.
            Some(PathBuf::from("missing-dir/test.xlsx"))
        })
        .unwrap_err();
        assert!(error.contains("任务已更新"));
        assert!(snapshot(&store, &id, &version).is_err());
    }
    let exports: usize = store
        .0
        .query_row(
            "SELECT count(*) FROM logs WHERE action LIKE '导出%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(exports, 0);
}
