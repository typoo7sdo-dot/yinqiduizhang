//! A completed monthly task is the only input to both the workspace and its
//! two reports. Neither the screen filters nor client-side totals drive an export.
mod output;
mod review;
pub use output::export_archive;

use crate::{
    engine::{err, Res},
    export,
    matching::{self, Check},
    monthly, pairing, report, scope,
    storage::Store,
    tracking, Task,
};
use serde::Serialize;
use std::path::PathBuf;

#[derive(Serialize)]
pub struct Snapshot {
    pub checks: Vec<Check>,
    pub export: ExportInfo,
    pub scope: scope::Summary,
    pub pairs: Vec<pairing::Candidate>,
    pub manual: crate::manual::Data,
    pub tracking: tracking::Summary,
    pub gate: monthly::Gate,
}

#[derive(Default, Serialize)]
pub struct ExportInfo {
    pub bank: usize,
    pub form: usize,
    pub excluded: usize,
    pub text: usize,
}

impl ExportInfo {
    fn for_task(task: &Task) -> Self {
        let mut info = Self::default();
        for r in &task.rows {
            if r.state == "excluded" {
                info.excluded += 1;
            } else if r.ready() {
                if task.docs[r.source].kind == "bank" {
                    info.bank += 1;
                } else {
                    info.form += 1;
                }
                info.text += r.amounts.iter().filter(|v| export::needs_text(v)).count();
            }
        }
        info
    }
}

pub(crate) fn completed(store: &Store, id: &str, updated: &str) -> Res<Task> {
    let task = store.load_current(id, updated)?;
    if (!task.docs.is_empty() && !task.docs.iter().any(|d| d.selected))
        || task.docs.iter().any(|d| d.selected && !d.done)
    {
        return Err("请先完成本次任务的全部文件识别".into());
    }
    Ok(task)
}

pub fn snapshot(store: &Store, id: &str, updated: &str) -> Res<Snapshot> {
    let task = completed(store, id, updated)?;
    let mut result = current_project(store, &task)?;
    result.manual = crate::manual::view(&task, &result.checks);
    crate::memory::suggest(store, &task, &mut result.manual)?;
    result.scope.suggestions = scope::discover(store, &task, &result.pairs)?;
    Ok(result)
}

pub fn current_project(store: &Store, task: &Task) -> Res<Snapshot> {
    let mut s = project(task);
    s.gate.prior = monthly::check_prior(store, task)?;
    if let Some(notice) = &s.gate.prior {
        s.gate.issues.push(notice.message.clone());
    }
    Ok(s)
}

pub fn project(task: &Task) -> Snapshot {
    let mut checks = matching::reconcile(task);
    let pairs = pairing::candidates(task, &checks);
    let tracking = tracking::summarize(task, &checks);
    let continuity = monthly::compare_opening(task, &mut checks);
    let scope = scope::summarize(task, &mut checks);
    let gate = monthly::gate(task, &checks, &scope, &tracking, continuity);
    Snapshot {
        manual: Default::default(),
        checks,
        export: ExportInfo::for_task(task),
        scope,
        pairs,
        tracking,
        gate,
    }
}

/// Keep source indices stable across late deliveries. The unprocessed additions
/// suspend both reports until recognition finishes, including after a restart.
#[cfg(test)]
pub fn append_documents(
    store: &Store,
    id: &str,
    updated: &str,
    incoming: Vec<crate::Doc>,
) -> Res<Task> {
    let tx = store.0.unchecked_transaction().map_err(err)?;
    let mut task = completed(store, id, updated)?;
    let docs = crate::engine::append::stage(&task, incoming)?;
    if docs.is_empty()
        || docs.iter().any(|d| {
            !d.selected
                || d.done
                || d.company.trim().is_empty()
                || !matches!(d.kind.as_str(), "bank" | "form")
        })
    {
        return Err("新增原件重复或信息不完整，请重新选择".into());
    }
    store.log(id, "补充单据", &docs)?;
    task.docs.extend(docs);
    store.save(&mut task)?;
    tx.commit().map_err(err)?;
    Ok(task)
}

pub enum ExportKind {
    Balances { partial: bool },
    Checks,
}

#[cfg(test)]
pub fn export_book(
    store: &Store,
    id: &str,
    updated: &str,
    kind: ExportKind,
    pick_destination: impl FnOnce(String) -> Option<PathBuf>,
) -> Res<Option<String>> {
    publish(store, id, updated, kind, |name| {
        Ok(pick_destination(name).map(|path| {
            let label = path.to_string_lossy().into_owned();
            (path, label)
        }))
    })
}

fn publish(
    store: &Store,
    id: &str,
    updated: &str,
    kind: ExportKind,
    destination: impl FnOnce(String) -> Res<Option<(PathBuf, String)>>,
) -> Res<Option<String>> {
    let task = completed(store, id, updated)?;
    let month = task.month.replace('-', "年");
    let (name, bytes, checks) = match kind {
        ExportKind::Balances { partial } => {
            if !partial
                && task
                    .rows
                    .iter()
                    .any(|r| r.state != "excluded" && !r.ready())
            {
                return Err("请复核所有待处理记录或明确选择部分导出".into());
            }
            let suffix = if partial { "_部分导出" } else { "" };
            (
                format!("银企对账数据_{month}月{suffix}.xlsx"),
                export::workbook(&task)?,
                None,
            )
        }
        ExportKind::Checks => {
            let snapshot = current_project(store, &task)?;
            let title = monthly::report_label(&task, &snapshot);
            let checks = snapshot.checks;
            if checks.is_empty() {
                return Err("无可对账的记录".into());
            }
            (
                format!(
                    "银企对账结果_{month}月{}.xlsx",
                    if snapshot.scope.confirmed {
                        ""
                    } else {
                        "_初核"
                    }
                ),
                report::labeled_workbook(&checks, &title)?,
                Some((checks, snapshot.gate.prior.map(|p| p.token))),
            )
        }
    };
    let Some((destination, relative)) = destination(name)? else {
        return Ok(None);
    };
    let tx = store.0.unchecked_transaction().map_err(err)?;
    store.require_current(id, updated)?;
    match checks {
        Some((checks, token)) => {
            if monthly::check_prior(store, &task)?.map(|p| p.token) != token {
                return Err("上月资料已变化，请刷新月结检查后重新导出".into());
            }
            store.log(id, "导出对账结果", (&relative, &checks))?
        }
        None => store.log(id, "导出", (&relative, &task))?,
    }
    let file = output::write_checked(&destination, &bytes)?;
    tx.commit().map_err(err)?;
    file.finish();
    Ok(Some(destination.to_string_lossy().into_owned()))
}

#[cfg(test)]
mod tests;
