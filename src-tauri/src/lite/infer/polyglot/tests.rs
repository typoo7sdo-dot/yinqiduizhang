use super::*;

pub(in crate::lite) const DEMOS: [(&str, &str); 6] = [
    ("pt", PT),
    ("pl", PL),
    ("ru", RU),
    ("ar", AR),
    ("th", TH),
    ("vi", VI),
];

#[test]
fn localized_account_labels_support_calamine_numeric_guards() {
    for s in [
        "NÚMERODACONTA",
        "Nr rachunku",
        "НОМЕРСЧЕТА",
        "رقم الحساب:",
        "เลขบัญชี",
        "SỐTÀIKHOẢN：",
        "IBAN",
    ] {
        assert!(account_label(s), "{s}");
    }
    assert!(!account_label("Saldo final"));
    assert!(!account_label("BANCO"));
}

#[test]
fn ocr_keys_without_accent_or_space_and_bidi_controls() {
    let r = one(&AR
        .replace(": ", "")
        .replace("اسم البنك", "اسم البنك: ")
        .replace("اسم العميل", "اسم العميل: ")
        .replace("العملة", "العملة: "));
    assert_eq!(r.account, "00012345");
    assert_eq!(r.balance, "1090.50");
    let text =
        "Sao ke Tai khoan\nSô tài khoán: 0000123456\nSô du dâu k: 1.000,00\nSô du cuôi k: 990,00";
    let row = one(text);
    assert_eq!(row.language, "vi");
    assert_eq!((&*row.account, &*row.balance), ("0000123456", "990.00"));
    assert!(!row.issues.is_empty());
    assert_eq!(one(&TH.replace(": ", " ")).account, "000-12-345");
}

#[test]
fn transaction_details_cannot_assign_the_issuer_or_holder() {
    let head = "Extrato bancário\nConta: 00001234\nMoeda: EUR\nPeríodo: 01/11/2026 a 30/11/2026";
    let raw=format!("{head}\n15/11/2026    Banco: Outra Instituição    Titular: Outro Teste    Saldo final: 999,00\nSaldo final: 0,00");
    let r = one(&raw);
    assert!(r.bank.is_empty() && r.company.is_empty());
    assert_eq!(r.balance, "0.00");
    assert!(!likely("Contact customer service. Saldo final de venta"));
}

#[test]
fn header_only_and_cross_page_conflict_remain_reviewable() {
    assert!(!one("Wyciąg bankowy").issues.is_empty());
    let rows = parse(
        &[
            PT.into(),
            "Número da conta: 00000044\nSaldo final: 29,00".into(),
        ],
        false,
    )
    .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].page, rows[0].end_page), (1, 2));
    assert!(rows[0].account.is_empty() && rows[0].balance.is_empty());
    assert_eq!(rows[0].candidates.len(), 2);
}

const PT:&str="Extrato bancário\nBanco: Banco Exemplo\nTitular: Empresa Fictícia Lda\nNº da conta: 00012345\nMoeda: BRL\nPeríodo: 01/11/2026 a 30/11/2026\nSaldo inicial: R$ 1.000,00\nTotal de créditos: 140,25\nTotal de débitos: 1.000,00\nSaldo final: 140,25\nSaldo disponível: 500,00";
const PL:&str="Wyciąg bankowy\nNazwa banku: Bank Przykład\nWłaściciel rachunku: Spółka Testowa\nNumer rachunku: 00 0000 0000 0000 0000 0000 0001\nWaluta rachunku: PLN\nOkres wyciągu: od 01.11.2026 do 30.11.2026\nSaldo początkowe: 1 100,00 PLN\nSuma uznań: 0,00\nSuma obciążeń: 1 150,70\nSaldo końcowe: −50,70 zł";
const RU:&str="Выписка по счёту\nНаименование банка: Банк Пример\nВладелец счёта: ООО Тест\nНомер счёта: 00000000000000000001\nВалюта счёта: RUB\nЗа период с 01.11.2026 по 30.11.2026\nВходящий остаток: 10\u{00a0}000,00 руб.\nОбороты по кредиту: 0,00\nОбороты по дебету: 10 000,00\nИсходящий остаток: 0,00";
const AR:&str="كشف حساب بنكي\nاسم البنك: بنك تجريبي\nاسم العميل: شركة تجريبية\nرقم الحساب: \u{200f}٠٠٠١٢٣٤٥\nالعملة: SAR\nالفترة: ٠١/١١/٢٠٢٦ إلى ٣٠/١١/٢٠٢٦\nالرصيد الافتتاحي: ١٬٠٠٠٫٠٠\nإجمالي الإيداعات: ١٠٠٫٥٠\nإجمالي السحوبات: ١٠٫٠٠\nالرصيد الختامي: ١٬٠٩٠٫٥٠\nالرصيد المتاح: ٩٩٩٠";
const TH:&str="รายการเดินบัญชี\nชื่อธนาคาร: ธนาคารตัวอย่าง\nชื่อบัญชี: บริษัท ตัวอย่าง\nเลขที่บัญชี: ๐๐๐-๑๒-๓๔๕\nสกุลเงิน: THB\nตั้งแต่วันที่ 01/11/2569 ถึงวันที่ 30/11/2569\nยอดยกมา: ๑,๐๐๐.๐๐\nรวมเงินฝาก: ๐.๐๐\nรวมเงินถอน: ๑๐.๐๐\nยอดยกไป: ๙๙๐.๐๐";
const VI:&str="BẢNG SAO KÊ TÀI KHOẢN\nNgân hàng: Ngân hàng Ví dụ\nTên chủ tài khoản: Công ty Mẫu\nSố tài khoản: 0000123456\nLoại tiền: VND\nTừ ngày: 01/11/2026 đến ngày 30/11/2026\nSố dư đầu kỳ: 1.000.000\nTổng phát sinh có: 100.000\nTổng phát sinh nợ: 600.000\nSố dư cuối kỳ: 500.000 VND";

fn one(s: &str) -> Row {
    let rows = parse(&[s.to_owned()], false).expect("no route");
    assert_eq!(rows.len(), 1);
    rows[0].clone()
}

#[test]
fn six_local_summaries_reconcile_to_the_original_precision() {
    for (lang, s, account, ccy, balance) in [
        ("pt", PT, "00012345", "BRL", "140.25"),
        ("pl", PL, "00000000000000000000000001", "PLN", "-50.70"),
        ("ru", RU, "00000000000000000001", "RUB", "0.00"),
        ("ar", AR, "00012345", "SAR", "1090.50"),
        ("th", TH, "000-12-345", "THB", "990.00"),
        ("vi", VI, "0000123456", "VND", "500000"),
    ] {
        assert_eq!(detect(s), lang);
        assert!(likely(s));
        let r = one(s);
        assert!(r.issues.is_empty(), "{lang}: {r:?}");
        assert!(!r.company.is_empty() && !r.bank.is_empty());
        assert_eq!(
            (&*r.account, &*r.currency, &*r.balance, &*r.date),
            (account, ccy, balance, "2026-11-30"),
            "{lang}: {r:?}"
        );
    }
}

#[test]
fn existing_profiles_have_labels_but_keep_their_original_routes() {
    for (lang, s) in [
        (
            "en",
            "ACCOUNT STATEMENT\nAccount number: 000012\nClosing balance: 3.00",
        ),
        ("zh", "银行对账单\n账号: 123456\n期末余额: 10.00"),
        (
            "fr",
            "Relevé de compte\nDevise du compte: EUR\nSolde de clôture: 100,00",
        ),
        ("de", "Kontoauszug\nAnfangssaldo 10,00\nSchlusssaldo 5,00"),
        (
            "it",
            "Estratto conto\nConto corrente: 000000001\nSaldo finale: 5,00",
        ),
        (
            "es",
            "Extracto de cuenta\nNúmero de cuenta: 0000001\nSaldo final: 10,00",
        ),
        ("tr", "Hesap Özeti\nHesap No: 000001\nBakiye 0,00"),
        (
            "sr",
            "IZVOD DEVIZNOG RAČUNA\nRAČUN: 000-000000000000001\nNovo stanje: 1,00",
        ),
    ] {
        assert_eq!(detect(s), lang, "{s}");
        assert!(likely(s));
        assert!(parse(&[s.into()], false).is_none());
    }
    for s in [
        "Payment to Banco Exemplo Portugal",
        "Код товара № 123456",
        "الاجتماع الساعة 10:45",
        "Tax receipts for an account",
    ] {
        assert!(!likely(s));
        assert!(parse(&[s.into()], false).is_none())
    }
}

#[test]
fn withdrawals_must_balance_and_available_funds_cannot_fill_a_missing_close() {
    let bad = one(&PT.replace("Saldo final: 140,25", "Saldo final: 140,26"));
    assert!(bad.balance.is_empty() && !bad.issues.is_empty());
    assert_eq!(bad.candidates, ["140.26"]);
    let missing = one(&PT.replace("Saldo final: 140,25", ""));
    assert!(missing.balance.is_empty() && missing.candidates.is_empty());
    let partial = one(&PT.replace("Total de débitos: 1.000,00", ""));
    assert_eq!(partial.balance, "140.25");
    assert!(!partial.issues.is_empty());
}

#[test]
fn no_cross_account_or_currency_mixing() {
    for s in [
        format!("{PT}\nNúmero da conta: 00099999"),
        PT.replace("Saldo final: 140,25", "Saldo final: 140,25 EUR"),
        format!("{PT}\nSaldo final: -20,55"),
    ] {
        let r = one(&s);
        assert!(!r.issues.is_empty() && r.balance.is_empty(), "{r:?}")
    }
    let masked = one(&RU.replace("00000000000000000001", "****6789"));
    assert!(masked.account.is_empty());
}

#[test]
fn spreadsheet_table_preserves_separate_accounts() {
    let text="Wyciąg z rachunku\nNazwa banku\tBank Przykład\nNumer rachunku\tData końcowa\tWaluta\tSaldo początkowe\tSuma obciążeń\tSuma uznań\tSaldo końcowe\n00112233\t2026-11-30\tPLN\t10\t20\t10\t0\n00112234\t2026-11-30\tPLN\t5\t2\t0\t3";
    let rows = parse(&[text.to_owned()], true).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!((&*rows[0].account, &*rows[0].balance), ("00112233", "0"));
    assert_eq!((&*rows[1].account, &*rows[1].balance), ("00112234", "3"));
    assert!(rows.iter().all(|r| r.issues.is_empty()), "{rows:?}");
}

#[test]
fn table_evidence_includes_earlier_pdf_header_pages() {
    let header = "Wyciąg bankowy\nNazwa banku: Bank Przykład\nWaluta: PLN\nNumer rachunku    Data końcowa    Saldo początkowe    Suma obciążeń    Suma uznań    Saldo końcowe";
    let values = "00112233    2026-11-30    10    20    10    0";
    let rows = parse(&[header.into(), values.into()], false).unwrap();
    assert_eq!((rows[0].page, rows[0].end_page), (1, 2));
    assert_eq!(rows[0].balance, "0");
    assert!(rows[0].issues.is_empty(), "{rows:?}");
}

#[test]
fn table_rows_cannot_borrow_individual_account_evidence() {
    let text = "Wyciąg bankowy\nNazwa banku\tBank Przykład\nWłaściciel rachunku\tDemo SA\nWaluta\tPLN\nNumer rachunku\t00999999\nSaldo początkowe\t10\nSuma obciążeń\t20\nSuma uznań\t10\nSaldo końcowe\t0\nNumer rachunku\tData końcowa\tNazwa banku\tSaldo końcowe\n00112233\t2026-11-30\tBank Drugi\t0\n00112234\t2026-11-30\tBank Przykład\t3\n00112235\t2026-11-30\t\t5";
    let rows = parse(&[text.into()], true).unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].bank, "Bank Drugi");
    assert!(rows[0].issues.iter().any(|s| s.contains("开户行")));
    assert_eq!((&*rows[1].account, &*rows[1].balance), ("00112234", "3"));
    assert!(rows[2].bank.is_empty());
    for r in &rows {
        assert_eq!((r.page, r.end_page), (1, 1));
        assert_eq!((&*r.company, &*r.currency), ("Demo SA", "PLN"));
        assert!(
            r.opening.is_empty() && r.issues.iter().any(|s| s.contains("收支")),
            "{r:?}"
        );
    }
}

#[test]
fn spreadsheet_cell_pairs_and_named_months() {
    for (lang, ymd) in [
        ("ru", "30 ноября 2026 г."),
        ("pt", "30 de novembro de 2026"),
        ("th", "30 พฤศจิกายน 2569"),
        ("pl", "30 listopada 2026"),
        ("ar", "30 نوفمبر 2026"),
        ("vi", "ngày 30 tháng 11 năm 2026"),
    ] {
        assert_eq!(
            scalar::dates(ymd, lang).unwrap()[0].to_string(),
            "2026-11-30"
        );
    }
    let rows = parse(&[PT.replace(": ", "\t")], true).unwrap();
    assert_eq!(rows[0].balance, "140.25");
    assert!(rows[0].issues.is_empty(), "{rows:?}");
}

#[test]
fn ambiguous_separators_overflow_dates_and_masked_accounts_are_rejected() {
    for s in [
        "1.234",
        "1,234",
        "1,02,80",
        "-1.00DR",
        "(55.00-)",
        "N/A",
        "-",
        "9 90 00",
        "79228162514264337593543950336",
    ] {
        assert!(scalar::money(s, "USD").is_none(), "{s}")
    }
    assert_eq!(
        scalar::money("(1,045.00)", "USD").unwrap().0.to_string(),
        "-1045.00"
    );
    assert_eq!(
        scalar::money("1.245", "KWD").unwrap().0.to_string(),
        "1.245"
    );
    for s in ["31/11/2026", "30/11/26", "2026-11-30 — 2026-11-29"] {
        assert!(scalar::dates(s, "pt").is_none(), "{s}")
    }
    assert!(scalar::iban("GB82 WEST 1234 5698 7654 32").is_some());
    assert!(scalar::iban("GB82 WEST 1234 5698 7654 31").is_none());
}
