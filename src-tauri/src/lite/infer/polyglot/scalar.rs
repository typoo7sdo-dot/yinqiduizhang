//! Parse one scalar after its role is known. No search for an arbitrary number in a narrative.
use super::lexicon::fold;
use chrono::NaiveDate;
use regex::Regex;
use rust_decimal::Decimal;

pub(super) fn account(value: &str) -> Option<String> {
    let v = value
        .trim()
        .trim_start_matches(['№', '#'])
        .trim()
        .trim_end_matches('.')
        .to_ascii_uppercase();
    // Retain punctuation that identifies segments; only remove visual spacing.
    let id = v.split_whitespace().collect::<String>();
    if !rx!(r"^[A-Z]{0,3}[0-9]+(?:[./_-][0-9]+)*$").is_match(&id)
        || id.starts_with("XX")
        || !(5..=34).contains(&id.bytes().filter(u8::is_ascii_digit).count())
    {
        return None;
    }
    Some(id)
}

pub(super) fn iban(value: &str) -> Option<String> {
    let v = value
        .split_whitespace()
        .collect::<String>()
        .to_ascii_uppercase();
    if !rx!(r"^[A-Z]{2}[0-9]{2}[A-Z0-9]{11,30}$").is_match(&v) {
        return None;
    }
    let expected = match &v[..2] {
        "PL" => 28,
        "PT" => 25,
        "SA" => 24,
        "AE" => 23,
        "EG" => 29,
        "GB" | "DE" => 22,
        "ES" => 24,
        _ => v.len(),
    };
    (v.len() == expected
        && v.bytes()
            .skip(4)
            .chain(v.bytes().take(4))
            .fold(0u32, |n, c| {
                let digit = (c as char).to_digit(36).unwrap();
                (n * if digit >= 10 { 100 } else { 10 } + digit) % 97
            })
            == 1)
        .then_some(v)
}

pub(super) fn currency(raw: &str) -> Option<String> {
    let v = raw.trim().trim_end_matches('.').to_uppercase();
    let code = match v.as_str() {
        "R$" | "REAL" | "REAIS" => "BRL",
        "€" | "EURO" => "EUR",
        "ZŁ" | "ZŁOTY" => "PLN",
        "₽" | "РУБ" | "РУБЛИ" | "РОССИЙСКИЙ РУБЛЬ" => "RUB",
        "฿" | "บาท" | "บาทไทย" => "THB",
        "₫" | "Đ" | "ĐỒNG" | "VNĐ" => "VND",
        "ر.س" | "ريال سعودي" => "SAR",
        "د.إ" | "درهم إماراتي" => "AED",
        "ج.م" | "جنيه مصري" => "EGP",
        "USD" | "EUR" | "GBP" | "CNY" | "JPY" | "BRL" | "RUB" | "PLN" | "THB" | "VND" | "AED"
        | "SAR" | "EGP" | "QAR" | "KWD" | "OMR" | "BHD" | "JOD" | "INR" | "HKD" | "SGD" | "CHF"
        | "TRY" | "AUD" | "CAD" | "NZD" | "NOK" | "DKK" | "SEK" | "CZK" | "IDR" | "MYR" | "PHP"
        | "KZT" | "UZS" | "BYN" | "UAH" | "RON" | "AOA" | "MZN" | "CVE" | "MAD" | "TND" | "DZD"
        | "ZAR" | "NGN" | "GHS" | "KES" | "XOF" | "XAF" | "GNF" | "IQD" => &v,
        _ => return None,
    };
    Some(code.to_owned())
}

fn number(token: &str, currency: &str) -> Option<Decimal> {
    let precision = match currency {
        "BHD" | "JOD" | "KWD" | "OMR" | "TND" => 3,
        "VND" | "JPY" | "XOF" | "XAF" | "GNF" => 0,
        _ => 2,
    };
    let decimal = token.rfind(['.', ',']).and_then(|i| {
        let scale = token.len() - i - 1;
        // Ambiguous single separators with three digits are only accepted
        // for a currency whose scale is known to be zero or three.
        (scale <= 2 || (scale == 3 && precision == 3)).then_some(i)
    });
    let (whole, frac) = if let Some(i) = decimal {
        let decimals = &token[i + 1..];
        if decimals.is_empty()
            || !decimals.bytes().all(|b| b.is_ascii_digit())
            || token[..i].contains(token.as_bytes()[i] as char)
            || (precision == 0 && decimals.bytes().any(|b| b != b'0'))
        {
            return None;
        }
        (&token[..i], Some(decimals))
    } else {
        if precision != 0 && token.matches(['.', ',']).count() == 1 {
            return None;
        }
        (token, None)
    };
    if whole.is_empty() {
        return None;
    }
    if let Some(sep) = whole.chars().find(|c| !c.is_ascii_digit()) {
        if !matches!(sep, ',' | '.' | ' ') {
            return None;
        }
        let mut pieces = whole.split(sep);
        let first = pieces.next()?;
        if !(1..=3).contains(&first.len())
            || !first.bytes().all(|x| x.is_ascii_digit())
            || !pieces.all(|part| part.len() == 3 && part.bytes().all(|x| x.is_ascii_digit()))
        {
            return None;
        }
    }
    let mut norm = whole.replace([' ', '.', ','], "");
    if let Some(s) = frac {
        norm.push('.');
        norm.push_str(s)
    }
    Decimal::from_str_exact(&norm).ok()
}

pub(super) fn money(s: &str, code: &str) -> Option<(Decimal, Option<String>)> {
    let normalized = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let (mut val, mut sign) = match normalized.strip_prefix('(') {
        Some(inner) => (inner.strip_suffix(')')?.trim(), Some(-1)),
        None => (normalized.as_str(), None),
    };
    for (suffix, sgn) in [("DR", -1), ("CR", 1), ("-", -1)] {
        if let Some(v) = val.strip_suffix(suffix) {
            if sign.replace(sgn).is_some() {
                return None;
            }
            val = v.trim_end();
            break;
        }
    }
    let mut unit = None;
    if let Some(n) = val.find(|c: char| c.is_ascii_digit() || matches!(c, '+' | '-')) {
        if n != 0 {
            unit = Some(currency(&val[..n])?);
            val = &val[n..];
        }
    }
    if val.starts_with(['-', '+']) {
        if sign
            .replace(if val.starts_with('-') { -1 } else { 1 })
            .is_some()
        {
            return None;
        }
        val = val[1..].trim_start()
    }
    let end = val.rfind(|c: char| c.is_ascii_digit())? + 1;
    if val.len() > end {
        let trailing = currency(&val[end..])?;
        if unit.as_ref().is_some_and(|u| *u != trailing) {
            return None;
        }
        unit = Some(trailing)
    }
    let v = number(&val[..end], unit.as_deref().unwrap_or(code))?;
    Some((if sign == Some(-1) { -v } else { v }, unit))
}

fn day(year: i32, month: u32, d: u32, lang: &str) -> Option<NaiveDate> {
    let y = if lang == "th" && (2443..=2742).contains(&year) {
        year - 543
    } else {
        year
    };
    if !(1900..=2199).contains(&y) {
        return None;
    }
    NaiveDate::from_ymd_opt(y, month, d)
}

pub(super) fn dates(s: &str, lang: &str) -> Option<Vec<NaiveDate>> {
    let s = fold(s).replace("พ.ศ.", "").replace(" г.", "");
    let mut dates = vec![];
    let numeric =
        rx!(r"(?:[0-9]{4}[./-][0-9]{1,2}[./-][0-9]{1,2}|[0-9]{1,2}[./-][0-9]{1,2}[./-][0-9]{4})");
    for m in numeric.find_iter(&s) {
        let v = m.as_str();
        if s[..m.start()].ends_with(|c: char| c.is_ascii_digit())
            || s[m.end()..].starts_with(|c: char| c.is_ascii_digit())
        {
            return None;
        }
        let mut split = v.split(['-', '.', '/']);
        let a = split.next()?;
        let b = split.next()?.parse().ok()?;
        let c = split.next()?;
        let (y, d) = if a.len() == 4 { (a, c) } else { (c, a) };
        dates.push(day(y.parse().ok()?, b, d.parse().ok()?, lang)?)
    }
    if dates.is_empty() {
        let named=match lang{
            "pt"=>"janeiro fevereiro marco abril maio junho julho agosto setembro outubro novembro dezembro",
            "pl"=>"stycznia lutego marca kwietnia maja czerwca lipca sierpnia wrzesnia pazdziernika listopada grudnia",
            "ru"=>"января февраля марта апреля мая июня июля августа сентября октября ноября декабря",
            "th"=>"มกราคม กุมภาพันธ์ มีนาคม เมษายน พฤษภาคม มิถุนายน กรกฎาคม สิงหาคม กันยายน ตุลาคม พฤศจิกายน ธันวาคม",
            "ar"=>"يناير فبراير مارس ابريل مايو يونيو يوليو اغسطس سبتمبر اكتوبر نوفمبر ديسمبر",
            _=>"",
        };
        let words = rx!(r"(?:^|[^\p{N}])([0-9]{1,2}) (?:de )?([\p{L}\p{M}]+) (?:de )?([0-9]{4})\b");
        if lang == "vi" {
            for cap in
                rx!(r"(?:ngay )?([0-9]{1,2}) thang ([0-9]{1,2}) nam ([0-9]{4})\b").captures_iter(&s)
            {
                dates.push(day(
                    cap[3].parse().ok()?,
                    cap[2].parse().ok()?,
                    cap[1].parse().ok()?,
                    lang,
                )?)
            }
        } else {
            for cap in words.captures_iter(&s) {
                let m = named.split_whitespace().position(|name| name == &cap[2])? + 1;
                dates.push(day(
                    cap[3].parse().ok()?,
                    m as u32,
                    cap[1].parse().ok()?,
                    lang,
                )?)
            }
        }
    }
    if dates.is_empty() || dates.len() > 2 || dates.windows(2).any(|p| p[0] > p[1]) {
        None
    } else {
        Some(dates)
    }
}
