//! Page-space digit lookup. PDFium applies the same crop box and page rotation
//! as the preview, so the resulting rectangles are independent of render DPI.
use super::{Handle, Ptr};
type Rect = [f64; 4]; // left, right, bottom, top in PDF points
const GRID: i32 = 100_000;

fn digit(c: char) -> Option<char> {
    match c {
        '0'..='9' => Some(c),
        '０'..='９' => char::from_u32(c as u32 - '０' as u32 + '0' as u32),
        _ => None,
    }
}

fn number(s: &str) -> String {
    s.chars().filter_map(digit).collect()
}

// Do not match a zero value inside an account number. A monetary display may
// discard terminal decimal zeroes, but never trim bare account digits.
fn normalized(s: &str) -> String {
    let Some((before, after)) = s.rsplit_once(['.', ',', '，', '．']) else {
        return number(s);
    };
    let suffix = number(after);
    if !(1..=2).contains(&suffix.len()) {
        return number(s);
    }
    let fraction = suffix.trim_end_matches('0');
    if fraction.is_empty() {
        number(before)
    } else {
        number(before) + "." + fraction
    }
}

fn neighboring([x, r, b, t]: Rect, [nx, nr, nb, nt]: Rect) -> bool {
    let em = (t - b).max(nt - nb).max(r - x).max(nr - nx);
    // Follow the native PDF text direction, including pages with vertical
    // text streams, without accidentally joining neighbouring table columns.
    let horizontal = (nt + nb - t - b).abs() < em && (nx - r).abs() < em * 1.32;
    let vertical = (nx + nr - x - r).abs() < em * 0.7
        && ((nb - t).abs() < em * 0.65 || (nt - b).abs() < em * 0.65);
    horizontal || vertical
}

#[derive(Default)]
struct Token {
    text: String,
    bounds: Option<Rect>,
    last: Option<Rect>,
}

impl Token {
    fn add(&mut self, c: char, [x, r, b, t]: Rect) {
        self.text.push(c);
        self.last = Some([x, r, b, t]);
        self.bounds = Some(match self.bounds {
            Some([x0, r0, b0, t0]) => [x.min(x0), r.max(r0), b.min(b0), t.max(t0)],
            None => [x, r, b, t],
        });
    }
    fn finish(&mut self, digits: &str, hits: &mut Vec<Rect>) {
        if let Some(rect) = self.bounds {
            if normalized(&self.text) == digits {
                hits.push(rect)
            }
        }
        self.text.clear();
        self.bounds = None;
        self.last = None;
    }
}

impl super::Page<'_> {
    pub fn locate(&self, term: &str) -> Result<Vec<[f64; 4]>, String> {
        let digits = normalized(term);
        if digits.is_empty() {
            return Ok(vec![]);
        }
        // SAFETY: Page and its parent library remain live under pdf::read's
        // mutex for the full callback. The text handle closes before the page.
        unsafe {
            let l = self.0;
            let load = sym!(l,FPDFText_LoadPage,(Ptr)->Ptr);
            let close = sym!(l, FPDFText_ClosePage, (Ptr));
            let count = sym!(l,FPDFText_CountChars,(Ptr)->i32);
            let unicode = sym!(l,FPDFText_GetUnicode,(Ptr,i32)->u32);
            let bounds =
                sym!(l,FPDFText_GetCharBox,(Ptr,i32,*mut f64,*mut f64,*mut f64,*mut f64)->i32);
            let device =
                sym!(l,FPDF_PageToDevice,(Ptr,i32,i32,i32,i32,i32,f64,f64,*mut i32,*mut i32)->i32);
            let text = load(self.1);
            if text.is_null() {
                return Ok(vec![]);
            }
            let _handle = Handle(text, close);
            let mut tok = Token::default();
            let mut hits = Vec::new();
            for i in 0..count(text) {
                let c = char::from_u32(unicode(text, i)).unwrap_or_default();
                if c.is_whitespace() || matches!(c, '\u{ad}' | '\u{200b}') {
                    continue;
                }
                if digit(c).is_none() {
                    if matches!(c, ',' | '.' | '，' | '．' | '-' | '/' | '’' | '\'') {
                        if tok.bounds.is_some() {
                            tok.text.push(c);
                        }
                    } else {
                        tok.finish(&digits, &mut hits);
                    }
                    continue;
                }
                let (mut x, mut r, mut b, mut t) = (0., 0., 0., 0.);
                if bounds(text, i, &mut x, &mut r, &mut b, &mut t) == 0 || !(x < r && b < t) {
                    tok.finish(&digits, &mut hits);
                    continue;
                }
                let current = [x, r, b, t];
                if tok.last.is_some_and(|prev| !neighboring(prev, current)) {
                    tok.finish(&digits, &mut hits);
                }
                tok.add(c, current);
            }
            tok.finish(&digits, &mut hits);
            let point = |x, y| {
                let (mut dx, mut dy) = (0, 0);
                let ok = device(self.1, 0, 0, GRID, GRID, 0, x, y, &mut dx, &mut dy);
                let unit = |v: i32| v.clamp(0, GRID) as f64 / GRID as f64;
                (ok != 0).then_some((unit(dx), unit(dy)))
            };
            Ok(hits
                .into_iter()
                .filter_map(|[x, r, b, t]| {
                    let (a, c) = point(x, b)?;
                    let (d, e) = point(r, t)?;
                    (a != d && c != e).then_some([a.min(d), c.min(e), (a - d).abs(), (c - e).abs()])
                })
                .collect())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn supports_localized_amounts_and_preserves_identifiers() {
        for (source, term, expected) in [
            ("０0 123", "00123", true),
            ("1,210.00", "1210", true),
            ("1 210,20", "1210.20", true),
            ("1.000", "1", false),
            ("10100", "101", false),
            ("101.00", "10100", false),
            ("00123", "123", false),
        ] {
            assert_eq!(normalized(source) == normalized(term), expected);
        }
    }
    #[test]
    fn keep_amounts_in_separate_columns_and_rows() {
        let a = [10., 14., 21., 28.];
        assert!(neighboring(a, [18., 22., 21., 28.]));
        assert!(!neighboring(a, [46., 50., 21., 28.]));
        assert!(!neighboring(a, [15., 19., 10., 17.]));
    }
}
