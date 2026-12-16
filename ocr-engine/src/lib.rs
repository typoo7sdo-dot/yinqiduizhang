//! CPU OCR for scanned bank documents. No network access or Python runtime.
//! Coordinates retained in memory until we have reconstructed the page rows.
use image::{imageops, RgbImage};
use ort::{session::Session, value::Tensor};
use std::{path::Path, sync::Mutex};

const FILES: [&str; 4] = ["det.onnx", "rec.onnx", "cls.onnx", "onnxruntime.dll"];
const DET_SIDE: u32 = 1536;
const BATCH: usize = 8;
static SESSION: Mutex<Option<Engine>> = Mutex::new(None);

pub fn available(resource_dir: &Path) -> bool {
    FILES.iter().all(|f| resource_dir.join(f).is_file())
}

/// Serialize calls to bound memory use, reusing CPU sessions across a full batch.
pub fn recognize(rgb: &RgbImage, resource_dir: &Path) -> Result<String, String> {
    if rgb.width().min(rgb.height()) < 2 {
        return Err("图像过小，请重新选择识别区域".into());
    }
    if !available(resource_dir) {
        return Err("离线 OCR 模型或运行库缺失，请重新安装".into());
    }
    let mut cache = SESSION.lock().map_err(|_| "OCR 引擎已停止，请重启程序")?;
    if cache.is_none() {
        *cache = Some(Engine::open(resource_dir)?);
    }
    cache.as_mut().ok_or("离线识别引擎未初始化")?.read(rgb)
}

struct Engine {
    detector: Session,
    direction: Session,
    recognizer: Session,
    alphabet: Vec<String>,
}

#[derive(Clone, Copy, Debug)]
struct Region {
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}
impl Region {
    fn center(&self) -> u32 {
        self.y + self.h / 2
    }
    fn rotate90(self, h: u32) -> Self {
        Self {
            x: h - self.y - self.h,
            y: self.x,
            w: self.h,
            h: self.w,
        }
    }
    fn flip(self, w: u32, h: u32) -> Self {
        Self {
            x: w - self.x - self.w,
            y: h - self.y - self.h,
            ..self
        }
    }
    fn rec_width(&self) -> u32 {
        (self.w * 48).div_ceil(self.h).clamp(8, 960)
    }
}

fn error(e: impl std::fmt::Display) -> String {
    format!("离线 OCR 处理失败：{e}")
}

impl Engine {
    fn open(dir: &Path) -> Result<Self, String> {
        let dir = dir.canonicalize().map_err(error)?;
        ort::init_from(dir.join("onnxruntime.dll"))
            .map_err(error)?
            .commit();
        let load = |file: &str| {
            Session::builder()
                .map_err(error)?
                .with_intra_threads(2)
                .map_err(error)?
                .with_inter_threads(1)
                .map_err(error)?
                .commit_from_file(dir.join(file))
                .map_err(error)
        };
        let recognizer = load("rec.onnx")?;
        let chars = recognizer
            .metadata()
            .map_err(error)?
            .custom("character")
            .ok_or("识别模型缺少字符表")?;
        // PaddleOCR CTC uses blank at index zero and space after the last symbol.
        let mut alphabet = vec![String::new()];
        alphabet.extend(chars.lines().map(str::to_string));
        alphabet.push(" ".into());
        Ok(Self {
            detector: load("det.onnx")?,
            direction: load("cls.onnx")?,
            recognizer,
            alphabet,
        })
    }

    fn detect(&mut self, rgb: &RgbImage) -> Result<Vec<Region>, String> {
        let (w, h) = rgb.dimensions();
        // Resize to network strides. Preserve full size for recognition crops.
        let scale = (DET_SIDE as f32 / w.max(h) as f32).min(1.5);
        let side = |n: u32| ((n as f32 * scale / 32.).round() as u32).max(1) * 32;
        let (dw, dh) = (side(w), side(h));
        let img = imageops::resize(rgb, dw, dh, imageops::FilterType::Triangle);
        let mut pixels = vec![0.; (dw * dh * 3) as usize];
        to_bgr(&img, dw, &mut pixels);
        let input =
            Tensor::from_array(([1usize, 3, dh as usize, dw as usize], pixels)).map_err(error)?;
        let out = self.detector.run(ort::inputs![input]).map_err(error)?;
        let (_, prob) = out[0].try_extract_tensor::<f32>().map_err(error)?;
        if prob.len() != (dw * dh) as usize {
            return Err("检测模型输出尺寸不匹配".into());
        }
        Ok(find_regions(prob, dw as usize, dh as usize, w, h))
    }

    /// Estimate 180° orientation from a few independent, long text crops.
    fn upside_down(&mut self, rgb: &RgbImage, boxes: &[Region]) -> Result<bool, String> {
        let mut sample: Vec<_> = boxes.iter().copied().filter(|r| r.w > 2 * r.h).collect();
        sample.sort_by_key(|r| std::cmp::Reverse(r.h * r.w.min(r.h * 6)));
        sample.truncate(BATCH);
        if sample.is_empty() {
            return Ok(false);
        }
        let out = self
            .direction
            .run(ort::inputs![crops(rgb, &sample, 192)?])
            .map_err(error)?;
        let (_, prob) = out[0].try_extract_tensor::<f32>().map_err(error)?;
        Ok(prob.chunks_exact(2).filter(|p| p[1] > 0.85).count() * 2 > sample.len())
    }

    fn read(&mut self, input: &RgbImage) -> Result<String, String> {
        let mut regions = self.detect(input)?;
        if regions.is_empty() {
            return Ok(String::new());
        }
        // Sideways scans create predominantly tall components. Classifier then
        // decides between the two possible directions after a quarter-turn.
        let rotated;
        let mut rgb = input;
        let vertical = regions.iter().filter(|r| r.h > r.w * 2).count();
        if vertical > regions.len() / 2 {
            rotated = imageops::rotate90(rgb);
            regions
                .iter_mut()
                .for_each(|r| *r = r.rotate90(rgb.height()));
            rgb = &rotated;
        }
        let flipped;
        if self.upside_down(rgb, &regions)? {
            flipped = imageops::rotate180(rgb);
            regions
                .iter_mut()
                .for_each(|r| *r = r.flip(rgb.width(), rgb.height()));
            rgb = &flipped;
        }
        regions.sort_by_key(Region::rec_width);
        let mut cells = Vec::with_capacity(regions.len());
        for batch in regions.chunks(BATCH) {
            let width = batch
                .last()
                .unwrap()
                .rec_width()
                .max(64)
                .next_multiple_of(16);
            let out = self
                .recognizer
                .run(ort::inputs![crops(rgb, batch, width)?])
                .map_err(error)?;
            let (shape, logits) = out[0].try_extract_tensor::<f32>().map_err(error)?;
            if shape.len() != 3
                || shape[0] as usize != batch.len()
                || shape[2] as usize != self.alphabet.len()
                || shape[1] <= 0
            {
                return Err(format!(
                    "识别模型与字符表不匹配 ({shape:?}, {})",
                    self.alphabet.len()
                ));
            }
            for (&r, chars) in batch
                .iter()
                .zip(logits.chunks_exact(logits.len() / batch.len()))
            {
                let (text, score) = decode(chars, &self.alphabet);
                if score > 0.4 && !text.trim().is_empty() {
                    cells.push((r, text));
                }
            }
        }
        Ok(layout(cells))
    }
}

/// Input layout shared by all three models: BGR planes, values in [-1, 1].
fn to_bgr(img: &RgbImage, stride: u32, pixels: &mut [f32]) {
    let area = pixels.len() / 3;
    for (y, row) in img.rows().enumerate() {
        for (x, pix) in row.enumerate() {
            let i = y * stride as usize + x;
            for c in 0..3 {
                pixels[i + c * area] = pix[2 - c] as f32 / 127.5 - 1.;
            }
        }
    }
}

fn crops(rgb: &RgbImage, regions: &[Region], width: u32) -> Result<Tensor<f32>, String> {
    let stride = (width * 48 * 3) as usize;
    let mut pixels = vec![0.; regions.len() * stride];
    for (r, dst) in regions.iter().zip(pixels.chunks_exact_mut(stride)) {
        let sub = imageops::crop_imm(rgb, r.x, r.y, r.w, r.h);
        let img = imageops::resize(
            &*sub,
            r.rec_width().min(width),
            48,
            imageops::FilterType::Triangle,
        );
        to_bgr(&img, width, dst);
    }
    Tensor::from_array(([regions.len(), 3, 48, width as usize], pixels)).map_err(error)
}

fn decode(logits: &[f32], alphabet: &[String]) -> (String, f32) {
    let mut text = String::new();
    let (mut prior, mut score, mut n) = (0, 0., 0);
    for p in logits.chunks_exact(alphabet.len()) {
        let (mut k, mut best) = (0, p[0]);
        for (i, &v) in p.iter().enumerate().skip(1) {
            if v > best {
                k = i;
                best = v;
            }
        }
        if k > 0 && k != prior {
            text.push_str(&alphabet[k]);
            score += best;
            n += 1;
        }
        prior = k;
    }
    (text, score / n.max(1) as f32)
}

/// 8-neighbour components of DB's probability map. Expand compressed baselines
/// by an area/perimeter margin to recover punctuation and character strokes.
fn find_regions(prob: &[f32], dw: usize, dh: usize, w: u32, h: u32) -> Vec<Region> {
    let mut mask: Vec<_> = prob.iter().map(|p| *p > 0.30).collect();
    let mut boxes = Vec::new();
    let mut pending = Vec::new();
    let (sx, sy) = (w as f32 / dw as f32, h as f32 / dh as f32);
    for i in 0..mask.len() {
        if !mask[i] {
            continue;
        }
        mask[i] = false;
        let (mut l, mut t, mut r, mut b) = (dw, dh, 0, 0);
        let (mut n, mut sum) = (0, 0.);
        pending.push(i);
        while let Some(j) = pending.pop() {
            let (x, y) = (j % dw, j / dw);
            l = l.min(x);
            r = r.max(x + 1);
            t = t.min(y);
            b = b.max(y + 1);
            sum += prob[j];
            n += 1;
            for yy in y.saturating_sub(1)..=(y + 1).min(dh - 1) {
                for xx in x.saturating_sub(1)..=(x + 1).min(dw - 1) {
                    let k = yy * dw + xx;
                    if mask[k] {
                        mask[k] = false;
                        pending.push(k);
                    }
                }
            }
        }
        if n < 10 || (r - l).min(b - t) < 2 || sum / n as f32 <= 0.5 {
            continue;
        }
        let pad = 1.6 * n as f32 / (2. * (r - l + b - t) as f32);
        let x = ((l as f32 - pad) * sx).floor() as u32;
        let y = ((t as f32 - pad) * sy).floor() as u32;
        let right = (((r as f32 + pad) * sx).ceil() as u32).min(w);
        let bottom = (((b as f32 + pad) * sy).ceil() as u32).min(h);
        if right > x && bottom > y {
            boxes.push(Region {
                x,
                y,
                w: right - x,
                h: bottom - y,
            });
        }
        if boxes.len() >= 1500 {
            break;
        }
    }
    boxes
}

fn layout(mut cells: Vec<(Region, String)>) -> String {
    cells.sort_by_key(|c| c.0.center());
    let mut rows: Vec<Vec<(Region, String)>> = vec![];
    for cell in cells {
        let join = rows.last().is_some_and(|row| {
            let first = row[0].0;
            first.center().abs_diff(cell.0.center()) * 2 < first.h.max(cell.0.h)
        });
        if !join {
            rows.push(vec![]);
        }
        rows.last_mut().unwrap().push(cell);
    }
    rows.into_iter()
        .map(|mut row| {
            row.sort_by_key(|c| c.0.x);
            row.iter()
                .map(|c| c.1.trim())
                .collect::<Vec<_>>()
                .join("    ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_and_repeated_digits_are_distinct() {
        let alphabet = vec!["".to_string(), "0".into(), "8".into()];
        let logits: Vec<f32> = [1, 1, 0, 1, 2, 0, 2]
            .into_iter()
            .flat_map(|k| (0..3).map(move |i| if i == k { 1.0 } else { 0.0 }))
            .collect();
        assert_eq!(decode(&logits, &alphabet), ("0088".to_string(), 1.0));
    }

    #[test]
    fn handles_page_edges_and_all_rotations() {
        let mut map = vec![0.; 24 * 16];
        for y in 0..3 {
            for x in 0..16 {
                map[y * 24 + x] = 0.98;
            }
        }
        map[12 * 24] = 0.98;
        let boxes = find_regions(&map, 24, 16, 240, 160);
        assert_eq!(boxes.len(), 1);
        let b = boxes[0];
        assert_eq!((b.x, b.y), (0, 0));
        let turned = b.rotate90(160).rotate90(240);
        let flipped = b.flip(240, 160);
        assert_eq!(
            (turned.x, turned.y, turned.w, turned.h),
            (flipped.x, flipped.y, flipped.w, flipped.h)
        );
    }

    #[test]
    fn restores_columns_after_batching() {
        let a = Region {
            x: 10,
            y: 10,
            w: 40,
            h: 10,
        };
        let b = Region { x: 100, y: 12, ..a };
        let c = Region { x: 12, y: 25, ..a };
        assert_eq!(
            layout(vec![
                (c, "solde".into()),
                (b, "123.40".into()),
                (a, "余额".into())
            ]),
            "余额    123.40\nsolde"
        );
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn bundled_models_match_dictionary_and_work_offline() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../resources/ocr");
        assert!(available(&dir));
        let mut engine = Engine::open(&dir).unwrap();
        let blank = RgbImage::from_pixel(320, 48, image::Rgb([255; 3]));
        assert!(engine.read(&blank).unwrap().is_empty());
        let region = Region {
            x: 0,
            y: 0,
            w: 320,
            h: 48,
        };
        let input = crops(&blank, &[region], 320).unwrap();
        let out = engine.recognizer.run(ort::inputs![input]).unwrap();
        let (shape, _) = out[0].try_extract_tensor::<f32>().unwrap();
        assert_eq!(shape[2] as usize, engine.alphabet.len());
    }
}
