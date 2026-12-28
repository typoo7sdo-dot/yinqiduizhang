//! Unlike month-end reconciliation, Lite reads the actual statement endpoint.
//! A latest transaction is useful evidence, but never proves the closing date.
use super::*;

pub(super) fn line(s: &str) -> String {
    let s = bank::normalize(s)
        .replace("帐号", "账号")
        .replace("银行卡号", "账号")
        .replace("卡号", "账号");
    // Standalone counterparties must not supply any account identity.
    if rx!(r"^(?:(?:对方|收款人|付款人|交易对手|转入方|转出方) *(?:开户行|开户银行|银行名称|户名|账户名称|账号)|(?:PAYEE|BENEFICIARY|COUNTERPARTY|PAYER|RECEIVER|SENDER) (?:BANK(?: NAME)?|ACCOUNT (?:NUMBER|NO\.?|NAME|HOLDER)))(?: *:| +)").is_match(&s) {
        return String::new();
    }
    let s = rx!(r"^(?:银行)?(?:账户号码?|账户编号|存款账号|结算账号|账号) *[:：]? *")
        .replace(&s, "账号: ");
    if let Some(c) =
        rx!(r"^(?:账号|ACCOUNT(?: NUMBER| NO\.?)?) *:? *([0-9]{4}(?: [0-9]{4}){2,4})$").captures(&s)
    {
        return format!("账号: {}", crate::norm(&c[1]));
    }
    let s=rx!(r"^(对账截止日|对账截止日期|截止日期|截至日期|截止时间|截至|对账日期|结束日期|账单日期|对账期间|起止日期|日期) *:? *((?:19|20|21)[0-9]{2})([01][0-9])([0-3][0-9])(?:日)?($|[ 至到~～])").replace(&s,"$1: $2-$3-$4$5");
    let s = rx!(r"([至到~～])((?:19|20|21)[0-9]{2})([01][0-9])([0-3][0-9])(?:日)?$")
        .replace(&s, "$1$2-$3-$4");
    // Counterparty numbers in a transaction narrative are not statement IDs.
    rx!(r"(对方|收款人|付款人|交易对手|转入方|转出方) *账号")
        .replace_all(&s, "${1}账户")
        .into_owned()
}

#[derive(Default)]
pub(super) struct Period {
    pub(super) end: Option<NaiveDate>,
    report: Option<NaiveDate>,
    latest: Option<NaiveDate>,
    last: Option<(NaiveDate, String, String)>,
    evidence: String,
    conflict: bool,
    ambiguous: bool,
}

impl Period {
    pub(super) fn month(&self) -> String {
        self.end
            .or(self.report)
            .or(self.latest)
            .map(|d| d.format("%Y-%m").to_string())
            .unwrap_or_else(|| "1900-01".into())
    }
}

fn ambiguous(token: &str, us: bool) -> bool {
    if us {
        return false;
    }
    let Some(c) = rx!(r"^([0-9]{1,2})[-./]([0-9]{1,2})[-./][0-9]{2,4}$").captures(token) else {
        return false;
    };
    let (a, b) = (c[1].parse::<u8>().unwrap(), c[2].parse::<u8>().unwrap());
    a != b && a <= 12 && b <= 12
}

fn to_label(s: &str) -> bool {
    matches!(s.trim_end_matches([' ',':']),"日期"|"对账日"|"账单日")
        || rx!(r"截止(?:至|到)?(?:日期|时间|日)?|截至(?:日期|时间|日)?|对账日期|结单日期|账单日期|止期|结束日期|期末日期|结息截止日|账单周期|期末余额|(?:STATEMENT (?:END |TO )?|END |TO |CLOSING )DATE|(?:BALANCE )?AS (?:OF|AT)|BALANCE ON|(?:NOUVEAU *)?SOLDE *AU|CLOSING BALANCE|ENDING BALANCE").is_match(s)
}

fn cell_date(s: &str, us: bool) -> Option<NaiveDate> {
    if s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit()) {
        return NaiveDate::parse_from_str(s, "%Y%m%d")
            .ok()
            .filter(|d| (1900..=2199).contains(&d.year()));
    }
    let dates = bank::dates(s, us);
    if let [d] = dates.as_slice() {
        if d.start == 0 {
            return Some(d.day);
        }
    }
    None
}

pub(super) fn period<'a>(lines: impl Iterator<Item = &'a str>) -> Period {
    let mut result = Period::default();
    let mut us = false;
    let mut prev = "";
    let mut running = false;
    for s in lines {
        us |= s.contains("BTR ACCOUNT ACTIVITY")
            || s.contains("FIRST ATLANTIC")
            || s.contains("FIRSTATLANTICBANK");
        if s.contains("REPORT DATE/TIME") {
            result.report = bank::dates(s, true).first().and_then(|d| d.day.pred_opt());
            continue;
        }
        if s.contains("PRINTED")
            || s.contains("PRINT DATE")
            || s.contains("DATE CREATED")
            || s.contains("打印日期")
            || s.contains("打印时间")
        {
            prev = s;
            continue;
        }
        if (s.contains("日期") || s.contains("DATE"))
            && (s.contains("余额") || s.contains("BALANCE") || s.contains("SOLDE"))
            && !to_label(s)
        {
            running = true;
        }
        let ds = bank::dates(s, us);
        let range = ds.windows(2).find(|p| {
            let sep = s[p[0].end..p[1].start].trim().trim_end_matches(':');
            matches!(
                sep,
                "至" | "到" | "TO" | "TO DATE" | "STATEMENT TO DATE" | "AU" | "UNTIL" | "THROUGH"
            ) || (matches!(sep, "-" | "~" | "～" | "AND" | "A" | "À")
                && (s.contains("PERIOD")
                    || s.contains("FROM")
                    || s.contains("STATEMENT")
                    || s.contains("日期")
                    || s.contains("对账")
                    || s.contains("账期")
                    || s.contains("区间")))
                || (prev.contains("FROM DATE TO DATE") && prev.contains("CLOSING BALANCE"))
        });
        let labelled = ds.iter().find(|d| {
            to_label(&s[..d.start])
                || to_label(&s[d.end..]) && ds.len() == 1
                || (d.start == 0
                    && ((to_label(prev) && prev.ends_with(':'))
                        || (prev.contains("STATEMENT FOR") && prev.ends_with(" AND"))))
        });
        if let Some(d) = range.map(|p| &p[1]).or(labelled) {
            if result.end.is_some_and(|old| old != d.day)
                || range.is_some_and(|p| p[0].day > p[1].day)
            {
                result.conflict = true;
            }
            result.end = Some(d.day);
            result.ambiguous |= ambiguous(&s[d.start..d.end], us);
            result.evidence = s.chars().take(260).collect();
        } else if let Some(d) = ds.first() {
            let leading = rx!(r"^(?:\d{1,5} )?$").is_match(&s[..d.start]);
            if leading || running || us {
                result.latest = Some(result.latest.map_or(d.day, |p| p.max(d.day)));
            }
            if running && leading && result.last.as_ref().is_none_or(|p| p.0 <= d.day) {
                if let Some(n) = bank::last_money(&s[d.end..]) {
                    result.last = Some((d.day, n.to_string(), s.chars().take(260).collect()));
                }
            }
        }
        prev = s;
    }
    result
}

pub(super) fn complete(row: &mut Row, lines: &[&str], p: Period) {
    if p.conflict {
        add(&mut row.issues, "原件存在不同的截止日期或账期，请核实")
    }
    if p.ambiguous {
        add(&mut row.issues, "日期中的日和月先后不明确，请核实")
    }
    if let Some(d) = p.end {
        if !row.date.is_empty() && row.date != d.to_string() {
            add(&mut row.issues, "账期与所列余额日期不一致，请核实");
        }
        row.date = d.to_string();
        if !row.evidence.iter().any(|s| s.ends_with(&p.evidence)) {
            add(&mut row.evidence, p.evidence)
        }
        if !p.conflict && d.succ_opt().is_some_and(|next| next.month() == d.month()) {
            row.issues.retain(|m| m != "期末余额日期与目标月末不符");
        }
    }
    // Additional Chinese labels and dated mid-month closures are outside
    // bank::parse's monthly mandate. Never use a start/available amount here.
    let mut explicit = vec![];
    for &s in lines {
        let Some(label)=rx!(r"期末余额|期末结余|本期余额|对账余额|账面余额|账户余额|截止日余额|^余额(?: *:| +)|CLOSING BALANCE|ENDING BALANCE|^BALANCE (?:AS OF|AS AT|ON)|^(?:NOUVEAU *)?SOLDE *AU").find(s) else{continue};
        if s.contains("期初") && !s.contains("期末") {
            continue;
        }
        let tail = &s[label.end()..];
        let dates = bank::dates(tail, false);
        let mut tail = if let Some(d) = dates
            .first()
            .filter(|d| rx!(r"^[ :]*(?:AS (?:OF|AT)|ON|AU)? *$").is_match(&tail[..d.start]))
        {
            &tail[d.end..]
        } else {
            tail
        };
        tail = tail
            .trim_start_matches([' ', ':'])
            .trim_start_matches("人民币")
            .trim_start_matches(['￥', '¥', ' ']);
        if let Some(n) = bank::first_money(tail) {
            if !explicit.contains(&n) {
                explicit.push(n)
            }
            add(&mut row.candidates, n.to_string());
            if !row.evidence.iter().any(|x| x.ends_with(s)) {
                add(&mut row.evidence, s.chars().take(260).collect::<String>())
            }
        }
    }
    if explicit.len() > 1
        || explicit
            .first()
            .is_some_and(|v| crate::matching::amount(&row.balance).is_some_and(|old| old != *v))
    {
        row.balance.clear();
        add(&mut row.issues, "存在不同的余额，请对照原件核实");
    } else if row.balance.is_empty()
        && explicit.len() == 1
        && row.candidates.len() == 1
        && row
            .issues
            .iter()
            .all(|s| s != "期初余额加贷方减借方与摘要期末余额不符")
    {
        row.proof.balance_basis = "原件明确列出的期末余额".into();
        row.balance = explicit[0].to_string();
    }
    if let Some((day, balance, evidence)) = p.last {
        if p.end.is_some_and(|d| day > d) {
            add(&mut row.issues, "存在截止日期之后的交易，请核实原文");
        }
        if row.balance.is_empty() && row.candidates.is_empty() {
            add(&mut row.candidates, balance.clone());
            row.proof.balance_basis = "末笔流水的余额列，仅作候选".into();
            row.balance = balance;
            add(&mut row.issues, "仅从流水末笔读取余额，请核实账期和余额列");
            add(&mut row.evidence, evidence)
        }
        if row.date.is_empty() {
            row.date = day.to_string();
            add(&mut row.issues, "日期来自最后一笔交易，请核实截止日期");
        }
    } else if row.date.is_empty() && !row.balance.is_empty() {
        if let Some(day) = p.latest {
            row.date = day.to_string();
            add(&mut row.issues, "未注明账期，请核实交易日期与截止日期");
        }
    }
}

fn company(value: &str) -> Option<String> {
    let s = value.trim();
    if !s.chars().any(char::is_alphabetic)
        || s.starts_with(['=', '+', '-', '@'])
        || s.contains(['*', '＊', '•', '…', ':', '：'])
        || matches!(
            crate::norm(s).as_str(),
            "NA" | "N/A" | "NONE" | "NULL" | "户名" | "开户单位"
        )
    {
        return None;
    }
    crate::lite::field(s, "开户单位", 200).ok()
}

// Only read owner labels in the statement header, keeping the case in the
// original text. A shared page can hold independent account blocks. Without a
// clear boundary leave the name blank rather than borrow a neighbouring name.
pub(super) fn holder(texts: &[String], row: &mut Row) {
    let mut owner = None::<String>;
    let mut label = |value: &str| {
        let Some(name) = company(value) else { return };
        add(&mut row.evidence, format!("开户单位原文 · {name}"));
        if owner
            .as_ref()
            .is_some_and(|old| crate::norm(old) != crate::norm(&name))
        {
            add(&mut row.issues, "原件有多个开户单位，请核对账户归属");
        } else {
            owner = Some(name);
        }
    };
    let text = texts.iter().flat_map(|s| s.lines());
    let numbers: BTreeSet<_> = text
        .clone()
        .filter_map(|s| bank::account(&line(s)))
        .collect();
    let shared = numbers.len() > 1;
    let mut belongs = !shared;
    let mut header = true;
    let mut opening_table = false;
    let mut seen_number = false;
    let mut before_numbers = false;
    for original in text {
        let s = original.split_whitespace().collect::<Vec<_>>().join(" ");
        let upper = bank::normalize(&s);
        if let Some(number) = bank::account(&line(original)) {
            belongs = number == row.raw_account;
            seen_number = true;
            header = true;
            continue;
        }
        if upper.contains("ACCOUNT NUMBER ACCOUNT NAME OPENING AVAILABLE OPENING LEDGER TOTAL CREDITS TOTAL DEBITS") {
            opening_table=true;
            continue;
        }
        if opening_table {
            if let Some(c) = rx!(r"^\d+ ([0-9]{5,46}) (.+?) ([A-Z]{3}) [-+(0-9]").captures(&s) {
                if c[1] == row.raw_account && c[3] == row.currency {
                    label(&c[2]);
                }
            }
            continue;
        }
        if rx!(r"交易日期|发生日期|(?:POSTING |VALUE |TRANSACTION )?DATE.*(?:DEBIT|CREDIT|DESCRIPTION)|^\d{1,4}[-./年]\d{1,2}[-./月]").is_match(&upper) {
            header=false;
        }
        if !header {
            continue;
        }
        let Some(c)=rx!(r"(?i)^(?:开户单位(?:名称)?|账户名称|户名|ACCOUNT (?:NAME|HOLDER(?: NAME)?))(?: *[:：] *| +)(.+)$").captures(&s) else { continue };
        if !seen_number && shared {
            before_numbers = true;
        }
        if !belongs || before_numbers {
            continue;
        }
        let name=rx!(r"(?i) (?:CURRENT AVAILABLE|ACCOUNT (?:TYPE|NUMBER|NO\.?)|CURRENCY|BALANCE|开户行|币种|账号) *[:：]").split(&c[1]).next().unwrap_or_default();
        label(name);
    }
    if !row.issues.iter().any(|s| s.contains("多个开户单位")) {
        row.company = owner.unwrap_or_default();
    }
}

/// A spreadsheet can list several statements (one row per expressly labelled
/// closing balance). Identify fields from headers, never infer by numeric shape.
pub(super) fn table(text: &str, page: usize) -> Option<Vec<Row>> {
    for (i, line) in text.lines().take(30).enumerate() {
        let labels: Vec<_> = line.split('\t').map(crate::norm).collect();
        let field = |tokens: &[&str]| {
            let mut fields = labels
                .iter()
                .enumerate()
                .filter(|(_, label)| tokens.contains(&label.as_str()));
            let (index, _) = fields.next()?;
            fields.next().is_none().then_some(index)
        };
        let (Some(a), Some(b), Some(d)) = (
            field(&[
                "账号",
                "帐号",
                "银行账号",
                "账户号",
                "ACCOUNTNUMBER",
                "ACCOUNTNO",
                "ACCOUNTNO.",
            ]),
            field(&[
                "期末余额",
                "期末结余",
                "账面余额",
                "余额",
                "CLOSINGBALANCE",
                "ENDINGBALANCE",
            ]),
            field(&[
                "截止日期",
                "截止日",
                "截至日期",
                "对账日期",
                "账单日期",
                "日期",
                "STATEMENTDATE",
                "ENDDATE",
                "ASOFDATE",
            ]),
        ) else {
            continue;
        };
        let bank_col = field(&[
            "开户行",
            "开户银行",
            "开户行名称",
            "银行",
            "银行名称",
            "BANK",
            "BANKNAME",
            "FINANCIALINSTITUTION",
            "BANQUE",
        ]);
        let cc = field(&["币种", "货币", "CURRENCY"]);
        let holder = field(&[
            "开户单位",
            "开户单位名称",
            "户名",
            "账户名称",
            "ACCOUNTNAME",
            "ACCOUNTHOLDER",
            "ACCOUNTHOLDERNAME",
        ]);
        let mut rows = vec![];
        for (n, s) in text.lines().enumerate().skip(i + 1) {
            if s.trim().is_empty() {
                continue;
            }
            let cols: Vec<_> = s.split('\t').map(str::trim).collect();
            let get = |k: usize| cols.get(k).copied().unwrap_or_default();
            let raw = crate::norm(get(a));
            let date = bank::normalize(get(d));
            let mut row = Row {
                page,
                end_page: page,
                bank: bank_col.map(get).unwrap_or_default().into(),
                currency: cc.map(get).unwrap_or_default().to_uppercase(),
                company: holder.and_then(|i| company(get(i))).unwrap_or_default(),
                balance: bank::first_money(&bank::normalize(get(b)))
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
                date: cell_date(&date, false)
                    .map(|d| d.to_string())
                    .unwrap_or_default(),
                evidence: vec![format!(
                    "工作表 {page} 第 {} 行 · {}",
                    n + 1,
                    s.chars().take(250).collect::<String>()
                )],
                ..Row::default()
            };
            if ambiguous(&date, false) {
                add(&mut row.issues, "请核实原表中的日期顺序")
            }
            if !raw.starts_with("XX") && rx!(r"^[A-Z]{0,3}[0-9]{5,46}$").is_match(&raw) {
                row.raw_account = raw;
            } else {
                add(&mut row.issues, "请核实原表中的完整账号")
            }
            identity::describe(&mut row, &[&bank::normalize(line)], &[], true);
            rows.push(row);
        }
        if !rows.is_empty() {
            return Some(rows);
        }
    }
    None
}
