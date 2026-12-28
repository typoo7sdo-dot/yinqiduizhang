//! The original detector and direction classifier are shared. Only the CTC
//! recognizer varies. Do not combine amounts from different OCR passes.
use super::{crops, decode, error, layout, load, Region, BATCH};
use image::RgbImage;
use ort::session::Session;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

#[derive(Debug, Copy, Clone, Hash, Eq, PartialEq)]
pub(super) enum Profile {
    Zh,
    Latin,
    Cyrillic,
    Arabic,
    Thai,
}

const EXTRAS: [Profile; 4] = [
    Profile::Latin,
    Profile::Cyrillic,
    Profile::Arabic,
    Profile::Thai,
];

impl Profile {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Zh => "zh",
            Self::Latin => "latin",
            Self::Cyrillic => "cyrillic",
            Self::Arabic => "arabic",
            Self::Thai => "thai",
        }
    }
    pub(super) fn parse(name: &str) -> Result<Option<Self>, String> {
        match name {
            "auto" => Ok(None),
            "zh" => Ok(Some(Self::Zh)),
            _ => EXTRAS
                .iter()
                .copied()
                .find(|p| p.name() == name)
                .map(Some)
                .ok_or_else(|| "不支持的离线 OCR 文字类型".into()),
        }
    }
}

pub(super) struct Readers {
    pub(super) dir: PathBuf,
    // One worker handles all pages in one document. Cache only model state.
    loaded: HashMap<Profile, Result<Reader, String>>,
}

impl Readers {
    pub(super) fn open(dir: PathBuf) -> Result<Self, String> {
        let mut readers = Self {
            dir,
            loaded: HashMap::new(),
        };
        readers.require(Profile::Zh)?;
        Ok(readers)
    }

    pub(super) fn require(&mut self, p: Profile) -> Result<&mut Reader, String> {
        self.loaded
            .entry(p)
            .or_insert_with(|| Reader::open(&self.dir, p))
            .as_mut()
            .map_err(|msg| msg.clone())
    }

    pub(super) fn recognize(
        &mut self,
        image: &RgbImage,
        regions: &[Region],
        choice: Option<Profile>,
    ) -> Result<(String, String), String> {
        if let Some(p) = choice {
            let cells = self.require(p)?.run_page(image, regions)?;
            return Ok(page(cells, p));
        }
        let base = self.require(Profile::Zh)?.run(image, regions)?;
        if established(&base) {
            return Ok(page(base, Profile::Zh));
        }
        let sample = sample_regions(&base);
        if sample.len() >= 2 {
            let mut scores = Vec::new();
            for p in EXTRAS {
                // A missing optional pack cannot suppress a usable original
                // result. Explicit selection, above, always reports the error.
                if let Ok(reading) = self.require(p).and_then(|r| r.run(image, &sample)) {
                    if let Some(score) = evidence(p, &reading) {
                        scores.push((score, p));
                    }
                }
            }
            if let Some(p) = winner(&mut scores) {
                if let Ok(cells) = self.require(p)?.run_page(image, regions) {
                    // Batching with wider crops can change the actual decoding.
                    // Recheck the evidence on the final pass, not just the probe.
                    if evidence(p, &cells).is_some() {
                        return Ok(page(cells, p));
                    }
                }
            }
        }
        Ok(page(base, Profile::Zh))
    }
}

pub(super) struct Reader {
    model: Session,
    alphabet: Vec<String>,
    profile: Profile,
}

struct Cell {
    region: Region,
    text: String,
    score: f32,
}

impl Reader {
    fn open(dir: &Path, profile: Profile) -> Result<Self, String> {
        let path = match profile {
            Profile::Zh => dir.join("rec.onnx"),
            _ => dir
                .join("multilingual")
                .join(format!("{}.onnx", profile.name())),
        };
        if !path.is_file() {
            return Err(format!(
                "离线 OCR 识别模型缺失（{}），请检查安装资源",
                profile.name()
            ));
        }
        let model = load(&path)?;
        let chars = match model.metadata().map_err(error)?.custom("character") {
            Some(data) if !data.is_empty() => data,
            _ => std::fs::read_to_string(path.with_extension("txt"))
                .map_err(|_| format!("离线 OCR 模型缺少字符表（{}）", profile.name()))?,
        };
        let mut alphabet = vec![String::new()];
        alphabet.extend(
            chars
                .trim_start_matches('\u{feff}')
                .lines()
                .map(str::to_owned),
        );
        if alphabet.len() < 2 || alphabet[1..].iter().any(String::is_empty) {
            return Err("离线 OCR 字符表无效".into());
        }
        // Blank at index zero, optional explicit final space in the dictionary.
        if alphabet.last().is_some_and(|s| s != " ") {
            alphabet.push(" ".into())
        }
        Ok(Self {
            model,
            alphabet,
            profile,
        })
    }

    /// Arabic mixed-language crops can yield a good label but drop the
    /// adjoining amount. Retry at an interior gutter using the same reader.
    /// Do so only on the selected page and for at most 16 expected fields.
    fn run_page(&mut self, image: &RgbImage, regions: &[Region]) -> Result<Vec<Cell>, String> {
        let mut cells = self.run(image, regions)?;
        if self.profile == Profile::Arabic {
            let mut indices = Vec::new();
            let mut halves = Vec::new();
            for (i, cell) in cells.iter().enumerate() {
                if indices.len() >= 16 {
                    break;
                }
                if [
                    "رصيد",
                    "عملة",
                    "الحساب",
                    "تاريخ",
                    "السحوبات",
                    "الإيداعات",
                    "المدين",
                    "الدائن",
                ]
                .iter()
                .any(|s| cell.text.contains(s))
                {
                    if let Some(pair) = gutter(image, cell.region) {
                        indices.push(i);
                        halves.extend(pair);
                    }
                }
            }
            let split = self.run(image, &halves)?;
            for (i, pair) in indices.into_iter().zip(split.chunks_exact(2)) {
                if let Some(v) = rejoin(&cells[i].text, &pair[0], &pair[1]) {
                    cells[i].text = v;
                    cells[i].score = pair[0].score.min(pair[1].score);
                }
            }
        }
        Ok(cells)
    }

    fn run(&mut self, image: &RgbImage, regions: &[Region]) -> Result<Vec<Cell>, String> {
        let mut cells = Vec::with_capacity(regions.len());
        for batch in regions.chunks(BATCH) {
            let minimum = if self.profile == Profile::Zh { 64 } else { 320 };
            let width = batch
                .iter()
                .map(Region::rec_width)
                .max()
                .unwrap_or(0)
                .max(minimum)
                .next_multiple_of(16);
            let out = self
                .model
                .run(ort::inputs![crops(image, batch, width)?])
                .map_err(error)?;
            let (shape, logits) = out[0].try_extract_tensor::<f32>().map_err(error)?;
            if shape.len() != 3
                || shape[0] as usize != batch.len()
                || shape[2] as usize != self.alphabet.len()
                || shape[1] <= 0
            {
                return Err(format!(
                    "识别模型与字符表不匹配（{}，{shape:?}，{}）",
                    self.profile.name(),
                    self.alphabet.len()
                ));
            }
            for (&region, chars) in batch
                .iter()
                .zip(logits.chunks_exact(logits.len() / batch.len()))
            {
                let (text, score) = decode(chars, &self.alphabet);
                cells.push(Cell {
                    region,
                    text,
                    score,
                });
            }
        }
        if self.profile == Profile::Arabic {
            arabic_order(&mut cells)
        }
        Ok(cells)
    }
}

fn page(cells: Vec<Cell>, p: Profile) -> (String, String) {
    let visible = cells
        .into_iter()
        .filter(|c| c.score > 0.4 && !c.text.trim().is_empty())
        .map(|c| (c.region, c.text))
        .collect();
    (layout(visible, p == Profile::Arabic), p.name().into())
}

/// Respect previously-supported summaries, including African bank templates,
/// regardless of narration, third-party names and the document's file name.
fn established(cells: &[Cell]) -> bool {
    let legacy = [
        "CLOSINGBALANCE",
        "ACCOUNTSTATEMENT",
        "BANKSTATEMENT",
        "OPENINGBALANCE",
        "STATEMENTOFACCOUNT",
        "STATEMENTFROMDATE",
        "ACCOUNTNUMBER",
        "SOLDEDECL",
        "SOLDEAU",
        "SOLDEFINAL",
        "NOUVEAUSOLDE",
        "EXTRAITDECOMPTE",
        "RELEVEDECOMPTE",
        "RELEVÉDECOMPTE",
        "KONTOSTAND",
        "KONTOAUSZUG",
        "KONTONUMMER",
        "KONTOAUSZÜGE",
        "KONTOAUSZUGE",
        "KONTO-NR",
        "KONTOINHABER",
        "TAGESAUSZUG",
        "BUCHUNGSTAG",
        "BUCHUNGSDATUM",
        "BUCHUNGSTEXT",
        "VERWENDUNGSZWECK",
        "WERTSTELLUNG",
        "ANFANGSSALDO",
        "SCHLUSSSALDO",
        "AKTUELLERSALDO",
        "NEUERSALDO",
        "ALTERSALDO",
        "ENDSALDO",
        "HESAPOZETI",
        "HESAPÖZETİ",
        "CONSULTADEMOVIMIENTOS",
        "开户行",
        "账户号码",
        "对账单",
        "期末余额",
        "账号",
        "本期余额",
    ];
    let text = cells
        .iter()
        .filter(|cell| cell.score >= 0.62)
        .map(|c| compact(&c.text))
        .collect::<Vec<_>>()
        .join("\n");
    legacy.iter().any(|s| text.contains(s))
}

fn sample_regions(cells: &[Cell]) -> Vec<Region> {
    // Prefer wide labels; a block of digits is not script evidence. Include
    // both the first few labels and late summary fields even on long pages.
    let mut wide = cells
        .iter()
        .filter(|c| {
            c.region.rec_width() >= 90
                && !(c.score > 0.7
                    && c.text.chars().any(|s| s.is_ascii_digit())
                    && !c.text.chars().any(char::is_alphabetic))
        })
        .map(|c| c.region)
        .collect::<Vec<_>>();
    wide.sort_by_key(|r| (r.center(), r.x));
    if wide.len() > BATCH {
        let tail = wide.split_off(wide.len() - 2);
        wide.truncate(BATCH - 2);
        wide.extend(tail);
    }
    wide.sort_by_key(Region::rec_width);
    wide
}

fn compact(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_uppercase)
        .collect()
}

const ARABIC_LABELS: &[&str] = &[
    "كشف",
    "الحساب",
    "حساب",
    "رصيد",
    "العملة",
    "الختامي",
    "الإقفال",
    "الافتتاحي",
    "التاريخ",
    "تاريخ",
    "المدين",
    "الدائن",
    "البنك",
];

fn labels(p: Profile) -> &'static [&'static str] {
    match p {
        Profile::Latin => &[
            "EXTRATO",
            "CONTA",
            "SALDO",
            "IDENTIFICADOR",
            "PERÍODO",
            "DÉBITOS",
            "CRÉDITOS",
            "MOEDA",
            "RACHUNKU",
            "WYCIĄG",
            "WYCIAG",
            "WALUTA",
            "KOŃCOWE",
            "OTWARCIA",
            "ZAMKNIĘCIA",
            "TÀIKHOẢN",
            "TAIKHOAN",
            "SỐDƯ",
            "SODU",
            "NGÂNHÀNG",
            "NGANHANG",
            "CUỐIKỲ",
            "SAOKÊ",
            "MOVIMIENTOS",
            "CUENTA",
            "DIVISA",
            "ESTRATTO",
            "CONTO",
            "VALUTA",
            "HESAP",
            "BAKİYE",
            "BAKIYE",
            "TARİH",
            "TARIH",
            "DÖVİZ",
            "IZVOD",
            "RAČUN",
            "STANJE",
        ],
        Profile::Cyrillic => &[
            "ВЫПИСК",
            "СЧЕТ",
            "СЧЁТ",
            "ОСТАТОК",
            "ВАЛЮТ",
            "БАНК",
            "ОБОРОТ",
            "ДЕБЕТ",
            "КРЕДИТ",
            "ПЕРИОД",
        ],
        Profile::Arabic => ARABIC_LABELS,
        Profile::Thai => &[
            "บัญชี",
            "คงเหลือ",
            "ยอด",
            "ธนาคาร",
            "สกุลเงิน",
            "วันที่",
            "รายการ",
            "สิ้นงวด",
        ],
        Profile::Zh => &[],
    }
}

fn script_letter(c: char, p: Profile) -> bool {
    c.is_alphabetic()
        && match p {
            Profile::Latin => {
                matches!(c, 'A'..='Z' | 'a'..='z' | '\u{00c0}'..='\u{024f}' | '\u{1e00}'..='\u{1eff}')
            }
            Profile::Cyrillic => matches!(c, '\u{0400}'..='\u{052f}'),
            Profile::Arabic => {
                matches!(c, '\u{0600}'..='\u{06ff}' | '\u{0750}'..='\u{077f}' | '\u{08a0}'..='\u{08ff}' | '\u{fb50}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}')
            }
            Profile::Thai => matches!(c, '\u{0e00}'..='\u{0e7f}'),
            Profile::Zh => false,
        }
}

/// Reject a confident rendering of the wrong script or a single lucky label.
/// This is a conservative routing score only, never a financial confidence.
fn evidence(profile: Profile, cells: &[Cell]) -> Option<f32> {
    let (mut count, mut total, mut hits) = (0, 0.0, 0);
    // SALDO and VALUTA occur in German and several other established layouts.
    // Repetition, including two "Saldo" cells, is not a language switch.
    // Latin auto-routing requires an independent PT/PL/VI signal. Explicit
    // selection still allows the Latin reader for any language.
    let mut has_locale = profile != Profile::Latin;
    for c in cells {
        if c.score < 0.65
            || c.text
                .chars()
                .filter(|&ch| script_letter(ch, profile))
                .count()
                < 3
        {
            continue;
        }
        count += 1;
        total += c.score;
        let text = compact(&c.text);
        if !has_locale {
            has_locale = [
                "EXTRATO",
                "DACONTA",
                "DECONTA",
                "CONTACORRENTE",
                "MOEDA",
                "CRÉDITOS",
                "DÉBITOS",
                "RACHUNKU",
                "WYCIĄG",
                "WYCIAG",
                "WALUTA",
                "KOŃCOWE",
                "OTWARCIA",
                "ZAMKNIĘCIA",
                "TÀIKHOẢN",
                "TAIKHOAN",
                "SỐDƯ",
                "SODU",
                "NGÂNHÀNG",
                "NGANHANG",
                "CUỐIKỲ",
                "SAOKÊ",
            ]
            .iter()
            .any(|label| text.contains(label));
        }
        if labels(profile).iter().any(|s| text.contains(s)) {
            hits += 1
        }
    }
    if !has_locale || count < 2 || hits < 2 {
        return None;
    }
    let mean = total / count as f32;
    (mean >= 0.76).then_some(mean + 0.04 * hits.min(4) as f32)
}

fn winner(scores: &mut [(f32, Profile)]) -> Option<Profile> {
    scores.sort_by(|a, b| b.0.total_cmp(&a.0));
    let best = scores.first()?;
    if scores.get(1).is_some_and(|next| best.0 - next.0 < 0.04) {
        return None;
    }
    Some(best.1)
}

pub(super) fn arabic_letters(s: &str) -> bool {
    s.chars().any(|c| script_letter(c, Profile::Arabic))
}

/// Some CTC models output Arabic in visual order. Preserve the order of
/// adjacent digits, signs, separators, dates and Latin account identifiers.
fn from_visual(text: &str) -> String {
    let mut out = String::new();
    let mut run = String::new();
    for c in text.chars().rev() {
        if (c.is_alphanumeric() && !script_letter(c, Profile::Arabic)) || "+-−_/.,%٫٬".contains(c)
        {
            run.push(c);
        } else {
            out.extend(run.chars().rev());
            run.clear();
            out.push(c);
        }
    }
    out.extend(run.chars().rev());
    out
}

fn arabic_order(cells: &mut [Cell]) {
    let hits = |s: &str| {
        let t = compact(s);
        ARABIC_LABELS
            .iter()
            .filter(|label| t.contains(**label))
            .count()
    };
    let mut direct = 0;
    let mut reversed = 0;
    for cell in cells.iter().filter(|c| arabic_letters(&c.text)) {
        direct += hits(&cell.text);
        reversed += hits(&from_visual(&cell.text));
    }
    if reversed > direct {
        for cell in cells.iter_mut().filter(|c| arabic_letters(&c.text)) {
            cell.text = from_visual(&cell.text);
        }
    }
}

/// Split only at a visible interior column of whitespace, not within a glyph.
fn gutter(image: &RgbImage, r: Region) -> Option<[Region; 2]> {
    if r.w < 4 * r.h {
        return None;
    }
    let mut gap = 0;
    let mut cut = 0;
    let mut start = r.x;
    for x in r.x..r.x + r.w {
        if (r.y..r.y + r.h).any(|y| image.get_pixel(x, y).0.iter().all(|&v| v < 155)) {
            let width = x - start;
            if width > gap && start > r.x + r.h && x + r.h < r.x + r.w {
                gap = width;
                cut = start + width / 2
            }
            start = x + 1;
        }
    }
    if gap * 4 < r.h {
        return None;
    }
    Some([
        Region { w: cut - r.x, ..r },
        Region {
            x: cut,
            w: r.x + r.w - cut,
            ..r
        },
    ])
}

fn rejoin(original: &str, left: &Cell, right: &Cell) -> Option<String> {
    let (label, value) = if arabic_letters(&left.text) {
        (left, right)
    } else {
        (right, left)
    };
    let letters = |t: &str| {
        t.chars()
            .filter(|&c| script_letter(c, Profile::Arabic))
            .collect::<String>()
    };
    if value.score < 0.8 || label.score < 0.65 || letters(original) != letters(&label.text) {
        return None;
    }
    let text = value.text.trim_matches([' ', ':', '：', '؛']);
    let currency = original.contains("عملة")
        && text.len() == 3
        && text.bytes().all(|c| c.is_ascii_uppercase());
    let numeric = text.chars().any(char::is_numeric)
        && text
            .chars()
            .all(|c| c.is_numeric() || " +-−/.,٫٬".contains(c));
    if !currency && !numeric {
        return None;
    }
    // Never discard a sign or a visible digit in the earlier reading.
    let mut rest = text.chars();
    if !original
        .chars()
        .filter(|c| c.is_numeric() || "+-−".contains(*c))
        .all(|c| rest.any(|v| v == c))
    {
        return None;
    }
    Some(format!(
        "{}    {}",
        label.text.trim_matches([' ', ':', '：', '؛']),
        text
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cell(text: &str) -> Cell {
        Cell {
            region: Region {
                x: 0,
                y: 0,
                w: 160,
                h: 32,
            },
            score: 0.92,
            text: text.into(),
        }
    }

    #[test]
    fn profiles_are_an_allowlist_not_paths() {
        assert_eq!(Profile::parse("auto").unwrap(), None);
        assert_eq!(Profile::parse("zh").unwrap(), Some(Profile::Zh));
        for p in EXTRAS {
            assert_eq!(Profile::parse(p.name()).unwrap(), Some(p));
        }
        for bad in ["", "../latin", "auto.onnx", "mixed", "latin/subdir"] {
            assert!(Profile::parse(bad).is_err())
        }
        let missing = Path::new(env!("CARGO_MANIFEST_DIR")).join("missing-fixture");
        assert!(Reader::open(&missing, Profile::Thai).is_err());
    }

    #[test]
    fn strong_existing_labels_win_and_samples_are_bounded() {
        for label in ["Closing balance", "SOLDE AU", "Kontostand", "本期余额"] {
            assert!(established(&[cell(label)]));
        }
        let mut cells = vec![cell("0001000")];
        for i in 0..11 {
            let mut c = cell("header");
            c.region.y = (11 - i) * 50;
            cells.push(c)
        }
        let sample = sample_regions(&cells);
        assert_eq!(sample.len(), 8);
        assert!(sample.iter().all(|r| r.y > 0));
        assert!(sample.iter().any(|r| r.y == 550));
        assert!(sample.iter().any(|r| r.y == 50));
    }

    #[test]
    fn german_saldo_and_valuta_are_not_enough_to_switch_recognizers() {
        for word in [
            "Konto-Nr.",
            "Buchungstag",
            "Verwendungszweck",
            "Schlusssaldo",
        ] {
            assert!(established(&[cell(word)]));
        }
        let mut fields = vec![cell("Saldo"), cell("Valuta"), cell("Alter Saldo")];
        assert_eq!(evidence(Profile::Latin, &fields), None);
        fields.push(cell("Número da conta"));
        assert!(evidence(Profile::Latin, &fields).is_some());
    }

    #[test]
    fn script_evidence_requires_two_confident_fields_and_clear_winner() {
        for (p, a, b) in [
            (Profile::Latin, "Extrato Bancário", "Saldo final"),
            (Profile::Latin, "Wyciąg bankowy", "Numer rachunku"),
            (Profile::Latin, "Số tài khoản", "Số dư cuối kỳ"),
            (Profile::Cyrillic, "Выписка", "Остаток"),
            (Profile::Arabic, "كشف الحساب", "الرصيد الختامي"),
            (Profile::Thai, "ธนาคาร", "ยอดคงเหลือ"),
        ] {
            assert!(evidence(p, &[cell(a), cell(b)]).is_some());
            assert!(evidence(p, &[cell(a), cell("0012.20")]).is_none());
            let mut weak = cell(a);
            weak.score = 0.5;
            assert!(evidence(p, &[weak, cell(b)]).is_none());
        }
        let mut scores = [(0.89, Profile::Arabic), (0.91, Profile::Cyrillic)];
        assert_eq!(winner(&mut scores), None);
        assert_eq!(
            winner(&mut [(0.85, Profile::Arabic), (0.97, Profile::Latin)]),
            Some(Profile::Latin)
        );
    }

    #[test]
    fn arabic_visual_order_preserves_signed_numbers_and_already_logical_text() {
        let mut visual = [
            cell("00012345:باسحلا مقر"),
            cell("-1,233.45:ديصرلا"),
            cell("30/11/2026"),
            cell("١٢٣٫٤٥"),
        ];
        arabic_order(&mut visual);
        assert_eq!(visual[0].text, "رقم الحساب:00012345");
        assert_eq!(visual[1].text, "الرصيد:-1,233.45");
        assert_eq!(visual[2].text, "30/11/2026");
        assert_eq!(visual[3].text, "١٢٣٫٤٥");
        arabic_order(&mut visual);
        assert_eq!(visual[0].text, "رقم الحساب:00012345");
        assert_eq!(visual[1].text, "الرصيد:-1,233.45");
    }

    #[test]
    fn rtl_columns_preserve_each_numeric_cell() {
        let left = cell("").region;
        let right = Region { x: 240, ..left };
        for row in [
            vec![(left, "الرصيد".to_owned()), (right, "990.00".to_owned())],
            vec![(right, "الرصيد".to_owned()), (left, "990.00".to_owned())],
        ] {
            assert_eq!(layout(row, true), "الرصيد    990.00");
        }
        assert_eq!(
            layout(
                vec![(left, "000111".to_owned()), (right, "-10.25".to_owned())],
                true
            ),
            "000111    -10.25"
        )
    }

    #[test]
    fn split_reading_must_agree_with_label_digits_and_sign() {
        let label = cell("الرصيد الختامي؛");
        let value = cell("990.00");
        assert_eq!(
            rejoin("الرصيدالختامي", &value, &label).unwrap(),
            "الرصيد الختامي    990.00"
        );
        assert!(rejoin("الرصيد الافتتاحي", &label, &value).is_none());
        assert!(rejoin("الرصيد الختامي -90", &label, &value).is_none());
        assert!(rejoin("الرصيد الختامي 15", &label, &value).is_none());
        let mut unsure = cell("99.00");
        unsure.score = 0.62;
        assert!(rejoin("الرصيد الختامي", &label, &unsure).is_none());
        let r = Region {
            x: 0,
            y: 0,
            w: 200,
            h: 30,
        };
        let mut img = RgbImage::from_pixel(r.w, r.h, image::Rgb([0; 3]));
        assert!(gutter(&img, r).is_none());
        for i in 60..80 {
            for y in 0..r.h {
                img.put_pixel(i, y, image::Rgb([255; 3]))
            }
        }
        let [a, b] = gutter(&img, r).unwrap();
        assert_eq!((a.w, b.x, b.w), (70, 70, 130))
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn four_bundled_recognizers_decode_two_crops_with_compatible_alphabets() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../resources/ocr");
        let mut engine = super::super::Engine::open(&dir).unwrap();
        let image = RgbImage::from_pixel(320, 48, image::Rgb([255; 3]));
        let a = Region {
            x: 0,
            y: 0,
            w: 120,
            h: 48,
        };
        let b = Region { w: 320, ..a };
        for p in EXTRAS {
            let reader = engine.readers.require(p).unwrap();
            assert!(reader
                .alphabet
                .iter()
                .any(|s| s.chars().any(|c| script_letter(c, p))));
            let cells = reader.run(&image, &[a, b]).unwrap();
            assert_eq!(cells.len(), 2);
        }
    }
}
