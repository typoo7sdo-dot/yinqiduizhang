use super::*;
use crate::{Doc, Record};

fn combined() -> Check {
    Check {
        company: "Sample".into(),
        bank: "ECOBANK".into(),
        currency: "USD".into(),
        account: "00001".into(),
        banks: vec!["other".into(), "main".into()],
        combined_accounts: vec!["00002".into(), "00001".into()],
        combined_balances: vec!["60".into(), "40".into()],
        forms: vec!["shared".into()],
        statement: "100".into(),
        date: "2026-12-31".into(),
        status: matching::OK.into(),
        next_action: NextAction::Done,
        ..Default::default()
    }
}
fn separate() -> Vec<Check> {
    let c = combined();
    [("00001", "main", "40"), ("00002", "other", "60")]
        .into_iter()
        .map(|(account, id, amount)| Check {
            account: account.into(),
            bank: "ECO".into(),
            banks: vec![id.into()],
            forms: vec![format!("form-{id}")],
            combined_accounts: vec![],
            combined_balances: vec![],
            statement: amount.into(),
            ..c.clone()
        })
        .collect()
}
fn previous(checks: Vec<Check>) -> Task {
    let mut prior = Task {
        month: "2026-12".into(),
        id: "2026-12".into(),
        ..Default::default()
    };
    let version = Version {
        at: "2027-01-03".into(),
        operator: "Demo".into(),
        open: 0,
        checks,
        register: None,
        seal: seal(&prior).unwrap(),
    };
    prior.closing.closed = true;
    prior.closing.versions.push(version);
    prior
}
fn january() -> Task {
    let mut t = Task {
        id: "2027-01".into(),
        month: "2027-01".into(),
        docs: vec![Doc {
            kind: "bank".into(),
            company: "Sample".into(),
            done: true,
            selected: true,
            hash: "doc".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    for c in separate() {
        t.rows.push(Record {
            id: c.banks[0].clone(),
            account: c.account,
            bank: c.bank,
            currency: c.currency,
            date: "2027-01-31".into(),
            page: 1,
            end_page: 1,
            state: "auto".into(),
            opening_balance: Some(c.statement.clone()),
            amounts: vec![c.statement],
            ..Default::default()
        });
    }
    t
}

#[test]
fn combined_period_carries_individual_balances_only_and_detects_offsetting_changes() {
    let mut prior = previous(vec![combined()]);
    let store = Store::open(std::path::Path::new(":memory:")).unwrap();
    store.save(&mut prior).unwrap();
    let mut t = january();
    seed(&store, &mut t).unwrap();
    assert_eq!(
        t.closing.previous,
        prior_balances(Some(&previous(separate())))
    );
    assert_eq!(t.closing.previous.len(), 2);
    assert!(t.closing.previous.iter().all(|p| p.statement != "100"));
    assert!(t.combined.is_empty());
    let mut checks = separate();
    for c in &mut checks {
        c.date = "2027-01-31".into();
    }
    assert!(compare_opening(&t, &mut checks).is_empty());
    assert!(prior_notice(&t, Some(&prior)).is_none());

    prior.closing.versions[0].checks[0].combined_balances = vec!["59".into(), "41".into()];
    assert!(prior_notice(&t, Some(&prior)).unwrap().can_refresh);
    t.rows[1].opening_balance = Some("59".into());
    let gaps = compare_opening(&t, &mut checks);
    assert_eq!(gaps.len(), 1);
    assert_eq!((&*gaps[0].row, &*gaps[0].previous), ("other", "60"));
    assert!(checks[0].passed());
    assert!(!checks[1].passed());
}

#[test]
fn combined_current_period_compares_each_opening_and_tracks_independent_explanations() {
    let mut t = january();
    t.closing.previous = prior_balances(Some(&previous(separate())));
    let mut c = combined();
    c.date = "2027-01-31".into();
    assert!(compare_opening(&t, &mut [c.clone()]).is_empty());
    // The total is unchanged but neither individual opening agrees.
    t.rows[0].opening_balance = Some("41".into());
    t.rows[1].opening_balance = Some("59".into());
    let mut checks = [c.clone()];
    let gaps = compare_opening(&t, &mut checks);
    assert_eq!(gaps.len(), 2);
    assert_eq!((&*gaps[0].row, &*gaps[0].previous), ("other", "60"));
    assert_eq!((&*gaps[1].row, &*gaps[1].previous), ("main", "40"));
    assert_ne!(gaps[0].key, gaps[1].key);
    assert!(checks[0].reason.contains("00002") && checks[0].reason.contains("00001"));
    assert_eq!(checks[0].status, matching::MANUAL);
    t.closing
        .continuity_notes
        .insert(gaps[0].key.clone(), "已查另一户".into());
    let mut pending = [c.clone()];
    compare_opening(&t, &mut pending);
    assert!(!pending[0].passed());
    t.closing
        .continuity_notes
        .insert(gaps[1].key.clone(), "已查主户".into());
    let mut explained = [c];
    compare_opening(&t, &mut explained);
    assert!(explained[0].passed());
}
