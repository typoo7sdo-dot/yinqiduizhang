//! Compare only validated source groups. All arithmetic uses original
//! currencies, and missing or ambiguous items never count as zero.
use super::{Check, Decision, NextAction};
use rust_decimal::Decimal;

const LABELS: [&str; 4] = [
    "银行已收、企业未收",
    "银行已付、企业未付",
    "企业已收、银行未收",
    "企业已付、银行未付",
];

pub fn amount(s: &str) -> Option<Decimal> {
    let s = s.trim();
    if !s
        .bytes()
        .all(|c| c.is_ascii_digit() || matches!(c, b'-' | b'+' | b'.'))
    {
        return None;
    }
    Decimal::from_str_exact(s).ok()
}
fn fmt(v: Decimal) -> String {
    v.normalize().to_string()
}

pub(crate) fn exact(a: Decimal, b: Decimal, add: bool) -> Option<Decimal> {
    let c = if add {
        a.checked_add(b)
    } else {
        a.checked_sub(b)
    }?;
    // Decimal can silently rescale very large mixed-scale results.
    let scale = a.scale().max(b.scale());
    let scaled = |d: Decimal| {
        d.mantissa()
            .checked_mul(10_i128.checked_pow(scale.checked_sub(d.scale())?)?)
    };
    let expected = if add {
        scaled(a)?.checked_add(scaled(b)?)?
    } else {
        scaled(a)?.checked_sub(scaled(b)?)?
    };
    (scaled(c)? == expected).then_some(c)
}

fn adjusted(base: Decimal, plus: Decimal, minus: Decimal) -> Option<Decimal> {
    exact(exact(base, plus, true)?, minus, false)
}

impl Check {
    pub(super) fn compare(&mut self, needs_review: bool) -> Decision {
        let journal = amount(&self.journal);
        let statement = amount(&self.statement);
        let Some((journal, statement)) = journal.zip(statement) else {
            if journal.is_none() {
                self.why(if self.forms.is_empty() {
                    "未匹配到余额调节表，请补录企业日记账余额"
                } else {
                    "调节表缺少企业日记账余额"
                });
            }
            if statement.is_none() {
                self.why("银行对账单余额缺失");
            }
            return Decision::Pending(if statement.is_none() || !self.forms.is_empty() {
                NextAction::Review
            } else {
                NextAction::Journal
            });
        };
        let Some(diff) = exact(journal, statement, false) else {
            self.why("差额超出精度范围");
            return Decision::Pending(NextAction::Investigate);
        };
        self.initial_diff = fmt(diff);
        let sheet_bank = amount(&self.form_bank);
        if sheet_bank.is_some_and(|b| b != statement) {
            self.why(format!(
                "调节表所列银行余额 {} 与银行对账单 {} 不一致",
                self.form_bank, self.statement
            ));
        }
        if diff.is_zero() {
            if sheet_bank.is_some_and(|b| b != statement) {
                return Decision::Pending(NextAction::Investigate);
            }
            self.why("企业日记账与银行对账单余额一致");
            return Decision::Equal;
        }
        if self.forms.is_empty() {
            self.why(format!(
                "企业与银行相差 {}，未匹配到余额调节表，需人工确认",
                self.initial_diff
            ));
            return Decision::Pending(NextAction::Form);
        }
        self.compare_adjusted(journal, statement, sheet_bank, needs_review)
    }

    fn verified_items(&mut self, needs_review: bool) -> Option<[Decimal; 4]> {
        let mut values = [Decimal::ZERO; 4];
        let mut uncertain = vec![];
        for (i, label) in LABELS.iter().enumerate() {
            match self.adjustments.get(i).and_then(|v| amount(v)) {
                Some(n) if !n.is_sign_negative() => values[i] = n,
                _ => uncertain.push(*label),
            }
        }
        if !uncertain.is_empty() {
            self.why(format!(
                "调节项目金额未核实（{}），不能按零计算",
                uncertain.join("、")
            ));
            return None;
        }
        if needs_review {
            self.why("请对照原件确认四项调节金额");
            return None;
        }
        Some(values)
    }

    fn compare_adjusted(
        &mut self,
        journal: Decimal,
        statement: Decimal,
        sheet_bank: Option<Decimal>,
        needs_review: bool,
    ) -> Decision {
        if sheet_bank.is_none() {
            self.why("调节表缺少银行调节前余额");
        }
        let (reported_book, reported_bank) =
            (amount(&self.adjusted_book), amount(&self.adjusted_bank));
        if let Some((a, b)) = reported_book.zip(reported_bank) {
            if a != b {
                self.why(format!("表列调节后余额不一致，企业 {a}，银行 {b}"));
            }
        } else {
            self.why("调节表未完整列明双方调节后余额");
        }
        let Some(values) = self.verified_items(needs_review) else {
            return Decision::Pending(NextAction::Adjust);
        };
        if values.iter().all(Decimal::is_zero) {
            self.why(format!(
                "调节表无调节项目，原始差额 {} 未消除",
                self.initial_diff
            ));
            self.calc_book = fmt(journal);
            self.calc_bank = fmt(statement);
            self.final_diff = self.initial_diff.clone();
            return Decision::Mismatch;
        }
        let Some((ca, cb)) =
            adjusted(journal, values[0], values[1]).zip(adjusted(statement, values[2], values[3]))
        else {
            self.why("调节计算超出精度范围");
            return Decision::Pending(NextAction::Investigate);
        };
        self.calc_book = fmt(ca);
        self.calc_bank = fmt(cb);
        let Some(gap) = exact(ca, cb, false) else {
            self.why("调节后差额超出精度范围");
            return Decision::Pending(NextAction::Investigate);
        };
        self.final_diff = fmt(gap);
        let book_mismatch = reported_book.is_some_and(|v| v != ca);
        let bank_mismatch = reported_bank.is_some_and(|v| v != cb);
        if book_mismatch {
            self.why(format!(
                "企业方复算 {ca} 与表列 {} 不符",
                self.adjusted_book
            ));
        }
        if bank_mismatch {
            self.why(format!(
                "银行方按原始对账单复算 {cb} 与表列 {} 不符",
                self.adjusted_bank
            ));
        }
        if !gap.is_zero() {
            self.why(format!("调节项目未消除差额，复算后企业减银行为 {gap}"));
        }
        if !gap.is_zero()
            || book_mismatch
            || bank_mismatch
            || sheet_bank.is_some_and(|b| b != statement)
        {
            Decision::Mismatch
        } else if sheet_bank.is_none() || reported_book.is_none() || reported_bank.is_none() {
            Decision::Pending(NextAction::Review)
        } else {
            self.why("双方调节项目复算一致，与调节表列示结果相符");
            Decision::Balanced
        }
    }
}
