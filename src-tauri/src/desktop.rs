mod documents;
mod incoming;
#[cfg(feature = "lite")]
pub mod lite_app;
mod projects_api;
use crate::{
    engine::{self, err, Pages, Res},
    projects::{Active, Projects},
    storage::{encode, Summary},
    workspace::{ExportKind, Snapshot},
    *,
};
use base64::Engine;
use serde_json::{json, Value};
use std::{
    io::Write,
    os::windows::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
    sync::Arc,
};
use tauri::{AppHandle, Manager};

fn active(app: &AppHandle, session: &str) -> Res<Arc<Active>> {
    app.state::<Projects>().current(session)
}
fn task_info(p: &Active, mut t: Task) -> Res<Value> {
    memory::initialize(&p.db()?, Some(p))?;
    let mut warnings = changes::preserve(p, &t);
    if let Err(e) = combined::upgrade(p, &mut t) {
        warnings.push(format!("旧版原件自动识别未完成，已保留原有记录。{e}"));
    }
    if !t.closing.closed
        && t.rows.iter().any(|r| !r.conflict.is_empty())
        && projects::source_issues(p, &t).is_empty()
    {
        p.db()?.open_duplicates(&mut t)?;
    }
    let mut info = source_info(p, &t)?;
    info["retention_warnings"] = json!(warnings);
    Ok(info)
}
fn source_info(p: &Active, t: &Task) -> Res<Value> {
    let statuses = changes::status(p, t);
    let issues: Vec<_> = statuses
        .iter()
        .map(|status| format!("{} · {}", t.docs[status.index].path, status.message))
        .collect();
    let mut result = serde_json::to_value(t).map_err(err)?;
    result["source_issues"] = json!(issues);
    result["source_status"] = json!(statuses);
    Ok(result)
}
fn resources(a: &AppHandle) -> Res<PathBuf> {
    if cfg!(debug_assertions) {
        Ok(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../resources"))
    } else {
        Ok(a.path().resource_dir().map_err(err)?.join("resources"))
    }
}
async fn job<T: Send + 'static>(f: impl FnOnce() -> Res<T> + Send + 'static) -> Res<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(err)?
}

#[tauri::command]
fn history(app: AppHandle, session: String) -> Res<Vec<Summary>> {
    let p = active(&app, &session)?;
    p.db()?.list()
}
#[tauri::command]
async fn get_task(app: AppHandle, session: String, id: String) -> Res<Value> {
    job(move || {
        let p = active(&app, &session)?;
        task_info(&p, p.db()?.load(&id)?)
    })
    .await
}
#[tauri::command]
fn settings(app: AppHandle, session: String) -> Res<Value> {
    let p = active(&app, &session)?;
    let res = resources(&app)?;
    Ok(
        json!({"rules":p.db()?.rules()?,"ocr":ocr::available(&res.join("ocr")),"pdf":res.join("pdfium/pdfium.dll").exists(),
        "db":p.root.join(".bankdesk/bankdesk.db")}),
    )
}
#[tauri::command]
fn change_rule(
    app: AppHandle,
    session: String,
    kind: String,
    key: String,
    value: Option<String>,
) -> Res<()> {
    let p = active(&app, &session)?;
    let s = p.db()?;
    let mut rules = s.rules()?;
    let map = if kind == "accounts" {
        &mut rules.accounts
    } else {
        &mut rules.dash
    };
    if !map.contains_key(&key) {
        return Err("规则不存在".into());
    }
    if let Some(v) = value {
        if v.trim().is_empty() {
            return Err("规则不能为空".into());
        }
        map.insert(key, v);
    } else {
        map.remove(&key);
    }
    s.set_rules(&rules)
}

fn subprocess(d: &Doc, dir: &Path) -> Res<Pages> {
    let mut c = Command::new(std::env::current_exe().map_err(err)?)
        .arg("--worker")
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(err)?;
    c.stdin
        .take()
        .ok_or("无法启动识别进程")?
        .write_all(encode((d, dir))?.as_bytes())
        .map_err(err)?;
    let out = c.wait_with_output().map_err(err)?;
    if !out.status.success() {
        return Err("识别进程异常结束，请重试或手工录入".into());
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("识别进程未返回有效结果：{e}"))?
}

#[tauri::command]
async fn process_doc(
    app: AppHandle,
    session: String,
    id: String,
    updated: String,
    index: usize,
    force: bool,
) -> Res<Task> {
    job(move || {
        let p = active(&app, &session)?;
        let s = p.db()?;
        let mut t = s.load_current(&id, &updated)?;
        if t.closing.closed {
            return Err("已月结，请先重开本月".into());
        }
        if force
            && t.rows
                .iter()
                .any(|r| r.source == index && manual::linked(&t, &r.id))
        {
            return Err("该原件已有手工匹配，请先解除后再重新识别".into());
        }
        if force {
            let change = changes::prepare(&p, &t, index, "rescan", None, |doc| {
                subprocess(doc, &resources(&app)?)
            })?;
            let token = change.preview.token.clone();
            drop(s);
            drop(p);
            return app.state::<Projects>().exclusive(&session, |p| {
                changes::commit(p, change, &token, false, false)
            });
        }
        let d = t.docs.get_mut(index).ok_or("找不到文件")?;
        if !d.selected || d.done {
            return Err("该文件已完成或未选中".into());
        }
        let res = resources(&app)?;
        let mut fresh = false;
        let resolved = projects::source(&p, d)?;
        engine::bytes(&resolved)
            .map_err(|e| format!("无法核实项目原件，请在文件清单中处理变更。{e}"))?;
        let result = (|| {
            if let Some(pages) = s.cached_pages(d)? {
                return Ok(pages);
            }
            fresh = true;
            changes::check_type(Path::new(&resolved.path))?;
            subprocess(&resolved, &res)
        })();
        // OCR can take minutes. Check again inside the commit transaction
        // before recording new pages, rules, rows or the rescan audit entry.
        let tx = s.0.unchecked_transaction().map_err(err)?;
        s.require_current(&id, &updated)?;
        engine::bytes(&resolved)?;
        if let (true, Ok(pages)) = (fresh, &result) {
            s.cache_pages(d, pages)?;
        }
        let rows = engine::rows(d, index, &t.month, result, &s.rules()?);
        for row in t.rows.iter().filter(|r| r.source == index) {
            s.clear_draft(&id, &row.id)?
        }
        t.rows.retain(|r| r.source != index);
        t.rows.extend(rows);
        s.fold_duplicates(&mut t, Some(index))?;
        memory::on_import(&s, &mut t, index)?;
        s.save(&mut t)?;
        tx.commit().map_err(err)?;
        Ok(t)
    })
    .await
}

#[tauri::command]
fn review(
    app: AppHandle,
    session: String,
    id: String,
    updated: String,
    row: Record,
    action: String,
    remember: bool,
) -> Res<Task> {
    let p = active(&app, &session)?;
    let store = p.db()?;
    if matches!(action.as_str(), "confirm" | "choose") {
        let task = store.load_current(&id, &updated)?;
        let saved = task
            .rows
            .iter()
            .find(|r| r.id == row.id)
            .ok_or("找不到记录")?;
        let mut sources = std::collections::BTreeSet::from([saved.source]);
        if action == "choose" {
            sources.extend(
                task.rows
                    .iter()
                    .filter(|r| saved.conflict.contains(&r.id))
                    .map(|r| r.source),
            );
        }
        for source in sources {
            engine::bytes(&projects::source(&p, &task.docs[source])?)?;
        }
    }
    store.review(&id, &updated, row, &action, remember)
}
#[tauri::command]
async fn confirm_intraday(
    app: AppHandle,
    session: String,
    id: String,
    updated: String,
    bank_ids: Vec<String>,
) -> Res<Value> {
    job(move || {
        app.state::<Projects>().exclusive(&session, |p| {
            let task = workspace::confirm_intraday(p, &id, &updated, &bank_ids)?;
            source_info(p, &task)
        })
    })
    .await
}
#[tauri::command]
fn read_draft(app: AppHandle, session: String, id: String, record: String) -> Res<Option<Record>> {
    let p = active(&app, &session)?;
    p.db()?.read_draft(&id, &record)
}
#[tauri::command]
fn write_draft(
    app: AppHandle,
    session: String,
    id: String,
    original: Record,
    row: Option<Record>,
) -> Res<()> {
    let p = active(&app, &session)?;
    p.db()?.write_draft(&id, &original, row.as_ref())
}
#[tauri::command]
async fn preview(
    app: AppHandle,
    session: String,
    id: String,
    index: usize,
    page: usize,
    term: String,
    crop: Option<[f64; 4]>,
) -> Res<Value> {
    job(move || {
        let p = active(&app, &session)?;
        let task = p.db()?.load(&id)?;
        let doc = task.docs.get(index).ok_or("未找到文件")?;
        if page == 0 || page > doc.count.max(1) {
            return Err("页码有误".into());
        }
        let data = engine::bytes(&projects::source(&p, doc)?)?;
        if doc.path.to_lowercase().ends_with(".xlsx") {
            let book = engine::excel(&data)?;
            let text = book.texts.get(page - 1).ok_or("未找到工作表")?;
            return Ok(json!({"text": text}));
        }
        let dir = resources(&app)?;
        let dpi = if crop.is_some() { 220.0 } else { 135.0 };
        let (img, marks) = pdf::read(&dir, &data, Some(page), |p, _| {
            Ok((p.render(dpi)?, p.locate(&term)?))
        })?
        .pop()
        .ok_or("页码有误")?;
        if let Some([x, y, w, h]) = crop {
            if [x, y, w, h]
                .iter()
                .any(|a| !a.is_finite() || !(0.0..=1.0).contains(a))
                || x + w > 1.00001
                || y + h > 1.00001
            {
                return Err("选区越界".into());
            }
            let (iw, ih) = (img.width() as f64, img.height() as f64);
            if iw * w < 10.0 || ih * h < 10.0 {
                return Err("请框选更大的区域".into());
            }
            let partial = image::imageops::crop_imm(
                &img,
                (x * iw) as u32,
                (y * ih) as u32,
                (w * iw) as u32,
                (h * ih) as u32,
            )
            .to_image();
            return Ok(json!({"snippet": ocr::recognize(&partial,&dir.join("ocr"))?}));
        }
        let mut buf = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 90)
            .encode_image(&img)
            .map_err(err)?;
        let jpeg = base64::engine::general_purpose::STANDARD.encode(buf);
        Ok(json!({"image": format!("data:image/jpeg;base64,{jpeg}"), "marks":marks}))
    })
    .await
}

#[tauri::command]
async fn match_memory(app: AppHandle, session: String, payload: Value) -> Res<memory::List> {
    job(move || {
        let p = active(&app, &session)?;
        memory::manage(&p.db()?, Some(&p), payload)
    })
    .await
}

#[tauri::command]
async fn workspace_snapshot(
    app: AppHandle,
    session: String,
    id: String,
    updated: String,
) -> Res<Snapshot> {
    job(move || {
        let p = active(&app, &session)?;
        workspace::snapshot(&p.db()?, &id, &updated)
    })
    .await
}

#[tauri::command]
async fn export_excel(
    app: AppHandle,
    session: String,
    id: String,
    updated: String,
    partial: bool,
) -> Res<String> {
    job(move || {
        let p = active(&app, &session)?;
        workspace::export_archive(&p, &id, &updated, ExportKind::Balances { partial })
    })
    .await
}
#[tauri::command]
async fn export_checks(
    app: AppHandle,
    session: String,
    id: String,
    updated: String,
) -> Res<String> {
    job(move || {
        let p = active(&app, &session)?;
        workspace::export_archive(&p, &id, &updated, ExportKind::Checks)
    })
    .await
}
#[tauri::command]
fn supplement(
    app: AppHandle,
    session: String,
    id: String,
    updated: String,
    record: String,
    values: Vec<String>,
) -> Res<Task> {
    if values.len() == 1 && !values[0].trim().is_empty() {
        return Err("请提供日记账来源和复核意见".into());
    }
    let p = active(&app, &session)?;
    p.db()?.supplement(&id, &updated, &record, values)
}

#[cfg(not(feature = "lite"))]
pub fn run() {
    tauri::Builder::default()
        .manage(Projects::default())
        .invoke_handler(tauri::generate_handler![
            projects_api::active_project,
            projects_api::recent_projects,
            projects_api::open_project,
            projects_api::close_project,
            projects_api::migrate_project,
            projects_api::open_location,
            projects_api::maintenance,
            projects_api::restore_backup,
            incoming::new_month,
            incoming::preview_import,
            incoming::commit_import,
            incoming::import_scope,
            incoming::monthly_action,
            incoming::relocate,
            documents::source_status,
            documents::file_history,
            documents::open_original,
            documents::preview_change,
            documents::commit_change,
            history,
            get_task,
            settings,
            change_rule,
            process_doc,
            review,
            confirm_intraday,
            read_draft,
            write_draft,
            preview,
            workspace_snapshot,
            match_memory,
            export_excel,
            supplement,
            export_checks
        ])
        .run(tauri::generate_context!())
        .expect("无法启动银企对账助手");
}
