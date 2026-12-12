// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the EXPIRY of an ACM certificate: that the validity window a
//! certificate's own material carries is what ADMITS an import, and that the status it later
//! places a stored resource in is owed by the CLOCK.
//!
//! Two rules under test, each over a table spanning what it generalises over:
//!
//! 1. An import is held to the window the material states as much as to its encoding, its
//!    key and its issuer: "the current time must be between the Not Before and Not After
//!    certificate fields", so material whose window has CLOSED is refused with
//!    `ValidationException` (HTTP 400) under the fixed sentence naming that side, mints no
//!    ARN and leaves nothing in the store for the caller to find.
//! 2. The move into `EXPIRED` — the `CertificateStatus` the model carries for exactly that
//!    (`smithy_query(query="shape", shape="com.amazonaws.acm#CertificateStatus")`) — is a
//!    transition the CLOCK owes, due at the certificate's own `NotAfter`: a record stored
//!    while its window was open is reported `EXPIRED` by the next read once that instant has
//!    passed, with nothing sleeping for it — and no certificate in a status the request's own
//!    outcome or a permanent act fixed (a request still waiting on domain validation, a
//!    revoked certificate) is moved by it.
//!
//! The due instant is moved by writing the one the emulator itself stores — the record's own
//! `NotAfter` — exactly as this crate's sibling suites move a pending validation's, so no
//! assertion waits on the wall clock.
//!
//! Every certificate here is minted by `rcgen` and `aws-lc-rs` — something other than the
//! code under test — and every call goes through the same router the emulator serves
//! production traffic on, each import read back through `DescribeCertificate`,
//! `GetCertificate` and `ListCertificates`.
//!
//! The due instant is moved by writing the one the emulator itself stores — the record's own
//! `NotAfter` — exactly as this crate's sibling suites move a pending validation's, so no
//! assertion waits on the wall clock.
//!
//! Every certificate here is minted by `rcgen` and `aws-lc-rs` — something other than the
//! code under test — and every call goes through the same router the emulator serves
//! production traffic on, each import read back through `DescribeCertificate`,
//! `GetCertificate` and `ListCertificates`.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::json;
use service_com_amazonaws_acm_certificatemanager::state;

use crate::certificate_import::import;
use crate::certificate_lifecycle::{
    call, describe, error_code, error_message, request_certificate, router_with_engine,
};
use crate::import_material_window_against_the_clock::{
    import_body, mint, refused, stored_arns, Key, CERTIFICATE_EXPIRED, DAY, HOUR, STORED_EXPIRED,
    STORED_ISSUED,
};

/// One row of the closed-window table: what it exercises, the key family the material
/// carries, and the window as `(opens, closes)` whole seconds from the instant the suite runs
/// at — every bound an hour or more from that instant, so no row's verdict turns on how fast
/// the host runs.
const CLOSED_WINDOWS: &[(&str, Key, (i64, i64))] = &[
    ("a window that closed an hour ago", Key::EcP256, (-30 * DAY, -HOUR)),
    ("a window that closed yesterday", Key::EcP384, (-400 * DAY, -DAY)),
    (
        "a single-day window that closed a decade ago",
        Key::EcP256,
        (-3_651 * DAY, -3_650 * DAY),
    ),
    (
        "a window that closed the moment it opened, long ago",
        Key::EcP384,
        (-500 * DAY, -500 * DAY + HOUR),
    ),
];

/// RULE 1: material whose validity window has closed is REFUSED, under the sentence naming
/// that side of the window, and nothing is stored for it.
#[tokio::test]
async fn material_whose_window_has_closed_is_refused() {
    let (router, _engine) = router_with_engine();

    for (index, (case, key, window)) in CLOSED_WINDOWS.iter().enumerate() {
        let common_name = format!("closed-{index}.expiry.import.example.com");
        let minted = mint(&common_name, *key, *window, false);
        let body = import_body(&minted);

        refused(&router, case, &body, CERTIFICATE_EXPIRED).await;

        // Nothing of the refused material is in the store: no record to describe, and
        // nothing in the inventory a client reads.
        let stored = stored_arns(&router).await;
        assert!(
            stored.is_empty(),
            "case {case:?}: a refused import stores nothing, got {stored:?}"
        );
    }
}

/// RULE 2: the move to `EXPIRED` is owed by the clock at the certificate's own `NotAfter`, so
/// a record stored while its window was open is reported expired by the next read once that
/// instant has passed.
#[tokio::test]
async fn a_stored_certificate_expires_when_its_own_window_closes() {
    let (router, engine) = router_with_engine();

    // Rows differ along how long the window was and which key family carries it; every one
    // of them is imported INSIDE its window, so the status under test is reached by the
    // clock and not by the import.
    let rows: &[(&str, Key, (i64, i64))] = &[
        ("a year-long window", Key::EcP256, (-30 * DAY, 365 * DAY)),
        ("a two-day window", Key::EcP384, (-DAY, DAY)),
        ("a window open either side of now", Key::EcP256, (-400 * DAY, 400 * DAY)),
    ];

    for (index, (case, key, window)) in rows.iter().enumerate() {
        let common_name = format!("open-{index}.expiry.import.example.com");
        let minted = mint(&common_name, *key, *window, false);
        let arn = import(&router, case, &import_body(&minted)).await;

        // While the window is open, the record is issued.
        let detail = describe(&router, &arn).await;
        assert_eq!(
            detail["Status"].as_str(),
            Some(STORED_ISSUED),
            "case {case:?}: a certificate inside its own window is issued, got {detail}"
        );

        // Move the instant the emulator itself stores — this record's own `NotAfter` — into
        // the past, which is what the clock reaching it does.
        close_window_now(&engine, &arn);

        let detail = describe(&router, &arn).await;
        assert_eq!(
            detail["Status"].as_str(),
            Some(STORED_EXPIRED),
            "case {case:?}: once its NotAfter has passed the record is reported expired, got \
             {detail}"
        );
        // Read again: the transition is materialised once and reported the same way after.
        let detail = describe(&router, &arn).await;
        assert_eq!(
            detail["Status"].as_str(),
            Some(STORED_EXPIRED),
            "case {case:?}: a second read reports the same status, got {detail}"
        );
        // And the material is still served, so expiring a record withdraws nothing it holds.
        let (status, served) = call(
            &router,
            "GetCertificate",
            &json!({ "CertificateArn": arn }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetCertificate must answer 200, got {status} {served}"
        );
        assert_eq!(
            served["Certificate"].as_str(),
            Some(minted.certificate.as_str()),
            "case {case:?}: expected the imported body back byte for byte, got {served}"
        );
    }
}

/// RULE 2, on the statuses the clock does NOT move: a certificate whose status the request's
/// own outcome fixed — one still waiting on domain validation — and one whose revocation is
/// permanent both keep that status when a window closes under them.
#[tokio::test]
async fn expiry_moves_no_certificate_out_of_a_status_it_already_reached() {
    let (router, engine) = router_with_engine();

    // A public request waiting on proof of domain control: it holds no window of its own, so
    // there is no instant for an expiry to fall due at.
    let pending = request_certificate(
        &router,
        &json!({
            "DomainName": "pending.expiry.example.com",
            "ValidationMethod": "DNS",
        }),
    )
    .await;
    crate::certificate_lifecycle::hold_pending_validations(&engine);
    close_window_now(&engine, &pending);
    let detail = describe(&router, &pending).await;
    assert_eq!(
        detail["Status"].as_str(),
        Some("PENDING_VALIDATION"),
        "case {:?}: a request still waiting on validation keeps its own status, got {detail}",
        "a pending request"
    );

    // A revoked certificate: "revoking a certificate is permanent", so no later instant moves
    // it out of that status — and a revocation applies to a public certificate that has been
    // exported, which is how the crate's own revocation suite reaches one.
    let revoked = crate::certificate_revocation::issued_certificate(
        &router,
        &engine,
        &crate::certificate_revocation::revocable_request("revoked.expiry.example.com", &[]),
    )
    .await;
    crate::certificate_revocation::mark_exported(&engine, &revoked);
    let (status, response) = call(
        &router,
        "RevokeCertificate",
        &json!({ "CertificateArn": revoked, "RevocationReason": "KEY_COMPROMISE" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {:?}: RevokeCertificate must succeed, got {status} {response} ({}: {})",
        "a revoked certificate",
        error_code(&response),
        error_message(&response)
    );
    close_window_now(&engine, &revoked);
    let detail = describe(&router, &revoked).await;
    assert_eq!(
        detail["Status"].as_str(),
        Some("REVOKED"),
        "case {:?}: a revoked certificate keeps the status its revocation fixed, got {detail}",
        "a revoked certificate"
    );
}

/// Move the instant the record under `arn` expires at — its own `NotAfter`, the due instant
/// the emulator stores — into the past, for a record that holds one.
///
/// This writes only the instant the service itself keeps, exactly as
/// [`crate::certificate_lifecycle::hold_pending_validations`] writes a pending validation's
/// due instant: the transition is still applied by the emulator's own pass on the next
/// request, so no assertion waits on the wall clock.
///
/// The record itself must EXIST — a helper that silently did nothing for an ARN the store
/// does not hold would make a row that expects no transition pass for the wrong reason — so
/// only "this record holds no window of its own" is tolerated, and that is the one case left
/// untouched.
fn close_window_now(engine: &Arc<engine::InMemoryEngine>, arn: &str) {
    let store = engine.state::<state::ComAmazonawsAcmCertificatemanagerState>();
    let mut store = store.lock();
    let past = SystemTime::now() - Duration::from_secs(HOUR as u64);
    let certificate = store
        .certificates
        .get_mut(arn)
        .unwrap_or_else(|| panic!("the store holds a certificate under {arn}"));
    if certificate.not_after.is_some() {
        certificate.not_after = Some(past);
    }
}
