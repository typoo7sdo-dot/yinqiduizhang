//! Separate, immutable reconciliation snapshot. A missing input must stay
//! missing, even when the matching engine has derived other values.
use crate::{
    export::needs_text,
    matching::{Check, WRONG},
};
use rust_decimal::Decimal;
use rust_xlsxwriter::{ExcelDateTime, Format, FormatAlign, Workbook, Worksheet, XlsxError};

const ID: [(&str, u16); 6] = [
    ("子公司", 20),
    ("银行", 22),
    ("账号", 29),
    ("币种", 10),
    ("日期", 16),
    ("对账状态", 18),
];
const EVIDENCE: [(&str, u16); 6] = [
    ("具体原因", 46),
    ("备注", 36),
    ("日记账来源", 40),
    ("银行对账单来源", 40),
    ("调节表来源", 40),
    ("调节项目依据", 53),
];
const VALUES: [&str; 13] = [
    "企业日记账余额",
    "银行对账单余额",
    "初始差额",
    "调节表银行余额",
    "企业加项（银行已收）",
    "企业减项（银行已付）",
    "银行加项（企业已收）",
    "银行减项（企业已付）",
    "表列企业调节后余额",
    "表列银行调节后余额",
    "复算企业调节后余额",
    "复算银行调节后余额",
    "复算后差额",
];

// Keep the original report columns in their established positions.
const ACTION_COL: u16 = (ID.len() + EVIDENCE.len() + VALUES.len()) as u16;

#[cfg(any(test, not(feature = "desktop")))]
pub fn workbook(rows: &[Check]) -> Result<Vec<u8>, String> {
    labeled_workbook(rows, "")
}
pub fn labeled_workbook(rows: &[Check], scope_label: &str) -> Result<Vec<u8>, String> {
    if rows.is_empty() {
        return Err("暂无可导出的对账结果".into());
    }
    if rows.len() > 1_048_574 {
        return Err("对账结果超出 Excel 工作表行数限制，请分批导出".into());
    }
    let exceptions = rows.iter().filter(|r| !r.passed()).count();
    let mut book = Workbook::new();
    for issues_only in [false, true] {
        render(
            book.add_worksheet(),
            rows,
            exceptions,
            issues_only,
            scope_label,
        )
        .map_err(|e| format!("无法写入对账结果，{e}"))?;
    }
    book.save_to_buffer()
        .map_err(|e| format!("无法生成对账文件，{e}"))
}

fn base() -> Format {
    Format::new()
        .set_font_name("Microsoft YaHei")
        .set_font_size(10)
        .set_font_color(0x19354C)
        .set_align(FormatAlign::VerticalCenter)
}

fn heading(color: u32) -> Format {
    base()
        .set_bold()
        .set_background_color(color)
        .set_font_color(0xFFFFFF)
        .set_align(FormatAlign::Center)
}

fn amounts(r: &Check) -> [&str; 13] {
    let adj = |i: usize| r.adjustments.get(i).map_or("", String::as_str);
    [
        &r.journal,
        &r.statement,
        &r.initial_diff,
        &r.form_bank,
        adj(0),
        adj(1),
        adj(2),
        adj(3),
        &r.adjusted_book,
        &r.adjusted_bank,
        &r.calc_book,
        &r.calc_bank,
        &r.final_diff,
    ]
}

fn evidence(r: &Check) -> [&str; 5] {
    let reason = if !r.passed() && r.reason.trim().is_empty() {
        "未提供具体原因，请对照来源复核"
    } else {
        &r.reason
    };
    [
        reason,
        &r.note,
        &r.journal_source,
        &r.bank_source,
        &r.form_source,
    ]
}

fn write_amount(
    sheet: &mut Worksheet,
    row: u32,
    col: u16,
    value: &str,
    style: &Format,
) -> Result<(), XlsxError> {
    if value.is_empty() {
        sheet.write_blank(row, col, style)?;
    } else if let (Ok(_), Ok(n), false) = (
        Decimal::from_str_exact(value),
        value.parse::<f64>(),
        needs_text(value),
    ) {
        let places = value
            .split_once('.')
            .map_or(0, |(_, d)| d.len())
            .clamp(2, 28);
        let pattern = format!("#,##0.{}", "0".repeat(places));
        let fmt = style
            .clone()
            .set_num_format(format!("{pattern};[Red]-{pattern};{pattern}"));
        sheet.write_number_with_format(row, col, n, &fmt)?;
    } else {
        // Includes source dashes and amounts that would lose digits in Excel.
        sheet.write_string_with_format(row, col, value, &style.clone().set_num_format("@"))?;
    }
    Ok(())
}

fn render(
    sheet: &mut Worksheet,
    rows: &[Check],
    exceptions: usize,
    issues_only: bool,
    scope_label: &str,
) -> Result<(), XlsxError> {
    let total = rows.len();
    // The same data accompanies each exception. Move its evidence next to
    // the identifying fields so reviewers need not scroll through 13 amounts.
    let (name, color, summary, values, notes) = if issues_only {
        let summary = if exceptions == 0 {
            "本次对账无异常".to_owned()
        } else {
            format!("异常清单    {exceptions} 条待核实    共 {total} 条记录")
        };
        ("异常清单", 0xA5461D, summary, 12u16, 6u16)
    } else {
        let summary = format!(
            "对账结果    共 {total} 条    通过 {} 条    异常 {exceptions} 条",
            total - exceptions
        );
        ("对账结果", 0x106552, summary, 6u16, 19u16)
    };
    let summary = if scope_label.is_empty() {
        summary
    } else {
        format!("{summary}\n{scope_label}")
    };
    sheet
        .set_name(name)?
        .set_tab_color(color)
        .set_screen_gridlines(false)
        .set_freeze_panes(2, 3)?
        .set_repeat_rows(0, 1)?
        .set_repeat_columns(0, 2)?
        .set_landscape()
        .set_paper_size(8)
        .set_print_fit_to_pages(2, 0)
        .set_footer("&L&A&R&P / &N")
        .set_row_height(0, if scope_label.is_empty() { 30 } else { 46 })?
        .set_row_height(1, 25)?;
    let title = heading(color)
        .set_align(FormatAlign::Left)
        .set_text_wrap()
        .set_indent(1)
        .set_font_size(11);
    let evidence_header = heading(0x435F74);
    let amount_header = heading(0x076867);
    let diff_header = heading(0x304A77);
    sheet
        .merge_range(0, 0, 0, 5, &summary, &title)?
        .set_column_width(ACTION_COL, 42)?
        .write_string_with_format(0, ACTION_COL, "后续处理", &evidence_header)?
        .write_string_with_format(1, ACTION_COL, "建议操作", &evidence_header)?
        .merge_range(
            0,
            notes,
            0,
            notes + 5,
            "核对依据与原件位置",
            &evidence_header,
        )?
        .merge_range(
            0,
            values,
            0,
            values + 3,
            "原币余额    差额 = 企业方 − 银行方",
            &amount_header,
        )?
        .merge_range(
            0,
            values + 4,
            0,
            values + 7,
            "调节项目    空白表示未知，横杠按原文保留",
            &amount_header,
        )?
        .merge_range(
            0,
            values + 8,
            0,
            values + 12,
            "表列金额与独立复算结果",
            &diff_header,
        )?;
    let id_header = heading(color);
    for (start, labels, fmt) in [
        (0, &ID[..], &id_header),
        (notes, &EVIDENCE[..], &evidence_header),
    ] {
        for (i, &(label, width)) in labels.iter().enumerate() {
            let col = start + i as u16;
            sheet
                .set_column_width(col, width as f64)?
                .write_string_with_format(1, col, label, fmt)?;
        }
    }
    let mut widths = [25usize; 13];
    for (i, label) in VALUES.iter().enumerate() {
        let fmt = if matches!(i, 2 | 12) {
            &diff_header
        } else {
            &amount_header
        };
        sheet.write_string_with_format(1, values + i as u16, *label, fmt)?;
    }
    let stripes = [base(), base().set_background_color(0xF1F6FA)];
    let ok = base()
        .set_bold()
        .set_align(FormatAlign::Center)
        .set_background_color(0xDEF3E8)
        .set_font_color(0x10664A);
    let warn = base()
        .set_bold()
        .set_align(FormatAlign::Center)
        .set_background_color(0xFFF0D8)
        .set_font_color(0x944900);
    let fail = base()
        .set_bold()
        .set_align(FormatAlign::Center)
        .set_background_color(0xFCE5E3)
        .set_font_color(0xA52624);
    let mut row = 2;
    for r in rows.iter().filter(|r| !issues_only || !r.passed()) {
        let accounts = if r.combined_accounts.is_empty() {
            r.account.clone()
        } else {
            r.combined_accounts.join(" + ")
        };
        let bg = &stripes[row as usize % 2];
        let wrap = bg.clone().set_text_wrap();
        let center = bg.clone().set_align(FormatAlign::Center);
        let account = bg
            .clone()
            .set_num_format("@")
            .set_align(FormatAlign::Left)
            .set_text_wrap();
        let status = if r.passed() {
            &ok
        } else if r.status == WRONG {
            &fail
        } else {
            &warn
        };
        sheet
            .write_string_with_format(row, 0, &r.company, &wrap)?
            .write_string_with_format(row, 1, &r.bank, &wrap)?
            .write_string_with_format(row, 2, &accounts, &account)?
            .write_string_with_format(row, 3, &r.currency, &center)?
            .write_string_with_format(row, 5, &r.status, status)?
            .write_string_with_format(row, ACTION_COL, r.next_action.label(), &wrap)?;
        if let Ok(date) = ExcelDateTime::parse_from_str(&r.date) {
            sheet.write_date_with_format(row, 4, &date, &center.set_num_format("yyyy-mm-dd"))?;
        } else {
            sheet.write_string_with_format(row, 4, &r.date, &center)?;
        }
        let right = bg.clone().set_align(FormatAlign::Right).set_indent(1);
        let emphasized = right.clone().set_bold().set_background_color(0xE8F0FA);
        for (i, value) in amounts(r).into_iter().enumerate() {
            let fmt = if matches!(i, 2 | 12) {
                &emphasized
            } else {
                &right
            };
            widths[i] = widths[i].max(value.len() + value.len() / 3 + 5);
            write_amount(sheet, row, values + i as u16, value, fmt)?;
        }
        // Estimate wrapped line count using wide CJK characters as two units.
        let mut height = r.combined_accounts.len().max(1);
        let detail = r
            .verified
            .then_some("调节项目已人工确认")
            .into_iter()
            .chain(
                r.evidence
                    .iter()
                    .map(String::as_str)
                    .filter(|s| !s.trim().is_empty()),
            )
            .collect::<Vec<_>>()
            .join("\n");
        for (i, text) in evidence(r).into_iter().chain([detail.as_str()]).enumerate() {
            let lines = text
                .lines()
                .map(|s| {
                    let n: usize = s.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum();
                    n.div_ceil(EVIDENCE[i].1 as usize - 4).max(1)
                })
                .sum::<usize>();
            height = height.max(lines);
            sheet.write_string_with_format(row, notes + i as u16, text, &wrap)?;
        }
        sheet.set_row_height(row, (height.min(20) * 17 + 8) as f64)?;
        row += 1;
    }
    for (i, width) in widths.iter().enumerate() {
        sheet.set_column_width(values + i as u16, (*width).min(55) as f64)?;
    }
    if row > 2 {
        sheet.autofilter(1, 0, row - 1, ACTION_COL)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matching::NextAction;
    use calamine::{Data, DataType, Reader, Xlsx};
    use std::io::Cursor;

    #[test]
    fn exception_list_includes_sources_and_preserves_exact_cells() {
        let rows = [
            Check {
                status: "余额一致".into(),
                next_action: NextAction::Done,
                ..Default::default()
            },
            Check {
                account: "00000001234567890123".into(),
                date: "2024-02-29".into(),
                status: "调节不符".into(),
                reason: "复算后差额不为零".into(),
                note: "=1+1".into(),
                evidence: vec!["企业方减项未填写".into()],
                verified: true,
                journal_source: "账簿 A5".into(),
                bank_source: "流水第 3 页".into(),
                form_source: "调节表第 1 页".into(),
                journal: "123456789012345.01".into(),
                statement: "0".into(),
                initial_diff: "-10.205".into(),
                form_bank: "4".into(),
                adjustments: vec!["1".into(), "".into(), "-".into(), "0".into()],
                adjusted_book: "20".into(),
                adjusted_bank: "30".into(),
                calc_book: "25".into(),
                calc_bank: "31".into(),
                final_diff: "-6".into(),
                ..Default::default()
            },
            Check {
                status: "调节后相符".into(),
                next_action: NextAction::Done,
                ..Default::default()
            },
            Check {
                status: "待人工确认".into(),
                next_action: NextAction::Journal,
                ..Default::default()
            },
        ];
        let mut xlsx = Xlsx::new(Cursor::new(workbook(&rows).unwrap())).unwrap();
        assert_eq!(xlsx.sheet_names(), ["对账结果", "异常清单"]);
        let all = xlsx.worksheet_range("对账结果").unwrap();
        assert_eq!(all.get_size(), (6, 26));
        assert_eq!(all[(1, 25)], "建议操作");
        assert_eq!(all[(2, 25)], "无需处理");
        assert_eq!(all[(3, 25)], "核查差异原因及调节依据");
        assert_eq!(all[(4, 25)], "无需处理");
        assert_eq!(all[(5, 25)], "补录企业日记账余额");
        assert_eq!(all[(3, 2)], "00000001234567890123");
        assert!(matches!(all[(3, 4)], Data::DateTime(_)));
        assert_eq!(all[(3, 6)], "123456789012345.01");
        assert_eq!(all[(3, 7)].as_f64(), Some(0.0));
        assert_eq!(all[(3, 8)].as_f64(), Some(-10.205));
        assert_eq!(all[(3, 9)].as_f64(), Some(4.0));
        assert_eq!(all[(3, 10)].as_f64(), Some(1.0));
        assert_eq!(all[(3, 11)], Data::Empty);
        assert_eq!(all[(3, 12)], "-");
        assert_eq!(all[(3, 13)].as_f64(), Some(0.0));
        for (i, value) in [20., 30., 25., 31., -6.].into_iter().enumerate() {
            assert_eq!(all[(3, 14 + i)].as_f64(), Some(value));
        }
        let issues = xlsx.worksheet_range("异常清单").unwrap();
        assert_eq!(issues.get_size(), (4, 26));
        assert_eq!(issues[(1, 25)], "建议操作");
        assert_eq!(issues[(2, 25)], all[(3, 25)]);
        assert_eq!(issues[(3, 25)], all[(5, 25)]);
        assert_eq!(issues[(2, 5)], "调节不符");
        assert_eq!(issues[(3, 5)], "待人工确认");
        for (i, value) in [
            "复算后差额不为零",
            "=1+1",
            "账簿 A5",
            "流水第 3 页",
            "调节表第 1 页",
        ]
        .iter()
        .enumerate()
        {
            assert_eq!(issues[(2, 6 + i)], *value);
        }
        assert_eq!(issues[(2, 11)], "调节项目已人工确认\n企业方减项未填写");
        assert_eq!(issues[(2, 24)].as_f64(), Some(-6.0));
        assert!(xlsx.worksheet_formula("异常清单").unwrap().is_empty());
    }

    #[test]
    fn all_pass_keeps_an_empty_exception_sheet() {
        assert!(workbook(&[]).is_err());
        let rows = [Check {
            status: "余额一致".into(),
            next_action: NextAction::Done,
            ..Default::default()
        }];
        let mut book = Xlsx::new(Cursor::new(workbook(&rows).unwrap())).unwrap();
        let issues = book.worksheet_range("异常清单").unwrap();
        assert_eq!(issues.get_size(), (2, 26));
        assert_eq!(issues[(1, 25)], "建议操作");
        assert_eq!(issues[(0, 0)], "本次对账无异常");
        let label = "2026-11 · 按已收到材料初核，范围未核定";
        let mut preview = Xlsx::new(Cursor::new(labeled_workbook(&rows, label).unwrap())).unwrap();
        for name in ["对账结果", "异常清单"] {
            let sheet = preview.worksheet_range(name).unwrap();
            assert!(sheet[(0, 0)].to_string().ends_with(label));
        }
    }
}
