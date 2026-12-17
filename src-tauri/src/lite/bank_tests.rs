use super::*;

const NUMBER: &str = "000011114444";
const DAY: &str = "2027-03-31";

fn entry(id: &str, bank: &str) -> Entry {
    Entry {
        raw: Row {
            id: id.into(),
            raw_account: NUMBER.into(),
            bank: bank.into(),
            date: DAY.into(),
            balance: "20.00".into(),
            currency: "USD".into(),
            format: "bank-demo".into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

fn review(id: &str, bank: &str) -> Action {
    Action {
        action: "review".into(),
        id: id.into(),
        bank: bank.into(),
        account: NUMBER.into(),
        currency: "USD".into(),
        balance: "21.00".into(),
        date: DAY.into(),
        ..Default::default()
    }
}

fn snapshot(book: &Book) -> Snapshot {
    let bytes = serde_json::to_vec(book).unwrap();
    serde_json::from_slice::<Book>(&bytes)
        .unwrap()
        .view(String::new(), 0)
}

#[test]
fn mandatory_bank_is_a_project_setting_and_rechecks_confirmed_rows() -> Res<()> {
    let mut book = Book::default();
    book.entries.push(entry("a", ""));
    assert_eq!(snapshot(&book).rows[0].status, "pending");
    assert!(book.apply(review("a", "")).is_err());
    book.apply(Action {
        action: "settings".into(),
        allow_missing_bank: true,
        ..Default::default()
    })?;
    assert_eq!(snapshot(&book).rows[0].status, "auto");
    book.apply(review("a", ""))?;
    assert_eq!(snapshot(&book).rows[0].status, "confirmed");
    book.apply(Action {
        action: "settings".into(),
        ..Default::default()
    })?;
    assert_eq!(snapshot(&book).rows[0].status, "pending");
    book.apply(review("a", "中国农业银行"))?;
    assert_eq!(snapshot(&book).rows[0].status, "confirmed");
    Ok(())
}

#[test]
fn renamed_display_keeps_source_rules_and_historical_review() -> Res<()> {
    let mut book = Book::default();
    book.entries.push(entry("a", "ECOBANK"));
    book.apply(Action {
        remember: true,
        account: "000033337777".into(),
        ..review("a", "本地银行简称")
    })?;
    let old = snapshot(&book);
    let account = &old.accounts[0];
    book.apply(Action {
        action: "account".into(),
        id: account.id.clone(),
        account: account.account.clone(),
        currency: account.currency.clone(),
        bank: "新简称".into(),
        ..Default::default()
    })?;
    let mut later = entry("b", "ECOBANK");
    later.raw.date = "2027-02-28".into();
    book.entries.push(later);
    let data = snapshot(&book);
    assert_eq!(data.rules.len(), 1);
    assert_eq!(data.rules[0].bank, "ECOBANK");
    assert_eq!(data.rows[0].bank, "本地银行简称");
    assert_eq!(data.rows[0].status, "confirmed");
    let r = &data.rows[1];
    assert_eq!(
        (&*r.raw_bank, &*r.bank, &*r.account, &*r.status),
        ("ECOBANK", "新简称", "000033337777", "auto")
    );
    assert_eq!((&*r.date, &*r.balance), ("2027-02-28", "20.00"));
    Ok(())
}

#[test]
fn same_number_different_banks_and_ambiguous_or_inconsistent_metadata() -> Res<()> {
    let mut book = Book {
        allow_missing_bank: true,
        ..Default::default()
    };
    book.apply(Action {
        action: "account".into(),
        id: String::new(),
        ..review("", "ECOBANK")
    })?;
    book.entries.push(entry("a", ""));
    assert_eq!(snapshot(&book).rows[0].bank, "ECOBANK");
    book.entries[0].raw.bank = "Other Bank".into();
    assert_eq!(snapshot(&book).rows[0].status, "pending");
    book.apply(Action {
        action: "account".into(),
        id: String::new(),
        ..review("", "Other Bank")
    })?;
    book.entries.push(entry("b", "ECO"));
    let data = snapshot(&book);
    assert!(data
        .rows
        .iter()
        .all(|r| r.status == "auto" && r.conflict.is_empty()));
    assert_ne!(data.rows[0].matched, data.rows[1].matched);
    book.entries.push(entry("c", "Ecobank Ghana Limited"));
    let data = snapshot(&book);
    assert!(data.rows[0].conflict.is_empty());
    assert!(data.rows[1].conflict.contains("重复记录"));
    assert!(data.rows[2].conflict.contains("重复记录"));
    book.entries = vec![entry("d", "")];
    let data = snapshot(&book);
    assert_eq!(data.rows[0].status, "pending");
    assert_eq!(data.rows[0].suggested.len(), 2);
    assert!(data.rows[0].bank.is_empty());
    Ok(())
}

#[test]
fn legacy_rule_uses_confirmed_source_even_if_the_label_is_custom() -> Res<()> {
    let mut book = Book::default();
    book.entries.push(entry("a", "ECOBANK"));
    book.apply(Action {
        remember: true,
        account: "000033337777".into(),
        ..review("a", "本地银行简称")
    })?;
    // 0.1.0 accounts did not have an origin_bank field.
    let mut data = serde_json::to_value(&book).unwrap();
    data["accounts"][0]
        .as_object_mut()
        .unwrap()
        .remove("origin_bank");
    let mut imported: Book = serde_json::from_value(data).unwrap();
    imported.entries = vec![entry("b", "ECOBANK")];
    let row = snapshot(&imported).rows.remove(0);
    assert_eq!(row.status, "auto");
    assert_eq!(row.bank, "本地银行简称");
    assert_eq!(row.account, "000033337777");
    imported.entries = vec![entry("c", "Other Bank")];
    assert!(snapshot(&imported).rows[0].matched.is_empty());
    Ok(())
}

#[test]
fn period_confirmation_is_tied_to_the_selected_month() -> Res<()> {
    let mut book = Book {
        month: "2027-02".into(),
        ..Default::default()
    };
    book.entries.push(entry("a", "Demo"));
    let data = snapshot(&book);
    assert_eq!(data.rows[0].status, "pending");
    assert!(book.apply(review("a", "Demo")).is_err());
    book.apply(Action {
        confirm_period: true,
        ..review("a", "Demo")
    })?;
    let data = snapshot(&book);
    assert_eq!(data.rows[0].status, "confirmed");
    assert_eq!(data.rows[0].confirmed_month, "2027-02");
    assert_eq!(data.rows[0].date, DAY);
    book.month = "2027-01".into();
    assert_eq!(snapshot(&book).rows[0].status, "pending");
    Ok(())
}

#[test]
fn reads_new_bank_column_and_rejects_contradictory_bank_evidence() -> Res<()> {
    use crate::{engine::Pages, Doc};
    let p = Pages {
        texts: vec![format!(
            "开户行\t银行账号\t期末余额\t截止日期\n样例银行\t{NUMBER}\t20.00\t{DAY}"
        )],
        sheets: vec!["Bank".into()],
        ..Default::default()
    };
    let v = infer::extract(&Doc::default(), &p)?;
    assert_eq!((&*v[0].raw_bank, &*v[0].bank), ("样例银行", "样例银行"));
    let statement = |header: &str| -> Res<Row> {
        let p = Pages {
            texts: vec![format!(
                "{header}\n账号：{NUMBER}\n对账日期：{DAY}\n余额：20.00"
            )],
            ..Default::default()
        };
        Ok(infer::extract(&Doc::default(), &p)?.remove(0))
    };
    let r = statement("对方开户行：ECOBANK")?;
    assert!(r.bank.is_empty());
    let r = statement("PROVISIONAL STATEMENT")?;
    assert!(r.bank.is_empty());
    let r = statement("PROVISIONAL STATEMENT\n开户行：样例银行")?;
    assert_eq!(r.bank, "样例银行");
    let r = statement("开户行：样例银行\n开户行：另一个银行")?;
    assert_eq!(r.status, "pending");
    assert!(r.issues.iter().any(|s| s.contains("开户行")));
    Ok(())
}
