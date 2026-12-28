use super::*;

fn field<'a>(s: &'a str, label: &str) -> Option<&'a str> {
    s.split_once(label)?
        .1
        .trim_start()
        .strip_prefix([':', '：'])
        .map(str::trim)
}
fn clean_value(v: &str) -> Option<&str> {
    let v = v.trim();
    (!v.is_empty() && !matches!(v, "N/A" | "—" | "-")).then_some(v)
}

/// Both German and UK statements explicitly identify the institution,
/// reference number, clearing number, and local account with different labels.
/// Only a local payment number overrides a reference, never an unlabeled ID.
pub(super) fn boc(pages: &[String], start: usize) -> Row {
    let first = compact(&pages[0]);
    let uk = first.contains("ACCOUNTNUMBER/账户号码");
    let mut r = if uk {
        new(
            "中英双语账户结单",
            "中国银行（英国）",
            start,
            start + pages.len() - 1,
        )
    } else {
        new(
            "德中双语账户结单",
            "中国银行（德国）",
            start,
            start + pages.len() - 1,
        )
    };
    let mut primary = String::new();
    let mut local = String::new();
    let mut clearing = String::new();
    let mut alternate = None;
    let mut opening = None;
    let mut outgoing = None;
    let mut incoming = None;
    let mut end = None;
    let mut closed = None;
    let mut statement_date = None;
    let mut summary = None;
    for (page, p) in pages.iter().enumerate() {
        for l in lines(p) {
            if let Some(v) = field(l, if uk { "/账户号码" } else { "/账号" }) {
                let id = acct(v);
                if !primary.is_empty() && id != primary {
                    add(&mut r.issues, "同一份结单含不同账户号码，请核实页码范围");
                }
                if !id.is_empty() && primary.is_empty() {
                    primary = id;
                    note(&mut r, l);
                }
            }
            if page == 0 {
                if let Some(v) = field(l, "/本地账号") {
                    local = acct(v);
                    note(&mut r, l)
                }
                if let Some(v) = field(l, "/英国清算账号").and_then(clean_value) {
                    clearing = acct(v);
                    note(&mut r, l)
                }
                if let Some(v) = field(l, "/国际银行账号").and_then(clean_value) {
                    alternate = iban(v);
                    if alternate.is_none() {
                        add(&mut r.issues, "IBAN 校验不通过，请核实原件")
                    }
                    note(&mut r, l)
                }
                if let Some(v) =
                    field(l, if uk { "/账户名称" } else { "/名称" }).and_then(clean_value)
                {
                    r.company = plain(v);
                    note(&mut r, l)
                }
                if field(l, "/开户行名称")
                    .or_else(|| field(l, "/开户行"))
                    .is_some()
                {
                    note(&mut r, l)
                }
                if let Some(v) = field(l, "/上期余额") {
                    opening = money(v);
                    note(&mut r, l);
                }
                let cols = columns(l);
                // Amount overview, excluding the separate overdraft limit.
                if let [code, n] = cols.as_slice() {
                    if uk && bank::currency(code) == Some(*code) {
                        summary = money(n)
                    }
                } else if let [_, code, n, _] = cols.as_slice() {
                    if !uk && bank::currency(code) == Some(*code) {
                        summary = money(n)
                    }
                }
            }
            if let Some(code) = field(l, "/币种").and_then(bank::currency) {
                if !r.currency.is_empty() && r.currency != code {
                    add(&mut r.issues, "原件存在多个账户币种，请核实归属");
                }
                r.currency = code.into();
            }
            if let Some(v) = field(l, "/截止日期").or_else(|| field(l, "/截止日期(TTMMJJJJ)"))
            {
                if let Some(d) = v.split_whitespace().next().and_then(date) {
                    if statement_date.is_some_and(|old| old != d) {
                        add(&mut r.issues, "原件存在不同的截止日期或账期，请核实")
                    }
                    statement_date = Some(d);
                }
                note(&mut r, l)
            }
            if let Some(v) = field(l, "/本期余额").and_then(money) {
                if closed.is_some_and(|n| n != v) {
                    add(&mut r.issues, "同一账期有多项不同的期末余额，请核对");
                }
                closed = Some(v);
                end = Some(start + page);
                note(&mut r, &format!("第 {} 页 · {l}", start + page))
            }
            if let Some(v) = field(l, "/支出总计").or_else(|| field(l, "/借方发生额合计"))
            {
                outgoing = money(v);
                note(&mut r, l)
            }
            if let Some(v) = field(l, "/存入总计").or_else(|| field(l, "/贷方发生额合计"))
            {
                incoming = money(v);
                note(&mut r, l)
            }
        }
    }
    let id = if local.is_empty() { &primary } else { &local };
    if !local.is_empty() && alternate.as_ref().is_some_and(|v| !v.ends_with(&local)) {
        add(&mut r.issues, "本地账号与 IBAN 不一致，请核实")
    }
    account(&mut r, id, alternate);
    if !local.is_empty() && primary != local {
        add(&mut r.identifiers, primary)
    }
    if !clearing.is_empty() {
        // UK clearing and institution numbers are semantically distinct.
        // Use the labelled account number as the initial review candidate.
        add(&mut r.identifiers, clearing);
        add(&mut r.issues, UNSURE);
    }
    if end.is_none() {
        add(&mut r.issues, "未找到本期余额行，请核实结单是否完整")
    }
    balance(&mut r, statement_date, closed);
    if let Some(v) = summary {
        corroborate(&mut r, v)
    }
    verify(&mut r, opening, outgoing, incoming);
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_activity_keeps_real_zero_and_separates_clearing_number() {
        let x="Bank of China (UK) Limited\nAccount Number/账户号码:000000123456789\nUK Clearing Account Number/英国清算账号:01234567\nAccount Name/账户名称:Demo UK LTD\nCurrency/币种:GBP\nOpening Balance/上期余额:0.00";
        let y="No entries for this period.\nTo/截止日期:30/11/2026    Closing Balance/本期余额:0.00\nPayments Out/支出总计:0.00\nPayments In/存入总计:0.00";
        let rows = parse(&[x.into(), y.into()]).unwrap();
        let r = &rows[0];
        assert_eq!(r.raw_account, "000000123456789");
        assert_eq!(r.identifiers, ["01234567"]);
        assert_eq!(r.balance, "0.00");
        assert_eq!(r.date, "2026-11-30");
        assert!(r.issues.iter().any(|s| s == UNSURE));
    }
    #[test]
    fn dates_in_compact_german_header_and_arithmetic_contradiction() {
        let x="BANK OF CHINA\nReferenz Nr./账号:100000000000022\nKonto Nr./本地账号:0000 0012 34\nWährung/币种:EUR\nBeginn/起始日期(TTMMJJJJ):01112026\nAbschluss/截止日期(TTMMJJJJ):30112026\nGuthaben/上期余额:13.000,00\nGuthaben/本期余额:13.001,00\nSumme/借方发生额合计:1,00\nSumme/贷方发生额合计:0,00";
        let rows = parse(&[x.into()]).unwrap();
        let r = &rows[0];
        assert_eq!(r.account, "0000001234");
        assert_eq!(r.date, "2026-11-30");
        assert!(r.balance.is_empty());
        assert!(r.issues.iter().any(|s| s == MISMATCH));
    }
}
