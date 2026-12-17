use super::*;
use crate::engine::{self, err, Pages};
use std::{fs, path::PathBuf};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Res<Self> {
        let p = std::env::temp_dir().join(format!(
            "bd-statements-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        fs::create_dir(&p).map_err(err)?;
        Ok(Self(p))
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        if self.0.parent() == Some(std::env::temp_dir().as_path())
            && self
                .0
                .file_name()
                .is_some_and(|v| v.to_string_lossy().starts_with("bd-statements-"))
        {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

#[test]
fn ledger_numbers_and_dates_are_explicit() {
    assert_eq!(balance("-1,100.00").unwrap(), "-1100.00");
    assert_eq!(balance("0").unwrap(), "0");
    for n in ["", "-", "－", "0,02", "1e5", "0.2.1", "1_000", "1,", " 1 2"] {
        assert!(balance(n).is_err(), "{n}")
    }
    assert!(date("2024-02-29").is_ok());
    assert!(date("2026-02-29").is_err());
    assert!(account_no("****0123").is_err());
    assert_eq!(account_no("00001234").unwrap(), "00001234");
}

fn fixture(
    dir: &std::path::Path,
    name: &str,
    number: &str,
    value: &str,
    date: &str,
) -> Res<PathBuf> {
    let mut b = rust_xlsxwriter::Workbook::new();
    let sheet = b.add_worksheet();
    for (k, label) in ["银行账号", "币种", "期末余额", "截止日期", "银行"]
        .iter()
        .enumerate()
    {
        sheet.write_string(0, k as u16, *label).map_err(err)?;
    }
    for (k, s) in [number, "USD", value, date, "DEMO"].iter().enumerate() {
        sheet.write_string(1, k as u16, *s).map_err(err)?;
    }
    let path = dir.join(format!("{name}.xlsx"));
    b.save(&path).map_err(err)?;
    Ok(path)
}

fn local(d: &crate::Doc) -> Res<Pages> {
    engine::excel(&engine::bytes(d)?)
}

#[test]
fn excel_numeric_identifiers_are_never_silently_accepted() -> Res<()> {
    let mut b = rust_xlsxwriter::Workbook::new();
    let sheet = b.add_worksheet();
    for (i, k) in ["银行账号", "余额", "截止日期"].into_iter().enumerate() {
        sheet.write_string(0, i as u16, k).map_err(err)?;
    }
    sheet.write_number(1, 0, 1234567890123456.0).map_err(err)?;
    sheet.write_number(1, 1, 0.0).map_err(err)?;
    sheet.write_string(1, 2, "2026-11-30").map_err(err)?;
    let p = engine::excel(&b.save_to_buffer().map_err(err)?).unwrap();
    assert_eq!(p.warnings.len(), 1);
    let rows = infer::extract(&crate::Doc::default(), &p)?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].status, "pending");
    Ok(())
}

#[test]
fn account_memory_uses_the_new_statement_and_survives_restart() -> Res<()> {
    let temp = Temp::new()?;
    let dir = temp.0.join("books");
    let lib = Library::new(dir.clone())?;
    let later = fixture(&temp.0, "first", "000123456789", "1,250.43", "2026-11-30")?;
    let older = fixture(&temp.0, "older", "000123456789", "0.00", "2026-10-31")?;
    let peer = fixture(&temp.0, "another", "000123456799", "-54.12", "2026-10-31")?;
    assert_eq!(lib.read(&later, local)?.added, 1);
    let s = lib.snapshot()?;
    assert_eq!(s.rows[0].account, "000123456789");
    assert!(!s.rows[0].format.is_empty());
    assert_eq!(
        lib.read(&later, |_| panic!("duplicate extraction"))?.added,
        0
    );
    let s = lib.action(
        s.rev,
        Action {
            action: "review".into(),
            id: s.rows[0].id.clone(),
            account: "00123456789".into(),
            bank: "DEMO".into(),
            currency: "USD".into(),
            balance: "1,250.43".into(),
            date: "2026-11-30".into(),
            remember: true,
            ..Default::default()
        },
    )?;
    assert_eq!((s.accounts.len(), s.rules.len()), (1, 1));
    assert_eq!(s.rows[0].status, "confirmed");
    let s = lib.action(
        s.rev,
        Action {
            action: "clear".into(),
            ..Default::default()
        },
    )?;
    assert!(s.rows.is_empty());
    let lib = Library::new(dir)?;
    lib.read(&older, local)?;
    lib.read(&peer, local)?;
    let t = lib.snapshot()?;
    assert_eq!(t.rows[0].account, "00123456789");
    assert_eq!(t.rows[0].matched, t.accounts[0].id);
    assert_eq!(t.rows[0].date, "2026-10-31");
    assert_eq!(amount(&t.rows[0].balance), amount("0"));
    assert_eq!(t.rows[1].account, "000123456799");
    assert_eq!(amount(&t.rows[1].balance), amount("-54.12"));
    assert!(t.rows.iter().all(|r| r.status == "auto"));
    assert!(lib
        .action(
            s.rev,
            Action {
                action: "clear".into(),
                ..Default::default()
            }
        )
        .is_err());
    let x = lib.export(t.rev, false)?;
    assert_eq!(x.count, 2);
    assert!(lib.export(t.rev, false)?.path.ends_with("_V2.xlsx"));
    let out = engine::excel(&fs::read(&x.path).map_err(err)?)?;
    assert_eq!(out.sheets.len(), 1);
    assert!(out.texts[0]
        .lines()
        .next()
        .unwrap()
        .starts_with("账号\t余额\t日期"));
    assert!(out.texts[0].contains("00123456789\t0\t2026-10-31"));
    assert!(lib.read(&PathBuf::from(x.path), local)?.added == 0);
    let t = lib.action(
        t.rev,
        Action {
            action: "forget".into(),
            id: t.rules[0].id.clone(),
            ..Default::default()
        },
    )?;
    assert!(t.rules.is_empty());
    assert_eq!(t.rows[0].account, "000123456789");
    let t = lib.action(
        t.rev,
        Action {
            action: "delete_account".into(),
            id: t.accounts[0].id.clone(),
            ..Default::default()
        },
    )?;
    assert!(t.accounts.is_empty());
    Ok(())
}

#[test]
fn no_duplicate_release_until_resolved_and_no_stale_source() -> Res<()> {
    let temp = Temp::new()?;
    let lib = Library::new(temp.0.join("books"))?;
    let path = fixture(&temp.0, "original", "0012345678", "100.25", "2026-01-15")?;
    let other = fixture(&temp.0, "corrected", "0012345678", "200.50", "2026-01-15")?;
    lib.read(&path, local)?;
    lib.read(&other, local)?;
    let s = lib.snapshot()?;
    assert!(s.rows.iter().all(|r| !r.conflict.is_empty()));
    assert!(lib.export(s.rev, true).is_err());
    let first = &s.rows[0];
    let s = lib.action(
        s.rev,
        Action {
            action: "exclude".into(),
            id: first.id.clone(),
            ..Default::default()
        },
    )?;
    assert!(s.rows[1].conflict.is_empty());
    assert!(lib.export(s.rev, false).is_err());
    assert_eq!(lib.export(s.rev, true)?.count, 1);
    let s = lib.action(
        s.rev,
        Action {
            action: "restore".into(),
            id: first.id.clone(),
            ..Default::default()
        },
    )?;
    assert!(s.rows.iter().all(|r| !r.conflict.is_empty()));
    let s = lib.action(
        s.rev,
        Action {
            action: "remove".into(),
            source: s.rows[1].source.clone(),
            ..Default::default()
        },
    )?;
    let (bytes, excel) = lib.preview(&first.source, 1)?;
    assert!(excel);
    assert_eq!(fs::read(&path).map_err(err)?, bytes);
    fs::write(
        lib.root
            .join("01_对账单原件")
            .join(&first.source[..20])
            .join(&first.file),
        b"changed",
    )
    .map_err(err)?;
    assert!(lib.preview(&first.source, 1).is_err());
    assert!(lib.export(s.rev, false).is_err());
    assert_eq!(fs::read(&path).map_err(err)?, bytes);
    Ok(())
}

#[test]
fn maintenance_changes_mappings_and_preserves_explicit_decisions() -> Res<()> {
    let temp = Temp::new()?;
    let lib = Library::new(temp.0.join("books"))?;
    let s = lib.action(
        0,
        Action {
            action: "account".into(),
            account: "00345678".into(),
            bank: "DEMO".into(),
            ..Default::default()
        },
    )?;
    assert_eq!(s.accounts.len(), 1);
    let path = fixture(&temp.0, "test", "00345678", "50.45", "2026-06-30")?;
    lib.read(&path, local)?;
    let s = lib.snapshot()?;
    assert_eq!(s.rows[0].matched, s.accounts[0].id);
    let s = lib.action(
        s.rev,
        Action {
            action: "review".into(),
            id: s.rows[0].id.clone(),
            bank: "DEMO".into(),
            currency: "USD".into(),
            account: "00345678".into(),
            balance: "50.45".into(),
            date: "2026-06-30".into(),
            remember: true,
            ..Default::default()
        },
    )?;
    assert_eq!(s.rules.len(), 1);
    let s = lib.action(
        s.rev,
        Action {
            action: "account".into(),
            id: s.accounts[0].id.clone(),
            bank: "DEMO".into(),
            account: "00345679".into(),
            ..Default::default()
        },
    )?;
    assert!(s.rules.is_empty());
    assert_eq!(s.rows[0].account, "00345678");
    let s = lib.action(
        s.rev,
        Action {
            action: "append".into(),
            id: s.rows[0].id.clone(),
            page: 1,
            account: "00345679".into(),
            balance: "0".into(),
            date: "2026-06-30".into(),
            ..Default::default()
        },
    )?;
    assert_eq!(s.rows.len(), 2);
    assert_eq!(lib.export(s.rev, false)?.count, 2);
    Ok(())
}

#[test]
#[ignore = "Set BANKDESK_LITE_SAMPLE to the private folder of 31 bank originals"]
fn local_statements_only() -> Res<()> {
    let source =
        PathBuf::from(std::env::var_os("BANKDESK_LITE_SAMPLE").ok_or("未设置本地样本目录")?);
    let resources = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../resources");
    let scratch = Temp::new()?;
    let lib = Library::new(scratch.0.join("test"))?;
    let paths = selected_files(&[source], &lib.root)?;
    assert_eq!(paths.len(), 31);
    let mut pages = 0;
    for p in &paths {
        let result = lib.read(p, |doc| {
            let pg = engine::extract(doc, &resources)?;
            pages += pg.texts.len();
            Ok(pg)
        })?;
        assert!(result.added > 0, "unexpected skip at page {pages}");
    }
    let s = lib.snapshot()?;
    let auto = s
        .rows
        .iter()
        .filter(|r| r.status == "auto" && r.conflict.is_empty())
        .count();
    assert!(auto > 0);
    let mut fields = [0; 3];
    let mut reasons = std::collections::BTreeMap::<_, usize>::new();
    for row in &s.rows {
        for message in &row.issues {
            // Only count static categories, never log financial text or paths.
            let class = [
                "扫描件",
                "多个",
                "不同",
                "期末",
                "截止日期",
                "流水",
                "账号",
                "余额",
                "期初",
                "日间",
                "账期",
                "可用",
                "未识别页",
                "借方",
            ]
            .into_iter()
            .find(|k| message.contains(k))
            .unwrap_or("其他");
            *reasons.entry(class).or_default() += 1;
        }
        for (i, v) in [&row.account, &row.balance, &row.date].iter().enumerate() {
            if !v.is_empty() {
                fields[i] += 1
            }
        }
        if row.status == "auto" {
            assert!(
                row.issues.is_empty()
                    && date(&row.date).is_ok()
                    && balance(&row.balance).is_ok()
                    && account_no(&row.account).is_ok()
            );
        }
    }
    let out = lib.export(s.rev, true)?;
    assert_eq!(out.count, auto);
    for p in &paths {
        assert_eq!(
            lib.read(p, |_| panic!("duplicate should be skipped"))?
                .added,
            0
        )
    }
    let s2 = Library::new(lib.root.clone())?.snapshot()?;
    assert_eq!(s2.rows, s.rows);
    eprintln!("Review categories (may overlap): {reasons:?}");
    eprintln!("Lite verification: {} files, {pages} pages, {} rows, nonempty fields {fields:?}, {auto} ready and exported. Repeat scan and restart verified.",paths.len(),s.rows.len());
    Ok(())
}
