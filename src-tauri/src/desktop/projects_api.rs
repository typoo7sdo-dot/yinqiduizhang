use super::*;
use crate::{
    project,
    projects::{self, Info, Projects},
};
use std::{fs, path::PathBuf};

fn recent_path(app: &AppHandle) -> Res<PathBuf> {
    Ok(app
        .path()
        .app_local_data_dir()
        .map_err(err)?
        .join("recent-projects.json"))
}

#[tauri::command]
pub(super) fn active_project(app: AppHandle) -> Res<Option<Info>> {
    app.state::<Projects>().info()
}
#[tauri::command]
pub(super) fn recent_projects(app: AppHandle) -> Res<Vec<String>> {
    Ok(projects::recent(&recent_path(&app)?))
}

#[tauri::command]
pub(super) async fn open_project(
    app: AppHandle,
    session: Option<String>,
    mode: String,
    name: Option<String>,
    path: Option<String>,
) -> Res<Option<Info>> {
    job(move || {
        let recents = recent_path(&app)?;
        let selected = match mode.as_str() {
            "recent" => {
                let path = path.ok_or("请选择要打开的项目")?;
                if !projects::recent(&recents).contains(&path) {
                    return Err("最近项目记录已更新，请重新选择文件夹".into());
                }
                Some(PathBuf::from(path))
            }
            "open" => rfd::FileDialog::new()
                .set_title("打开已有对账项目的根目录")
                .pick_folder(),
            "create" => rfd::FileDialog::new()
                .set_title("选择新项目的上级目录")
                .pick_folder(),
            _ => return Err("未知项目操作".into()),
        };
        let Some(root) = selected else {
            return Ok(None);
        };
        let state = app.state::<Projects>();
        let info = state.change(session.as_deref(), || {
            if mode == "create" {
                project::create(&root, name.as_deref().ok_or("请填写项目名称")?)
            } else {
                project::open(&root)
            }
        })?;
        // A read-only profile must not invalidate an already-open project.
        let _ = projects::remember(&recents, &info.root);
        Ok(Some(info))
    })
    .await
}
#[tauri::command]
pub(super) fn close_project(app: AppHandle, session: String) -> Res<()> {
    app.state::<Projects>().close(&session)
}

#[tauri::command]
pub(super) async fn migrate_project(app: AppHandle, session: String) -> Res<Option<String>> {
    job(move || {
        let Some(parent) = rfd::FileDialog::new()
            .set_title("选择项目完整副本的上级目录")
            .pick_folder()
        else {
            return Ok(None);
        };
        app.state::<Projects>().exclusive(&session, |active| {
            let output = active.migrate(&parent)?;
            Ok(Some(output.to_string_lossy().into_owned()))
        })
    })
    .await
}

#[tauri::command]
pub(super) async fn maintenance(app: AppHandle, session: String, backup: bool) -> Res<String> {
    job(move || {
        app.state::<Projects>().exclusive(&session, |active| {
            if backup {
                let dest = active.backup()?;
                Ok(format!("备份已保存到 {}", dest.display()))
            } else {
                let s = active.db()?;
                s.0.execute("DELETE FROM cache", []).map_err(err)?;
                s.0.execute_batch("VACUUM").map_err(err)?;
                Ok("已清理本项目的识别缓存，识别结果和原件已保留".into())
            }
        })
    })
    .await
}

#[tauri::command]
pub(super) async fn restore_backup(app: AppHandle, session: String) -> Res<String> {
    job(move || {
        let state = app.state::<Projects>();
        let folder = state.current(&session)?.root.join("项目备份");
        let Some(path) = rfd::FileDialog::new()
            .set_title("选择当前项目的数据库备份")
            .set_directory(folder)
            .add_filter("数据库备份", &["db"])
            .pick_file()
        else {
            return Ok(String::new());
        };
        state.exclusive(&session, |p| {
            p.restore(&path)?;
            *p.staging()? = Default::default();
            Ok("已恢复到所选备份版本。恢复前的数据库也已保存到项目备份。".into())
        })
    })
    .await
}

pub(super) fn launch(path: &Path) -> Res<()> {
    use std::{ffi::c_void, os::windows::ffi::OsStrExt};
    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: *mut c_void,
            operation: *const u16,
            file: *const u16,
            params: *const u16,
            dir: *const u16,
            show: i32,
        ) -> isize;
    }
    let target: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let open: Vec<u16> = "open".encode_utf16().chain([0]).collect();
    // SAFETY: no shell command is constructed. Both strings are null-terminated.
    let code = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            open.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    };
    if code <= 32 {
        Err("打开失败，请检查文件关联或直接在项目文件夹中查看".into())
    } else {
        Ok(())
    }
}
#[tauri::command]
pub(super) async fn open_location(
    app: AppHandle,
    session: String,
    kind: String,
    month: Option<String>,
    path: Option<String>,
) -> Res<()> {
    job(move||{
        let p=active(&app,&session)?;
        let target=match kind.as_str(){
            "project"=>{project::resolve(&p.root,".bankdesk")?;p.root.clone()},
            "month"=>project::month_dir(&p.root,month.as_deref().ok_or("请选择月份")?)?,
            "file"|"folder"=>{
                let file=PathBuf::from(path.ok_or("未找到导出文件")?);
                let relative=project::relative(&p.root,&file)?;
                if !file.is_file() || file.extension().and_then(|v|v.to_str())!=Some("xlsx")
                    || file.parent().and_then(|d|d.file_name()).and_then(|v|v.to_str())!=Some(project::OUTPUT) {
                    return Err("请检查导出结果是否仍在原位置".into())
                }
                let known:bool=p.db()?.0.query_row(
                    "SELECT EXISTS(SELECT 1 FROM logs WHERE action IN ('导出','导出对账结果') AND json_extract(payload,'$[0]')=?1)",
                    [&relative],|r|r.get(0)).map_err(err)?;
                if !known{return Err("此文件不在当前项目的导出记录中".into())}
                if kind=="file" { file } else {file.parent().ok_or("未找到输出目录")?.to_owned()}
            }
            _=>return Err("不支持的位置".into()),
        };
        if fs::metadata(&target).is_err(){return Err("目标已移动，请检查项目文件夹".into())}
        launch(&target)
    }).await
}
