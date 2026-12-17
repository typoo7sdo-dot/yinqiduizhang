//! The Lite window exposes only statement commands. All paths originate
//! from the OS file picker or our own content-addressed archive.
use super::{job, projects_api::launch, resources, subprocess};
use crate::{
    engine::{self, err, Res},
    lite::{self, Action, Library, ReadResult, Receipt, Snapshot},
    pdf, project,
};
use base64::Engine;
use serde_json::{json, Value};
use std::{collections::HashMap, path::PathBuf, sync::Mutex};
use tauri::{AppHandle, Manager};

#[derive(Default)]
struct Session {
    selected: Mutex<HashMap<String, PathBuf>>,
    last: Mutex<Option<PathBuf>>,
}

fn library(app: &AppHandle) -> Res<Library> {
    let docs = app.path().document_dir().map_err(err)?;
    Library::new(docs.join("对账单助手"))
}

#[tauri::command]
async fn lite_snapshot(app: AppHandle) -> Res<Snapshot> {
    job(move || library(&app)?.snapshot()).await
}
#[tauri::command]
async fn lite_action(app: AppHandle, rev: i64, payload: Action) -> Res<Snapshot> {
    job(move || library(&app)?.action(rev, payload)).await
}

#[tauri::command]
async fn lite_pick(app: AppHandle, mode: String) -> Res<Vec<Value>> {
    job(move||{
        let dialog=rfd::FileDialog::new();
        let roots=match mode.as_str(){
            "files"=>dialog.set_title("选择银行对账单").add_filter("PDF 或 Excel 对账单",&["pdf","xlsx"]).pick_files().unwrap_or_default(),
            "folder"=>dialog.set_title("选择对账单文件夹（含子文件夹）").pick_folder().into_iter().collect(),
            _=>return Err("未知的导入方式".into())
        };
        let files=lite::selected_files(&roots,&library(&app)?.root)?;
        let state=app.state::<Session>();
        let mut paths=state.selected.lock().map_err(err)?;
        paths.clear();
        let now=chrono::Utc::now().timestamp_micros();
        let mut result=vec![];
        for (i,path) in files.into_iter().enumerate(){
            let token=format!("{now}-{i}");
            result.push(json!({"token":token,"file":path.file_name().unwrap_or_default().to_string_lossy()}));
            paths.insert(token,path);
        }
        Ok(result)
    }).await
}
#[tauri::command]
async fn lite_read(app: AppHandle, token: String) -> Res<ReadResult> {
    job(move || {
        let path = app
            .state::<Session>()
            .selected
            .lock()
            .map_err(err)?
            .remove(&token)
            .ok_or("请重新选择要读取的文件")?;
        library(&app)?.read(&path, |doc| subprocess(doc, &resources(&app)?))
    })
    .await
}

#[tauri::command]
async fn lite_preview(app: AppHandle, source: String, page: usize) -> Res<Value> {
    job(move || {
        let (data, excel) = library(&app)?.preview(&source, page)?;
        if excel {
            let book = engine::excel(&data)?;
            let text = book.texts.get(page - 1).ok_or("找不到工作表")?;
            return Ok(json!({"image":"","text":text}));
        }
        let img = pdf::read(&resources(&app)?, &data, Some(page), |p, _| p.render(135.0))?
            .pop()
            .ok_or("找不到该页")?;
        let mut buf = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 90)
            .encode_image(&img)
            .map_err(err)?;
        let jpeg = base64::engine::general_purpose::STANDARD.encode(buf);
        Ok(json!({"image":format!("data:image/jpeg;base64,{jpeg}"),"text":""}))
    })
    .await
}
#[tauri::command]
async fn lite_export(app: AppHandle, rev: i64, partial: bool) -> Res<Receipt> {
    job(move || {
        let receipt = library(&app)?.export(rev, partial)?;
        *app.state::<Session>().last.lock().map_err(err)? = Some(PathBuf::from(&receipt.path));
        Ok(receipt)
    })
    .await
}
#[tauri::command]
async fn lite_open(app: AppHandle, kind: String) -> Res<()> {
    job(move || {
        let lib = library(&app)?;
        let target = match kind.as_str() {
            "root" => lib.root,
            "folder" => lib.export_folder()?,
            "export" => {
                let path = app
                    .state::<Session>()
                    .last
                    .lock()
                    .map_err(err)?
                    .clone()
                    .ok_or("请先导出结果")?;
                let folder = lib.export_folder()?;
                project::relative(&folder, &path)?;
                if !path.is_file() {
                    return Err("结果已移走，请打开导出目录查看".into());
                }
                path
            }
            _ => return Err("无法打开该位置".into()),
        };
        launch(&target)
    })
    .await
}

pub fn run() {
    tauri::Builder::default()
        .manage(Session::default())
        .invoke_handler(tauri::generate_handler![
            lite_snapshot,
            lite_pick,
            lite_read,
            lite_action,
            lite_preview,
            lite_export,
            lite_open
        ])
        .run(tauri::generate_context!())
        .expect("无法启动对账单助手");
}
