use super::*;

#[test]
fn rescan_requires_valid_content_and_keeps_pending_flag_and_drafts() -> Res<()> {
    let (_dir, p, mut t, file) = setup()?;
    t.docs[0].pending_replace = true;
    p.db()?.save(&mut t)?;
    let draft = t.rows[0].clone();
    p.db()?.write_draft(&t.id, &draft, Some(&draft))?;
    assert!(prepare(&p, &t, 0, "rescan", None, |_| Ok(Pages::default())).is_err());
    let next = change(&p, &t, 0, "rescan", None)?;
    assert!(next.docs[1].pending_replace);
    assert_eq!(history(&p, &next)?[0].drafts, 1);
    assert!(file.exists());
    assert_eq!(
        open_path(&p, &next, 0).map(|path| archive::digest(&path).unwrap())?,
        next.docs[1].hash
    );
    fs::write(&file, b"%PDF-another").map_err(err)?;
    assert!(change(&p, &next, 1, "rescan", None).is_err());
    Ok(())
}
#[test]
fn recovery_never_overwrites_an_occupied_destination() -> Res<()> {
    let (_dir, p, t, file) = setup()?;
    let mut plan = disk::Plan::new(&p, &t);
    let old = &t.docs[0];
    let saved = plan.archive(&p, old, &old.hash, true)?;
    plan.run(&p)?;
    fs::write(&file, b"%PDF-different").map_err(err)?;
    assert!(recover(&p, &p.db()?).is_err());
    assert_eq!(fs::read(&file).unwrap(), b"%PDF-different");
    assert_eq!(fs::read(p.root.join(saved)).unwrap(), b"%PDF-original");
    assert!(p.root.join(".bankdesk/document-change.json").exists());
    Ok(())
}
use crate::{intake, project::FORM, workspace};
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        if self.0.parent() == Some(std::env::temp_dir().as_path())
            && self
                .0
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("bankdesk-revision-"))
            && project::relative(&std::env::temp_dir(), &self.0).is_ok()
        {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}
fn page(balance: &str) -> Pages {
    Pages{texts:vec![format!("银行余额调节表\n单位名称：测试\t截止日：\t2024.2.29\n开户银行：Demo Bank\t币种：美元\t账号：00123456\n项目\t金额\t项目\t金额\n企业日记账余额：\t{balance}\t银行余额：\t0\n企业调节后余额：\t0\t银行调节后余额：\t0.00")],..Default::default()}
}
fn setup() -> Res<(Temp, Project, Task, PathBuf)> {
    let dir = Temp(std::env::temp_dir().join(format!("bankdesk-revision-{}", nonce())));
    fs::create_dir(&dir.0).map_err(err)?;
    let p = project::create(&dir.0, "演示")?;
    let t = intake::month(&p, "2024-02")?;
    let folder = project::subdir(&p.root.join("2024年/02月").join(FORM), "示例")?;
    let file = folder.join("单据.pdf");
    fs::write(&file, b"%PDF-original").map_err(err)?;
    let staged = intake::preview(&p, &t, None)?;
    let mut t = intake::commit(&p, &t.id, &t.updated, &staged, staged.clone(), false)?;
    t.rows = engine::rows(
        &mut t.docs[0],
        0,
        &t.month,
        Ok(page("123.00")),
        &Default::default(),
    );
    p.db()?.save(&mut t)?;
    assert_eq!(t.rows[0].amounts[0], "123.00");
    Ok((dir, p, t, file))
}
fn change(p: &Project, t: &Task, index: usize, action: &str, file: Option<PathBuf>) -> Res<Task> {
    let op = prepare(p, t, index, action, file, |_| Ok(page("245.60")))?;
    let token = op.preview.token.clone();
    commit(p, op, &token, false, false)
}

#[test]
fn overwrite_recovers_old_bytes_archives_drafts_and_rebuilds_new_rows() -> Res<()> {
    let (_dir, p, t, file) = setup()?;
    let mut draft = t.rows[0].clone();
    draft.note = "未完成复核".into();
    p.db()?.write_draft(&t.id, &t.rows[0], Some(&draft))?;
    fs::write(&file, b"%PDF-updated").map_err(err)?;
    assert_eq!(status(&p, &t)[0].state, "changed");
    let op = prepare(&p, &t, 0, "current", None, |_| Ok(page("111.23")))?;
    assert_eq!(
        (
            op.preview.drafts,
            op.preview.rows.len(),
            op.preview.affected
        ),
        (1, 1, 1)
    );
    let token = op.preview.token.clone();
    let next = commit(&p, op, &token, false, false)?;
    assert_eq!(next.docs.len(), 2);
    assert!(!next.docs[0].selected && next.docs[1].selected);
    assert_eq!(next.rows[0].source, 1);
    assert_eq!(next.rows[0].amounts[0], "111.23");
    let old = history(&p, &next)?;
    assert_eq!(old[0].drafts, 1);
    assert!(old[0].available && old[0].active == Some(1));
    assert!(p.db()?.read_draft(&t.id, &t.rows[0].id)?.is_none());
    assert_eq!(
        fs::read(open_path(&p, &next, 0)?).unwrap(),
        b"%PDF-original"
    );
    let restored = change(&p, &next, 0, "restore", None)?;
    assert_eq!(fs::read(&file).unwrap(), b"%PDF-original");
    assert_eq!(restored.rows[0].source, 2);
    assert!(status(&p, &restored).is_empty());
    assert!(history(&p, &restored)?.iter().all(|v| v.active == Some(2)));
    assert_eq!(fs::read_dir(p.root.join("项目备份")).unwrap().count(), 2);
    assert_eq!(intake::preview(&p, &restored, None)?.len(), 1);
    Ok(())
}
#[test]
fn protected_overwrite_and_failed_import_can_be_safely_repaired() -> Res<()> {
    let (_dir, p, mut t, file) = setup()?;
    fs::write(&file, b"123E-SafeNet LOCK").map_err(err)?;
    assert!(prepare(&p, &t, 0, "current", None, |_| panic!())
        .err()
        .unwrap()
        .contains("E-SafeNet"));
    t.docs.push(Doc {
        path: "2024年/02月/02_余额调节表/错放/单据.pdf".into(),
        hash: archive::digest(&file)?,
        company: "错放".into(),
        count: 0,
        error: "无法读取".into(),
        ..t.docs[0].clone()
    });
    t.rows.push(Record {
        id: "1:0".into(),
        source: 1,
        state: "pending".into(),
        ..Default::default()
    });
    p.db()?.save(&mut t)?;
    let before = t.rows[0].clone();
    assert!(change(&p, &t, 0, "keep", None).is_err());
    let op = prepare(&p, &t, 0, "keep", None, |_| panic!())?;
    assert_eq!(op.preview.merge, [1]);
    let token = op.preview.token.clone();
    let repaired = commit(&p, op, &token, false, true)?;
    assert_eq!(repaired.rows, [before]);
    assert!(repaired.docs[0].pending_replace && !repaired.docs[1].selected);
    assert_eq!(
        fs::read(open_path(&p, &repaired, 1)?).unwrap(),
        b"123E-SafeNet LOCK"
    );
    assert!(status(&p, &repaired).is_empty());
    let snapshot = workspace::snapshot(&p.db()?, &repaired.id, &repaired.updated)?;
    assert_eq!(snapshot.export.form, 0);
    assert!(snapshot
        .checks
        .iter()
        .all(|c| !c.passed() && c.reason.contains("待换新")));
    assert!(workspace::export_archive(
        &p,
        &repaired.id,
        &repaired.updated,
        workspace::ExportKind::Balances { partial: false }
    )
    .is_err());
    let clear = change(&p, &repaired, 0, "accept", None)?;
    assert!(!clear.docs[0].pending_replace);
    assert!(clear.rows == repaired.rows);
    Ok(())
}
#[test]
fn missing_and_last_removal_leave_a_usable_empty_month_restore_and_migrate() -> Res<()> {
    let (dir, p, t, file) = setup()?;
    let displaced = dir.0.join("移走.pdf");
    fs::rename(&file, &displaced).map_err(err)?;
    assert_eq!(status(&p, &t)[0].state, "missing");
    let empty = change(&p, &t, 0, "remove", None)?;
    assert!(empty.rows.is_empty() && empty.docs.iter().all(|v| !v.selected));
    assert!(workspace::snapshot(&p.db()?, &empty.id, &empty.updated)?
        .checks
        .is_empty());
    assert!(history(&p, &empty)?[0].active.is_none());
    let dest = project::subdir(&dir.0, "迁移")?;
    let copy = project::open(&p.migrate(&dest)?)?;
    let restored = change(&copy, &empty, 0, "restore", None)?;
    assert!(status(&copy, &restored).is_empty());
    let removed = change(&copy, &restored, 1, "remove", None)?;
    assert!(open_path(&copy, &removed, 1)?.starts_with(copy.root.join("2024年/02月/06_已移除文件")));
    assert!(intake::preview(&copy, &removed, None)?.is_empty());
    let mut docs = intake::preview(&copy, &removed, Some(vec![displaced.clone()]))?;
    assert!(docs[0].selected);
    docs[0].company = "甲".into();
    docs[0].kind = "form".into();
    let imported = intake::commit(
        &copy,
        &removed.id,
        &removed.updated,
        &docs,
        docs.clone(),
        false,
    )?;
    assert_eq!(imported.docs.len(), 3);
    assert!(displaced.is_file());
    Ok(())
}
#[test]
fn invalid_stale_and_duplicate_inputs_cannot_replace_data() -> Res<()> {
    let (dir, p, t, file) = setup()?;
    let other = dir.0.join("新版.pdf");
    fs::write(&other, b"%PDF-new").map_err(err)?;
    assert!(prepare(&p, &t, 0, "replace", Some(other.clone()), |_| Ok(
        Pages::default()
    ))
    .is_err());
    assert!(prepare(&p, &t, 0, "replace", Some(other.clone()), |_| Err(
        "bad".into()
    ))
    .is_err());
    assert!(
        prepare(&p, &t, 0, "replace", Some(other.clone()), |_| Ok(Pages {
            texts: vec!["title".into()],
            ..Default::default()
        }))
        .is_err()
    );
    assert!(change(&p, &t, 0, "replace", Some(file.clone())).is_err());
    let op = prepare(&p, &t, 0, "replace", Some(other.clone()), |_| {
        Ok(page("200"))
    })?;
    let token = op.preview.token.clone();
    fs::write(&other, b"%PDF-newer").map_err(err)?;
    assert!(commit(&p, op, &token, false, false).is_err());
    assert_eq!(p.db()?.load(&t.id)?.rows, t.rows);
    assert!(file.exists());
    let next = change(&p, &t, 0, "replace", Some(other.clone()))?;
    assert!(other.exists() && !file.exists());
    assert!(open_path(&p, &next, 0)?.starts_with(p.root.join("2024年/02月/05_历史版本")));
    assert_eq!(fs::read(open_path(&p, &next, 1)?).unwrap(), b"%PDF-newer");
    assert!(change(&p, &t, 0, "remove", None).is_err());
    Ok(())
}
#[test]
fn recovery_rolls_back_uncommitted_rename_and_keeps_the_original() -> Res<()> {
    let (dir, p, t, file) = setup()?;
    let mut plan = disk::Plan::new(&p, &t);
    let old = &t.docs[0];
    plan.archive(&p, old, &old.hash, true)?;
    plan.run(&p)?;
    assert!(!file.exists());
    let path = p.root.clone();
    drop(p);
    let p = project::open(&path)?;
    assert_eq!(fs::read(&file).unwrap(), b"%PDF-original");
    assert_eq!(p.db()?.load(&t.id)?.rows, t.rows);
    assert!(!p.root.join(".bankdesk/document-change.json").exists());
    assert!(dir.0.exists());
    Ok(())
}
#[test]
fn requires_reopening_closed_period_and_preserves_previous_version() -> Res<()> {
    let (_dir, p, t, file) = setup()?;
    let s = p.db()?;
    let mut data = serde_json::to_value(&t).unwrap();
    data["closing"]["closed"] = true.into();
    data["closing"]["versions"] =
        serde_json::json!([{"at":"old","operator":"test","open":0,"checks":[],"seal":"example"}]);
    s.0.execute(
        "UPDATE tasks SET data=?1 WHERE id=?2",
        rusqlite::params![data.to_string(), t.id],
    )
    .map_err(err)?;
    let t = s.load(&t.id)?;
    assert!(change(&p, &t, 0, "remove", None).is_err());
    assert!(file.is_file());
    let op = prepare(&p, &t, 0, "remove", None, |_| panic!())?;
    let token = op.preview.token.clone();
    let next = commit(&p, op, &token, true, false)?;
    assert!(!next.closing.closed);
    assert_eq!(next.closing.versions.len(), 1);
    Ok(())
}
