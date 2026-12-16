use super::*;
use crate::project::OUTPUT;
use std::fs;
use walkdir::{DirEntry, WalkDir};

fn allowed_dir(entry: &DirEntry) -> bool {
    if !entry.file_type().is_dir() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if fs::symlink_metadata(entry.path()).is_ok_and(|m| m.file_attributes() & 0x400 != 0) {
            return false;
        }
    }
    let name = entry.file_name().to_string_lossy();
    !name.starts_with('.')
        && !matches!(
            name.as_ref(),
            REGISTER
                | OUTPUT
                | "账户台账"
                | "项目备份"
                | "导出结果"
                | "bank-reconciliation"
                | "node_modules"
                | "target"
                | "dist"
                | "output"
        )
        && !entry.path().join(".bankdesk/project.json").is_file()
}

fn kind_from_path(path: &Path) -> &'static str {
    for part in path.ancestors().filter_map(|p| p.file_name()?.to_str()) {
        if part.contains("调节表") {
            return "form";
        }
        if part.contains("对账单") {
            return "bank";
        }
    }
    if archive::extension(path).eq_ignore_ascii_case("xlsx") {
        "form"
    } else {
        "bank"
    }
}

fn collect(base: &Path, kind: Option<&str>, out: &mut Vec<Doc>) -> Res<()> {
    let walker = WalkDir::new(base)
        .follow_links(false)
        .follow_root_links(false)
        .sort_by_file_name();
    for entry in walker.into_iter().filter_entry(allowed_dir) {
        let entry = entry.map_err(|e| format!("无法读取所选目录，{e}"))?;
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy();
        if name.starts_with('.')
            || name.starts_with("~$")
            || name.starts_with("银企对账数据_")
            || name.starts_with("银企对账结果_")
            || !matches!(
                archive::extension(path).to_ascii_lowercase().as_str(),
                "pdf" | "xlsx"
            )
        {
            continue;
        }
        let parent = path
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .unwrap_or("");
        let company = match parent {
            BANK | FORM | "银行对账单" | "对账单" | "银行余额调节表" | "余额调节表" | "调节表" => {
                ""
            }
            company => company,
        };
        let mut doc = Doc {
            path: path.to_str().ok_or("文件路径编码无效")?.to_owned(),
            company: company.to_string(),
            kind: kind.unwrap_or_else(|| kind_from_path(path)).to_owned(),
            selected: true,
            ..Default::default()
        };
        match archive::digest(path) {
            Ok(hash) => doc.hash = hash,
            Err(e) => {
                doc.selected = false;
                doc.error = e;
            }
        }
        out.push(doc);
    }
    Ok(())
}

/// None deliberately scans only the two input trees of the current period.
/// Choosing a project or its active year manually has the same narrow scope.
pub fn preview(p: &Project, t: &Task, paths: Option<Vec<PathBuf>>) -> Res<Vec<Doc>> {
    let month = project::month_dir(&p.root, &t.month)?;
    let bank = month.join(BANK);
    let form = month.join(FORM);
    let root = fs::canonicalize(&p.root).map_err(err)?;
    let bank_path = fs::canonicalize(&bank).map_err(err)?;
    let form_path = fs::canonicalize(&form).map_err(err)?;
    let mut out = vec![];
    for path in paths.unwrap_or_else(|| vec![bank.clone(), form.clone()]) {
        if !path.is_absolute() {
            return Err("请选择单据或目录的完整路径".into());
        }
        // Validate the user-selected root before walking it. The scanner must
        // not follow a junction into another project or a network location.
        if let Some(parent) = path.parent() {
            project::relative(parent, &path)?;
        } else {
            return Err("请选择包含本次单据的文件夹".into());
        }
        let absolute =
            fs::canonicalize(&path).map_err(|e| format!("无法读取 {}，{e}", path.display()))?;
        if !absolute.starts_with(&root) {
            collect(&path, None, &mut out)?;
        } else if absolute.starts_with(&bank_path) {
            collect(&path, Some("bank"), &mut out)?;
        } else if absolute.starts_with(&form_path) {
            collect(&path, Some("form"), &mut out)?;
        } else if bank_path.starts_with(&absolute) && form_path.starts_with(&absolute) {
            collect(&bank, Some("bank"), &mut out)?;
            collect(&form, Some("form"), &mut out)?;
        } else {
            return Err("请选择本月的银行对账单或余额调节表，账户台账请从账户清单导入".into());
        }
    }
    let originals: std::collections::HashMap<_, _> = t
        .docs
        .iter()
        .filter(|d| d.selected)
        .map(|d| {
            (
                p.root
                    .join(&d.path)
                    .to_string_lossy()
                    .replace('\\', "/")
                    .to_lowercase(),
                &d.hash,
            )
        })
        .collect();
    for d in &mut out {
        let key = d.path.replace('\\', "/").to_lowercase();
        if d.selected && originals.get(&key).is_some_and(|old| **old != d.hash) {
            d.selected = false;
            d.error = "原件位置已被使用，内容发生变化。请先重新关联原件，新版本另存后再导入".into();
        }
    }
    Ok(append::mark_duplicates(t, out))
}
