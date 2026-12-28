use super::*;

#[derive(Copy, Clone, Eq, PartialEq)]
enum Layout {
    Isbank,
    Boco,
    Vakif,
    Bbva,
    Caixa,
    Santander,
    Esp,
}

fn layout(page: &str) -> Option<Layout> {
    let head = page
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(18)
        .collect::<Vec<_>>()
        .join(" ");
    let flat = fold(&head).replace(' ', "");
    let title = page
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(3)
        .map(fold)
        .collect::<String>()
        .replace(' ', "");
    if flat.contains("HESAPOZETI") && flat.contains("MEVCUTBAKIYE") && flat.contains("HESAPSUBE") {
        Some(Layout::Isbank)
    } else if flat.contains("TARIHARALIGI")
        && flat.contains("VALOR")
        && flat.contains("BAKIYE")
        && flat.contains("IBAN")
    {
        Some(Layout::Boco)
    } else if title.contains("VAKIFBANK") && flat.contains("HESAPHAREKETLERI") {
        Some(Layout::Vakif)
    } else if title.contains("BBVA") && flat.contains("MOVIMIENTOS") {
        Some(Layout::Bbva)
    } else if title.contains("CAIXABANK") && flat.contains("SALDO") {
        Some(Layout::Caixa)
    } else if title.contains("SANTANDER") && flat.contains("SALDO") && flat.contains("MOVIMIENTOS")
    {
        Some(Layout::Santander)
    } else if flat.contains("CONSULTADEMOVIMIENTOS")
        && flat.contains("CUENTA:")
        && flat.contains("DIVISA:")
    {
        Some(Layout::Esp)
    } else {
        None
    }
}

fn space(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn ccc_valid(text: &str) -> bool {
    // The two national check digits protect the bank/branch and account segments.
    let s = text.replace('-', "");
    if s.len() != 20 || !s.bytes().all(|c| c.is_ascii_digit()) {
        return false;
    }
    let check = |x: &str| {
        let sum = x
            .bytes()
            .zip([1, 2, 4, 8, 5, 10, 9, 7, 3, 6])
            .map(|(d, w)| u32::from(d - b'0') * w)
            .sum::<u32>();
        match 11 - sum % 11 {
            11 => 0,
            10 => 1,
            v => v as u8,
        }
    };
    check(&format!("00{}", &s[..8])) == s.as_bytes()[8] - b'0'
        && check(&s[10..]) == s.as_bytes()[9] - b'0'
}

fn tr_info(first: &str, kind: Layout, r: &mut Row) {
    let lines = first.lines().map(str::trim).take(17).collect::<Vec<_>>();
    let folded = fold(&lines.join("\n"));
    match kind {
        Layout::Isbank => {
            if let Some(c) =
                rx!(r"(?im)^Sayın +([^\n]+?) +İşlem Yeri[^\n]*\n([^\n]*?) +Belge Düzenleme")
                    .captures(first)
            {
                r.company = space(&format!("{} {}", &c[1], &c[2]));
            }
            if let Some(c) = rx!(r"MEVCUT BAKIYE *: *[0-9.,+-]+ +([A-Z]{2,3})\b").captures(&folded)
            {
                r.currency = ccy(&c[1])
            }
        }
        Layout::Vakif => {
            r.bank = "VakıfBank".into();
            if let Some(c) = rx!(r"HESAP *NO *: *([0-9]{8,20})\b").captures(&folded) {
                r.account = c[1].to_owned()
            }
            if let Some(c) =
                rx!(r"(?:BAKIYE|BAKIYE[M]) *: *[0-9.,+-]+ *(TL|TRY|USD|EUR|GBP|CNY|CHF)\b")
                    .captures(&folded)
            {
                r.currency = ccy(&c[1])
            }
        }
        Layout::Boco => {
            if first.lines().rev().take(4).any(|line| {
                line.starts_with("https://") && line.to_ascii_lowercase().contains(".bocoa.com/")
            }) {
                r.bank = "Bank of China Türkiye".into()
            }
            if let Some(c) = rx!(r"(?m)^([A-Z]{2,3}) +SABIT FAIZLI").captures(&folded) {
                r.currency = ccy(&c[1])
            }
            if let Some(i) = lines
                .iter()
                .position(|l| fold(l).starts_with("TARIH ARALIGI"))
            {
                if i >= 1 && i + 1 < lines.len() && fold(lines[i + 1]).ends_with("SIRKETI") {
                    r.company = space(&format!("{} {}", lines[i - 1], lines[i + 1]))
                }
            }
        }
        _ => {}
    }
    let own = folded
        .lines()
        .filter(|l| l.trim_start().starts_with("IBAN"))
        .collect::<Vec<_>>()
        .join("\n");
    ids(r, &own);
    if r.identifiers
        .first()
        .is_some_and(|v| r.account.len() >= 16 && !v.ends_with(&r.account[r.account.len() - 16..]))
    {
        add(&mut r.issues, "本地账号和 IBAN 的账户段不一致，请核实")
    }
}

fn es_info(first: &str, kind: Layout, r: &mut Row) {
    let lines = first.lines().take(7).collect::<Vec<_>>().join("\n");
    let folded = fold(&lines);
    match kind {
        Layout::Bbva => {
            r.bank = "BBVA".into();
            if let Some(c) = rx!(r"(?im)^Titular +(.+?) +Fecha").captures(&lines) {
                r.company = space(&c[1])
            }
        }
        Layout::Santander => r.bank = "Santander".into(),
        Layout::Caixa => r.bank = "CaixaBank".into(),
        Layout::Esp => {
            if let Some(c) = rx!(r"(?m)^CUENTA: *(\d{4}-\d{4}-\d{2}-\d{10})\b").captures(&folded) {
                r.account = c[1].to_owned();
                // Spain CCC bank code 0081, only on an explicit account header.
                if !ccc_valid(&r.account) {
                    add(&mut r.issues, "西班牙账号校验位不符，请复核原件");
                } else if c[1].starts_with("0081-") {
                    r.bank = "Banco Sabadell".into()
                }
            }
            if let Some(c) = rx!(r"(?im)^Titular: *([^\n]+)").captures(&lines) {
                r.company = space(&c[1])
            }
        }
        _ => {}
    }
    if let Some(c) = rx!(r"DIVISA *:? *([A-Z]{3})\b").captures(&folded) {
        r.currency = c[1].to_owned()
    } else if rx!(r"[0-9],[0-9]{2} *(?:EUR|€)").is_match(&folded) {
        r.currency = "EUR".into()
    }
    let own = folded
        .lines()
        .take(5)
        .filter(|s| s.starts_with("ES") || s.starts_with("CUENTA") || s.starts_with("SANTANDER"))
        .collect::<Vec<_>>()
        .join("\n");
    ids(r, &own);
}

fn range(s: &str) -> Option<(NaiveDate, NaiveDate)> {
    let body = fold(s)
        .lines()
        .take(15)
        .map(|s| s.replace(' ', ""))
        .collect::<Vec<_>>()
        .join("\n");
    let c=rx!(r"(?:TARIHARALIGI|DESDE(?:EL)?|PERIODO):?(\d{2}[-./]\d{2}[-./]\d{4})(?:\d{2}:\d{2})?(?:-|HASTA(?:EL)?)(\d{2}[-./]\d{2}[-./]\d{4})").captures(&body)?;
    Some((ymd(&c[1])?, ymd(&c[2])?))
}

fn posted(l: &str, kind: Layout) -> Option<NaiveDate> {
    if kind == Layout::Caixa {
        let c = rx!(r"(?i)^(\d{1,2}) *(ENE|FEB|MAR|ABR|MAY|JUN|JUL|AGO|SEP|OCT|NOV|DIC) *(\d{4})")
            .captures(l)?;
        let m = [
            "ENE", "FEB", "MAR", "ABR", "MAY", "JUN", "JUL", "AGO", "SEP", "OCT", "NOV", "DIC",
        ]
        .iter()
        .position(|&m| m == c[2].to_uppercase())?;
        return NaiveDate::from_ymd_opt(c[3].parse().ok()?, m as u32 + 1, c[1].parse().ok()?);
    }
    let d = rx!(r"^\d{2}[./]\d{2}[./]\d{4}").find(l)?;
    if kind == Layout::Isbank && !rx!(r"^\d{2}/\d{2}/\d{4}-\d{2}:\d{2}:\d{2}").is_match(l) {
        return None;
    }
    ymd(d.as_str())
}

fn values(l: &str, kind: Layout) -> Option<(Decimal, Decimal)> {
    let tokens =
        rx!(r"(?:^|[ \t])([+\-−]? *(?:[0-9]{1,3}(?:\.[0-9]{3})+|[0-9]+),[0-9]{2})(?:EUR|€)?")
            .captures_iter(l)
            .filter_map(|c| {
                if l.as_bytes()
                    .get(c.get(1)?.end())
                    .is_some_and(u8::is_ascii_digit)
                {
                    return None;
                }
                euro(&c[1].replace(' ', ""))
            })
            .collect::<Vec<_>>();
    match tokens.as_slice() {
        [a, b, ..] if matches!(kind, Layout::Isbank | Layout::Boco | Layout::Vakif) => {
            Some((*a, *b))
        }
        [.., a, b] => Some((*a, *b)),
        _ => None,
    }
}

pub(super) fn read(pages: &[String]) -> Option<Row> {
    let first = pages.first()?;
    let kind = layout(first)?;
    let mut r = Row::default();
    let tr = matches!(kind, Layout::Isbank | Layout::Boco | Layout::Vakif);
    if tr {
        tr_info(first, kind, &mut r)
    } else {
        es_info(first, kind, &mut r)
    }
    // Multi-page statements can carry the statutory imprint only on the last page.
    if kind == Layout::Isbank
        && pages
            .last()?
            .lines()
            .rev()
            .take(8)
            .any(|line| line.contains("www.isbank.com.tr") && line.contains('|'))
    {
        r.bank = "İş Bankası".to_owned();
    }
    r.format = match kind {
        Layout::Isbank => "lite2:pdf:tr:hesap-ozeti",
        Layout::Boco => "lite2:pdf:tr:valor",
        Layout::Vakif => "lite2:pdf:tr:vakif",
        Layout::Bbva => "lite2:pdf:es:bbva",
        Layout::Caixa => "lite2:pdf:es:caixa",
        Layout::Santander => "lite2:pdf:es:santander",
        Layout::Esp => "lite2:pdf:es:consulta",
    }
    .to_owned();
    r.format_name = format!(
        "{} · PDF 账户流水",
        if r.bank.is_empty() {
            if tr {
                "土耳其语"
            } else {
                "西班牙语"
            }
        } else {
            &r.bank
        }
    );
    let period = range(first);
    let mut tx = Vec::new();
    let mut expected = 0;
    let mut headers = BTreeSet::new();
    for (idx, page) in pages.iter().enumerate() {
        let lines = page.lines().map(str::trim).collect::<Vec<_>>();
        for l in lines.iter().take(11) {
            let label = fold(l);
            if label.starts_with("IBAN")
                || label.starts_with("CUENTA")
                || label.starts_with("SANTANDER")
                || label.starts_with("ES")
            {
                if let Some(n) = rx!(r"TR(?: *[0-9]){24}|ES(?: *[0-9]){22}").find(&label) {
                    headers.insert(n.as_str().replace(' ', ""));
                }
            }
        }
        for (i, l) in lines.iter().enumerate() {
            let Some(date) = posted(l, kind) else {
                continue;
            };
            if l.len() == 10 {
                continue;
            }
            expected += 1;
            let mut v = values(l, kind);
            // A BBVA export sometimes wraps the final two money columns onto
            // the next line. Never borrow the following movement's numbers.
            if kind == Layout::Bbva && v.is_none() {
                if let Some(next) = lines
                    .get(i + 1)
                    .filter(|s| posted(s, kind).is_none() && s.contains("EUR"))
                {
                    v = values(next, kind)
                }
            }
            if let Some((value, after)) = v {
                tx.push(Tx {
                    date,
                    value,
                    after,
                    pos: idx + 1,
                });
            }
        }
    }
    if headers.len() > 1 {
        add(&mut r.issues, "多页原件出现不同 IBAN，请逐户确认");
        r.account.clear();
        r.identifiers.clear();
        return Some(r);
    }
    settle(&mut r, &tx, period, expected, false);
    Some(r)
}
