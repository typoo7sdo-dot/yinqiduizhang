use super::*;
use crate::{engine::Pages, Doc};

const NO: &str = "000011119999";
const OTHER: &str = "000022228888";

fn entry(id: &str, number: &str) -> Entry {
    Entry {
        raw: Row {
            id: id.into(),
            account: number.into(),
            raw_account: number.into(),
            bank: "ECOBANK".into(),
            raw_bank: "ECOBANK".into(),
            currency: "USD".into(),
            date: "2026-11-30".into(),
            balance: "0.00".into(),
            format: "monthly".into(),
            pages: 1,
            ..Default::default()
        },
        ..Default::default()
    }
}
fn register(entries: Vec<Entry>) -> Book {
    let mut b = Book {
        month: "2026-11".into(),
        entries,
        ..Default::default()
    };
    b.collect_accounts(&b.entries.iter().map(|e| e.raw.id.clone()).collect());
    b
}
fn review(id: &str, account: &str) -> Action {
    Action {
        id: id.into(),
        action: "review".into(),
        account: account.into(),
        bank: "ECOBANK".into(),
        currency: "USD".into(),
        date: "2026-11-30".into(),
        balance: "10.00".into(),
        ..Default::default()
    }
}

#[test]
fn labeled_holder_preserves_case_ignores_counterparty_and_separates_same_page_blocks() -> Res<()> {
    let pages=Pages{texts:vec![format!("Ecobank\nAccount Holder: First Example Ltd\nAccount Number {NO}\nCurrency USD\nStatement End Date 30-11-2026\nClosing Balance USD 4.00\nBeneficiary Account Name: Payee Company\nTransaction Date Debit Credit\nAccount Name: Receiver")],..Default::default()};
    let rows = infer::extract(&Doc::default(), &pages)?;
    assert_eq!(rows[0].company, "First Example Ltd");
    let pages=Pages{texts:vec![format!("Intra Day Account Summary Report\nReport Date/Time: 01/01/2025\nFinancial Institution: Ecobank Ghana\nAccount : {NO} Opening Available : 1.25\nAccount Name : First Ltd Current Available : 1.25\nNo Activities Found To Display\nAccount : {OTHER} Opening Available : 0.00\nAccount Name : Second PLC Current Available : 0.00\nNo Activities Found To Display")],..Default::default()};
    let rows = infer::extract(&Doc::default(), &pages)?;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].company, "First Ltd");
    assert_eq!(rows[1].company, "Second PLC");
    let pages=Pages{texts:vec![format!("Account Balances Report\nReport Date/Time: 05/01/2025\nFinancial Institution : Ecobank Ghana\nSn Account Number Account Name Opening Available Opening Ledger Total Credits Total Debits Account Type\n1 {NO} Demo One USD 11.00 USD 10.00 USD 0 USD 0 Current Account\n2 {OTHER} Demo Two GHS 11.00 GHS 10.00 GHS 0 GHS 0 Current Account")],..Default::default()};
    let rows = infer::extract(&Doc::default(), &pages)?;
    assert_eq!(rows[0].company, "Demo One");
    assert_eq!(rows[1].company, "Demo Two");
    Ok(())
}

#[test]
fn table_owners_use_explicit_columns_never_folder_names_or_payees() -> Res<()> {
    let p=Pages{texts:vec![format!("开户行\t银行账号\t期末余额\t截止日期\t币种\t对方户名\t开户单位\n示例银行\t{NO}\t10.00\t2026-11-30\tCNY\t其他公司\t示例甲公司\n示例银行\t{OTHER}\t20.00\t2026-11-30\tCNY\t其他公司\t")],sheets:vec!["表".into()],..Default::default()};
    let entries = infer::extract(&Doc::default(), &p)?
        .into_iter()
        .enumerate()
        .map(|(i, mut raw)| {
            raw.folder_hint = "文件夹仅作参考".into();
            raw.id = i.to_string();
            Entry {
                raw,
                ..Default::default()
            }
        })
        .collect();
    let b = register(entries);
    assert_eq!(b.accounts.len(), 2);
    assert_eq!(b.accounts[0].company, "示例甲公司");
    assert!(b.accounts[1].company.is_empty());
    assert!(b.accounts.iter().all(|a| a.source == "自动识别"));
    let s = b.view(String::new(), 0);
    assert!(s
        .rows
        .iter()
        .all(|r| !r.matched.is_empty() && r.account_issue.is_empty() && r.status == "auto"));
    Ok(())
}

#[test]
fn weak_identity_is_not_confirmed_by_its_own_registration() {
    let mut missing = entry("a", NO);
    missing.raw.currency.clear();
    let mut numeric = entry("b", OTHER);
    numeric
        .raw
        .issues
        .push("第 1 页：账号单元格使用数字格式，前导零或长账号末位可能丢失".into());
    let mut masked = entry("c", "****4567");
    masked.raw.hint = "mask:0:4:hash".into();
    let mut aliases = entry("d", "000012345");
    aliases.raw.hint = "aliases:hash".into();
    let mut scan = entry("e", "000065432");
    scan.raw
        .issues
        .push("扫描件，请对照原件核实开户行、账号、余额和日期".into());
    let b = register(vec![missing, numeric, masked, aliases, scan]);
    assert!(b.accounts.is_empty());
    assert!(b
        .view(String::new(), 0)
        .rows
        .iter()
        .all(|r| r.matched.is_empty() && !r.account_issue.is_empty()));
    let mut conflict = entry("f", NO);
    conflict.raw.company = "A Limited".into();
    let mut second = entry("g", NO);
    second.raw.company = "B Limited".into();
    let b = register(vec![conflict, second]);
    assert!(b.accounts.is_empty());
    assert!(b
        .view(String::new(), 0)
        .rows
        .iter()
        .all(|r| r.account_issue == AMBIGUOUS));
}

#[test]
fn balance_uncertainty_does_not_prevent_registration_or_restore_closed_links() -> Res<()> {
    let mut original = entry("a", NO);
    original.raw.balance.clear();
    original.raw.issues.push("期末余额待确认".into());
    let mut b = register(vec![original]);
    let id = b.accounts[0].id.clone();
    assert_eq!(b.identify(&b.entries[0]).matched, id);
    b.closed_links.insert("a".into(), id.clone());
    b.apply(Action {
        action: "account".into(),
        id: id.clone(),
        closed: true,
        ..review("", NO)
    })?;
    b.entries.push(entry("b", NO));
    b.collect_accounts(&HashSet::from(["b".into()]));
    assert_eq!(b.accounts.len(), 1);
    let rows = b.clone().view(String::new(), 0).rows;
    assert_eq!(rows[0].matched, id);
    assert_eq!(rows[0].status, "pending");
    assert_eq!(rows[1].account_issue, CLOSED);
    assert!(rows[1].matched.is_empty());
    b.apply(Action {
        account_id: id.clone(),
        ..review("b", NO)
    })?;
    assert_eq!(b.identify(&b.entries[1]).matched, id);
    assert!(b.accounts[0].closed && b.rules.is_empty());
    Ok(())
}

#[test]
fn selecting_account_preserves_owner_and_only_explicit_memory_teaches_format() -> Res<()> {
    let mut b = register(vec![entry("a", NO), entry("b", OTHER)]);
    let ids: Vec<_> = b.accounts.iter().map(|a| a.id.clone()).collect();
    b.apply(Action {
        action: "company".into(),
        company: "Manual Ltd".into(),
        short_name: "甲".into(),
        ids: ids.clone(),
        ..Default::default()
    })?;
    assert!(b
        .accounts
        .iter()
        .all(|a| a.company == "Manual Ltd" && a.short_name == "甲"));
    b.entries[0].raw.company = "Conflicting Company".into();
    assert_eq!(b.identify(&b.entries[0]).account_issue, OWNER_CONFLICT);
    assert!(b
        .apply(Action {
            account_id: ids[1].clone(),
            ..review("a", NO)
        })
        .is_err());
    b.apply(Action {
        account_id: ids[0].clone(),
        ..review("a", NO)
    })?;
    assert_eq!(b.identify(&b.entries[0]).matched, ids[0]);
    assert_eq!(b.identify(&b.entries[0]).company, "Manual Ltd");
    b.apply(Action {
        action: "append".into(),
        account_id: ids[1].clone(),
        page: 1,
        ..review("a", OTHER)
    })?;
    assert_eq!(b.identify(&b.entries[2]).matched, ids[1]);
    assert!(b.rules.is_empty());
    assert_eq!(b.accounts.len(), 2);
    Ok(())
}

#[test]
fn short_account_correction_protects_other_months_and_preserves_ledger_identity() -> Res<()> {
    let mut b = register(vec![entry("a", NO)]);
    let id = b.accounts[0].id.clone();
    let mut shared = b.clone();
    shared.used_elsewhere.insert(id.clone());
    shared.apply(Action {
        remember: true,
        ..review("a", OTHER)
    })?;
    assert_eq!(shared.accounts.len(), 2);
    assert_eq!(shared.accounts[0].account, NO);
    b.apply(Action {
        remember: true,
        ..review("a", OTHER)
    })?;
    assert_eq!(b.accounts.len(), 1);
    assert_eq!(b.accounts[0].id, id);
    assert_eq!(b.accounts[0].account, OTHER);
    b.entries = vec![entry("older", NO)];
    b.collect_accounts(&HashSet::from(["older".into()]));
    assert_eq!(b.accounts.len(), 1);
    let r = b.identify(&b.entries[0]);
    assert_eq!(r.matched, id);
    assert_eq!(r.account, OTHER);
    Ok(())
}

#[test]
fn existing_ledger_reads_defaults_and_updates_never_reset_source() -> Res<()> {
    let a: Account = serde_json::from_str(
        r#"{"id":"1","account":"00001234","currency":"USD","bank":"ECOBANK","note":""}"#,
    )
    .unwrap();
    assert!(!a.closed && a.company.is_empty() && a.source == "原有账号");
    let mut b = Book {
        accounts: vec![a.clone()],
        ..Default::default()
    };
    b.apply(Action {
        action: "account".into(),
        id: a.id,
        account: a.account,
        bank: "New Display".into(),
        currency: a.currency,
        company: "Demo".into(),
        ..Default::default()
    })?;
    assert_eq!(b.accounts[0].source, "原有账号");
    assert_eq!(b.accounts[0].origin_bank, "ECOBANK");
    Ok(())
}

#[test]
fn later_owner_must_be_explicit_direct_unique_and_from_selected_rows() -> Res<()> {
    let mut b = register(vec![entry("original", NO)]);
    let id = b.accounts[0].id.clone();
    let mut next = entry("next", NO);
    next.raw.company = "Example PLC".into();
    b.entries.push(next);
    b.collect_accounts(&HashSet::from(["original".into()]));
    assert!(b.accounts[0].company.is_empty());
    let mut ambiguous = b.clone();
    let mut other = entry("other", NO);
    other.raw.company = "Different Ltd".into();
    ambiguous.entries.push(other);
    ambiguous.collect_accounts(&HashSet::from(["next".into(), "other".into()]));
    assert!(ambiguous.accounts[0].company.is_empty());
    assert_eq!(
        ambiguous.identify(&ambiguous.entries[1]).account_issue,
        AMBIGUOUS
    );
    let mut mapping = b.clone();
    mapping.entries[1].raw.raw_account = OTHER.into();
    mapping.rules.push(Rule {
        id: "rule".into(),
        account_id: id.clone(),
        format: "monthly".into(),
        bank: "ECOBANK".into(),
        currency: "USD".into(),
        raw_account: OTHER.into(),
        ..Default::default()
    });
    mapping.collect_accounts(&HashSet::from(["next".into()]));
    assert_eq!(mapping.identify(&mapping.entries[1]).matched, id);
    assert!(mapping.accounts[0].company.is_empty());
    let mut changed = b.clone();
    changed.apply(Action {
        action: "account".into(),
        id,
        short_name: "用户编辑".into(),
        ..review("", NO)
    })?;
    changed.collect_accounts(&HashSet::from(["next".into()]));
    assert!(changed.accounts[0].company.is_empty());
    b.collect_accounts(&HashSet::from(["next".into()]));
    assert_eq!(b.accounts[0].company, "Example PLC");
    assert_eq!(b.accounts.len(), 1);
    Ok(())
}
