use super::*;
use crate::{intake, scope};
use rust_xlsxwriter::Workbook;
use serde_json::json;
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let name = format!(
            "bankdesk-session-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        );
        let path = std::env::temp_dir().join(name);
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if self.0.parent() == Some(std::env::temp_dir().as_path())
            && self
                .0
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("bankdesk-session-")
            && project::relative(&std::env::temp_dir(), &self.0).is_ok()
        {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
}
#[test]
fn project_switch_requires_idle_session_and_isolates_rules_and_previews() -> Res<()> {
    let tmp = Fixture::new();
    let sessions = Projects::default();
    assert!(sessions.info()?.is_none());
    let a = sessions.change(None, || project::create(&tmp.0, "一"))?;
    let lease = sessions.current(&a.session)?;
    let mut rules = crate::Rules::default();
    rules.accounts.insert("alias".into(), "test".into());
    lease.db()?.set_rules(&rules)?;
    lease.staging()?.files = Some(Staged {
        id: "2026-11".into(),
        version: "1".into(),
        value: vec![],
    });
    assert!(sessions.close(&a.session).is_err());
    assert!(sessions.exclusive(&a.session, |_| Ok(())).is_err());
    assert!(sessions
        .change(Some(&a.session), || panic!("window still busy"))
        .is_err());
    drop(lease);
    assert!(sessions
        .change(Some(&a.session), || project::open(&tmp.0.join("missing")))
        .is_err());
    assert_eq!(sessions.info()?.unwrap().name, "一");
    let b = sessions.change(Some(&a.session), || project::create(&tmp.0, "二"))?;
    assert!(sessions.current(&a.session).is_err());
    assert!(sessions
        .current(&b.session)?
        .db()?
        .rules()?
        .accounts
        .is_empty());
    assert!(sessions.current(&b.session)?.staging()?.files.is_none());
    sessions.close(&b.session)?;
    let c = sessions.change(None, || project::open(Path::new(&a.root)))?;
    assert_ne!(c.session, a.session);
    assert_eq!(
        sessions.current(&c.session)?.db()?.rules()?.accounts["alias"],
        "test"
    );
    let file = tmp.0.join("recent.json");
    for path in [&a.root, &b.root, &c.root] {
        remember(&file, path)?;
    }
    assert_eq!(recent(&file), vec![a.root, b.root]);
    Ok(())
}

#[test]
fn register_preview_is_bound_to_the_month_and_exact_file_before_archival() -> Res<()> {
    let tmp = Fixture::new();
    let state = Projects::default();
    let a = state.change(None, || project::create(&tmp.0, "台账测试"))?;
    let p = state.current(&a.session)?;
    let task = intake::month(&p, "2026-11")?;
    let mut book = Workbook::new();
    let sheet = book.add_worksheet();
    for (n, row) in [
        ["公司", "银行", "账号", "币种"],
        ["示例", "BANK", "00123", "USD"],
    ]
    .iter()
    .enumerate()
    {
        for (i, s) in row.iter().enumerate() {
            sheet.write_string(n as u32, i as u16, *s).unwrap();
        }
    }
    let data = book.save_to_buffer().unwrap();
    let hash = blake3::hash(&data).to_hex().to_string();
    let source = tmp.0.join("外部台账.xlsx");
    fs::write(&source, &data).unwrap();
    p.staging()?.register = Some(Staged {
        id: task.id.clone(),
        version: task.updated.clone(),
        value: (source.clone(), hash),
    });
    let accounts = serde_json::to_value(scope::read_register(&data)?).unwrap();
    assert!(accept_register(&p, &task.id, &task.updated, &json!([])).is_err());
    assert!(accept_register(&p, "2026-12", &task.updated, &accounts).is_err());
    fs::write(&source, b"changed").unwrap();
    assert!(accept_register(&p, &task.id, &task.updated, &accounts).is_err());
    let dir = project::month_dir(&p.root, &task.month)?.join(project::REGISTER);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    fs::write(&source, &data).unwrap();
    let result = accept_register(&p, &task.id, &task.updated, &accounts)?;
    assert_eq!(result.scope.accounts[0].account, "00123");
    assert_eq!(fs::read(dir.join("外部台账.xlsx")).unwrap(), data);
    assert!(p.staging()?.register.is_none());
    let log: String = p
        .db()?
        .0
        .query_row(
            "SELECT payload FROM logs WHERE action='导入账户台账'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(log.contains("03_账户台账/外部台账.xlsx"));
    assert!(!log.contains(&tmp.0.to_string_lossy().to_string()));
    Ok(())
}
