//! Minimal, serialized binding to the bundled 64-bit PDFium. Raw handles never escape a call.
use image::RgbImage;
use std::{
    ffi::c_void,
    path::Path,
    sync::{Mutex, OnceLock},
};
type Ptr = *mut c_void;
static LOCK: Mutex<()> = Mutex::new(());
static LIB: OnceLock<libloading::Library> = OnceLock::new();
macro_rules! sym {
 ($l:expr,$name:ident,$($t:tt)*)=>{ *$l.get::<unsafe extern "system" fn $($t)*>(concat!(stringify!($name),"\0").as_bytes()).map_err(|e| e.to_string())? };
}
mod highlight;
struct Handle(Ptr, unsafe extern "system" fn(Ptr));
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { (self.1)(self.0) }
    }
}
pub struct Page<'a>(&'a libloading::Library, Ptr);
pub fn read<T>(
    dir: &Path,
    bytes: &[u8],
    one: Option<usize>,
    mut cb: impl FnMut(Page, usize) -> Result<T, String>,
) -> Result<Vec<T>, String> {
    read_counted(dir, bytes, one, |page, p, _| cb(page, p))
}

/// Use the count from the already open document. Do not reopen a PDF to report progress.
pub fn read_counted<T>(
    dir: &Path,
    bytes: &[u8],
    one: Option<usize>,
    mut cb: impl FnMut(Page, usize, usize) -> Result<T, String>,
) -> Result<Vec<T>, String> {
    let _lock = LOCK.lock().map_err(|_| "PDF 引擎已停止")?;
    unsafe {
        if LIB.get().is_none() {
            let l = libloading::Library::new(dir.join("pdfium/pdfium.dll"))
                .map_err(|e| format!("无法加载 PDFium：{e}"))?;
            (sym!(l, FPDF_InitLibrary, ()))();
            let _ = LIB.set(l);
        }
        let l = LIB.get().unwrap();
        let open = sym!(l,FPDF_LoadMemDocument64,(*const u8,usize,*const i8)->Ptr);
        let close = sym!(l, FPDF_CloseDocument, (Ptr));
        let count = sym!(l,FPDF_GetPageCount,(Ptr)->i32);
        let load = sym!(l,FPDF_LoadPage,(Ptr,i32)->Ptr);
        let drop_page = sym!(l, FPDF_ClosePage, (Ptr));
        #[cfg(feature = "lite")]
        let last_error = sym!(l,FPDF_GetLastError,()->std::os::raw::c_ulong);
        let d = open(bytes.as_ptr(), bytes.len(), std::ptr::null());
        if d.is_null() {
            #[cfg(feature = "lite")]
            if matches!(last_error(), 4 | 5) {
                return Err(
                    "待解密重测 · PDF 需要密码或受安全策略保护，请导入有权读取的副本".into(),
                );
            }
            return Err("PDF 加密、损坏或格式不支持".into());
        }
        let _doc = Handle(d, close);
        let n = count(d);
        if n < 1 || one.is_some_and(|p| p < 1 || p > n as usize) {
            return Err("页码超出范围".into());
        }
        let mut results = vec![];
        for p in one.unwrap_or(1)..=one.unwrap_or(n as usize) {
            let page = load(d, p as i32 - 1);
            if page.is_null() {
                return Err(format!("第 {p} 页无法加载"));
            }
            let _page = Handle(page, drop_page);
            results.push(cb(Page(l, page), p, n as usize)?);
        }
        Ok(results)
    }
}
impl Page<'_> {
    pub fn render(&self, dpi: f64) -> Result<RgbImage, String> {
        unsafe {
            let l = self.0;
            let width = sym!(l,FPDF_GetPageWidth,(Ptr)->f64);
            let height = sym!(l,FPDF_GetPageHeight,(Ptr)->f64);
            let create = sym!(l,FPDFBitmap_CreateEx,(i32,i32,i32,*mut u8,i32)->Ptr);
            let destroy = sym!(l, FPDFBitmap_Destroy, (Ptr));
            let render = sym!(
                l,
                FPDF_RenderPageBitmap,
                (Ptr, Ptr, i32, i32, i32, i32, i32, i32)
            );
            let w = width(self.1);
            let h = height(self.1);
            if !(w > 0.0 && h > 0.0 && w.is_finite() && h.is_finite()) {
                return Err("无效的页面尺寸".into());
            }
            let scale = (dpi / 72.).min(3800. / w.max(h));
            let w = (w * scale).ceil() as i32;
            let h = (h * scale).ceil() as i32;
            let mut buf = vec![255u8; (w * h * 4) as usize];
            let bitmap = create(w, h, 4, buf.as_mut_ptr(), w * 4);
            if bitmap.is_null() {
                return Err("渲染内存不足".into());
            }
            let handle = Handle(bitmap, destroy);
            render(bitmap, self.1, 0, 0, w, h, 0, 1);
            drop(handle);
            let mut rgb = Vec::with_capacity((w * h * 3) as usize);
            for c in buf.chunks_exact(4) {
                rgb.extend_from_slice(&[c[2], c[1], c[0]])
            }
            RgbImage::from_raw(w as _, h as _, rgb).ok_or("渲染失败".into())
        }
    }
    pub fn text(&self, loose: bool) -> Result<String, String> {
        unsafe {
            let l = self.0;
            let load = sym!(l,FPDFText_LoadPage,(Ptr)->Ptr);
            let close = sym!(l, FPDFText_ClosePage, (Ptr));
            let count = sym!(l,FPDFText_CountChars,(Ptr)->i32);
            let unicode = sym!(l,FPDFText_GetUnicode,(Ptr,i32)->u32);
            let bounds =
                sym!(l,FPDFText_GetCharBox,(Ptr,i32,*mut f64,*mut f64,*mut f64,*mut f64)->i32);
            let loose_bounds = sym!(l,FPDFText_GetLooseCharBox,(Ptr,i32,*mut f32)->i32);
            #[cfg(feature = "lite")]
            let rotation = if loose {
                sym!(l,FPDFPage_GetRotation,(Ptr)->i32)(self.1)
            } else {
                0
            };
            #[cfg(not(feature = "lite"))]
            let rotation = 0;
            let text = load(self.1);
            if text.is_null() {
                return Ok(String::new());
            }
            let _handle = Handle(text, close);
            let mut glyphs = vec![];
            let mut heights = vec![];
            for i in 0..count(text) {
                let Some(c) = char::from_u32(unicode(text, i)) else {
                    continue;
                };
                if c.is_whitespace() || c.is_control() || c == '\u{ad}' {
                    continue;
                }
                let (mut x, mut b, mut y, mut h) = (0., 0., 0., 0.);
                if loose {
                    let mut box_ = [0f32; 4];
                    if loose_bounds(text, i, box_.as_mut_ptr()) == 0 {
                        continue;
                    }
                    [x, h, b, y] = box_.map(f64::from);
                } else if bounds(text, i, &mut x, &mut b, &mut y, &mut h) == 0 {
                    continue;
                }
                // PDFium returns unrotated character boxes even on portrait pages stored sideways.
                let (x, b, y, h) = match rotation {
                    1 => (y, h, -b, -x),
                    2 => (-b, -x, -h, -y),
                    3 => (-h, -y, x, b),
                    _ => (x, b, y, h),
                };
                glyphs.push((x, (h + y) / 2., b, c));
                heights.push(h - y);
            }
            if heights.is_empty() {
                return Ok(String::new());
            }
            heights.sort_by(f64::total_cmp);
            let k = heights.len() / 2;
            let m = ((heights[k] + heights[(heights.len() - 1) / 2]) / 2.).max(2.);
            glyphs.sort_by(|a, b| b.1.total_cmp(&a.1));
            let mut out = String::new();
            let mut rest = glyphs.as_mut_slice();
            while !rest.is_empty() {
                let top = rest[0].1;
                let n = rest
                    .iter()
                    .position(|g| top - g.1 > m * if loose { 0.42 } else { 0.60 })
                    .unwrap_or(rest.len())
                    .max(1);
                let (line, next) = rest.split_at_mut(n);
                rest = next;
                line.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut edge = f64::INFINITY;
                for &(x, _, b, c) in line.iter() {
                    if x - edge > m * if loose { 0.73 } else { 0.94 } {
                        out.push_str("    ")
                    } else if x - edge > m * if loose { 0.135 } else { 0.235 } {
                        out.push(' ')
                    }
                    out.push(c);
                    edge = b
                }
                out.push('\n');
            }
            #[cfg(feature = "lite")]
            if loose {
                return Ok(crate::lite::scripts::pdf_order(out));
            }
            Ok(out)
        }
    }
}
