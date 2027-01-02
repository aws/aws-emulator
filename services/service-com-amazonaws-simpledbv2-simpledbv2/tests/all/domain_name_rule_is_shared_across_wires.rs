// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the ONE domain-name syntax rule both of this endpoint's
//! wire surfaces judge a name by, and for the sentence EACH of them words its refusal in.
//!
//! The rule under test: a domain name is judged by the single documented Amazon SimpleDB
//! syntax (3 to 255 characters of `a-z`, `A-Z`, `0-9`, `_`, `-` and `.`, the length
//! clause answered first) on every surface this endpoint serves, so neither surface
//! admits a name the other refuses; the sentence a refusal carries is the one the
//! ANSWERING API publishes — the modelled SimpleDBv2 operations state the one requirement
//! the value missed and quote nothing the caller sent, while the Amazon SimpleDB
//! 2009-04-15 query API states the whole rule, whichever clause was missed, and quotes
//! the submitted value.
//!
//! That is the half neither single-surface suite can show: `domain_name_syntax` pins the
//! modelled sentences and `simpledb_query_api` the 2009-04-15 ones, but only a case that
//! drives the SAME name through both can show that the two wordings are two renderings of
//! one shared verdict rather than two rules.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization and the form-encoded query wire, the modelled-constraint walk and the
//! handlers.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_simpledbv2_simpledbv2::service::sdb_query_api::API_VERSION;
use service_com_amazonaws_simpledbv2_simpledbv2::state::simpledb_domains::{
    MAX_DOMAIN_NAME_LEN, MIN_DOMAIN_NAME_LEN,
};

use crate::domain_export_lifecycle::{
    call, emulator, error_code, member, ok_call, summary_arns, ACCOUNT, REGION,
};
// The MODELLED half of the rule is asserted in the very sentences the single-wire suite
// renders, rather than in a third copy of them.
use crate::domain_name_syntax::{
    invalid_parameter_sentence as modelled_sentence, length_requirement, CHARACTER_REQUIREMENT,
};
use crate::simpledb_query_api::{invalid_domain_name_sentence as query_api_sentence, refused, served};

/// The bucket every start below exports to — a name the modelled `S3BucketName` pattern
/// admits, so no case is refused on its bucket.
const BUCKET: &str = "shared-domain-rule-bucket";

/// Which clause of the documented syntax a row's name misses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Missed {
    /// Outside the documented 3..=255 character bound.
    Length,
    /// Outside the documented alphabet.
    Character,
    /// Nothing: the documented syntax admits the name.
    Nothing,
}

/// One row: the case, the name it submits on both wires, and the clause that name misses.
fn rows() -> Vec<(&'static str, String, Missed)> {
    vec![
        // The LENGTH clause, on each side of the documented bound.
        ("a one-character name", "d".to_string(), Missed::Length),
        (
            "a name one under the documented minimum",
            "ab".to_string(),
            Missed::Length,
        ),
        (
            "a name one past the documented maximum",
            "d".repeat(MAX_DOMAIN_NAME_LEN + 1),
            Missed::Length,
        ),
        (
            "a name far past the documented maximum",
            "d".repeat(MAX_DOMAIN_NAME_LEN * 4),
            Missed::Length,
        ),
        // A name missing BOTH clauses: the length clause is answered first, on both
        // wires, because it is the bound a caller hits first.
        ("a short name carrying a space", "a ".to_string(), Missed::Length),
        // The ALPHABET clause, one row per class the documented alphabet excludes.
        (
            "a name carrying a space",
            "quarterly reports".to_string(),
            Missed::Character,
        ),
        (
            "a name carrying the ARN path separator",
            "two/segments".to_string(),
            Missed::Character,
        ),
        (
            "a name carrying the ARN field separator",
            "two:fields".to_string(),
            Missed::Character,
        ),
        (
            "a name carrying a plus sign",
            "orders+archive".to_string(),
            Missed::Character,
        ),
        (
            "a name carrying punctuation outside the alphabet",
            "orders!".to_string(),
            Missed::Character,
        ),
        (
            "a name outside the alphabet's script",
            "日本語ドメイン".to_string(),
            Missed::Character,
        ),
        (
            "a name carrying an emoji",
            "orders\u{1f600}".to_string(),
            Missed::Character,
        ),
        // The names the documented syntax ADMITS, one row per form.
        (
            "a name at the documented minimum length",
            "d".repeat(MIN_DOMAIN_NAME_LEN),
            Missed::Nothing,
        ),
        ("a plain lower-case name", "orders".to_string(), Missed::Nothing),
        ("an upper-case name", "ORDERS".to_string(), Missed::Nothing),
        (
            "every punctuation mark the alphabet admits",
            "a-b_c.1".to_string(),
            Missed::Nothing,
        ),
        ("a digits-only name", "2026".to_string(), Missed::Nothing),
        (
            "a name at the documented maximum length",
            "d".repeat(MAX_DOMAIN_NAME_LEN),
            Missed::Nothing,
        ),
    ]
}

/// What `StartDomainExport` answered for `domain`: `(http status, error shape, the
/// `message` it stated, the whole document)`.
async fn modelled_start(
    router: &MultiServiceRouter,
    domain: &str,
) -> (u16, String, String, Value) {
    let (status, body) = call(
        router,
        "StartDomainExport",
        &json!({ "domainName": domain, "s3Bucket": BUCKET }),
    )
    .await;
    let shape = error_code(&body);
    let message = member(&body, "message").unwrap_or_default();
    (status, shape, message, body)
}

/// A name the documented syntax does not admit is refused by BOTH wires, each in the
/// sentence its own API publishes: the modelled operations state the clause the value
/// missed and quote nothing submitted, the 2009-04-15 API states the whole rule and
/// quotes the value.
#[tokio::test]
async fn a_refused_name_is_refused_by_both_wires_each_in_its_own_sentence() {
    let router = emulator();

    for (case, domain, missed) in rows() {
        let requirement = match missed {
            Missed::Length => length_requirement(),
            Missed::Character => CHARACTER_REQUIREMENT.to_string(),
            Missed::Nothing => continue,
        };

        // The modelled wire: the clause, and nothing the caller sent.
        let (status, shape, stated, body) = modelled_start(&router, &domain).await;
        let expected = modelled_sentence(&requirement);
        assert_eq!(
            (status, shape.as_str()),
            (400, "InvalidParameterValueException"),
            "case {case} on the modelled wire: expected the modelled parameter refusal, got \
             {status} with {body:?}"
        );
        assert_eq!(
            stated, expected,
            "case {case} on the modelled wire: expected {expected:?}, got {stated:?}"
        );
        // Only a value long enough to be more than a fragment of the sentence can be
        // looked for: the sentence itself carries short runs of letters.
        assert!(
            domain.len() < 4 || !stated.contains(&domain),
            "case {case} on the modelled wire: the refusal must quote nothing submitted, got \
             {stated:?}"
        );

        // The 2009-04-15 wire: the whole rule, and the submitted value. Its sentence is
        // the same for both clauses, so what this half shows is that the two wires AGREE
        // on refusing the name — the clause a value missed is observable only on the
        // modelled wire above.
        let (status, code, stated) = refused(
            &router,
            &[
                ("Action", "CreateDomain"),
                ("Version", API_VERSION),
                ("DomainName", domain.as_str()),
            ],
        )
        .await;
        let expected = query_api_sentence(&domain);
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidParameterValue"),
            "case {case} on the 2009-04-15 wire: expected that API's own parameter refusal, \
             got {status} / {code} with {stated:?}"
        );
        assert_eq!(
            stated, expected,
            "case {case} on the 2009-04-15 wire: expected {expected:?}, got {stated:?}"
        );
    }

    // Not one of those calls stored anything, on either wire.
    let listed = ok_call(&router, "ListExports", &json!({})).await;
    assert_eq!(
        summary_arns(&listed),
        Vec::<String>::new(),
        "case after every refusal: a refused start must store no export, got {listed:?}"
    );
    let domains = served(&router, "ListDomains", &[]).await;
    assert!(
        !domains.contains("<DomainName>"),
        "case after every refusal: a refused CreateDomain must store no domain, got {domains}"
    );
}

/// A name the documented syntax ADMITS is admitted by BOTH wires: the 2009-04-15 API
/// creates it and the modelled `StartDomainExport` exports it, so neither surface faults
/// a value the other takes.
#[tokio::test]
async fn an_admitted_name_is_admitted_by_both_wires() {
    let router = emulator();

    for (case, domain, missed) in rows() {
        if missed != Missed::Nothing {
            continue;
        }

        // The 2009-04-15 wire takes it (its `served` asserts the 200 and the envelope).
        served(&router, "CreateDomain", &[("DomainName", domain.as_str())]).await;

        // And the modelled wire exports that very domain, faulting neither its value nor
        // its existence.
        let (status, shape, stated, body) = modelled_start(&router, &domain).await;
        assert_eq!(
            status, 200,
            "case {case} on the modelled wire: a name the syntax admits must be served, got \
             {status} / {shape} with {stated:?}"
        );
        let expected_prefix = format!("arn:aws:sdb:{REGION}:{ACCOUNT}:domain/{domain}/export/");
        assert!(
            member(&body, "exportArn").is_some_and(|arn| arn.starts_with(&expected_prefix)),
            "case {case}: the export must be minted for the domain that was named \
             ({expected_prefix}<id>), got {body:?}"
        );
    }
}
