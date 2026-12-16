//! Local smoke test. Pipe a single PNG page on stdin to avoid writing the scan.
use std::{
    io::{self, Read},
    path::Path,
    time::Instant,
};
fn main() -> Result<(), String> {
    let mut file = vec![];
    io::stdin()
        .read_to_end(&mut file)
        .map_err(|e| e.to_string())?;
    let rgb = image::load_from_memory(&file)
        .map_err(|e| e.to_string())?
        .into_rgb8();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../resources/ocr");
    let now = Instant::now();
    let text = ocr_engine::recognize(&rgb, &root)?;
    eprintln!(
        "{} x {} in {:.2?}",
        rgb.width(),
        rgb.height(),
        now.elapsed()
    );
    println!("{text}");
    Ok(())
}
