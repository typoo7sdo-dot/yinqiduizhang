use super::*;
pub(super) fn bangkok(pages: &[String]) -> Vec<Row> {
    let mut rows = vec![];
    for (ix, p) in pages.iter().enumerate() {
        let at = value(rx!(r"\(As at +(\d{2}/\d{2}/\d{4})"), p);
        let day = date(at);
        let before = rows.len();
        for line in p.lines() {
            let Some(c)=rx!(r"^(\d{6,25}) {2,}(.+?) {2,}([+-]?[\d,.]+) +[+-]?[\d,.]+ +(?:[+-]?[\d,.]+ +)?(\d{2}/\d{2}/\d{4}) +([A-Z]{3}) *$").captures(line) else{continue};
            let mut r = base(
                "Bangkok Bank",
                "bbl-snapshot",
                "曼谷银行 · 余额查询",
                "取同一行的 Ledger Balance，日期为报表 As at 时点",
                ix + 1,
            );
            r.account = account(&c[1]);
            r.company = c[2].trim().into();
            r.currency = c[5].into();
            close(&mut r, day, amount(&c[3]));
            labelled(
                &mut r,
                p,
                &["(As at", "Ledger Balance", "Bangkok Bank Public"],
            );
            note(&mut r, line);
            if date(&c[4]) != day {
                add(&mut r.issues, "最近更新日期与查询日不符")
            }
            add(&mut r.issues, "仅有查询时点余额，请核实能否代表所选月末");
            rows.push(r)
        }
        if before == rows.len() {
            let mut r = base(
                "Bangkok Bank",
                "bbl-snapshot",
                "曼谷银行 · 余额查询",
                "尚未定位完整的账户余额行",
                ix + 1,
            );
            add(&mut r.issues, "未能分离各户的账面余额，请核实");
            rows.push(r)
        }
    }
    rows
}
pub(super) fn igtb(pages: &[String]) -> Vec<Row> {
    let mut rows = vec![];
    for (ix, p) in pages.iter().enumerate() {
        if !p.contains("EnquiredAccountDetails")
            && !p.contains("Enquired Account Details")
            && !p.contains("Closing Ledger Balance:")
        {
            continue;
        }
        let mut r = base(
            "中国银行（泰国）",
            "igtb-activity",
            "中银 iGTB · 多户活动摘要",
            "逐页拆分，取各户 Closing Ledger Balance 和交易结束日期",
            ix + 1,
        );
        if p.contains("期末賬戶結餘") {
            r.language = "zh".into()
        }
        let flat = plain(p);
        r.account = account(value(
            rx!(r"Account No: ([0-9-]+)(?: 國家/地區)? Country/Region: THAILAND"),
            &flat,
        ));
        r.currency = value(rx!(r"Currency: ([A-Z]{3})\b"), &flat).into();
        r.company = value(rx!(r"Account Name: +([^\r\n]+)"), p).trim().into();
        labelled(
            &mut r,
            p,
            &[
                "Account No:",
                "Account Type:",
                "Transaction Date-End",
                "Gross Credit Amount",
                "Closing Ledger Balance",
            ],
        );
        let start = date(value(
            rx!(r"Transaction Date-Start Date: (\d+ [a-zA-Z]{3} \d{4})"),
            &flat,
        ));
        let end = date(value(
            rx!(r"Transaction Date-End Date: (\d+ [a-zA-Z]{3} \d{4})"),
            &flat,
        ));
        let pick = |label: &str| -> Option<Decimal> {
            let mut v = flat.split_once(label)?.1.split_whitespace();
            if v.next()? != r.currency {
                return None;
            }
            amount(v.next()?)
        };
        let (a, c, d, b) = (
            pick("Opening Ledger Balance:"),
            pick("Gross Credit Amount:"),
            pick("Gross Debit Amount:"),
            pick("Closing Ledger Balance:"),
        );
        close(&mut r, end, b);
        check(&mut r, a, c, d);
        if !start.zip(end).is_some_and(|(a, b)| a <= b)
            || !flat.contains("Bank Of China Overseas Branch")
            || !flat.contains("Debit/Credit: ALL")
            || !flat.contains("Minimum Amount: --------")
            || !flat.contains("Maximum Amount: --------")
        {
            add(&mut r.issues, "请核实该账户摘要的银行、日期和查询筛选范围")
        }
        if p.matches("Closing Ledger Balance:").count() != 1
            || p.matches("Account No:").count() != 1
        {
            r.balance.clear();
            add(&mut r.issues, "同页账户或期末摘要数量异常，请核实")
        }
        rows.push(r);
    }
    if rows.is_empty() {
        return issue_row(
            base(
                "中国银行（泰国）",
                "igtb-activity",
                "中银 iGTB · 多户活动摘要",
                "未找到完整摘要",
                1,
            ),
            "请核实各户余额摘要",
        );
    }
    rows
}
pub(super) fn mizuho(pages: &[String]) -> Vec<Row> {
    let mut rows = Vec::new();
    for (i, p) in pages.iter().enumerate() {
        let at = date(value(
            rx!(r"Outstanding Balance as of +(\d{1,2}/\d{1,2}/\d{4})"),
            p,
        ));
        let Some((_, after)) = p.split_once("Balance Book") else {
            continue;
        };
        for line in after
            .lines()
            .skip(1)
            .take_while(|l| !l.starts_with("Remark"))
        {
            let Some(c) =
                rx!(r"^([A-Z]?[0-9-]{6,32}) +([A-Z]{3}) +([+-]?[\d,.]+)(.*)$").captures(line)
            else {
                continue;
            };
            let mut r = base(
                "Mizuho Bank",
                "mizuho-book",
                "瑞穗银行 · 账面余额通知",
                "按账号提取 Balance Book，排除 Pending Fund 栏",
                i + 1,
            );
            r.account = account(&c[1]);
            r.currency = c[2].into();
            r.company = value(rx!(r"(?m)^To {2,}([^\n]+)"), p).trim().into();
            close(&mut r, at, amount(&c[3]));
            labelled(
                &mut r,
                p,
                &[
                    "Mizuho Bank, Ltd.",
                    "Outstanding Balance as of",
                    "Balance Book",
                ],
            );
            note(&mut r, line);
            if !c[4].trim().is_empty() {
                add(&mut r.issues, "本行含待入账信息，请核实账面余额")
            }
            rows.push(r)
        }
    }
    if rows.is_empty() {
        return issue_row(
            base(
                "Mizuho Bank",
                "mizuho-book",
                "瑞穗银行 · 账面余额通知",
                "未定位完整账面余额",
                1,
            ),
            "请核实账号、币种和余额",
        );
    }
    rows
}
pub(super) fn ocbc(pages: &[String]) -> Row {
    let p = &pages[0];
    let s = plain(p);
    let mut r = base(
        "OCBC",
        "ocbc-daily",
        "华侨银行 · 账户明细",
        "按账户摘要取 Ledger Balance，排除 Available Balance 和 Total Hold Amount",
        1,
    );
    if !p.to_ascii_uppercase().contains("OCBC") {
        add(&mut r.issues, "开户行根据报表版式推定，请核对原件银行标志");
    }
    r.account = account(value(rx!(r"Account Number (\d+) - THB "), &s));
    r.currency = "THB".into();
    r.company = value(rx!(r"Account Name +(.+?) +Ledger Balance"), p)
        .trim()
        .into();
    let opening = amount(value(rx!(r"Opening Balance (\S+)"), &s));
    let credit = amount(value(rx!(r"Credits \d+ Amount (\S+)"), &s));
    let debit = amount(value(rx!(r"Debits \d+ Amount (\S+)"), &s));
    let closing = amount(value(rx!(r"Ledger Balance (\S+)"), &s));
    let day = date(value(rx!(r"Ledger Balance \S+ (\S+)"), &s));
    let end = date(value(
        rx!(r" From \d+ [A-Za-z]{3} \d{4} To (\d+ [A-Za-z]{3} \d{4})"),
        &s,
    ));
    close(&mut r, day, closing);
    check(&mut r, opening, credit, debit);
    labelled(
        &mut r,
        p,
        &[
            "Daily Statement of Account",
            "From ",
            "Opening Balance",
            "Ledger Balance",
            "Credits ",
            "Debits ",
            "call centre at ",
        ],
    );
    if day != end || pages.iter().skip(1).any(|p| p.contains("Opening Balance")) {
        add(&mut r.issues, "账期与余额日期不一致或存在多个摘要，请核实")
    }
    r
}
