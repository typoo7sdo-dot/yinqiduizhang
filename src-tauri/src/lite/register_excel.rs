//! XLSX for the project register and monthly reports. A preview contains
//! proposed changes only. Library validates its revision and source at commit.
use super::{bank_id, output, Account, Action, Collection, Row};
use crate::{
    engine::{err, Res},
    norm,
};
use calamine::{Data, Reader, Xlsx};
use rust_xlsxwriter::{DataValidation, Format, Workbook, Worksheet};
use std::{collections::HashMap, io::Cursor};

#[derive(serde::Serialize, Clone, Debug)]
pub(crate) struct ImportLine {
    pub line: usize,
    pub kind: String,
    pub reason: String,
    pub account: Account,
    pub current: Option<Account>,
}

const COLUMNS: [(&str, usize); 11] = [
    ("开户单位", 40),
    ("单位简称", 20),
    ("开户行", 30),
    ("银行账号", 35),
    ("币种", 12),
    ("账户状态", 16),
    ("备注", 35),
    ("其他账号", 48),
    ("来源", 16),
    ("首次发现月份", 20),
    ("最近收件月份", 20),
];

fn write_row(
    sheet: &mut Worksheet,
    styles: &[Format; 2],
    index: usize,
    values: &[&str],
) -> Res<()> {
    for (col, value) in values.iter().enumerate() {
        sheet
            .write_string_with_format(index as u32 + 1, col as u16, *value, &styles[index % 2])
            .map_err(err)?;
    }
    Ok(())
}

pub(super) fn template() -> Res<Vec<u8>> {
    account_sheet(&[], true)
}

pub(super) fn ledger(accounts: &[Account]) -> Res<Vec<u8>> {
    account_sheet(accounts, false)
}

fn account_sheet(accounts: &[Account], blank: bool) -> Res<Vec<u8>> {
    let mut book = Workbook::new();
    let headers = if blank { &COLUMNS[..8] } else { &COLUMNS[..] };
    let (sheet, stripes) =
        output::table(&mut book, "账户台账", headers, accounts.len()).map_err(err)?;
    // Excel's built-in Text format also preserves leading zeros typed into
    // the initially empty rows, before an account is ever imported.
    let styles = stripes.map(|s| s.set_num_format_index(49).set_indent(1));
    sheet.set_screen_gridlines(blank);
    sheet.set_column_format(3, &styles[0]).map_err(err)?;
    let state = DataValidation::new()
        .allow_list_strings(&["正常", "已销户"])
        .map_err(err)?
        .set_input_title("账户状态")
        .map_err(err)?
        .set_input_message("新账户留空即为正常。已有账户留空沿用原状态。")
        .map_err(err)?;
    sheet
        .add_data_validation(1, 5, 1_048_575, 5, &state)
        .map_err(err)?;
    for (col, msg) in [
        (0, "请填公司正式名称。暂时留空可以先建档，之后补全。"),
        (2, "必填。请填写银行名称。"),
        (3, "必填。请输入文本账号，保留前导零。请勿使用公式或掩码。"),
        (4, "必填。请使用三位字母代码，例如 CNY、USD 或 GHS。"),
    ] {
        let tip = DataValidation::new().set_input_message(msg).map_err(err)?;
        sheet
            .add_data_validation(1, col, 1_048_575, col, &tip)
            .map_err(err)?;
    }
    for (i, a) in accounts.iter().enumerate() {
        write_row(
            sheet,
            &styles,
            i,
            &[
                &a.company,
                &a.short_name,
                &a.bank,
                &a.account,
                &a.currency,
                if a.closed { "已销户" } else { "正常" },
                &a.note,
                &a.aliases.join("；"),
                &a.source,
                &a.first_month,
                &a.last_month,
            ],
        )?;
    }
    book.save_to_buffer().map_err(err)
}

pub(super) fn details(rows: &[&Row], accounts: &[Account]) -> Res<Vec<u8>> {
    output::statement(rows, Some(accounts))
}

pub(super) fn checklist(rows: &[Collection], accounts: &[Account]) -> Res<Vec<u8>> {
    let map: HashMap<_, _> = accounts.iter().map(|a| (a.id.as_str(), a)).collect();
    let mut book = Workbook::new();
    let (sheet, stripes) = output::table(
        &mut book,
        "月度收件清单",
        &[
            ("开户单位", 40),
            ("开户行", 30),
            ("账号", 35),
            ("币种", 12),
            ("应收情况", 16),
            ("收件状态", 16),
            ("复核情况", 16),
            ("异常原因", 58),
            ("月末核实", 20),
        ],
        rows.len(),
    )
    .map_err(err)?;
    let styles = stripes.map(|s| s.set_num_format("@").set_indent(1));
    for (i, row) in rows.iter().enumerate() {
        let a = map
            .get(row.account_id.as_str())
            .ok_or("收件清单中存在无效账户，请刷新")?;
        write_row(
            sheet,
            &styles,
            i,
            &[
                &a.company,
                &a.bank,
                &a.account,
                &a.currency,
                if row.expected {
                    "本月应收"
                } else {
                    "本月不收"
                },
                if row.received {
                    "已收到"
                } else if row.expected {
                    "未收到"
                } else {
                    "—"
                },
                if row.pending {
                    "待复核"
                } else if row.received {
                    "已完成"
                } else {
                    "—"
                },
                &row.reason,
                &row.month_end,
            ],
        )?;
    }
    book.save_to_buffer().map_err(err)
}

fn column(v: &Data) -> Option<usize> {
    Some(match norm(&v.to_string()).trim_end_matches([':', '：']) {
        "开户单位" | "开户单位名称" | "子公司" | "子公司名称" | "公司" | "公司名称"
        | "单位名称" | "户名" | "账户名称" | "COMPANY" | "ACCOUNTNAME" | "ACCOUNTHOLDER" => {
            0
        }
        "单位简称" | "公司简称" | "简称" | "SHORTNAME" | "ALIAS" => 1,
        "银行" | "开户行" | "开户银行" | "银行名称" | "开户行名称" | "BANK" | "BANKNAME" => {
            2
        }
        "银行账号"
        | "银行帐号"
        | "银行账户"
        | "账户号码"
        | "账号"
        | "帐号"
        | "本地账号"
        | "本地收付款账号"
        | "ACCOUNT"
        | "ACCOUNTNO"
        | "ACCOUNTNO."
        | "ACCOUNTNUMBER" => 3,
        "币种" | "货币" | "币种代码" | "币别" | "CURRENCY" | "CCY" => 4,
        "账户状态" | "账号状态" | "状态" | "是否销户" | "STATUS" | "ACCOUNTSTATUS" => {
            5
        }
        "其他账号" | "账号别名" | "ALTERNATEACCOUNTS" | "IBAN" | "清算账号" => 7,
        "备注" | "说明" | "NOTE" | "NOTES" | "REMARK" | "REMARKS" => 6,
        _ => return None,
    })
}

fn read_row(cells: [&Data; 8], formula: bool) -> Res<(Account, bool)> {
    if formula {
        return Err("台账字段含公式，请核实后粘贴为值".into());
    }
    if !matches!(cells[3], Data::String(_)) {
        return Err("银行账号必须为文本，请按原件核实前导零和完整位数后重填".into());
    }
    if cells
        .iter()
        .any(|v| !matches!(v, Data::String(_) | Data::Empty))
    {
        return Err("请使用文本填写台账信息，检查错误值或特殊格式".into());
    }
    let status = norm(&cells[5].to_string());
    let closed = match status.as_str() {
        "" | "正常" | "启用" | "在用" | "未销户" | "否" | "ACTIVE" | "OPEN" => false,
        "已销户" | "销户" | "注销" | "已注销" | "是" | "CLOSED" => true,
        _ => return Err("账户状态请填正常或已销户".into()),
    };
    let currency = norm(&cells[4].to_string());
    if currency.len() != 3 || !currency.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err("请填写三位字母币种代码".into());
    }
    let mut a = Action {
        company: cells[0].to_string(),
        short_name: cells[1].to_string(),
        bank: cells[2].to_string(),
        account: cells[3].to_string(),
        currency,
        closed,
        note: cells[6].to_string(),
        aliases: cells[7]
            .to_string()
            .split(['；', ';', '，', ',', '\n'])
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
            .collect(),
        ..Default::default()
    }
    .info()?;
    if a.bank.is_empty() {
        return Err("请填写开户行".into());
    }
    if norm(&a.account).starts_with("XX") {
        return Err("账号疑似被遮挡，请核实完整账号。若确以 XX 开头，请手工建档".into());
    }
    a.source = "Excel 导入".into();
    Ok((a, !status.is_empty()))
}

// Keep the project's bank display name, aliases, spelling of the account
// number, provenance and month metadata. Only named changes can override data.
fn classify(
    line: usize,
    incoming: Account,
    has_status: bool,
    matches: &[&Account],
) -> Res<ImportLine> {
    let mut exact = matches
        .iter()
        .filter(|a| a.matches_bank(&incoming.bank) && norm(&a.currency) == incoming.currency);
    let Some(&current) = exact.next() else {
        if matches.iter().any(|a| {
            (a.origin().is_empty() || a.matches_bank(&incoming.bank))
                && (a.currency.is_empty() || norm(&a.currency) == incoming.currency)
        }) {
            return Err("台账有同号账户缺开户行或币种，请先补全再导入".into());
        }
        let reason = if incoming.company.is_empty() {
            "新增，待补单位"
        } else {
            "新账户"
        };
        return Ok(ImportLine {
            line,
            kind: "new".into(),
            reason: reason.into(),
            account: incoming,
            current: None,
        });
    };
    if exact.next().is_some() {
        return Err("台账存在多个匹配账户，请先核实".into());
    }
    let mut account = current.clone();
    let mut changes = vec![];
    let mut overwrite = false;
    for (title, old, new) in [
        ("开户单位", &mut account.company, incoming.company),
        ("单位简称", &mut account.short_name, incoming.short_name),
        ("备注", &mut account.note, incoming.note),
    ] {
        if !new.is_empty() && new != *old {
            overwrite |= !old.is_empty();
            *old = new;
            changes.push(title);
        }
    }
    if !incoming.aliases.is_empty() && incoming.aliases != current.aliases {
        overwrite |= !current.aliases.is_empty();
        account.aliases = incoming.aliases;
        changes.push("其他账号");
    }
    if has_status && incoming.closed != current.closed {
        account.closed = incoming.closed;
        changes.push("账户状态");
        overwrite = true;
    }
    let (kind, reason) = if changes.is_empty() {
        ("duplicate", "台账已有该账户，信息无变化".to_string())
    } else if overwrite {
        ("conflict", format!("确认后修改{}", changes.join("、")))
    } else {
        ("fill", format!("补充{}", changes.join("、")))
    };
    Ok(ImportLine {
        line,
        kind: kind.into(),
        reason,
        account,
        current: Some(current.clone()),
    })
}

pub(super) fn preview(bytes: &[u8], accounts: &[Account]) -> Res<Vec<ImportLine>> {
    let mut book =
        Xlsx::new(Cursor::new(bytes)).map_err(|_| "无法读取台账，请选择未加密的 XLSX 文件")?;
    let names = book.sheet_names();
    let [name] = names.as_slice() else {
        return Err("请仅保留一张账户台账工作表，再重新导入".into());
    };
    let sheet = book.worksheet_range(name).map_err(err)?;
    let formulas = book.worksheet_formula(name).map_err(err)?;
    let (top, left) = sheet.start().unwrap_or_default();
    let mut by_number = HashMap::<String, Vec<&Account>>::new();
    for account in accounts {
        by_number
            .entry(norm(&account.account))
            .or_default()
            .push(account);
    }
    let mut header: Option<[Option<usize>; 8]> = None;
    let mut lines = Vec::<ImportLine>::new();
    let mut groups = HashMap::<_, Vec<usize>>::new();
    for (index, row) in sheet.rows().enumerate() {
        let y = top + index as u32;
        let line = y as usize + 1;
        let is_formula = |j: usize| {
            formulas
                .get_value((y, left + j as u32))
                .is_some_and(|s| !s.is_empty())
        };
        let Some(cols) = header else {
            let mut cols = [None; 8];
            let mut repeated = false;
            for (j, v) in row.iter().enumerate() {
                if let Some(k) = column(v) {
                    repeated |= cols[k].replace(j).is_some();
                }
            }
            if cols[2..=4].iter().all(Option::is_some) {
                if repeated || cols.iter().flatten().copied().any(is_formula) {
                    return Err(format!(
                        "第 {line} 行表头含重复字段或公式，请保留一套纯文本台账列"
                    ));
                }
                header = Some(cols);
            }
            continue;
        };
        let has_formula = cols.iter().flatten().copied().any(is_formula);
        let cells = cols.map(|col| col.and_then(|i| row.get(i)).unwrap_or(&Data::Empty));
        if !has_formula && cells.iter().all(|v| v.to_string().trim().is_empty()) {
            continue;
        }
        let result = read_row(cells, has_formula).and_then(|(a, has_status)| {
            let candidates = by_number
                .get(&norm(&a.account))
                .map_or(&[][..], Vec::as_slice);
            classify(line, a, has_status, candidates)
        });
        match result {
            Ok(item) => {
                let a = &item.account;
                // Existing accounts may be referred to by either bank name.
                let key = (bank_id(&a.bank), norm(&a.account), norm(&a.currency));
                groups.entry(key).or_default().push(lines.len());
                lines.push(item);
            }
            Err(reason) => lines.push(ImportLine {
                line,
                kind: "invalid".into(),
                reason,
                current: None,
                account: Account {
                    company: cells[0].to_string(),
                    short_name: cells[1].to_string(),
                    bank: cells[2].to_string(),
                    account: cells[3].to_string(),
                    currency: cells[4].to_string(),
                    note: cells[6].to_string(),
                    aliases: cells[7]
                        .to_string()
                        .split(['；', ';', '，', ',', '\n'])
                        .map(str::trim)
                        .filter(|v| !v.is_empty())
                        .map(str::to_owned)
                        .collect(),
                    ..Default::default()
                },
            }),
        }
    }
    if header.is_none() {
        return Err("未找到账户台账表头，请提供开户行、银行账号和币种三列".into());
    }
    if lines.is_empty() {
        return Err("账户台账中没有数据行，请填写后重新导入".into());
    }
    // Do not arbitrarily pick a winner when two input lines disagree. Only
    // identical proposals may be folded into the first occurrence.
    for ids in groups.values().filter(|ids| ids.len() > 1) {
        let first = &lines[ids[0]];
        let first_line = first.line;
        let conflict = ids
            .iter()
            .skip(1)
            .any(|&i| lines[i].account != first.account);
        let affected = if conflict { &ids[..] } else { &ids[1..] };
        for &i in affected {
            let item = &mut lines[i];
            if conflict {
                item.kind = "invalid".into();
                item.reason = "表内同一账户信息不一致，请合并为一行后重试".into();
            } else {
                item.kind = "duplicate".into();
                item.reason = format!("与表内第 {first_line} 行相同");
            }
        }
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use calamine::DataType;

    fn account() -> Account {
        Account {
            id: "1".into(),
            account: "00000000001234567890".into(),
            bank: "示例银行".into(),
            origin_bank: "ECOBANK".into(),
            currency: "GHS".into(),
            source: "手工新增".into(),
            first_month: "2026-10".into(),
            last_month: "2026-11".into(),
            note: "=literal".into(),
            closed: true,
            ..Default::default()
        }
    }

    fn sheet(bytes: Vec<u8>, name: &str) -> calamine::Range<Data> {
        let mut book = Xlsx::new(Cursor::new(bytes)).unwrap();
        assert_eq!(book.sheet_names(), [name]);
        assert!(book.worksheet_formula(name).unwrap().is_empty());
        book.worksheet_range(name).unwrap()
    }

    #[test]
    fn template_and_ledger_round_trip() {
        let bytes = template().unwrap();
        let blank = sheet(bytes.clone(), "账户台账");
        assert_eq!(blank.get_size(), (1, 8));
        for (i, (title, _)) in COLUMNS[..8].iter().enumerate() {
            assert_eq!(blank[(0, i)], *title);
        }
        assert!(preview(&bytes, &[]).is_err());
        if let Some(path) = std::env::var_os("BANKDESK_LITE_TEMPLATE") {
            std::fs::write(path, &bytes).unwrap();
        }
        let mut old = account();
        old.aliases = vec!["TEST123456".into(), "00005888".into()];
        let accounts = [old.clone()];
        let bytes = ledger(&accounts).unwrap();
        let data = sheet(bytes.clone(), "账户台账");
        assert_eq!(data.get_size(), (2, 11));
        assert_eq!(data[(1, 3)], old.account.as_str());
        assert_eq!(data[(1, 5)], "已销户");
        assert_eq!(data[(1, 6)], "=literal");
        assert_eq!(data[(1, 10)], "2026-11");
        let line = &preview(&bytes, &accounts).unwrap()[0];
        assert_eq!(line.kind, "duplicate");
        assert_eq!(line.account, old);
        let new = &preview(&bytes, &[]).unwrap()[0];
        assert!(new.account.id.is_empty() && new.account.closed);
        assert_eq!(new.kind, "new");
        assert_eq!(new.account.source, "Excel 导入");
        assert!(new.account.first_month.is_empty() && new.account.last_month.is_empty());
    }

    #[test]
    fn aliases_preserve_manual_data_and_require_approval_for_conflicts() {
        let existing = account();
        let mut book = Workbook::new();
        let sheet = book.add_worksheet();
        sheet
            .write_row(
                2,
                1,
                ["Account No.", "银行", "币别", "子公司", "简称", "状态"],
            )
            .unwrap();
        sheet
            .write_row(
                3,
                1,
                [
                    existing.account.as_str(),
                    "ECO",
                    "ghs",
                    "示例有限公司",
                    "示例",
                    "",
                ],
            )
            .unwrap();
        let bytes = book.save_to_buffer().unwrap();
        let filled = &preview(&bytes, std::slice::from_ref(&existing)).unwrap()[0];
        assert_eq!((&*filled.kind, filled.line), ("fill", 4));
        let mut expected = existing.clone();
        expected.company = "示例有限公司".into();
        expected.short_name = "示例".into();
        assert_eq!(filled.account, expected);
        assert_eq!(filled.current.as_ref(), Some(&existing));
        let mut protected = existing.clone();
        protected.company = "另一家公司".into();
        let replacement = &preview(&bytes, &[protected]).unwrap()[0];
        assert_eq!(replacement.kind, "conflict");
        assert_eq!(replacement.account, expected);
        let activated = Account {
            closed: false,
            ..expected.clone()
        };
        let changes = preview(&ledger(&[activated]).unwrap(), &[expected]).unwrap();
        assert_eq!(changes[0].kind, "conflict");
        assert!(!changes[0].account.closed);
        assert!(changes[0].reason.contains("账户状态"));
    }

    #[test]
    fn invalid_cells_are_reported_without_accepting_rounded_accounts_or_formula_results() {
        let mut book = Workbook::new();
        let sheet = book.add_worksheet();
        sheet
            .write_row(1, 2, ["账号", "银行", "币种", "状态"])
            .unwrap();
        for i in 2..=7 {
            sheet
                .write_row(i, 2, ["000123456", "示例银行", "CNY", "正常"])
                .unwrap();
        }
        sheet.write_number(2, 2, 123456.0).unwrap();
        sheet.write_formula(3, 3, "=A1").unwrap();
        sheet.write_string(4, 2, "123**456").unwrap();
        sheet.write_blank(5, 4, &Format::new()).unwrap();
        sheet.write_string(6, 5, "未明确").unwrap();
        let lines = preview(&book.save_to_buffer().unwrap(), &[]).unwrap();
        assert_eq!(lines.len(), 6);
        assert!(lines[..5].iter().all(|l| l.kind == "invalid"), "{lines:#?}");
        assert!(lines[0].reason.contains("文本"));
        assert!(lines[1].reason.contains("公式"));
        assert_eq!(lines[5].kind, "new");
        assert_eq!(lines[5].account.account, "000123456");
        book.add_worksheet();
        assert!(preview(&book.save_to_buffer().unwrap(), &[]).is_err());
    }

    #[test]
    fn conflicting_rows_in_one_file_are_never_auto_merged() {
        let a = account();
        let mut b = a.clone();
        b.company = "分公司".into();
        let other = Account {
            currency: "USD".into(),
            ..a.clone()
        };
        let same = preview(&ledger(&[a.clone(), a.clone(), other]).unwrap(), &[]).unwrap();
        assert_eq!(
            same.iter().map(|l| l.kind.as_str()).collect::<Vec<_>>(),
            ["new", "duplicate", "new"]
        );
        let diff = preview(&ledger(&[a.clone(), a, b]).unwrap(), &[]).unwrap();
        assert!(diff.iter().all(|l| l.kind == "invalid"));
        let mut book = Workbook::new();
        book.add_worksheet()
            .write_row(0, 0, ["账号", "本地账号", "银行", "币种"])
            .unwrap();
        assert!(preview(&book.save_to_buffer().unwrap(), &[])
            .unwrap_err()
            .contains("重复"));
    }

    #[test]
    fn reports_use_account_id_and_real_date_and_keep_exact_amounts() {
        let account = Account {
            company: "示例公司".into(),
            ..account()
        };
        let id = account.id.clone();
        let row = Row {
            matched: id.clone(),
            account: account.account.clone(),
            bank: account.bank.clone(),
            date: "2026-11-30".into(),
            balance: "-1.25".into(),
            ..Default::default()
        };
        let precise = Row {
            balance: "123456789012345.67".into(),
            ..row.clone()
        };
        let accounts = [account];
        let report = sheet(details(&[&row, &precise], &accounts).unwrap(), "对账单明细");
        assert_eq!(report.get_size(), (3, 6));
        for (i, title) in ["开户单位", "开户行", "账号", "币种", "余额", "日期"]
            .iter()
            .enumerate()
        {
            assert_eq!(report[(0, i)], *title);
        }
        assert_eq!(report[(1, 0)], "示例公司");
        assert_eq!(report[(1, 2)], accounts[0].account.as_str());
        assert_eq!(report[(1, 3)], "GHS");
        assert_eq!(report[(1, 4)].as_f64(), Some(-1.25));
        assert_eq!(report[(2, 4)], "123456789012345.67");
        assert!(matches!(report[(1, 5)], Data::DateTime(_)));
        let unlinked = Row {
            account: accounts[0].account.clone(),
            bank: accounts[0].bank.clone(),
            date: "2026-11-30".into(),
            balance: "0".into(),
            ..Default::default()
        };
        let without_link = sheet(details(&[&unlinked], &accounts).unwrap(), "对账单明细");
        assert!(without_link[(1, 0)].is_empty() && without_link[(1, 3)].is_empty());
        assert_eq!(without_link[(1, 4)].as_f64(), Some(0.0));
        let receipt = Collection {
            month_end: "月末待核实".into(),
            account_id: id,
            expected: true,
            received: true,
            pending: true,
            reason: "缺少余额".into(),
        };
        let list = sheet(checklist(&[receipt], &accounts).unwrap(), "月度收件清单");
        assert_eq!(list.get_size(), (2, 9));
        assert_eq!(list[(1, 8)], "月末待核实");
        assert_eq!(list[(1, 0)], "示例公司");
        assert_eq!(list[(1, 2)], accounts[0].account.as_str());
        assert_eq!(list[(1, 4)], "本月应收");
        assert_eq!(list[(1, 5)], "已收到");
        assert_eq!(list[(1, 6)], "待复核");
        assert_eq!(list[(1, 7)], "缺少余额");
    }
}
