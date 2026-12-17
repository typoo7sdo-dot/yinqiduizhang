//! Lite exports only the approved rows, in the order supplied by the caller.
use super::Row;
use crate::{engine::Res, export::needs_text, matching::amount};
use chrono::NaiveDate;
use rust_xlsxwriter::{ExcelDateTime, Format, FormatAlign, Workbook, XlsxError};

const SHEET: &str = "银行对账单";

pub(super) fn workbook(rows: &[&Row]) -> Res<Vec<u8>> {
    if rows.is_empty() {
        return Err("暂无可导出的对账单记录".into());
    }
    if rows.len() > 1_048_575 {
        return Err("超过 Excel 工作表行数限制，请分批导出".into());
    }

    let mut account_width = 30;
    let mut balance_width = 24;
    for (i, row) in rows.iter().enumerate() {
        let invalid = |field: &str| format!("第 {} 条记录的{field}无效，请复核", i + 1);
        let account = row.account.trim();
        if account.is_empty()
            || account != row.account
            || account.starts_with(['=', '+', '-', '@'])
            || account.chars().any(char::is_control)
            || account.encode_utf16().count() > 32_767
        {
            return Err(invalid("账号"));
        }
        if row.balance.len() > 32_767
            || row.balance.trim() != row.balance
            || row
                .balance
                .split_once('.')
                .is_some_and(|(_, f)| f.len() > 28)
            || amount(&row.balance).is_none()
        {
            return Err(invalid("余额"));
        }
        if !NaiveDate::parse_from_str(&row.date, "%Y-%m-%d").is_ok_and(|d| {
            row.date.len() == 10 && row.date.as_str() >= "1900-01-01" && d.to_string() == row.date
        }) {
            return Err(invalid("日期"));
        }
        account_width = account_width.max(account.chars().count() + 5);
        balance_width = balance_width.max(row.balance.len() + 8);
    }
    render(rows, account_width.min(76), balance_width.min(50))
        .map_err(|e| format!("无法生成对账单 Excel，{e}"))
}

fn render(rows: &[&Row], account_width: usize, balance_width: usize) -> Result<Vec<u8>, XlsxError> {
    let mut book = Workbook::new();
    let sheet = book.add_worksheet();
    sheet
        .set_name(SHEET)?
        .set_tab_color(0x086858)
        .set_screen_gridlines(false)
        .set_default_row_height(23)
        .set_column_width(0, account_width as f64)?
        .set_column_width(1, balance_width as f64)?
        .set_column_width(2, 20)?
        .set_row_height(0, 29)?
        .set_freeze_panes(1, 0)?
        .autofilter(0, 0, rows.len() as u32, 2)?
        .set_portrait()
        .set_paper_size(9)
        .set_print_fit_to_pages(1, 0)
        .set_print_center_horizontally(true)
        .set_repeat_rows(0, 0)?
        .set_footer("&L&A&R&P / &N");

    let base = Format::new()
        .set_font_name("Microsoft YaHei")
        .set_font_size(10)
        .set_font_color(0x193935)
        .set_align(FormatAlign::VerticalCenter);
    let header = base
        .clone()
        .set_bold()
        .set_align(FormatAlign::Center)
        .set_font_color(0xFFFFFF)
        .set_background_color(0x086858);
    for (col, title) in ["账号", "余额", "日期"].iter().enumerate() {
        sheet.write_string_with_format(0, col as u16, *title, &header)?;
    }
    let styles = [base.clone(), base.set_background_color(0xEFF7F5)].map(|stripe| {
        let account = stripe
            .clone()
            .set_num_format("@")
            .set_align(FormatAlign::Left)
            .set_indent(1);
        let balance = stripe.clone().set_align(FormatAlign::Right).set_indent(1);
        let date = stripe
            .set_align(FormatAlign::Center)
            .set_num_format("yyyy-mm-dd");
        (account, balance, date)
    });
    for (i, row) in rows.iter().enumerate() {
        let y = i as u32 + 1;
        let (account, balance, date) = &styles[i % 2];
        let day = ExcelDateTime::parse_from_str(&row.date)?;
        sheet
            .write_string_with_format(y, 0, &row.account, account)?
            .write_date_with_format(y, 2, &day, date)?;

        // Excel has 15 significant digits. Keep the exact original string
        // when writing a number would change even one digit of the balance.
        let value = &row.balance;
        if let (false, Ok(v)) = (needs_text(value), value.parse::<f64>()) {
            let places = value.split_once('.').map_or(0, |(_, f)| f.len()).max(2);
            let pattern = format!("#,##0.{}", "0".repeat(places));
            let format = balance
                .clone()
                .set_num_format(format!("{pattern};[Red]-{pattern};{pattern}"));
            sheet.write_number_with_format(y, 1, v, &format)?;
        } else {
            sheet.write_string_with_format(y, 1, value, &balance.clone().set_num_format("@"))?;
        }
    }
    book.save_to_buffer()
}

#[cfg(test)]
mod tests {
    use super::*;
    use calamine::{Data, DataType, Reader, Xlsx};
    use std::io::Cursor;

    fn entry(account: &str, balance: &str, date: &str) -> Row {
        Row {
            account: account.into(),
            balance: balance.into(),
            date: date.into(),
            ..Default::default()
        }
    }

    #[test]
    fn exact_three_column_snapshot_preserves_dates_zero_and_long_accounts() {
        let a = entry("00000001234567890123", "-42.078", "2024-02-29");
        let b = entry("001002", "0.00", "2025-03-05");
        let c = entry("001003", "123456789012345.01", "2025-04-30");
        let bytes = workbook(&[&a, &b, &c]).unwrap();
        let mut book = Xlsx::new(Cursor::new(bytes)).unwrap();
        assert_eq!(book.sheet_names(), [SHEET]);
        assert!(book.worksheet_formula(SHEET).unwrap().is_empty());
        let range = book.worksheet_range(SHEET).unwrap();
        assert_eq!(range.get_size(), (4, 3));
        assert_eq!(range[(0, 0)], "账号");
        assert_eq!(range[(0, 1)], "余额");
        assert_eq!(range[(0, 2)], "日期");
        assert_eq!(range[(1, 0)], "00000001234567890123");
        assert_eq!(range[(1, 1)].as_f64(), Some(-42.078));
        assert_eq!(range[(2, 1)].as_f64(), Some(0.0));
        assert_eq!(range[(3, 1)], "123456789012345.01");
        let Data::DateTime(day) = &range[(1, 2)] else {
            panic!("截止日应为 Excel 日期");
        };
        let (y, m, d, ..) = day.to_ymd_hms_milli();
        assert_eq!((y, m, d), (2024, 2, 29));
    }

    #[test]
    fn rejects_invalid_or_incomplete_rows_before_writing() {
        assert!(workbook(&[]).is_err());
        let good = entry("001", "1", "2026-11-30");
        for account in ["", "   ", "=2+3", "@SUM(A1)", "00\n1"] {
            assert!(workbook(&[&entry(account, "1", &good.date)]).is_err());
        }
        for balance in ["", "-", "1e5", "NaN", "1,000.00", "=A2"] {
            assert!(workbook(&[&good, &entry("002", balance, &good.date)]).is_err());
        }
        for date in ["", "2026-2-03", "2026-02-29", "1900-02-29", "1899-12-31"] {
            assert!(workbook(&[&entry("002", "0", date)]).is_err());
        }
    }
}
