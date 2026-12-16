use super::*;
use rusqlite::backup::{Backup, StepResult};
use std::io::Read;

fn copy_db(src: &Connection, dst: &mut Connection) -> Res<()> {
    // SQLite's destination transaction is rolled back on an incomplete step.
    // Do not loop indefinitely on a busy connection.
    let transfer = Backup::new(src, dst).map_err(err)?;
    match transfer.step(-1).map_err(err)? {
        StepResult::Done => Ok(()),
        _ => Err("数据库正忙，请等待操作完成后重试".into()),
    }
}

fn snapshot(src: &Connection, path: &Path, id: &str, standalone: bool) -> Res<()> {
    drop(File::create_new(path).map_err(err)?);
    let mut dst =
        Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(err)?;
    copy_db(src, &mut dst)?;
    // A backup is a standalone file that can be copied even with WAL enabled
    // on the live database. A migrated project keeps WAL enabled.
    dst.execute_batch(if standalone {
        "PRAGMA journal_mode=DELETE;"
    } else {
        "PRAGMA journal_mode=WAL;"
    })
    .map_err(err)?;
    verify(&dst, id)?;
    dst.close().map_err(|(_, e)| err(e))?;
    verify(&connect(path, true)?, id)
}

fn digest(path: &Path) -> Res<blake3::Hash> {
    let mut hash = blake3::Hasher::new();
    hash.update_reader(File::open(path).map_err(err)?)
        .map_err(err)?;
    Ok(hash.finalize())
}

fn copy_file(from: &Path, to: &Path) -> Res<()> {
    let mut input = File::open(from).map_err(err)?;
    let mut output = File::create_new(to).map_err(err)?;
    let mut hash = blake3::Hasher::new();
    let mut buffer = vec![0u8; 128 * 1024];
    loop {
        let n = input.read(&mut buffer).map_err(err)?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
        output.write_all(&buffer[..n]).map_err(err)?;
    }
    output.sync_all().map_err(err)?;
    drop(output);
    if hash.finalize() != digest(to)? {
        return Err(format!("文件复制校验失败（{}）", to.display()));
    }
    Ok(())
}

fn check_originals(root: &Path, db: &Connection) -> Res<()> {
    #[derive(Deserialize)]
    struct Sources {
        docs: Vec<crate::Doc>,
    }
    let mut stmt = db.prepare("SELECT data FROM tasks").map_err(err)?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(err)?;
    for row in rows {
        let sources: Sources = serde_json::from_str(&row.map_err(err)?).map_err(err)?;
        for d in sources.docs.into_iter().filter(|d| d.selected) {
            let path = resolve(root, &d.path)?;
            if !inspect(&path)?.is_some_and(|m| m.is_file())
                || digest(&path)?.to_hex().as_str() != d.hash
            {
                return Err(format!(
                    "原件缺失或指纹与记录不同，请先处理变更或重新关联（{}）",
                    d.path
                ));
            }
        }
    }
    Ok(())
}

impl Project {
    pub fn backup(&self) -> Res<PathBuf> {
        let src = self.db()?;
        verify(&src.0, &self.id)?;
        let dir = ensure_dir(&self.root, BACKUPS)?;
        let name = format!(
            "对账备份_{}.db",
            chrono::Local::now().format("%Y%m%d_%H%M%S_%6f")
        );
        let path = resolve(&dir, &name)?;
        if inspect(&path)?.is_some() {
            return Err("同名备份已存在，请重试".into());
        }
        let staging = resolve(&dir, &format!("{name}.partial"))?;
        snapshot(&src.0, &staging, &self.id, true)?;
        publish(&staging, &path).map_err(err)?;
        Ok(path)
    }

    pub fn restore(&self, path: &Path) -> Res<()> {
        let dir = resolve(&self.root, BACKUPS)?;
        if path.parent() != Some(&dir)
            || !path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("db"))
        {
            return Err("请选择当前项目「项目备份」目录中的 .db 文件".into());
        }
        relative(&dir, path)?;
        let src = connect(path, true)?;
        // Keep a single read snapshot from integrity checks through replacement.
        src.execute_batch("BEGIN;").map_err(err)?;
        verify(&src, &self.id)?;
        let mut live = self.db()?;
        let previous = self.backup()?;
        copy_db(&src, &mut live.0)
            .and_then(|_| verify(&live.0, &self.id))
            .map_err(|e| format!("恢复未完成，恢复前的备份保存在 {}。{e}", previous.display()))
    }

    pub fn migrate(&self, parent: &Path) -> Res<PathBuf> {
        outside_existing_project(parent)?;
        if read_manifest(&self.root)?.id != self.id {
            return Err("项目说明与当前数据库不匹配".into());
        }
        let src = self.db()?;
        src.0.execute_batch("BEGIN;").map_err(err)?;
        verify(&src.0, &self.id)?;
        check_originals(&self.root, &src.0)?;
        // Reserve an unused destination; never merge into an existing tree.
        // Publish project.json only after the database and all files pass checks.
        let (dest, _guard) = new_root(parent, &self.name)?;
        let copy = || -> Res<()> {
            let entries = walkdir::WalkDir::new(&self.root)
                .follow_links(false)
                .into_iter()
                .filter_entry(|e| !(e.depth() == 1 && e.file_name().eq_ignore_ascii_case(META)));
            for entry in entries {
                let entry = entry.map_err(err)?;
                if entry.depth() == 0 {
                    continue;
                }
                let from = entry.path();
                component(entry.file_name().to_str().ok_or("项目文件名编码无效")?)?;
                if entry.file_name().eq_ignore_ascii_case(META) {
                    return Err("项目内存在嵌套的其他项目，无法迁移".into());
                }
                let name = relative(&self.root, from)?;
                let to = resolve(&dest, &name)?;
                if entry.file_type().is_dir() {
                    if name != BACKUPS {
                        fs::create_dir(&to).map_err(err)?;
                    }
                } else {
                    copy_file(from, &to)?;
                }
            }
            let db_path = resolve(&dest, DB)?;
            snapshot(&src.0, &db_path, &self.id, false)?;
            let target = connect(&db_path, true)?;
            check_originals(&dest, &target)?;
            write_manifest(&dest, &self.id, &self.name)
        };
        copy().map_err(|e| {
            format!(
                "迁移中断，原项目未改变。{} 是未完成的副本。{e}",
                dest.display()
            )
        })?;
        Ok(dest)
    }
}
