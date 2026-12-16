//! Verified snapshots and a short write-ahead record for same-volume renames.
//! Never move a path supplied by a file picker. Only a selected monthly input
//! or an operation's verified temporary project copy can be a move source.
use super::*;
use project::{relative, resolve, subdir, BANK, FORM, REMOVED, VERSIONS};
use std::{fs::File, io::Write};
const MARKER: &str = ".bankdesk/document-change.json";

fn folder(root: &Path, month: &str, area: &str, group: &str) -> Res<PathBuf> {
    let m = project::month_dir(root, month)?;
    subdir(&resolve(&m, area)?, group)
}
fn kind(path: &Path) -> Res<&'static str> {
    match archive::extension(path).to_ascii_lowercase().as_str() {
        "xlsx" => Ok("xlsx"),
        "pdf" => Ok("pdf"),
        _ => Err("仅支持 PDF 和 XLSX".into()),
    }
}
pub(super) fn copy_verified(src: &Path, dst: &Path, hash: &str) -> Res<()> {
    let mut input = File::open(src).map_err(err)?;
    let mut out = File::create_new(dst).map_err(err)?;
    let result = std::io::copy(&mut input, &mut out).and_then(|_| out.sync_all());
    drop(out);
    if let Err(e) = result.map_err(err).and_then(|_| verify(dst, hash)) {
        let _ = fs::remove_file(dst);
        return Err(format!("原件备份校验失败，操作未生效。{e}"));
    }
    Ok(())
}
pub(super) fn verify(path: &Path, hash: &str) -> Res<()> {
    if archive::digest(path)? != hash {
        return Err("文件已在预览后变化，请刷新并重新预览".into());
    }
    Ok(())
}
fn retained(p: &Project, month: &str, d: &Doc) -> Res<PathBuf> {
    if d.hash.len() != 64 || !d.hash.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("原件指纹无效".into());
    }
    crate::month_end(month)?;
    let (y, m) = month.split_once('-').unwrap();
    resolve(
        &p.root,
        &format!(
            "{y}年/{m}月/{VERSIONS}/原件留存/{}.{}",
            d.hash,
            kind(Path::new(&d.path))?
        ),
    )
}
pub fn existing(p: &Project, month: &str, d: &Doc) -> Option<PathBuf> {
    let f = retained(p, month, d).ok()?;
    verify(&f, &d.hash).ok()?;
    Some(f)
}
pub fn retain(p: &Project, month: &str, d: &Doc, src: &Path) -> Res<String> {
    let target = retained(p, month, d)?;
    if target.try_exists().map_err(err)? {
        verify(&target, &d.hash)?;
    } else {
        let dir = folder(&p.root, month, VERSIONS, "原件留存")?;
        let tmp = resolve(&dir, &format!("{}.part", nonce()))?;
        copy_verified(src, &tmp, &d.hash)?;
        if let Err(e) = project::publish(&tmp, &target) {
            let _ = fs::remove_file(&tmp);
            if verify(&target, &d.hash).is_err() {
                return Err(format!("无法保留原件副本，{e}"));
            }
        }
    }
    relative(&p.root, &target)
}
pub fn active_path(p: &Project, t: &Task, d: &Doc) -> Res<PathBuf> {
    let path = PathBuf::from(projects::source(p, d)?.path);
    let (y, m) = t.month.split_once('-').ok_or("月份无效")?;
    if !d.path.starts_with(&format!("{y}年/{m}月/")) {
        return Err("原件不属于当前月份".into());
    }
    Ok(path)
}

#[derive(Serialize, Deserialize)]
struct Step {
    from: String,
    to: String,
    hash: String,
}
#[derive(Serialize, Deserialize)]
pub(super) struct Plan {
    project: String,
    pub(super) txid: String,
    month: String,
    steps: Vec<Step>,
}
impl Plan {
    pub(super) fn new(p: &Project, t: &Task) -> Self {
        Self {
            project: p.id.clone(),
            month: t.month.clone(),
            txid: nonce(),
            steps: vec![],
        }
    }
    pub(super) fn archive(
        &mut self,
        p: &Project,
        d: &Doc,
        hash: &str,
        remove: bool,
    ) -> Res<String> {
        let source = resolve(&p.root, &d.path)?;
        let dir = folder(
            &p.root,
            &self.month,
            if remove { REMOVED } else { VERSIONS },
            &self.txid,
        )?;
        let target = resolve(
            &subdir(&dir, &self.steps.len().to_string())?,
            file_name(&source)?,
        )?;
        let to = relative(&p.root, &target)?;
        self.steps.push(Step {
            from: d.path.clone(),
            to: to.clone(),
            hash: hash.into(),
        });
        Ok(to)
    }
    pub(super) fn place(
        &mut self,
        p: &Project,
        t: &Task,
        d: &Doc,
        src: &Path,
        name: &str,
        exact: Option<&str>,
    ) -> Res<String> {
        let category = match d.kind.as_str() {
            "bank" => BANK,
            "form" => FORM,
            _ => return Err("单据类型错误".into()),
        };
        let m = project::month_dir(&p.root, &self.month)?;
        let dir = subdir(&resolve(&m, category)?, &d.company)?;
        let mut dest = if let Some(path) = exact {
            resolve(&p.root, path)?
        } else {
            resolve(&dir, name)?
        };
        if exact.is_some() {
            let mut parent = m.clone();
            for item in relative(&m, &dest)?
                .split('/')
                .collect::<Vec<_>>()
                .split_last()
                .ok_or("无效的原件位置")?
                .1
            {
                parent = subdir(&parent, item)?;
            }
        }
        let ext = kind(src)?;
        let stem = Path::new(name)
            .file_stem()
            .and_then(|v| v.to_str())
            .ok_or("文件名无效")?;
        for n in 2..=10002 {
            let path = relative(&p.root, &dest)?;
            let reserved = t
                .docs
                .iter()
                .any(|v| v.selected && v.path.to_lowercase() == path.to_lowercase());
            if self.steps.iter().any(|v| v.from == path)
                || (!reserved && !dest.try_exists().map_err(err)?)
            {
                let staging = folder(&p.root, &t.month, VERSIONS, &self.txid)?;
                let tmp = resolve(&staging, &format!("准备.{ext}"))?;
                copy_verified(src, &tmp, &d.hash)?;
                self.steps.push(Step {
                    from: relative(&p.root, &tmp)?,
                    to: path.clone(),
                    hash: d.hash.clone(),
                });
                return Ok(path);
            }
            if !reserved && verify(&dest, &d.hash).is_ok() {
                return Ok(path);
            }
            if exact.is_some() {
                return Err("原件位置已被占用，请重新检查".into());
            }
            dest = resolve(&dir, &format!("{stem} ({n}).{ext}"))?;
        }
        Err("同名文件过多".into())
    }
    // Markers can arrive with a migrated project. Restrict replay even if
    // their JSON was edited outside BankDesk.
    fn checked(&self, p: &Project, s: &Step) -> Res<(PathBuf, PathBuf)> {
        crate::month_end(&self.month)?;
        let (y, m) = self.month.split_once('-').unwrap();
        let prefix = format!("{y}年/{m}月/");
        let input = |v: &str| {
            [BANK, FORM]
                .iter()
                .any(|a| v.starts_with(&format!("{prefix}{a}/")))
        };
        let archived = |v: &str| {
            [VERSIONS, REMOVED]
                .iter()
                .any(|a| v.starts_with(&format!("{prefix}{a}/{}/", self.txid)))
        };
        if self.project != p.id
            || self.txid.len() != 32
            || !self.txid.bytes().all(|c| c.is_ascii_hexdigit())
            || !(input(&s.from) && archived(&s.to) || archived(&s.from) && input(&s.to))
        {
            return Err("原件恢复日志与本项目不符".into());
        }
        let a = resolve(&p.root, &s.from)?;
        let b = resolve(&p.root, &s.to)?;
        if kind(&a)? != kind(&b)? {
            return Err("原件恢复类型不符".into());
        }
        Ok((a, b))
    }
    pub(super) fn run(&self, p: &Project) -> Res<()> {
        if self.steps.is_empty() {
            return Ok(());
        }
        let dest = resolve(&p.root, MARKER)?;
        let tmp = resolve(&p.root, &format!(".bankdesk/{}.part", self.txid))?;
        let mut f = File::create_new(&tmp).map_err(err)?;
        f.write_all(&serde_json::to_vec(self).map_err(err)?)
            .and_then(|_| f.sync_all())
            .map_err(err)?;
        drop(f);
        project::publish(&tmp, &dest).map_err(err)?;
        for s in &self.steps {
            let (a, b) = self.checked(p, s)?;
            verify(&a, &s.hash)?;
            project::publish(&a, &b)
                .map_err(|e| format!("无法归档原件，请关闭占用文件后再试。{e}"))?;
            verify(&b, &s.hash)?;
        }
        Ok(())
    }
}
pub fn recover(p: &Project, store: &Store) -> Res<()> {
    let marker = resolve(&p.root, MARKER)?;
    if !marker.try_exists().map_err(err)? {
        return Ok(());
    }
    let plan: Plan = serde_json::from_slice(&fs::read(&marker).map_err(err)?).map_err(err)?;
    let committed:bool=store.0.query_row("SELECT EXISTS(SELECT 1 FROM logs WHERE action='单据变更' AND json_extract(payload,'$.txid')=?1)",[&plan.txid],|row|row.get(0)).map_err(err)?;
    if !committed {
        for step in plan.steps.iter().rev() {
            let (src, dest) = plan.checked(p, step)?;
            if src.try_exists().map_err(err)? {
                if dest.try_exists().map_err(err)? && verify(&src, &step.hash).is_err() {
                    return Err(format!(
                        "原件恢复位置已出现另一个文件，请先将该文件另存并腾出原位置。{}",
                        src.display()
                    ));
                }
                continue;
            }
            verify(&dest, &step.hash)?;
            project::publish(&dest, &src)
                .map_err(|e| format!("原件尚待恢复，请解除占用后重启。{e}"))?;
        }
    }
    fs::remove_file(marker).map_err(err)
}
