use super::*;

#[test]
fn missing_middle_movement_does_not_create_an_unverified_closing_amount() {
    let s="Cuenta    Titular\nSantander\nSaldo disponible   Saldo real\n12,00 EUR  12,00 EUR\nMovimientosdesdeel01-05-2026hastael31-05-2026\nFecha Concepto Importe Saldo\n30/05/2026 EXAMPLE 1,00 EUR 99,00 EUR\n27/05/2026 EXAMPLE 1,00 EUR 5,00 EUR";
    let r = one(s, false, false);
    assert_eq!(r.date, "2026-05-31");
    assert!(r.balance.is_empty() && !r.issues.is_empty());
    assert_eq!(r.candidates, ["99.00"]);
}

#[test]
fn ambiguous_order_same_day_cannot_qualify() {
    let s="Hesap Sahibi\tExample\nHesap No\t0000-00000000-0002 TL\nİşlem Tarihi\tTutar\tBakiye\n2026-01-31\t1\t4\n2026-01-31\t-1\t3";
    let r = one(s, true, false);
    assert_eq!(r.date, "2026-01-31");
    assert!(r.balance.is_empty() && !r.issues.is_empty());
    assert_eq!(r.candidates.len(), 2);
}

#[test]
fn unrelated_statements_bypass_regional_readers() {
    assert!(parse(
        &["ECOBANK\nAccount Number 11000110\nClosing Balance 0.00".to_string()],
        false,
        false
    )
    .is_none());
    assert!(parse(
        &["Account Number\tCurrency\tClosing Balance\n11000110\tXOF\t14000".into()],
        true,
        false
    )
    .is_none());
}

fn one(t: &str, x: bool, h: bool) -> Row {
    parse(&[t.to_owned()], x, h).expect("recognized").remove(0)
}

#[test]
fn html_serbian_local_signed_totals_do_not_load_active_content() {
    let doc = r#"<html><head><title>IGNORED</title></head>
        <body><img src="file:///C:/unavailable"><script>Novo stanje: 50,00</script>
        <table><tr><td>IZVOD TEKUĆEG RAČUNA</td></tr>
        <tr><td>datum štampanja: 01.04.2025.</td></tr>
        <tr><td>10:00</td><td>Primer d.o.o.</td></tr>
        <tr><td>račun: 000-000000000000001</td></tr>
        <tr><td>valuta:&nbsp;RSD</td></tr>
        <tr><td>na teret</td><td>u korist</td><td>broj izvoda: 35</td></tr>
        <tr><td>Staro stanje: =1.000,00</td><td>datum izvoda: 31.03.25</td></tr>
        <tr><td>Promet:</td><td>=1.100,00</td><td>=14,50</td></tr>
        <tr><td>Novo stanje: =-85,50</td></tr>
        <tr><td>Raspolozivo stanje: 9.999,00</td></tr>
        <tr><td>Primalac/Platilac</td><td>Other Bank</td></tr></table></body></html>"#;
    let (buf, _, _) = encoding_rs::WINDOWS_1250.encode(doc);
    let text = html_text(&buf).unwrap();
    assert!(!text.contains("IGNORED") && !text.contains("file:") && !text.contains("50,00"));
    let row = one(&text, false, true);
    assert!(row.daily && row.issues.is_empty());
    assert_eq!(row.company, "Primer d.o.o.");
    assert_eq!(row.currency, "RSD");
    assert_eq!(row.balance, "-85.50");
    assert_eq!(row.date, "2025-03-31");
    assert_eq!(row.sequence, "35");
    assert_eq!(row.opening, "1000.00");
    assert!(row.bank.is_empty());
}

#[test]
fn deviznog_requires_exact_arithmetic_and_supports_zero() {
    let s="IZVOD DEVIZNOG RAČUNA\ndatum štampanja: 04.07.25\nračun: 000-000000000000001 Example AG\nPodaci o stanju i prometu EUR na teret u korist broj izvoda: 4\ndatum izvoda: 30.06.2025\nStaro stanje: 1,00\nPromet: 1,00 0,00\nNovo stanje: 0,00";
    let r = one(s, false, true);
    assert!(r.daily && r.issues.is_empty());
    assert_eq!(r.currency, "EUR");
    assert_eq!(r.balance, "0.00");
    assert_eq!(r.company, "Example AG");
    assert_eq!(r.date, "2025-06-30");
    let bad = one(
        &s.replace("Novo stanje: 0,00", "Novo stanje: 5,00"),
        false,
        true,
    );
    assert!(bad.balance.is_empty() && !bad.issues.is_empty());
    assert_eq!(bad.candidates, ["5.00"]);
    assert!(one(&format!("{s}\n{s}"), false, true).account.is_empty());
    assert!(parse(&["Sample web page".into()], false, true).is_none());
}

#[test]
fn reverse_excel_excludes_header_amount_and_opening_date() {
    let s="Hesap Sahibi\tExample A.Ş.\nHesap No\t0000-00000000-0001 TL\nAçılış Tarihi\t2021-01-01\nBakiye\t2.50\nKullanılabilir Bakiye\t9.00\nİşlem Tarihi\tİşlem Açıklaması\tTutar\tBakiye\n2026-04-29\tOther Bank\t-1.25\t8.75\n2026-04-01\ttransfer\t10\t10.00\n\tICBC Turkey Bank A.Ş.";
    let r = one(s, true, false);
    assert_eq!(r.account, "0000-00000000-0001");
    assert_eq!(r.bank, "ICBC Turkey");
    assert_eq!(r.date, "2026-04-29");
    assert_eq!(r.balance, "8.75");
    assert_eq!(r.currency, "TRY");
    assert!(!r.issues.is_empty());
    assert!(one(&s.replace("8.75", "8.70"), true, false)
        .balance
        .is_empty())
}

#[test]
fn forward_excel_checks_ledger_and_multiple_accounts() {
    let s="HESAP SAHİBİ\tExample\tTARİH VE SAAT\t02.05.2026\nHESAP TÜRÜ\tVADESİZ TL\tTARİH ARALIĞI\t01.04.2026 - 30.04.2026\nHESAP NO\tİŞLEM TARİHİ\tTUTAR\tBAKİYE\n012345\t01.04.2026\t20\t20\n012345\t20.04.2026\t5\t25\nTicaret Unvanı: Türkiye Vakıflar Bankası T.A.O.";
    let r = one(s, true, false);
    assert_eq!(r.date, "2026-04-30");
    assert_eq!(r.balance, "25");
    assert_eq!(r.account, "012345");
    assert_eq!(r.bank, "VakıfBank");
    let bad = one(&s.replacen("012345", "012346", 1), true, false);
    assert!(bad.account.is_empty() && bad.balance.is_empty())
}

#[test]
fn pdf_spanish_uses_latest_booked_not_final_line() {
    let s="01/07/2026\nCONSULTA DE MOVIMIENTOS\nCuenta: 0000-0000-00-0000000001\nDivisa: EUR\nSelección: Desde 01/06/2026 hasta 30/06/2026.\nFECHA OPER CONCEPTO FECHA VALOR IMPORTE SALDO\n30/06/2026 SAMPLE 30/06/2026 -1,50 999,00\n01/06/2026 SAMPLE 01/06/2026 1.000,50 1.000,50\nSALDO 0,00";
    let r = one(s, false, false);
    assert_eq!(r.date, "2026-06-30");
    assert_eq!(r.balance, "999.00");
    assert_eq!(r.currency, "EUR");
    assert!(!r.issues.is_empty())
}

#[test]
fn turkish_movement_table_does_not_promote_available_or_zero() {
    let text="Tarih Aralığı: 01.06.2026 - 30.06.2026\nIBAN : TR000000000000000000000000\nCNY SABİT FAİZLİ\nTARİH VALÖR BAKİYE AÇIKLAMA\n";
    let r = one(text, false, false);
    assert!(r.account.is_empty() && r.balance.is_empty());
    assert_eq!(r.date, "2026-06-30");
    let r = one(
        &format!(
            "{text}01.06.2026 01.06.2026 001 2,00 10,00\n02.06.2026 02.06.2026 002 -1,00 9,00"
        ),
        false,
        false,
    );
    assert_eq!(r.balance, "9.00")
}
