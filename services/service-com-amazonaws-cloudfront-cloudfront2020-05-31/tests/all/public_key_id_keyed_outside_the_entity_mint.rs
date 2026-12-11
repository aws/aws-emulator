// SPDX-License-Identifier: CC0-1.0

//! What a public key route answers an `Id` drawn from a mint of ANOTHER kind's own — the UUID
//! CloudFront keys its key groups and its policy kinds by — end to end over HTTP.
//!
//! RULE under test: `GetPublicKey`, `GetPublicKeyConfig`, `UpdatePublicKey` and `DeletePublicKey`
//! address their key by an `Id` that is a plain `string` `@httpLabel` with no `@pattern` and no
//! `@length`, and model `AccessDenied` (403) and `NoSuchPublicKey` (404) and no argument error at
//! all (`smithy_query(query="operation",operation="GetPublicKey,GetPublicKeyConfig,\
//! UpdatePublicKey,DeletePublicKey",model_path="services/\
//! service-com-amazonaws-cloudfront-cloudfront2020-05-31/smithy-model/\
//! com-amazonaws-cloudfront-cloudfront2020-05-31.json")`), so ONE code and ONE status cover two
//! conditions and the MESSAGE is what tells them apart. Which sentence that code carries is
//! settled by the SUBMITTED VALUE: the identifier the route reports it cannot READ is the answer
//! to a value written exactly as another kind of this service's ENTITY mint issues its
//! identifiers — that kind's namespace letter over a body of the issued width — and EVERY other
//! value is resolved against the public key store, where the key the account holds none under is
//! the key reported ABSENT. An identifier of a kind keyed OUTSIDE that mint is written under no
//! namespace letter of it, so it rules no kind out and is resolved against the store like any
//! other such value — whatever record of its own kind this account really holds under it, since
//! the records of a kind a route does not address never decide that route's answer.
//!
//! The rows span what the rule generalises over:
//!
//! * the KIND the submitted identifier was issued for, among the kinds keyed outside the entity
//!   mint: a key group of this account, a response headers policy of this account, and the cache
//!   policy AWS PUBLISHES — each read back through its OWN kind's reader in this test, so every
//!   row carries a working identifier of another kind rather than a value written to look like
//!   one;
//! * the PROVENANCE of the value: an identifier this account's own create minted, one AWS
//!   publishes to every account, and one of the same form nobody was ever issued;
//! * the CONTROLS that pin the boundary either side: a live distribution id, written exactly as
//!   the entity mint issues one for another kind and therefore the identifier this route cannot
//!   read, and a value written as a public key's own identifier that was never minted, which is
//!   the key that is absent.
//!
//! Every row is driven through all four operations addressed by a public key `Id`. Both sentences
//! are fixed text, so no row may see its value echoed back, and the key the account really holds
//! is read back afterwards under the version its create handed out: these are reporting calls and
//! refused mutations, so none of them may change what a later caller sees.
//!
//! The wire harness and the create helpers are the crate's own, reused rather than copied.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::{
    ENTITY_ID_PREFIX, ISSUED_ENTITY_ID_LEN, MANAGED_CACHE_POLICIES, PUBLIC_KEY_ID_PREFIX,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::cache_policy_lifecycle::get_policy as get_cache_policy;
use crate::distribution_lifecycle::{call, config, emulator, is_minted_uuid, Answer, API_VERSION};
use crate::key_group_lifecycle::{create_group, get_group, Group};
use crate::public_key_delete::delete_key;
use crate::public_key_lifecycle::{create_key, get_key, pem, Key};
use crate::response_headers_policy_lifecycle::get_policy as get_headers_policy;
use crate::response_headers_policy_refusal_message::create_one as create_headers_policy;
use crate::web_acl_association::create as create_distribution_returning_id;

/// The sentence `NoSuchPublicKey` carries for an `Id` the account holds no key under, written out
/// here rather than read off the crate under test: the WORDING is what these rows are held to.
const NO_SUCH_PUBLIC_KEY: &str = "The specified CloudFront public key does not exist.";

/// The sentence a route reports an identifier it cannot READ with, written out for the same
/// reason.
const UNREADABLE_IDENTIFIER: &str = "Id format is invalid";

/// The caller reference and name every record this suite stands up is created under.
const REFERENCE: &str = "public-key-id-outside-the-mint";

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

/// Assert one refusal: HTTP 404, the one modelled not-found code, the sentence `expected`, and
/// that nothing of the submitted value is echoed back.
fn assert_refusal(answer: &Answer, case: &str, expected: &str, id: &str) {
    assert_eq!(
        answer.status, 404,
        "case {case}: expected HTTP 404, got {} with {}",
        answer.status, answer.raw
    );
    assert_eq!(
        answer.error_code(),
        "NoSuchPublicKey",
        "case {case}: expected NoSuchPublicKey, got {}",
        answer.raw
    );
    let message = answer.root().find_text("Message").unwrap_or_default();
    assert_eq!(
        message, expected,
        "case {case}: expected {expected:?}, got {message:?}"
    );
    assert!(
        !message.contains(id),
        "case {case}: both sentences are fixed text, so the refusal must not echo {id:?}, got \
         {message:?}"
    );
}

/// RULE: an identifier of a kind keyed OUTSIDE this service's entity mint claims no namespace of
/// that mint, so a public key route resolves it against the key store and reports the key that is
/// ABSENT — whether this account really holds that other kind's record under it, AWS publishes it
/// to every account, or nobody was ever issued it. Only a value written exactly as another kind of
/// the entity mint issues its identifiers is the identifier the route reports it cannot READ.
#[tokio::test]
async fn an_identifier_keyed_outside_the_entity_mint_is_resolved_against_the_key_store() {
    let router = emulator();

    // The one key the account holds: the positive control, and the record every refusal below
    // must leave alone.
    let present = Key {
        case: "the one key the account holds".to_string(),
        caller_reference: REFERENCE.to_string(),
        name: REFERENCE.to_string(),
        encoded_key: pem(3, 'O'),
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
    let document = Key {
        comment: Some("never stored".to_string()),
        ..present
    }
    .xml();

    // A key group of this account, over that key: its id comes from a mint of its own.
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

    // A response headers policy of this account: a second kind keyed by a UUID, reached through
    // its own create rather than through a value written to look like one.
    let (headers_policy_id, _) = create_headers_policy(&router, REFERENCE).await;

    // The cache policy AWS PUBLISHES, taken from the crate's own catalog rather than written out:
    // an identifier CloudFront issued that names a record in every account, created by no call of
    // this one.
    let published_policy_id = MANAGED_CACHE_POLICIES
        .first()
        .expect("the catalog of cache policies AWS publishes")
        .id;

    // A live identifier of ANOTHER kind of the ENTITY mint, minted by its own create: the control
    // for the branch that survives, which the value's own form decides.
    let (distribution_id, _) = create_distribution_returning_id(
        &router,
        "the distribution this account holds",
        &config(REFERENCE, REFERENCE).xml(),
    )
    .await;

    // Each identifier of a kind keyed outside the entity mint really resolves through its OWN
    // kind's reader, so the rows below cross working identifiers rather than invented values.
    for (kind, id, answer) in [
        (
            "the key group",
            group_id.as_str(),
            get_group(&router, &group_id).await,
        ),
        (
            "the response headers policy",
            headers_policy_id.as_str(),
            get_headers_policy(&router, &headers_policy_id).await,
        ),
        (
            "the cache policy AWS publishes",
            published_policy_id,
            get_cache_policy(&router, published_policy_id).await,
        ),
    ] {
        assert_eq!(
            answer.status, 200,
            "case {kind} at its own id ({id:?}): expected its own reader to resolve it, got {} \
             with {}",
            answer.status, answer.raw
        );
        assert!(
            is_minted_uuid(id),
            "case {kind}: expected an id drawn from the mint keyed outside the entity mint, got \
             {id:?}"
        );
    }

    // (case, the `Id` submitted, the sentence its characters earn).
    let rows: Vec<(String, String, &str)> = vec![
        (
            "a key group id this account really holds".to_string(),
            group_id.clone(),
            NO_SUCH_PUBLIC_KEY,
        ),
        (
            "a response headers policy id this account really holds".to_string(),
            headers_policy_id.clone(),
            NO_SUCH_PUBLIC_KEY,
        ),
        (
            "the id of a cache policy AWS publishes to every account".to_string(),
            published_policy_id.to_string(),
            NO_SUCH_PUBLIC_KEY,
        ),
        (
            "a UUID of that same form nobody was ever issued".to_string(),
            "9e1a7c30-6b2f-4f55-8c1d-3a0b5d7e9f24".to_string(),
            NO_SUCH_PUBLIC_KEY,
        ),
        (
            "a distribution id this account really holds, of the entity mint".to_string(),
            distribution_id,
            UNREADABLE_IDENTIFIER,
        ),
        (
            "a value of another kind's namespace letter at the issued width, never minted"
                .to_string(),
            format!("{ENTITY_ID_PREFIX}{}", "9".repeat(ISSUED_ENTITY_ID_LEN - 1)),
            UNREADABLE_IDENTIFIER,
        ),
        (
            "a public key's own namespace letter at that width, never minted".to_string(),
            format!(
                "{PUBLIC_KEY_ID_PREFIX}{}",
                "9".repeat(ISSUED_ENTITY_ID_LEN - 1)
            ),
            NO_SUCH_PUBLIC_KEY,
        ),
    ];

    for (case, id, expected) in &rows {
        assert_ne!(
            *id, stored,
            "case {case:?}: the value submitted must not be the id the account holds"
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
            assert_refusal(
                &answer,
                &format!("{operation} with {case} ({id:?})"),
                expected,
                id,
            );
        }
    }

    // The controls: the key the account really holds still answers at its own id under the version
    // its create handed out, and so do the records the crossed rows named.
    let still = get_key(&router, &stored).await;
    assert_eq!(
        still.status, 200,
        "case the held key after every refusal: expected HTTP 200, got {} with {}",
        still.status, still.raw
    );
    assert_eq!(
        still.header("etag"),
        etag,
        "case the held key after every refusal: expected the version its create handed out \
         ({etag:?}), got {:?}",
        still.header("etag")
    );
    for (kind, answer) in [
        ("the key group", get_group(&router, &group_id).await),
        (
            "the response headers policy",
            get_headers_policy(&router, &headers_policy_id).await,
        ),
    ] {
        assert_eq!(
            answer.status, 200,
            "case {kind} after every refusal: expected HTTP 200, got {} with {}",
            answer.status, answer.raw
        );
    }
}
