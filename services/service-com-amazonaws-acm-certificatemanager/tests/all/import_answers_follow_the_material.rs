// SPDX-License-Identifier: CC0-1.0

//! That the ANSWER an import gets follows the MATERIAL it carries, and nothing else about the
//! call, driven end to end over the wire.
//!
//! RULE under test: `ImportCertificate` judges the bodies the request carries — their encoding,
//! the key pair they state, the names and the facts the certificate's own DER asserts, and the
//! validity window the material states against the serving instant — so two calls carrying the
//! same bodies get the same answer: material inside its window is stored both times and reports
//! that window beside the status it places it in (`ISSUED`), and material outside its window on
//! either side — its own or that of a certificate the chain frames — is refused both times with
//! `ValidationException` (HTTP 400) under the documented sentence, storing nothing either time.
//!
//! What this suite pins, beside the window tables of
//! [`crate::imported_certificate_validity_window`],
//! [`crate::import_material_window_against_the_clock`] and
//! [`crate::import_certificate_validity_period`], is that the ANSWER is a function of the
//! material alone: one body is submitted TWICE and the two answers — the status, and the window
//! an admitted record reports — are required to agree, so neither the first call nor anything
//! the store learned from it changes what the second one earns.
//!
//! The rows span what the rule generalises over: where the window sits relative to the instant
//! the suite runs at (closed decades ago, closed recently, open, not yet open), how long the
//! window is, whether the material is offered with a CHAIN whose own window has closed, and
//! whether the second call is a fresh import or a REIMPORT onto the ARN the first one minted
//! ("include this argument only when you want to replace a previously imported certificate").//!
//! Every certificate here is built by `rcgen` — something other than the code under test — and
//! every call goes through the same router the emulator serves production traffic on, with each
//! import read back through `DescribeCertificate` and `GetCertificate`.

use serde_json::{json, Value};

use crate::certificate_import::{blob, generate, import, import_body, Authority, Blueprint};
use crate::certificate_lifecycle::{call, describe, error_code, error_message, router};
use crate::import_material_window_against_the_clock::{
    Answer, CERTIFICATE_EXPIRED, CERTIFICATE_NOT_YET_VALID, CHAIN_OUTSIDE_WINDOW, STORED_ISSUED,
};

/// One row: what it exercises, the `(not_before, not_after)` years to generate the certificate
/// with, and what both calls must be answered with — the status a stored row is reported in, or
/// the sentence a refused one is refused under. The years are absolute, so each row keeps the
/// same relation to the clock whenever the suite runs.
type Row<'a> = (&'a str, (i32, i32), Answer);

/// The rows, over where the window sits relative to any instant this suite can run at.
fn rows() -> Vec<Row<'static>> {
    vec![
        (
            "a window that closed decades ago",
            (1998, 1999),
            Answer::Refused(CERTIFICATE_EXPIRED),
        ),
        (
            "a window that closed recently",
            (2015, 2016),
            Answer::Refused(CERTIFICATE_EXPIRED),
        ),
        (
            "a window open across any instant this runs at",
            (2020, 2100),
            Answer::Stored(STORED_ISSUED),
        ),
        (
            "a window that has not opened yet",
            (2990, 2999),
            Answer::Refused(CERTIFICATE_NOT_YET_VALID),
        ),
    ]
}

/// The window `DescribeCertificate` reports for `arn`, as the pair of epoch seconds a client
/// reads it through.
async fn reported_window(
    router: &smithy_server_runtime::MultiServiceRouter,
    arn: &str,
) -> (Option<f64>, Option<f64>) {
    let detail = describe(router, arn).await;
    (
        detail["NotBefore"].as_f64(),
        detail["NotAfter"].as_f64(),
    )
}

/// Require that `body` is refused with HTTP 400, `ValidationException` and exactly `message`,
/// minting no ARN.
async fn refused(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    body: &Value,
    message: &str,
) {
    let (status, response) = call(router, "ImportCertificate", body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the import refused with 400, got {status} {response}"
    );
    let code = error_code(&response);
    assert_eq!(
        code, "ValidationException",
        "case {case:?}: expected ValidationException, got {code:?} in {response}"
    );
    let actual = error_message(&response);
    assert_eq!(
        actual, message,
        "case {case:?}: expected the message {message:?}, got {actual:?}"
    );
    assert!(
        response.get("CertificateArn").is_none(),
        "case {case:?}: a refusal mints no ARN, got {response}"
    );
}

/// RULE: one body, submitted twice, is answered the same way both times — stored and reporting
/// the window its own DER carries beside the status that window places it in, or refused under
/// the same sentence both times for the one placement no status describes.
#[tokio::test]
async fn one_body_gets_one_answer_both_times() {
    let router = router();

    for (index, (case, validity, answer)) in rows().into_iter().enumerate() {
        let common_name = format!("row-{index}.material.import.example.com");
        let generated = generate(&Blueprint {
            common_name: Some(common_name.as_str()),
            validity,
            ..Blueprint::default()
        });
        let body = import_body(&generated);

        let expected_status = match answer {
            Answer::Refused(message) => {
                // The same bodies earn the same refusal however often they are submitted: the
                // answer is a property of the material, not of what the store has seen.
                refused(&router, case, &body, message).await;
                refused(&router, &format!("{case}, submitted again"), &body, message).await;
                continue;
            }
            Answer::Stored(status) => status,
        };

        // The first call: the material is stored and the record reports the window the
        // certificate's own DER carries, in the status that window places it in.
        let first = import(&router, case, &body).await;
        let window = reported_window(&router, &first).await;
        assert_eq!(
            window,
            (Some(generated.not_before), Some(generated.not_after)),
            "case {case:?}: expected the window {:?} the certificate's own DER carries, got \
             {window:?}",
            (generated.not_before, generated.not_after)
        );
        let detail = describe(&router, &first).await;
        assert_eq!(
            detail["Status"].as_str(),
            Some(expected_status),
            "case {case:?}: expected the status {expected_status:?} its own window places it \
             in, got {detail}"
        );

        // The same body again, as a fresh import: the same answer, so nothing about the first
        // call changed what the material earns.
        let second = import(&router, &format!("{case}, submitted again"), &body).await;
        assert_eq!(
            reported_window(&router, &second).await,
            window,
            "case {case:?}: the same body must report the same window on a second import"
        );

        // And as a REIMPORT onto the ARN the first call minted, which replaces the certificate
        // stored under it rather than minting a second one.
        let mut reimport = body.clone();
        reimport["CertificateArn"] = json!(first);
        let replaced = import(&router, &format!("{case}, reimported onto its own ARN"), &reimport)
            .await;
        assert_eq!(
            replaced, first,
            "case {case:?}: a reimport replaces the certificate stored under the ARN it names"
        );
        assert_eq!(
            reported_window(&router, &first).await,
            window,
            "case {case:?}: the replaced record must still report the material's own window"
        );

        // The material itself is served back byte for byte.
        let (status, served) = call(
            &router,
            "GetCertificate",
            &json!({ "CertificateArn": first }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetCertificate must answer 200, got {status} {served}"
        );
        assert_eq!(
            served["Certificate"].as_str(),
            Some(generated.certificate.as_str()),
            "case {case:?}: expected the imported body back byte for byte, got {served}"
        );
    }
}

/// RULE: the chain offered with a certificate is material held to its own window: an authority
/// whose window closed decades ago earns the same refusal however often the call is repeated
/// and whichever position in the path it holds, while an authority whose window is open carries
/// the leaf it issued into the store both times with the facts the record reports staying the
/// leaf's own.
#[tokio::test]
async fn a_closed_authority_earns_the_same_refusal_every_time() {
    let router = router();

    let closed_root = Authority::root("closed.material.import.example.com", (1998, 1999));
    let closed_intermediate =
        closed_root.subordinate("mid.material.import.example.com", (2000, 2001));
    let open_root = Authority::root("open.material.import.example.com", (2020, 2100));
    let open_intermediate = open_root.subordinate("live.material.import.example.com", (2024, 2099));

    for (case, issuer, path, refusal) in [
        (
            "a root whose window closed decades ago",
            &closed_root,
            vec![&closed_root],
            Some(CHAIN_OUTSIDE_WINDOW),
        ),
        (
            "an intermediate whose window closed, above a closed root",
            &closed_intermediate,
            vec![&closed_intermediate, &closed_root],
            Some(CHAIN_OUTSIDE_WINDOW),
        ),
        (
            "an open intermediate above a closed root",
            &open_intermediate,
            vec![&open_intermediate, &closed_root],
            Some(CHAIN_OUTSIDE_WINDOW),
        ),
        (
            "a path open throughout",
            &open_intermediate,
            vec![&open_intermediate, &open_root],
            None,
        ),
    ] {
        let leaf = issuer.issues(&Blueprint {
            common_name: Some("leaf.material.import.example.com"),
            // A leaf whose own window is open, so the row is about the chain alone.
            validity: (2020, 2100),
            ..Blueprint::default()
        });
        let chain: String = path.iter().map(|authority| authority.pem.as_str()).collect();
        let mut body = import_body(&leaf);
        body["CertificateChain"] = blob(&chain);

        for attempt in [case.to_string(), format!("{case}, submitted again")] {
            if let Some(message) = refusal {
                refused(&router, &attempt, &body, message).await;
                continue;
            }

            let arn = import(&router, &attempt, &body).await;
            let detail = describe(&router, &arn).await;
            assert_eq!(
                detail["Status"].as_str(),
                Some(STORED_ISSUED),
                "case {attempt:?}: the LEAF's own window is open, so the stored certificate is \
                 issued whatever its chain carries, got {detail}"
            );
            assert_eq!(
                detail["Issuer"].as_str(),
                Some(issuer.common_name.as_str()),
                "case {attempt:?}: expected the Issuer read from the leaf's own DER, got {detail}"
            );
            let (status, served) = call(
                &router,
                "GetCertificate",
                &json!({ "CertificateArn": arn }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {attempt:?}: GetCertificate must answer 200, got {status} {served}"
            );
            assert_eq!(
                served["CertificateChain"].as_str(),
                Some(chain.as_str()),
                "case {attempt:?}: expected the chain back as sent, got {served}"
            );
        }
    }
}
