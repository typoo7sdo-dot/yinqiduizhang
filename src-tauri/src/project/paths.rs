//! Validate each Windows path component before touching archived files.
//! A missing leaf is allowed for an impending import or export.
use super::{BANK, FORM, OUTPUT, REGISTER};
use std::io;
#[cfg(windows)]
pub fn publish(temp: &Path, final_path: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    }
    let wide = |path: &Path| {
        // Project roots are validated absolute local drive paths. Use the
        // extended prefix here too, matching std::fs for deep archive paths.
        r"\\?\"
            .encode_utf16()
            .chain(
                path.as_os_str()
                    .encode_wide()
                    .map(|u| if u == 47 { 92 } else { u }),
            )
            .chain([0])
            .collect::<Vec<_>>()
    };
    let from = wide(temp);
    let to = wide(final_path);
    // SAFETY: both paths are validated UTF-16 without interior NULs, and
    // live through the synchronous call. WRITE_THROUGH, no REPLACE_EXISTING.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0x8) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
#[cfg(not(windows))]
pub fn publish(temp: &Path, final_path: &Path) -> io::Result<()> {
    fs::hard_link(temp, final_path)?;
    let _ = fs::remove_file(temp);
    Ok(())
}
use crate::engine::{err, Res};
use std::{
    fs,
    io::ErrorKind,
    path::{Component, Path, PathBuf},
};

pub fn component(name: &str) -> Res<()> {
    let base = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    let reserved = matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CLOCK$" | "CONIN$" | "CONOUT$"
    ) || base
        .strip_prefix("COM")
        .or_else(|| base.strip_prefix("LPT"))
        .is_some_and(|n| {
            matches!(
                n,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        });
    if name.is_empty()
        || name.ends_with([' ', '.'])
        || name.encode_utf16().count() > 255
        || name.contains(['<', '>', ':', '"', '/', '\\', '|', '?', '*'])
        || name.chars().any(char::is_control)
        || reserved
    {
        return Err(format!(
            "文件或目录名称无效，请检查名称、保留字及特殊字符（{name}）"
        ));
    }
    Ok(())
}

fn is_link(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    m.file_type().is_symlink()
}

pub(super) fn inspect(p: &Path) -> Res<Option<fs::Metadata>> {
    match fs::symlink_metadata(p) {
        Ok(meta) if is_link(&meta) => Err(format!(
            "项目路径不能包含符号链接或重解析点（{}）",
            p.display()
        )),
        Ok(meta) if !meta.is_file() && !meta.is_dir() => Err("仅支持普通文件和文件夹".into()),
        Ok(meta) => Ok(Some(meta)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("无法读取路径 {}，{e}", p.display())),
    }
}

pub(super) fn directory(p: &Path) -> Res<()> {
    if !p.is_absolute() {
        return Err("请选择本地磁盘的绝对路径".into());
    }
    #[cfg(windows)]
    if !matches!(p.components().next(),Some(Component::Prefix(pref)) if matches!(pref.kind(),std::path::Prefix::Disk(_)))
    {
        return Err("请选择本地驱动器，项目不支持网络共享或设备路径".into());
    }
    let mut checked = PathBuf::new();
    for part in p.components() {
        match part {
            Component::Normal(s) => {
                component(s.to_str().ok_or("目录名编码无效")?)?;
                checked.push(s);
                if !inspect(&checked)?.is_some_and(|m| m.is_dir()) {
                    return Err(format!("目录不存在或不是文件夹（{}）", checked.display()));
                }
            }
            Component::RootDir | Component::Prefix(_) => checked.push(part.as_os_str()),
            _ => return Err("目录中不能包含相对路径跳转".into()),
        }
    }
    Ok(())
}

pub fn resolve(root: &Path, relative: &str) -> Res<PathBuf> {
    directory(root)?;
    let mut result = root.to_path_buf();
    let mut parts = relative.split(['/', '\\']).peekable();
    while let Some(name) = parts.next() {
        component(name)?;
        result.push(name);
        if inspect(&result)?.is_some_and(|m| !m.is_dir() && parts.peek().is_some()) {
            return Err(format!("路径被同名文件占用（{}）", result.display()));
        }
    }
    Ok(result)
}

pub fn relative(root: &Path, absolute: &Path) -> Res<String> {
    let suffix = absolute
        .strip_prefix(root)
        .map_err(|_| "路径不在项目目录内")?;
    let raw = suffix.to_str().ok_or("路径编码无效")?;
    #[cfg(not(windows))]
    if raw.contains('\\') {
        return Err("文件名不能包含反斜杠".into());
    }
    let normalized = raw.replace('\\', "/");
    if resolve(root, &normalized)? != absolute {
        return Err("路径不是有效的项目相对路径".into());
    }
    Ok(normalized)
}

pub(crate) fn ensure_dir(root: &Path, name: &str) -> Res<PathBuf> {
    component(name)?;
    let path = resolve(root, name)?;
    match fs::create_dir(&path) {
        Ok(()) => (),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => (),
        Err(e) => return Err(err(e)),
    }
    directory(&path)?;
    Ok(path)
}

pub fn month_dir(root: &Path, month: &str) -> Res<PathBuf> {
    crate::month_end(month)?;
    let (year, num) = month.split_once('-').ok_or("请选择有效月份")?;
    let year = ensure_dir(root, &format!("{year}年"))?;
    let dir = ensure_dir(&year, &format!("{num}月"))?;
    for name in [
        BANK,
        FORM,
        REGISTER,
        OUTPUT,
        super::VERSIONS,
        super::REMOVED,
    ] {
        ensure_dir(&dir, name)?;
    }
    Ok(dir)
}

#[cfg(windows)]
pub(super) fn hide(path: &Path) -> Res<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn SetFileAttributesW(name: *const u16, attrs: u32) -> i32;
    }
    let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the buffer is null-terminated and lives through this synchronous call.
    if unsafe { SetFileAttributesW(name.as_ptr(), 0x2) } == 0 {
        return Err(format!(
            "无法隐藏项目数据目录，{}",
            std::io::Error::last_os_error()
        ));
    }
    Ok(())
}
#[cfg(not(windows))]
pub(super) fn hide(_: &Path) -> Res<()> {
    Ok(())
}
