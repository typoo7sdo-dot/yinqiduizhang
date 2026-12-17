//! Project and month selection, all file picker tokens and exported paths live
//! under the same lock. Blocking work runs off the window thread.
use super::{job, projects_api::launch, resources, subprocess};
use crate::{
    engine::{self, err, Res},
    lite::{self, Action, Library, LiteProject, ReadResult, Receipt, Snapshot},
    pdf, project, projects,
};
use base64::Engine;
use serde_json::{json, Value};
use std::{collections::HashMap, path::PathBuf, sync::Mutex};
use tauri::{AppHandle, Manager};

struct Picked {
    path: PathBuf,
    subdir: PathBuf,
    scan: bool,
}
struct Active {
    project: LiteProject,
    session: String,
    selected: HashMap<String, Picked>,
    export: Option<PathBuf>,
}
impl Active {
    fn info(&self) -> Res<Value> {
        let p = &self.project;
        Ok(
            json!({"root":p.root,"name":p.name,"session":self.session,"months":p.months()?,"last":p.last()?}),
        )
    }
    fn select(&mut self, month: &str) -> Res<Value> {
        self.project.select(month)?;
        self.selected.clear();
        self.export = None;
        self.info()
    }
}

#[derive(Default)]
struct Desk {
    active: Option<Active>,
    seq: u64,
}
impl Desk {
    fn current(&mut self, session: &str) -> Res<&mut Active> {
        self.active
            .as_mut()
            .filter(|p| p.session == session)
            .ok_or_else(|| "项目已切换，请刷新当前窗口".to_string())
    }
    fn install(&mut self, p: LiteProject, app: &AppHandle) -> Res<Value> {
        self.seq += 1;
        let next = Active {
            project: p,
            session: format!("{}-{}", chrono::Utc::now().timestamp_micros(), self.seq),
            selected: HashMap::new(),
            export: None,
        };
        let info = next.info()?;
        if let Ok(path) = recent(app) {
            let _ = projects::remember(&path, &next.project.root.to_string_lossy());
        }
        self.active = Some(next);
        Ok(info)
    }
}

fn old(app: &AppHandle) -> Res<PathBuf> {
    Ok(app.path().document_dir().map_err(err)?.join("对账单助手"))
}
fn recent(app: &AppHandle) -> Res<PathBuf> {
    Ok(app
        .path()
        .app_local_data_dir()
        .map_err(err)?
        .join("lite-recent.json"))
}
fn with_desk<T>(app: &AppHandle, f: impl FnOnce(&mut Desk) -> Res<T>) -> Res<T> {
    let state = app.state::<Mutex<Desk>>();
    let mut desk = state.lock().map_err(err)?;
    f(&mut desk)
}
async fn in_month<T: Send + 'static>(
    app: AppHandle,
    session: String,
    month: String,
    f: impl FnOnce(&AppHandle, &mut Active, &Library) -> Res<T> + Send + 'static,
) -> Res<T> {
    job(move || {
        with_desk(&app, |desk| {
            let active = desk.current(&session)?;
            let lib = active.project.current(&month)?;
            f(&app, active, &lib)
        })
    })
    .await
}

#[tauri::command]
async fn lite_home(app: AppHandle) -> Res<Value> {
    job(move || {
        with_desk(&app, |desk| {
            let recent = projects::recent(&recent(&app)?);
            let legacy = old(&app).is_ok_and(|p| p.join("对账单数据.sqlite").is_file());
            let active = desk.active.as_ref().map(Active::info).transpose()?;
            Ok(json!({"recent":recent,"legacy":legacy,"active":active}))
        })
    })
    .await
}
#[tauri::command]
async fn lite_project(
    app: AppHandle,
    session: Option<String>,
    mode: String,
    name: Option<String>,
    path: Option<String>,
) -> Res<Option<Value>> {
    job(move || {
        let selected = match mode.as_str() {
            "create" => rfd::FileDialog::new()
                .set_title("选择轻量版项目的上级目录")
                .pick_folder(),
            "open" => rfd::FileDialog::new()
                .set_title("打开轻量版项目文件夹")
                .pick_folder(),
            "recent" => {
                let path = path.ok_or("请选择项目")?;
                if !projects::recent(&recent(&app)?).contains(&path) {
                    return Err("最近项目已变化，请重新选择项目文件夹".into());
                }
                Some(PathBuf::from(path))
            }
            _ => return Err("无效的项目操作".into()),
        };
        let Some(root) = selected else {
            return Ok(None);
        };
        with_desk(&app, |desk| {
            if desk.active.as_ref().map(|p| p.session.as_str()) != session.as_deref() {
                return Err("项目已切换，请刷新".into());
            }
            if let Some(a) = &desk.active {
                if a.project.root == root && mode != "create" {
                    return a.info().map(Some);
                }
            }
            let p = if mode == "create" {
                LiteProject::create(&root, name.as_deref().ok_or("请填写项目名称")?)?
            } else {
                LiteProject::open(&root)?
            };
            desk.install(p, &app).map(Some)
        })
    })
    .await
}
#[tauri::command]
async fn lite_close(app: AppHandle, session: String) -> Res<()> {
    job(move || {
        with_desk(&app, |desk| {
            desk.current(&session)?;
            desk.active = None;
            Ok(())
        })
    })
    .await
}
#[tauri::command]
async fn lite_month(app: AppHandle, session: String, month: String) -> Res<Value> {
    job(move || with_desk(&app, |desk| desk.current(&session)?.select(&month))).await
}
#[tauri::command]
async fn lite_backup(app: AppHandle, session: String) -> Res<String> {
    job(move || {
        with_desk(&app, |desk| {
            Ok(desk
                .current(&session)?
                .project
                .backup()?
                .display()
                .to_string())
        })
    })
    .await
}
#[tauri::command]
async fn lite_legacy(app: AppHandle) -> Res<lite::legacy::Preview> {
    job(move || lite::legacy::preview(&old(&app)?)).await
}
#[tauri::command]
async fn lite_migrate(
    app: AppHandle,
    token: String,
    name: String,
    months: HashMap<String, String>,
) -> Res<Option<Value>> {
    job(move || {
        let Some(parent) = rfd::FileDialog::new()
            .set_title("选择迁移后新项目的上级目录")
            .pick_folder()
        else {
            return Ok(None);
        };
        with_desk(&app, |desk| {
            if desk.active.is_some() {
                return Err("迁移前请先关闭当前项目".into());
            }
            let project = lite::legacy::migrate(&old(&app)?, &parent, &name, &token, months)?;
            desk.install(project, &app).map(Some)
        })
    })
    .await
}

#[tauri::command]
async fn lite_snapshot(app: AppHandle, session: String, month: String) -> Res<Snapshot> {
    in_month(app, session, month, |_, _, lib| lib.snapshot()).await
}
#[tauri::command]
async fn lite_action(
    app: AppHandle,
    session: String,
    month: String,
    rev: i64,
    payload: Action,
) -> Res<Snapshot> {
    in_month(app, session, month, move |_, _, lib| {
        lib.action(rev, payload)
    })
    .await
}

#[tauri::command]
async fn lite_pick(
    app: AppHandle,
    session: String,
    month: String,
    mode: String,
) -> Res<Vec<Value>> {
    in_month(app, session, month, move |_, active, lib| {
        let dialog = rfd::FileDialog::new();
        let input = lib.input_folder()?;
        let scan = mode == "scan";
        let roots = match mode.as_str() {
            "files" => dialog
                .set_title("选择银行对账单")
                .add_filter("PDF 或 Excel 对账单", &["pdf", "xlsx"])
                .pick_files()
                .unwrap_or_default(),
            "folder" => dialog
                .set_title("选择对账单文件夹（含子文件夹）")
                .pick_folder()
                .into_iter()
                .collect(),
            "scan" => Vec::new(),
            _ => return Err("未知的导入方式".into()),
        };
        let files = if scan {
            lib.scan()?
        } else {
            lite::selected_files(&roots, &active.project.root)?
        };
        active.selected.clear();
        let now = chrono::Utc::now().timestamp_micros();
        let mut result = vec![];
        for (i, path) in files.into_iter().enumerate() {
            if path.starts_with(&active.project.root) && !path.starts_with(&input) {
                return Err("请先选择对应月份，并从该月银行对账单目录导入".into());
            }
            let subdir = if mode == "folder" {
                path.strip_prefix(&roots[0])
                    .ok()
                    .and_then(|p| p.parent())
                    .ok_or("原件目录已变更")?
                    .to_owned()
            } else {
                PathBuf::new()
            };
            let token = format!("{now}-{i}");
            let file = path.file_name().unwrap_or_default().to_string_lossy();
            result.push(json!({"token":token,"file":file}));
            active.selected.insert(token, Picked { path, subdir, scan });
        }
        Ok(result)
    })
    .await
}
#[tauri::command]
async fn lite_read(
    app: AppHandle,
    session: String,
    month: String,
    token: String,
) -> Res<ReadResult> {
    in_month(app, session, month, move |app, active, lib| {
        let picked = active
            .selected
            .remove(&token)
            .ok_or("请重新选择本月要读取的文件")?;
        lib.import(&picked.path, &picked.subdir, picked.scan, |doc| {
            subprocess(doc, &resources(app)?)
        })
    })
    .await
}
#[tauri::command]
async fn lite_preview(
    app: AppHandle,
    session: String,
    month: String,
    source: String,
    page: usize,
) -> Res<Value> {
    in_month(app, session, month, move |app, _, lib| {
        let (data, excel) = lib.preview(&source, page)?;
        if excel {
            let book = engine::excel(&data)?;
            let text = book.texts.get(page - 1).ok_or("找不到工作表")?;
            return Ok(json!({"image":"","text":text}));
        }
        let img = pdf::read(&resources(app)?, &data, Some(page), |p, _| p.render(135.0))?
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
async fn lite_export(
    app: AppHandle,
    session: String,
    month: String,
    rev: i64,
    partial: bool,
) -> Res<Receipt> {
    in_month(app, session, month, move |_, active, lib| {
        let receipt = lib.export(rev, partial)?;
        active.export = Some(PathBuf::from(&receipt.path));
        Ok(receipt)
    })
    .await
}
#[tauri::command]
async fn lite_open(app: AppHandle, session: String, month: String, kind: String) -> Res<()> {
    job(move || {
        with_desk(&app, |desk| {
            let a = desk.current(&session)?;
            if kind == "root" {
                return launch(&a.project.root);
            }
            let lib = a.project.current(&month)?;
            let target = match kind.as_str() {
                "input" => lib.input_folder()?,
                "folder" => lib.export_folder()?,
                "export" => {
                    let path = a.export.clone().ok_or("请先导出结果")?;
                    project::relative(&lib.export_folder()?, &path)?;
                    if !path.is_file() {
                        return Err("结果已移走，请打开导出目录查看".into());
                    }
                    path
                }
                _ => return Err("无法打开该位置".into()),
            };
            launch(&target)
        })
    })
    .await
}

pub fn run() {
    tauri::Builder::default()
        .manage(Mutex::new(Desk::default()))
        .invoke_handler(tauri::generate_handler![
            lite_home,
            lite_project,
            lite_close,
            lite_month,
            lite_backup,
            lite_legacy,
            lite_migrate,
            lite_snapshot,
            lite_pick,
            lite_read,
            lite_preview,
            lite_action,
            lite_export,
            lite_open
        ])
        .run(tauri::generate_context!())
        .expect("无法启动对账单助手");
}
