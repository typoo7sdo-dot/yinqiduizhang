use super::*;
use crate::projects::Staged;

#[tauri::command]
pub(super) async fn source_status(
    app: AppHandle,
    session: String,
    id: String,
    updated: String,
) -> Res<Vec<changes::Status>> {
    job(move || {
        let p = active(&app, &session)?;
        let t = p.db()?.load_current(&id, &updated)?;
        Ok(changes::status(&p, &t))
    })
    .await
}
#[tauri::command]
pub(super) async fn file_history(
    app: AppHandle,
    session: String,
    id: String,
    updated: String,
) -> Res<Vec<changes::Version>> {
    job(move || {
        let p = active(&app, &session)?;
        let t = p.db()?.load_current(&id, &updated)?;
        changes::history(&p, &t)
    })
    .await
}
#[tauri::command]
pub(super) async fn open_original(
    app: AppHandle,
    session: String,
    id: String,
    updated: String,
    index: usize,
) -> Res<()> {
    job(move || {
        let p = active(&app, &session)?;
        let t = p.db()?.load_current(&id, &updated)?;
        projects_api::launch(&changes::open_path(&p, &t, index)?)
    })
    .await
}
#[tauri::command]
pub(super) async fn preview_change(
    app: AppHandle,
    session: String,
    id: String,
    updated: String,
    index: usize,
    action: String,
) -> Res<Option<Value>> {
    job(move || {
        let p = active(&app, &session)?;
        p.staging()?.change = None;
        if action == "rescan" {
            return Err("请使用重新识别入口".into());
        }
        let t = p.db()?.load_current(&id, &updated)?;
        let browse = action == "replace"
            || (matches!(action.as_str(), "keep" | "restore")
                && changes::saved_path(&p, &t, index)?.is_none());
        let path = if browse {
            let title = if action == "replace" {
                "选择新版单据（只读取原文件）"
            } else {
                "没有留存副本，请选择与旧版指纹一致的原件"
            };
            let Some(file) = rfd::FileDialog::new()
                .set_title(title)
                .add_filter("单据", &["pdf", "xlsx"])
                .pick_file()
            else {
                return Ok(None);
            };
            Some(file)
        } else {
            None
        };
        let op = changes::prepare(&p, &t, index, &action, path, |doc| {
            subprocess(doc, &resources(&app)?)
        })?;
        let result = serde_json::to_value(&op.preview).map_err(err)?;
        p.db()?.require_current(&id, &updated)?;
        p.staging()?.change = Some(Staged {
            id,
            version: updated,
            value: op,
        });
        Ok(Some(result))
    })
    .await
}
#[tauri::command]
pub(super) async fn commit_change(
    app: AppHandle,
    session: String,
    id: String,
    updated: String,
    token: String,
    reopen: bool,
    merge: bool,
) -> Res<Value> {
    job(move || {
        app.state::<Projects>().exclusive(&session, |p| {
            let mut staged = p.staging()?;
            let change = staged
                .change
                .as_ref()
                .ok_or("请先预览文件变更")?
                .check(&id, &updated)?;
            if change.preview.token != token {
                return Err("预览已失效，请重新选择".into());
            }
            let request = staged.change.take().ok_or("请重新预览")?;
            let task = changes::commit(p, request.value, &token, reopen, merge)?;
            *staged = Default::default();
            drop(staged);
            source_info(p, &task)
        })
    })
    .await
}
