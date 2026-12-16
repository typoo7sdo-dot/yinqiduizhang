use super::*;
use crate::{matching, workspace, Doc, Record};
use rusqlite::params;
use std::path::Path;

fn setup() -> (Store, Task) {
    let s = Store::open(Path::new(":memory:")).unwrap();
    let r = Record {
        id: "scan".into(),
        account: "001001".into(),
        raw_account: "001001".into(),
        bank: "银行甲".into(),
        currency: "USD".into(),
        date: "2026-11-30".into(),
        amounts: vec!["2000.50".into()],
        blanks: vec![false],
        page: 13,
        end_page: 13,
        evidence: vec!["账号原文".into(), "日期原文".into(), "余额原文".into()],
        state: "confirmed".into(),
        ..Default::default()
    };
    let d = Doc {
        company: "海外公司甲".into(),
        kind: "bank".into(),
        hash: "a".into(),
        done: true,
        selected: true,
        count: 14,
        ..Default::default()
    };
    let mut t = Task {
        id: "m".into(),
        month: "2026-11".into(),
        docs: vec![
            d.clone(),
            Doc {
                kind: "form".into(),
                hash: "b".into(),
                ..d.clone()
            },
            Doc {
                hash: "c".into(),
                ..d
            },
        ],
        rows: vec![
            r.clone(),
            Record {
                id: "form".into(),
                source: 1,
                amounts: vec!["2000.50".into(); 4],
                blanks: vec![false; 4],
                page: 2,
                end_page: 2,
                ..r.clone()
            },
        ],
        ..Default::default()
    };
    for id in ["manual:1", "manual:2"] {
        t.rows.push(Record {
            id: id.into(),
            raw_account: String::new(),
            note: id.to_owned(),
            evidence: vec![],
            ..r.clone()
        });
    }
    s.save(&mut t).unwrap();
    (s, t)
}

#[test]
fn existing_month_folds_once_restores_and_reconciles_without_changing_history() {
    let (s, mut t) = setup();
    let orig = t.clone();
    assert_eq!(s.open_duplicates(&mut t).unwrap(), 2);
    assert_eq!(t.rows.len(), orig.rows.len());
    assert_eq!(t.rows[1], orig.rows[1]);
    let view = workspace::snapshot(&s, "m", &t.updated).unwrap();
    assert_eq!(
        (view.export.bank, view.export.form, view.export.excluded),
        (1, 1, 2)
    );
    assert_eq!(view.checks.len(), 1);
    assert_eq!(view.checks[0].status, matching::OK);
    assert_eq!(view.checks[0].banks, ["scan"]);
    assert_eq!(view.checks[0].forms, ["form"]);
    let mut reloaded = s.load("m").unwrap();
    assert_eq!(s.open_duplicates(&mut reloaded).unwrap(), 0);
    assert_eq!(t.updated, reloaded.updated);
    assert_eq!(
        s.0.query_row(
            "select count(*) from logs where action='同页自动去重'",
            [],
            |r| r.get::<_, usize>(0)
        )
        .unwrap(),
        2
    );
    assert_eq!(t.rows[2].note, "manual:1");
    assert_eq!(t.rows[2].duplicate_of, "scan");
    let restored = s
        .review("m", &t.updated, t.rows[2].clone(), "restore", false)
        .unwrap();
    let mut separate = s
        .review(
            "m",
            &restored.updated,
            restored.rows[2].clone(),
            "confirm",
            false,
        )
        .unwrap();
    assert_eq!(s.open_duplicates(&mut separate).unwrap(), 0);
    assert_eq!(separate.rows[2].conflict_kind, "duplicate");
    assert!(separate.rows[2].duplicate_of.is_empty());
    assert_eq!(workspace::project(&separate).export.bank, 0);
    let merged = s
        .review(
            "m",
            &separate.updated,
            separate.rows[0].clone(),
            "choose",
            false,
        )
        .unwrap();
    assert_eq!(workspace::project(&merged).export.bank, 1);
}

#[test]
fn other_documents_need_choice_one_cent_conflicts_and_stale_merges_fail() {
    let (s, mut t) = setup();
    t.rows.pop();
    t.rows[2].source = 2;
    s.save(&mut t).unwrap();
    assert_eq!(s.open_duplicates(&mut t).unwrap(), 0);
    assert_eq!(t.rows[0].conflict_kind, "duplicate");
    let c = &workspace::project(&t).checks[0];
    assert!(c.reason.contains("余额相同") && !c.passed());
    let mut wrong = t.rows[2].clone();
    wrong.amounts[0] = "2000.51".into();
    assert!(s
        .review("m", &t.updated, wrong.clone(), "choose", false)
        .is_err());
    let mut conflict = s.review("m", &t.updated, wrong, "confirm", false).unwrap();
    assert!(s
        .review("m", &t.updated, t.rows[0].clone(), "choose", false)
        .is_err());
    assert_eq!(s.open_duplicates(&mut conflict).unwrap(), 0);
    assert_eq!(conflict.rows[0].conflict_kind, "balance");
    assert!(workspace::project(&conflict).checks[0]
        .reason
        .contains("余额冲突"));
    assert_eq!(workspace::project(&conflict).export.bank, 0);
}

#[test]
fn blank_add_is_idempotent_before_typing_and_does_not_block_a_second_account() {
    let (s, mut t) = setup();
    t.rows.truncate(2);
    s.save(&mut t).unwrap();
    let start = s
        .review("m", &t.updated, t.rows[0].clone(), "add", false)
        .unwrap();
    for rev in [&t.updated, &start.updated] {
        assert!(s.review("m", rev, t.rows[0].clone(), "add", false).is_err());
    }
    assert_eq!(s.load("m").unwrap().rows.len(), 3);
    let mut new = start.rows[2].clone();
    new.bank = t.rows[0].bank.clone();
    new.currency = "USD".into();
    new.account = "001002".into();
    new.date = t.rows[0].date.clone();
    new.amounts = t.rows[0].amounts.clone();
    let other = s
        .review("m", &start.updated, new, "confirm", false)
        .unwrap();
    assert_eq!(workspace::project(&other).export.bank, 2);
    let next = s
        .review("m", &other.updated, t.rows[0].clone(), "add", false)
        .unwrap();
    let mut again = t.rows[0].clone();
    again.id = next.rows.last().unwrap().id.clone();
    let saved = s
        .review("m", &next.updated, again, "confirm", false)
        .unwrap();
    assert_eq!(saved.rows[3].duplicate_of, "scan");
    assert_eq!(workspace::project(&saved).export.bank, 2);
}

#[test]
fn legacy_drafts_are_protected_and_failed_audit_rolls_back() {
    let (s, mut t) = setup();
    let mut orig = t.rows[2].clone();
    orig.conflict_kind.clear();
    let mut draft = orig.clone();
    draft.note = "更正中".into();
    s.0.execute(
        "INSERT INTO drafts VALUES(?,?,?,?)",
        params![
            "m",
            &orig.id,
            crate::storage::encode(&orig).unwrap(),
            crate::storage::encode(&draft).unwrap()
        ],
    )
    .unwrap();
    assert_eq!(s.open_duplicates(&mut t).unwrap(), 0);
    assert_eq!(s.read_draft("m", &orig.id).unwrap().unwrap().note, "更正中");
    assert!(s
        .review("m", &t.updated, t.rows[0].clone(), "choose", false)
        .is_err());
    s.write_draft("m", &t.rows[2], None).unwrap();
    assert!(s.read_draft("m", &orig.id).unwrap().is_none());
    let before = t.clone();
    s.0.execute_batch("CREATE TRIGGER fail_log BEFORE INSERT ON logs BEGIN SELECT RAISE(ABORT, 'simulated'); END;").unwrap();
    assert!(s.open_duplicates(&mut t).is_err());
    assert_eq!(s.load("m").unwrap().rows, before.rows);
}

/// Optional local regression. Read only the specified task via an immutable
/// SQLite handle and run every simulated write on an in-memory database.
#[test]
#[ignore]
fn legacy_duplicate_month_in_memory() -> Res<()> {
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
    s.0.execute("INSERT INTO tasks VALUES(?,?)", params![&id, data])
        .map_err(err)?;
    let mut t = s.load(&id)?;
    let old = t.clone();
    let n = s.open_duplicates(&mut t)?;
    assert_eq!(n, 2);
    let b = t
        .rows
        .iter()
        .find(|r| {
            r.evidence.len() == 3 && t.rows.iter().filter(|x| x.duplicate_of == r.id).count() == 2
        })
        .ok_or("同页原文未保留")?;
    let bank_id = b.id.clone();
    let state = workspace::snapshot(&s, &id, &t.updated)?;
    let c = state
        .checks
        .iter()
        .find(|c| c.banks.contains(&b.id))
        .ok_or("缺少对账组")?;
    assert_eq!((c.banks.len(), c.forms.len()), (1, 1));
    assert_eq!(c.status, matching::OK);
    assert_eq!(c.journal, c.statement);
    assert_eq!(c.form_bank, c.statement);
    assert_eq!(s.open_duplicates(&mut t)?, 0);
    assert_eq!(old.rows.len(), t.rows.len());
    for (a, r) in old.rows.iter().zip(t.rows.iter()) {
        if r.duplicate_of.is_empty() && r.id != bank_id {
            assert_eq!(a, r);
        }
    }
    eprintln!("Legacy check: {} rows retained, 2 duplicates archived, 1 statement and 1 form, zero difference",t.rows.len());
    Ok(())
}
