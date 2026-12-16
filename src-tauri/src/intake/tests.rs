//! Only synthetic files beneath a unique process-owned test directory.
//! The tests exercise intake, never a user's project or any PDF/OCR worker.
use super::*;
use crate::{project::OUTPUT, Record};
use std::{
    fs,
    sync::atomic::{AtomicU64, Ordering},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let name = format!(
            "bankdesk-intake-{}-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let path = std::env::temp_dir().join(name);
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn project(&self) -> Project {
        project::create(&self.0, "项目甲").unwrap()
    }
    fn put(&self, relative: &str, data: &str) -> PathBuf {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, data).unwrap();
        path
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if self.0.is_absolute()
            && self.0.parent() == Some(std::env::temp_dir().as_path())
            && self
                .0
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("bankdesk-intake-")
            && project::relative(&std::env::temp_dir(), &self.0).is_ok()
        {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}
fn accept(p: &Project, t: &Task, staged: &[Doc]) -> Res<Task> {
    commit(p, &t.id, &t.updated, staged, staged.to_vec(), false)
}

#[test]
fn paused_recognition_and_explicit_reopen_preserve_history_and_source_indices() -> Res<()> {
    let tmp = Fixture::new();
    let p = tmp.project();
    let mut t = month(&p, "2026-11")?;
    let first = tmp.put("资料/甲/1.pdf", "one");
    let second = tmp.put("资料/甲/2.pdf", "two");
    let third = tmp.put("资料/甲/3.pdf", "three");
    let fourth = tmp.put("资料/甲/4.pdf", "four");
    let staged = preview(&p, &t, Some(vec![first, second]))?;
    t = accept(&p, &t, &staged)?;
    let stale = t.clone();
    let initial = t.docs[0].path.clone();
    t.docs[0].done = true;
    t.docs[0].count = 1;
    t.rows.push(Record {
        id: "0:0".into(),
        page: 1,
        end_page: 1,
        note: "已做人工复核".into(),
        ..Default::default()
    });
    let db = p.db()?;
    db.save(&mut t)?;
    let add = preview(&p, &t, Some(vec![third]))?;
    assert!(accept(&p, &stale, &add).is_err());
    let mut resumed = accept(&p, &t, &add)?;
    assert_eq!(resumed.rows, t.rows);
    assert_eq!(resumed.docs[0].path, initial);
    assert!(resumed.docs[0].done && !resumed.docs[1].done && !resumed.docs[2].done);
    resumed.docs.iter_mut().for_each(|d| d.done = true);
    db.save(&mut resumed)?;
    // Isolate the closed-month guard from the monthly accounting workflow.
    resumed.closing.closed = true;
    db.0.execute(
        "UPDATE tasks SET data=? WHERE id=?",
        rusqlite::params![crate::storage::encode(&resumed)?, resumed.id],
    )
    .unwrap();
    let final_batch = preview(&p, &resumed, Some(vec![fourth]))?;
    assert!(accept(&p, &resumed, &final_batch).is_err());
    assert_eq!(preview(&p, &resumed, None)?.len(), 3);
    let reopened = commit(
        &p,
        &resumed.id,
        &resumed.updated,
        &final_batch,
        final_batch.clone(),
        true,
    )?;
    assert!(!reopened.closing.closed && !reopened.closing.reopened.is_empty());
    assert_eq!(reopened.rows, t.rows);
    assert_eq!(reopened.docs.len(), 4);
    Ok(())
}

#[test]
fn carry_and_register_are_scoped_to_one_project() -> Res<()> {
    let tmp = Fixture::new();
    let a = tmp.project();
    let b = project::create(&tmp.0, "项目乙")?;
    let mut old = month(&a, "2026-12")?;
    old.scope.confirmed = true;
    old.scope.accounts.push(scope::Account {
        company: "甲".into(),
        bank: "demo".into(),
        account: "0001".into(),
        currency: "USD".into(),
        ..Default::default()
    });
    a.db()?.save(&mut old)?;
    let next = month(&a, "2027-01")?;
    let unrelated = month(&b, "2027-01")?;
    assert_eq!(next.scope.accounts.len(), 1);
    assert_eq!(next.tracking.prior, old.id);
    assert!(unrelated.scope.accounts.is_empty() && unrelated.tracking.prior.is_empty());
    assert!(month(&b, "2027-13").is_err());
    assert!(!b.root.join("2027年/13月").exists());
    Ok(())
}

#[test]
fn first_and_second_import_into_one_month_and_scan_40_twice() -> Res<()> {
    let tmp = Fixture::new();
    let p = tmp.project();
    let t = month(&p, "2026-11")?;
    assert!(t.docs.is_empty() && preview(&p, &t, None)?.is_empty());
    for i in 0..40 {
        let group = if i < 31 {
            "对账单"
        } else {
            "余额调节表"
        };
        let ext = if i == 39 { "xlsx" } else { "pdf" };
        tmp.put(
            &format!("原件/{group}/公司{}/{i}.{ext}", i % 6),
            &format!("file {i}"),
        );
    }
    let incoming = preview(&p, &t, Some(vec![tmp.0.join("原件/对账单")]))?;
    let t = accept(&p, &t, &incoming)?;
    assert_eq!(t.docs.len(), 31);
    assert!(t
        .docs
        .iter()
        .all(|d| d.selected && !d.done && d.kind == "bank"));
    let t = month(&p, "2026-11")?;
    let incoming = preview(&p, &t, Some(vec![tmp.0.join("原件/余额调节表")]))?;
    let t = accept(&p, &t, &incoming)?;
    assert_eq!(t.docs.len(), 40);
    assert_eq!(t.docs.iter().filter(|d| d.kind == "form").count(), 9);
    assert_eq!(p.db()?.list()?.len(), 1);
    let folder = project::month_dir(&p.root, &t.month)?;
    fs::write(folder.join(OUTPUT).join("作业.xlsx"), "not input").unwrap();
    fs::write(folder.join(REGISTER).join("台账.xlsx"), "register").unwrap();
    for request in [
        None,
        Some(vec![p.root.clone()]),
        Some(vec![tmp.0.join("原件")]),
    ] {
        let staged = preview(&p, &t, request)?;
        assert_eq!(staged.len(), 40);
        assert!(staged.iter().all(|d| !d.selected && !d.error.is_empty()));
        let unchanged = accept(&p, &t, &staged)?;
        assert_eq!(unchanged.updated, t.updated);
        assert_eq!(unchanged.docs.len(), 40);
    }
    assert!(t
        .docs
        .iter()
        .all(|d| d.path.starts_with("2026年/11月/") && !d.path.contains('\\')));
    let db = p.db()?;
    let logs: String =
        db.0.query_row("SELECT group_concat(payload) FROM logs", [], |r| r.get(0))
            .unwrap();
    assert!(!logs.contains("原件/") && !logs.contains("bankdesk-intake-"));
    drop(db);
    let old = p.root.clone();
    drop(p);
    let moved = project::resolve(&tmp.0, "新位置")?;
    assert_eq!(old.parent(), Some(tmp.0.as_path()));
    assert_eq!(moved.parent(), Some(tmp.0.as_path()));
    fs::rename(old, &moved).unwrap();
    let p = project::open(&moved)?;
    let t = month(&p, "2026-11")?;
    assert_eq!(t.docs.len(), 40);
    for d in t.docs {
        assert_eq!(
            archive::digest(&project::resolve(&moved, &d.path)?)?,
            d.hash
        );
    }
    Ok(())
}

#[test]
fn manual_scan_keeps_location_and_handles_wrong_or_missing_company() -> Res<()> {
    let tmp = Fixture::new();
    let p = tmp.project();
    let t = month(&p, "2026-11")?;
    let dir = project::month_dir(&p.root, &t.month)?;
    fs::write(dir.join(BANK).join("原名.pdf"), "manual").unwrap();
    fs::write(dir.join(FORM).join("~$临时.xlsx"), "temp").unwrap();
    let staged = preview(&p, &t, None)?;
    assert_eq!(staged.len(), 1);
    assert!(staged[0].company.is_empty() && accept(&p, &t, &staged).is_err());
    let mut choice = staged.clone();
    choice[0].company = "../旁路".into();
    assert!(commit(&p, &t.id, &t.updated, &staged, choice.clone(), false).is_err());
    choice[0].company = "甲".into();
    let t = commit(&p, &t.id, &t.updated, &staged, choice, false)?;
    assert_eq!(t.docs[0].path, "2026年/11月/01_银行对账单/原名.pdf");
    assert_eq!(preview(&p, &t, None)?.len(), 1);
    fs::write(dir.join(BANK).join("原名.pdf"), "different version").unwrap();
    let changed = preview(&p, &t, None)?;
    assert!(!changed[0].selected && changed[0].error.contains("重新关联"));
    assert!(!dir.join(BANK).join("甲").exists());
    let next = month(&p, "2026-12")?;
    assert!(preview(&p, &next, None)?.is_empty());
    assert!(preview(&p, &next, Some(vec![dir])).is_err());
    Ok(())
}

#[test]
fn same_named_different_files_stay_distinct_and_relocation_keeps_review() -> Res<()> {
    let tmp = Fixture::new();
    let p = tmp.project();
    let t = month(&p, "2026-11")?;
    let first = tmp.put("A/企业甲/单据.pdf", "first");
    let other = tmp.put("B/企业甲/单据.pdf", "second");
    let staged = preview(
        &p,
        &t,
        Some(vec![first.clone(), other.clone(), first.clone()]),
    )?;
    assert!(!staged[2].selected);
    let mut t = accept(&p, &t, &staged)?;
    assert_eq!(t.docs.len(), 2);
    assert_ne!(t.docs[0].path, t.docs[1].path);
    let original = project::resolve(&p.root, &t.docs[0].path)?;
    assert_eq!(fs::read_to_string(&original).unwrap(), "first");
    assert_eq!(
        fs::read_to_string(project::resolve(&p.root, &t.docs[1].path)?).unwrap(),
        "second"
    );
    t.rows.push(Record {
        id: "0:1".into(),
        note: "核实记录".into(),
        ..Default::default()
    });
    t.docs[0].done = true;
    p.db()?.save(&mut t)?;
    fs::rename(&original, project::resolve(&p.root, "移出的测试副本.pdf")?).unwrap();
    assert!(relocate(&p, &t.id, &t.updated, 0, &other).is_err());
    let relinked = relocate(&p, &t.id, &t.updated, 0, &first)?;
    assert_eq!(relinked.rows, t.rows);
    assert_eq!(fs::read_to_string(&original).unwrap(), "first");
    assert_eq!(fs::read_to_string(first).unwrap(), "first");
    assert_eq!(fs::read_to_string(other).unwrap(), "second");
    Ok(())
}

#[test]
fn changed_file_or_database_failure_does_not_publish_a_partial_batch() -> Res<()> {
    let tmp = Fixture::new();
    let p = tmp.project();
    let t = month(&p, "2026-11")?;
    let first = tmp.put("企业/b.pdf", "first");
    let second = tmp.put("企业/c.pdf", "second");
    let staged = preview(&p, &t, Some(vec![first.clone(), second.clone()]))?;
    fs::write(&second, "changed").unwrap();
    assert!(accept(&p, &t, &staged).is_err());
    assert_eq!(month(&p, "2026-11")?.updated, t.updated);
    let folder = project::month_dir(&p.root, &t.month)?.join(BANK);
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    fs::write(&second, "second").unwrap();
    let db = p.db()?;
    db.0.execute_batch("CREATE TRIGGER simulate_storage_error BEFORE INSERT ON tasks BEGIN SELECT RAISE(ABORT,'simulated'); END;").unwrap();
    assert!(accept(&p, &t, &staged).is_err());
    assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
    assert!(db.load(&t.id)?.docs.is_empty());
    assert_eq!(fs::read_to_string(first).unwrap(), "first");
    assert_eq!(fs::read_to_string(second).unwrap(), "second");
    Ok(())
}

#[test]
fn register_is_separate_and_never_overwrites_namesakes() -> Res<()> {
    let tmp = Fixture::new();
    let p = tmp.project();
    let t = month(&p, "2026-11")?;
    let path = tmp.put("外部/账户.xlsx", "ledger");
    let hash = archive::digest(&path)?;
    let (pending, guard) = register_pending(&p, &t, &path, &hash)?;
    let pending_path = project::resolve(&p.root, &pending)?;
    assert!(pending_path.is_file());
    drop(guard);
    assert!(!pending_path.exists());
    assert!(path.is_file());
    let first = register(&p, &t, &path, &hash)?;
    let (existing, guard) = register_pending(&p, &t, &path, &hash)?;
    assert_eq!(existing, first);
    drop(guard);
    assert!(pending_path.is_file());
    assert!(first.starts_with("2026年/11月/03_账户台账/"));
    assert_eq!(register(&p, &t, &path, &hash)?, first);
    fs::write(&path, "updated").unwrap();
    assert!(register(&p, &t, &path, &hash).is_err());
    let second = register(&p, &t, &path, &archive::digest(&path)?)?;
    assert_ne!(first, second);
    assert_eq!(
        fs::read_to_string(project::resolve(&p.root, &first)?).unwrap(),
        "ledger"
    );
    assert!(preview(&p, &t, None)?.is_empty());
    Ok(())
}
