//! Source revisions are append-only. Archived rows live outside the task's
//! working set; the slot number is never reassigned to a different file.
use crate::{
    engine::{self, err, Pages, Res},
    intake::archive,
    norm,
    project::{self, Project},
    projects,
    storage::{now, Store},
    withdraw, Doc, Record, Task,
};
use rusqlite::TransactionBehavior;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};
mod disk;
#[cfg(not(feature = "desktop"))]
mod repair;
#[cfg(not(feature = "desktop"))]
pub use repair::restore_original;
mod commit;
pub use commit::commit;
pub use disk::recover;
#[cfg(test)]
mod tests;

fn nonce() -> String {
    format!(
        "{:016x}{:08x}{:08x}",
        chrono::Utc::now().timestamp_micros(),
        std::process::id(),
        {
            static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        }
    )
}
fn file_name(p: &Path) -> Res<&str> {
    p.file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "原件文件名无效".to_owned())
}
#[derive(Serialize)]
pub struct Status {
    pub index: usize,
    pub state: &'static str,
    pub message: String,
}
pub fn status(p: &Project, t: &Task) -> Vec<Status> {
    t.docs
        .iter()
        .enumerate()
        .filter(|(_, d)| d.selected)
        .filter_map(|(index, d)| {
            let (state, text) = match disk::active_path(p, t, d) {
                Ok(path) if path.try_exists().is_ok_and(|v| !v) => ("missing", "文件已移走或丢失"),
                Ok(path) => match archive::digest(&path) {
                    Ok(h) if h == d.hash => return None,
                    Ok(_) => ("changed", "文件内容发生变化"),
                    Err(_) => ("unreadable", "文件被占用或无法读取"),
                },
                Err(_) => ("unreadable", "原件路径无效或不可访问"),
            };
            Some(Status {
                index,
                state,
                message: text.into(),
            })
        })
        .collect()
}
/// Snapshot verified originals on opening a legacy month and on intake.
pub fn preserve(p: &Project, t: &Task) -> Vec<String> {
    let mut warnings = Vec::new();
    for d in t.docs.iter().filter(|d| d.selected) {
        if disk::existing(p, &t.month, d).is_some() {
            continue;
        }
        if let Ok(src) = disk::active_path(p, t, d) {
            if disk::verify(&src, &d.hash).is_ok() {
                if let Err(e) = disk::retain(p, &t.month, d, &src) {
                    warnings.push(format!("{} · 无法留存副本，{e}", d.path));
                }
            }
        }
    }
    warnings
}
pub fn preserve_import(p: &Project, month: &str, d: &Doc) -> Res<()> {
    let src = projects::source(p, d)?;
    disk::retain(p, month, d, Path::new(&src.path)).map(|_| ())
}

#[derive(Serialize, Deserialize)]
struct Archived {
    index: usize,
    doc: Doc,
    path: Option<String>,
    action: String,
    at: String,
    rows: Vec<Record>,
    drafts: Vec<(String, String, String)>,
}
#[derive(Serialize)]
pub struct Version {
    index: usize,
    active: Option<usize>,
    doc: Doc,
    action: String,
    at: String,
    available: bool,
    rows: Vec<Record>,
    drafts: usize,
}
fn versions(store: &Store, t: &Task) -> Res<Vec<Archived>> {
    let mut stmt = store
        .0
        .prepare("SELECT payload FROM logs WHERE task=?1 AND action='原件版本' ORDER BY rowid DESC")
        .map_err(err)?;
    let mut out = vec![];
    let mut rows = stmt.query([&t.id]).map_err(err)?;
    while let Some(row) = rows.next().map_err(err)? {
        let a: Archived =
            serde_json::from_str(&row.get::<_, String>(0).map_err(err)?).map_err(err)?;
        if t.docs
            .get(a.index)
            .is_some_and(|d| !d.selected && d.hash == a.doc.hash)
        {
            out.push(a);
        }
    }
    Ok(out)
}
fn lineage(t: &Task, mut i: usize) -> usize {
    while let Some(k) = t.docs.get(i).and_then(|d| d.previous).filter(|k| *k < i) {
        i = k;
    }
    i
}
fn live(t: &Task, index: usize) -> Option<usize> {
    let root = lineage(t, index);
    t.docs
        .iter()
        .enumerate()
        .position(|(i, d)| d.selected && lineage(t, i) == root)
}
fn archived_path(p: &Project, t: &Task, a: &Archived) -> Option<PathBuf> {
    if let Some(relative) = &a.path {
        let (y, m) = t.month.split_once('-')?;
        if [project::VERSIONS, project::REMOVED]
            .iter()
            .any(|area| relative.starts_with(&format!("{y}年/{m}月/{area}/")))
        {
            if let Ok(path) = project::resolve(&p.root, relative) {
                if disk::verify(&path, &a.doc.hash).is_ok() {
                    return Some(path);
                }
            }
        }
    }
    disk::existing(p, &t.month, &a.doc)
}
pub fn history(p: &Project, t: &Task) -> Res<Vec<Version>> {
    Ok(versions(&p.db()?, t)?
        .into_iter()
        .map(|a| {
            let available = archived_path(p, t, &a).is_some();
            Version {
                index: a.index,
                active: live(t, a.index),
                doc: a.doc,
                at: a.at,
                action: a.action,
                available,
                rows: a.rows,
                drafts: a.drafts.len(),
            }
        })
        .collect())
}
pub fn saved_path(p: &Project, t: &Task, index: usize) -> Res<Option<PathBuf>> {
    let d = t.docs.get(index).ok_or("未找到该版本")?;
    if d.selected {
        return Ok(disk::existing(p, &t.month, d));
    }
    let a = versions(&p.db()?, t)?
        .into_iter()
        .find(|v| v.index == index)
        .ok_or("该来源没有历史归档")?;
    Ok(archived_path(p, t, &a))
}
pub fn open_path(p: &Project, t: &Task, index: usize) -> Res<PathBuf> {
    let d = t.docs.get(index).ok_or("未找到原件")?;
    let path = if d.selected {
        disk::active_path(p, t, d)?
    } else {
        saved_path(p, t, index)?.ok_or("原件未留存或无法核实，请选择同指纹副本恢复")?
    };
    if !matches!(
        archive::extension(&path).to_ascii_lowercase().as_str(),
        "pdf" | "xlsx"
    ) {
        return Err("仅支持打开 PDF、XLSX 原件".into());
    }
    disk::verify(&path, &d.hash).map_err(|_| "文件内容已变更或无法读取，请先核实原件")?;
    Ok(path)
}

#[derive(Serialize)]
pub struct Preview {
    pub token: String,
    action: String,
    company: String,
    kind: String,
    name: String,
    pages: usize,
    rows: Vec<Record>,
    accounts: usize,
    affected: usize,
    old_rows: usize,
    manual: usize,
    pairs: usize,
    tracking: usize,
    drafts: usize,
    pub merge: Vec<usize>,
    warnings: Vec<String>,
}
pub struct Prepared {
    pub preview: Preview,
    id: String,
    updated: String,
    index: usize,
    active: Option<usize>,
    new: Option<Doc>,
    pages: Option<Pages>,
    observed: Vec<(usize, Option<String>)>,
    draft_guard: String,
}
fn current_hash(p: &Project, t: &Task, index: usize) -> Res<Option<String>> {
    let path = disk::active_path(p, t, &t.docs[index])?;
    if !path.try_exists().map_err(err)? {
        return Ok(None);
    }
    archive::digest(&path).map(Some)
}
fn drafts(s: &Store, t: &Task, index: usize) -> Res<Vec<(String, String, String)>> {
    let mut stmt =
        s.0.prepare("SELECT record,original,data FROM drafts WHERE task=? ORDER BY record")
            .map_err(err)?;
    let mut rows = stmt.query([&t.id]).map_err(err)?;
    let mut out = Vec::new();
    while let Some(row) = rows.next().map_err(err)? {
        let id: String = row.get(0).map_err(err)?;
        if t.rows.iter().any(|r| r.source == index && r.id == id) {
            out.push((id, row.get(1).map_err(err)?, row.get(2).map_err(err)?));
        }
    }
    Ok(out)
}
fn guard(s: &Store, t: &Task) -> Res<String> {
    let mut hash = blake3::Hasher::new();
    for sql in [
        "SELECT data FROM config ORDER BY id",
        "SELECT record||original||data FROM drafts WHERE task=?1 ORDER BY record",
    ] {
        let mut stmt = s.0.prepare(sql).map_err(err)?;
        let mut rows = if sql.contains("?1") {
            stmt.query([&t.id])
        } else {
            stmt.query([])
        }
        .map_err(err)?;
        while let Some(r) = rows.next().map_err(err)? {
            hash.update(r.get::<_, String>(0).map_err(err)?.as_bytes());
        }
    }
    Ok(hash.finalize().to_hex().to_string())
}
fn count(rows: &[Record]) -> usize {
    rows.iter()
        .filter(|r| !r.account.is_empty())
        .map(|r| (norm(&r.bank), norm(&r.account), norm(&r.currency)))
        .collect::<HashSet<_>>()
        .len()
}
pub fn check_type(path: &Path) -> Res<()> {
    use std::io::Read;
    let mut head = [0u8; 1024];
    let n = fs::File::open(path)
        .map_err(err)?
        .read(&mut head)
        .map_err(err)?;
    let head = &head[..n];
    if head.windows(9).any(|w| w == b"E-SafeNet") {
        return Err("文件受 E-SafeNet 保护，当前程序无法读取。请取得有权使用的可读 PDF 或 Excel，旧记录已保留".into());
    }
    match archive::extension(path).to_ascii_lowercase().as_str() {
        "pdf" if head.windows(5).any(|w| w == b"%PDF-") => Ok(()),
        "xlsx" if head.starts_with(b"PK") => Ok(()),
        _ => Err("原件加密、损坏或格式不符，请选择可正常读取的 PDF 或 XLSX，旧记录已保留".into()),
    }
}

pub fn prepare(
    p: &Project,
    t: &Task,
    index: usize,
    action: &str,
    choice: Option<PathBuf>,
    extract: impl FnOnce(&Doc) -> Res<Pages>,
) -> Res<Prepared> {
    let s = p.db()?;
    s.require_current(&t.id, &t.updated)?;
    let d = t.docs.get(index).ok_or("未找到文件")?;
    let restoring = action == "restore";
    if restoring == d.selected
        || !matches!(
            action,
            "keep" | "current" | "replace" | "remove" | "restore" | "accept" | "rescan"
        )
    {
        return Err("请选择有效的文件操作".into());
    }
    let active = live(t, index);
    if !restoring && active != Some(index) {
        return Err("原件已变更，请刷新".into());
    }
    let mut observed = vec![];
    let actual = if let Some(i) = active {
        let h = current_hash(p, t, i)?;
        observed.push((i, h.clone()));
        h
    } else {
        None
    };
    let mut warnings = vec![];
    let mut new = None;
    let mut pages = None;
    let mut rows = vec![];
    let mut name = file_name(Path::new(&d.path))?.to_owned();
    let mut page_count = d.count;
    let keep = action == "keep";
    let accept = action == "accept";
    let rescan = action == "rescan";
    if rescan && actual.as_ref() != Some(&d.hash) {
        return Err("文件已变更，重新识别不会替换原件。请在文件清单处理变更".into());
    }
    if accept && (!d.pending_replace || actual.as_ref() != Some(&d.hash)) {
        return Err("请先核实待换新原件".into());
    }
    if !matches!(action, "remove" | "accept") {
        let source = match action {
            "current" | "rescan" => disk::active_path(p, t, d)?,
            "keep" | "restore" => saved_path(p, t, index)?
                .or(choice)
                .ok_or("请选择与原记录内容一致的原件")?,
            _ => choice.ok_or("请选择新版原件")?,
        };
        if !source.is_absolute() {
            return Err("文件路径无效".into());
        }
        project::relative(source.parent().ok_or("文件路径无效")?, &source)?;
        let hash = archive::digest(&source)?;
        if (keep || restoring)
            && (hash != d.hash
                || !archive::extension(&source)
                    .eq_ignore_ascii_case(archive::extension(Path::new(&d.path))))
        {
            return Err("所选文件与历史指纹不一致，请选原件副本或改用「替换文件」".into());
        }
        if !keep && !rescan && active.is_some_and(|i| t.docs[i].hash == hash) {
            return Err("与当前登记的原件内容一致，请使用重新关联或重新识别".into());
        }
        if !keep && !restoring {
            name = file_name(&source)?.to_owned();
        }
        let mut doc = Doc {
            path: source.to_str().ok_or("原件路径无效")?.into(),
            hash,
            company: d.company.clone(),
            kind: d.kind.clone(),
            selected: true,
            previous: Some(active.unwrap_or(index)),
            ..Default::default()
        };
        check_type(&source)?;
        doc.pending_replace = rescan && d.pending_replace;
        if !keep {
            let parsed = extract(&doc).map_err(|e| format!("无法识别新版，已保留旧记录。{e}"))?;
            if parsed.texts.is_empty() || parsed.texts.iter().all(|v| v.trim().is_empty()) {
                return Err("该文件没有可读取的页面或单元格，已保留旧记录".into());
            }
            warnings.extend(
                parsed
                    .warnings
                    .iter()
                    .map(|(page, w)| format!("第 {page} 页，{w}")),
            );
            page_count = parsed.texts.len();
            pages = Some(parsed);
        } else {
            doc.previous = d.previous;
            warnings
                .push("保留原识别及复核记录，标记为待换新。确认继续使用或更换后才可月结".into());
        }
        disk::verify(&source, &doc.hash)?;
        new = Some(doc);
    }
    let mut merge = Vec::new();
    if !accept {
        for (i, other) in t
            .docs
            .iter()
            .enumerate()
            .filter(|(i, d)| d.selected && Some(*i) != active)
        {
            let duplicate = new.as_ref().is_some_and(|n| n.hash == other.hash);
            let misplaced = actual.as_ref() == Some(&other.hash)
                && active.is_some_and(|k| t.docs[k].hash != other.hash);
            if !duplicate && !misplaced {
                continue;
            }
            let failed = other.done
                && !other.error.is_empty()
                && other.count == 0
                && other.kind == d.kind
                && t.rows.iter().filter(|r| r.source == i).all(|r| {
                    !r.ready()
                        && !r.id.starts_with("manual:")
                        && r.account.is_empty()
                        && r.amounts.iter().all(String::is_empty)
                });
            if failed {
                let h = current_hash(p, t, i)?;
                if h.is_none() || h.as_ref() == Some(&other.hash) {
                    merge.push(i);
                    observed.push((i, h));
                    continue;
                }
            }
            if duplicate {
                return Err(format!(
                    "本月已有相同内容的有效原件（{}），请先核实，未重复导入",
                    other.path
                ));
            }
        }
    }
    if !merge.is_empty() {
        warnings.push("发现同内容的失效导入记录，合并后仅保留历史，不再参与对账".into())
    }
    if let Some(i) = active {
        let old = &t.docs[i];
        if !keep
            && !accept
            && actual.as_ref() != Some(&old.hash)
            && disk::existing(p, &t.month, old).is_none()
        {
            warnings.push(
                "旧文件已被覆盖或移走，能保留识别和复核记录。将来恢复还需要提供同指纹的旧原件"
                    .into(),
            );
        }
        if !accept
            && actual.as_ref().is_some_and(|h| h != &old.hash)
            && new
                .as_ref()
                .is_none_or(|d| Some(&d.hash) != actual.as_ref())
        {
            warnings.push("原位置已换成其他内容，会一并归档，不覆盖该文件".into())
        }
    }
    let mut indices = merge.clone();
    if !keep && !accept {
        indices.extend(active)
    }
    if let (Some(doc), Some(pg)) = (&new, &pages) {
        rows = commit::preview_rows(&s, t, &indices, doc.clone(), &name, pg.clone())?;
        if rows.is_empty()
            || rows
                .iter()
                .all(|r| r.account.is_empty() && r.amounts.iter().all(|v| v.is_empty()))
        {
            return Err("未识别到账户或余额，请检查文件、单据类型和内容。旧记录已保留".into());
        }
        if rows.iter().any(|r| !r.ready()) {
            warnings.push("部分记录需复核，替换后请核实原件".into())
        }
    }
    let (manual, pairs, tracking) = withdraw::impact(t, &indices);
    if manual + pairs > 0
        || t.rows
            .iter()
            .any(|r| indices.contains(&r.source) && !r.conflict.is_empty())
    {
        warnings.push("若关联方的账户或冲突关系发生变化，涉及的复核草稿将一并归档".into());
    }
    let old: Vec<_> = t
        .rows
        .iter()
        .filter(|r| indices.contains(&r.source) || active == Some(r.source))
        .cloned()
        .collect();
    let affected = count(&old);
    let draft_count = indices
        .iter()
        .map(|&i| drafts(&s, t, i).map(|v| v.len()))
        .collect::<Res<Vec<_>>>()?
        .iter()
        .sum::<usize>()
        + old
            .iter()
            .filter(|r| r.state == "draft" && indices.contains(&r.source))
            .count();
    if keep || accept {
        rows = old.iter().filter(|r| r.source == index).cloned().collect();
    }
    let preview = Preview {
        token: nonce(),
        action: action.into(),
        company: d.company.clone(),
        kind: d.kind.clone(),
        name,
        pages: page_count,
        accounts: count(&rows),
        rows,
        affected,
        old_rows: old.len(),
        manual,
        pairs,
        tracking,
        drafts: draft_count,
        merge,
        warnings,
    };
    Ok(Prepared {
        preview,
        id: t.id.clone(),
        updated: t.updated.clone(),
        index,
        active,
        new,
        pages,
        observed,
        draft_guard: guard(&s, t)?,
    })
}
