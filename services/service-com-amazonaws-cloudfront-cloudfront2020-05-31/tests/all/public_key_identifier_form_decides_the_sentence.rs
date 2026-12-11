// SPDX-License-Identifier: CC0-1.0

//! WHICH of the two sentences the one not-found code of the public key surface carries, over
//! identifiers this account really holds for OTHER CloudFront resource kinds and over values
//! nobody was ever issued, end to end over HTTP.
//!
//! RULE under test: `GetPublicKey`, `GetPublicKeyConfig`, `UpdatePublicKey` and `DeletePublicKey`
//! address their key by an `Id` that is a plain `string` `@httpLabel` with no `@pattern` and no
//! `@length`, and model `AccessDenied` (403) and `NoSuchPublicKey` (404) and no argument error at
//! all (`smithy_query(query="operation",operation="GetPublicKey,GetPublicKeyConfig,\
//! UpdatePublicKey,DeletePublicKey")`), so ONE code and ONE status cover two conditions and the
//! MESSAGE is what tells them apart. An identifier CloudFront issued carries the namespace of the
//! kind it was issued for, so what rules a public key out is that the value is written exactly as
//! another kind of the letter mint issues its identifiers — the identifier the route reports it
//! cannot READ. Every other value is resolved against the STORE, because WHICH identifier was ever
//! issued is a property of the store and the width this service mints at is one width CloudFront
//! writes one in rather than the only one, and the key the account holds none under is the key
//! reported ABSENT — including an identifier of a kind keyed OUTSIDE the letter mint, which claims
//! no namespace of it whatever record this account holds under it. Both sentences are fixed text:
//! neither echoes the submitted value.
//!
//! The rows span what the rule generalises over — the form the submitted value is written in, and
//! which kind, if any, really holds a record under it:
//!
//! * identifiers this account REALLY HOLDS for other kinds, each minted by its own create and
//!   read back through its own reader in this test, across the forms this service issues an
//!   identifier in: a key group's UUID, drawn from a mint of its own and so the key that is
//!   absent, and a distribution's entity id and a field-level encryption profile's namespaced
//!   token, each written as its own kind of the letter mint issues one and so unreadable here;
//! * values nobody was ever issued, in every form a caller can write: the public key's own
//!   namespace letter over bodies narrower and wider than the one this test saw minted, that
//!   letter at the issued width, a namespace letter no kind of this service issues an identifier
//!   under, a UUID never minted, a namespace label over an opaque body, the stored id recased, a
//!   hyphenated name and a bare digit.
//!
//! Every row is driven through all four operations addressed by a public key `Id`; the stored key
//! is the positive control, read back before and after, since these are reporting calls and
//! refused mutations and none of them may change what a later caller sees.
//!
//! The wire harness and the create helpers are the crate's own, reused rather than copied.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::PUBLIC_KEY_ID_PREFIX;
use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{call, config, emulator, Answer, API_VERSION};
use crate::field_level_encryption_profile_lifecycle::{get_profile, store_profile};
use crate::key_group_lifecycle::{create_group, get_group, Group};
use crate::public_key_delete::delete_key;
use crate::public_key_lifecycle::{create_key, get_key, pem, Key};
use crate::web_acl_association::create as create_distribution_returning_id;

/// The sentence `NoSuchPublicKey` carries for an `Id` that could have been issued as a public
/// key's and that the account holds no key under, written out here rather than read off the crate
/// under test: the WORDING is what these rows are held to.
const NO_SUCH_PUBLIC_KEY: &str = "The specified CloudFront public key does not exist.";

/// The sentence this service words an identifier it cannot READ with, written out here for the
/// same reason.
const UNREADABLE_IDENTIFIER: &str = "Id format is invalid";

/// The caller reference and name every record this suite stands up is created under.
const REFERENCE: &str = "public-key-identifier-form";

/// `GET /2020-05-31/public-key/{Id}/config` — the second reader of the one stored record.
async fn get_key_config(router: &MultiServiceRouter, id: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("/{API_VERSION}/public-key/{id}/config"),
        None,
        None,
    )
    .await
}

/// `PUT /2020-05-31/public-key/{Id}/config` with the `PublicKeyConfig` document `body`, under the
/// version token `if_match`.
async fn update_key(router: &MultiServiceRouter, id: &str, body: &str, if_match: &str) -> Answer {
    call(
        router,
        "PUT",
        &format!("/{API_VERSION}/public-key/{id}/config"),
        Some(body),
        Some(if_match),
    )
    .await
}

/// Assert the stored key still answers both readers at its own id, under the version token its
/// create handed out: the control that every refusal below answered a value rather than a store
/// this suite broke.
async fn assert_key_survives(router: &MultiServiceRouter, id: &str, etag: &str, stage: &str) {
    let read = get_key(router, id).await;
    assert_eq!(
        read.status, 200,
        "case the stored key {stage}: expected HTTP 200 from GetPublicKey, got {} with {}",
        read.status, read.raw
    );
    assert_eq!(
        read.root().text_at("Id"),
        Some(id),
        "case the stored key {stage}: expected the read to answer at {id:?}, got {}",
        read.raw
    );
    assert_eq!(
        read.header("etag"),
        etag,
        "case the stored key {stage}: expected the version token its create handed out ({etag:?}), \
         got {:?}",
        read.header("etag")
    );
    let document = get_key_config(router, id).await;
    assert_eq!(
        document.status, 200,
        "case the stored key {stage}: expected HTTP 200 from GetPublicKeyConfig, got {} with {}",
        document.status, document.raw
    );
}

/// RULE: every operation addressed by a public key `Id` answers `NoSuchPublicKey` (404) for an
/// `Id` it cannot resolve, under the UNREADABLE-identifier sentence for a value written exactly as
/// another KIND of the letter mint issues its identifiers, and the ABSENT-key sentence for every
/// other value — a record of a kind keyed outside that mint included.
#[tokio::test]
async fn the_form_of_an_unresolved_identifier_decides_the_sentence() {
    let router = emulator();

    // The one key the account holds: the positive control, and the record every refusal below
    // must leave alone.
    let present = Key {
        case: "the one key the account holds".to_string(),
        caller_reference: REFERENCE.to_string(),
        name: REFERENCE.to_string(),
        encoded_key: pem(2, 'F'),
        comment: Some("the key every refusal below must leave alone".to_string()),
    };
    let created = create_key(&router, &present.xml()).await;
    assert_eq!(
        created.status, 201,
        "expected HTTP 201 from CreatePublicKey, got {} with {}",
        created.status, created.raw
    );
    let stored = created.root().text_at("Id").unwrap_or_default().to_string();
    let etag = created.header("etag").to_string();
    let body_width = stored
        .strip_prefix(PUBLIC_KEY_ID_PREFIX)
        .unwrap_or_else(|| panic!("a minted public key id carries its namespace letter: {stored:?}"))
        .chars()
        .count();
    assert!(
        body_width > 1,
        "expected a minted public key id with a body to measure, got {stored:?}"
    );
    assert_key_survives(&router, &stored, &etag, "before any refusal").await;

    // The identifiers other kinds of this account REALLY hold, each minted by its own create and
    // each read back through its own reader, so every crossed row below carries a working
    // identifier of another kind rather than a value written to look like one.
    let group_answer = create_group(
        &router,
        &Group {
            case: "the key group this account holds".to_string(),
            name: REFERENCE.to_string(),
            items: vec![stored.clone()],
            comment: None,
        }
        .xml(),
    )
    .await;
    assert_eq!(
        group_answer.status, 201,
        "expected HTTP 201 from CreateKeyGroup, got {} with {}",
        group_answer.status, group_answer.raw
    );
    let group_id = group_answer
        .root()
        .text_at("Id")
        .unwrap_or_default()
        .to_string();
    let (distribution_id, _) = create_distribution_returning_id(
        &router,
        "the distribution this account holds",
        &config(REFERENCE, REFERENCE).xml(),
    )
    .await;
    let profile_id = store_profile(&router, &format!("{REFERENCE}-profile")).await;

    for (kind, id, answer) in [
        ("the key group", &group_id, get_group(&router, &group_id).await),
        (
            "the field-level encryption profile",
            &profile_id,
            get_profile(&router, &profile_id).await,
        ),
    ] {
        assert_eq!(
            answer.status, 200,
            "case {kind} at its own id ({id:?}): expected its own reader to resolve it, got {} \
             with {}",
            answer.status, answer.raw
        );
    }

    // (case, the `Id` submitted, the sentence the one code carries for it) — the live identifiers
    // of other kinds, then values nobody was ever issued, in every form a caller can write one.
    let rows: Vec<(String, String, &str)> = vec![
        (
            "a key group id this account really holds, drawn as a UUID".to_string(),
            group_id.clone(),
            NO_SUCH_PUBLIC_KEY,
        ),
        (
            "a distribution id this account really holds".to_string(),
            distribution_id,
            UNREADABLE_IDENTIFIER,
        ),
        (
            "a field-level encryption profile id this account really holds".to_string(),
            profile_id.clone(),
            UNREADABLE_IDENTIFIER,
        ),
        (
            "the public key's own letter over a body narrower than the minted width".to_string(),
            format!("{PUBLIC_KEY_ID_PREFIX}{}", "A".repeat(body_width - 1)),
            NO_SUCH_PUBLIC_KEY,
        ),
        (
            "the public key's own letter over a body wider than the minted width".to_string(),
            format!("{PUBLIC_KEY_ID_PREFIX}{}", "A".repeat(body_width + 1)),
            NO_SUCH_PUBLIC_KEY,
        ),
        (
            "the public key's own letter over a body of the minted width, never issued".to_string(),
            format!("{PUBLIC_KEY_ID_PREFIX}{}", "A".repeat(body_width)),
            NO_SUCH_PUBLIC_KEY,
        ),
        (
            "a letter no kind of this service issues an identifier under".to_string(),
            format!("W{}", "7".repeat(body_width)),
            NO_SUCH_PUBLIC_KEY,
        ),
        (
            "a UUID nobody minted".to_string(),
            "00000000-0000-0000-0000-000000000000".to_string(),
            NO_SUCH_PUBLIC_KEY,
        ),
        (
            "a namespace label over an opaque body no record is held under".to_string(),
            "dt_3JO1OQa51Jb3BZh7XQh6pbvF3Wa".to_string(),
            NO_SUCH_PUBLIC_KEY,
        ),
        (
            "the stored id in lower case".to_string(),
            stored.to_lowercase(),
            NO_SUCH_PUBLIC_KEY,
        ),
        (
            "a hyphenated name, as a caller names a resource of its own".to_string(),
            format!("{REFERENCE}-absent"),
            NO_SUCH_PUBLIC_KEY,
        ),
        ("a bare digit".to_string(), "5".to_string(), NO_SUCH_PUBLIC_KEY),
    ];

    let document = Key {
        comment: Some("never stored".to_string()),
        ..present.clone()
    }
    .xml();

    for (case, id, expected) in &rows {
        assert_ne!(
            *id, stored,
            "case {case:?}: the value submitted must not be the id the store holds"
        );
        for (operation, answer) in [
            ("GetPublicKey", get_key(&router, id).await),
            ("GetPublicKeyConfig", get_key_config(&router, id).await),
            (
                "UpdatePublicKey",
                update_key(&router, id, &document, &etag).await,
            ),
            (
                "DeletePublicKey",
                delete_key(&router, id, Some(&etag)).await,
            ),
        ] {
            assert_eq!(
                answer.status, 404,
                "case {case:?} ({operation}, Id {id:?}): expected HTTP 404, got {} with {}",
                answer.status, answer.raw
            );
            assert_eq!(
                answer.error_code(),
                "NoSuchPublicKey",
                "case {case:?} ({operation}, Id {id:?}): expected NoSuchPublicKey, got {}",
                answer.raw
            );
            let message = answer.root().find_text("Message").unwrap_or_default();
            assert_eq!(
                message, *expected,
                "case {case:?} ({operation}, Id {id:?}): expected {expected:?}, got {message:?}"
            );
            assert!(
                !message.contains(id.as_str()),
                "case {case:?} ({operation}): both sentences are fixed text, so the refusal must \
                 not echo the Id, got {message:?}"
            );
        }
    }

    // The controls: the key the account really holds still answers both readers under its own
    // version token, and the records the crossed rows named are still served by their own kinds'
    // readers — not one of those refusals changed what a later caller sees.
    assert_key_survives(&router, &stored, &etag, "after every refusal").await;
    let group = get_group(&router, &group_id).await;
    assert_eq!(
        group.status, 200,
        "case the key group after every refusal: expected HTTP 200, got {} with {}",
        group.status, group.raw
    );
    let profile = get_profile(&router, &profile_id).await;
    assert_eq!(
        profile.status, 200,
        "case the profile after every refusal: expected HTTP 200, got {} with {}",
        profile.status, profile.raw
    );
}
