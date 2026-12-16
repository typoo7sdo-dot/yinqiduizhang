//! One project per window. Every IPC request is scoped to a single open
//! session, even when two projects contain tasks with the exact same IDs.
use crate::{
    engine::{err, Res},
    project::{self, Project},
    Doc, Task,
};
use serde::Serialize;
use std::{
    fs,
    ops::Deref,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, MutexGuard,
    },
};
#[derive(Clone, Serialize)]
pub struct Info {
    pub root: String,
    pub name: String,
    pub session: String,
}
pub struct Staged<T> {
    pub id: String,
    pub version: String,
    pub value: T,
}
impl<T> Staged<T> {
    pub fn check(&self, id: &str, updated: &str) -> Res<&T> {
        if self.id != id || self.version != updated {
            return Err("本月资料已更新，请重新选择文件".into());
        }
        Ok(&self.value)
    }
}
#[derive(Default)]
pub struct Previews {
    pub change: Option<Staged<crate::changes::Prepared>>,
    pub files: Option<Staged<Vec<Doc>>>,
    pub register: Option<Staged<(PathBuf, String)>>,
}
pub struct Active {
    project: Project,
    info: Info,
    previews: Mutex<Previews>,
}
impl Deref for Active {
    type Target = Project;
    fn deref(&self) -> &Project {
        &self.project
    }
}
impl Active {
    pub fn staging(&self) -> Res<MutexGuard<'_, Previews>> {
        self.previews
            .try_lock()
            .map_err(|_| "正在处理导入，请稍后重试".into())
    }
}
#[derive(Default)]
pub struct Projects(Mutex<Option<Arc<Active>>>);
fn busy() -> String {
    "项目正在使用中，请稍后重试".into()
}
fn stale() -> String {
    "项目已切换，请在当前项目中重新操作".into()
}
impl Projects {
    pub fn info(&self) -> Res<Option<Info>> {
        Ok(self.lock()?.as_ref().map(|active| active.info.clone()))
    }
    fn lock(&self) -> Res<MutexGuard<'_, Option<Arc<Active>>>> {
        self.0.try_lock().map_err(|_| busy())
    }
    pub fn current(&self, session: &str) -> Res<Arc<Active>> {
        self.lock()?
            .as_ref()
            .filter(|p| p.info.session == session)
            .cloned()
            .ok_or_else(stale)
    }
    pub fn change(&self, session: Option<&str>, next: impl FnOnce() -> Res<Project>) -> Res<Info> {
        let mut guard = self.lock()?;
        if guard.as_ref().map(|a| a.info.session.as_str()) != session {
            return Err(stale());
        }
        if guard.as_ref().is_some_and(|a| Arc::strong_count(a) > 1) {
            return Err(busy());
        }
        let project = next()?;
        static SEQUENCE: AtomicU64 = AtomicU64::new(1);
        let info = Info {
            name: project.name.clone(),
            root: project.root.to_string_lossy().into_owned(),
            session: format!(
                "{}-{}",
                chrono::Utc::now().timestamp_micros(),
                SEQUENCE.fetch_add(1, Ordering::Relaxed)
            ),
        };
        *guard = Some(Arc::new(Active {
            project,
            info: info.clone(),
            previews: Mutex::default(),
        }));
        Ok(info)
    }
    pub fn exclusive<T>(&self, session: &str, f: impl FnOnce(&Active) -> Res<T>) -> Res<T> {
        let guard = self.lock()?;
        let active = guard
            .as_ref()
            .filter(|p| p.info.session == session)
            .ok_or_else(stale)?;
        if Arc::strong_count(active) > 1 {
            return Err(busy());
        }
        f(active)
    }
    pub fn close(&self, session: &str) -> Res<()> {
        let mut guard = self.lock()?;
        let active = guard
            .as_ref()
            .filter(|p| p.info.session == session)
            .ok_or_else(stale)?;
        if Arc::strong_count(active) > 1 {
            return Err(busy());
        }
        *guard = None;
        Ok(())
    }
}
pub fn recent(file: &Path) -> Vec<String> {
    fs::read(file)
        .ok()
        .and_then(|b| serde_json::from_slice::<Vec<String>>(&b).ok())
        .unwrap_or_default()
        .into_iter()
        .take(8)
        .collect()
}
pub fn remember(file: &Path, root: &str) -> Res<()> {
    let mut list = recent(file);
    list.retain(|v| !v.eq_ignore_ascii_case(root));
    list.insert(0, root.into());
    list.truncate(8);
    fs::create_dir_all(file.parent().ok_or("项目历史目录不可用")?).map_err(err)?;
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&tmp, serde_json::to_vec(&list).map_err(err)?).map_err(err)?;
    fs::rename(&tmp, file).map_err(err)
}

// Absolute paths are created only for a read or an isolated worker. Do not
// write the runtime path back into stored tasks or monthly audit records.
pub fn source(p: &Project, d: &Doc) -> Res<Doc> {
    let path = project::resolve(&p.root, &d.path)?;
    if !matches!(
        d.path.split('/').nth(2),
        Some(project::BANK | project::FORM)
    ) || !matches!(
        path.extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "pdf" | "xlsx"
    ) {
        return Err("原件不在项目的银行单据目录".into());
    }
    Ok(Doc {
        path: path.to_string_lossy().into_owned(),
        ..d.clone()
    })
}
pub fn source_issues(p: &Project, t: &Task) -> Vec<String> {
    t.docs
        .iter()
        .filter(|d| d.selected)
        .filter_map(|d| {
            let path = match source(p, d) {
                Ok(doc) => doc.path,
                Err(_) => return Some(format!("{} · 原件路径无效或文件丢失", d.path)),
            };
            match fs::read(&path) {
                Ok(b) if blake3::hash(&b).to_hex().as_str() == d.hash => None,
                Ok(_) => Some(format!("{} · 文件内容发生变化", d.path)),
                Err(_) => Some(format!("{} · 文件缺失或不可读", d.path)),
            }
        })
        .collect()
}
pub fn check_sources(p: &Project, t: &Task) -> Res<()> {
    let issues = source_issues(p, t);
    if let Some(first) = issues.first() {
        return Err(format!(
            "有 {} 份原件需在文件清单中处理变更、重新关联或移除。{}",
            issues.len(),
            first
        ));
    }
    Ok(())
}

pub fn accept_register(
    p: &Active,
    id: &str,
    version: &str,
    preview: &serde_json::Value,
) -> Res<Task> {
    use crate::{intake, scope, workspace};
    let mut staged = p.staging()?;
    let (path, hash) = staged
        .register
        .as_ref()
        .ok_or("请重新选择台账")?
        .check(id, version)?;
    let bytes = fs::read(path).map_err(err)?;
    if blake3::hash(&bytes).to_hex().as_str() != hash {
        return Err("台账在预览后发生变化，请重新选择".into());
    }
    let accounts = scope::read_register(&bytes)?;
    if &serde_json::to_value(&accounts).map_err(err)? != preview {
        return Err("台账预览不一致，请重新选择".into());
    }
    let store = p.db()?;
    let tx = store.0.unchecked_transaction().map_err(err)?;
    let mut t = workspace::completed(&store, id, version)?;
    let original = t.scope.clone();
    scope::apply(
        &store,
        &mut t,
        serde_json::json!({"op":"import","accounts":accounts}),
    )?;
    let (file, copy) = intake::register_pending(p, &t, path, hash)?;
    store.log(id, "导入账户台账", (&file, hash, &original, &t.scope))?;
    store.save(&mut t)?;
    tx.commit().map_err(err)?;
    copy.accept();
    staged.register = None;
    Ok(t)
}

#[cfg(test)]
mod tests;
