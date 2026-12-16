use super::*;
use crate::{engine, matching, monthly, withdraw, workspace, Doc, Rules};
use serde_json::json;
use std::path::Path;

const BREAKDOWN: &str = "网银账户 实际余额为：\n00 123456（100. 01美元） + 00123457（0.09美元）";
fn sample(remark: &str) -> Task {
    let mut t = Task {
        month: "2026-10".into(),
        id: "oct".into(),
        ..Default::default()
    };
    let d = Doc {
        kind: "bank".into(),
        done: true,
        selected: true,
        company: "DEMO".into(),
        count: 1,
        ..Default::default()
    };
    t.docs = vec![
        d.clone(),
        d.clone(),
        Doc {
            kind: "form".into(),
            ..d
        },
    ];
    let bank = Record {
        id: "0:0".into(),
        account: "00123456".into(),
        bank: "ECOBANK".into(),
        currency: "USD".into(),
        date: "2026-10-31".into(),
        amounts: vec!["100.01".into()],
        state: "auto".into(),
        page: 1,
        end_page: 1,
        ..Default::default()
    };
    t.rows = vec![
        bank.clone(),
        Record {
            id: "1:0".into(),
            account: "00123457".into(),
            raw_account: "00123457".into(),
            source: 1,
            state: "pending".into(),
            date: String::new(),
            amounts: vec![String::new()],
            blanks: vec![false],
            layout: bank::ECOBANK_OPENING.into(),
            report_date: "2026-11-03".into(),
            candidates: vec!["0.09".into()],
            issues: vec!["期初".into()],
            ..bank
        },
    ];
    let text=format!("银行余额调节表\n单位名称：DEMO 截止日：2026.10.31\n开户银行：ECO 币种：美元 账号：00123456\n项目 金额 项目 金额\n企业日记账余额： 100.10 银行余额： 100.10\n企业调节后余额： 100.10 银行调节后余额： 100.10\n{remark}");
    t.rows.extend(engine::rows(
        &mut t.docs[2],
        2,
        &t.month,
        Ok(engine::Pages {
            texts: vec![text],
            ..Default::default()
        }),
        &Rules::default(),
    ));
    t.conflicts();
    t
}
fn action() -> serde_json::Value {
    json!({"action":"link","form_id":"2:0","bank_ids":["1:0","0:0"],"verified":true,"opening_verified":true,"note":"逐户核实过截止日期和银行原件"})
}
fn act(s: &Store, t: &Task, op: serde_json::Value) -> Res<Task> {
    monthly::apply(s, &t.id, &t.updated, "combined", op)
}
fn save(t: &mut Task) -> Res<Store> {
    let s = Store::open(Path::new(":memory:"))?;
    s.save(t)?;
    Ok(s)
}

#[test]
fn explicit_note_suggests_then_only_confirmation_can_settle() -> Res<()> {
    let mut t = sample(BREAKDOWN);
    let s = save(&mut t)?;
    let view = workspace::snapshot(&s, &t.id, &t.updated)?;
    assert_eq!(view.combined.groups.len(), 1);
    let g = &view.combined.groups[0];
    assert!(g.warning.is_empty(), "{}", g.warning);
    assert_eq!(g.bank_ids, ["0:0", "1:0"]);
    assert!(!g.confirmed);
    assert_eq!(view.export.bank, 1);
    assert!(view.checks.iter().all(|c| !c.passed()));
    let mut op = action();
    op["opening_verified"] = json!(false);
    assert!(act(&s, &t, op).is_err());
    let merged = act(&s, &t, action())?;
    assert!(act(&s, &t, action()).is_err());
    assert!(act(&s, &merged, action()).is_err());
    let view = workspace::snapshot(&s, &merged.id, &merged.updated)?;
    assert_eq!(view.checks.len(), 1);
    let c = &view.checks[0];
    assert!(c.passed() && c.note.contains("合并对账") && c.note.contains("期初"));
    assert_eq!(c.combined_accounts, ["00123456", "00123457"]);
    assert_eq!(c.combined_balances, ["100.01", "0.09"]);
    assert_eq!(c.statement, "100.10");
    assert_eq!(c.initial_diff, "0");
    assert_eq!((view.export.bank, view.export.form), (2, 1));
    assert!(merged.manual_links.is_empty());
    let mut edit = merged.rows[0].clone();
    edit.amounts[0] = "123".into();
    assert!(s
        .review(&t.id, &merged.updated, edit, "confirm", false)
        .is_err());
    let undone = act(&s, &merged, json!({"action":"undo","form_id":"2:0"}))?;
    assert!(undone.combined.is_empty());
    assert_eq!(undone.rows, t.rows);
    Ok(())
}

#[test]
fn manual_combination_preserves_a_real_difference_and_does_not_invent_candidates() -> Res<()> {
    let mut t = sample("备注：其他账号 00123457");
    t.rows[1].amounts = vec!["0.08".into()];
    t.rows[1].state = "confirmed".into();
    t.rows[1].date = t.rows[0].date.clone();
    assert!(data(&t).groups.is_empty());
    let s = save(&mut t)?;
    let merged = act(&s, &t, action())?;
    let checks = matching::reconcile(&merged);
    assert_eq!(checks.len(), 1);
    let c = &checks[0];
    assert_eq!(c.initial_diff, "0.01");
    assert_eq!(c.statement, "100.09");
    assert!(!c.passed());
    Ok(())
}

#[test]
fn no_shared_ownership_duplicate_currency_or_stale_evidence() -> Res<()> {
    for change in 0..13 {
        let mut t = sample(BREAKDOWN);
        let mut op = action();
        match change {
            0 => t.docs[1].company = "Other".into(),
            1 => t.rows[1].currency = "GHS".into(),
            2 => t.rows[1].bank = "Different".into(),
            3 => op["bank_ids"] = json!(["0:0", "0:0"]),
            4 => t.docs[0].pending_replace = true,
            5 => t.rows[0].date = "2026-09-30".into(),
            6 => t.rows[1].report_date = "2025-11-01".into(),
            7 => t.rows[1].state = "excluded".into(),
            8 => t.rows[1].candidates.push("0.09".into()),
            9 => op["verified"] = json!(false),
            10 => t.rows[2].account = "00123111".into(),
            11 => t.rows[1].issues.push("不确定".into()),
            _ => t.rows[2].state = "draft".into(),
        }
        let s = save(&mut t)?;
        assert!(act(&s, &t, op).is_err(), "unguarded case {change}");
        assert!(s.load_current(&t.id, &t.updated)?.combined.is_empty());
    }
    let mut t = sample(BREAKDOWN);
    let s = save(&mut t)?;
    s.write_draft(&t.id, &t.rows[1], Some(&t.rows[1]))?;
    assert!(act(&s, &t, action()).is_err());
    assert!(s.read_draft(&t.id, "1:0")?.is_some());
    Ok(())
}

#[test]
fn changing_one_source_unlinks_the_whole_group_without_rewriting_others() -> Res<()> {
    let mut t = sample(BREAKDOWN);
    let s = save(&mut t)?;
    let merged = act(&s, &t, action())?;
    for index in 0..3 {
        let mut changed = merged.clone();
        assert_eq!(withdraw::impact(&changed, &[index]).0, 1);
        withdraw::apply(&s, &mut changed, &[index])?;
        assert!(changed.combined.is_empty());
        assert_eq!(changed.rows, t.rows);
    }
    Ok(())
}

#[test]
fn note_syntax_preserves_leading_zeros_and_does_not_guess_ambiguous_sets() {
    for text in [
        "00123456(USD100)+00123456(USD0.10)",
        "00123456(100.01美元)+00123457(0.09欧元)",
        "00123456(100.02)+00123457(0.08)",
        "00123456(100)+00123458(0.10)",
    ] {
        let t = sample(text);
        assert!(!data(&t).groups[0].warning.is_empty());
    }
    for text in [
        "XXX00123456(100.01)+00123457(0.09)",
        "AB00123456(100.01)+00123457(0.09)",
        "00123456(100.01)+00123457(0.09)+XX(1)",
        "00123456(1)",
        "00123456(1) 00123457(2)",
        "00123456 + 00123457",
    ] {
        assert!(data(&sample(text)).groups.is_empty());
    }
}

#[test]
fn later_standalone_form_suspends_previous_combination() -> Res<()> {
    let mut t = sample(BREAKDOWN);
    let s = save(&mut t)?;
    let mut merged = act(&s, &t, action())?;
    let mut extra = merged.rows[2].clone();
    extra.id = "2:1".into();
    extra.account = "00123457".into();
    extra.allocation = None;
    merged.rows.push(extra);
    s.save(&mut merged)?;
    let checks = matching::reconcile(&merged);
    assert!(checks.iter().all(|c| !c.passed()));
    assert_eq!(
        checks
            .iter()
            .find(|c| c.banks.len() == 2)
            .unwrap()
            .next_action,
        matching::NextAction::Conflict
    );
    let undone = act(&s, &merged, json!({"action":"undo","form_id":"2:0"}))?;
    assert!(undone.combined.is_empty());
    Ok(())
}
