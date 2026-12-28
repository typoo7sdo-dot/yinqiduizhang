use super::*;
use chrono::Datelike;

pub(super) fn kasikorn(pages: &[String]) -> Row {
    let p = &pages[0];
    let mut r = base(
        "KASIKORNBANK",
        "kbank-deposit",
        "开泰银行 · 存款对账单",
        "取首页 Ending Balance，核验期初、总存入及总支取",
        1,
    );
    let normal = plain(p);
    // OCR can append a glyph to the label in a separate column. Accept
    // only the independently delimited, complete 3-1-5-1 account block.
    let pattern = rx!(r"Account Number[0-9]? ([0-9]{3}-[0-9]-[0-9]{5}-[0-9])(?: |$)");
    r.account = account(value(pattern, &normal));
    if pattern.find_iter(&normal).count() != 1 {
        r.account.clear();
        add(&mut r.issues, "未定位唯一完整账号，请核实");
    }
    let currencies =
        rx!(r"(?m)^[ \t]*(?:(?:Ent|Eff)\.Date|Currency:?) +\((THB|USD|CNY|EUR)\) *\r?$")
            .captures_iter(p)
            .map(|c| c[1].to_owned())
            .collect::<BTreeSet<_>>();
    if currencies.len() == 1 {
        r.currency = currencies.into_iter().next().unwrap();
    } else {
        add(&mut r.issues, "表头没有唯一币种，不能使用交易附言中的币种");
    }
    r.company = value(rx!(r"(?m)^Account +(.+?) {2,}Reference Code"), p)
        .trim()
        .into();
    let closing = amount(value(rx!(r"Ending Balance ([+-]?[\d,.]+)"), &normal));
    let opening = amount(value(rx!(r"Beginning Balance ([+-]?[\d,.]+)"), &normal));
    let debit = amount(value(
        rx!(r"Total Withdrawal \d+ Items? ([+-]?[\d,.]+)"),
        &normal,
    ));
    let credit = amount(value(
        rx!(r"Total Deposit \d+ Items? ([+-]?[\d,.]+)"),
        &normal,
    ));
    let range = rx!(r"Period (\d{2}/\d{2}/\d{4}) *- *(\d{2}/\d{2}/\d{4})").captures(&normal);
    let day = range.as_ref().and_then(|c| date(&c[2]));
    let start = range.as_ref().and_then(|c| date(&c[1]));
    if !start.zip(day).is_some_and(|(a, b)| {
        a.day() == 1 && a.checked_add_months(chrono::Months::new(1)) == b.succ_opt()
    }) {
        add(&mut r.issues, "起止日期无效或未完整覆盖一个自然月，请核实");
    }
    close(&mut r, day, closing);
    check(&mut r, opening, credit, debit);
    labelled(
        &mut r,
        p,
        &[
            "Account Number",
            "Period",
            "Ent.Date",
            "Eff.Date",
            "Ending Balance",
            "Total Deposit",
            "Total Withdrawal",
            "Beginning Balance",
            "Issued by K-Cash",
            "KASIKORNBANK",
        ],
    );
    for next in &pages[1..] {
        let others = plain(next);
        let other = value(pattern, &others);
        if !other.is_empty() && other != r.account {
            add(&mut r.issues, "后续页存在不同账号，请分别核实")
        }
    }
    r
}
pub(super) fn uob(pages: &[String]) -> Row {
    let p = &pages[0];
    let mut r = base(
        "UOB",
        "uob-movement",
        "大华银行 · 账户活动",
        "按 Statement Date 取期内最后一笔余额，页首 Ledger Balance 仅供比较",
        1,
    );
    r.end_page = pages.len();
    let header = plain(p);
    r.account = account(value(rx!(r"Account Number: *(\d{6,25})\b"), &header));
    r.currency = value(rx!(r"Account Currency: *([A-Z]{3})\b"), &header).into();
    let at = date(value(
        rx!(
            r"Movement Details *- *From: *\d{2} [A-Za-z]{3} \d{4} To: *(\d{1,2} [A-Za-z]{3} \d{4})"
        ),
        &header,
    ));
    let current = amount(value(rx!(r"Ledger Balance: *([+-]?[\d,.]+)"), &header));
    labelled(
        &mut r,
        p,
        &[
            "Account Number",
            "Account Currency",
            "Ledger Balance",
            "Movement Details",
        ],
    );
    let last = pages.last().unwrap();
    // Statement Date governs posting. A later transaction timestamp does
    // not move the posting out of the period. Never backfill an unreadable
    // final row with a preceding readable amount.
    let statement = rx!(r"^ *(\d{2}/\d{2}/\d{4}) +\d{2}/\d{2}/\d{4} +\d{2}/\d{2}/\d{4} +");
    let line = last.lines().rev().find(|l| statement.is_match(l));
    if let Some(line) = line {
        note(&mut r, line);
        let when = date(value(statement, line));
        let balance = amount(value(rx!(r" +[\d,.]+ +[\d,.]+ +([+-]?[\d,.]+) *$"), line));
        close(&mut r, when, balance);
        if when.is_none() || when != at {
            add(&mut r.issues, "末笔对账日期与查询截止不符")
        }
    }
    if let Some(total) =
        rx!(r"(?m)^Total in Account Currency +([\d,.]+) +([\d,.]+) *$").captures(last)
    {
        note(&mut r, &total[0]);
        let candidate = amount(&r.balance);
        r.proof
            .totals(None, amount(&total[1]), amount(&total[2]), candidate);
    }
    if let Some(v) = current {
        add(&mut r.candidates, v.to_string());
        if Some(v) != amount(&r.balance) {
            add(
                &mut r.issues,
                "页首账面余额与期间末笔不一致，请确认取数时点",
            )
        }
    }
    add(&mut r.issues, "流水末笔仅为候选，请核实账期及账面余额");
    r
}
