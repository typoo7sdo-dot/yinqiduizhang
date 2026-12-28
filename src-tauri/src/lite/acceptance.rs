//! Opt-in, offline differential audit. Use a private, new output directory outside source control.
use super::*;
use crate::engine;
use std::{fs, path::PathBuf, time::Instant};
#[test]
#[ignore = "requires private copies and a new directory for confidential audit output"]
fn batch() -> Res<()> {
    let var = |key: &str| {
        std::env::var_os(key)
            .map(PathBuf::from)
            .ok_or_else(|| key.to_owned())
    };
    let source = var("BANKDESK_AUDIT_INPUT")?
        .canonicalize()
        .map_err(engine::err)?;
    let output = var("BANKDESK_AUDIT_OUTPUT")?;
    let parent = output
        .parent()
        .ok_or("output")?
        .canonicalize()
        .map_err(engine::err)?;
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .canonicalize()
        .map_err(engine::err)?;
    assert!(!parent.starts_with(&repo) && !parent.starts_with(&source));
    fs::create_dir(&output).map_err(engine::err)?;
    let resources = repo.join("resources");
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
    let mut logs = vec![];
    let mut assigned = vec![];
    let mut read = 0;
    for (idx, (path, reason)) in files.iter().enumerate() {
        let start = Instant::now();
        let rel = path.strip_prefix(&source).unwrap();
        let name = rel.to_string_lossy().replace('\\', "/");
        let ord = name
            .split('/')
            .next()
            .filter(|v| v.len() == 3 && v.chars().all(|c| c.is_ascii_digit()))
            .map(str::to_string)
            .unwrap_or_else(|| format!("{:03}", idx + 1));
        let mut log = serde_json::json!({"id":ord,"path":name,"reason":reason});
        if reason.is_empty() {
            let mut n = 0;
            let mut ocr = 0;
            let outcome = lib.import(path, rel.parent().unwrap(), false, |doc| {
                let mut count = 0;
                let pg = if let Ok(cache) = var("BANKDESK_AUDIT_PAGES") {
                    let pair = cache.join(format!("{ord}.json"));
                    if pair.is_file() {
                        let page: engine::Pages =
                            serde_json::from_slice(&fs::read(pair).map_err(engine::err)?)
                                .map_err(engine::err)?;
                        assert_eq!(
                            fs::read_to_string(cache.join(format!("{ord}.hash")))
                                .map_err(engine::err)?,
                            doc.hash
                        );
                        count = page.texts.len();
                        page
                    } else {
                        let page = engine::extract(doc, &resources)?;
                        count = page.texts.len();
                        page
                    }
                } else {
                    engine::extract_reporting(doc, &resources, |ev| {
                        if ev.page % 5 == 0 && matches!(ev.stage, engine::Stage::Reading) {
                            eprintln!("reading #{} p{}/{}", ord, ev.page, ev.total);
                        }
                        if matches!(ev.stage, engine::Stage::Reading) {
                            count += 1;
                        }
                        assert_eq!(ev.page, count);
                    })?
                };
                fs::write(output.join(format!("{ord}.hash")), &doc.hash).map_err(engine::err)?;
                n = pg.texts.len();
                ocr = pg.scanned.len();
                if doc.path.to_lowercase().ends_with(".pdf") {
                    assert_eq!(count, n);
                }
                fs::write(
                    output.join(format!("{ord}.json")),
                    serde_json::to_vec(&pg).map_err(engine::err)?,
                )
                .map_err(engine::err)?;
                Ok(pg)
            });
            match outcome {
                Ok(o) => {
                    log["message"] = o.message.into();
                    log["added"] = o.added.into();
                    log["source"] = o.source.clone().into();
                    if o.added > 0 {
                        assigned.push((o.source, path));
                    }
                }
                Err(error) => log["error"] = error.into(),
            }
            log["pages"] = n.into();
            log["ocr"] = ocr.into();
            read += n;
        }
        log["ms"] = (start.elapsed().as_millis() as u64).into();
        eprintln!(
            "#{} {}/{} read={} rows={} ms={}",
            ord,
            idx + 1,
            files.len(),
            read,
            log["added"],
            log["ms"]
        );
        logs.push(log);
        fs::write(
            output.join("index.json"),
            serde_json::to_vec(&logs).map_err(engine::err)?,
        )
        .map_err(engine::err)?;
    }
    let snap = lib.snapshot()?;
    fs::write(
        output.join("snapshot.json"),
        serde_json::to_vec(&snap).map_err(engine::err)?,
    )
    .map_err(engine::err)?;
    let count = snap
        .rows
        .iter()
        .filter(|r| r.status == "auto" && r.conflict.is_empty())
        .count();
    if count > 0 {
        assert_eq!(lib.export(snap.rev, true)?.count, count);
        assert_eq!(lib.report(snap.rev, true, "details")?.count, count);
    }
    lib.report(snap.rev, true, "checklist")?;
    for (hash, path) in assigned {
        let row = snap.rows.iter().find(|r| r.source == hash).unwrap();
        assert_eq!(
            blake3::hash(&lib.preview(&hash, row.page)?.0),
            blake3::hash(&fs::read(path).map_err(engine::err)?)
        );
        assert_eq!(lib.read(path, |_| panic!("duplicate imported"))?.added, 0);
    }
    let dbroot = p.root.clone();
    drop(lib);
    drop(p);
    let restored = LiteProject::open(&dbroot)?.select("2026-11")?.snapshot()?;
    assert_eq!(snap.rows, restored.rows);
    Ok(())
}
