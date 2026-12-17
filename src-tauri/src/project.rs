//! A project is a directory, its manifest, and a single locked database.
//! Only creation initializes SQLite. Opening never repairs a missing database.
use crate::{
    engine::{err, Res},
    storage::Store,
};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    time::Duration,
};

mod copies;
mod paths;
#[cfg(test)]
mod tests;

pub use paths::{component, month_dir, publish, relative, resolve};
use paths::{directory, ensure_dir, inspect};

pub const BANK: &str = "01_银行对账单";
pub const FORM: &str = "02_余额调节表";
pub const REGISTER: &str = "03_账户台账";
pub const OUTPUT: &str = "04_导出结果";
pub const VERSIONS: &str = "05_历史版本";
pub const REMOVED: &str = "06_已移除文件";
pub(crate) use paths::ensure_dir as subdir;
const META: &str = ".bankdesk";
const DB: &str = ".bankdesk/bankdesk.db";
const MANIFEST: &str = ".bankdesk/project.json";
const LOCK: &str = ".bankdesk/project.lock";
const BACKUPS: &str = "项目备份";
const FORMAT: u32 = 1;

#[derive(Debug)]
pub struct Project {
    pub root: PathBuf,
    pub name: String,
    pub id: String,
    // This handle owns the exclusive lock until the whole Project is dropped.
    _guard: File,
}
#[derive(Serialize, Deserialize)]
struct Manifest {
    version: u32,
    id: String,
    name: String,
}

pub(crate) fn validate_name(name: &str) -> Res<()> {
    component(name)?;
    if name.trim() != name || name.eq_ignore_ascii_case(META) {
        return Err("项目名称不能包含首尾空格或使用内部保留名称".into());
    }
    Ok(())
}

pub(crate) fn outside_existing_project(parent: &Path) -> Res<()> {
    directory(parent)?;
    for p in parent.ancestors() {
        if inspect(&p.join(META))?.is_some() {
            return Err("不能在已有项目内嵌套新项目，请另选上级目录".into());
        }
    }
    Ok(())
}

pub(crate) fn acquire(root: &Path) -> Res<File> {
    let path = resolve(root, LOCK)?;
    let mut opts = OpenOptions::new();
    opts.read(true).write(true).create(true).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Deny deleting or replacing an open lock on Windows.
        opts.share_mode(0);
    }
    let f = opts
        .open(path)
        .map_err(|e| format!("项目已被其他窗口占用，或没有写入权限，{e}"))?;
    f.try_lock()
        .map_err(|_| "项目已被其他窗口占用，请关闭后重试")?;
    Ok(f)
}

pub(crate) fn new_root(parent: &Path, name: &str) -> Res<(PathBuf, File)> {
    validate_name(name)?;
    outside_existing_project(parent)?;
    let root = parent.join(name);
    fs::create_dir(&root).map_err(|e| format!("无法新建项目，请检查写入权限或同名目录，{e}"))?;
    let meta = ensure_dir(&root, META)?;
    paths::hide(&meta)?;
    let guard = acquire(&root)?;
    ensure_dir(&root, BACKUPS)?;
    Ok((root, guard))
}

fn write_manifest(root: &Path, id: &str, name: &str) -> Res<()> {
    let bytes = serde_json::to_vec_pretty(&Manifest {
        version: FORMAT,
        id: id.into(),
        name: name.into(),
    })
    .map_err(err)?;
    let mut file = File::create_new(resolve(root, MANIFEST)?).map_err(err)?;
    file.write_all(&bytes)
        .and_then(|_| file.sync_all())
        .map_err(err)
}

fn read_manifest(root: &Path) -> Res<Manifest> {
    let path = resolve(root, MANIFEST)?;
    if !inspect(&path)?.is_some_and(|m| m.is_file() && m.len() <= 16_384) {
        return Err("请选择包含 .bankdesk/project.json 的完整项目目录".into());
    }
    let m: Manifest =
        serde_json::from_slice(&fs::read(path).map_err(err)?).map_err(|_| "项目说明文件无效")?;
    validate_name(&m.name)?;
    if m.version != FORMAT || m.id.len() != 32 || !m.id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("项目格式无效或版本不受支持".into());
    }
    Ok(m)
}

pub fn create(parent: &Path, name: &str) -> Res<Project> {
    let (root, guard) = new_root(parent, name)?;
    let path = resolve(&root, DB)?;
    let store = Store::open(&path)?;
    store.0.execute_batch("BEGIN IMMEDIATE;
        CREATE TABLE project_identity(singleton INTEGER PRIMARY KEY CHECK(singleton=1), id TEXT NOT NULL);
        INSERT INTO project_identity VALUES(1,lower(hex(randomblob(16))));
        COMMIT;").map_err(err)?;
    let id = identity(&store.0)?;
    verify(&store.0, &id)?;
    write_manifest(&root, &id, name)?;
    Ok(Project {
        root,
        name: name.into(),
        id,
        _guard: guard,
    })
}

pub fn open(root: &Path) -> Res<Project> {
    directory(root)?;
    outside_existing_project(root.parent().ok_or("请选择具体项目目录")?)?;
    let m = read_manifest(root)?;
    let guard = acquire(root)?;
    let project = Project {
        root: root.to_owned(),
        name: m.name,
        id: m.id,
        _guard: guard,
    };
    let store = project.db()?;
    verify(&store.0, &project.id)?;
    crate::changes::recover(&project, &store)?;
    Ok(project)
}

fn identity(db: &Connection) -> Res<String> {
    db.query_row(
        "SELECT id FROM project_identity WHERE singleton=1",
        [],
        |r| r.get(0),
    )
    .map_err(|_| "缺少有效的项目数据库标识".into())
}

fn verify(db: &Connection, id: &str) -> Res<()> {
    if identity(db)? != id {
        return Err("数据库与当前项目不匹配".into());
    }
    let result: String = db
        .query_row("PRAGMA integrity_check(1)", [], |r| r.get(0))
        .map_err(err)?;
    if result != "ok" {
        return Err("数据库完整性检查失败，已中止操作".into());
    }
    let count: i64 = db
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type='table' AND
         name IN ('tasks','logs','config','cache','drafts','project_identity')",
            [],
            |r| r.get(0),
        )
        .map_err(err)?;
    if count != 6 {
        return Err("项目数据库表不完整，已中止操作".into());
    }
    for columns in [
        "id, data FROM tasks",
        "task, created, action, payload FROM logs",
        "id, data FROM config",
        "key, data FROM cache",
        "task, record, original, data FROM drafts",
    ] {
        db.prepare(&format!("SELECT {columns} LIMIT 0"))
            .map_err(|_| "项目数据库字段缺失，请核实备份版本")?;
    }
    let invalid: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM tasks GROUP BY json_extract(data,'$.month')
        HAVING json_extract(data,'$.month') IS NULL OR count(*)>1)",
            [],
            |r| r.get(0),
        )
        .map_err(err)?;
    if invalid {
        return Err("项目存在重复月份或缺少月份，已中止操作".into());
    }
    Ok(())
}

pub(crate) fn connect(path: &Path, read_only: bool) -> Res<Connection> {
    if !inspect(path)?.is_some_and(|m| m.is_file() && m.len() >= 512) {
        return Err("项目数据库缺失或不完整，请检查项目目录和备份".into());
    }
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut p = path.as_os_str().to_owned();
        p.push(suffix);
        if inspect(Path::new(&p))?.is_some_and(|m| !m.is_file()) {
            return Err("数据库辅助文件路径异常".into());
        }
    }
    let flags = if read_only {
        OpenFlags::SQLITE_OPEN_READ_ONLY
    } else {
        OpenFlags::SQLITE_OPEN_READ_WRITE
    };
    let db = Connection::open_with_flags(path, flags).map_err(err)?;
    db.busy_timeout(Duration::from_secs(10)).map_err(err)?;
    db.execute_batch("PRAGMA trusted_schema=OFF;")
        .map_err(err)?;
    Ok(db)
}

impl Project {
    pub fn db(&self) -> Res<Store> {
        let path = resolve(&self.root, DB)?;
        let db = connect(&path, false)?;
        if identity(&db)? != self.id {
            return Err("当前项目数据库标识已改变，请重新打开项目".into());
        }
        Ok(Store(db))
    }
}
