//! Project-local monthly intake. External paths exist only in the native
//! preview and the selected source handles. Persist only archive-relative paths.
use crate::{
    engine::{append, err, Res},
    monthly,
    project::{self, Project, BANK, FORM, REGISTER},
    scope, tracking, Doc, Task,
};
use rusqlite::{Transaction, TransactionBehavior};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

pub(crate) mod archive;
mod scan;
pub use scan::preview;

#[cfg(test)]
mod tests;

/// Serializing the lookup and creation also protects against two UI windows
/// opening a new month at once. An empty period is a valid project task.
pub fn month(p: &Project, month: &str) -> Res<Task> {
    let store = p.db()?;
    project::month_dir(&p.root, month)?;
    let tx = Transaction::new_unchecked(&store.0, TransactionBehavior::Immediate).map_err(err)?;
    let task = if let Some(existing) = store.latest_period(month)? {
        existing
    } else {
        let occupied: bool = store
            .0
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM tasks WHERE id=?)",
                [month],
                |r| r.get(0),
            )
            .map_err(err)?;
        if occupied {
            return Err("月份标识与已有记录不一致，请核实项目副本".into());
        }
        let mut t = Task {
            id: month.into(),
            month: month.into(),
            ..Default::default()
        };
        scope::seed(&store, &mut t)?;
        tracking::seed(&store, &mut t)?;
        monthly::seed(&store, &mut t)?;
        store.save(&mut t)?;
        store.log(&t.id, "新建月份", month)?;
        t
    };
    tx.commit().map_err(err)?;
    Ok(task)
}

fn category(kind: &str) -> Res<&'static str> {
    match kind {
        "bank" => Ok(BANK),
        "form" => Ok(FORM),
        _ => Err("请指定对账单或余额调节表".into()),
    }
}

pub fn commit(
    p: &Project,
    id: &str,
    updated: &str,
    staged: &[Doc],
    choices: Vec<Doc>,
    reopen: bool,
) -> Res<Task> {
    let store = p.db()?;
    let tx = Transaction::new_unchecked(&store.0, TransactionBehavior::Immediate).map_err(err)?;
    let mut task = store.load_current(id, updated)?;
    let mut hashes: HashSet<_> = task
        .docs
        .iter()
        .filter(|d| d.selected)
        .map(|d| d.hash.clone())
        .collect();
    if choices.len() == staged.len()
        && !choices.iter().any(|d| d.selected)
        && staged
            .iter()
            .all(|d| !d.selected && hashes.contains(&d.hash))
    {
        return Ok(task);
    }
    let mut accepted = append::prepare(staged, choices)?;
    if task.closing.closed && !reopen {
        return Err("本月核对已完成。补充单据前请先确认重开本月核对".into());
    }
    for d in &accepted {
        project::component(&d.company)?;
        if d.hash.is_empty() || !hashes.insert(d.hash.clone()) {
            return Err("单据已在本月导入，请重新扫描".into());
        }
    }
    let mut batch = archive::Batch::new(p, &task, None)?;
    for d in &mut accepted {
        d.path = batch.add(
            Path::new(&d.path),
            &d.hash,
            category(&d.kind)?,
            Some(&d.company),
        )?;
        crate::changes::preserve_import(p, &task.month, d)?;
    }
    if task.closing.closed {
        task.closing.closed = false;
        task.closing.reopened = "补充原件后重开本月核对".into();
        store.log(id, "重开月结", &task.closing.reopened)?;
    }
    store.log(
        id,
        if task.docs.is_empty() {
            "归档单据"
        } else {
            "补充单据"
        },
        &accepted,
    )?;
    task.docs.extend(accepted);
    store.save(&mut task)?;
    tx.commit().map_err(err)?;
    batch.accept();
    Ok(task)
}

#[must_use = "accept after committing the account register transaction"]
pub(crate) struct RegisterCopy(archive::Batch);

impl RegisterCopy {
    pub fn accept(self) {
        self.0.accept();
    }
}

/// Called by the checked register-import command after worksheet validation.
/// Retaining the guard lets a failed database write undo only a new copy.
pub(crate) fn register_pending(
    p: &Project,
    t: &Task,
    path: &Path,
    hash: &str,
) -> Res<(String, RegisterCopy)> {
    if !archive::extension(path).eq_ignore_ascii_case("xlsx") {
        return Err("账户台账仅支持 XLSX 文件".into());
    }
    let mut batch = archive::Batch::new(p, t, None)?;
    let relative = batch.add(path, hash, REGISTER, None)?;
    Ok((relative, RegisterCopy(batch)))
}

#[cfg(test)]
pub fn register(p: &Project, t: &Task, path: &Path, hash: &str) -> Res<String> {
    let (relative, batch) = register_pending(p, t, path, hash)?;
    batch.accept();
    Ok(relative)
}

pub fn relocate(p: &Project, id: &str, updated: &str, index: usize, path: &Path) -> Res<Task> {
    let store = p.db()?;
    let tx = Transaction::new_unchecked(&store.0, TransactionBehavior::Immediate).map_err(err)?;
    let mut t = store.load_current(id, updated)?;
    let doc = t
        .docs
        .get(index)
        .filter(|d| d.selected)
        .ok_or("未找到有效原件")?;
    if !archive::extension(path).eq_ignore_ascii_case(archive::extension(Path::new(&doc.path))) {
        return Err("原件文件类型不一致".into());
    }
    let mut batch = archive::Batch::new(p, &t, Some(index))?;
    let relative = batch.add(path, &doc.hash, category(&doc.kind)?, Some(&doc.company))?;
    store.log(id, "重新关联", (&doc.path, &relative, &doc.hash))?;
    t.docs[index].path = relative;
    crate::changes::preserve_import(p, &t.month, &t.docs[index])?;
    store.save(&mut t)?;
    tx.commit().map_err(err)?;
    batch.accept();
    Ok(t)
}
