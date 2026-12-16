use super::*;
use crate::{
    engine::{self, Pages},
    matching, workspace, Doc,
};
use std::path::Path;

fn summary() -> String {
    "Intra Day Account Summary Report\nReport Date/Time: 01/01/2027 08:35:35 AM\nFinancial Institution : Ecobank Ghana\nAccount : 001234560001 Opening Available : 2,500.00\nAccount Name : Example Current Available : 2,500.00\n------ No Activites Found To Display ---\nAccount : 001234560002 Opening Available : 0.00\nAccount Name : Example Current Available : 0.00\n------ No Activities Found To Display ---\nAccount : 001234560003 Opening Available : -1.25\nAccount Name : Example Current Available : -1.25\n------ No Activities Found To Display ---".into()
}

fn sample(page: String) -> Task {
    let mut t = Task {
        id: "2026-12".into(),
        month: "2026-12".into(),
        ..Default::default()
    };
    for (kind, count) in [("bank", 1), ("form", 3)] {
        t.docs.push(Doc {
            company: "Demo".into(),
            kind: kind.into(),
            hash: kind.into(),
            done: true,
            selected: true,
            count,
            ..Default::default()
        });
    }
    t.rows = engine::rows(
        &mut t.docs[0],
        0,
        &t.month,
        Ok(Pages {
            texts: vec![page],
            ..Default::default()
        }),
        &Default::default(),
    );
    for (i, (suffix, code, v)) in [(2, "GHS", "0"), (3, "USD", "-1.25"), (1, "USD", "2500")]
        .into_iter()
        .enumerate()
    {
        let account = format!("00123456000{suffix}");
        t.rows.push(Record {
            source: 1,
            id: format!("1:{i}"),
            page: i + 1,
            end_page: i + 1,
            bank: "ECO".into(),
            raw_account: account.clone(),
            account,
            currency: code.into(),
            date: "2026-12-31".into(),
            amounts: vec![v.into(); 4],
            state: "auto".into(),
            ..Default::default()
        });
    }
    t.conflicts();
    t
}

#[test]
fn same_page_keeps_three_accounts_in_either_import_order() {
    let mut t = sample(summary());
    let checks = matching::reconcile(&t);
    assert_eq!(checks.len(), 3);
    for (i, (f, code, val)) in [
        ("1:2", "USD", "2500.00"),
        ("1:0", "GHS", "0.00"),
        ("1:1", "USD", "-1.25"),
    ]
    .into_iter()
    .enumerate()
    {
        let c = &checks[i];
        assert_eq!(c.banks, [format!("0:{i}")]);
        assert_eq!(c.forms, [f]);
        assert_eq!(c.currency, code);
        assert_eq!(c.date, "2026-12-31");
        assert!(!c.passed() && c.statement.is_empty() && c.initial_diff.is_empty());
        let p = c.intraday.as_ref().unwrap();
        assert!(p.agrees);
        assert_eq!(p.report_date, "2027-01-01");
        assert_eq!(p.available, val);
        assert!(
            t.rows[i].currency.is_empty() && t.rows[i].date.is_empty() && t.rows[i].amounts == [""]
        );
    }
    t.rows.reverse();
    assert_eq!(pairs(&t).len(), 3);
    t.rows.truncate(3);
    assert!(pairs(&t).is_empty());
}

#[test]
fn ignores_unsupported_dates_and_never_crosses_block_boundaries() {
    for s in [
        summary().replace("01/01/2027", "01/02/2027"),
        summary().replace("Ecobank Ghana", "Ecobank Cote d'Ivoire"),
        summary().replace("Intra Day Account Summary Report", "BTR Account Activity"),
    ] {
        assert!(pairs(&sample(s)).is_empty());
    }
    for s in [
        summary().replace(
            "Current Available : 2,500.00",
            "Current Available : 2,500.01",
        ),
        summary().replace("No Activites Found To Display", "1 01/01/2027"),
        summary().replace(
            "Current Available : 2,500.00",
            "Current Available : USD 2,500.00",
        ),
        summary().replace("Current Available : 2,500.00", ""),
    ] {
        let t = sample(s);
        assert_eq!(pairs(&t).len(), 2);
        assert!(!pairs(&t).contains_key("0:0"));
    }
}

#[test]
fn ambiguity_mismatch_and_source_guards() {
    let mut t = sample(summary());
    t.rows[5].amounts[1] = "2500.01".into();
    let c = matching::reconcile(&t).remove(0);
    let p = c.intraday.unwrap();
    assert!(!p.agrees && p.available == "2500.00" && c.statement.is_empty());
    t.rows[5].currency = "GHS".into();
    let mut dupe = t.rows[5].clone();
    dupe.id = "1:3".into();
    dupe.amounts[1] = "2500".into();
    dupe.currency = "USD".into();
    t.rows.push(dupe);
    assert!(!pairs(&t).contains_key("0:0"));
    t.rows.pop();
    t.rows[0].currency = "USD".into();
    assert!(!pairs(&t).contains_key("0:0"));
    t.rows[1].state = "confirmed".into();
    t.rows[2].state = "draft".into();
    assert!(pairs(&t).is_empty());
    for change in 0..7 {
        let mut t = sample(summary());
        match change {
            0 => t.docs[1].company = "Different".into(),
            1 => t.docs[0].pending_replace = true,
            2 => t.docs[1].selected = false,
            3 => t.docs[0].scanned.push(1),
            4 => t.rows[3..].iter_mut().for_each(|r| r.bank = "Other".into()),
            5 => t.rows[3..]
                .iter_mut()
                .for_each(|r| r.date = "2026-11-30".into()),
            _ => t.closing.closed = true,
        }
        assert!(pairs(&t).is_empty());
    }
}

#[test]
fn cached_legacy_text_proposes_without_rewriting_drafts_or_reviews() -> Res<()> {
    let s = Store::open(Path::new(":memory:"))?;
    let mut t = sample(summary());
    for r in &mut t.rows[..3] {
        r.layout.clear();
        r.report_date.clear();
        r.candidates.clear();
        r.evidence.truncate(2);
    }
    t.rows[2].state = "draft".into();
    s.save(&mut t)?;
    s.write_draft(&t.id, &t.rows[0], Some(&t.rows[0]))?;
    let page = Pages {
        texts: vec![summary()],
        ..Default::default()
    };
    s.0.execute(
        "INSERT INTO cache VALUES('0.9.0-bank-bank', ?)",
        [crate::storage::encode(page)?],
    )
    .map_err(engine::err)?;
    let state = workspace::snapshot(&s, &t.id, &t.updated)?;
    assert_eq!(
        state.checks.iter().filter(|c| c.intraday.is_some()).count(),
        2
    );
    assert_eq!(s.load(&t.id)?.rows, t.rows);
    assert!(s.read_draft(&t.id, &t.rows[0].id)?.is_some());
    Ok(())
}
