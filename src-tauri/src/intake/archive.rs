//! Stage a verified copy next to its destination, then publish it without
//! replacing any file. The caller owns the SQLite transaction and accepts
//! this batch only after COMMIT succeeds.
use super::*;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind},
    sync::atomic::{AtomicU64, Ordering},
};

pub(crate) fn extension(path: &Path) -> &str {
    path.extension().and_then(|s| s.to_str()).unwrap_or("")
}

fn source(path: &Path) -> Res<File> {
    project::relative(path.parent().ok_or("请输入完整的单据路径")?, path)?;
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.share_mode(1); // read sharing only during verification / copy
    }
    let file = opts
        .open(path)
        .map_err(|e| format!("无法读取原件 {}，{e}", path.display()))?;
    if !file.metadata().map_err(err)?.is_file() {
        return Err("请选择普通文件".into());
    }
    Ok(file)
}

pub(crate) fn digest(path: &Path) -> Res<String> {
    let mut input = source(path)?;
    let mut hasher = blake3::Hasher::new();
    io::copy(&mut input, &mut hasher).map_err(err)?;
    Ok(hasher.finalize().to_hex().to_string())
}

fn verify(path: &Path, hash: &str) -> Res<()> {
    if digest(path)? != hash {
        return Err("文件指纹不一致。「重新关联」只用于同一份原件。若已换新版，请在文件清单选择「替换文件」或「使用新版本」".into());
    }
    Ok(())
}

use crate::project::publish;

struct Pending(PathBuf);
impl Drop for Pending {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn stage_copy(dir: &Path, mut input: File, hash: &str) -> Res<Pending> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let name = format!(
        ".bankdesk-{}-{}-{}.part",
        std::process::id(),
        chrono::Utc::now().timestamp_micros(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    );
    let path = project::resolve(dir, &name)?;
    let mut output =
        File::create_new(&path).map_err(|e| format!("无法在项目中创建临时文件，{e}"))?;
    let temp = Pending(path);
    let result = io::copy(&mut input, &mut output).and_then(|_| output.sync_all());
    drop(output);
    result.map_err(|e| format!("无法写入项目，请检查磁盘空间和权限，{e}"))?;
    verify(&temp.0, hash)?;
    Ok(temp)
}

pub(super) struct Batch {
    root: PathBuf,
    month: PathBuf,
    reserved: HashSet<String>,
    created: Vec<(PathBuf, String)>,
    new_dirs: Vec<PathBuf>,
}

impl Batch {
    pub fn new(p: &Project, t: &Task, replacing: Option<usize>) -> Res<Self> {
        let month = project::month_dir(&p.root, &t.month)?;
        let reserved = t
            .docs
            .iter()
            .enumerate()
            .filter(|(index, d)| d.selected && Some(*index) != replacing)
            .map(|(_, d)| d.path.to_lowercase())
            .collect();
        Ok(Self {
            root: p.root.clone(),
            month,
            reserved,
            created: vec![],
            new_dirs: vec![],
        })
    }

    fn company_dir(&mut self, category: &str, company: Option<&str>) -> Res<PathBuf> {
        let dir = project::resolve(&self.month, category)?;
        let Some(company) = company else {
            return Ok(dir);
        };
        project::component(company)?;
        let path = project::resolve(&dir, company)?;
        match fs::create_dir(&path) {
            Ok(()) => self.new_dirs.push(path.clone()),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => (),
            Err(e) => return Err(format!("无法创建公司目录，{e}")),
        }
        project::resolve(&dir, company)?;
        if !path.is_dir() {
            return Err(format!("公司目录被同名文件占用（{company}）"));
        }
        Ok(path)
    }

    pub fn add(
        &mut self,
        path: &Path,
        hash: &str,
        category: &str,
        company: Option<&str>,
    ) -> Res<String> {
        let ext = extension(path);
        if !matches!(ext.to_ascii_lowercase().as_str(), "pdf" | "xlsx") {
            return Err("仅支持 PDF、XLSX 原件".into());
        }
        let input = source(path)?;
        let filename = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or("请核对文件名")?;
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or("请核对文件名")?;

        // Users may have placed files directly in a month's folders. Keep
        // their location, even when the user corrects an inferred company.
        let canonical = fs::canonicalize(path).map_err(err)?;
        if let Ok(suffix) = canonical.strip_prefix(fs::canonicalize(&self.month).map_err(err)?) {
            let allowed = if category == REGISTER {
                suffix.starts_with(REGISTER)
            } else {
                suffix.starts_with(BANK) || suffix.starts_with(FORM)
            };
            if allowed {
                let relative = project::relative(&self.root, &self.month.join(suffix))?;
                if self.reserved.contains(&relative.to_lowercase()) {
                    return Err(format!(
                        "原件位置已被其他记录使用，请先核对原始版本（{relative}）"
                    ));
                }
                verify(path, hash)?;
                self.reserved.insert(relative.to_lowercase());
                return Ok(relative);
            }
        }

        let dir = self.company_dir(category, company)?;
        let temp = stage_copy(&dir, input, hash)?;
        for index in 1..=10000 {
            let name = if index == 1 {
                filename.to_owned()
            } else {
                let suffix = format!(" ({index}).{ext}");
                let mut budget = 255 - suffix.encode_utf16().count();
                let short: String = stem
                    .chars()
                    .take_while(|c| {
                        let Some(left) = budget.checked_sub(c.len_utf16()) else {
                            return false;
                        };
                        budget = left;
                        true
                    })
                    .collect();
                format!("{short}{suffix}")
            };
            let dst = project::resolve(&dir, &name)?;
            let relative = project::relative(&self.root, &dst)?;
            if self.reserved.contains(&relative.to_lowercase()) {
                continue;
            }
            if dst.try_exists().map_err(err)? {
                if dst.is_file() && digest(&dst).as_deref() == Ok(hash) {
                    self.reserved.insert(relative.to_lowercase());
                    return Ok(relative);
                }
                continue;
            }
            match publish(&temp.0, &dst) {
                Ok(()) => {
                    self.created.push((dst, hash.into()));
                    self.reserved.insert(relative.to_lowercase());
                    return Ok(relative);
                }
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("归档未完成，无法保存 {relative}，{e}")),
            }
        }
        Err("同名文件过多，请调整文件名".into())
    }
    pub fn accept(mut self) {
        self.created.clear();
        self.new_dirs.clear();
    }
}

impl Drop for Batch {
    fn drop(&mut self) {
        for (path, hash) in self.created.iter().rev() {
            // Never remove preexisting files or a file the user has replaced.
            if project::relative(&self.root, path).is_ok() && verify(path, hash).is_ok() {
                let _ = fs::remove_file(path);
            }
        }
        for dir in self.new_dirs.iter().rev() {
            if project::relative(&self.root, dir).is_ok() {
                let _ = fs::remove_dir(dir);
            }
        }
    }
}
