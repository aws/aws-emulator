// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the one admission rule `ImportCertificate` holds every certificate
//! the request carries to: "the current time must be between the Not Before and Not After
//! certificate fields" (`ImportCertificate` doc).
//!
//! RULE under test: the serving instant must fall inside the validity window stated by the
//! certificate being imported AND by every certificate the `CertificateChain` body frames;
//! material outside its window is refused with `ValidationException` (HTTP 400) under the
//! fixed sentence naming the defect, nothing is stored for it, and every record already in
//! the store is left byte-identical. What the rule does NOT read is the PATH the chain
//! describes: an authority that issued the certificate nothing is admitted while its own
//! window is open, stored and handed back verbatim, and the `Issuer` the record reports
//! stays the one the imported certificate's own DER names.
//!
//! The rows span what the rule generalises over: which body states the window (the
//! certificate, a chain of one, a chain's first or last member), which side of the window
//! the serving instant falls on (past its `NotAfter`, before its `NotBefore`), how far
//! outside it that instant is (an hour, a month, a decade), the key family carrying the
//! material, and — for the chain — the other defect classes the same body is held to (not
//! PEM at all, a well-formed PEM of another type). Every window bound is an hour or more
//! from the instant the suite runs at, so no row's verdict turns on how fast the host runs.
//!
//! Every certificate here is minted by `rcgen` and `aws-lc-rs` — something other than the
//! code under test — and every call goes through the same router the emulator serves
//! production traffic on, with each admitted import read back through `DescribeCertificate`
//! and `GetCertificate`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::certificate_import::{blob, import};
use crate::certificate_lifecycle::{call, describe, list_all_arns, router, KEY_ALGORITHMS};
use crate::import_material_window_against_the_clock::{
    import_body, mint, mint_issued_by, refused, stored_arns, Key, Minted, CERTIFICATE_EXPIRED,
    CERTIFICATE_NOT_YET_VALID, CHAIN_NOT_PEM, CHAIN_OUTSIDE_WINDOW, CHAIN_WRONG_PEM, DAY, HOUR,
};

/// A window the serving instant falls well inside, whenever the suite runs.
const OPEN: (i64, i64) = (-200 * DAY, 200 * DAY);

/// What a row offers as the `CertificateChain`, when it offers one.
enum Chain<'a> {
    /// No chain member at all.
    None,
    /// The certificates of these minted authorities, concatenated in this order.
    Members(Vec<&'a Minted>),
    /// This text, verbatim — for the rows about a body that is no chain of certificates.
    Text(&'a str),
}

/// The `ImportCertificate` body for `leaf` plus the chain `chain` describes, beside the text
/// that chain was built from (what `GetCertificate` must hand back for an admitted row).
fn body_for(leaf: &Minted, chain: &Chain<'_>) -> (Value, Option<String>) {
    let text = match chain {
        Chain::None => None,
        Chain::Members(members) => Some(
            members
                .iter()
                .map(|member| member.certificate.as_str())
                .collect::<String>(),
        ),
        Chain::Text(text) => Some((*text).to_string()),
    };
    let mut body = import_body(leaf);
    if let Some(text) = text.as_deref() {
        body["CertificateChain"] = blob(text);
    }
    (body, text)
}

/// Every fact a stored record reports that a call about OTHER material may not change: the
/// projection `DescribeCertificate` serves beside the two bodies `GetCertificate` hands back.
async fn stored_record(router: &MultiServiceRouter, case: &str, arn: &str) -> Value {
    let detail = describe(router, arn).await;
    let (status, served) = call(router, "GetCertificate", &json!({ "CertificateArn": arn })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetCertificate must answer 200, got {status} {served}"
    );
    json!({
        "Status": detail["Status"].clone(),
        "Serial": detail["Serial"].clone(),
        "Issuer": detail["Issuer"].clone(),
        "NotBefore": detail["NotBefore"].clone(),
        "NotAfter": detail["NotAfter"].clone(),
        "Certificate": served["Certificate"].clone(),
        "CertificateChain": served["CertificateChain"].clone(),
    })
}

/// RULE: material outside the window it states — the certificate's own, or that of any
/// certificate the chain frames — is refused under the sentence naming the defect, stores
/// nothing, and leaves a record imported before it byte-identical.
#[tokio::test]
async fn material_outside_the_window_it_states_is_refused_and_stores_nothing() {
    let router = router();

    // The control record every row must leave alone: a leaf imported with its own real
    // authority as the chain, both inside their own windows.
    let authority = mint("ca-a.period.import.example.com", Key::EcP384, OPEN, true);
    let control = mint_issued_by(
        &authority,
        "control.period.import.example.com",
        Key::EcP256,
        OPEN,
        false,
    );
    let (control_body, control_chain) = body_for(&control, &Chain::Members(vec![&authority]));
    let control_arn = import(&router, "the control import", &control_body).await;
    let before = stored_record(&router, "the control import", &control_arn).await;

    // The material the rows carry. Each window bound is placed in seconds from the instant
    // the suite runs at, so a row keeps its relation to the clock whenever it runs.
    let expired_month = mint(
        "closed-month.period.import.example.com",
        Key::Rsa2048,
        (-400 * DAY, -30 * DAY),
        false,
    );
    let expired_hour = mint(
        "closed-hour.period.import.example.com",
        Key::EcP256,
        (-30 * DAY, -HOUR),
        false,
    );
    let expired_decade = mint(
        "closed-decade.period.import.example.com",
        Key::EcP384,
        (-4_000 * DAY, -3_650 * DAY),
        false,
    );
    let not_yet_valid = mint(
        "early.period.import.example.com",
        Key::EcP256,
        (HOUR, 200 * DAY),
        false,
    );
    let open_leaf = mint("open.period.import.example.com", Key::EcP256, OPEN, false);
    let closed_authority = mint(
        "closed-ca.period.import.example.com",
        Key::EcP384,
        (-200 * DAY, -HOUR),
        true,
    );
    let future_authority = mint(
        "future-ca.period.import.example.com",
        Key::EcP256,
        (HOUR, 200 * DAY),
        true,
    );

    // Rows differ along which body states the offending window, which side of it the serving
    // instant falls on, how far outside it, the key family, and — for the chain — the other
    // classes the same body is held to.
    let rows: Vec<(&str, &Minted, Chain<'_>, &str)> = vec![
        (
            "an RSA-2048 certificate whose window closed a month ago",
            &expired_month,
            Chain::None,
            CERTIFICATE_EXPIRED,
        ),
        (
            "a certificate whose window closed an hour ago",
            &expired_hour,
            Chain::None,
            CERTIFICATE_EXPIRED,
        ),
        (
            "a certificate whose window closed a decade ago",
            &expired_decade,
            Chain::None,
            CERTIFICATE_EXPIRED,
        ),
        (
            "a certificate whose window closed, offered with an open chain",
            &expired_hour,
            Chain::Members(vec![&authority]),
            CERTIFICATE_EXPIRED,
        ),
        (
            "a certificate whose window has not opened",
            &not_yet_valid,
            Chain::None,
            CERTIFICATE_NOT_YET_VALID,
        ),
        (
            "a chain of one whose window closed",
            &open_leaf,
            Chain::Members(vec![&closed_authority]),
            CHAIN_OUTSIDE_WINDOW,
        ),
        (
            "a chain of one whose window has not opened",
            &open_leaf,
            Chain::Members(vec![&future_authority]),
            CHAIN_OUTSIDE_WINDOW,
        ),
        (
            "a chain whose FIRST member's window closed",
            &open_leaf,
            Chain::Members(vec![&closed_authority, &authority]),
            CHAIN_OUTSIDE_WINDOW,
        ),
        (
            "a chain whose LAST member's window closed",
            &open_leaf,
            Chain::Members(vec![&authority, &closed_authority]),
            CHAIN_OUTSIDE_WINDOW,
        ),
        (
            "a chain that is not PEM at all",
            &open_leaf,
            Chain::Text("-----BEGIN CERTIFICATE-----\nnot-base64!!!\n-----END CERTIFICATE-----\n"),
            CHAIN_NOT_PEM,
        ),
        (
            "a private key where the chain belongs",
            &open_leaf,
            Chain::Text(open_leaf.private_key.as_str()),
            CHAIN_WRONG_PEM,
        ),
    ];

    for (case, leaf, chain, message) in &rows {
        let (body, _) = body_for(leaf, chain);
        refused(&router, case, &body, message).await;

        // Nothing of the refused material reached the store: the inventory holds the control
        // alone, under every key type the model declares and under the status a client would
        // look for expired material in.
        let stored = stored_arns(&router).await;
        assert_eq!(
            stored,
            vec![control_arn.clone()],
            "case {case:?}: a refused import stores nothing, got {stored:?}"
        );
        let expired = list_all_arns(
            &router,
            &json!({
                "Includes": { "keyTypes": KEY_ALGORITHMS },
                "CertificateStatuses": ["EXPIRED"],
            }),
        )
        .await;
        assert!(
            expired.is_empty(),
            "case {case:?}: a refused import is reported in no status, got {expired:?}"
        );

        // And the control is untouched: every fact it reported before, and both its bodies.
        let after = stored_record(&router, case, &control_arn).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refusal leaves the stored record as it was, expected {before:?}, \
             got {after:?}"
        );
    }

    // The control's own chain is still the body it was imported with.
    assert_eq!(
        before["CertificateChain"].as_str(),
        control_chain.as_deref(),
        "case {:?}: expected the control's own chain back, got {before:?}",
        "the control after every refusal"
    );
}

/// RULE, on the side it does NOT read: the PATH the chain describes bounds nothing, so a
/// certificate offered with an authority that issued it nothing is admitted while every
/// window in the material is open — stored `ISSUED`, served back verbatim, and reporting the
/// `Issuer` its own DER names rather than the chain's.
#[tokio::test]
async fn an_unrelated_but_open_chain_is_admitted_and_served_back_verbatim() {
    let router = router();

    // Two authorities inside their own windows, each with a leaf of its own: the rows offer
    // one leaf with its real authority and another with the stranger.
    const REAL: &str = "ca-a.unrelated.import.example.com";
    let real = mint(REAL, Key::EcP384, OPEN, true);
    let stranger = mint("ca-b.unrelated.import.example.com", Key::EcP256, OPEN, true);

    let rows: Vec<(&str, Chain<'_>)> = vec![
        ("the certificate's own authority", Chain::Members(vec![&real])),
        (
            "an authority that issued it nothing",
            Chain::Members(vec![&stranger]),
        ),
        (
            "a stranger above the real authority",
            Chain::Members(vec![&real, &stranger]),
        ),
        ("no chain at all", Chain::None),
    ];

    let mut admitted: Vec<String> = Vec::new();
    for (index, (case, chain)) in rows.iter().enumerate() {
        let common_name = format!("leaf-{index}.unrelated.import.example.com");
        let leaf = mint_issued_by(&real, &common_name, Key::EcP256, OPEN, false);
        let (body, text) = body_for(&leaf, chain);

        let arn = import(&router, case, &body).await;
        let detail = describe(&router, &arn).await;
        assert_eq!(
            detail["Status"].as_str(),
            Some("ISSUED"),
            "case {case:?}: an admitted import is issued, got {detail}"
        );
        assert_eq!(
            detail["Issuer"].as_str(),
            Some(REAL),
            "case {case:?}: expected the Issuer read from the leaf's own DER ({REAL:?}), got \
             {detail}"
        );
        assert_eq!(
            (detail["NotBefore"].as_f64(), detail["NotAfter"].as_f64()),
            (Some(leaf.not_before), Some(leaf.not_after)),
            "case {case:?}: expected the window {:?} the leaf's own DER carries, got {detail}",
            (leaf.not_before, leaf.not_after)
        );

        let (status, served) =
            call(&router, "GetCertificate", &json!({ "CertificateArn": arn })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetCertificate must answer 200, got {status} {served}"
        );
        assert_eq!(
            served["Certificate"].as_str(),
            Some(leaf.certificate.as_str()),
            "case {case:?}: expected the leaf back byte for byte, got {served}"
        );
        // A row that offered a chain gets that chain back as sent; what `GetCertificate`
        // reports for a row that offered none is this service's own reading of an absent
        // chain, which this rule says nothing about.
        if let Some(sent) = text.as_deref() {
            assert_eq!(
                served["CertificateChain"].as_str(),
                Some(sent),
                "case {case:?}: expected the chain back as sent, got {served}"
            );
        }

        admitted.push(arn);
    }

    admitted.sort();
    let stored = stored_arns(&router).await;
    assert_eq!(
        stored, admitted,
        "case {:?}: every row above is stored, one record each, got {stored:?}",
        "every open-chain row"
    );
}
