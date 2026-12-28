use crate::*;
pub mod append;
use calamine::{Data, Reader, Xlsx};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Cursor, Read, Write},
    path::Path,
};
pub type Res<T> = Result<T, String>;
pub fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
pub fn bytes(d: &Doc) -> Res<Vec<u8>> {
    let b = fs::read(&d.path).map_err(|e| format!("请检查原文件路径或访问权限：{e}"))?;
    if blake3::hash(&b).to_hex().as_str() != d.hash {
        return Err("文件已变更，请重新导入".into());
    }
    Ok(b)
}
#[cfg(not(feature = "desktop"))]
pub fn discover(root: &Path) -> Res<Vec<Doc>> {
    use std::collections::HashSet;
    let mut out = vec![];
    let mut seen = HashSet::new();
    for ent in walkdir::WalkDir::new(root)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| {
            let s = e.file_name().to_string_lossy();
            !(e.depth() > 0
                && (s.starts_with('.')
                    || (e.file_type().is_dir()
                        && e.path().join(".bankdesk/project.json").is_file())
                    || matches!(
                        s.as_ref(),
                        "bank-reconciliation"
                            | "node_modules"
                            | "target"
                            | "output"
                            | "dist"
                            | "导出结果"
                    )))
        })
    {
        let ent = ent.map_err(err)?;
        let p = ent.path();
        let name = ent.file_name().to_string_lossy();
        if !ent.file_type().is_file()
            || name.starts_with("~$")
            || name.starts_with("银企对账数据_")
            || name.starts_with("银企对账结果_")
        {
            continue;
        }
        let ext = p
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        if !matches!(ext.as_str(), "pdf" | "xlsx") {
            continue;
        }
        let path = p.to_string_lossy().to_string();
        let company = p
            .parent()
            .and_then(Path::file_name)
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let kind = if path.contains("调节表") || ext == "xlsx" {
            "form"
        } else {
            "bank"
        }
        .to_owned();
        let mut d = Doc {
            company,
            path,
            kind,
            selected: true,
            ..Doc::default()
        };
        match fs::read(p) {
            Ok(b) => {
                d.hash = blake3::hash(&b).to_hex().to_string();
                if !seen.insert(d.hash.clone()) {
                    d.selected = false;
                    d.error = "内容完全重复，默认跳过".into()
                }
            }
            Err(e) => {
                d.error = err(e);
                d.selected = false
            }
        }
        out.push(d)
    }
    if out.is_empty() {
        return Err("没有找到 PDF 或 XLSX，请选择包含原件的文件夹".into());
    }
    Ok(out)
}
#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Pages {
    #[cfg(feature = "lite")]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ocr_profiles: Vec<(usize, String)>,
    pub texts: Vec<String>,
    pub sheets: Vec<String>,
    pub scanned: Vec<usize>,
    pub warnings: Vec<(usize, String)>,
}
pub fn excel(b: &[u8]) -> Res<Pages> {
    let mut book = Xlsx::new(Cursor::new(b)).map_err(err)?;
    let mut out = Pages::default();
    for (i, s) in book.sheet_names().iter().enumerate() {
        let range = book.worksheet_range(s).map_err(err)?;
        if range.get_size().0.saturating_mul(range.get_size().1) > 2_000_000 {
            return Err("工作表范围过大，请缩小有效区域".into());
        }
        #[cfg(feature = "lite")]
        if crate::lite::numeric_account(&range) {
            out.warnings.push((
                i + 1,
                "账号单元格使用数字格式，前导零或长账号末位可能丢失，请对照银行原件确认".into(),
            ));
        }
        let mut text = String::new();
        if let Some((r, c)) = range.start() {
            for _ in 0..r.min(1000) {
                text.push('\n')
            }
            for row in range.rows() {
                for _ in 0..c.min(200) {
                    text.push('\t')
                }
                for cell in row {
                    let value = match cell {
                        Data::DateTime(d) => {
                            let (y, m, d, ..) = d.to_ymd_hms_milli();
                            format!("{y}-{m:02}-{d:02}")
                        }
                        _ => cell.to_string(),
                    };
                    text.push_str(&value.replace(['\r', '\n', '\t'], " "));
                    text.push('\t')
                }
                text.push('\n')
            }
        }
        if let Ok(f) = book.worksheet_formula(s) {
            if f.cells().any(|(y, x, v)| {
                let (r, c) = f.start().unwrap_or_default();
                !v.is_empty()
                    && matches!(
                        range.get_value((r + y as u32, c + x as u32)),
                        None | Some(Data::Empty | Data::Error(_))
                    )
            }) {
                out.warnings
                    .push((i + 1, "公式缓存缺失或错误，请核实原表".into()))
            }
        }
        out.sheets.push(s.clone());
        out.texts.push(text);
    }
    Ok(out)
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Reading,
    Ocr,
    Saving,
}

/// The worker emits page numbers only. Original text stays in the final result.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Progress {
    pub stage: Stage,
    pub page: usize,
    pub total: usize,
}

pub fn extract(d: &Doc, resources: &Path) -> Res<Pages> {
    extract_reporting(d, resources, |_| {})
}

pub(crate) fn extract_reporting(
    d: &Doc,
    resources: &Path,
    mut report: impl FnMut(Progress),
) -> Res<Pages> {
    let b = bytes(d)?;
    #[cfg(feature = "lite")]
    if crate::lite::is_html(&d.path) {
        return Ok(Pages {
            texts: vec![crate::lite::html_text(&b)?],
            ..Default::default()
        });
    }
    if d.path.to_lowercase().ends_with(".xlsx") {
        return excel(&b);
    }
    let mut out = Pages::default();
    let ocr_dir = resources.join("ocr");
    out.texts = pdf::read_counted(resources, &b, None, |page, p, total| {
        report(Progress {
            stage: Stage::Reading,
            page: p,
            total,
        });
        let raw = page.text(d.kind == "bank")?;
        #[cfg(feature = "lite")]
        let digits = raw
            .chars()
            .filter(|c| crate::lite::scripts::is_digit(*c))
            .take(5)
            .count();
        #[cfg(not(feature = "lite"))]
        let digits = raw.chars().filter(char::is_ascii_digit).count();
        if digits >= 5 && !raw.contains('\u{fffd}') {
            return Ok(raw);
        }
        out.scanned.push(p);
        report(Progress {
            stage: Stage::Ocr,
            page: p,
            total,
        });
        #[cfg(feature = "lite")]
        let result = {
            let profile = crate::lite::scripts::profile(&d.ocr_profile)?;
            let result = page
                .render(200.)
                .and_then(|image| ocr_engine::recognize_profile(&image, &ocr_dir, profile));
            if profile != "auto" {
                match &result {
                    Err(e) => return Err(format!("第 {p} 页使用指定模型失败，已保留原结果。{e}")),
                    Ok((s, _)) if s.trim().is_empty() => {
                        return Err(format!("第 {p} 页指定模型未读到文字，已保留原结果"))
                    }
                    _ => {}
                }
            }
            result.map(|(s, model)| {
                if !s.trim().is_empty() {
                    out.ocr_profiles.push((p, model));
                }
                s
            })
        };
        #[cfg(not(feature = "lite"))]
        let result = page
            .render(200.)
            .and_then(|image| ocr::recognize(&image, &ocr_dir));
        match result {
            Ok(s) if !s.trim().is_empty() => Ok(s),
            other => {
                out.warnings
                    .push((p, other.err().unwrap_or_else(|| "OCR 未找到文字".into())));
                Ok(raw)
            }
        }
    })?;
    Ok(out)
}
pub fn rows(doc: &mut Doc, idx: usize, month: &str, pg: Res<Pages>, rules: &Rules) -> Vec<Record> {
    doc.done = true;
    doc.error.clear();
    let mut records = vec![];
    let mut warnings = vec![];
    match pg {
        Ok(p) => {
            doc.count = p.texts.len();
            doc.sheets = p.sheets;
            doc.scanned = p.scanned;
            warnings = p.warnings;
            if !p.texts.is_empty() {
                records = if doc.kind == "bank" {
                    bank::parse(&p.texts, month)
                } else {
                    forms::parse(&p.texts, month)
                };
            }
        }
        Err(e) => doc.error = e,
    }
    if records.is_empty() {
        records.push(Record {
            page: 1,
            end_page: doc.count.max(1),
            issues: vec![if doc.error.is_empty() {
                "未定位表单，请人工补录".into()
            } else {
                doc.error.clone()
            }],
            ..Default::default()
        })
    }
    let name = Path::new(&doc.path)
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    let date_label =
        regex::Regex::new(r"(20\d\d)[年._-]?(0[1-9]|1[0-2])(?:月|\.|[^0-9]|$)").unwrap();
    for (i, r) in records.iter_mut().enumerate() {
        r.source = idx;
        r.id = format!("{idx}:{i}");
        r.page = r.page.max(1);
        r.end_page = r.end_page.max(r.page);
        r.amounts
            .resize(if doc.kind == "bank" { 1 } else { 4 }, String::new());
        r.raw_account = r.account.clone();
        r.dash = r
            .amounts
            .iter()
            .enumerate()
            .filter(|(_, x)| *x == "-")
            .map(|(i, _)| i)
            .collect();
        if doc.scanned.iter().any(|p| *p >= r.page && *p <= r.end_page) {
            r.issues.push("扫描件，请对照原件核实数字及页序".into())
        }
        for (p, msg) in &warnings {
            if (r.page..=r.end_page).contains(p) {
                r.issues.push(format!("第 {p} 页：{msg}"))
            }
        }
        if let Some(c) = date_label.captures(&name) {
            if format!("{}-{}", &c[1], &c[2]) != month {
                r.issues.push("文件名月份与任务月份不符".into())
            }
        }
        r.apply(doc, rules, month)
    }
    records
}
pub fn worker(progress: bool) {
    let result = (|| -> Res<Pages> {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s).map_err(err)?;
        let (d, dir): (Doc, PathBuf) = serde_json::from_str(&s).map_err(err)?;
        if progress {
            // Records terminated by LF are telemetry. The final Ok/Err JSON is
            // written without LF, just like the original single-result protocol.
            let mut out = std::io::stdout().lock();
            extract_reporting(&d, &dir, |event| {
                if let Ok(line) = serde_json::to_string(&event) {
                    let _ = writeln!(out, "{line}").and_then(|_| out.flush());
                }
            })
        } else {
            extract(&d, &dir)
        }
    })();
    let _ = std::io::stdout().write_all(&serde_json::to_vec(&result).unwrap());
}
#[cfg(not(feature = "desktop"))]
pub fn audit(root: &Path, month: &str) -> Res<()> {
    month_end(month)?;
    let resources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../resources");
    let mut task = Task {
        month: month.into(),
        docs: discover(root)?,
        ..Default::default()
    };
    let mut page_count = 0;
    for (idx, d) in task.docs.iter_mut().enumerate() {
        let parsed = extract(d, &resources);
        let recs = rows(d, idx, month, parsed, &Rules::default());
        page_count += d.count;
        println!(
            "{} {}: {} pages, {} OCR, {} records, {} ready, {}",
            idx,
            d.company,
            d.count,
            d.scanned.len(),
            recs.len(),
            recs.iter().filter(|r| r.ready()).count(),
            d.error
        );
        task.rows.extend(recs)
    }
    task.conflicts();
    let checks = matching::reconcile(&task);
    for state in [
        matching::OK,
        matching::BALANCED,
        matching::WRONG,
        matching::MANUAL,
    ] {
        println!(
            "{} {}",
            state,
            checks.iter().filter(|c| c.status == state).count()
        );
    }
    if let Some(path) = std::env::var_os("BANKDESK_REPORT_XLSX") {
        let data = report::workbook(&checks)?;
        let mut f = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(path)
            .map_err(err)?;
        f.write_all(&data).map_err(err)?;
    }
    println!(
        "Total: {} docs {page_count} pages/sheets {} records {} ready {} conflicts",
        task.docs.len(),
        task.rows.len(),
        task.rows.iter().filter(|r| r.ready()).count(),
        task.rows.iter().filter(|r| !r.conflict.is_empty()).count()
    );
    Ok(())
}
