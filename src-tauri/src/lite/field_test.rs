//! Optional, local-only acceptance run. No paths, field values or page text in logs.
//! Run against an authorised, read-only sample directory. Only the isolated
//! scratch project receives copies. The source directory is never a project.
use super::*;
use crate::engine;
use std::{collections::BTreeMap, path::PathBuf};

#[test]
#[ignore = "local statements only; opt in with BANKDESK_TEST_INPUT and BANKDESK_TEST_PROFILE"]
fn local_batch() -> Res<()> {
    let profile = std::env::var("BANKDESK_TEST_PROFILE").map_err(engine::err)?;
    assert!(matches!(profile.as_str(), "eu" | "af"));
    let source = PathBuf::from(std::env::var_os("BANKDESK_TEST_INPUT").ok_or("未设置测试目录")?);
    let resources = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../resources");
    let temp = tests::Temp::new()?;
    let p = LiteProject::create(&temp.0, "acceptance")?;
    let lib = p.select("2026-11")?;
    let mut files = store::inventory(std::slice::from_ref(&source), &p.root)?;
    files.sort_by_key(|(f, _)| {
        (
            is_html(&f.to_string_lossy()) || f.extension().is_some_and(|s| s == "zip"),
            f.to_string_lossy().to_lowercase(),
        )
    });
    assert_eq!(files.len(), if profile == "eu" { 103 } else { 31 });
    let mut tags = HashMap::new();
    let mut seen = 0;
    let mut skipped = 0;
    let mut errors = 0;
    let mut pages = 0;
    let mut ocr = 0;
    let mut assigned = HashMap::new();
    for (idx, (path, reason)) in files.iter().enumerate() {
        if !reason.is_empty() {
            skipped += 1;
            continue;
        }
        let rel = path
            .strip_prefix(&source)
            .unwrap()
            .parent()
            .unwrap_or(std::path::Path::new(""));
        let outcome = lib.import(path, rel, false, |doc| {
            let mut count = 0;
            let mut total = 0;
            let mut scanned = Vec::new();
            let pg = engine::extract_reporting(doc, &resources, |e| {
                match e.stage {
                    engine::Stage::Reading => count += 1,
                    engine::Stage::Ocr => scanned.push(e.page),
                    engine::Stage::Saving => panic!("worker cannot commit"),
                }
                assert_eq!(e.page, count);
                if total > 0 {
                    assert_eq!(total, e.total);
                }
                total = e.total;
            })?;
            if doc.path.to_lowercase().ends_with(".pdf") {
                assert_eq!(total, pg.texts.len());
                assert_eq!(count, total);
                assert_eq!(pg.scanned, scanned);
            } else {
                assert_eq!(count, 0);
            }
            pages += pg.texts.len();
            ocr += pg.scanned.len();
            Ok(pg)
        });
        match outcome {
            Ok(o) if o.added > 0 => {
                seen += 1;
                tags.insert(o.source.clone(), idx + 1);
                assigned.insert(o.source, path);
            }
            Ok(_) => {
                eprintln!("skip #{}", idx + 1);
                skipped += 1;
            }
            Err(e) => {
                let class = if e.contains("加密") || e.contains("格式") {
                    "format"
                } else {
                    "read"
                };
                eprintln!("error #{} {class}", idx + 1);
                errors += 1;
            }
        }
        if idx % 10 == 0 {
            eprintln!("{} / {} files checked", idx + 1, files.len())
        }
    }
    let snap = lib.snapshot()?;
    let mut hist = 0;
    let mut by_status = BTreeMap::new();
    let mut fields = [0usize; 6];
    let mut digest_rows = Vec::new();
    let mut languages = BTreeMap::new();
    let mut readers = BTreeMap::new();
    for r in &snap.rows {
        let id = tags[&r.source];
        *languages.entry(&r.language).or_insert(0usize) += 1;
        *readers.entry(&r.ocr_profile).or_insert(0usize) += 1;
        let values = [
            &r.bank,
            &r.account,
            &r.date,
            &r.balance,
            &r.currency,
            &r.company,
        ];
        let mask: String = values
            .into_iter()
            .zip("BADMCH".chars())
            .enumerate()
            .map(|(i, (v, c))| {
                if v.is_empty() {
                    '-'
                } else {
                    fields[i] += 1;
                    c
                }
            })
            .collect();
        let status = if !r.conflict.is_empty() {
            "conflict"
        } else {
            &r.status
        };
        *by_status.entry(status).or_insert(0usize) += 1;
        if status == "auto" {
            assert!(
                r.issues.is_empty()
                    && !r.account.is_empty()
                    && !r.bank.is_empty()
                    && amount(&r.balance).is_some()
            );
            assert!(r.date == "2026-11-30", "unverified cutoff #{id}");
        }
        if status == "history" {
            hist += 1;
        }
        if id <= 56 && profile == "eu" {
            let flags = r
                .issues
                .iter()
                .filter_map(|s| {
                    [
                        "月末",
                        "开户行",
                        "账号",
                        "币种",
                        "缺少",
                        "扫描",
                        "不符",
                        "不一致",
                        "末笔",
                        "交易",
                        "期末",
                        "余额",
                        "截止",
                    ]
                    .iter()
                    .find(|p| s.contains(**p))
                    .copied()
                })
                .collect::<Vec<_>>();
            eprintln!(
                "#{id} {mask} {status} {} {} {}",
                r.month_end,
                if r.date == "2026-11-30" { "E" } else { "-" },
                flags.join("/")
            );
        }
        digest_rows.push(serde_json::json!([
            r.source, r.page, r.bank, r.account, r.date, r.balance, r.currency, r.company
        ]));
    }
    digest_rows.sort_by_key(|s| {
        (
            s[0].as_str().unwrap().to_string(),
            s[1].as_u64().unwrap(),
            s.to_string(),
        )
    });
    let digest = blake3::hash(&serde_json::to_vec(&digest_rows).unwrap());
    eprintln!("batch {profile} total={} accepted={seen} skipped={skipped} errors={errors} pages+sheets={pages} OCR={ocr} rows={} fields={fields:?} status={by_status:?} ledger={} digest={digest}",files.len(),snap.rows.len(),snap.accounts.len());
    eprintln!("batch metadata languages={languages:?} OCR rows={readers:?}");
    let count = by_status.get("auto").copied().unwrap_or(0);
    assert!(count > 0);
    assert!(lib.scan()?.is_empty());
    let receipt = lib.export(snap.rev, true)?;
    assert_eq!(receipt.count, count);
    let details = lib.report(snap.rev, true, "details")?;
    assert_eq!(details.count, count);
    lib.report(snap.rev, true, "checklist")?;
    let dbroot = p.root.clone();
    for (hash, path) in &assigned {
        let row = snap.rows.iter().find(|r| &r.source == hash).unwrap();
        assert_eq!(
            blake3::hash(&lib.preview(hash, row.page)?.0),
            blake3::hash(&std::fs::read(path).map_err(engine::err)?)
        );
        assert_eq!(
            lib.read(path, |_| panic!("already imported"))
                .unwrap()
                .added,
            0
        );
    }
    drop(lib);
    drop(p);
    let restored = LiteProject::open(&dbroot)?.select("2026-11")?.snapshot()?;
    assert_eq!(restored.rows.len(), snap.rows.len());
    assert_eq!(
        restored
            .rows
            .iter()
            .filter(|r| r.status == "history")
            .count(),
        hist
    );
    if profile == "af" {
        assert_eq!((seen, errors, skipped), (31, 0, 0));
        assert_eq!(snap.rows.len(), 42);
    } else {
        assert_eq!((seen, errors, skipped), (99, 1, 3));
        assert_eq!(snap.rows.iter().filter(|r| r.daily).count(), 46);
        assert_eq!(hist, 40);
    }
    Ok(())
}
