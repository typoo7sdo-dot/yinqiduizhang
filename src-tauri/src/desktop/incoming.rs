use super::*;
use crate::{intake, project, projects::Staged};

#[tauri::command]
pub(super) async fn new_month(app: AppHandle, session: String, month: String) -> Res<Value> {
    job(move || {
        let p = active(&app, &session)?;
        let t = intake::month(&p, &month)?;
        task_info(&p, t)
    })
    .await
}

#[tauri::command]
pub(super) async fn preview_import(
    app: AppHandle,
    session: String,
    id: String,
    updated: String,
    mode: String,
) -> Res<Option<Vec<Doc>>> {
    job(move || {
        let p = active(&app, &session)?;
        p.staging()?.files = None;
        let task = p.db()?.load_current(&id, &updated)?;
        let paths = match mode.as_str() {
            "scan" => None,
            "folder" => match rfd::FileDialog::new()
                .set_title("选择对账单和余额调节表所在文件夹")
                .pick_folder()
            {
                Some(path) => Some(vec![path]),
                None => return Ok(None),
            },
            "files" => match rfd::FileDialog::new()
                .set_title("选择要归档的银行原件")
                .add_filter("银行原件", &["pdf", "xlsx"])
                .pick_files()
            {
                Some(paths) => Some(paths),
                None => return Ok(None),
            },
            _ => return Err("未知的导入方式".into()),
        };
        let docs = intake::preview(&p, &task, paths)?;
        p.staging()?.files = Some(Staged {
            id,
            version: updated,
            value: docs.clone(),
        });
        Ok(Some(docs))
    })
    .await
}

#[tauri::command]
pub(super) async fn commit_import(
    app: AppHandle,
    session: String,
    id: String,
    updated: String,
    docs: Vec<Doc>,
    reopen: bool,
) -> Res<Task> {
    job(move || {
        let p = active(&app, &session)?;
        let mut staged = p.staging()?;
        let files = staged
            .files
            .as_ref()
            .ok_or("请重新预览本月资料")?
            .check(&id, &updated)?;
        let task = intake::commit(&p, &id, &updated, files, docs, reopen)?;
        staged.files = None;
        Ok(task)
    })
    .await
}

#[tauri::command]
pub(super) async fn relocate(
    app: AppHandle,
    session: String,
    id: String,
    updated: String,
    index: usize,
) -> Res<Option<Value>> {
    job(move || {
        let p = active(&app, &session)?;
        let Some(path) = rfd::FileDialog::new()
            .set_title("重新定位原件（需与原文件内容完全相同）")
            .add_filter("单据", &["pdf", "xlsx"])
            .pick_file()
        else {
            return Ok(None);
        };
        let task = intake::relocate(&p, &id, &updated, index, &path)?;
        task_info(&p, task).map(Some)
    })
    .await
}

#[tauri::command]
pub(super) async fn import_scope(
    app: AppHandle,
    session: String,
    id: String,
    updated: String,
) -> Res<Option<Vec<scope::Account>>> {
    job(move || {
        let p = active(&app, &session)?;
        p.staging()?.register = None;
        let t = p.db()?.load_current(&id, &updated)?;
        let dir = project::month_dir(&p.root, &t.month)?.join(project::REGISTER);
        let Some(path) = rfd::FileDialog::new()
            .set_title("选择账户台账，确认后归档副本")
            .set_directory(dir)
            .add_filter("Excel", &["xlsx"])
            .pick_file()
        else {
            return Ok(None);
        };
        let bytes = std::fs::read(&path).map_err(err)?;
        let accounts = scope::read_register(&bytes)?;
        let hash = blake3::hash(&bytes).to_hex().to_string();
        p.staging()?.register = Some(Staged {
            id,
            version: updated,
            value: (path, hash),
        });
        Ok(Some(accounts))
    })
    .await
}

#[tauri::command]
pub(super) async fn monthly_action(
    app: AppHandle,
    session: String,
    id: String,
    updated: String,
    area: String,
    payload: Value,
) -> Res<Task> {
    job(move || {
        let p = active(&app, &session)?;
        if area == "scope" && payload["op"] == "import" {
            return projects::accept_register(&p, &id, &updated, &payload["accounts"]);
        }
        let s = p.db()?;
        if area == "combined" && payload["action"] == "link" {
            let t = s.load_current(&id, &updated)?;
            combined::verify_sources(&p, &t, &payload)?;
        }
        if area == "manual" && (payload["action"] == "link" || payload["action"] == "remember") {
            let t = s.load_current(&id, &updated)?;
            for field in ["bank_id", "form_id"] {
                let key = payload[field].as_str().ok_or("请选择两侧原件")?;
                let r = t
                    .rows
                    .iter()
                    .find(|r| r.id == key)
                    .ok_or("找不到所选原件")?;
                engine::bytes(&projects::source(&p, &t.docs[r.source])?)
                    .map_err(|e| format!("匹配前原件校验失败，请先检查文件清单。{e}"))?;
            }
        }
        if area == "close"
            || (area == "scope"
                && (payload["op"] == "adopt"
                    || payload["include"].as_array().is_some_and(|v| !v.is_empty())))
        {
            projects::check_sources(&p, &s.load_current(&id, &updated)?)?;
        }
        monthly::apply(&s, &id, &updated, &area, payload)
    })
    .await
}
