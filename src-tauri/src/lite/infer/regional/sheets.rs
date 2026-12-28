use super::*;

fn number(s: &str) -> Option<Decimal> {
    if s.contains(',') {
        return euro(s);
    }
    let d = Decimal::from_str_exact(s).ok()?;
    // Office serializes binary doubles. Ignore only sub-microcent noise.
    let rounded = d.round_dp(2);
    if d.checked_sub(rounded)?.abs() > Decimal::new(1, 8) {
        return None;
    }
    Some(rounded)
}

fn cell<'a>(row: &[&'a str], i: usize) -> &'a str {
    row.get(i).copied().unwrap_or("")
}

pub(super) fn sheet(text: &str) -> Option<Row> {
    let lines: Vec<Vec<_>> = text
        .lines()
        .map(|l| l.split('\t').map(str::trim).collect())
        .collect();
    let idx = lines.iter().position(|l| {
        l.iter().any(|s| fold(s) == "BAKIYE") && l.iter().any(|s| fold(s) == "ISLEM TARIHI")
    })?;
    let table: Vec<_> = lines[idx].iter().map(|s| fold(s)).collect();
    let col = |label: &str| table.iter().position(|t| t == label);
    let value = col("TUTAR")?;
    let amount = col("BAKIYE")?;
    let when = col("ISLEM TARIHI")?;
    let acc_col = col("HESAP NO");
    let field = |label: &str| -> Option<&str> {
        for l in lines.iter().take(idx) {
            if let Some(j) = l.iter().position(|s| fold(s) == label) {
                return l.get(j + 1).copied();
            }
        }
        None
    };
    let owner = field("HESAP SAHIBI")?;
    let mut r = Row {
        company: owner.to_owned(),
        format: "lite2:xlsx:tr:movement".into(),
        format_name: "土耳其语 · Excel 账户流水".into(),
        ..Default::default()
    };
    // Only official imprint rows in the footer may supply the issuer.
    for l in lines.iter().skip(idx + 1).rev().take(7) {
        let text = fold(l.iter().find(|s| !s.is_empty()).copied().unwrap_or(""));
        if text.starts_with("ICBC TURKEY BANK ") || text.starts_with("WWW.ICBC.COM.TR ") {
            r.bank = "ICBC Turkey".into()
        }
        if text.starts_with("TICARET UNVANI: TURKIYE VAKIFLAR BANKASI")
            || text.starts_with("INTERNET SITESI ADRESI: WWW.VAKIFBANK.COM.TR")
        {
            r.bank = "VakıfBank".into()
        }
    }
    if let Some(v) = field("HESAP NO") {
        if let Some(c) = rx!(r"^([0-9]{4}-[0-9]{8}-[0-9]{4}) +([A-Z]{2,3})$").captures(v) {
            r.account = c[1].to_owned();
            r.currency = ccy(&c[2]);
        }
    }
    if r.currency.is_empty() {
        if let Some(v) = field("HESAP TURU") {
            if let Some(c) = rx!(r" (TL|[A-Z]{3})$").captures(&fold(v)) {
                r.currency = ccy(&c[1])
            }
        }
    }
    let period = field("TARIH ARALIGI")
        .and_then(|s| s.split_once(" - "))
        .and_then(|(a, b)| Some((ymd(a)?, ymd(b)?)));
    let mut tx = Vec::new();
    let mut seen = BTreeSet::new();
    let mut count = 0;
    for (n, l) in lines.iter().enumerate().skip(idx + 1) {
        if [when, value, amount].iter().all(|i| cell(l, *i).is_empty()) {
            continue;
        }
        let day = cell(l, when);
        if day.is_empty() {
            count += 1;
            continue;
        }
        if !day.as_bytes().first().is_some_and(u8::is_ascii_digit) {
            if !cell(l, value).is_empty() || !cell(l, amount).is_empty() {
                count += 1;
            }
            continue;
        }
        count += 1;
        if let Some(j) = acc_col {
            seen.insert(cell(l, j));
        }
        if let (Some(date), Some(value), Some(after)) =
            (ymd(day), number(cell(l, value)), number(cell(l, amount)))
        {
            tx.push(Tx {
                date,
                value,
                after,
                pos: n + 1,
            })
        }
    }
    if seen.len() > 1 {
        add(&mut r.issues, "同一流水表出现多个账号，请分账户核实");
        return Some(r);
    }
    if let Some(no) = seen.first() {
        if (5..=34).contains(&no.len()) && no.bytes().all(|b| b.is_ascii_digit()) {
            r.account = no.to_string()
        }
    }
    ids(&mut r, field("IBAN").unwrap_or(""));
    if let Some(ib) = r.identifiers.first() {
        let local = r.account.replace('-', "");
        if local.len() >= 16 && !ib.ends_with(&local[local.len() - 16..]) {
            add(&mut r.issues, "本地账号和 IBAN 的账户段不一致，请核实")
        }
    }
    settle(&mut r, &tx, period, count, true);
    if let Some(x) = field("BAKIYE")
        .and_then(|t| t.split_whitespace().next())
        .and_then(number)
    {
        if Decimal::from_str_exact(&r.balance).is_ok_and(|b| b != x) {
            add(
                &mut r.issues,
                "表头余额与末笔流水不一致，请核对出表日和截止日",
            );
            add(
                &mut r.evidence,
                format!("表头 Bakiye · {x}，不作为期末余额"),
            )
        }
    }
    r.format = format!("lite2:xlsx:tr:{}:{when}:{value}:{amount}", r.bank);
    Some(r)
}
