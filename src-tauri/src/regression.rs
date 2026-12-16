//! Private sample regression. Set BANKDESK_SAMPLE_ROOT to the directory containing
//! both input folders, then run cargo test --no-default-features regression:: -- --ignored.
//! Neither the source documents nor their extracted values are fixtures in this repo.
use crate::{
    engine, export, intake, project, projects,
    workspace::{export_archive, ExportKind},
    Record, Task,
};
use std::fs;
struct Scratch(PathBuf);
impl Scratch {
    fn create() -> Result<Self, String> {
        let base = std::env::temp_dir();
        let path = base.join(format!(
            "bankdesk-private-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        ));
        fs::create_dir(&path).map_err(engine::err)?;
        Ok(Self(path))
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        if self.0.parent() == Some(std::env::temp_dir().as_path())
            && self
                .0
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("bankdesk-private-"))
        {
            fs::remove_dir_all(&self.0).expect("请检查测试临时目录清理");
        }
    }
}
use calamine::{Data, Range, Reader, Xlsx};
use rust_decimal::Decimal;
use std::{
    collections::HashSet,
    io::Cursor,
    path::{Path, PathBuf},
};

#[test]
#[ignore = "Requires the local 40-document sample and the bundled PDFium and OCR resources"]
fn local_sample_round_trip() -> Result<(), String> {
    let root = PathBuf::from(
        std::env::var_os("BANKDESK_SAMPLE_ROOT")
            .ok_or("请设置 BANKDESK_SAMPLE_ROOT，指向两类原件的上级目录")?,
    );
    let resources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../resources");
    let scratch = Scratch::create()?;
    let p = project::create(&scratch.0, "隔离样本")?;
    let month = std::env::var("BANKDESK_SAMPLE_MONTH").unwrap_or_else(|_| "2026-11".into());
    let mut task = intake::month(&p, &month)?;
    let mut originals = vec![];
    let store = p.db()?;
    let rules = store.rules()?;
    for (category, count) in [("对账单", 31), ("余额调节表", 9)] {
        let files = intake::preview(&p, &task, Some(vec![root.join(category)]))?;
        assert_eq!(files.len(), count);
        task = intake::commit(&p, &task.id, &task.updated, &files, files.clone(), false)?;
        originals.extend(files);
    }
    assert_eq!(store.list()?.len(), 1);
    assert_eq!(task.docs.len(), 40);
    let again = intake::preview(&p, &task, None)?;
    assert_eq!(again.len(), 40);
    assert!(again.iter().all(|d| !d.selected));
    assert!(task.docs.iter().all(|d| Path::new(&d.path).is_relative()));
    assert_eq!(task.docs.iter().filter(|d| d.kind == "bank").count(), 31);
    assert_eq!(
        task.docs
            .iter()
            .map(|d| &d.company)
            .collect::<HashSet<_>>()
            .len(),
        6
    );
    let mut pages = [0, 0, 0]; // statements, form PDFs, workbook sheets
    let mut scanned = 0;
    let mut long_statement = false;
    let mut multi_account = false;
    for (idx, doc) in task.docs.iter_mut().enumerate() {
        assert!(
            doc.selected && doc.error.is_empty(),
            "原件 {idx} 不可读取或重复"
        );
        let extracted = engine::extract(&projects::source(&p, doc)?, &resources)
            .map_err(|_| format!("原件 {idx} 解析失败，请检查随程序分发的依赖"))?;
        assert!(!extracted.texts.is_empty(), "原件 {idx} 未读取到页面");
        for &p in &extracted.scanned {
            assert!(
                !extracted.texts[p - 1].trim().is_empty(),
                "原件 {idx} 第 {p} 页 OCR 无结果"
            );
            assert!(
                !extracted.warnings.iter().any(|(page, _)| *page == p),
                "原件 {idx} 第 {p} 页 OCR 出错"
            );
        }
        let rows = engine::rows(doc, idx, &task.month, Ok(extracted), &rules);
        assert!(doc.done && doc.error.is_empty() && !rows.is_empty());
        assert!(rows.iter().all(|r| r.source == idx
            && r.page > 0
            && r.page <= r.end_page
            && r.end_page <= doc.count));
        for &p in &doc.scanned {
            let mut covered = false;
            for r in rows.iter().filter(|r| (r.page..=r.end_page).contains(&p)) {
                covered = true;
                assert!(
                    r.state == "pending" && !r.ready(),
                    "原件 {idx} 第 {p} 页扫描件未经复核"
                );
            }
            assert!(covered, "原件 {idx} 第 {p} 页扫描件丢失");
        }
        scanned += doc.scanned.len();
        if doc.kind == "bank" {
            pages[0] += doc.count;
            long_statement |= doc.count >= 80 && rows.len() == 1 && rows[0].end_page == doc.count;
            multi_account |= doc.count == 1 && rows.len() >= 3 && rows.iter().all(|r| !r.ready());
        } else if doc.sheets.is_empty() {
            pages[1] += doc.count;
        } else {
            pages[2] += doc.count;
            assert_eq!(rows.len(), doc.sheets.len());
            assert!(rows.iter().all(|r| r.ready() && r.account.starts_with('0')));
            assert!(rows
                .iter()
                .flat_map(|r| &r.amounts)
                .any(|v| Decimal::from_str_exact(v).is_ok_and(|v| v.is_zero())));
        }
        task.rows.extend(rows);
    }
    assert_eq!(pages, [180, 46, 2]);
    assert!(scanned >= 26 && long_statement && multi_account);
    store.save(&mut task)?;
    let restored = store.load(&task.id)?;
    assert!(restored.rows == task.rows, "保存再加载后记录发生变化");
    let forms: Vec<_> = restored
        .rows
        .iter()
        .filter(|r| restored.docs[r.source].kind == "form")
        .collect();
    assert_eq!(forms.len(), 47);
    assert!(forms.iter().all(|r| r.amounts.len() == 4));
    assert!(forms
        .iter()
        .any(|r| r.page < r.end_page && !r.ready() && r.amounts.iter().all(|s| !s.is_empty())));
    assert!(forms
        .iter()
        .any(|r| r.amounts.iter().any(|v| v.starts_with('-') && v.len() > 1)));
    assert!(forms.iter().filter(|r| !r.conflict.is_empty()).count() >= 4);
    assert!(restored
        .rows
        .iter()
        .filter(|r| !r.conflict.is_empty() || !r.dash.is_empty())
        .all(|r| !r.ready()));
    assert!(
        restored
            .rows
            .iter()
            .any(|r| restored.docs[r.source].kind == "bank"
                && r.candidates.len() >= 2
                && !r.ready()),
        "没有拦截冲突的期末余额候选"
    );
    assert_eq!(
        store.list()?[0].ready,
        restored.rows.iter().filter(|r| r.ready()).count()
    );
    verify_export(&restored)?;
    let snapshot = crate::workspace::snapshot(&store, &restored.id, &restored.updated)?;
    assert_eq!(
        snapshot.export.bank + snapshot.export.form,
        restored.rows.iter().filter(|r| r.ready()).count()
    );
    assert_eq!(snapshot.pairs.len(), 5);
    let checks = snapshot.checks;
    let intraday: Vec<_> = checks.iter().filter(|c| c.intraday.is_some()).collect();
    assert_eq!(intraday.len(), 3, "Ecobank 同页三个账户必须各归入一组");
    let mut refs = vec![];
    for c in intraday {
        let entry = c.intraday.as_ref().unwrap();
        assert!(entry.agrees && c.statement.is_empty() && !c.passed());
        let row = |id: &str| restored.rows.iter().find(|r| r.id == id).unwrap();
        assert_eq!((c.banks.len(), c.forms.len()), (1, 1));
        let (b, f) = (row(&c.banks[0]), row(&c.forms[0]));
        assert!(b.account == f.account && b.raw_account == f.raw_account && b.page == 1);
        refs.push((b.id.clone(), f.page, f.currency.clone()));
    }
    refs.sort();
    assert_eq!(
        refs.iter()
            .map(|(_, p, cur)| (*p, cur.as_str()))
            .collect::<Vec<_>>(),
        [(3, "USD"), (1, "GHS"), (2, "USD")]
    );
    println!("Ecobank QA: 3 distinct accounts on one page matched to pages 3/1/2. Available amounts agree, pending verification.");
    assert_eq!(
        checks
            .iter()
            .map(|c| c.forms.len() + c.banks.len())
            .sum::<usize>(),
        restored.rows.len()
    );
    assert!(checks.iter().any(|c| c.status == crate::matching::OK));
    assert!(checks.iter().any(|c| c.status == crate::matching::BALANCED));
    assert!(checks.iter().all(|c| !c.reason.is_empty()));
    assert!(checks
        .iter()
        .all(|c| c.passed() == (c.next_action == crate::matching::NextAction::Done)));
    assert!(checks
        .iter()
        .filter(|c| c.forms.len() != 1 || c.banks.len() != 1)
        .all(|c| c.status == crate::matching::MANUAL));
    let data = crate::report::workbook(&checks)?;
    let mut report = Xlsx::new(Cursor::new(data)).map_err(engine::err)?;
    assert_eq!(report.sheet_names(), ["对账结果", "异常清单"]);
    for name in ["对账结果", "异常清单"] {
        let sheet = report.worksheet_range(name).map_err(engine::err)?;
        assert_eq!(sheet.width(), 26);
        assert_eq!(sheet[(1, 25)], "建议操作");
        let expected = checks
            .iter()
            .filter(|c| name == "对账结果" || !c.passed())
            .count();
        assert_eq!(sheet.height(), expected + 2);
        for row in 2..sheet.height() {
            assert!(matches!(&sheet[(row,25)], Data::String(s) if !s.is_empty()));
        }
    }
    eprintln!("{} groups for review and export", checks.len());
    for a in [
        "conflict",
        "review",
        "statement",
        "journal",
        "form",
        "adjust",
        "investigate",
        "done",
    ] {
        let count = checks
            .iter()
            .filter(|c| serde_json::to_value(c.next_action).unwrap() == a)
            .count();
        eprintln!("{a}: {count}");
    }
    assert_eq!(
        report
            .worksheet_range("对账结果")
            .map_err(engine::err)?
            .height(),
        checks.len() + 2
    );
    for state in [
        crate::matching::OK,
        crate::matching::BALANCED,
        crate::matching::WRONG,
        crate::matching::MANUAL,
    ] {
        eprintln!(
            "{} {}",
            state,
            checks.iter().filter(|c| c.status == state).count()
        );
    }

    for suffix in ["", "_V2", "_V3"] {
        let path = export_archive(&p, &task.id, &task.updated, ExportKind::Checks)?;
        assert!(path.ends_with(&format!("月_初核{suffix}.xlsx")));
        let book =
            Xlsx::new(Cursor::new(fs::read(&path).map_err(engine::err)?)).map_err(engine::err)?;
        assert_eq!(book.sheet_names(), ["对账结果", "异常清单"]);
    }
    let balances = export_archive(
        &p,
        &task.id,
        &task.updated,
        ExportKind::Balances { partial: true },
    )?;
    assert!(balances.ends_with("_部分导出.xlsx"));
    let parent = scratch.0.join("迁移目标");
    fs::create_dir(&parent).map_err(engine::err)?;
    let copied = project::open(&p.migrate(&parent)?)?;
    let moved = copied.db()?.load(&task.id)?;
    // Use the relocated, disposable copy to exercise first-time confirmation
    // with no spreadsheet. The unconfirmed original still supports initial exports.
    let target = copied.db()?;
    // Isolated simulation only. Never infer that an unidentified transaction list
    // proves ownership or period coverage just because the balances agree.
    let before = crate::workspace::snapshot(&target, &moved.id, &moved.updated)?;
    let (b, f) = moved
        .rows
        .iter()
        .filter(|b| {
            moved.docs[b.source].kind == "bank"
                && b.account.is_empty()
                && b.date.is_empty()
                && !b.bank.is_empty()
                && !b.currency.is_empty()
        })
        .find_map(|b| {
            moved
                .rows
                .iter()
                .find(|f| {
                    moved.docs[f.source].kind == "form"
                        && moved.docs[f.source].company == moved.docs[b.source].company
                        && f.currency == b.currency
                        && !f.account.is_empty()
                        && f.bank.starts_with(&b.bank)
                        && f.amounts.get(1) == b.amounts.first()
                })
                .map(|f| (b, f))
        })
        .ok_or("缺少同一公司同币种的无表头流水及调节表样本")?;
    assert!(before
        .manual
        .recommendations
        .iter()
        .any(|p| p.bank_id == b.id && p.form_id == f.id));
    let op = serde_json::json!({"action":"link","bank_id":b.id,"form_id":f.id,"account":f.account,"bank":f.bank,
        "currency":f.currency,"date":f.date,"note":"隔离测试模拟补齐，仅验证匹配功能","identity_verified":true,"period_verified":true});
    let linked = crate::monthly::apply(&target, &moved.id, &moved.updated, "manual", op)?;
    let grouped = crate::workspace::snapshot(&target, &linked.id, &linked.updated)?;
    assert_eq!(grouped.checks.len() + 1, before.checks.len());
    let pair = grouped
        .checks
        .iter()
        .find(|c| c.banks.contains(&b.id) && c.forms.contains(&f.id))
        .unwrap();
    assert!(pair.note.contains("隔离测试") && !pair.passed());
    assert_eq!(pair.statement, pair.form_bank);
    let undone = crate::monthly::apply(
        &target,
        &linked.id,
        &linked.updated,
        "manual",
        serde_json::json!({"action":"undo","bank_id":b.id,"form_id":f.id}),
    )?;
    assert_eq!(undone.rows, moved.rows);
    eprintln!("Manual QA: headerless statement and form suggested, merged as pending, undo restored both original records");
    let moved = undone;
    let proposed = crate::workspace::snapshot(&target, &moved.id, &moved.updated)?
        .scope
        .suggestions;
    let safe: Vec<_> = proposed
        .iter()
        .filter(|a| a.warning.is_empty())
        .map(|a| &a.account.id)
        .collect();
    assert!(!safe.is_empty() && safe.len() < proposed.len());
    assert!(moved.scope.accounts.is_empty());
    let approved = crate::monthly::apply(
        &target,
        &moved.id,
        &moved.updated,
        "scope",
        serde_json::json!({"op":"confirm","include":safe}),
    )?;
    assert_eq!(approved.scope.accounts.len(), safe.len());
    let next_start = chrono::NaiveDate::parse_from_str(&crate::month_end(&month)?, "%Y-%m-%d")
        .map_err(engine::err)?
        .succ_opt()
        .ok_or("下月日期无效")?;
    let next = intake::month(&copied, &next_start.format("%Y-%m").to_string())?;
    assert_eq!(next.scope.accounts.len(), safe.len());
    let inherited = crate::workspace::snapshot(&target, &next.id, &next.updated)?;
    assert_eq!(inherited.scope.draft_missing, safe.len());
    assert!(!next.scope.confirmed && next.rows.is_empty());
    eprintln!("Register QA: {} distinct identities, {} eligible for confirmation, {} requiring review, carried {}",
        proposed.len(), safe.len(), proposed.len()-safe.len(), next.scope.accounts.len());
    assert_eq!(moved.rows.len(), task.rows.len());
    assert_eq!(intake::preview(&copied, &moved, None)?.len(), 40);
    assert!(projects::source_issues(&copied, &moved).is_empty());
    let outputs = project::month_dir(&copied.root, &month)?.join(project::OUTPUT);
    assert_eq!(fs::read_dir(outputs).map_err(engine::err)?.count(), 4);
    eprintln!("Project QA: 31 + 9 originals, unchanged rescan, 3 report versions + 1 balance export, migrated and reopened");
    // The following synthetic edit only touches the disposable project.
    let mut edit = forms
        .iter()
        .copied()
        .find(|r| r.dash.len() == 4 && r.conflict.is_empty())
        .cloned()
        .ok_or("未找到未冲突的横杠样本")?;
    edit.amounts = vec![
        String::new(),
        "0".into(),
        "9007199254740993.01".into(),
        "-0.01".into(),
    ];
    edit.blanks = vec![true, false, false, false];
    let edited = store.review(&task.id, &task.updated, edit.clone(), "confirm", false)?;
    assert!(edited.rows.iter().any(|r| r.id == edit.id && r.ready()));
    verify_export(&edited)?;
    let ids: Vec<_> = refs.iter().map(|r| r.0.clone()).collect();
    // A failed batch may not partly approve other rows, clear a draft,
    // or create reversible links for anything in the request.
    let confirm =
        |ids: &[String]| crate::workspace::confirm_intraday(&p, &edited.id, &edited.updated, ids);
    assert!(confirm(&[ids[0].clone(), ids[0].clone()]).is_err());
    assert!(confirm(&[ids[0].clone(), "missing".into()]).is_err());
    let peer = checks.iter().find(|c| c.banks.contains(&ids[2])).unwrap();
    let draft = edited
        .rows
        .iter()
        .find(|r| peer.forms.contains(&r.id))
        .unwrap();
    store.write_draft(&edited.id, draft, Some(draft))?;
    assert!(confirm(&ids).is_err());
    assert!(store.read_draft(&edited.id, &draft.id)?.is_some());
    store.clear_draft(&edited.id, &draft.id)?;
    assert_eq!(
        store.load_current(&edited.id, &edited.updated)?.rows,
        edited.rows
    );
    let accepted = crate::workspace::confirm_intraday(&p, &edited.id, &edited.updated, &ids)?;
    assert!(confirm(&ids).is_err());
    let accepted_state = crate::workspace::snapshot(&store, &accepted.id, &accepted.updated)?;
    assert_eq!(
        accepted_state
            .checks
            .iter()
            .filter(|c| c.passed() && c.banks.iter().any(|k| ids.contains(k)))
            .count(),
        3
    );
    assert_eq!(accepted_state.export.bank, snapshot.export.bank + 3);
    assert!(accepted
        .rows
        .iter()
        .zip(&edited.rows)
        .all(|(a, b)| ids.contains(&a.id) || a == b));
    verify_export(&accepted)?;
    let mut reverted = accepted;
    for pair in intraday_links(&reverted, &ids) {
        reverted = crate::monthly::apply(&store, &reverted.id, &reverted.updated, "manual", pair)?;
    }
    assert_eq!(reverted.rows, edited.rows);
    eprintln!(
        "Ecobank QA: 3 balances reconciled, export verified, undo restored every original row"
    );
    for doc in &originals {
        // Re-read and verify source hashes after the entire workflow.
        engine::bytes(doc)?;
    }
    eprintln!(
        "{} documents, {} pages/sheets, {scanned} OCR, {} records, {} eligible, {} in conflict",
        task.docs.len(),
        pages.iter().sum::<usize>(),
        task.rows.len(),
        task.rows.iter().filter(|r| r.ready()).count(),
        task.rows.iter().filter(|r| !r.conflict.is_empty()).count()
    );
    Ok(())
}

fn intraday_links(task: &Task, ids: &[String]) -> Vec<serde_json::Value> {
    task.manual_links
        .iter()
        .filter(|l| ids.contains(&l.bank_id))
        .map(|l| serde_json::json!({"action":"undo","bank_id":l.bank_id,"form_id":l.form_id}))
        .collect()
}

/// Read two periods into a disposable project. Only the isolated copy gets
/// cache upgrades, manual decisions, withdrawals and exports.
#[test]
#[ignore = "Requires the pre-upgrade October/November Ghana test project"]
fn october_combined_round_trip() -> Result<(), String> {
    use crate::{combined, matching, monthly, storage, workspace};
    use rusqlite::OpenFlags;
    let Some(root) = std::env::var_os("BANKDESK_OCT_ROOT") else {
        return Ok(());
    };
    let root = PathBuf::from(root);
    let uri = std::env::var("BANKDESK_OCT_URI").map_err(engine::err)?;
    assert!(uri.starts_with("file:") && uri.ends_with("?mode=ro&immutable=1"));
    let src = storage::Store(
        rusqlite::Connection::open_with_flags(
            uri,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
        )
        .map_err(engine::err)?,
    );
    let temp = Scratch::create()?;
    let p = project::create(&temp.0, "隔离验证")?;
    let s = p.db()?;
    let mut oct = src.load("2026-10")?;
    let mut nov = src.load("2026-11")?;
    let old = oct.clone();
    let november = nov.clone();
    for t in [&mut oct, &mut nov] {
        intake::month(&p, &t.month)?;
        for doc in t
            .docs
            .iter()
            .filter(|d| d.selected && d.company.contains("加纳"))
        {
            let source = project::resolve(&root, &doc.path)?;
            let dest = project::resolve(&p.root, &doc.path)?;
            fs::create_dir_all(dest.parent().unwrap()).map_err(engine::err)?;
            fs::copy(&source, &dest).map_err(engine::err)?;
            engine::bytes(&projects::source(&p, doc)?)?;
            if let Some(pg) = src.cached_pages(doc)? {
                s.0.execute(
                    "INSERT OR REPLACE INTO cache VALUES(?,?)",
                    rusqlite::params![
                        format!("0.9.1-{}-{}", doc.kind, doc.hash),
                        storage::encode(pg)?
                    ],
                )
                .map_err(engine::err)?;
            }
        }
        s.save(t)?;
    }
    let cfg: String = src
        .0
        .query_row("SELECT data FROM config WHERE id=2", [], |r| r.get(0))
        .map_err(engine::err)?;
    s.0.execute("INSERT OR REPLACE INTO config VALUES(2,?)", [&cfg])
        .map_err(engine::err)?;
    let candidate = oct
        .rows
        .iter()
        .find(|r| r.state == "pending" && r.bank == "ECOBANK" && r.currency == "USD")
        .unwrap()
        .clone();
    s.write_draft(&oct.id, &candidate, Some(&candidate))?;
    combined::upgrade(&p, &mut oct)?;
    assert!(s.read_draft(&oct.id, &candidate.id)?.is_some());
    assert!(oct
        .rows
        .iter()
        .find(|r| r.id == candidate.id)
        .unwrap()
        .date
        .is_empty());
    s.clear_draft(&oct.id, &candidate.id)?;
    combined::upgrade(&p, &mut oct)?;
    let updated = oct.updated.clone();
    combined::upgrade(&p, &mut oct)?;
    assert_eq!(updated, oct.updated);
    let branch: Vec<_> = oct
        .rows
        .iter()
        .filter(|r| r.bank == "ECOBANK" && oct.docs[r.source].kind == "bank")
        .collect();
    assert_eq!(branch.len(), 3);
    assert_eq!(
        branch
            .iter()
            .filter(|r| r.ready() && r.date == "2026-10-31")
            .count(),
        2
    );
    let b = branch
        .iter()
        .find(|r| r.layout == crate::bank::ECOBANK_OPENING)
        .unwrap();
    assert!(b.amounts == [""] && !b.ready() && b.candidates.len() == 1);
    let view = workspace::snapshot(&s, &oct.id, &updated)?;
    let choices = &view.combined.groups;
    assert_eq!(choices.len(), 1);
    let g = &choices[0];
    assert!(
        !g.confirmed
            && g.warning.is_empty()
            && g.bank_ids.contains(&b.id)
            && g.bank_ids.contains(&candidate.id),
        "expected two uniquely mapped USD sources"
    );
    assert_eq!(g.bank_ids.len(), 2);
    let note = oct.rows.iter().find(|r| r.id == g.form_id).unwrap();
    assert!(note.allocation.is_some());
    assert_eq!(
        old.rows
            .iter()
            .zip(&oct.rows)
            .filter(|(x, y)| x != y)
            .count(),
        4
    );
    assert!(view
        .checks
        .iter()
        .any(|c| c.forms.contains(&note.id) && !c.passed()));
    let mut action = serde_json::json!({"action":"link","form_id":g.form_id,"bank_ids":g.bank_ids,"note":g.note,"verified":true});
    assert!(monthly::apply(&s, &oct.id, &updated, "combined", action.clone()).is_err());
    action["opening_verified"] = true.into();
    combined::verify_sources(&p, &oct, &action)?;
    let combined = monthly::apply(&s, &oct.id, &updated, "combined", action)?;
    let completed = workspace::snapshot(&s, &oct.id, &combined.updated)?;
    let result = completed
        .checks
        .iter()
        .find(|c| c.forms.contains(&note.id))
        .unwrap();
    assert!(
        result.passed()
            && result.banks.len() == 2
            && result.forms.len() == 1
            && result.initial_diff == "0"
    );
    assert_eq!(
        matching::amount(&result.statement),
        matching::amount(&note.amounts[1])
    );
    assert_eq!(result.combined_accounts.len(), 2);
    let mut report =
        Xlsx::new(Cursor::new(crate::report::workbook(&completed.checks)?)).map_err(engine::err)?;
    let range = report.worksheet_range("对账结果").map_err(engine::err)?;
    assert_eq!(
        range
            .rows()
            .filter(|row| result
                .combined_accounts
                .iter()
                .all(|account| row[2].to_string().contains(account)))
            .count(),
        1
    );
    verify_export(&combined)?;
    let unchanged = s.load(&nov.id)?;
    assert_eq!(unchanged.rows, november.rows);
    assert_eq!(
        storage::encode(&unchanged.manual_links)?,
        storage::encode(&november.manual_links)?
    );
    assert_eq!(
        cfg,
        s.0.query_row("SELECT data FROM config WHERE id=2", [], |r| r
            .get::<_, String>(0))
            .map_err(engine::err)?
    );
    let cleared = monthly::apply(
        &s,
        &oct.id,
        &combined.updated,
        "combined",
        serde_json::json!({"action":"undo","form_id":note.id}),
    )?;
    assert_eq!(cleared.rows, oct.rows);
    // Run the importer again from original page text, with the later month's
    // identity rules present. Exercise both bank-first and form-first intake.
    for reverse in [false, true] {
        let mut fresh = Task {
            month: oct.month.clone(),
            id: "fresh-copy".into(),
            ..Default::default()
        };
        let mut docs: Vec<_> = oct
            .docs
            .iter()
            .filter(|d| d.selected && d.company.contains("加纳"))
            .cloned()
            .collect();
        docs.sort_by_key(|d| (d.kind == "form") != reverse);
        for mut doc in docs {
            let i = fresh.docs.len();
            let pg = s.cached_pages(&doc)?.ok_or("缺少样本页文本")?;
            fresh
                .rows
                .extend(engine::rows(&mut doc, i, &fresh.month, Ok(pg), &s.rules()?));
            fresh.docs.push(doc);
            s.fold_duplicates(&mut fresh, Some(i))?;
            crate::memory::on_import(&s, &mut fresh, i)?;
        }
        fresh.conflicts();
        let new_view = workspace::project(&fresh);
        let proposal = new_view
            .combined
            .groups
            .iter()
            .find(|g| g.bank_ids.len() == 2 && g.warning.is_empty())
            .expect("两种导入顺序均应生成双账户建议");
        assert!(!proposal.confirmed);
        assert!(proposal
            .bank_ids
            .iter()
            .all(|id| !new_view.manual.banks.contains(id)));
    }
    eprintln!("October QA: upgraded 4 source records. 2 month ends, 1 opening candidate, 1 note. Two-account confirmation, report, balance export and reversal verified. November and identity memory unchanged.");
    Ok(())
}

fn verify_export(task: &Task) -> Result<(), String> {
    let bytes = export::workbook(task)?;
    let mut xlsx = Xlsx::new(Cursor::new(bytes)).map_err(engine::err)?;
    assert_eq!(xlsx.sheet_names(), ["银行对账单", "银行余额调节表"]);
    for (kind, sheet) in [("bank", "银行对账单"), ("form", "银行余额调节表")] {
        let mut rows: Vec<_> = task
            .rows
            .iter()
            .filter(|r| r.ready() && task.docs[r.source].kind == kind)
            .collect();
        assert!(!rows.is_empty());
        rows.sort_by_key(|r| {
            (
                &task.docs[r.source].company,
                &r.bank,
                &r.account,
                &r.currency,
            )
        });
        let range = xlsx.worksheet_range(sheet).map_err(engine::err)?;
        assert!(xlsx
            .worksheet_formula(sheet)
            .map_err(engine::err)?
            .is_empty());
        if kind == "bank" {
            assert_eq!(range.get_size(), (rows.len() + 1, 4));
            verify_block(&range, &rows, 0, 0);
        } else {
            assert_eq!(range.get_size(), (4 * rows.len() + 11, 4));
            for (i, title) in [
                "企业账面余额",
                "银行对账单余额",
                "企业调节后余额",
                "银行调节后余额",
            ]
            .into_iter()
            .enumerate()
            {
                let start = i * (rows.len() + 3);
                assert!(matches!(&range[(start,0)],Data::String(v) if v.ends_with(title)));
                verify_block(&range, &rows, start + 1, i);
            }
        }
    }
    Ok(())
}

fn verify_block(range: &Range<Data>, rows: &[&Record], top: usize, field: usize) {
    for (column, expected) in ["账号", "币种", "日期", "期末余额"].into_iter().enumerate()
    {
        assert!(range[(top, column)] == expected);
    }
    for (i, r) in rows.iter().enumerate() {
        let y = top + i + 1;
        assert!(matches!(&range[(y,0)], Data::String(v) if v == &r.account));
        assert!(matches!(&range[(y,1)], Data::String(v) if v == &r.currency));
        let Data::DateTime(date) = &range[(y, 2)] else {
            panic!("日期必须存为 Excel 日期")
        };
        let (year, month, day, ..) = date.to_ymd_hms_milli();
        assert!(format!("{year:04}-{month:02}-{day:02}") == r.date);
        let value = &r.amounts[field];
        match &range[(y, 3)] {
            Data::Empty => assert!(value.is_empty() && r.blanks[field]),
            Data::String(s) => assert!(export::needs_text(value) && s == value),
            Data::Float(v) => assert!(Decimal::from_str_exact(&v.to_string())
                .is_ok_and(|actual| Decimal::from_str_exact(value)
                    .is_ok_and(|expected| actual == expected))),
            Data::Int(v) => {
                assert!(Decimal::from_str_exact(value)
                    .is_ok_and(|expected| expected == Decimal::from(*v)))
            }
            _ => panic!("余额列存在错误单元格"),
        }
    }
}
