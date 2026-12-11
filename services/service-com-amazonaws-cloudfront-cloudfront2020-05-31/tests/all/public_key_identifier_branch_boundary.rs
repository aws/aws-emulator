// SPDX-License-Identifier: CC0-1.0

//! WHERE the boundary between the two sentences the one public key not-found code carries lies,
//! end to end over HTTP.
//!
//! RULE under test: `GetPublicKey`, `GetPublicKeyConfig`, `UpdatePublicKey` and `DeletePublicKey`
//! model one 404 code for an `Id` they cannot resolve — `NoSuchPublicKey`, beside `AccessDenied`,
//! and no argument error at all
//! (`smithy_query(query="operation",operation="GetPublicKey,GetPublicKeyConfig,UpdatePublicKey,\
//! DeletePublicKey",model_path="services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/\
//! smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json")` reports exactly those, over
//! an `Id` that is a plain `string` `@httpLabel` with NO `@pattern` and NO `@length`) — so one
//! code and one status carry two sentences and the MESSAGE is the whole of what tells them apart.
//! An identifier CloudFront issued names exactly ONE record, so the identifier a route reports it
//! cannot READ is the answer to a value that was issued for ANOTHER kind, and nothing else: every
//! other value is carried through to the store, whatever WIDTH, alphabet or namespace it is
//! written in, and the key the account holds none under is the key reported ABSENT. The width this
//! service mints an identifier at is one width CloudFront writes one in rather than the only one,
//! and WHICH identifier was ever issued is a property of the STORE.
//!
//! What this suite adds to the sibling tables
//! ([`crate::public_key_identifier_form_decides_the_sentence`],
//! [`crate::public_key_id_form_boundary`]) is the boundary itself, read twice over ONE value: the
//! id of a key group this account really holds is the identifier the route cannot read, and the
//! SAME id, once that group is deleted and the account holds no record under it, is the key that
//! is absent. Nothing about the value changed between the two reads, so the sentence is decided by
//! the records this account holds rather than by the characters submitted.
//!
//! The rows of the absent half span what the rule generalises over — how a value that names no
//! record of any kind can be written: the public key's own namespace letter over a body at the
//! issued width, one character short of it, one past it and none at all, a letter no kind of this
//! service issues an identifier under at two widths, the stored id recased, a hyphenated name, a
//! UUID nobody was issued, a namespace label over an opaque body, and a bare digit. Each is driven
//! through all four operations addressed by a public key `Id`, and the key the account really
//! holds is read back afterwards: these are reporting calls and refused mutations, so none of them
//! may change what a later caller sees.
//!
//! The wire harness and the create helpers are the crate's own, reused rather than copied.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::{
    MANAGED_CACHE_POLICIES, PUBLIC_KEY_ID_PREFIX,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{call, emulator, Answer, API_VERSION};
use crate::key_group_lifecycle::{create_group, get_group, Group};
use crate::public_key_delete::delete_key;
use crate::public_key_lifecycle::{create_key, get_key, pem, Key};

/// The sentence `NoSuchPublicKey` carries for an `Id` the account holds no key under, written out
/// here rather than read off the crate under test: the WORDING is what these rows are held to.
const NO_SUCH_PUBLIC_KEY: &str = "The specified CloudFront public key does not exist.";

/// The sentence a route reports an identifier it cannot READ with, written out for the same
/// reason.
const UNREADABLE_IDENTIFIER: &str = "Id format is invalid";

/// The caller reference and name every record this suite stands up is created under.
const REFERENCE: &str = "public-key-branch-boundary";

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

/// `DELETE /2020-05-31/key-group/{Id}` under the version token `if_match` — how the account stops
/// holding the record the crossed id names.
async fn delete_group(router: &MultiServiceRouter, id: &str, if_match: &str) -> Answer {
    call(
        router,
        "DELETE",
        &format!("/{API_VERSION}/key-group/{id}"),
        None,
        Some(if_match),
    )
    .await
}

/// The key this account holds and the document a refused update submits.
struct Held {
    id: String,
    etag: String,
    document: String,
}

/// Address `id` through every operation addressed by a public key `Id`.
async fn address(router: &MultiServiceRouter, id: &str, held: &Held) -> Vec<(&'static str, Answer)> {
    vec![
        ("GetPublicKey", get_key(router, id).await),
        ("GetPublicKeyConfig", get_key_config(router, id).await),
        (
            "UpdatePublicKey",
            update_key(router, id, &held.document, &held.etag).await,
        ),
        (
            "DeletePublicKey",
            delete_key(router, id, Some(&held.etag)).await,
        ),
    ]
}

/// Assert `answer` is the one 404 code under `expected`, echoing nothing of `id`.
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

/// Upload the one key this account holds.
async fn hold(router: &MultiServiceRouter) -> Held {
    let key = Key {
        case: "the one key the account holds".to_string(),
        caller_reference: REFERENCE.to_string(),
        name: REFERENCE.to_string(),
        encoded_key: pem(3, 'B'),
        comment: Some("the key every refusal below must leave alone".to_string()),
    };
    let created = create_key(router, &key.xml()).await;
    assert_eq!(
        created.status, 201,
        "expected HTTP 201 from CreatePublicKey, got {} with {}",
        created.status, created.raw
    );
    let id = created.root().text_at("Id").unwrap_or_default().to_string();
    let etag = created.header("etag").to_string();
    Held {
        id,
        etag,
        document: Key {
            comment: Some("never stored".to_string()),
            ..key
        }
        .xml(),
    }
}

/// Read the key back at its own id, under the version its create handed out: the control that
/// every refusal answered a value rather than a store this suite broke.
async fn assert_key_survives(router: &MultiServiceRouter, held: &Held, stage: &str) {
    let read = get_key(router, &held.id).await;
    assert_eq!(
        read.status, 200,
        "case the held key {stage}: expected HTTP 200 from GetPublicKey, got {} with {}",
        read.status, read.raw
    );
    assert_eq!(
        read.root().text_at("Id"),
        Some(held.id.as_str()),
        "case the held key {stage}: expected the read to answer at {:?}, got {}",
        held.id,
        read.raw
    );
    assert_eq!(
        read.header("etag"),
        held.etag,
        "case the held key {stage}: expected the version its create handed out ({:?}), got {:?}",
        held.etag,
        read.header("etag")
    );
}

/// RULE: a value this account holds no record of any kind under is the key reported ABSENT on all
/// four routes, whatever width, alphabet or namespace it is written in.
#[tokio::test]
async fn a_value_naming_no_record_is_the_key_that_is_absent() {
    let router = emulator();
    let held = hold(&router).await;
    let body_width = held
        .id
        .strip_prefix(PUBLIC_KEY_ID_PREFIX)
        .unwrap_or_else(|| panic!("a minted public key id carries its namespace letter: {:?}", held.id))
        .chars()
        .count();
    assert!(
        body_width > 2,
        "expected a minted id with a body to measure, got {:?}",
        held.id
    );

    // (case, the `Id` submitted) — every way a value that names nothing can be written. The
    // widths are read off the id this account's own create minted rather than written out here.
    let rows: Vec<(String, String)> = vec![
        (
            "this kind's letter over a body of the issued width, never minted".to_string(),
            format!("{PUBLIC_KEY_ID_PREFIX}{}", "A".repeat(body_width)),
        ),
        (
            "this kind's letter over a body one character short of the issued width".to_string(),
            format!("{PUBLIC_KEY_ID_PREFIX}{}", "A".repeat(body_width - 1)),
        ),
        (
            "this kind's letter over a body one character past the issued width".to_string(),
            format!("{PUBLIC_KEY_ID_PREFIX}{}", "A".repeat(body_width + 1)),
        ),
        (
            "this kind's letter with no body at all".to_string(),
            PUBLIC_KEY_ID_PREFIX.to_string(),
        ),
        (
            "a letter no kind of this service issues an identifier under, at the issued width"
                .to_string(),
            format!("W{}", "7".repeat(body_width)),
        ),
        (
            "that same letter over a body far wider than the issued width".to_string(),
            format!("W{}", "7".repeat(body_width * 3)),
        ),
        ("the held id in lower case".to_string(), held.id.to_lowercase()),
        (
            "a hyphenated name, as a caller names a resource of its own".to_string(),
            format!("{REFERENCE}-absent"),
        ),
        (
            "a UUID nobody was issued".to_string(),
            "11111111-2222-3333-4444-555555555555".to_string(),
        ),
        (
            "a namespace label over an opaque body nobody was issued".to_string(),
            "dt_2YS1aQb41Kc3CZi8YRi7qcwG4Xb".to_string(),
        ),
        ("a bare digit".to_string(), "8".to_string()),
    ];

    for (case, id) in &rows {
        assert_ne!(
            *id, held.id,
            "case {case:?}: the value submitted must not be the id the account holds"
        );
        for (operation, answer) in address(&router, id, &held).await {
            assert_refusal(
                &answer,
                &format!("{operation} with {case} ({id:?})"),
                NO_SUCH_PUBLIC_KEY,
                id,
            );
        }
    }

    assert_key_survives(&router, &held, "after every refusal").await;
}

/// RULE, read twice over ONE value: the id of a record this account holds of ANOTHER kind is the
/// identifier the route cannot READ, and the same id, once that record is gone, is the key that is
/// ABSENT — so the sentence follows the records this account holds, not the characters submitted.
/// The identifier of a policy AWS PUBLISHES is read the same way: it names that policy in every
/// account, so no call of this one has to create anything for it to be unreadable here.
#[tokio::test]
async fn the_same_id_crosses_kinds_only_while_the_other_record_is_held() {
    let router = emulator();
    let held = hold(&router).await;

    // A key group over that key: its id comes from a mint of its own (a UUID), so nothing about
    // the value itself says which kind issued it — only this account's records do.
    let created_group = create_group(
        &router,
        &Group {
            case: "the key group this account holds".to_string(),
            name: REFERENCE.to_string(),
            items: vec![held.id.clone()],
            comment: None,
        }
        .xml(),
    )
    .await;
    assert_eq!(
        created_group.status, 201,
        "expected HTTP 201 from CreateKeyGroup, got {} with {}",
        created_group.status, created_group.raw
    );
    let crossed = created_group
        .root()
        .text_at("Id")
        .unwrap_or_default()
        .to_string();
    let group_etag = created_group.header("etag").to_string();
    let resolved = get_group(&router, &crossed).await;
    assert_eq!(
        resolved.status, 200,
        "case the key group at its own id ({crossed:?}): expected its own reader to resolve it, \
         got {} with {}",
        resolved.status, resolved.raw
    );

    // While the group is held, the value NAMES that record, so no public key could ever have
    // answered to it.
    for (operation, answer) in address(&router, &crossed, &held).await {
        assert_refusal(
            &answer,
            &format!("{operation} with the id of a held key group ({crossed:?})"),
            UNREADABLE_IDENTIFIER,
            &crossed,
        );
    }

    // The same reading, for a record this ACCOUNT created nothing of: the identifier AWS
    // publishes for a managed cache policy names that policy in every account, so a public key
    // route cannot read it either. Taken from the crate's own catalog rather than written out.
    let published = MANAGED_CACHE_POLICIES
        .first()
        .expect("the catalog of policies AWS publishes")
        .id;
    for (operation, answer) in address(&router, published, &held).await {
        assert_refusal(
            &answer,
            &format!("{operation} with the id of a policy AWS publishes ({published:?})"),
            UNREADABLE_IDENTIFIER,
            published,
        );
    }

    let removed = delete_group(&router, &crossed, &group_etag).await;
    assert_eq!(
        removed.status, 204,
        "expected HTTP 204 from DeleteKeyGroup, got {} with {}",
        removed.status, removed.raw
    );
    assert_eq!(
        get_group(&router, &crossed).await.status,
        404,
        "case the deleted key group: expected its own reader to stop resolving it"
    );

    // The identical value, now naming no record of any kind: the key is simply not there.
    for (operation, answer) in address(&router, &crossed, &held).await {
        assert_refusal(
            &answer,
            &format!("{operation} with the id of a deleted key group ({crossed:?})"),
            NO_SUCH_PUBLIC_KEY,
            &crossed,
        );
    }

    assert_key_survives(&router, &held, "after both halves of the boundary").await;
}
