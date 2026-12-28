use super::*;
use crate::engine::{self, err, Pages};
use std::{fs, path::PathBuf};

pub(super) struct Temp(pub(super) PathBuf);
impl Temp {
    pub(super) fn new() -> Res<Self> {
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
fn protected_inputs_do_not_commit_and_can_be_retried() -> Res<()> {
    let tmp = Temp::new()?;
    let lib = LiteProject::create(&tmp.0, "proof")?.select("2026-11")?;
    let before = lib.snapshot()?.rev;
    let x = tmp.0.join("demo.xlsx");
    let pdf = tmp.0.join("demo.pdf");
    for b in [
        &b"\x62\x14\x23\x65\x00\x00\x00\x00"[..],
        b"sample E-SafeNet",
    ] {
        fs::write(&x, b).map_err(err)?;
        let result = lib.read(&x, |_| panic!("protected input sent to parser"))?;
        assert_eq!(result.added, 0);
        assert!(result.message.starts_with("待解密重测"));
    }
    fs::write(&pdf, b"%PDF-protected").map_err(err)?;
    let result = lib.read(&pdf, |_| Err("待解密重测 · PDF 需要密码".into()))?;
    assert_eq!(result.added, 0);
    assert!(result.message.starts_with("待解密重测"));
    assert!(lib.read(&pdf, |_| Err("corrupt".into())).is_err());
    assert_eq!(lib.snapshot()?.rev, before);
    let ok = fixture(&tmp.0, "retry", "00000234567", "0.00", "2026-11-30")?;
    fs::copy(ok, &x).map_err(err)?;
    assert_eq!(lib.read(&x, local)?.added, 1);
    let snapshot = lib.snapshot()?;
    let r = &snapshot.rows[0];
    assert_eq!(r.proof.source_date, r.date);
    assert_eq!(r.proof.closing, r.balance);
    assert!(!r.proof.route.is_empty());
    Ok(())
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
    let lib = LiteProject::create(&temp.0, "books")?.select("2026-11")?;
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
    assert!(s.rows[0].proof.reviewed);
    assert_eq!(s.rows[0].proof.source_date, "2026-11-30");
    assert_eq!(s.rows[0].raw_account, "000123456789");
    let s = lib.action(
        s.rev,
        Action {
            action: "clear".into(),
            ..Default::default()
        },
    )?;
    assert!(s.rows.is_empty());
    drop(lib);
    let lib = LiteProject::open(&dir)?.select("2026-10")?;
    lib.read(&older, local)?;
    lib.read(&peer, local)?;
    let t = lib.snapshot()?;
    assert_eq!(t.rows[0].account, "00123456789");
    assert_eq!(t.rows[0].matched, t.accounts[0].id);
    assert_eq!(t.rows[0].date, "2026-10-31");
    assert_eq!(t.rows[0].proof.source_date, "2026-10-31");
    assert!(!t.rows[0].proof.reviewed);
    assert!(!t.rows[0].proof.identity.is_empty());
    assert_eq!(amount(&t.rows[0].proof.closing), amount("0"));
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
        .starts_with("开户行\t账号\t余额\t日期"));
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
    assert_eq!(t.accounts.len(), 1);
    assert_eq!(t.accounts[0].account, "000123456799");
    assert_eq!(t.accounts[0].source, "自动识别");
    Ok(())
}

#[test]
fn no_duplicate_release_until_resolved_and_no_stale_source() -> Res<()> {
    let temp = Temp::new()?;
    let lib = LiteProject::create(&temp.0, "books")?.select("2026-01")?;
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
    // A resolved duplicate still needs a separate decision on a mid-month cutoff.
    assert_eq!(s.rows[1].month_end, "月末待核实");
    assert!(lib.export(s.rev, true).is_err());
    let v = &s.rows[1];
    let s = lib.action(
        s.rev,
        Action {
            action: "review".into(),
            id: v.id.clone(),
            account: v.account.clone(),
            bank: v.bank.clone(),
            currency: v.currency.clone(),
            date: v.date.clone(),
            balance: v.balance.clone(),
            confirm_end: true,
            ..Default::default()
        },
    )?;
    assert_eq!(s.rows[1].date, "2026-01-15");
    assert_eq!(s.rows[1].month_end, "人工确认月末");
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
    fs::write(lib.input_folder()?.join(&first.file), b"changed").map_err(err)?;
    assert!(lib.preview(&first.source, 1).is_err());
    assert!(lib.export(s.rev, false).is_err());
    assert_eq!(fs::read(&path).map_err(err)?, bytes);
    Ok(())
}

#[test]
fn maintenance_changes_mappings_and_preserves_explicit_decisions() -> Res<()> {
    let temp = Temp::new()?;
    let lib = LiteProject::create(&temp.0, "books")?.select("2026-06")?;
    let s = lib.action(
        lib.snapshot()?.rev,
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
            bank: "DEMO".into(),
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
fn existing_lite_project_opens_without_touching_other_files() -> Res<()> {
    let temp = Temp::new()?;
    let a = LiteProject::create(&temp.0, "已有项目")?;
    let lib = a.select("2026-10")?;
    let source = fixture(&temp.0, "demo", "001234567", "102.01", "2026-10-31")?;
    lib.read(&source, local)?;
    let expected = lib.snapshot()?;
    let archive = a.root.join("旧版资料归档");
    fs::create_dir(&archive).map_err(err)?;
    let historical = archive.join("保留原件.xlsx");
    fs::copy(&source, &historical).map_err(err)?;
    let root = a.root.clone();
    drop((lib, a));
    let reopened = LiteProject::open(&root)?;
    let lib = reopened.current("2026-10")?;
    let current = lib.snapshot()?;
    assert_eq!(current.rev, expected.rev);
    assert_eq!(current.rows, expected.rows);
    assert!(lib.scan()?.is_empty());
    assert_eq!(
        fs::read(historical).map_err(err)?,
        fs::read(source).map_err(err)?
    );
    Ok(())
}

#[test]
fn independent_projects_lock_relocate_and_reject_a_wrong_database() -> Res<()> {
    let temp = Temp::new()?;
    let a = LiteProject::create(&temp.0, "项目甲")?;
    assert!(a.months()?.is_empty());
    assert!(LiteProject::open(&a.root).is_err());
    assert!(crate::project::open(&a.root).is_err());
    assert!(LiteProject::create(&a.root, "嵌套").is_err());
    let full = crate::project::create(&temp.0, "完整版")?;
    let full_root = full.root.clone();
    drop(full);
    assert!(LiteProject::open(&full_root).is_err());
    let lib = a.select("2026-12")?;
    let source = fixture(&temp.0, "example", "0001234567", "0.00", "2026-12-31")?;
    let relative = std::path::Path::new("公司甲/支行乙");
    lib.import(&source, relative, false, local)?;
    let s = lib.snapshot()?;
    assert_eq!(s.accounts[0].folder_hint, "支行乙");
    assert!(s.accounts[0].company.is_empty() && s.accounts[0].used);
    let input = lib.input_folder()?;
    assert_eq!(
        fs::read(&source).map_err(err)?,
        fs::read(input.join(relative).join("example.xlsx")).map_err(err)?
    );
    let s = lib.action(
        s.rev,
        Action {
            action: "review".into(),
            id: s.rows[0].id.clone(),
            bank: "银行甲".into(),
            account: "0007654321".into(),
            balance: "0.00".into(),
            date: "2026-12-31".into(),
            currency: "USD".into(),
            remember: true,
            ..Default::default()
        },
    )?;
    assert_eq!(s.rules.len(), 1);
    let export = lib.export(s.rev, false)?;
    assert!(export.path.ends_with("对账单提取_2026年12月.xlsx"));
    assert!(lib.export(s.rev, false)?.path.ends_with("_V2.xlsx"));
    assert!(lib.export(s.rev, false)?.path.ends_with("_V3.xlsx"));
    let backup = a.backup()?;
    let copy = crate::project::connect(&backup, true)?;
    assert_eq!(
        copy.query_row("SELECT count(*) FROM lite_source", [], |r| r
            .get::<_, i64>(0))
            .map_err(err)?,
        1
    );
    drop(copy);
    let other = LiteProject::create(&temp.0, "项目乙")?;
    let peer = other.select("2026-12")?;
    peer.read(&source, local)?;
    let b = peer.snapshot()?;
    assert!(b.rules.is_empty() && !b.allow_missing_bank);
    assert_eq!(b.accounts.len(), 1);
    assert_eq!(b.accounts[0].account, "0001234567");
    assert_ne!(b.accounts[0].account, s.accounts[0].account);
    assert_eq!(b.rows[0].account, "0001234567");
    let next = a.select("2027-01")?;
    assert!(lib.snapshot().is_err());
    let jan = fixture(&temp.0, "jan", "0001234567", "82.43", "2027-01-31")?;
    next.read(&jan, local)?;
    let r = next.snapshot()?;
    assert_eq!(
        (&r.rows[0].bank, &r.rows[0].account),
        (&s.rows[0].bank, &s.rows[0].account)
    );
    assert_eq!(r.rows[0].balance, "82.43");
    let root = a.root.clone();
    drop((lib, next, a));
    let moved = temp.0.join("已搬迁");
    fs::rename(&root, &moved).map_err(err)?;
    let reopened = LiteProject::open(&moved)?;
    assert_eq!(reopened.last()?, "2027-01");
    let dec = reopened.select("2026-12")?;
    assert_eq!(dec.snapshot()?.rows, s.rows);
    assert_eq!(
        dec.preview(&s.rows[0].source, 1)?.0,
        fs::read(source).map_err(err)?
    );
    assert!(dec
        .export_folder()?
        .join("对账单提取_2026年12月_V3.xlsx")
        .exists());
    drop((dec, reopened));
    fs::copy(
        other.root.join(".bankdesk/lite.db"),
        moved.join(".bankdesk/lite.db"),
    )
    .map_err(err)?;
    assert!(LiteProject::open(&moved).is_err());
    Ok(())
}

#[test]
fn scan_only_new_originals_move_month_and_skip_retained_files() -> Res<()> {
    let temp = Temp::new()?;
    let a = LiteProject::create(&temp.0, "资料")?;
    assert!(a.select("2026-15").is_err());
    let nov = a.select("2026-11")?;
    let x = fixture(&temp.0, "month", "0001234567", "70.35", "2026-10-31")?;
    let dir = crate::project::subdir(&nov.input_folder()?, "公司")?;
    let orig = dir.join("测试.xlsx");
    fs::copy(&x, &orig).map_err(err)?;
    fs::copy(&x, nov.export_folder()?.join("干扰.xlsx")).map_err(err)?;
    fs::copy(&x, dir.join("~$打开中.xlsx")).map_err(err)?;
    fs::copy(&x, dir.join("余额调节表.xlsx")).map_err(err)?;
    assert_eq!(nov.scan()?, vec![orig.clone()]);
    assert_eq!(
        nov.import(&orig, std::path::Path::new(""), true, local)?
            .added,
        1
    );
    assert!(nov.scan()?.is_empty());
    let s = nov.snapshot()?;
    assert_eq!(s.rows[0].status, "pending");
    assert!(s.receipts[0].pending && !s.receipts[0].received);
    assert!(nov.export(s.rev, true).is_err());
    let mv = || Action {
        action: "move".into(),
        source: s.rows[0].source.clone(),
        month: "2026-10".into(),
        ..Default::default()
    };
    assert!(nov.action(s.rev, mv()).is_err());
    a.select("2026-10")?;
    let nov = a.select("2026-11")?;
    assert!(nov.action(s.rev, mv()).is_err());
    let empty = nov.action(nov.snapshot()?.rev, mv())?;
    assert!(empty.rows.is_empty() && nov.scan()?.is_empty() && orig.exists());
    assert!(!empty.receipts[0].received);
    let oct = a.select("2026-10")?;
    assert!(oct.scan()?.is_empty());
    let s = oct.snapshot()?;
    assert_eq!(s.rows[0].status, "auto");
    assert!(s.receipts[0].received);
    assert!(oct.input_folder()?.join("公司/测试.xlsx").is_file());
    assert!(oct.export(s.rev, false).is_ok());
    let empty = oct.action(
        s.rev,
        Action {
            action: "clear".into(),
            ..Default::default()
        },
    )?;
    assert!(empty.rows.is_empty() && oct.scan()?.is_empty());
    assert_eq!(oct.read(&x, local)?.added, 1);
    let changed = fixture(&temp.0, "month", "0001234567", "30.36", "2026-10-31")?;
    assert_eq!(oct.read(&changed, local)?.added, 1);
    assert!(oct.input_folder()?.join("month_V2.xlsx").is_file());
    assert!(oct.snapshot()?.rows.iter().all(|r| !r.conflict.is_empty()));
    Ok(())
}

#[test]
#[ignore = "Set BANKDESK_LITE_SAMPLE to the private folder of 31 bank originals"]
fn local_statements_only() -> Res<()> {
    let source =
        PathBuf::from(std::env::var_os("BANKDESK_LITE_SAMPLE").ok_or("未设置本地样本目录")?);
    let resources = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../resources");
    let scratch = Temp::new()?;
    let lib = LiteProject::create(&scratch.0, "test")?.select("2026-11")?;
    let paths = selected_files(&[source], &lib.project.root)?;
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
    let mut fields = [0; 4];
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
        for (i, v) in [&row.bank, &row.account, &row.balance, &row.date]
            .iter()
            .enumerate()
        {
            if !v.is_empty() {
                fields[i] += 1
            }
        }
        if row.status == "auto" {
            assert!(
                row.issues.is_empty()
                    && !row.bank.is_empty()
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
    let dir = lib.project.root.clone();
    drop(lib);
    let s2 = LiteProject::open(&dir)?.select("2026-11")?.snapshot()?;
    assert_eq!(s2.rows, s.rows);
    eprintln!("Review categories (may overlap): {reasons:?}");
    eprintln!("Lite verification: {} files, {pages} pages, {} rows, nonempty fields {fields:?}, {auto} ready and exported. Repeat scan and restart verified.",paths.len(),s.rows.len());
    Ok(())
}

fn account_action(number: &str) -> Action {
    Action {
        action: "account".into(),
        account: number.into(),
        bank: "DEMO".into(),
        currency: "USD".into(),
        ..Default::default()
    }
}
fn choose(ids: &[&str]) -> Action {
    Action {
        action: "scope".into(),
        ids: ids.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    }
}

#[test]
fn project_register_before_month_and_inherited_empty_scope() -> Res<()> {
    let temp = Temp::new()?;
    let p = LiteProject::create(&temp.0, "小组甲")?;
    let desk = p.current("")?;
    assert!(p.root.join("账户台账/账户台账模板.xlsx").is_file());
    let s = desk.action(desk.snapshot()?.rev, account_action("0000000188"))?;
    let s = desk.action(s.rev, account_action("0000000189"))?;
    assert!(s.receipts.is_empty() && p.months()?.is_empty());
    assert_eq!(desk.report(s.rev, false, "ledger")?.count, 2);
    assert!(desk.report(s.rev, false, "checklist").is_err());
    assert!(desk.action(s.rev, choose(&[])).is_err());
    let nov = p.select("2026-11")?;
    assert!(desk.snapshot().is_err());
    let s = nov.snapshot()?;
    assert_eq!(s.receipts.len(), 2);
    assert!(s.receipts.iter().all(|r| r.expected && !r.received));
    let first = s.accounts[0].id.clone();
    assert!(nov.action(s.rev, choose(&["no-such-account"])).is_err());
    let s = nov.action(s.rev, choose(&[&first]))?;
    assert_eq!(s.receipts.iter().filter(|r| r.expected).count(), 1);
    let oct = p.select("2026-10")?;
    assert!(oct.snapshot()?.receipts.iter().all(|r| r.expected));
    let dec = p.select("2026-12")?;
    let s = dec.snapshot()?;
    assert!(s.receipts[0].expected && !s.receipts[1].expected);
    let s = dec.action(s.rev, choose(&[]))?;
    let s = dec.action(s.rev, account_action("0000000190"))?;
    assert!(s.receipts.iter().all(|r| !r.expected));
    let root = p.root.clone();
    drop((p, oct, nov, dec, desk));
    let p = LiteProject::open(&root)?;
    assert!(p
        .current("2026-12")?
        .snapshot()?
        .receipts
        .iter()
        .all(|r| !r.expected));
    assert!(p
        .select("2027-01")?
        .snapshot()?
        .receipts
        .iter()
        .all(|r| !r.expected));
    assert_eq!(
        p.select("2026-11")?
            .snapshot()?
            .receipts
            .iter()
            .filter(|r| r.expected)
            .count(),
        1
    );
    Ok(())
}

#[test]
fn closed_account_keeps_prior_receipts_and_new_statement_needs_confirmation() -> Res<()> {
    let temp = Temp::new()?;
    let p = LiteProject::create(&temp.0, "小组乙")?;
    let nov = p.select("2026-11")?;
    let old = fixture(&temp.0, "nov", "00001234567", "0.01", "2026-11-30")?;
    nov.read(&old, local)?;
    let s = nov.snapshot()?;
    assert_eq!(s.accounts.len(), 1);
    assert!(s.accounts[0].company.is_empty());
    assert!(s.receipts[0].expected && s.receipts[0].received && !s.receipts[0].pending);
    let id = s.accounts[0].id.clone();
    assert!(nov
        .action(
            s.rev,
            Action {
                action: "delete_account".into(),
                id: id.clone(),
                ..Default::default()
            }
        )
        .is_err());
    let update = |closed| Action {
        id: id.clone(),
        closed,
        company: "示例单位".into(),
        short_name: "示例".into(),
        ..account_action("00001234567")
    };
    let s = nov.action(s.rev, update(true))?;
    assert!(s.receipts[0].received && s.receipts[0].expected);
    assert_eq!(s.accounts[0].last_month, "2026-11");
    let dec = p.select("2026-12")?;
    let new = fixture(&temp.0, "dec", "00001234567", "0.02", "2026-12-31")?;
    dec.read(&new, local)?;
    let s = dec.snapshot()?;
    assert!(!s.receipts[0].expected && !s.receipts[0].received);
    assert_eq!(s.accounts.len(), 1);
    assert_eq!(s.pending.len(), 1);
    assert!(s.pending[0].account_issue.contains("销户"));
    assert_eq!(s.pending[0].period, "2026-12");
    assert!(dec.export(s.rev, false).is_err());
    assert!(p.select("2026-11")?.snapshot()?.receipts[0].received);
    let dec = p.select("2026-12")?;
    let s = dec.action(dec.snapshot()?.rev, update(false))?;
    assert!(s.receipts[0].received && !s.receipts[0].expected);
    assert_eq!(s.accounts[0].first_month, "2026-11");
    assert_eq!(s.accounts[0].last_month, "2026-12");
    let s = dec.action(s.rev, choose(&[&id]))?;
    assert!(s.receipts[0].received && s.receipts[0].expected);
    assert!(p.select("2027-01")?.snapshot()?.receipts[0].expected);
    Ok(())
}

#[test]
fn duplicate_balance_missing_source_exclusion_and_report_are_consistent() -> Res<()> {
    let temp = Temp::new()?;
    let lib = LiteProject::create(&temp.0, "小组丙")?.select("2027-03")?;
    let a = fixture(&temp.0, "source-a", "0001234500", "100", "2027-03-31")?;
    let b = fixture(&temp.0, "source-b", "0001234500", "200", "2027-03-31")?;
    lib.read(&a, local)?;
    lib.read(&b, local)?;
    let s = lib.snapshot()?;
    assert_eq!(s.receipts.len(), 1);
    assert!(
        s.receipts[0].received && s.receipts[0].pending && s.receipts[0].reason.contains("冲突")
    );
    let s = lib.action(
        s.rev,
        Action {
            action: "exclude".into(),
            id: s.rows[0].id.clone(),
            ..Default::default()
        },
    )?;
    assert!(s.receipts[0].received && !s.receipts[0].pending);
    let s = lib.action(
        s.rev,
        Action {
            action: "company".into(),
            ids: vec![s.accounts[0].id.clone()],
            company: "示例公司".into(),
            short_name: "示例".into(),
            ..Default::default()
        },
    )?;
    assert!(lib.report(s.rev, false, "details").is_err());
    let report = lib.report(s.rev, true, "details")?;
    assert!(report.path.ends_with("对账单明细_2027年03月_部分导出.xlsx"));
    let actual = engine::excel(&fs::read(&report.path).map_err(err)?)?;
    assert!(actual.texts[0].contains("示例公司\tDEMO\t0001234500\tUSD\t200\t2027-03-31"));
    let file = lib.input_folder()?.join("source-b.xlsx");
    fs::write(&file, b"tampered").map_err(err)?;
    let s = lib.snapshot()?;
    assert!(!s.receipts[0].received && s.receipts[0].pending);
    assert!(s.accounts[0].last_month.is_empty());
    assert!(lib.report(s.rev, true, "details").is_err());
    let checklist = lib.report(s.rev, false, "checklist")?;
    let x = engine::excel(&fs::read(&checklist.path).map_err(err)?)?;
    assert!(x.texts[0].contains("未收到") && x.texts[0].contains("原件已变更"));
    fs::copy(&b, &file).map_err(err)?;
    assert!(lib.snapshot()?.receipts[0].received);
    let s = lib.action(
        s.rev,
        Action {
            action: "remove".into(),
            source: s.rows[1].source.clone(),
            ..Default::default()
        },
    )?;
    assert!(s.receipts[0].expected && !s.receipts[0].received);
    Ok(())
}

#[test]
fn excel_preview_before_first_month_rejects_file_and_revision_changes() -> Res<()> {
    let temp = Temp::new()?;
    let p = LiteProject::create(&temp.0, "小组丁")?;
    let lib = p.current("")?;
    let rev = lib.snapshot()?.rev;
    let input = temp.0.join("原表.xlsx");
    let sample = Account {
        bank: "DEMO".into(),
        currency: "USD".into(),
        account: "00011234567890000012".into(),
        company: "示例公司".into(),
        ..Default::default()
    };
    let bytes = register_excel::ledger(&[sample.clone()])?;
    fs::write(&input, &bytes).map_err(err)?;
    let draft = lib.register_preview(rev, Some(&input))?;
    assert_eq!(draft.lines[0].kind, "new");
    assert!(lib.snapshot()?.accounts.is_empty());
    fs::write(&input, b"changed").map_err(err)?;
    assert!(lib.register_commit(rev, &draft, &[2]).is_err());
    fs::write(&input, &bytes).map_err(err)?;
    assert!(lib.register_commit(rev, &draft, &[999]).is_err());
    let s = lib.register_commit(rev, &draft, &[2])?;
    assert_eq!(s.accounts[0].account, sample.account);
    assert_eq!(s.accounts[0].source, "Excel 导入");
    assert_eq!(
        fs::read(p.root.join("账户台账/导入原表/原表.xlsx")).map_err(err)?,
        bytes
    );
    assert!(lib.register_commit(rev, &draft, &[2]).is_err());
    let preview = lib.register_preview(s.rev, Some(&input))?;
    assert_eq!(preview.lines[0].kind, "duplicate");
    assert!(lib.register_commit(s.rev, &preview, &[2]).is_err());
    let changed = Account {
        company: "另一个单位".into(),
        closed: true,
        ..sample
    };
    fs::write(&input, register_excel::ledger(&[changed])?).map_err(err)?;
    let preview = lib.register_preview(s.rev, Some(&input))?;
    assert_eq!(preview.lines[0].kind, "conflict");
    assert_eq!(lib.snapshot()?.accounts[0].company, "示例公司");
    let s = lib.register_commit(s.rev, &preview, &[2])?;
    assert_eq!(s.accounts.len(), 1);
    assert!(s.accounts[0].closed && s.accounts[0].company == "另一个单位");
    assert!(p.root.join("账户台账/导入原表/原表_V2.xlsx").exists());
    let ledger = lib.report(s.rev, false, "ledger")?;
    assert!(ledger.path.ends_with("账户台账.xlsx"));
    assert!(lib
        .report(s.rev, false, "ledger")?
        .path
        .ends_with("_V2.xlsx"));
    Ok(())
}

#[test]
fn v1_book_upgrade_backs_up_once_and_history_requires_consent() -> Res<()> {
    let temp = Temp::new()?;
    let project = LiteProject::create(&temp.0, "存量项目")?;
    let lib = project.select("2026-09")?;
    let orig = fixture(&temp.0, "old", "0000077777", "0", "2026-09-30")?;
    lib.read(&orig, local)?;
    let root = project.root.clone();
    let manifest = root.join(".bankdesk/lite-project.json");
    let mut m: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest).map_err(err)?).map_err(err)?;
    m["version"] = 1.into();
    fs::write(&manifest, serde_json::to_vec(&m).map_err(err)?).map_err(err)?;
    let old = r#"{"accounts":[{"id":"8","bank":"DEMO","currency":"USD","account":"000888881","note":"保留"}],"seq":8}"#;
    project
        .db()?
        .execute("UPDATE lite_project SET shared=?1", [old])
        .map_err(err)?;
    drop((lib, project));
    let p = LiteProject::open(&root)?;
    let lib = p.current("2026-09")?;
    let s = lib.snapshot()?;
    assert_eq!(s.accounts.len(), 1);
    assert_eq!(s.accounts[0].note, "保留");
    assert_eq!(s.pending.len(), 1);
    let backups = || -> Res<Vec<_>> {
        Ok(fs::read_dir(root.join("项目备份"))
            .map_err(err)?
            .flatten()
            .map(|p| p.path())
            .collect())
    };
    assert_eq!(backups()?.len(), 2);
    let backup = backups()?
        .into_iter()
        .find(|p| p.extension().unwrap() == "db")
        .unwrap();
    let old_db = crate::project::connect(&backup, true)?;
    assert_eq!(
        old_db
            .query_row("SELECT shared FROM lite_project", [], |r| r
                .get::<_, String>(0))
            .map_err(err)?,
        old
    );
    drop(old_db);
    let draft = lib.register_preview(s.rev, None)?;
    assert_eq!(draft.lines.len(), 1);
    assert_eq!(lib.snapshot()?.accounts.len(), 1);
    let s = lib.register_commit(s.rev, &draft, &[1])?;
    assert_eq!(s.accounts.len(), 2);
    assert!(s.pending.is_empty() && s.receipts[1].received);
    assert!(lib.register_preview(s.rev, None)?.lines.is_empty());
    drop((lib, p));
    let _p = LiteProject::open(&root)?;
    assert_eq!(backups()?.len(), 2);
    Ok(())
}

#[test]
fn inventory_mixed_directories_and_reparse_transaction() -> Res<()> {
    let temp = Temp::new()?;
    let folder = temp.0.join("余额调节表和银行对账单");
    fs::create_dir(&folder).map_err(err)?;
    let file = fixture(&folder, "real", "0001234567", "0.00", "2026-11-30")?;
    for name in ["余额调节表.pdf", "sample.zip", "daily.htm", "daily2.HTML"] {
        fs::write(folder.join(name), b"sample").map_err(err)?;
    }
    let lib = LiteProject::create(&temp.0, "test")?.select("2026-11")?;
    let files = store::inventory(&[folder], &lib.project.root)?;
    assert_eq!(files.len(), 5);
    assert_eq!(files.iter().filter(|(_, s)| s.is_empty()).count(), 3);
    lib.read(&file, local)?;
    let old = lib.snapshot()?;
    let src = &old.rows[0].source;
    assert!(lib.reparse(old.rev, src, |_| Err("test".into())).is_err());
    assert_eq!(lib.snapshot()?.rev, old.rev);
    let s = lib.reparse(old.rev, src, local)?;
    assert_eq!(s.rows.len(), 1);
    assert_eq!(s.accounts.len(), 1);
    assert_eq!(s.rows[0].balance, "0.00");
    assert!(lib.reparse(old.rev, src, |_| panic!("stale")).is_err());
    let r = &s.rows[0];
    let after = lib.action(
        s.rev,
        Action {
            action: "review".into(),
            id: r.id.clone(),
            bank: r.bank.clone(),
            currency: r.currency.clone(),
            account: r.account.clone(),
            balance: "1.00".into(),
            date: r.date.clone(),
            ..Default::default()
        },
    )?;
    assert!(lib.reparse(after.rev, src, |_| panic!("reviewed")).is_err());
    assert_eq!(lib.snapshot()?.rows[0].balance, "1.00");
    Ok(())
}
