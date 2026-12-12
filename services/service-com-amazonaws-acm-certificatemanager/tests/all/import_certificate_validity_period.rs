// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what the VALIDITY PERIOD of the material an `ImportCertificate` call
//! carries decides.
//!
//! RULE under test: an import is admitted only while the serving instant falls inside the
//! validity window the material states — the certificate's own and that of every certificate
//! the `CertificateChain` body frames — so material outside it on either side is refused
//! (`ValidationException`, HTTP 400, under the fixed sentence naming the defect) and leaves
//! the store exactly as it was, while admitted material reports the window its own DER carries
//! as `NotBefore`/`NotAfter` and is stored `ISSUED`.
//!
//! What this suite pins beyond the window table of
//! [`crate::import_material_window_against_the_clock`]:
//!
//! 1. the reading holds on the REIMPORT path as well — the call that names `CertificateArn` to
//!    "replace a previously imported certificate" — so a refused reimport leaves the record
//!    stored under the ARN it named untouched, while material inside its window replaces it;
//! 2. a chain member outside its own window is refused whatever POSITION it holds in the
//!    body, from the immediate issuer up to the root of a path three links deep.
//!
//! Every certificate here is minted by `rcgen` and `aws-lc-rs` — something other than the
//! code under test — with its window placed in whole hours and days from the instant the
//! suite runs at, and every call goes through the same router the emulator serves production
//! traffic on, read back through `DescribeCertificate` and `GetCertificate`.

use serde_json::{json, Value};

use crate::certificate_import::{blob, import};
use crate::certificate_lifecycle::{call, describe, router};
use crate::import_material_window_against_the_clock::{
    import_body, mint, mint_issued_by, refused, stored_arns, Key, Minted, CERTIFICATE_EXPIRED,
    CERTIFICATE_NOT_YET_VALID, CHAIN_OUTSIDE_WINDOW, DAY, HOUR, STORED_ISSUED,
};

/// A window the serving instant falls well inside, whenever the suite runs.
const OPEN: (i64, i64) = (-200 * DAY, 200 * DAY);

/// A window that closed before the suite could start — by an hour at the very least, so no
/// row's verdict turns on how fast the host runs.
const CLOSED: (i64, i64) = (-200 * DAY, -HOUR);

/// A window that has not opened yet, by an hour at the very least.
const NOT_YET_OPEN: (i64, i64) = (HOUR, 200 * DAY);

/// What `DescribeCertificate` reports of a record's own material: the window, the serial and
/// the status that window places it in.
async fn stored_facts(
    router: &smithy_server_runtime::MultiServiceRouter,
    arn: &str,
) -> (Option<f64>, Option<f64>, Option<String>, Option<String>) {
    let detail = describe(router, arn).await;
    (
        detail["NotBefore"].as_f64(),
        detail["NotAfter"].as_f64(),
        detail["Serial"].as_str().map(str::to_string),
        detail["Status"].as_str().map(str::to_string),
    )
}

/// The `ImportCertificate` body for `material`, naming `arn` as the imported certificate to
/// replace and carrying `chain` when the row offers one.
fn reimport_body(material: &Minted, arn: &str, chain: Option<&str>) -> Value {
    let mut body = import_body(material);
    body["CertificateArn"] = json!(arn);
    if let Some(chain) = chain {
        body["CertificateChain"] = blob(chain);
    }
    body
}

/// RULE: a reimport is held to the window of the material it carries exactly as a first import
/// is — material inside its window replaces the record and reports its own window, while
/// material outside it, or a chain carrying a member outside its own, is refused and leaves the
/// record stored under the ARN it named exactly as it was.
#[tokio::test]
async fn a_reimport_is_held_to_the_window_of_the_material_it_carries() {
    let router = router();

    // The certificate a reimport addresses: minted inside its window, so the first import is
    // reported issued and there is a record to replace.
    let first = mint("reimported.period.import.example.com", Key::EcP256, OPEN, false);
    let arn = import(&router, "material inside its window", &import_body(&first)).await;
    let before = stored_facts(&router, &arn).await;
    assert_eq!(
        before.3.as_deref(),
        Some(STORED_ISSUED),
        "case {:?}: expected the first import inside its window to be issued, got {before:?}",
        "material inside its window"
    );

    // The material the rows carry: a leaf whose own window has not opened, one whose window
    // has closed, and leaves offered with an authority outside its own window and with one
    // inside it — each authority issuing the leaf below it, so the body really is that leaf's
    // path.
    let future_leaf = mint(
        "early.period.import.example.com",
        Key::EcP384,
        NOT_YET_OPEN,
        false,
    );
    let expired_leaf = mint("stale.period.import.example.com", Key::EcP256, CLOSED, false);
    let closed_authority = mint(
        "closed.period.import.example.com",
        Key::EcP384,
        CLOSED,
        true,
    );
    let open_authority = mint("open.period.import.example.com", Key::EcP384, OPEN, true);
    let leaf_of_closed = mint_issued_by(
        &closed_authority,
        "reimported.period.import.example.com",
        Key::EcP256,
        OPEN,
        false,
    );
    let leaf_of_open = mint_issued_by(
        &open_authority,
        "reimported.period.import.example.com",
        Key::EcP256,
        OPEN,
        false,
    );

    // The refusals first, so the record they may not touch is still the one the first import
    // stored. Rows differ along which window places the material outside it: the leaf's own,
    // on either side, and a chain member's.
    let refusals: Vec<(&str, &Minted, Option<&str>, &str)> = vec![
        (
            "a reimport of material whose window has not opened",
            &future_leaf,
            None,
            CERTIFICATE_NOT_YET_VALID,
        ),
        (
            "a reimport of material whose window closed",
            &expired_leaf,
            None,
            CERTIFICATE_EXPIRED,
        ),
        (
            "a reimport whose chain carries an authority outside its window",
            &leaf_of_closed,
            Some(closed_authority.certificate.as_str()),
            CHAIN_OUTSIDE_WINDOW,
        ),
    ];

    for (case, material, chain, message) in &refusals {
        let body = reimport_body(material, &arn, *chain);
        refused(&router, case, &body, message).await;
        let after = stored_facts(&router, &arn).await;
        assert_eq!(
            after, before,
            "case {case:?}: a refused reimport leaves the stored certificate as it was, expected \
             {before:?}, got {after:?}"
        );
        let stored = stored_arns(&router).await;
        assert_eq!(
            stored,
            vec![arn.clone()],
            "case {case:?}: a refused reimport stores nothing, got {stored:?}"
        );
    }

    // And the one row inside every window: it replaces the certificate stored under the one
    // ARN, reporting its own window and serial.
    let case = "a reimport inside its window, with an open chain";
    let body = reimport_body(&leaf_of_open, &arn, Some(open_authority.certificate.as_str()));
    let replaced = import(&router, case, &body).await;
    assert_eq!(
        &replaced, &arn,
        "case {case:?}: a reimport replaces the certificate stored under the ARN it names, got \
         {replaced:?}"
    );
    let (not_before, not_after, serial, reported) = stored_facts(&router, &arn).await;
    assert_eq!(
        (not_before, not_after),
        (Some(leaf_of_open.not_before), Some(leaf_of_open.not_after)),
        "case {case:?}: expected the replacement's own window {:?}, got {:?}",
        (leaf_of_open.not_before, leaf_of_open.not_after),
        (not_before, not_after)
    );
    assert_eq!(
        reported.as_deref(),
        Some(STORED_ISSUED),
        "case {case:?}: expected the status the replacement's own window places it in, got \
         {reported:?}"
    );
    assert_ne!(
        serial, before.2,
        "case {case:?}: the replacement carries its own serial, got {serial:?}"
    );

    let (http, served) = call(
        &router,
        "GetCertificate",
        &json!({ "CertificateArn": arn }),
    )
    .await;
    assert_eq!(
        http, 200,
        "case {case:?}: GetCertificate must answer 200, got {http} {served}"
    );
    assert_eq!(
        served["Certificate"].as_str(),
        Some(leaf_of_open.certificate.as_str()),
        "case {case:?}: expected the replacement body back byte for byte, got {served}"
    );
    let stored = stored_arns(&router).await;
    assert_eq!(
        stored,
        vec![arn.clone()],
        "case {case:?}: a reimport mints no second ARN, got {stored:?}"
    );
}

/// RULE: every certificate the chain frames is held to its own window, whatever position it
/// holds in the body — a row carrying a member outside its window is refused and stores
/// nothing, while the intact path open throughout is stored and served back as it was sent with
/// the facts the record reports staying the LEAF's own.
#[tokio::test]
async fn a_chain_member_outside_its_window_is_refused_at_any_position() {
    let router = router();

    // One hierarchy, three links deep: root -> upper -> lower -> leaf. Beside each
    // authority, a certificate carrying the SAME subject name whose window lies outside the
    // serving instant, so substituting one of those puts that window at a chosen POSITION of
    // a body that is otherwise the leaf's real path.
    const ROOT: &str = "root.position.import.example.com";
    const UPPER: &str = "upper.position.import.example.com";
    const LOWER: &str = "lower.position.import.example.com";

    let root = mint(ROOT, Key::EcP384, OPEN, true);
    let closed_root = mint(ROOT, Key::EcP384, CLOSED, true);
    let future_root = mint(ROOT, Key::EcP256, NOT_YET_OPEN, true);
    let upper = mint_issued_by(&root, UPPER, Key::EcP256, OPEN, true);
    let closed_upper = mint_issued_by(&root, UPPER, Key::EcP256, CLOSED, true);
    let lower = mint_issued_by(&upper, LOWER, Key::EcP384, OPEN, true);
    let closed_lower = mint_issued_by(&upper, LOWER, Key::EcP384, CLOSED, true);
    let leaf = mint_issued_by(
        &lower,
        "leaf.position.import.example.com",
        Key::EcP256,
        OPEN,
        false,
    );

    // The body a row sends is the path from the leaf's immediate issuer up to the root, with
    // one member swapped for one outside its window — at position 0, 1 or 2 — plus the intact
    // path, so what differs across the rows is only where that window sits.
    let rows: Vec<(&str, Vec<&Minted>, bool)> = vec![
        (
            "the immediate issuer, at position 0, outside its window",
            vec![&closed_lower, &upper, &root],
            true,
        ),
        (
            "an intermediate, at position 1, outside its window",
            vec![&lower, &closed_upper, &root],
            true,
        ),
        (
            "the root, at position 2, outside its window",
            vec![&lower, &upper, &closed_root],
            true,
        ),
        (
            "the root, at position 2, whose window has not opened",
            vec![&lower, &upper, &future_root],
            true,
        ),
        (
            "a shorter path whose single member is outside its window",
            vec![&closed_lower],
            true,
        ),
        (
            "the whole path, every member inside its own window",
            vec![&lower, &upper, &root],
            false,
        ),
    ];

    let mut admitted: Vec<String> = Vec::new();
    for (case, path, refuse) in &rows {
        let chain: String = path
            .iter()
            .map(|authority| authority.certificate.as_str())
            .collect();
        let mut body = import_body(&leaf);
        body["CertificateChain"] = blob(&chain);

        if *refuse {
            refused(&router, case, &body, CHAIN_OUTSIDE_WINDOW).await;
            let stored = stored_arns(&router).await;
            let mut expected = admitted.clone();
            expected.sort();
            assert_eq!(
                stored, expected,
                "case {case:?}: a refused chain stores nothing, got {stored:?}"
            );
            continue;
        }

        let arn = import(&router, case, &body).await;
        let detail = describe(&router, &arn).await;
        assert_eq!(
            detail["Status"].as_str(),
            Some(STORED_ISSUED),
            "case {case:?}: the LEAF's own window is open, so the stored certificate is issued, \
             got {detail}"
        );
        assert_eq!(
            detail["NotAfter"].as_f64(),
            Some(leaf.not_after),
            "case {case:?}: expected the LEAF's own NotAfter {}, got {detail}",
            leaf.not_after
        );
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
            served["CertificateChain"].as_str(),
            Some(chain.as_str()),
            "case {case:?}: expected the chain back as sent, got {served}"
        );
        admitted.push(arn);
    }

    admitted.sort();
    let stored = stored_arns(&router).await;
    assert_eq!(
        stored, admitted,
        "case {:?}: only the chain row inside every window is stored, got {stored:?}",
        "every chain position row above"
    );
}
