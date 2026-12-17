use super::{completed, publish, ExportKind};
use crate::{
    engine::{err, Res},
    project::{self, Project, OUTPUT},
    projects,
};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};

pub fn export_archive(p: &Project, id: &str, updated: &str, kind: ExportKind) -> Res<String> {
    let store = p.db()?;
    let t = completed(&store, id, updated)?;
    let dir = project::month_dir(&p.root, &t.month)?.join(OUTPUT);
    publish(&store, id, updated, kind, |name| {
        projects::check_sources(p, &t)?;
        let dest = next_name(&dir, &name)?;
        let relative = project::relative(&p.root, &dest)?;
        Ok(Some((dest, relative)))
    })?
    .ok_or("未能生成 Excel".into())
}

pub(crate) fn next_name(dir: &Path, name: &str) -> Res<PathBuf> {
    project::component(name)?;
    let stem = name.strip_suffix(".xlsx").ok_or("Excel 文件名无效")?;
    let mut version = 0u64;
    for entry in fs::read_dir(dir).map_err(err)? {
        let name = entry.map_err(err)?.file_name();
        let Some(name) = name.to_str() else { continue };
        if let Some(part) = name.strip_prefix(stem) {
            let suffix = part.to_ascii_lowercase();
            if suffix == ".xlsx" {
                version = version.max(1);
            } else if let Some(n) = suffix
                .strip_prefix("_v")
                .and_then(|s| s.strip_suffix(".xlsx"))
                .and_then(|v| v.parse().ok())
            {
                version = version.max(n);
            }
        }
    }
    let next = version.checked_add(1).ok_or("导出版本号超出范围")?;
    Ok(dir.join(if next == 1 {
        name.to_string()
    } else {
        format!("{stem}_V{next}.xlsx")
    }))
}

pub(crate) struct Pending(Option<PathBuf>);
impl Pending {
    pub(crate) fn finish(mut self) {
        self.0 = None;
    }
}
impl Drop for Pending {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = fs::remove_file(path);
        }
    }
}
pub(crate) fn write_checked(dest: &Path, bytes: &[u8]) -> Res<Pending> {
    let tmp = dest.with_file_name(format!(
        ".export-{}-{}.tmp",
        std::process::id(),
        chrono::Utc::now().timestamp_micros()
    ));
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&tmp)
        .map_err(|e| format!("无法创建导出文件，请检查目录权限。{e}"))?;
    let mut rollback = Pending(Some(tmp.clone()));
    let written = f.write_all(bytes).and_then(|_| f.sync_all());
    drop(f);
    written.map_err(|e| format!("写入失败，请检查可用空间后重试。{e}"))?;
    if blake3::hash(&fs::read(&tmp).map_err(err)?) != blake3::hash(bytes) {
        return Err("工作簿写入校验未通过，请重试".into());
    }
    project::publish(&tmp, dest).map_err(|e| format!("导出文件名已存在或被占用，请重试。{e}"))?;
    rollback.0 = Some(dest.to_owned());
    Ok(rollback)
}

#[test]
fn auto_versions_never_replace_files_or_publish_failed_writes() {
    let dir = std::env::temp_dir().join(format!(
        "bd-versions-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_micros()
    ));
    fs::create_dir(&dir).unwrap();
    let base = "银企对账数据_2026年11月_部分导出.xlsx";
    let first = next_name(&dir, base).unwrap();
    write_checked(&first, b"result 1").unwrap().finish();
    assert!(write_checked(&first, b"wrong").is_err());
    assert_eq!(fs::read(&first).unwrap(), b"result 1");
    for i in 2..=3 {
        let path = next_name(&dir, base).unwrap();
        assert!(path.ends_with(format!("银企对账数据_2026年11月_部分导出_V{i}.xlsx")));
        write_checked(&path, b"second").unwrap().finish();
    }
    let path = next_name(&dir, base).unwrap();
    drop(write_checked(&path, b"uncommitted").unwrap());
    assert!(!path.exists());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 3);
    for f in fs::read_dir(&dir).unwrap() {
        fs::remove_file(f.unwrap().path()).unwrap()
    }
    fs::remove_dir(&dir).unwrap();
}
