//! Lite exports only the approved rows, in the order supplied by the caller.
use super::{Account, Row};
use crate::{engine::Res, export::needs_text, matching::amount};
use chrono::NaiveDate;
use rust_xlsxwriter::{ExcelDateTime, Format, FormatAlign, Workbook, Worksheet, XlsxError};
use std::collections::HashMap;

const SHEET: &str = "银行对账单";

pub(super) fn workbook(rows: &[&Row]) -> Res<Vec<u8>> {
    statement(rows, None)
}

// The optional six-column report must use exactly the same date, amount and
// text-account checks as the original four-column export.
pub(super) fn statement(rows: &[&Row], details: Option<&[Account]>) -> Res<Vec<u8>> {
    if rows.is_empty() {
        return Err("暂无可导出的对账单记录".into());
    }
    if rows.len() > 1_048_575 {
        return Err("超过 Excel 工作表行数限制，请分批导出".into());
    }

    let mut bank_width = 24;
    let mut account_width = 30;
    let mut balance_width = 24;
    for (i, row) in rows.iter().enumerate() {
        let invalid = |field: &str| format!("第 {} 条记录的{field}无效，请复核", i + 1);
        if super::bank_name(&row.bank).as_deref() != Ok(row.bank.as_str()) {
            return Err(invalid("开户行"));
        }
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
        let width = row
            .bank
            .chars()
            .map(|c| if c.is_ascii() { 1 } else { 2 })
            .sum::<usize>();
        bank_width = bank_width.max(width + 5);
        account_width = account_width.max(account.chars().count() + 5);
        balance_width = balance_width.max(row.balance.len() + 8);
    }
    render(
        rows,
        details,
        bank_width.min(65),
        account_width.min(76),
        balance_width.min(50),
    )
    .map_err(|e| format!("无法生成对账单 Excel，{e}"))
}

pub(super) fn table<'a>(
    book: &'a mut Workbook,
    name: &str,
    columns: &[(&str, usize)],
    num_rows: usize,
) -> Result<(&'a mut Worksheet, [Format; 2]), XlsxError> {
    let sheet = book.add_worksheet();
    sheet
        .set_name(name)?
        .set_tab_color(0x086858)
        .set_screen_gridlines(false)
        .set_default_row_height(23)
        .set_row_height(0, 29)?
        .set_freeze_panes(1, 0)?
        .set_landscape()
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
    for (col, &(title, width)) in columns.iter().enumerate() {
        sheet
            .set_column_width(col as u16, width as f64)?
            .write_string_with_format(0, col as u16, title, &header)?;
    }
    if num_rows > 0 {
        sheet.autofilter(0, 0, num_rows as u32, columns.len() as u16 - 1)?;
    }
    Ok((sheet, [base.clone(), base.set_background_color(0xEFF7F5)]))
}

fn render(
    rows: &[&Row],
    details: Option<&[Account]>,
    bank_width: usize,
    account_width: usize,
    balance_width: usize,
) -> Result<Vec<u8>, XlsxError> {
    let mut book = Workbook::new();
    let bank = ("开户行", bank_width);
    let number = ("账号", account_width);
    let balance = ("余额", balance_width);
    let date = ("日期", 20);
    let (sheet, stripes) = if details.is_some() {
        table(
            &mut book,
            "对账单明细",
            &[("开户单位", 40), bank, number, ("币种", 12), balance, date],
            rows.len(),
        )?
    } else {
        table(&mut book, SHEET, &[bank, number, balance, date], rows.len())?
    };
    let accounts: HashMap<_, _> = details
        .unwrap_or_default()
        .iter()
        .map(|a| (a.id.as_str(), a))
        .collect();
    let bank_col = if details.is_some() { 1 } else { 0 };
    let balance_col = if details.is_some() { 4 } else { 2 };
    let styles = stripes.map(|stripe| {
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
        if details.is_some() {
            let known = accounts.get(row.matched.as_str());
            let company = known.map_or(row.company.as_str(), |a| a.company.as_str());
            let currency = if row.currency.is_empty() {
                known.map_or("", |a| a.currency.as_str())
            } else {
                &row.currency
            };
            sheet
                .write_string_with_format(y, 0, company, account)?
                .write_string_with_format(y, 3, currency, account)?;
        }
        sheet
            .write_string_with_format(y, bank_col, &row.bank, account)?
            .write_string_with_format(y, bank_col + 1, &row.account, account)?
            .write_date_with_format(y, balance_col + 1, &day, date)?;

        // Excel has 15 significant digits. Keep the exact original string
        // when writing a number would change even one digit of the balance.
        let value = &row.balance;
        if let (false, Ok(v)) = (needs_text(value), value.parse::<f64>()) {
            let places = value.split_once('.').map_or(0, |(_, f)| f.len()).max(2);
            let pattern = format!("#,##0.{}", "0".repeat(places));
            let format = balance
                .clone()
                .set_num_format(format!("{pattern};[Red]-{pattern};{pattern}"));
            sheet.write_number_with_format(y, balance_col, v, &format)?;
        } else {
            sheet.write_string_with_format(
                y,
                balance_col,
                value,
                &balance.clone().set_num_format("@"),
            )?;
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
    fn four_columns_preserve_bank_names_blanks_dates_zero_and_long_accounts() {
        let mut a = entry("00000001234567890123", "-42.078", "2024-02-29");
        a.bank = "中国农业银行".into();
        let b = entry("001002", "0.00", "2025-03-05");
        let c = entry("001003", "123456789012345.01", "2025-04-30");
        let bytes = workbook(&[&a, &b, &c]).unwrap();
        let mut book = Xlsx::new(Cursor::new(bytes)).unwrap();
        assert_eq!(book.sheet_names(), [SHEET]);
        assert!(book.worksheet_formula(SHEET).unwrap().is_empty());
        let range = book.worksheet_range(SHEET).unwrap();
        assert_eq!(range.get_size(), (4, 4));
        assert_eq!(range[(0, 0)], "开户行");
        assert_eq!(range[(0, 1)], "账号");
        assert_eq!(range[(0, 2)], "余额");
        assert_eq!(range[(0, 3)], "日期");
        assert_eq!(range[(1, 0)], "中国农业银行");
        assert!(range[(2, 0)].is_empty());
        assert_eq!(range[(1, 1)], "00000001234567890123");
        assert_eq!(range[(1, 2)].as_f64(), Some(-42.078));
        assert_eq!(range[(2, 2)].as_f64(), Some(0.0));
        assert_eq!(range[(3, 2)], "123456789012345.01");
        let Data::DateTime(day) = &range[(1, 3)] else {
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
