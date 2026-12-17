//! Lite shares filesystem safety with the main app, but has its own manifest,
//! SQLite schema and lifecycle. An open month holds the same project lock.
use super::{Book, Library};
use crate::{
    engine::{err, Res},
    project as fsx,
};
use rusqlite::{Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
    sync::Arc,
};

const MANIFEST: &str = ".bankdesk/lite-project.json";
const DB: &str = ".bankdesk/lite.db";
// Earlier versions would drop the new JSON fields on save.
const FORMAT: u32 = 2;
pub(super) const OUTPUT: &str = "02_导出结果";

#[derive(Serialize, Deserialize)]
struct Manifest {
    version: u32,
    id: String,
    name: String,
}

#[derive(Clone, Debug)]
pub(crate) struct LiteProject {
    pub root: PathBuf,
    pub name: String,
    id: String,
    _guard: Arc<File>,
}

pub(crate) fn month_dirs(root: &Path, month: &str) -> Res<(PathBuf, PathBuf)> {
    crate::month_end(month)?;
    let year = fsx::subdir(root, &format!("{}年", &month[..4]))?;
    let base = fsx::subdir(&year, &format!("{}月", &month[5..]))?;
    Ok((fsx::subdir(&base, fsx::BANK)?, fsx::subdir(&base, OUTPUT)?))
}

fn check_db(db: &Connection, id: &str) -> Res<()> {
    let found: String = db
        .query_row("SELECT id FROM lite_project WHERE singleton=1", [], |r| {
            r.get(0)
        })
        .map_err(|_| "无法识别轻量版数据库，请检查项目备份")?;
    if found != id {
        return Err("项目标识不一致，请检查项目文件夹和数据库".into());
    }
    Ok(())
}
fn verify(db: &Connection, id: &str) -> Res<()> {
    check_db(db, id)?;
    let ok: String = db
        .query_row("PRAGMA quick_check(1)", [], |r| r.get(0))
        .map_err(err)?;
    if ok != "ok" {
        return Err("项目数据库不完整，请检查项目备份".into());
    }
    for query in [
        "SELECT id,rev,shared,last FROM lite_project",
        "SELECT month,entries FROM lite_month",
        "SELECT source,month,path FROM lite_source",
        "SELECT month,source FROM lite_skipped",
    ] {
        db.prepare(query)
            .map_err(|_| "项目数据库结构不完整，请检查项目备份")?;
    }
    Ok(())
}

impl LiteProject {
    pub fn create(parent: &Path, name: &str) -> Res<Self> {
        let (root, guard) = fsx::new_root(parent, name)?;
        let path = fsx::resolve(&root, DB)?;
        File::create_new(&path).map_err(err)?;
        let db = Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(err)?;
        db.execute_batch("BEGIN IMMEDIATE;
           CREATE TABLE lite_project(singleton INTEGER PRIMARY KEY CHECK(singleton=1),id TEXT NOT NULL,
                rev INTEGER NOT NULL,shared TEXT NOT NULL,last TEXT NOT NULL);
           INSERT INTO lite_project VALUES(1,lower(hex(randomblob(16))),0,'{}','');
           CREATE TABLE lite_month(month TEXT PRIMARY KEY,entries TEXT NOT NULL);
           CREATE TABLE lite_source(source TEXT PRIMARY KEY,month TEXT NOT NULL REFERENCES lite_month(month),path TEXT NOT NULL UNIQUE COLLATE NOCASE);
           CREATE TABLE lite_skipped(month TEXT NOT NULL,source TEXT NOT NULL,PRIMARY KEY(month,source));
           COMMIT;").map_err(err)?;
        let id: String = db
            .query_row("SELECT id FROM lite_project", [], |r| r.get(0))
            .map_err(err)?;
        verify(&db, &id)?;
        super::collection::register_dirs(&root)?;
        let manifest = Manifest {
            version: FORMAT,
            id: id.clone(),
            name: name.into(),
        };
        let bytes = serde_json::to_vec_pretty(&manifest).map_err(err)?;
        crate::workspace::output::write_checked(&fsx::resolve(&root, MANIFEST)?, &bytes)?.finish();
        Ok(Self {
            root,
            name: name.into(),
            id,
            _guard: Arc::new(guard),
        })
    }

    pub fn open(root: &Path) -> Res<Self> {
        fsx::outside_existing_project(root.parent().ok_or("请选择轻量版项目文件夹")?)?;
        let path = fsx::resolve(root, MANIFEST)?;
        if fsx::resolve(root, ".bankdesk/project.json")?.exists() {
            return Err("这是完整版项目，请选择独立的轻量版项目文件夹".into());
        }
        if !fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= 16384) {
            return Err("请选择含 .bankdesk/lite-project.json 的完整轻量版项目目录".into());
        }
        let m: Manifest = serde_json::from_slice(&fs::read(&path).map_err(err)?)
            .map_err(|_| "轻量版项目说明文件损坏")?;
        fsx::validate_name(&m.name)?;
        if !(1..=FORMAT).contains(&m.version)
            || m.id.len() != 32
            || !m.id.bytes().all(|v| v.is_ascii_hexdigit())
        {
            return Err("项目格式无效或版本不受支持".into());
        }
        let p = Self {
            root: root.to_owned(),
            id: m.id,
            name: m.name,
            _guard: Arc::new(fsx::acquire(root)?),
        };
        verify(&p.db()?, &p.id)?;
        if m.version == 1 {
            p.upgrade(&path)?;
        }
        super::collection::register_dirs(root)?;
        Ok(p)
    }
    fn upgrade(&self, manifest: &Path) -> Res<()> {
        use crate::workspace::output::write_checked;
        let backup = self.backup()?;
        write_checked(
            &backup.with_extension("json"),
            &fs::read(manifest).map_err(err)?,
        )?
        .finish();
        let mut db = self.db()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(err)?;
        let json: String = tx
            .query_row("SELECT shared FROM lite_project", [], |r| r.get(0))
            .map_err(err)?;
        let mut book: Book = serde_json::from_str(&json).map_err(err)?;
        for a in &mut book.accounts {
            if a.source.is_empty() {
                a.source = "原有账号".into();
            }
        }
        {
            let mut q = tx
                .prepare("SELECT month,entries FROM lite_month ORDER BY month")
                .map_err(err)?;
            let mut rows = q.query([]).map_err(err)?;
            while let Some(row) = rows.next().map_err(err)? {
                let month: String = row.get(0).map_err(err)?;
                crate::month_end(&month)?;
                let entries: String = row.get(1).map_err(err)?;
                serde_json::from_str::<Vec<super::Entry>>(&entries).map_err(err)?;
                book.ensure_scope(&month);
            }
        }
        let bytes = serde_json::to_vec_pretty(&Manifest {
            version: FORMAT,
            id: self.id.clone(),
            name: self.name.clone(),
        })
        .map_err(err)?;
        let temp = fsx::resolve(
            &self.root,
            &format!(
                ".bankdesk/lite-{}.tmp",
                chrono::Utc::now().timestamp_micros()
            ),
        )?;
        let staged = write_checked(&temp, &bytes)?;
        tx.execute(
            "UPDATE lite_project SET shared=?1,rev=rev+1",
            [serde_json::to_string(&book).map_err(err)?],
        )
        .map_err(err)?;
        // The original database layout remains readable. A retry after an
        // interrupted upgrade will safely reuse any already initialized scopes.
        tx.commit().map_err(err)?;
        fs::rename(&temp, manifest).map_err(err)?;
        staged.finish();
        Ok(())
    }
    pub(super) fn db(&self) -> Res<Connection> {
        let db = fsx::connect(&fsx::resolve(&self.root, DB)?, false)?;
        check_db(&db, &self.id)?;
        Ok(db)
    }
    pub fn months(&self) -> Res<Vec<String>> {
        let db = self.db()?;
        let mut q = db
            .prepare("SELECT month FROM lite_month ORDER BY month DESC")
            .map_err(err)?;
        let months = q
            .query_map([], |r| r.get(0))
            .map_err(err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(err)?;
        Ok(months)
    }
    pub fn last(&self) -> Res<String> {
        self.db()?
            .query_row("SELECT last FROM lite_project", [], |r| r.get(0))
            .map_err(err)
    }
    pub fn select(&self, month: &str) -> Res<Library> {
        month_dirs(&self.root, month)?;
        let mut db = self.db()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(err)?;
        if tx
            .execute("INSERT OR IGNORE INTO lite_month VALUES(?1,'[]')", [month])
            .map_err(err)?
            == 1
        {
            let shared: String = tx
                .query_row("SELECT shared FROM lite_project", [], |r| r.get(0))
                .map_err(err)?;
            let mut book: Book = serde_json::from_str(&shared).map_err(err)?;
            book.ensure_scope(month);
            tx.execute(
                "UPDATE lite_project SET shared=?1",
                [serde_json::to_string(&book).map_err(err)?],
            )
            .map_err(err)?;
        }
        tx.execute(
            "UPDATE lite_project SET last=?1,rev=rev+1 WHERE last<>?1",
            [month],
        )
        .map_err(err)?;
        tx.commit().map_err(err)?;
        self.current(month)
    }
    pub fn current(&self, month: &str) -> Res<Library> {
        if !month.is_empty() {
            crate::month_end(month)?;
        }
        if self.last()? != month {
            return Err("当前月份已切换，请刷新后再操作".into());
        }
        Ok(Library {
            project: self.clone(),
            month: month.to_owned(),
        })
    }

    pub fn backup(&self) -> Res<PathBuf> {
        let db = self.db()?;
        let dir = fsx::subdir(&self.root, "项目备份")?;
        let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S_%6f");
        let path = fsx::resolve(&dir, &format!("轻量版备份_{stamp}.db"))?;
        let temp = fsx::resolve(&dir, &format!(".lite-{stamp}.tmp"))?;
        File::create_new(&temp).map_err(err)?;
        let result = (|| {
            let mut dst =
                Connection::open_with_flags(&temp, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
                    .map_err(err)?;
            if !matches!(
                rusqlite::backup::Backup::new(&db, &mut dst)
                    .map_err(err)?
                    .step(-1)
                    .map_err(err)?,
                rusqlite::backup::StepResult::Done
            ) {
                return Err("数据库正忙，请稍后重试".to_string());
            }
            verify(&dst, &self.id)?;
            dst.close().map_err(|(_, e)| err(e))?;
            fsx::publish(&temp, &path).map_err(err)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result?;
        Ok(path)
    }
}
