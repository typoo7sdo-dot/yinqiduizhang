//! Build a local XLSX snapshot without reading source files or writing paths.
use crate::{Record, Task};
use rust_decimal::Decimal;
use rust_xlsxwriter::{ExcelDateTime, Format, FormatAlign, Workbook, Worksheet, XlsxError};
use std::collections::HashSet;

const HEADERS: [&str; 4] = ["账号", "币种", "日期", "期末余额"];
const SECTIONS: [&str; 4] = [
    "一、企业账面余额",
    "二、银行对账单余额",
    "三、企业调节后余额",
    "四、银行调节后余额",
];

/// Both the export dialog and the writer use the same precision decision.
/// Explicit blanks are separate from zero. Invalid amounts fail Record::errors.
pub fn needs_text(value: &str) -> bool {
    let Ok(decimal) = Decimal::from_str_exact(value) else {
        return false;
    };
    if decimal.normalize().mantissa().unsigned_abs() >= 1_000_000_000_000_000 {
        return true;
    }
    let restored = value
        .parse::<f64>()
        .ok()
        .and_then(|v| Decimal::from_str_exact(&v.to_string()).ok());
    restored != Some(decimal)
}

pub fn workbook(task: &Task) -> Result<Vec<u8>, String> {
    let mut bank = Vec::new();
    let mut form = Vec::new();
    let mut seen = HashSet::new();
    for r in task.rows.iter().filter(|r| r.ready()) {
        let doc = task.docs.get(r.source).ok_or("待导出记录缺少原件索引")?;
        if doc.pending_replace {
            continue;
        }
        let errors = r.validate(crate::scope::valid_cutoff(task, r), &doc.kind);
        if !errors.is_empty() {
            return Err(format!(
                "第 {} 页数据未通过导出校验，{}",
                r.page,
                errors.join("、")
            ));
        }
        if r.account.chars().any(char::is_control) {
            return Err(format!("第 {} 页账号含有控制字符，请复核", r.page));
        }
        // Four columns omit company and bank, so prevent ambiguous duplicate keys
        // even if an older task did not have conflict metadata.
        if !seen.insert((&doc.kind, crate::model::norm(&r.account), &r.currency)) {
            return Err("存在重复的账号和币种，请先解决冲突".into());
        }
        match doc.kind.as_str() {
            "bank" => bank.push(r),
            "form" => form.push(r),
            _ => return Err("无法识别待导出记录的原件类型".into()),
        }
    }
    if bank.is_empty() && form.is_empty() {
        return Err("暂无可导出的已通过记录".into());
    }
    if bank.len() > 1_048_575 || form.len() > (1_048_576 - 11) / 4 {
        return Err("数据超出 Excel 工作表行数限制，请分批导出".into());
    }
    for rows in [&mut bank, &mut form] {
        rows.sort_by_key(|r| {
            (
                &task.docs[r.source].company,
                &r.bank,
                &r.account,
                &r.currency,
            )
        });
    }
    render(&bank, &form).map_err(|e| format!("无法生成 Excel 文件，{e}"))
}

fn base() -> Format {
    Format::new()
        .set_font_name("Microsoft YaHei")
        .set_font_size(10)
        .set_font_color(0x19354C)
        .set_align(FormatAlign::VerticalCenter)
}

fn setup(sheet: &mut Worksheet, name: &str, color: u32, rows: &[&Record]) -> Result<(), XlsxError> {
    let account_width = rows
        .iter()
        .map(|r| r.account.chars().count() + 5)
        .max()
        .unwrap_or(0)
        .clamp(30, 64);
    let amount_width = rows
        .iter()
        .flat_map(|r| &r.amounts)
        .map(|s| s.len() + 6)
        .max()
        .unwrap_or(0)
        .clamp(26, 45);
    sheet
        .set_name(name)?
        .set_tab_color(color)
        .set_screen_gridlines(false)
        .set_default_row_height(21)
        .set_column_width(0, account_width as f64)?
        .set_column_width(1, 13)?
        .set_column_width(2, 19)?
        .set_column_width(3, amount_width as f64)?
        .set_portrait()
        .set_paper_size(9)
        .set_margins(0.35, 0.35, 0.6, 0.6, 0.25, 0.25)
        .set_print_fit_to_pages(1, 0)
        .set_print_center_horizontally(true)
        .set_footer("&L&A&R&P / &N");
    Ok(())
}

fn block(
    sheet: &mut Worksheet,
    rows: &[&Record],
    header_row: u32,
    amount_index: usize,
    header: &Format,
) -> Result<(), XlsxError> {
    sheet.set_row_height(header_row, 25)?;
    for (col, text) in HEADERS.into_iter().enumerate() {
        sheet.write_string_with_format(header_row, col as u16, text, header)?;
    }
    let stripe = [base(), base().set_background_color(0xF0F6FA)];
    for (i, r) in rows.iter().enumerate() {
        let row = header_row + 1 + i as u32;
        let bg = &stripe[i % 2];
        let account = bg
            .clone()
            .set_num_format("@")
            .set_align(FormatAlign::Left)
            .set_indent(1);
        let center = bg.clone().set_align(FormatAlign::Center);
        let date = ExcelDateTime::parse_from_str(&r.date)?;
        // Typed strings keep leading zeros, URLs and formula-like text literal.
        sheet
            .write_string_with_format(row, 0, &r.account, &account)?
            .write_string_with_format(row, 1, &r.currency, &center)?
            .write_date_with_format(row, 2, &date, &center.set_num_format("yyyy-mm-dd"))?;
        let value = &r.amounts[amount_index];
        let right = bg.clone().set_align(FormatAlign::Right).set_indent(1);
        if value.is_empty() {
            sheet.write_blank(row, 3, &right)?;
        } else if let (false, Ok(number)) = (needs_text(value), value.parse::<f64>()) {
            let scale = value
                .split_once('.')
                .map_or(0, |(_, frac)| frac.len())
                .max(2);
            let pattern = format!("#,##0.{}", "0".repeat(scale));
            let format = right.set_num_format(format!("{pattern};[Red]-{pattern};{pattern}"));
            sheet.write_number_with_format(row, 3, number, &format)?;
        } else {
            sheet.write_string_with_format(row, 3, value, &right.set_num_format("@"))?;
        }
    }
    Ok(())
}

fn render(bank: &[&Record], form: &[&Record]) -> Result<Vec<u8>, XlsxError> {
    let mut book = Workbook::new();
    let sheet = book.add_worksheet();
    setup(sheet, "银行对账单", 0x005BAC, bank)?;
    let header = base().set_bold().set_align(FormatAlign::Center);
    let blue = header
        .clone()
        .set_font_color(0xFFFFFF)
        .set_background_color(0x005BAC);
    block(sheet, bank, 0, 0, &blue)?;
    sheet.set_freeze_panes(1, 0)?.set_repeat_rows(0, 0)?;
    if !bank.is_empty() {
        sheet.autofilter(0, 0, bank.len() as u32, 3)?;
    }

    // Reuse exactly the same ordered slice for every section, including blanks.
    let sheet = book.add_worksheet();
    setup(sheet, "银行余额调节表", 0x087B7A, form)?;
    let title = base()
        .set_bold()
        .set_font_size(11)
        .set_font_color(0xFFFFFF)
        .set_align(FormatAlign::Left)
        .set_indent(1);
    let columns = header.set_background_color(0xDFEAF3);
    for (i, label) in SECTIONS.into_iter().enumerate() {
        let row = i as u32 * (form.len() as u32 + 3);
        let fill = if i % 2 == 0 { 0x123F68 } else { 0x086C6B };
        sheet.set_row_height(row, 28)?.merge_range(
            row,
            0,
            row,
            3,
            label,
            &title.clone().set_background_color(fill),
        )?;
        block(sheet, form, row + 1, i, &columns)?;
    }
    book.save_to_buffer()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Doc;
    use calamine::{Data, DataType, Reader, Xlsx};
    use std::io::Cursor;

    fn entry(source: usize, account: &str, values: &[&str]) -> Record {
        Record {
            source,
            account: account.into(),
            currency: "USD".into(),
            date: "2024-02-29".into(),
            amounts: values.iter().map(|s| s.to_string()).collect(),
            blanks: values.iter().map(|s| s.is_empty()).collect(),
            state: "confirmed".into(),
            ..Default::default()
        }
    }

    fn task(rows: Vec<Record>) -> Task {
        Task {
            month: "2024-02".into(),
            docs: ["bank", "form"]
                .into_iter()
                .map(|k| Doc {
                    kind: k.into(),
                    ..Default::default()
                })
                .collect(),
            rows,
            ..Default::default()
        }
    }

    #[test]
    fn snapshot_keeps_types_filters_conflicts_and_aligns_empty_values() {
        let mut pending = entry(0, "pending", &["1"]);
        pending.state = "pending".into();
        let mut conflict = entry(1, "duplicate", &["0"; 4]);
        conflict.conflict.push("other".into());
        let mut automatic = entry(0, "00000001234567890123", &["-42.078"]);
        automatic.state = "auto".into();
        let bytes = workbook(&task(vec![
            pending,
            conflict,
            automatic,
            entry(0, "=2+3", &["123456789012345.01"]),
            entry(1, "00002", &["1", "2", "3", "4"]),
            entry(1, "00001", &["", "0", "-1", "2"]),
        ]))
        .unwrap();
        let mut xlsx = Xlsx::new(Cursor::new(bytes)).unwrap();
        assert_eq!(xlsx.sheet_names(), ["银行对账单", "银行余额调节表"]);
        let bank = xlsx.worksheet_range("银行对账单").unwrap();
        assert_eq!(bank.get_size(), (3, 4));
        assert_eq!(bank[(1, 0)], "00000001234567890123");
        assert!(matches!(bank[(1, 2)], Data::DateTime(_)));
        assert_eq!(bank[(1, 3)].as_f64(), Some(-42.078));
        assert_eq!(bank[(2, 0)], "=2+3");
        assert_eq!(bank[(2, 3)], "123456789012345.01");
        assert!(xlsx.worksheet_formula("银行对账单").unwrap().is_empty());
        let form = xlsx.worksheet_range("银行余额调节表").unwrap();
        assert_eq!(form.get_size(), (19, 4));
        for (i, label) in SECTIONS.iter().enumerate() {
            let row = i * 5;
            assert_eq!(form[(row, 0)], *label);
            assert_eq!(form[(row + 1, 3)], "期末余额");
            assert_eq!(form[(row + 2, 0)], "00001");
            assert_eq!(form[(row + 3, 0)], "00002");
            assert_eq!(form[(row + 3, 3)].as_f64(), Some((i + 1) as f64));
        }
        assert_eq!(form[(2, 3)], Data::Empty);
        assert_eq!(form[(7, 3)].as_f64(), Some(0.0));
    }

    #[test]
    fn aborts_with_invalid_ready_rows() {
        assert!(workbook(&task(vec![])).is_err());
        assert!(workbook(&task(vec![entry(0, "01", &["-"])])).is_err());
        assert!(workbook(&task(vec![entry(1, "01", &["13"])])).is_err());
        assert!(workbook(&task(vec![
            entry(0, "01", &["12"]),
            entry(0, "01", &["13"])
        ]))
        .is_err());
    }

    #[test]
    fn precision_threshold_ignores_fractional_trailing_zeros() {
        for value in [
            "0",
            "-0.01000",
            "999999999999999.00",
            "0.0000000123456789012345",
        ] {
            assert!(!needs_text(value));
        }
        for value in [
            "-1000000000000001",
            "12345678901234.56",
            "0.00000001234567890123456",
        ] {
            assert!(needs_text(value));
        }
    }
}
