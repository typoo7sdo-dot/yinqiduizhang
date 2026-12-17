//! Lite shares filesystem safety with the main app, but has its own manifest,
//! SQLite schema and lifecycle. An open month holds the same project lock.
use super::{Book, Entry, Library};
use crate::{
    engine::{err, Res},
    project as fsx,
};
use rusqlite::{params, Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    fs::{self, File},
    path::{Path, PathBuf},
    sync::Arc,
};

const MANIFEST: &str = ".bankdesk/lite-project.json";
const DB: &str = ".bankdesk/lite.db";
const FORMAT: u32 = 1;
pub(super) const OUTPUT: &str = "02_导出结果";
pub(super) const OLD_DB: &str = "对账单数据.sqlite";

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

fn validate_parent(parent: &Path) -> Res<()> {
    fsx::outside_existing_project(parent)?;
    if parent.ancestors().any(|p| p.join(OLD_DB).exists()) {
        return Err("不能在旧版资料目录内建立项目，请另选上级目录".into());
    }
    Ok(())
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
        validate_parent(parent)?;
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
        validate_parent(root.parent().ok_or("请选择轻量版项目文件夹")?)?;
        let path = fsx::resolve(root, MANIFEST)?;
        if fsx::resolve(root, ".bankdesk/project.json")?.exists() {
            return Err("这是完整版项目，请选择独立的轻量版项目文件夹".into());
        }
        if !fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= 16384) {
            return Err("请选择含 .bankdesk/lite-project.json 的完整轻量版项目目录".into());
        }
        let m: Manifest = serde_json::from_slice(&fs::read(path).map_err(err)?)
            .map_err(|_| "轻量版项目说明文件损坏")?;
        fsx::validate_name(&m.name)?;
        if m.version != FORMAT || m.id.len() != 32 || !m.id.bytes().all(|v| v.is_ascii_hexdigit()) {
            return Err("项目格式无效或版本不受支持".into());
        }
        let p = Self {
            root: root.to_owned(),
            id: m.id,
            name: m.name,
            _guard: Arc::new(fsx::acquire(root)?),
        };
        verify(&p.db()?, &p.id)?;
        Ok(p)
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
        tx.execute("INSERT OR IGNORE INTO lite_month VALUES(?1,'[]')", [month])
            .map_err(err)?;
        tx.execute(
            "UPDATE lite_project SET last=?1,rev=rev+1 WHERE last<>?1",
            [month],
        )
        .map_err(err)?;
        tx.commit().map_err(err)?;
        self.current(month)
    }
    pub fn current(&self, month: &str) -> Res<Library> {
        crate::month_end(month)?;
        if self.last()? != month {
            return Err("当前月份已切换，请刷新后再操作".into());
        }
        Ok(Library {
            project: self.clone(),
            month: month.to_owned(),
        })
    }

    // Seed a *new*, still unpublished project in a single transaction. Source
    // IDs are retained, including keys in taught linking evidence to rules.
    pub(super) fn seed(
        &self,
        mut book: Book,
        months: &HashMap<String, String>,
        paths: &HashMap<String, String>,
    ) -> Res<()> {
        let mut db = self.db()?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(err)?;
        let empty: bool = tx
            .query_row(
                "SELECT rev=0 AND NOT EXISTS(SELECT 1 FROM lite_month) FROM lite_project",
                [],
                |r| r.get(0),
            )
            .map_err(err)?;
        if !empty {
            return Err("迁移仅允许写入空白项目".into());
        }
        let mut groups = BTreeMap::<String, Vec<Entry>>::new();
        for e in std::mem::take(&mut book.entries) {
            let month = months.get(&e.raw.source).ok_or("请为每份原件选择月份")?;
            crate::month_end(month)?;
            groups.entry(month.clone()).or_default().push(e);
        }
        let last = groups.keys().next_back().cloned().unwrap_or_default();
        for (month, entries) in groups {
            let (input, _) = month_dirs(&self.root, &month)?;
            tx.execute(
                "INSERT INTO lite_month VALUES(?1,?2)",
                params![month, serde_json::to_string(&entries).map_err(err)?],
            )
            .map_err(err)?;
            let mut seen = std::collections::HashSet::new();
            for entry in entries {
                let source = entry.raw.source;
                if !seen.insert(source.clone()) {
                    continue;
                }
                let path =
                    fsx::resolve(&self.root, paths.get(&source).ok_or("缺少迁移的原件路径")?)?;
                fsx::relative(&input, &path)?;
                if blake3::hash(&fs::read(&path).map_err(err)?)
                    .to_hex()
                    .as_str()
                    != source
                {
                    return Err("复制后的原件指纹不符，迁移已取消".into());
                }
                tx.execute(
                    "INSERT INTO lite_source VALUES(?1,?2,?3)",
                    params![source, month, fsx::relative(&self.root, &path)?],
                )
                .map_err(err)?;
            }
        }
        book.month.clear();
        tx.execute(
            "UPDATE lite_project SET rev=1,shared=?1,last=?2",
            params![serde_json::to_string(&book).map_err(err)?, last],
        )
        .map_err(err)?;
        tx.commit().map_err(err)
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
