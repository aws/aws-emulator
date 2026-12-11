// SPDX-License-Identifier: CC0-1.0

//! The unit tests of the records, predicates and message producers this service's state
//! holds. The end-to-end behaviour of every operation over that state is pinned by the
//! crate's own `tests/all/` suites; what is tested here is the state module's own
//! vocabulary.

use super::*;
use crate::ops::types::{Aliases, Origin, Origins};

/// The one producer of the identifier-shape sentence and the `&'static str` form the
/// test suites assert cannot drift apart: both spell the same text for `Id`, and the
/// producer spells it for any other member name the same way.
#[test]
fn id_format_invalid_message_matches_the_constant_form() {
    assert_eq!(
        id_format_invalid_message("Id"),
        RESPONSE_HEADERS_POLICY_ID_FORMAT_MESSAGE,
        "case Id: expected the constant form {RESPONSE_HEADERS_POLICY_ID_FORMAT_MESSAGE:?}, \
             got {:?}",
        id_format_invalid_message("Id")
    );
    assert_eq!(
        id_format_invalid_message("DistributionTenantId"),
        "DistributionTenantId format is invalid",
        "case DistributionTenantId: expected the member's own sentence, got {:?}",
        id_format_invalid_message("DistributionTenantId")
    );
}

/// The one producer of the out-of-range sentence and the `&'static str` form a port outside
/// the range an origin is reached on is refused with cannot drift apart: both spell the same
/// text, and the producer spells it for any other parameter name the same way.
#[test]
fn parameter_out_of_range_message_matches_the_constant_form() {
    assert_eq!(
        parameter_out_of_range_message("origin port"),
        ORIGIN_PORT_OUT_OF_RANGE_MESSAGE,
        "case origin port: expected the constant form {ORIGIN_PORT_OUT_OF_RANGE_MESSAGE:?}, \
         got {:?}",
        parameter_out_of_range_message("origin port")
    );
    assert_eq!(
        parameter_out_of_range_message("ErrorCachingMinTTL"),
        "The parameter ErrorCachingMinTTL is not within allowed range.",
        "case ErrorCachingMinTTL: expected the member's own sentence, got {:?}",
        parameter_out_of_range_message("ErrorCachingMinTTL")
    );
}

/// Each MINT's predicate admits exactly what this service mints for that kind — the
/// resume points a listing issues are its own ids — while the form an operation
/// ADDRESSES a resource with ([`is_namespaced_resource_id`]) admits every namespace an
/// opaque id is written under, whatever label, width and alphabet it takes, and nothing
/// that carries no namespace at all.
#[test]
fn an_id_predicate_admits_only_the_shape_its_mint_renders() {
    let mut state = ComAmazonawsCloudfrontCloudfront20200531State::default();
    for _ in 0..100 {
        let list = state.allocate_anycast_ip_list_id();
        assert!(
            is_namespaced_resource_id(&list),
            "case allocate_anycast_ip_list_id: expected {list:?} to be an addressable id"
        );
        assert!(
            !is_namespaced_resource_id(&list.to_uppercase()),
            "case upper-cased: expected {list:?} upper-cased not to be an addressable id, \
                 since a namespace label is lowercase"
        );
        assert!(
            is_namespaced_resource_id(&list[..list.len() - 1]),
            "case one digit short: expected {list:?} truncated to still be an addressable id, \
                 since the width is one observed id's rather than the rule"
        );

        let tenant = state.allocate_distribution_tenant_id();
        assert!(
            is_distribution_tenant_id(&tenant),
            "case allocate_distribution_tenant_id: expected {tenant:?} to be a tenant id"
        );
        assert!(
            !is_distribution_tenant_id(&format!("{tenant}-")),
            "case outside the alphabet: expected {tenant:?} with a separator appended not to \
                 be a tenant id, since an opaque body carries none"
        );
        assert!(
            is_namespaced_resource_id(&tenant)
                && is_namespaced_resource_id(&tenant.to_lowercase()),
            "case addressing {tenant:?}: expected both cases of the body to be addressable, \
                 since the body's alphabet is this mint's rather than the rule"
        );

        let group = state.allocate_key_group_id();
        assert!(
            is_key_group_id(&group),
            "case allocate_key_group_id: expected {group:?} to be a key group id"
        );
        assert!(
            !is_key_group_id(&group.to_uppercase()),
            "case upper-cased: expected {group:?} upper-cased not to be a key group id"
        );

        let policy = state.allocate_continuous_deployment_policy_id();
        assert!(
            is_continuous_deployment_policy_id(&policy),
            "case allocate_continuous_deployment_policy_id: expected {policy:?} to be a \
                 policy id"
        );
    }

    // Across the kinds: no id of one kind is read as an id of another, and no bare word
    // is read as an id at all.
    for value in ["EDFDVBD6EXAMPLE", "nope", "-", ""] {
        assert!(
            !is_namespaced_resource_id(value),
            "case {value:?}: expected it not to be an addressable namespaced id"
        );
        assert!(
            !is_distribution_tenant_id(value),
            "case {value:?}: expected it not to be a distribution tenant id"
        );
        assert!(
            !is_key_group_id(value),
            "case {value:?}: expected it not to be a key group id"
        );
    }

    // The addressable form spans the namespaces CloudFront writes an opaque id under:
    // another label, another body width, another body alphabet and another separator are
    // each an id the store decides on.
    for value in [
        "dt_3JO1OQa51Jb3BZh7XQh6pbvF3Wa",
        "aip_1A2B3C4D5E6F7G8H9J0K1L",
        "ipl-notaminted-id",
        "cg_ZZZZZZZZZZZZZ",
        "zz_0",
    ] {
        assert!(
            is_namespaced_resource_id(value),
            "case {value:?}: expected a namespaced id to be addressable"
        );
    }

    // And it refuses what carries no namespace: no separator at all, an empty or
    // over-long label, an upper-case label, a body that is empty or outside the
    // identifier alphabet.
    let grossly_malformed = "A".repeat(512);
    for value in [
        grossly_malformed.as_str(),
        "iplist0123456789",
        "-ipl-0",
        "present-list",
        "IPL-0123456789abcdef0",
        "dt_",
        "dt_token with a space",
        "f9a6a0b4-8d39-4a1e-9f67-1b0f7f5d2c3e",
    ] {
        assert!(
            !is_namespaced_resource_id(value),
            "case {value:?}: expected a value of no namespace not to be addressable"
        );
    }
}

/// WHICH of the two sentences the ONE not-found code of the public key routes carries, decided by
/// the value the submitted `Id` is written as
/// ([`ComAmazonawsCloudfrontCloudfront20200531State::unresolved_public_key_id`]).
///
/// `GetPublicKey`, `GetPublicKeyConfig`, `UpdatePublicKey` and `DeletePublicKey` address their
/// key by an `Id` that is a plain `string` `@httpLabel` with no `@pattern` and no `@length`, and
/// model `AccessDenied` (403) and `NoSuchPublicKey` (404) and no argument error at all
/// (`smithy_query(query="operation",operation="GetPublicKey,GetPublicKeyConfig,UpdatePublicKey,\
/// DeletePublicKey",model_path="services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/\
/// smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json")`), so one code and one
/// status cover two conditions and the MESSAGE separates them. This kind is minted under a
/// namespace letter of its OWN, so the SUBMITTED VALUE settles by itself whether a public key
/// could ever have answered to it: the identifier the route reports it cannot READ is the answer
/// to a value written exactly as another kind of this mint issues its identifiers — that kind's
/// namespace letter over a body of the issued width — and EVERY other value is carried through to
/// the store, where the key the account holds none under is the key reported ABSENT. The width
/// this service mints a public key id at, the alphabet a value is written in, and what records of
/// OTHER kinds this account happens to hold are no part of that reading: none of them says which
/// kind could have answered to the value. Both sentences are fixed text, so neither echoes the
/// submitted value.
///
/// The rows span what the rule generalises over — which kind, if any, the value was written as the
/// identifier of. Every crossed-kind row is drawn from this crate's OWN allocators rather than
/// written out, so the table follows the mint instead of restating it: each kind of the shared
/// `prefix` + body mint, whose form alone says it was issued for that kind, and a kind keyed
/// OUTSIDE that mint (by a UUID), both as a record this account really holds and as a value nobody
/// was issued, since a value drawn from no namespace of the mint rules no kind out either way. The
/// hand-written rows span the public key's own namespace letter at the issued width and at widths
/// either side of it, a letter no kind of this service issues an identifier under at three
/// widths, and values outside the identifier alphabet altogether.
///
/// The end-to-end answers of all four routes over the same rule are pinned by the crate's
/// `public_key_identifier_form_decides_the_sentence` suite; what is pinned here is the selector
/// both branches come from.
#[test]
fn a_public_key_path_identifier_decides_which_sentence_the_one_code_carries() {
    /// The sentence the one code carries for an `Id` that could have been issued as a public
    /// key's and that the account holds no key under, written out rather than read off the
    /// producer: the WORDING is what these rows are held to.
    const ABSENT_KEY: &str = "The specified CloudFront public key does not exist.";
    /// The sentence it carries for an identifier the route cannot read, for the same reason.
    const UNREADABLE_IDENTIFIER: &str = "Id format is invalid";

    let mut state = ComAmazonawsCloudfrontCloudfront20200531State::default();

    // The identifiers of every kind this service mints, taken from the allocators themselves.
    let minted_key = state.allocate_public_key_id();
    let body_width = minted_key
        .strip_prefix(PUBLIC_KEY_ID_PREFIX)
        .unwrap_or_else(|| panic!("a minted public key id carries its namespace letter: {minted_key:?}"))
        .chars()
        .count();
    // The kinds of the SHARED mint: the value's own form says it was issued for one of them,
    // whether or not this account holds the record.
    let crossed: Vec<(&str, String)> = vec![
        ("a distribution id", state.allocate_distribution_id()),
        (
            "a streaming distribution id",
            state.allocate_streaming_distribution_id(),
        ),
        (
            "an origin access identity id",
            state.allocate_origin_access_identity_id(),
        ),
        (
            "an origin access control id",
            state.allocate_origin_access_control_id(),
        ),
        (
            "a field-level encryption profile id",
            state.allocate_field_level_encryption_profile_id(),
        ),
        (
            "a field-level encryption configuration id",
            state.allocate_field_level_encryption_config_id(),
        ),
    ];
    // A kind keyed OUTSIDE that mint: a key group's id is a UUID, drawn from no namespace of the
    // mint, so nothing about the value ties it to a kind — whether or not this account really
    // holds the group under it, no public key answers to it and the key is the one reported
    // ABSENT.
    let held_group_id = state.allocate_key_group_id();
    let group_etag = state.next_etag();
    state.key_groups.insert(
        held_group_id.clone(),
        StoredKeyGroup {
            id: held_group_id.clone(),
            config: crate::ops::types::KeyGroupConfig {
                name: "the key group this account holds".to_string(),
                items: vec![minted_key.clone()],
                comment: None,
            },
            last_modified_time: SystemTime::UNIX_EPOCH,
            etag: group_etag,
        },
    );
    // The same form, never issued.
    let unheld_uuid = state.allocate_key_group_id();

    // (case, the `Id` submitted, the sentence the one code carries for it).
    let mut rows: Vec<(String, String, &str)> = vec![
        (
            "the public key's own letter over a body of the issued width, never issued".to_string(),
            minted_key.clone(),
            ABSENT_KEY,
        ),
        (
            "the public key's own letter over a body narrower than the issued width".to_string(),
            format!("{PUBLIC_KEY_ID_PREFIX}{}", "A".repeat(body_width - 1)),
            ABSENT_KEY,
        ),
        (
            "the public key's own letter over a body wider than the issued width".to_string(),
            format!("{PUBLIC_KEY_ID_PREFIX}{}", "A".repeat(body_width + 1)),
            ABSENT_KEY,
        ),
        (
            "the public key's own letter with no body at all".to_string(),
            PUBLIC_KEY_ID_PREFIX.to_string(),
            ABSENT_KEY,
        ),
        (
            "a letter no kind of this service issues an identifier under, at the issued width"
                .to_string(),
            format!("W{}", "7".repeat(body_width)),
            ABSENT_KEY,
        ),
        (
            "that same letter over a one-character body".to_string(),
            "W7".to_string(),
            ABSENT_KEY,
        ),
        (
            "that same letter over a body far wider than the issued width".to_string(),
            format!("W{}", "7".repeat(body_width * 4)),
            ABSENT_KEY,
        ),
        ("a bare digit".to_string(), "5".to_string(), ABSENT_KEY),
        (
            "the minted id in lower case".to_string(),
            minted_key.to_lowercase(),
            ABSENT_KEY,
        ),
        (
            "a hyphenated name, as a caller names a resource of its own".to_string(),
            "a-public-key-of-my-own".to_string(),
            ABSENT_KEY,
        ),
        (
            "a value of the identifier alphabet around a separator".to_string(),
            format!("K_{}", "A".repeat(body_width - 1)),
            ABSENT_KEY,
        ),
        (
            "no identifier at all".to_string(),
            String::new(),
            ABSENT_KEY,
        ),
        (
            "a key group id this account really holds, drawn as a UUID".to_string(),
            held_group_id.clone(),
            ABSENT_KEY,
        ),
        (
            "a UUID of that same form this account holds no record under".to_string(),
            unheld_uuid,
            ABSENT_KEY,
        ),
    ];
    rows.extend(crossed.into_iter().map(|(kind, id)| {
        (
            format!("{kind} of this service's own mint"),
            id,
            UNREADABLE_IDENTIFIER,
        )
    }));

    for (case, id, expected) in &rows {
        let refusal = state.unresolved_public_key_id(id);
        let message = refusal.message.clone().unwrap_or_default();
        assert_eq!(
            message, *expected,
            "case {case:?} (Id {id:?}): expected {expected:?}, got {message:?}"
        );
        assert!(
            id.is_empty() || !message.contains(id.as_str()),
            "case {case:?}: both sentences are fixed text, so the refusal must not echo the Id, \
             got {message:?}"
        );
    }

    // The absent-key branch is the STORE's answer, so the sentence the route words it with is the
    // one this service states for that condition — the same text whichever value reached it.
    assert_eq!(
        no_such_public_key().message.as_deref(),
        Some(ABSENT_KEY),
        "case the absent-key sentence: expected {ABSENT_KEY:?}, got {:?}",
        no_such_public_key().message
    );
}

/// The mint never repeats a token: distinct counter values render distinctly, which
/// is what makes two creates two distributions and every mutation a fresh version.
#[test]
fn minted_tokens_are_distinct() {
    let mut state = ComAmazonawsCloudfrontCloudfront20200531State::default();
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..1_000 {
        let id = state.allocate_distribution_id();
        assert!(
            is_distribution_id(&id),
            "case allocate_distribution_id: expected an `E`+13 id, got {id:?}"
        );
        assert!(seen.insert(id.clone()), "case {id:?}: the mint repeated a token");
        let etag = state.next_etag();
        assert!(
            is_version_token(&etag),
            "case next_etag: expected an `E`+13 version token, got {etag:?}"
        );
        assert!(seen.insert(etag.clone()), "case {etag:?}: the mint repeated a token");
    }
}

/// A minted key value store id is a UUID and never repeats: the id is the resource
/// part of the store's ARN, which is how the data plane addresses one store.
#[test]
fn minted_key_value_store_ids_are_distinct_uuids() {
    let mut state = ComAmazonawsCloudfrontCloudfront20200531State::default();
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..1_000 {
        let id = state.allocate_key_value_store_id();
        let widths: Vec<usize> = id.split('-').map(str::len).collect();
        assert_eq!(
            widths,
            vec![8, 4, 4, 4, 12],
            "case allocate_key_value_store_id: expected 8-4-4-4-12 groups, got {id:?}"
        );
        assert!(
            id.bytes()
                .all(|b| b == b'-' || (b.is_ascii_hexdigit() && !b.is_ascii_uppercase())),
            "case allocate_key_value_store_id: expected lowercase hex, got {id:?}"
        );
        assert!(seen.insert(id.clone()), "case {id:?}: the mint repeated an id");
    }
}

/// A minted request id has the shape an AWS request id takes and names ONE response:
/// the envelope's whole requirement is that a failure can be correlated, so two
/// responses must never carry the same id.
#[test]
fn minted_request_ids_are_distinct_and_shaped() {
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..10_000 {
        let id = new_request_id();
        let widths: Vec<usize> = id.split('-').map(str::len).collect();
        assert_eq!(
            widths,
            vec![8, 4, 4, 4, 12],
            "case new_request_id: expected 8-4-4-4-12 groups, got {id:?}"
        );
        assert!(
            id.bytes()
                .all(|b| b == b'-' || (b.is_ascii_hexdigit() && !b.is_ascii_uppercase())),
            "case new_request_id: expected lowercase hex, got {id:?}"
        );
        assert!(seen.insert(id.clone()), "case {id:?}: the mint repeated a request id");
    }
}

/// An `If-Match` is current, stale or not a version at all — and nothing else.
#[test]
fn if_match_classifies_every_header_form() {
    let current = "E2QWRUHAPOMQZL";
    let cases: &[(Option<&str>, IfMatch)] = &[
        (None, IfMatch::Invalid),
        (Some(""), IfMatch::Invalid),
        (Some("not-a-version"), IfMatch::Invalid),
        (Some("E2QWRUHAPOMQZ"), IfMatch::Invalid),
        (Some(current), IfMatch::Current),
        (Some("\"E2QWRUHAPOMQZL\""), IfMatch::Current),
        (Some("E3QWRUHAPOMQZL"), IfMatch::Stale),
    ];
    for (header, expected) in cases {
        let actual = check_if_match(current, *header);
        assert_eq!(
            actual, *expected,
            "case If-Match={header:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

/// A configuration a client could submit, as the baseline the cases below differ
/// from one member at a time.
fn a_config() -> DistributionConfig {
    DistributionConfig {
        caller_reference: "ref-baseline".to_string(),
        comment: "the baseline".to_string(),
        enabled: true,
        origins: Origins {
            quantity: 1,
            items: vec![Origin {
                id: "primary".to_string(),
                domain_name: "origin.example.com".to_string(),
                ..Origin::default()
            }],
        },
        default_cache_behavior: DefaultCacheBehavior {
            target_origin_id: "primary".to_string(),
            viewer_protocol_policy: "allow-all".to_string(),
            ..DefaultCacheBehavior::default()
        },
        ..DistributionConfig::default()
    }
}

/// [`same_config`] separates exactly the configurations that differ, over every kind
/// of member a `DistributionConfig` carries: a required scalar, the `@sensitive`
/// `Comment`, a boolean, an optional scalar the baseline leaves out, a nested
/// structure, and a list wrapper's `Quantity` and `Items`.
///
/// This is what the create path's idempotency rests on: a comparison that could not
/// see one of these members would answer a second, DIFFERENT configuration with the
/// first distribution instead of the modelled conflict.
#[test]
fn same_config_separates_configurations_that_differ() {
    let baseline = a_config();
    assert!(
        same_config(&baseline, &a_config()),
        "case identical: expected two equal configurations to compare the same"
    );

    let mut differing: Vec<(&str, DistributionConfig)> = Vec::new();
    differing.push((
        "caller-reference",
        DistributionConfig {
            caller_reference: "ref-other".to_string(),
            ..a_config()
        },
    ));
    differing.push((
        "sensitive-comment",
        DistributionConfig {
            comment: "a different comment".to_string(),
            ..a_config()
        },
    ));
    differing.push((
        "empty-comment",
        DistributionConfig {
            comment: String::new(),
            ..a_config()
        },
    ));
    differing.push((
        "enabled",
        DistributionConfig {
            enabled: false,
            ..a_config()
        },
    ));
    differing.push((
        "optional-scalar-named",
        DistributionConfig {
            price_class: Some(DEFAULT_PRICE_CLASS.to_string()),
            ..a_config()
        },
    ));
    differing.push((
        "nested-structure",
        DistributionConfig {
            default_cache_behavior: DefaultCacheBehavior {
                viewer_protocol_policy: "https-only".to_string(),
                ..a_config().default_cache_behavior
            },
            ..a_config()
        },
    ));
    differing.push((
        "list-wrapper-items",
        DistributionConfig {
            origins: Origins {
                quantity: 1,
                items: vec![Origin {
                    id: "primary".to_string(),
                    domain_name: "other.example.com".to_string(),
                    ..Origin::default()
                }],
            },
            ..a_config()
        },
    ));
    differing.push((
        "list-wrapper-quantity",
        DistributionConfig {
            origins: Origins {
                quantity: 2,
                ..a_config().origins
            },
            ..a_config()
        },
    ));
    differing.push((
        "absent-wrapper-becomes-empty",
        DistributionConfig {
            aliases: Some(Aliases {
                quantity: 0,
                items: None,
            }),
            ..a_config()
        },
    ));

    for (case, other) in &differing {
        assert!(
            !same_config(&baseline, other),
            "case {case}: expected a configuration differing in {case} to compare \
                 DIFFERENT, got the same; baseline {baseline:?} vs {other:?}"
        );
        assert!(
            same_config(other, other),
            "case {case}: expected a configuration to compare the same as itself"
        );
    }
}
