use super::*;
use crate::{Doc, Task};
use std::sync::atomic::{AtomicUsize, Ordering};

// Create only synthetic, disposable projects. Never open the user's live DB.
struct Sandbox(PathBuf);
impl Sandbox {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "bankdesk-project-test-{}-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let dir = std::env::temp_dir().join(name);
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn destination(&self) -> PathBuf {
        let parent = self.0.join("迁移目标");
        fs::create_dir(&parent).unwrap();
        parent
    }
}
impl Drop for Sandbox {
    fn drop(&mut self) {
        if self.0.parent() == Some(std::env::temp_dir().as_path())
            && self
                .0
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("bankdesk-project-test-")
            && inspect(&self.0).is_ok_and(|m| m.is_some_and(|m| m.is_dir()))
        {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}
fn insert(p: &Project, month: &str) -> Task {
    let parent = month_dir(&p.root, month).unwrap().join(BANK).join("公司甲");
    fs::create_dir(&parent).unwrap();
    let file = parent.join("原件.pdf");
    let bytes = b"synthetic fixture";
    fs::write(&file, bytes).unwrap();
    let mut task = Task {
        id: month.into(),
        month: month.into(),
        docs: vec![Doc {
            path: relative(&p.root, &file).unwrap(),
            hash: blake3::hash(bytes).to_hex().to_string(),
            company: "公司甲".into(),
            kind: "bank".into(),
            selected: true,
            done: true,
            ..Default::default()
        }],
        ..Default::default()
    };
    p.db().unwrap().save(&mut task).unwrap();
    task
}

#[test]
fn lock_lasts_until_drop_and_missing_database_is_not_recreated() {
    let tmp = Sandbox::new();
    let project = create(&tmp.0, "本地账套").unwrap();
    let root = project.root.clone();
    assert!(open(&root).is_err());
    assert!(create(&tmp.0, "本地账套").is_err());
    assert!(create(&root, "嵌套").is_err());
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        assert_ne!(
            fs::metadata(root.join(META)).unwrap().file_attributes() & 2,
            0
        );
    }
    drop(project);
    let again = open(&root).unwrap();
    fs::rename(root.join(DB), root.join("移走.db")).unwrap();
    assert!(again.db().is_err());
    drop(again);
    assert!(open(&root).is_err());
    assert!(!root.join(DB).exists());
}

#[test]
fn month_tree_and_windows_path_restrictions() {
    let tmp = Sandbox::new();
    let p = create(&tmp.0, "账套").unwrap();
    let dir = month_dir(&p.root, "2027-01").unwrap();
    assert_eq!(relative(&p.root, &dir).unwrap(), "2027年/01月");
    for name in [BANK, FORM, REGISTER, OUTPUT] {
        assert!(dir.join(name).is_dir());
    }
    assert!(month_dir(&p.root, "2027-13").is_err());
    assert!(month_dir(&p.root, "../2027-01").is_err());
    let leaf = resolve(&p.root, "2027年/01月/公司/新资料.pdf").unwrap();
    assert_eq!(
        relative(&p.root, &leaf).unwrap(),
        "2027年/01月/公司/新资料.pdf"
    );
    for invalid in [
        "",
        "/根目录",
        "../a",
        "a/../b",
        "a//b",
        r"a\..\b",
        r"C:\tmp",
        r"\\server\share",
        "a:stream",
        "NUL.txt",
        "CON .pdf",
        "a.",
        "x ",
        "COM¹",
        r"\\?\c:\路径",
    ] {
        assert!(resolve(&p.root, invalid).is_err(), "accepted {invalid}");
    }
    assert!(relative(&p.root, &tmp.0.join("隔壁.pdf")).is_err());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&tmp.0, p.root.join("链接")).unwrap();
        assert!(resolve(&p.root, "链接/越界.pdf").is_err());
    }
}

#[test]
fn restore_rolls_back_history_and_drafts_without_duplicating_tasks() {
    let tmp = Sandbox::new();
    let p = create(&tmp.0, "总部").unwrap();
    let task = insert(&p, "2026-12");
    let live = p.db().unwrap();
    live.0
        .execute("INSERT INTO drafts VALUES ('task','row','a','b')", [])
        .unwrap();
    let first = p.backup().unwrap();
    live.0.execute("DELETE FROM drafts", []).unwrap();
    insert(&p, "2027-01");
    assert_eq!(live.list().unwrap().len(), 2);
    drop(live);
    p.restore(&first).unwrap();
    let db = p.db().unwrap();
    assert_eq!(db.list().unwrap().len(), 1);
    assert_eq!(db.load(&task.id).unwrap().updated, task.updated);
    assert_eq!(
        db.0.query_row("SELECT count(*) FROM drafts", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    let automatic = fs::read_dir(p.root.join(BACKUPS))
        .unwrap()
        .map(|x| x.unwrap().path())
        .find(|x| *x != first && x.extension().is_some_and(|e| e == "db"))
        .unwrap();
    drop(db);
    p.restore(&automatic).unwrap();
    assert_eq!(p.db().unwrap().list().unwrap().len(), 2);
}

#[test]
fn invalid_or_unrelated_backup_never_replaces_project() {
    let tmp = Sandbox::new();
    let p = create(&tmp.0, "项目甲").unwrap();
    let other = create(&tmp.0, "项目乙").unwrap();
    insert(&p, "2026-12");
    let own = p.backup().unwrap();
    let foreign = other.backup().unwrap();
    assert!(p.restore(&foreign).is_err());
    let copied = p.root.join(BACKUPS).join("异项目.db");
    fs::copy(&foreign, &copied).unwrap();
    assert!(p.restore(&copied).is_err());
    let elsewhere = p.root.join("同项目.db");
    fs::copy(&own, &elsewhere).unwrap();
    assert!(p.restore(&elsewhere).is_err());
    let broken = p.root.join(BACKUPS).join("损坏.db");
    fs::write(&broken, [0; 1024]).unwrap();
    assert!(p.restore(&broken).is_err());
    assert_eq!(p.db().unwrap().list().unwrap().len(), 1);
}

#[test]
fn restore_checks_logical_schema_and_month_identity_before_replacing() {
    let tmp = Sandbox::new();
    let p = create(&tmp.0, "唯一月份").unwrap();
    insert(&p, "2027-01");
    for sql in [
        "INSERT INTO tasks SELECT 'copy',data FROM tasks",
        "ALTER TABLE drafts RENAME COLUMN original TO wrong_column",
        "DROP TABLE logs",
    ] {
        let bad = p.backup().unwrap();
        connect(&bad, false).unwrap().execute_batch(sql).unwrap();
        let before = fs::read_dir(p.root.join(BACKUPS)).unwrap().count();
        assert!(p.restore(&bad).is_err());
        assert_eq!(fs::read_dir(p.root.join(BACKUPS)).unwrap().count(), before);
        assert_eq!(p.db().unwrap().list().unwrap().len(), 1);
    }
}

#[test]
fn migration_keeps_originals_and_snapshot_paths_relocatable() {
    let tmp = Sandbox::new();
    let p = create(&tmp.0, "测试项目").unwrap();
    let t = insert(&p, "2026-12");
    let snapshot = p.backup().unwrap();
    assert!(p.migrate(&p.root.join(BACKUPS)).is_err());
    let dest = tmp.destination();
    let root = p.migrate(&dest).unwrap();
    let copy = open(&root).unwrap();
    assert_eq!(copy.id, p.id);
    let restored = copy.db().unwrap().load(&t.id).unwrap();
    assert_eq!(restored.docs[0].path, t.docs[0].path);
    assert!(copy
        .root
        .join(BACKUPS)
        .join(snapshot.file_name().unwrap())
        .is_file());
    assert_eq!(
        fs::read(copy.root.join(&t.docs[0].path)).unwrap(),
        b"synthetic fixture"
    );
    assert!(p.migrate(&dest).is_err());
    let original = p.root.join(&t.docs[0].path);
    fs::write(&original, b"changed after import").unwrap();
    let second = tmp.0.join("其他父目录");
    fs::create_dir(&second).unwrap();
    assert!(p.migrate(&second).is_err());
    assert!(!second.join(&p.name).exists());
    let root = p.root.clone();
    drop(p);
    assert!(open(&root).is_ok(), "moved originals must be relinkable");
}
