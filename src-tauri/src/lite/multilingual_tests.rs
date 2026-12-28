//! End-to-end, offline checks using only synthetic statements.
use super::{infer::polyglot::tests::DEMOS, tests::Temp, *};
use crate::engine::{self, err, Pages};
use calamine::{Reader, Xlsx};
use std::{fs, io::Cursor};

fn workbook(collision: bool) -> Res<Vec<u8>> {
    let mut w = rust_xlsxwriter::Workbook::new();
    for (lang, raw) in DEMOS {
        let adjusted;
        let raw = if lang == "ar" && !collision {
            adjusted = raw.replace("٠٠٠١٢٣٤٥", "٠٠٠٥٤٣٢١");
            adjusted.as_str()
        } else if lang == "th" {
            adjusted = raw.replace("๐๐๐-๑๒-๓๔๕", "๐๐๐-๑๒-๓๔๖");
            adjusted.as_str()
        } else {
            raw
        };
        let sheet = w.add_worksheet();
        sheet.set_name(lang).map_err(err)?;
        sheet.set_column_width(0, 78.).map_err(err)?;
        for (i, line) in raw.lines().enumerate() {
            sheet.write_string(i as u32, 0, line).map_err(err)?;
        }
    }
    w.save_to_buffer().map_err(err)
}

#[test]
fn multilingual_import_reload_export_and_provenance() -> Res<()> {
    let bytes = workbook(false)?;
    let temp = Temp::new()?;
    let p = LiteProject::create(&temp.0, "sample")?;
    let lib = p.select("2026-11")?;
    let path = temp.0.join("six.xlsx");
    fs::write(&path, &bytes).map_err(err)?;
    let res = lib.import(&path, std::path::Path::new(""), false, |d| {
        engine::extract(d, &temp.0)
    })?;
    assert_eq!(res.added, 6);
    let s = lib.snapshot()?;
    let mut expected = vec![];
    for (i, (lang, _)) in DEMOS.iter().enumerate() {
        let r = s.rows.iter().find(|r| r.page == i + 1).ok_or("no row")?;
        assert_eq!(&r.language, lang);
        assert_eq!(r.date, "2026-11-30");
        assert_eq!(r.page, r.end_page);
        assert!(r.ocr_profile.is_empty());
        assert_eq!(r.status, "auto", "{lang} {:?}", r.issues);
        assert!(r.conflict.is_empty());
        expected.push((r.id.clone(), r.language.clone(), r.balance.clone()));
    }
    assert!(lib.scan()?.is_empty());
    let dir = p.root.clone();
    drop(lib);
    drop(p);
    let lib = LiteProject::open(&dir)?.select("2026-11")?;
    let s = lib.snapshot()?;
    for (id, lang, value) in expected {
        let r = s.rows.iter().find(|r| r.id == id).unwrap();
        assert_eq!((&r.language, &r.balance), (&lang, &value));
    }
    for (mode, cols) in [("standard", 4), ("details", 6)] {
        let report = lib.report(s.rev, false, mode)?;
        assert_eq!(report.count, 6);
        let mut x = Xlsx::new(Cursor::new(fs::read(report.path).map_err(err)?)).map_err(err)?;
        let table = x.worksheet_range_at(0).unwrap().map_err(err)?;
        assert_eq!(table.get_size(), (7, cols));
        let iban_col = if cols == 4 { 1 } else { 2 };
        assert!(table
            .rows()
            .skip(1)
            .all(|r| matches!(&r[iban_col],calamine::Data::String(s) if s.starts_with('0'))));
    }
    // Optional, explicit output of this self-contained demonstration only.
    if let Some(path) = std::env::var_os("BANKDESK_LITE_DEMO_OUTPUT") {
        use std::io::Write;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(err)?;
        file.write_all(&bytes).map_err(err)?;
    }
    Ok(())
}

#[test]
fn same_digits_from_two_scripts_require_review() -> Res<()> {
    let temp = Temp::new()?;
    let p = LiteProject::create(&temp.0, "collision")?;
    let lib = p.select("2026-11")?;
    let path = temp.0.join("demo.xlsx");
    fs::write(&path, workbook(true)?).map_err(err)?;
    lib.import(&path, std::path::Path::new(""), false, |d| {
        engine::extract(d, &temp.0)
    })?;
    let s = lib.snapshot()?;
    for lang in ["pt", "ar"] {
        let r = s.rows.iter().find(|r| r.language == lang).ok_or("row")?;
        assert_eq!(r.status, "pending");
        assert!(r.issues.iter().any(|s| s.contains("同一账号")));
    }
    assert!(lib.report(s.rev, false, "standard").is_err());
    Ok(())
}

#[test]
fn scanned_balances_do_not_bypass_review() -> Res<()> {
    for (code, text) in DEMOS {
        let model = match code {
            "ru" => "cyrillic",
            "th" => "thai",
            "ar" => "arabic",
            _ => "latin",
        };
        let p = Pages {
            texts: vec![text.to_owned()],
            scanned: vec![1],
            ocr_profiles: vec![(1, model.to_owned())],
            ..Default::default()
        };
        let rows = infer::extract(
            &crate::Doc {
                path: "demo.pdf".into(),
                kind: "bank".into(),
                ..Default::default()
            },
            &p,
        )?;
        assert_eq!(rows.len(), 1);
        let r = &rows[0];
        assert_eq!(r.ocr_profile, model);
        assert_eq!(r.language, code);
        assert_eq!(r.status, "pending");
        assert!(r.issues.iter().any(|s| s.contains("扫描")));
    }
    let old: Row =
        serde_json::from_str(r#"{"account":"01234","status":"confirmed"}"#).map_err(err)?;
    assert!(old.language.is_empty() && old.ocr_profile.is_empty());
    Ok(())
}

#[test]
fn numeric_account_localized_labels_are_not_reliable() -> Res<()> {
    let mut b = rust_xlsxwriter::Workbook::new();
    for label in [
        "Numer rachunku",
        "Номер счёта",
        "Số tài khoản",
        "رقم الحساب",
        "เลขที่บัญชี",
        "Nº da conta",
    ] {
        let sheet = b.add_worksheet();
        sheet.write_string(0, 0, label).map_err(err)?;
        sheet.write_number(0, 1, 123456789_f64).map_err(err)?;
    }
    let p = engine::excel(&b.save_to_buffer().map_err(err)?)?;
    assert_eq!(p.warnings.len(), 6);
    Ok(())
}
