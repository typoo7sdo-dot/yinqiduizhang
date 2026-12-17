//! Import 0.1.0's single batch as a new, standalone Lite project.
//! Preview has no side effects. Never change a source or import into an
//! existing project. The new directory only appears after all checks pass.
use super::{
    date,
    project::{month_dirs, OLD_DB as DATABASE},
    Book, LiteProject,
};
use crate::{
    engine::{err, Res},
    intake::archive::digest,
    project::{component, relative, resolve, subdir},
};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, File},
    path::{Path, PathBuf},
};

#[cfg(test)]
mod tests;

const INPUT: &str = "01_对账单原件";
const OUTPUT: &str = "02_导出结果";
const ARCHIVE: &str = "旧版资料归档";

#[derive(Serialize)]
pub(crate) struct Source {
    pub source: String,
    pub file: String,
    pub month: String,
    pub rows: usize,
}

#[derive(Serialize)]
pub(crate) struct Preview {
    pub token: String,
    pub files: Vec<Source>,
    pub accounts: usize,
    pub rules: usize,
    pub exports: usize,
    pub extra: usize,
}

struct Batch {
    preview: Preview,
    book: Book,
    history: BTreeMap<String, String>,
}

fn original(hash: &str, name: &str) -> Res<String> {
    if hash.len() != 64 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("旧版原件指纹无效，请核实旧版数据库".into());
    }
    component(name)?;
    Ok(format!("{INPUT}/{}/{name}", &hash[..20]))
}

/// Include orphaned files from cleared batches and all previous exports in the
/// snapshot. A preview token covers bytes as well as paths and the JSON row.
fn read(old: &Path) -> Res<Batch> {
    let path = resolve(old, DATABASE)?;
    for suffix in ["-wal", "-shm", "-journal"] {
        resolve(old, &format!("{DATABASE}{suffix}"))?;
    }
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| format!("无法读取轻量版 0.1.0 数据库，请关闭旧版后重试。{e}"))?;
    db.execute_batch("PRAGMA trusted_schema=OFF; BEGIN;")
        .map_err(err)?;
    let (rev, data): (i64, String) = db
        .query_row("SELECT rev,data FROM lite_book WHERE id=1", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .map_err(|e| format!("无法读取旧版批次，请核实旧版资料。{e}"))?;
    let book: Book =
        serde_json::from_str(&data).map_err(|e| format!("旧版批次格式有误，无法迁移。{e}"))?;
    let mut token = blake3::Hasher::new();
    token
        .update(&rev.to_le_bytes())
        .update(blake3::hash(data.as_bytes()).as_bytes());
    let mut inventory = BTreeMap::new();
    let mut exports = 0;
    for folder in [INPUT, OUTPUT] {
        let dir = resolve(old, folder)?;
        if !dir.try_exists().map_err(err)? {
            continue;
        }
        if !dir.is_dir() {
            return Err(format!("旧版资料目录异常，请核实 {folder}"));
        }
        for item in walkdir::WalkDir::new(dir)
            .min_depth(1)
            .follow_links(false)
            .into_iter()
            // Office owner files are transient locks, often unreadable even
            // while their corresponding workbook can be read normally.
            .filter_entry(|e| !e.file_name().to_string_lossy().starts_with("~$"))
        {
            let entry = item.map_err(|e| format!("无法读取旧版资料。{e}"))?;
            let path = relative(old, entry.path())?;
            if entry.file_type().is_dir() {
                continue;
            }
            inventory.insert(path, digest(entry.path())?);
            if folder == OUTPUT {
                exports += 1;
            }
        }
    }
    for (path, hash) in &inventory {
        token
            .update(path.as_bytes())
            .update(&[0])
            .update(hash.as_bytes());
    }

    // A source is indivisible. If the effective dates (review overrides raw)
    // span months or are unknown, require an explicit choice for that source.
    let mut groups: BTreeMap<String, Source> = BTreeMap::new();
    let mut ids = HashSet::new();
    for entry in &book.entries {
        let raw = &entry.raw;
        let row = entry.review.as_ref().unwrap_or(raw);
        if raw.id.is_empty()
            || !ids.insert(&raw.id)
            || raw.id != row.id
            || raw.source != row.source
            || raw.file != row.file
        {
            return Err("旧版复核记录和原件关联异常，请核实旧版资料".into());
        }
        let source = groups.entry(raw.source.clone()).or_insert_with(|| Source {
            source: raw.source.clone(),
            file: raw.file.clone(),
            month: String::new(),
            rows: 0,
        });
        if source.file != raw.file {
            return Err("旧版同一原件对应多个文件名，请核实资料".into());
        }
        let month = date(&row.date)
            .map(|s| s[..7].to_owned())
            .unwrap_or_default();
        if source.rows == 0 {
            source.month = month;
        } else if source.month != month {
            source.month.clear();
        }
        source.rows += 1;
    }
    let mut files: Vec<_> = groups.into_values().collect();
    for f in &files {
        let key = original(&f.source, &f.file)?;
        let hash = inventory
            .remove(&key)
            .ok_or_else(|| format!("缺少旧版原件 {}，请先恢复原件后重试", f.file))?;
        if hash != f.source {
            return Err(format!(
                "旧版原件 {} 指纹不一致，请恢复正确版本后重试",
                f.file
            ));
        }
    }
    files.sort_by(|a, b| (&a.month, &a.file).cmp(&(&b.month, &b.file)));
    Ok(Batch {
        preview: Preview {
            token: token.finalize().to_hex().to_string(),
            accounts: book.accounts.len(),
            rules: book.rules.len(),
            files,
            exports,
            extra: inventory.len() - exports,
        },
        history: inventory,
        book,
    })
}

pub(crate) fn preview(old: &Path) -> Res<Preview> {
    Ok(read(old)?.preview)
}

fn copy_checked(old: &Path, key: &str, dest: &Path, expected: &str) -> Res<()> {
    let mut source = File::open(resolve(old, key)?).map_err(err)?;
    let mut target = File::create_new(dest).map_err(err)?;
    std::io::copy(&mut source, &mut target)
        .and_then(|_| target.sync_all())
        .map_err(|e| format!("复制旧版资料失败，请检查磁盘空间。{e}"))?;
    drop(target);
    if digest(dest)? != expected {
        return Err("旧文件在复制期间发生变化，请关闭旧版程序并重新预览".into());
    }
    Ok(())
}

fn destination(dir: &Path, file: &str) -> Res<PathBuf> {
    let path = resolve(dir, file)?;
    if !path.try_exists().map_err(err)? {
        return Ok(path);
    }
    let (stem, ext) = file.rsplit_once('.').ok_or("旧版原件扩展名缺失")?;
    for i in 2.. {
        let path = resolve(dir, &format!("{stem}_V{i}.{ext}"))?;
        if !path.try_exists().map_err(err)? {
            return Ok(path);
        }
    }
    unreachable!()
}

fn populate(
    project: &LiteProject,
    old: &Path,
    batch: Batch,
    months: &HashMap<String, String>,
) -> Res<()> {
    let mut paths = HashMap::new();
    for source in &batch.preview.files {
        let (dir, _) = month_dirs(&project.root, &months[&source.source])?;
        let path = destination(&dir, &source.file)?;
        let key = original(&source.source, &source.file)?;
        copy_checked(old, &key, &path, &source.source)?;
        paths.insert(source.source.clone(), relative(&project.root, &path)?);
    }
    let archive = subdir(&project.root, ARCHIVE)?;
    for (key, hash) in batch.history {
        let (parents, file) = key.rsplit_once('/').ok_or("旧版文件路径无效")?;
        let mut dir = archive.clone();
        for folder in parents.split('/') {
            dir = subdir(&dir, folder)?;
        }
        copy_checked(old, &key, &resolve(&dir, file)?, &hash)?;
    }
    project.seed(batch.book, months, &paths)
}

pub(crate) fn migrate(
    old: &Path,
    parent: &Path,
    name: &str,
    token: &str,
    mut months: HashMap<String, String>,
) -> Res<LiteProject> {
    component(name)?;
    let dest = resolve(parent, name)?;
    if dest.try_exists().map_err(err)? {
        return Err("目标目录已存在，请为新项目另取名称".into());
    }
    if fs::canonicalize(parent)
        .map_err(err)?
        .starts_with(fs::canonicalize(old).map_err(err)?)
    {
        return Err("请选择旧版工作目录以外的位置保存新项目".into());
    }
    let batch = read(old)?;
    if token != batch.preview.token {
        return Err("旧版资料已更新，请重新预览后再迁移".into());
    }
    for f in &batch.preview.files {
        let month = months
            .entry(f.source.clone())
            .or_insert_with(|| f.month.clone());
        crate::month_end(month).map_err(|_| format!("请为 {} 选择有效的归档月份", f.file))?;
    }
    if months.len() != batch.preview.files.len() {
        return Err("归档清单与旧版原件不符，请重新预览".into());
    }

    // Stage under the same parent volume, preserving the requested manifest
    // name. Do not publish until the entire project has been seeded.
    let staging = resolve(
        parent,
        &format!(
            ".lite-migrate-{}-{}",
            std::process::id(),
            chrono::Utc::now()
                .timestamp_nanos_opt()
                .ok_or("系统时钟异常")?
        ),
    )?;
    fs::create_dir(&staging).map_err(err)?;
    let result = (|| {
        let p = LiteProject::create(&staging, name)?;
        populate(&p, old, batch, &months)?;
        drop(p);
        if preview(old)?.token != token {
            return Err("迁移过程中旧版资料发生了变化，请关闭旧版程序并重新预览".into());
        }
        let from = resolve(&staging, name)?;
        #[cfg(windows)]
        crate::project::publish(&from, &dest).map_err(err)?;
        #[cfg(not(windows))]
        {
            if dest.try_exists().map_err(err)? {
                return Err("目标目录已存在".into());
            }
            fs::rename(&from, &dest).map_err(err)?;
        }
        Ok::<(), String>(())
    })();
    // Only this invocation's private, exclusively created temporary parent.
    if relative(parent, &staging).is_ok() {
        let _ = fs::remove_dir_all(&staging);
    }
    result?;
    LiteProject::open(&dest)
        .map_err(|e| format!("迁移已完成，请重新打开项目 {}。{e}", dest.display()))
}
