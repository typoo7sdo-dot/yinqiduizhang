//! The register template accepts text identifiers only. Excel numeric cells
//! may already have lost leading zeros or rounded a long account.
use super::*;
use calamine::{Data, Reader, Xlsx};
use std::io::Cursor;
fn column(v: &Data) -> Option<usize> {
    match norm(&v.to_string()).as_str() {
        "子公司" | "公司" | "公司名称" | "子公司名称" | "单位名称" | "开户单位" | "COMPANY" => {
            Some(0)
        }
        "银行" | "开户行" | "开户银行" | "银行名称" | "BANK" => Some(1),
        "本地账号"
        | "本地收付款账号"
        | "账号"
        | "帐号"
        | "银行账号"
        | "银行账户"
        | "账户号码"
        | "ACCOUNT"
        | "ACCOUNTNUMBER" => Some(2),
        "币种" | "货币" | "币别" | "币种代码" | "CURRENCY" => Some(3),
        "启用日期" | "开户日期" | "开户日" | "启用日" | "OPENED" => Some(4),
        "销户日期" | "注销日期" | "销户日" | "关闭日期" | "CLOSED" => Some(5),
        _ => None,
    }
}
fn date(v: &Data) -> Res<String> {
    match v {
        Data::Empty => Ok(String::new()),
        Data::DateTime(dt) => {
            let (y, m, d, ..) = dt.to_ymd_hms_milli();
            Ok(format!("{y:04}-{m:02}-{d:02}"))
        }
        Data::String(s) | Data::DateTimeIso(s) => {
            let s = s.trim().replace('/', "-");
            if s.is_empty() {
                return Ok(s);
            }
            let day =
                NaiveDate::parse_from_str(&s, "%Y-%m-%d").map_err(|_| "日期请填 YYYY-MM-DD")?;
            Ok(day.to_string())
        }
        _ => Err("日期请用 Excel 日期或 YYYY-MM-DD 文本".into()),
    }
}

pub fn read_register(bytes: &[u8]) -> Res<Vec<Account>> {
    let mut book =
        Xlsx::new(Cursor::new(bytes)).map_err(|_| "无法读取台账，请选择未加密的 XLSX 文件")?;
    let mut accounts = Vec::new();
    for name in book.sheet_names() {
        let sheet = book.worksheet_range(&name).map_err(err)?;
        let formulas = book.worksheet_formula(&name).map_err(err)?;
        let (top, left) = sheet.start().unwrap_or_default();
        let mut header = None;
        for (i, row) in sheet.rows().enumerate() {
            let line = top as usize + i + 1;
            let context = |msg: &str| format!("工作表「{name}」第 {line} 行，{msg}");
            let cols = match header {
                Some(cols) => cols,
                None => {
                    let mut cols = [None; 6];
                    let mut duplicate = false;
                    for (j, v) in row.iter().enumerate() {
                        if let Some(k) = column(v) {
                            duplicate |= cols[k].replace(j).is_some()
                        }
                    }
                    if cols[..4].iter().all(Option::is_some) {
                        if duplicate {
                            return Err(context("发现重复字段，请保留一套台账列"));
                        }
                        header = Some(cols)
                    }
                    continue;
                }
            };
            if cols.iter().flatten().any(|&j| {
                formulas
                    .get_value((line as u32 - 1, left + j as u32))
                    .is_some_and(|s| !s.is_empty())
            }) {
                return Err(context("台账字段含公式，请先核实并粘贴为值"));
            }
            let cell = |i: usize| cols[i].and_then(|j| row.get(j)).unwrap_or(&Data::Empty);
            if (0..6).all(|i| cell(i).to_string().trim().is_empty()) {
                continue;
            }
            let Data::String(account) = cell(2) else {
                return Err(context("账号须为文本。请按原件核实前导零及完整位数后重填"));
            };
            let mut a = Account {
                company: cell(0).to_string(),
                bank: cell(1).to_string(),
                account: account.clone(),
                currency: cell(3).to_string(),
                opened: date(cell(4)).map_err(|e| context(&e))?,
                closed: date(cell(5)).map_err(|e| context(&e))?,
                source: "Excel 台账".into(),
                ..Default::default()
            };
            a.validate().map_err(|e| context(&e))?;
            accounts.push(a);
        }
    }
    if accounts.is_empty() {
        return Err(
            "未找到有效台账。请提供子公司、银行、本地账号、币种四列，可另列启用日期、销户日期。"
                .into(),
        );
    }
    validate_all(&mut accounts)?;
    Ok(accounts)
}
