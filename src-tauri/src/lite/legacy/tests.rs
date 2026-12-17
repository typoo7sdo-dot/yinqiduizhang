use super::*;
use crate::lite::tests::Temp;
use serde_json::{json, Value};

fn original_fixture(old: &Path, bytes: &[u8], day: &str) -> Res<Value> {
    let hash = blake3::hash(bytes).to_hex().to_string();
    let parent = subdir(&subdir(old, INPUT)?, &hash[..20])?;
    fs::write(parent.join("银行.pdf"), bytes).map_err(err)?;
    let row = json!({
        "id":format!("{hash}:0"),"file":"银行.pdf","source":hash,
        "pages":1,"page":1,"end_page":1,"date":day,"bank":"DEMO","currency":"USD",
        "account":"00012345678","raw_account":"00012345678","balance":"98.32",
        "format":"demo","format_name":"DEMO","status":"auto"
    });
    Ok(json!({"raw":row,"excluded":false,"review":null}))
}

fn old_library(parent: &Path) -> Res<PathBuf> {
    let old = subdir(parent, "旧版")?;
    let mut first = original_fixture(&old, b"source A", "2026-11-30")?;
    let mut second = original_fixture(&old, b"source B", "2026-10-31")?;
    let _orphan = original_fixture(&old, b"orphan", "")?;
    let mut correction = first["raw"].clone();
    correction["date"] = json!("2026-10-31");
    correction["balance"] = json!("100.05");
    correction["matched"] = json!("1");
    correction["status"] = json!("confirmed");
    first["review"] = correction;
    second["excluded"] = json!(true);
    let data = json!({
        "entries":[first,second],
        "accounts":[{"id":"1","bank":"DEMO","currency":"USD","account":"00012345678","note":"测试"}],
        "rules":[{"id":"2","format":"demo","format_name":"DEMO","raw_account":"00012345678",
                 "bank":"DEMO","currency":"USD","account_id":"1","hint":""}],
        "seq":2,
        "taught":{(first["raw"]["id"].as_str().unwrap()):"2"}
    });
    let db = Connection::open(old.join(DATABASE)).map_err(err)?;
    db.execute_batch("CREATE TABLE lite_book(id INTEGER PRIMARY KEY, rev INTEGER, data TEXT);")
        .map_err(err)?;
    db.execute("INSERT INTO lite_book VALUES (1,5,?)", [data.to_string()])
        .map_err(err)?;
    fs::write(
        subdir(&old, OUTPUT)?.join("此前导出.xlsx"),
        b"historical output",
    )
    .map_err(err)?;
    Ok(old)
}

// Compare the actual persisted entries by stable ID, including the original
// extraction, review, exclusion, Seq and all contributors to remembered rules.
fn compare_contents(old: &Path, project: &LiteProject) -> Res<()> {
    let mut expected = read(old)?.book;
    let db = project.db()?;
    let shared: String = db
        .query_row("SELECT shared FROM lite_project", [], |r| r.get(0))
        .map_err(err)?;
    let mut copied: Book = serde_json::from_str(&shared).map_err(err)?;
    for month in project.months()? {
        let records: String = db
            .query_row(
                "SELECT entries FROM lite_month WHERE month=?",
                [month],
                |r| r.get(0),
            )
            .map_err(err)?;
        copied
            .entries
            .extend(serde_json::from_str::<Vec<crate::lite::Entry>>(&records).map_err(err)?);
    }
    for book in [&mut expected, &mut copied] {
        book.entries.sort_by(|a, b| a.raw.id.cmp(&b.raw.id));
    }
    assert!(
        serde_json::to_value(copied).map_err(err)?
            == serde_json::to_value(expected).map_err(err)?
    );
    Ok(())
}

#[test]
fn copy_preserves_reviews_rules_exclusions_and_history() -> Res<()> {
    let temp = Temp::new()?;
    let old = old_library(&temp.0)?;
    let before = digest(&old.join(DATABASE))?;
    let p = preview(&old)?;
    for dir in [INPUT, OUTPUT] {
        fs::write(old.join(dir).join("~$临时锁.xlsx"), b"owner").map_err(err)?;
    }
    let locked = preview(&old)?;
    assert_eq!(locked.token, p.token);
    assert_eq!((locked.extra, locked.exports), (p.extra, p.exports));
    assert_eq!(
        (p.files.len(), p.accounts, p.rules, p.extra, p.exports),
        (2, 1, 1, 1, 1)
    );
    assert!(p.files.iter().all(|f| f.month == "2026-10" && f.rows == 1));
    let new = migrate(&old, &temp.0, "新项目", &p.token, HashMap::new())?;
    for dir in [INPUT, OUTPUT] {
        assert!(!new
            .root
            .join(ARCHIVE)
            .join(dir)
            .join("~$临时锁.xlsx")
            .exists());
        assert!(old.join(dir).join("~$临时锁.xlsx").exists());
    }
    compare_contents(&old, &new)?;
    assert_eq!(new.months()?, vec!["2026-10"]);
    let lib = new.select("2026-10")?;
    let s = lib.snapshot()?;
    assert_eq!((s.rows.len(), s.accounts.len(), s.rules.len()), (2, 1, 1));
    assert_eq!(s.accounts[0].note, "测试");
    let corrected = s.rows.iter().find(|r| r.status == "confirmed").unwrap();
    assert_eq!(corrected.balance, "100.05");
    assert_eq!(corrected.id, format!("{}:0", corrected.source));
    assert!(s.rows.iter().any(|r| r.status == "excluded"));
    assert_eq!(lib.preview(&corrected.source, 1)?.0, b"source A");
    assert_eq!(lib.export(s.rev, true)?.count, 1);
    for (key, hash) in read(&old)?.history {
        assert_eq!(digest(&new.root.join(ARCHIVE).join(key))?, hash);
    }
    let input = month_dirs(&new.root, "2026-10")?.0;
    assert_eq!(fs::read_dir(input).map_err(err)?.count(), 2);
    assert_eq!(digest(&old.join(DATABASE))?, before);
    assert_eq!(preview(&old)?.token, p.token);
    assert!(migrate(&old, &temp.0, "新项目", &p.token, HashMap::new()).is_err());
    assert!(migrate(&old, &old, "新项目", &p.token, HashMap::new()).is_err());
    Ok(())
}

#[test]
fn mixed_month_must_be_assigned_and_cross_period_rows_stay_pending() -> Res<()> {
    let temp = Temp::new()?;
    let old = old_library(&temp.0)?;
    let mut batch = read(&old)?.book;
    let mut entry = batch.entries[0].clone();
    entry.raw.id = "manual:3".into();
    entry.review = None;
    batch.entries.push(entry);
    let db = Connection::open(old.join(DATABASE)).map_err(err)?;
    db.execute(
        "UPDATE lite_book SET data=?",
        [serde_json::to_string(&batch).map_err(err)?],
    )
    .map_err(err)?;
    drop(db);
    let p = preview(&old)?;
    let mixed = p.files.iter().find(|f| f.rows == 2).unwrap();
    assert!(mixed.month.is_empty());
    assert!(migrate(&old, &temp.0, "复制", &p.token, HashMap::new()).is_err());
    let map = HashMap::from([(mixed.source.clone(), "2026-11".into())]);
    let new = migrate(&old, &temp.0, "复制", &p.token, map)?;
    compare_contents(&old, &new)?;
    assert_eq!(new.months()?.len(), 2);
    let s = new.select("2026-11")?.snapshot()?;
    assert_eq!(s.rows.len(), 2);
    assert!(s
        .rows
        .iter()
        .any(|r| r.date == "2026-10-31" && r.status == "pending"));
    Ok(())
}

#[test]
fn stale_files_and_invalid_sources_never_publish_a_project() -> Res<()> {
    let temp = Temp::new()?;
    let old = old_library(&temp.0)?;
    let p = preview(&old)?;
    fs::write(old.join(OUTPUT).join("新增.xlsx"), b"new").map_err(err)?;
    assert!(migrate(&old, &temp.0, "新项目", &p.token, HashMap::new()).is_err());
    let f = &p.files[0];
    let path = old.join(original(&f.source, &f.file)?);
    fs::write(&path, b"replaced").map_err(err)?;
    assert!(preview(&old).is_err());
    fs::remove_file(path).map_err(err)?;
    assert!(preview(&old).is_err());
    assert!(original(&f.source, "../escape.pdf").is_err());
    assert!(!temp.0.join("新项目").exists());
    Ok(())
}

#[test]
#[ignore = "BANKDESK_LITE_LEGACY must point at a private 0.1.0 folder copy"]
fn migrate_local_copy() -> Res<()> {
    let old = PathBuf::from(std::env::var_os("BANKDESK_LITE_LEGACY").ok_or("请选择旧版资料副本")?);
    let temp = Temp::new()?;
    let p = preview(&old)?;
    assert!(!p.files.is_empty() && p.accounts > 0 && p.rules > 0 && p.exports > 0);
    let root = migrate(&old, &temp.0, "迁移验证", &p.token, HashMap::new())?.root;
    let project = LiteProject::open(&root)?;
    compare_contents(&old, &project)?;
    let months = project.months()?;
    let (mut rows, mut exported) = (0, 0);
    let mut files = HashSet::new();
    for month in &months {
        let lib = project.select(month)?;
        let snapshot = lib.snapshot()?;
        assert_eq!(
            (snapshot.accounts.len(), snapshot.rules.len()),
            (p.accounts, p.rules)
        );
        for r in &snapshot.rows {
            if files.insert(r.source.clone()) {
                assert!(!lib.preview(&r.source, r.page)?.0.is_empty());
            }
        }
        rows += snapshot.rows.len();
        let usable = snapshot
            .rows
            .iter()
            .filter(|r| matches!(r.status.as_str(), "confirmed" | "auto") && r.conflict.is_empty())
            .count();
        if usable > 0 {
            let out = lib.export(snapshot.rev, true)?;
            assert_eq!(out.count, usable);
            exported += out.count;
        }
    }
    assert_eq!(rows, p.files.iter().map(|f| f.rows).sum::<usize>());
    assert_eq!(files.len(), p.files.len());
    assert!(exported > 0);
    assert!(preview(&old)?.token == p.token);
    for (key, hash) in read(&old)?.history {
        assert!(digest(&root.join(ARCHIVE).join(key))? == hash);
    }
    eprintln!("Legacy migration OK. {} originals, {} accounts, {} rules, {} old exports, {} months, {rows} rows, {exported} exportable.",files.len(),p.accounts,p.rules,p.exports,months.len());
    Ok(())
}
