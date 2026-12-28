use super::*;

// This text-only reader does not launch a browser, execute markup, fetch links,
// resolve external entities or read anything outside the supplied buffer.
pub(crate) fn html_text(bytes: &[u8]) -> Result<String, String> {
    if bytes.len() > 16 * 1024 * 1024 || bytes.contains(&0) {
        return Err("网页文件过大或编码不支持，请另存为 UTF-8 网页".into());
    }
    let input = match std::str::from_utf8(bytes) {
        Ok(s) => std::borrow::Cow::Borrowed(s.trim_start_matches('\u{feff}')),
        Err(_) => encoding_rs::WINDOWS_1250
            .decode_without_bom_handling_and_without_replacement(bytes)
            .ok_or("网页编码不支持，请另存为 UTF-8")?,
    };
    let mut out = String::with_capacity(input.len());
    let mut ignored: Option<String> = None;
    let mut rest = input.as_ref();
    while let Some((before, after)) = rest.split_once('<') {
        if ignored.is_none() {
            out.push_str(before)
        }
        if let Some(c) = after.strip_prefix("!--") {
            rest = c.split_once("-->").map_or("", |(_, right)| right);
            continue;
        }
        let (tag, tail) = after.split_once('>').ok_or("网页不完整，请核实原件")?;
        rest = tail;
        let name = tag
            .split_whitespace()
            .next()
            .unwrap_or("")
            .trim_end_matches('/')
            .to_ascii_lowercase();
        if let Some(end) = &ignored {
            if name == *end {
                ignored = None
            }
            continue;
        }
        match name.as_str() {
            "head" | "script" | "style" | "iframe" | "noscript" | "template" | "object" => {
                ignored = Some(format!("/{name}"))
            }
            "tr" | "/tr" | "br" | "p" | "/p" | "div" | "/div" => out.push('\n'),
            "td" | "th" | "/td" | "/th" => out.push('\t'),
            _ => {}
        }
    }
    if ignored.is_none() {
        out.push_str(rest)
    }
    let plain = rx!(r"(?i)&(?:nbsp|amp|#(?:[0-9]{1,7}|x[0-9a-f]{1,6}));").replace_all(
        &out,
        |c: &regex::Captures<'_>| {
            let s = c[0].to_ascii_lowercase();
            let s = &s[1..s.len() - 1];
            let ch = match s {
                "nbsp" => ' ',
                "amp" => '&',
                _ => if let Some(n) = s.strip_prefix("#x") {
                    u32::from_str_radix(n, 16).ok()
                } else {
                    s[1..].parse().ok()
                }
                .and_then(char::from_u32)
                .filter(|c| !c.is_control())
                .unwrap_or(' '),
            };
            ch.to_string()
        },
    );
    let result = plain
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    if result.is_empty() {
        Err("网页中没有可读取的表格文字".into())
    } else {
        Ok(result)
    }
}

pub(super) fn read(s: &str) -> Option<Row> {
    let clean = fold(s);
    let text = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let kind = rx!(r"IZVOD (TEKUCEG|DEVIZNOG) RACUNA").captures(&text)?;
    let mut r = Row {
        daily: true,
        format: format!("lite2:html:izvod:{}", &kind[1]),
        format_name: "塞尔维亚语 · 网页日结单".into(),
        ..Default::default()
    };
    if text.matches("IZVOD TEKUCEG RACUNA").count() + text.matches("IZVOD DEVIZNOG RACUNA").count()
        > 1
        || text.matches("NOVO STANJE").count() > 1
    {
        add(&mut r.issues, "网页包含多份日结单，请拆分原件后逐户确认");
        return Some(r);
    }
    let h = text.split("PRIMALAC").next()?;
    if let Some(c) = rx!(r"\bRACUN ?: *([0-9]{3}-[0-9]{11,15}(?:-[0-9]{2})?)(?: |$)").captures(h) {
        r.account = c[1].to_owned()
    }
    let holder = if &kind[1] == "TEKUCEG" {
        rx!(r"(?im)^[0-9]{1,2}:[0-9]{2} +([^\n]+)").captures(s)
    } else {
        rx!(r"(?im)^ra[čc]un *: *[0-9-]+ +([^\n]+)").captures(s)
    };
    if let Some(c) = holder {
        let name = c[1].trim();
        if name.len() <= 200 && name.chars().any(char::is_alphabetic) && !name.contains(':') {
            r.company = name.to_owned()
        }
    }
    if let Some(c) = rx!(r"(?:VALUTA *:|PODACI O STANJU I PROMETU) +([A-Z]{3})\b").captures(h) {
        r.currency = c[1].to_owned()
    }
    if let Some(c) = rx!(r"BROJ IZVODA *: *([0-9]+)").captures(h) {
        r.sequence = c[1].to_owned();
        add(&mut r.evidence, c[0].to_owned())
    }
    if let Some(c) = rx!(r"DATUM IZVODA *: *([0-9]{1,2}\.[0-9]{1,2}\.[0-9]{2,4})\b").captures(h) {
        if let Some(d) = ymd(&c[1]) {
            r.date = d.to_string()
        }
        add(&mut r.evidence, c[0].to_owned())
    }
    let mut opening = None;
    if let Some(c) = rx!(r"STARO STANJE *: *(\S+)").captures(h) {
        opening = euro(&c[1]);
        if let Some(o) = opening {
            r.opening = o.to_string()
        }
        add(&mut r.evidence, c[0].to_owned())
    }
    let mut closing = None;
    if let Some(c) = rx!(r"NOVO STANJE *: *(\S+)").captures(h) {
        closing = euro(&c[1]);
        if let Some(v) = closing {
            r.balance = v.to_string()
        }
        add(&mut r.evidence, c[0].to_owned())
    }
    let mut calc = None;
    if let Some(c) = rx!(r"PROMET *: *(\S+) +(\S+)").captures(h) {
        if h.contains("NA TERET U KORIST") {
            r.proof.totals(opening, euro(&c[2]), euro(&c[1]), closing);
            calc = opening.and_then(|o| o.checked_sub(euro(&c[1])?)?.checked_add(euro(&c[2])?));
        }
        add(&mut r.evidence, c[0].to_owned())
    }
    if let (Some(check), Some(actual)) = (calc, closing) {
        if check != actual {
            add(&mut r.candidates, std::mem::take(&mut r.balance));
            add(&mut r.issues, "日结单的期初余额减支出加收入与期末余额不符")
        }
    } else {
        add(&mut r.issues, "日结单缺少可验证的期初、收支或期末余额")
    }
    if r.sequence.is_empty() {
        add(&mut r.issues, "缺少日结单序号，请核实是否连续")
    }
    Some(r)
}
