//! Scan routing and reading order at the PDFium boundary. The sheet reader
//! and OCR decoder already provide logical strings; never reverse them here.
use std::{collections::BTreeSet, ops::RangeInclusive};

pub(crate) fn profile(name: &str) -> Result<&str, String> {
    match name {
        "" | "auto" => Ok("auto"),
        "zh" | "latin" | "cyrillic" | "arabic" | "thai" => Ok(name),
        _ => Err("未知识别文字类型，请重新选择".into()),
    }
}

pub(super) fn summarize_ocr(profiles: &[(usize, String)], pages: RangeInclusive<usize>) -> String {
    let set: BTreeSet<_> = profiles
        .iter()
        .filter(|(p, _)| pages.contains(p))
        .map(|(_, m)| m.as_str())
        .collect();
    match set.len() {
        0 => String::new(),
        1 => set.first().unwrap().to_string(),
        _ => "mixed".into(),
    }
}

pub(crate) fn is_digit(c: char) -> bool {
    matches!(c,'0'..='9'|'٠'..='٩'|'۰'..='۹'|'๐'..='๙'|'０'..='９')
}

// In a visual left-to-right glyph stream the letter forms in Arabic
// Presentation Forms-B must be joined back to base letters. The four lam-alef
// ligatures are expanded in visual order before reversing the RTL span.
fn base(c: char) -> &'static str {
    match c {
        '\u{fe80}' => "ء",
        '\u{fe81}'..='\u{fe82}' => "آ",
        '\u{fe83}'..='\u{fe84}' => "أ",
        '\u{fe85}'..='\u{fe86}' => "ؤ",
        '\u{fe87}'..='\u{fe88}' => "إ",
        '\u{fe89}'..='\u{fe8c}' => "ئ",
        '\u{fe8d}'..='\u{fe8e}' => "ا",
        '\u{fe8f}'..='\u{fe92}' => "ب",
        '\u{fe93}'..='\u{fe94}' => "ة",
        '\u{fe95}'..='\u{fe98}' => "ت",
        '\u{fe99}'..='\u{fe9c}' => "ث",
        '\u{fe9d}'..='\u{fea0}' => "ج",
        '\u{fea1}'..='\u{fea4}' => "ح",
        '\u{fea5}'..='\u{fea8}' => "خ",
        '\u{fea9}'..='\u{feaa}' => "د",
        '\u{feab}'..='\u{feac}' => "ذ",
        '\u{fead}'..='\u{feae}' => "ر",
        '\u{feaf}'..='\u{feb0}' => "ز",
        '\u{feb1}'..='\u{feb4}' => "س",
        '\u{feb5}'..='\u{feb8}' => "ش",
        '\u{feb9}'..='\u{febc}' => "ص",
        '\u{febd}'..='\u{fec0}' => "ض",
        '\u{fec1}'..='\u{fec4}' => "ط",
        '\u{fec5}'..='\u{fec8}' => "ظ",
        '\u{fec9}'..='\u{fecc}' => "ع",
        '\u{fecd}'..='\u{fed0}' => "غ",
        '\u{fed1}'..='\u{fed4}' => "ف",
        '\u{fed5}'..='\u{fed8}' => "ق",
        '\u{fed9}'..='\u{fedc}' => "ك",
        '\u{fedd}'..='\u{fee0}' => "ل",
        '\u{fee1}'..='\u{fee4}' => "م",
        '\u{fee5}'..='\u{fee8}' => "ن",
        '\u{fee9}'..='\u{feec}' => "ه",
        '\u{feed}'..='\u{feee}' => "و",
        '\u{feef}'..='\u{fef0}' => "ى",
        '\u{fef1}'..='\u{fef4}' => "ي",
        '\u{fef5}'..='\u{fef6}' => "آل",
        '\u{fef7}'..='\u{fef8}' => "أل",
        '\u{fef9}'..='\u{fefa}' => "إل",
        '\u{fefb}'..='\u{fefc}' => "ال",
        _ => "",
    }
}

fn rtl(c: char) -> bool {
    matches!(c,'\u{0621}'..='\u{063a}'|'\u{0641}'..='\u{064a}'|'\u{0671}'..='\u{06d3}'|'\u{fe80}'..='\u{fefc}')
}
fn logical(line: &str) -> String {
    let mut text = String::new();
    for c in line.chars() {
        if matches!(c,'\u{064b}'..='\u{065f}'|'\u{0640}'|'\u{200e}'|'\u{200f}'|'\u{061c}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        {
            continue;
        }
        let normalized = base(c);
        if normalized.is_empty() {
            text.push(c)
        } else {
            text.push_str(normalized)
        }
    }
    // Preserve left-to-right numeric/Latin runs, including dates, signed
    // balances, native digits and compound IDs, as atomic spans.
    let mut fixed = String::new();
    let mut spans = text.split_inclusive(rtl).collect::<Vec<_>>();
    let mut tail = String::new();
    while let Some(span) = spans.pop() {
        let mut it = span.chars();
        let ch = it.next_back().unwrap();
        if rtl(ch) {
            fixed.push(ch);
            tail.push_str(it.as_str());
        } else {
            tail.push_str(span);
        }
        let body = tail.trim();
        if body.is_empty() {
            fixed.push_str(&tail);
        } else {
            let left = tail.len() - tail.trim_start().len();
            let right = tail.len() - tail.trim_end().len();
            fixed.push_str(&tail[tail.len() - right..]);
            if let Some(value) = body.strip_suffix(':') {
                fixed.push(':');
                fixed.push(' ');
                fixed.push_str(value.trim_end());
            } else {
                fixed.push_str(body)
            }
            fixed.push_str(&tail[..left]);
        }
        tail.clear();
    }
    let anchors = |s: &str| {
        [
            "كشف",
            "حساب",
            "رصيد",
            "البنك",
            "البريد",
            "العملة",
            "اسم",
            "مجموع",
            "إجمالي",
            "تاريخ",
            "رقم",
            "بنك",
            "عميل",
            "الختامي",
        ]
        .iter()
        .filter(|w| s.contains(**w))
        .count()
    };
    if anchors(&text) > anchors(&fixed) {
        text
    } else {
        fixed
    }
}

pub(crate) fn pdf_order(text: String) -> String {
    if !text.chars().any(rtl) {
        return text;
    }
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        if line.chars().filter(|&c| rtl(c)).take(2).count() < 2 {
            out.push_str(line);
        } else {
            out.push_str(&logical(line.trim_end_matches('\n')));
            if line.ends_with('\n') {
                out.push('\n')
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn visual_arabic_keeps_number_sign_and_period() {
        let input = "00123456 :باسحلا مقر\n-١٢٣٫٥٠ :يماتخلا ديصرلا\n30/11/2026 :خيرات\n";
        let actual = pdf_order(input.to_owned());
        assert_eq!(
            actual,
            "رقم الحساب: 00123456\nالرصيد الختامي: -١٢٣٫٥٠\nتاريخ: 30/11/2026\n"
        );
        assert_eq!(pdf_order(actual.clone()), actual);
        assert_eq!(
            pdf_order("IBAN PL 12\nบัญชี ๐๑\n".into()),
            "IBAN PL 12\nบัญชี ๐๑\n"
        );
        assert_eq!(pdf_order("12 :ﻢﻗﺭ".into()), "رقم: 12");
    }
    #[test]
    fn page_sources_and_profile_allowlist() {
        let used = vec![
            (1, "latin".to_string()),
            (2, "latin".to_string()),
            (4, "thai".to_string()),
        ];
        assert_eq!(summarize_ocr(&used, 1..=2), "latin");
        assert_eq!(summarize_ocr(&used, 2..=4), "mixed");
        assert_eq!(summarize_ocr(&used, 3..=3), "");
        assert!(profile("../model").is_err());
        assert_eq!(profile("").unwrap(), "auto");
        assert_eq!("٠۳๗９9".chars().filter(|&c| is_digit(c)).count(), 5);
    }
}
