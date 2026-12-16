use super::*;
use crate::{manual, matching, monthly, workspace};
use serde_json::{json, Value};
use std::path::Path;
fn db() -> Store {
    Store::open(Path::new(":memory:")).unwrap()
}
fn sample(month: &str) -> Task {
    let d = Doc {
        company: "测试公司".into(),
        kind: "bank".into(),
        hash: "b".into(),
        count: 17,
        scanned: vec![14],
        done: true,
        selected: true,
        ..Default::default()
    };
    let b = Record {
        id: "b".into(),
        page: 14,
        end_page: 14,
        bank: "测试银行".into(),
        currency: "CNY".into(),
        amounts: vec!["10".into()],
        state: "pending".into(),
        ..Default::default()
    };
    let f = Record {
        id: "f".into(),
        page: 5,
        end_page: 5,
        bank: "测试银行东城支行".into(),
        account: "00012".into(),
        raw_account: "00012".into(),
        source: 1,
        date: crate::month_end(month).unwrap(),
        amounts: vec!["10".into(); 4],
        state: "confirmed".into(),
        ..b.clone()
    };
    Task {
        id: month.into(),
        month: month.into(),
        docs: vec![
            d.clone(),
            Doc {
                kind: "form".into(),
                hash: "f".into(),
                ..d
            },
        ],
        rows: vec![b, f],
        ..Default::default()
    }
}
fn act(s: &Store, t: &Task, action: &str, remember: bool) -> Task {
    let f = &t.rows[1];
    monthly::apply(s,&t.id,&t.updated,"manual",json!({"action":action,"bank_id":"b","form_id":"f","bank":f.bank,
    "account":f.account,"date":f.date,"currency":f.currency,"note":"已核实归属及账期","identity_verified":true,
    "period_verified":true,"remember":remember})).unwrap()
}
fn hints(s: &Store, t: &Task) -> Vec<Hint> {
    let mut data = manual::view(t, &matching::reconcile(t));
    suggest(s, t, &mut data).unwrap();
    data.hints
}
fn list(s: &Store) -> List {
    manage(s, None, json!({"action":"list"})).unwrap()
}
fn change(s: &Store, mut op: Value) -> List {
    let state = list(s);
    op["revision"] = json!(state.revision);
    if !state.rules.is_empty() {
        op["id"] = json!(&state.rules[0].id);
    }
    manage(s, None, op).unwrap()
}
fn linked(s: &Store, month: &str, remember: bool) -> Task {
    initialize(s, None).unwrap();
    let mut t = sample(month);
    s.save(&mut t).unwrap();
    act(s, &t, "link", remember)
}

#[test]
fn opt_out_save_later_disable_change_delete_import_and_undo() {
    let s = db();
    let t = linked(&s, "2026-11", false);
    assert!(list(&s).rules.is_empty());
    assert_eq!(list(&s).available.len(), 1);
    let t = act(&s, &t, "remember", false);
    assert_eq!(
        workspace::snapshot(&s, &t.id, &t.updated)
            .unwrap()
            .manual
            .remembered
            .len(),
        1
    );
    let saved = list(&s);
    let id = &saved.rules[0].id;
    let next = sample("2026-12");
    assert_eq!(hints(&s, &next)[0].account, "00012");
    let off = change(&s, json!({"action":"disable"}));
    assert!(!off.rules[0].enabled && hints(&s, &next).is_empty());
    assert!(manage(
        &s,
        None,
        json!({"action":"delete","id":id,"revision":saved.revision})
    )
    .is_err());
    change(&s, json!({"action":"enable"}));
    assert_eq!(hints(&s, &next).len(), 1);
    assert!(manage(
        &s,
        None,
        json!({"action":"edit","id":id,"revision":list(&s).revision,"account":"**1","bank":"A"})
    )
    .is_err());
    let edited = change(
        &s,
        json!({"action":"edit","bank":"测试银行东城支行","account":"00013"}),
    );
    assert_eq!(edited.rules[0].account, "00013");
    assert_eq!(s.load(&t.id).unwrap().rows, t.rows);
    let deleted = change(&s, json!({"action":"delete"}));
    initialize(&s, None).unwrap();
    assert!(list(&s).rules.is_empty());
    let imported = change(
        &s,
        json!({"action":"import","ids":[deleted.available[0].id]}),
    );
    assert_eq!(imported.rules[0].account, "00012");
    let undone = act(&s, &t, "undo", false);
    assert!(list(&s).rules.is_empty() && list(&s).available.is_empty());
    assert!(undone.rows[0].account.is_empty());
}

#[test]
fn one_month_uses_other_months_for_identity_but_only_previous_for_opening() {
    let s = db();
    let t = linked(&s, "2026-11", true);
    let mut t = s
        .review(&t.id, &t.updated, t.rows[0].clone(), "confirm", false)
        .unwrap();
    assert_eq!(t.rows[0].state, "confirmed");
    assert!(hints(&s, &sample("2026-11")).is_empty());
    let mut earlier = sample("2026-10");
    earlier.rows[0].opening_balance = Some("999.00".into());
    earlier.rows[0].amounts = vec!["432.50".into()];
    s.save(&mut earlier).unwrap();
    let prior = workspace::snapshot(&s, &earlier.id, &earlier.updated).unwrap();
    let [hint] = prior.manual.hints.as_slice() else {
        panic!("补做往月缺少唯一匹配建议")
    };
    assert_eq!(hint.month, "2026-11");
    assert_eq!(hint.state, "suggest");
    assert!(hint.reason.contains("较晚月份") && !hint.reason.contains("上月已核期末"));
    assert_eq!(prior.manual.recommendations[0].form_id, "f");
    assert!(prior.checks.iter().all(|c| !c.passed()));
    assert_eq!(s.load(&earlier.id).unwrap().rows, earlier.rows);
    let mut n = sample("2026-12");
    n.rows[0].opening_balance = Some("10.00".into());
    n.rows[0].amounts = vec!["888.88".into()];
    let initial = n.rows.clone();
    on_import(&s, &mut n, 0).unwrap();
    assert_eq!(n.rows, initial);
    let h = hints(&s, &n);
    assert_eq!((h.len(), h[0].state), (1, "suggest"));
    assert!(h[0].reason.contains("期初与上月已核期末一致"));
    assert_eq!(h[0].form_id, "f");
    assert!(n.rows[0].date.is_empty() && n.rows[0].account.is_empty());
    assert!(hints(&db(), &n).is_empty());
    n.rows[0].opening_balance = Some("10.01".into());
    assert_eq!(hints(&s, &n)[0].state, "warning");
    n.rows.pop();
    assert!(hints(&s, &n)[0].form_id.is_empty());
    let next = linked(&s, "2026-12", true);
    assert_eq!(list(&s).rules[0].uses, 2);
    assert_eq!(hints(&s, &sample("2026-10"))[0].month, "2026-11");
    assert_eq!(hints(&s, &sample("2026-11"))[0].month, "2026-12");
    assert_eq!(hints(&s, &sample("2027-01"))[0].month, "2026-12");
    act(&s, &next, "undo", false);
    assert_eq!(list(&s).rules[0].uses, 1);
    t = act(&s, &t, "undo", false);
    assert!(t.manual_links.is_empty() && list(&s).rules.is_empty());
}

#[test]
fn mixed_chronology_never_picks_between_distinct_accounts_or_reuses_own_reference() {
    let s = db();
    let previous = linked(&s, "2025-12", true);
    let future = linked(&s, "2026-02", true);
    let backfill = sample("2026-01");
    assert_eq!(hints(&s, &backfill)[0].month, "2025-12");
    act(&s, &previous, "undo", false);
    assert_eq!(hints(&s, &backfill)[0].month, "2026-02");
    assert!(hints(&s, &sample("2026-02")).is_empty());
    let mut earlier = sample("2025-11");
    earlier.rows[1].account = "00013".into();
    earlier.rows[1].raw_account = "00013".into();
    s.save(&mut earlier).unwrap();
    let earlier = act(&s, &earlier, "link", true);
    let choices = hints(&s, &backfill);
    assert_eq!(choices.len(), 2);
    assert!(choices.iter().all(|h| h.state == "multiple"));
    act(&s, &earlier, "undo", false);
    change(&s, json!({"action":"disable"}));
    assert!(hints(&s, &backfill).is_empty());
    change(&s, json!({"action":"enable"}));
    act(&s, &future, "undo", false);
    assert!(hints(&s, &backfill).is_empty());
}

#[test]
fn earlier_import_only_reuses_spelling_and_never_creates_a_reference() {
    let s = db();
    let mut source = sample("2026-11");
    source.rows[0].account = "00012".into();
    source.rows[0].raw_account = "00012".into();
    s.save(&mut source).unwrap();
    let source = act(&s, &source, "link", true);
    let mut earlier = sample("2026-10");
    let row = &mut earlier.rows[0];
    row.date = "2026-10-31".into();
    row.account = "00012".into();
    row.raw_account = "00012".into();
    row.amounts = vec!["1200.03".into()];
    let initial = earlier.clone();
    on_import(&s, &mut earlier, 0).unwrap();
    let row = &earlier.rows[0];
    assert_eq!(row.bank, source.rows[0].bank);
    assert_eq!(row.date, "2026-10-31");
    assert_eq!(row.amounts, ["1200.03"]);
    assert_eq!(row.state, "pending");
    assert!(row.memory_note.contains("2026-11"));
    assert!(earlier.manual_links.is_empty());
    assert_eq!(json!(earlier.pairing), json!(initial.pairing));
    assert_eq!(list(&s).rules[0].uses, 1);
    assert_eq!(s.load(&source.id).unwrap().rows, source.rows);
    for case in 0..5 {
        let mut t = initial.clone();
        match case {
            0 => t.closing.closed = true,
            1 => t.rows[0].state = "confirmed".into(),
            2 => t.rows[0].state = "draft".into(),
            3 => t.docs[0].pending_replace = true,
            _ => {
                s.save(&mut t).unwrap();
                let mut draft = t.rows[0].clone();
                draft.amounts = vec!["30.00".into()];
                s.write_draft(&t.id, &t.rows[0], Some(&draft)).unwrap();
            }
        }
        let before = t.rows.clone();
        on_import(&s, &mut t, 0).unwrap();
        assert_eq!(before, t.rows);
    }
    act(&s, &source, "undo", false);
    assert!(list(&s).rules.is_empty());
}

#[test]
fn future_identity_does_not_override_an_account_opening_after_this_month() {
    let s = db();
    linked(&s, "2026-11", true);
    let mut t = sample("2026-10");
    t.scope.confirmed = true;
    t.scope.accounts.push(crate::scope::Account {
        company: t.docs[0].company.clone(),
        bank: t.rows[1].bank.clone(),
        account: t.rows[1].account.clone(),
        currency: t.rows[1].currency.clone(),
        opened: "2026-11-01".into(),
        ..Default::default()
    });
    assert_eq!(hints(&s, &t)[0].state, "warning");
}
#[test]
fn differing_accounts_require_selection_and_do_not_cross_entities_or_layouts() {
    let s = db();
    linked(&s, "2026-10", true);
    let mut second = sample("2026-11");
    second.rows[1].account = "00013".into();
    second.rows[1].raw_account = "00013".into();
    s.save(&mut second).unwrap();
    act(&s, &second, "link", true);
    let n = sample("2026-12");
    let h = hints(&s, &n);
    assert_eq!(h.len(), 2);
    assert!(h.iter().all(|x| x.state == "multiple"));
    for i in 0..5 {
        let mut other = n.clone();
        match i {
            0 => other.docs[0].company = "其他公司".into(),
            1 => other.rows[0].currency = "USD".into(),
            2 => other.rows[0].bank = "其他银行".into(),
            3 => other.rows[0].layout = "new".into(),
            _ => other.rows[0].date = "2026-10-31".into(),
        }
        assert!(hints(&s, &other).is_empty());
    }
}
#[test]
fn exact_account_reuses_confirmed_bank_spelling_without_changing_review_status() {
    let s = db();
    let mut t = sample("2026-11");
    t.rows[0].raw_account = "00012".into();
    t.rows[0].account = "00012".into();
    s.save(&mut t).unwrap();
    act(&s, &t, "link", true);
    let mut n = sample("2026-12");
    n.rows[0].account = "00012".into();
    n.rows[0].raw_account = "00012".into();
    n.rows[0].date = "2026-12-31".into();
    n.rows[0].amounts = vec!["500".into()];
    on_import(&s, &mut n, 0).unwrap();
    assert_eq!(n.rows[0].bank, n.rows[1].bank);
    assert_eq!(n.rows[0].amounts, ["500"]);
    assert_eq!(n.rows[0].state, "pending");
    assert!(!matching::reconcile(&n)[0].passed());
    assert!(n.rows[0].memory_note.contains("2026-11"));
    let b = &mut n.rows[0];
    b.bank = "测试银行".into();
    b.memory_note.clear();
    b.state = "auto".into();
    b.account = "different".into();
    on_import(&s, &mut n, 0).unwrap();
    assert_eq!(n.rows[0].account, "different");
    assert_eq!(n.rows[0].state, "pending");
}

#[test]
#[ignore]
fn old_project_links_recommend_unidentified_statement_in_the_next_month() -> Res<()> {
    let Ok(uri) = std::env::var("BANKDESK_DUPLICATE_FIXTURE") else {
        return Ok(());
    };
    assert!(uri.starts_with("file:") && uri.ends_with("?mode=ro&immutable=1"));
    let src = rusqlite::Connection::open_with_flags(
        uri,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(err)?;
    let (id, data): (String, String) = src
        .query_row(
            "SELECT id,data FROM tasks WHERE json_extract(data,'$.month')='2026-11'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(err)?;
    let s = Store::open(Path::new(":memory:"))?;
    s.0.execute(
        "INSERT INTO tasks VALUES(?,?)",
        rusqlite::params![&id, data],
    )
    .map_err(err)?;

    let old = s.load(&id)?;
    assert!(!old.manual_links.is_empty());
    if let Some(root) = std::env::var_os("BANKDESK_MEMORY_SOURCE_ROOT") {
        for l in &old.manual_links {
            for r in [&l.original_bank, &l.original_form] {
                let mut d = old.docs[r.source].clone();
                d.path = crate::project::resolve(Path::new(&root), &d.path)?
                    .to_string_lossy()
                    .into_owned();
                crate::engine::bytes(&d)?;
                let drafts: i64 = src
                    .query_row(
                        "SELECT COUNT(*) FROM drafts WHERE task=? AND record=?",
                        rusqlite::params![&id, &r.id],
                        |row| row.get(0),
                    )
                    .map_err(err)?;
                assert_eq!(drafts, 0);
            }
        }
        eprintln!("Memory QA: verified source fingerprints and checked all linked rows for drafts");
    }
    initialize(&s, None)?;
    assert_eq!(
        list(&s).rules.iter().map(|r| r.uses).sum::<usize>(),
        old.manual_links.len()
    );
    assert_eq!(list(&s).available.len(), 0);
    let l = old
        .manual_links
        .iter()
        .find(|l| {
            l.original_bank.raw_account.is_empty()
                && l.original_bank.date.is_empty()
                && !l.original_form.raw_account.is_empty()
        })
        .unwrap();
    let mut n = Task {
        id: "2026-12".into(),
        month: "2026-12".into(),
        docs: old.docs.clone(),
        rows: vec![l.original_bank.clone(), l.original_form.clone()],
        ..Default::default()
    };
    n.rows[0].amounts = vec!["8020.71".into()];
    n.rows[0].opening_balance = old
        .rows
        .iter()
        .find(|r| r.id == l.bank_id)
        .and_then(|r| r.amounts.first())
        .cloned();
    n.rows[1].date = "2026-12-31".into();
    n.rows[1].amounts = vec!["9000".into(); 4];
    n.rows[0].evidence.clear();
    n.rows[1].evidence.clear();
    let src = n.rows[0].source;
    on_import(&s, &mut n, src)?;
    s.save(&mut n)?;
    let x = workspace::snapshot(&s, &n.id, &n.updated)?;
    assert_eq!(x.manual.hints.len(), 1);
    let h = &x.manual.hints[0];
    assert_eq!(h.state, "suggest");
    assert_eq!(h.account, l.account);
    assert_eq!(h.bank, l.bank);
    assert_eq!(h.form_id, l.form_id);
    assert!(h.reason.contains("上月已核期末一致"));
    assert_eq!(x.manual.recommendations[0].bank_id, l.bank_id);
    assert!(n.rows[0].account.is_empty() && n.rows[0].date.is_empty());
    assert_eq!(n.rows[0].amounts, ["8020.71"]);
    assert_eq!(n.rows[1].date, "2026-12-31");
    assert!(x.checks.iter().all(|c| !c.passed()));
    assert_eq!(s.load(&id)?.rows, old.rows);
    eprintln!("Memory QA: {} legacy matches, simulated next month, unique account candidate, changed balances and cutoff not carried",old.manual_links.len());
    Ok(())
}

#[test]
fn pending_review_wrong_bank_and_out_of_scope_are_not_silent_matches() {
    let s = db();
    linked(&s, "2026-11", true);
    let mut n = sample("2026-12");
    n.rows[1].bank = "其他银行".into();
    let mut data = manual::view(&n, &matching::reconcile(&n));
    suggest(&s, &n, &mut data).unwrap();
    assert!(data.recommendations.is_empty());
    assert_eq!(data.hints[0].state, "warning");
    assert!(data.hints[0].reason.contains("开户银行"));
    n = sample("2026-12");
    n.scope.confirmed = true;
    assert_eq!(hints(&s, &n)[0].state, "warning");
    n.scope.confirmed = false;
    n.rows[1].raw_account = "00099".into();
    assert_eq!(hints(&s, &n)[0].state, "warning");
    assert_eq!(n.rows[1].raw_account, "00099");
}
#[test]
fn different_explicit_number_needs_confirmation_in_both_import_orders() {
    let s = db();
    let mut t = sample("2026-11");
    t.rows[0].account = "99999".into();
    t.rows[0].raw_account = "99999".into();
    s.save(&mut t).unwrap();
    act(&s, &t, "link", true);
    for first in [true, false] {
        let mut n = sample("2026-12");
        n.rows[0].date = n.rows[1].date.clone();
        n.rows[0].account = "99999".into();
        n.rows[0].raw_account = "99999".into();
        n.rows[0].state = "auto".into();
        let form = n.rows.pop().unwrap();
        if first {
            n.rows.push(form.clone());
            on_import(&s, &mut n, 1).unwrap();
        }
        on_import(&s, &mut n, 0).unwrap();
        if !first {
            n.rows.push(form);
            on_import(&s, &mut n, 1).unwrap();
        }
        assert_eq!(n.rows[0].account, "99999");
        assert_eq!(n.rows[0].state, "pending");
        assert_eq!(hints(&s, &n)[0].state, "warning");
    }
}
#[test]
fn disabled_rule_cannot_silently_swallow_a_historical_import() {
    let s = db();
    linked(&s, "2026-10", true);
    linked(&s, "2026-11", false);
    let disabled = change(&s, json!({"action":"disable"}));
    let err = manage(
        &s,
        None,
        json!({"action":"import","revision":disabled.revision,"ids":[disabled.available[0].id]}),
    )
    .err()
    .unwrap();
    assert!(err.contains("停用"));
    assert_eq!(list(&s).rules[0].uses, 1);
    assert_eq!(list(&s).available.len(), 1);
}
