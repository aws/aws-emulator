// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the removal half of the reserved tag-key rule: a key in the
//! `aws:` namespace is AWS's own, so a client can neither write one nor remove one, and
//! `UntagResource` refuses it rather than reporting a removal it never performs.
//!
//! The rule under test: a tag key starting with the reserved prefix — matched
//! case-insensitively, as the reservation is — is refused with the modelled
//! `ValidationException` at HTTP 400 and NOTHING is removed, whichever member of this
//! model carries the key. `UntagResourceInput$TagKeys`' elements target the very
//! `com.amazonaws.backupgateway#TagKey` shape `Tag$Key` does
//! (`smithy_query(query="shape",shape="TagKeys,Tag")`), whose doc is the rule's own
//! sentence — "The key can't start with `aws:`" — so the removal door states the identical
//! requirement the write door (`TagResource`, pinned by `aws_tag_rules_span_every_tag_pair`)
//! states for the same key, at the validation path of the element that carried it.
//!
//! Every case drives a real `POST /` awsJson1_0 request through the `MultiServiceRouter`,
//! reusing the harness of `gateway_lifecycle`, so what is asserted is the wire behaviour,
//! and the only way a later request can see what an earlier one wrote is the shared store.
//!
//! The tables below span that class rather than one request: reserved keys differing in
//! the case of the prefix and in what follows it (including the bare prefix and the two
//! keys this service assigns itself), the offending key sitting at a different position in
//! a `TagKeys` list of a different length, keys whose `aws` is NOT the reserved prefix
//! (which pins the rule to the prefix rather than to the substring and must still be
//! removed), and ARNs differing in what they name — a live gateway, a live hypervisor, a
//! record that was never created, a resource type this service does not name and another
//! region — because the rule is a fact of the REQUEST and so is answered ahead of the ARN
//! gate.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::state::{CREATED_BY_TAG_KEY, CREATED_DATE_TAG_KEY};

use crate::gateway_lifecycle::{
    build_engine, build_router, call, create, never_created_arn, persisted_client_tags, Reply,
};
use crate::gateway_server_association::{arn_of, import, message_of};

/// `UntagResource` for `keys` on `arn`.
///
/// Shared with the `element_position_counts_from_one` census, which drives the same
/// operation over `TagKeys` lists whose offending key sits at a different place.
pub(crate) async fn untag(router: &MultiServiceRouter, arn: &str, keys: &[&str]) -> Reply {
    call(
        router,
        "UntagResource",
        &json!({ "ResourceARN": arn, "TagKeys": keys }),
    )
    .await
}

/// `TagResource` writing one pair on `arn` — the sibling door whose answer for the same
/// key is what the removal door must match.
async fn tag(router: &MultiServiceRouter, arn: &str, key: &str, value: &str) -> Reply {
    call(
        router,
        "TagResource",
        &json!({ "ResourceARN": arn, "Tags": [{ "Key": key, "Value": value }] }),
    )
    .await
}

/// The requirement a refusal states — the clause after `failed to satisfy constraint:` —
/// which is the part of the message that names the RULE rather than the member it was
/// broken at, so two doors answering one condition can be compared.
fn requirement_of(reply: &Reply) -> String {
    let message = message_of(reply);
    message
        .split_once("failed to satisfy constraint: ")
        .unwrap_or_else(|| panic!("no constraint clause in {message:?}"))
        .1
        .to_string()
}

/// Keys no client may remove, spanning the reservation rather than one spelling: the case
/// of the prefix (the reservation is case-insensitive), what follows it, the bare prefix as
/// the whole key, and the two keys this service assigns itself — the ones a client has a
/// reason to try to remove, because a tag read reports them.
fn reserved_keys() -> Vec<(&'static str, String)> {
    vec![
        ("the createdBy key this service assigns", CREATED_BY_TAG_KEY.to_string()),
        ("the createdDate key this service assigns", CREATED_DATE_TAG_KEY.to_string()),
        ("another key in the reserved namespace", "aws:own".to_string()),
        ("the reserved prefix in upper case", "AWS:Owner".to_string()),
        ("the reserved prefix in mixed case", "Aws:createdBy".to_string()),
        ("nothing but the reserved prefix", "aws:".to_string()),
        ("the reserved prefix before a path", "aws:cloudformation/stack".to_string()),
    ]
}

/// Keys the reservation does NOT cover, which a client writes and removes as always: the
/// prefix later in the key, the three letters without the colon that makes them the prefix,
/// and ordinary keys including the character forms a modelled `TagKey` admits
/// (`@pattern("^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$")`).
fn removable_keys() -> Vec<(&'static str, &'static str)> {
    vec![
        ("a plain key", "env"),
        ("the reserved prefix later in the key", "owner-aws:core"),
        ("the reserved letters without the colon", "aws"),
        ("the reserved letters without the colon, upper case", "AWSOME"),
        ("the reserved letters before a hyphen", "aws-managed"),
        ("a key carrying separators, which its pattern admits", "cost center"),
        ("a key of a non-latin script", "Ключ"),
    ]
}

/// Assert one removal refusal: 400, the modelled `ValidationException` with no `ErrorCode`
/// member, one violated constraint, the key echoed, and the element's own validation path —
/// the way the boundary validator names a member it refuses itself
/// (`refusal_names_the_member_one_way`).
fn assert_removal_refused(case: &str, position: usize, key: &str, reply: &Reply) {
    assert_eq!(
        (
            reply.status,
            reply.code.as_deref(),
            reply.str_at("/ErrorCode")
        ),
        (400, Some("ValidationException"), None),
        "case {case:?}: removing a reserved key must be refused with 400 \
         ValidationException and no ErrorCode, got {} {:?}",
        reply.status,
        reply.body
    );
    let stated = message_of(reply);
    assert!(
        stated.starts_with("1 validation error detected: "),
        "case {case:?}: one violated constraint must state one validation error, got \
         {stated:?}"
    );
    let at = format!("at 'tagKeys.{position}.member'");
    assert!(
        stated.contains(&at),
        "case {case:?}: the refusal must state which element failed its constraint \
         ({at:?}), got {stated:?}"
    );
    assert!(
        stated.contains(key),
        "case {case:?}: the refusal must report the {key:?} it refused, got {stated:?}"
    );
}

/// The tags a resource reports, in the order the reply carried them.
async fn reported(router: &MultiServiceRouter, arn: &str) -> Vec<(String, String)> {
    let reply = call(router, "ListTagsForResource", &json!({ "ResourceArn": arn })).await;
    assert_eq!(
        reply.status, 200,
        "ListTagsForResource must answer 200 for {arn}, got {} {:?}",
        reply.status, reply.body
    );
    reply.reported_tags()
}

/// The rule: a reserved key named for removal is refused wherever in the `TagKeys` list it
/// sits, nothing the request named is removed, and the requirement stated is the one the
/// write door states for the very same key.
#[tokio::test]
async fn removing_a_reserved_key_is_refused_and_removes_nothing() {
    let engine = build_engine();
    let router = build_router(&engine);

    for (kind, arn) in [
        ("gateway", create(&router, "gw-reserved-untag").await),
        (
            "hypervisor",
            import(&router, "hv-reserved-untag", "198.51.100.130").await,
        ),
    ] {
        // Client tags to lose: every refused request below names two of them beside the
        // reserved key, so "nothing was removed" is a fact about keys this service WOULD
        // have removed had the request been served.
        for (key, value) in [("env", "test"), ("team", "core")] {
            let written = tag(&router, &arn, key, value).await;
            assert_eq!(
                written.status, 200,
                "case {kind}: the seed tag {key:?} must be written, got {} {:?}",
                written.status, written.body
            );
        }
        let before = reported(&router, &arn).await;

        for (case, key) in reserved_keys() {
            // The reserved key alone, first of three and last of three: the rule is about
            // the key, not about where in the list it arrived.
            let alone: Vec<&str> = vec![key.as_str()];
            let first_of_three: Vec<&str> = vec![key.as_str(), "env", "team"];
            let last_of_three: Vec<&str> = vec!["env", "team", key.as_str()];
            for (where_it_sits, position, keys) in [
                ("alone", 1, alone),
                ("first of three", 1, first_of_three),
                ("last of three", 3, last_of_three),
            ] {
                let case = format!("{kind} / {case} ({where_it_sits})");
                let refused = untag(&router, &arn, &keys).await;
                assert_removal_refused(&case, position, &key, &refused);

                // The write door's answer for the same key, so the two halves of the
                // tagging surface state ONE requirement for the one condition.
                let written = tag(&router, &arn, &key, "mine").await;
                assert_eq!(
                    (written.status, written.code.as_deref()),
                    (400, Some("ValidationException")),
                    "case {case:?}: writing the same key must be refused too, got {} {:?}",
                    written.status,
                    written.body
                );
                assert_eq!(
                    requirement_of(&refused),
                    requirement_of(&written),
                    "case {case:?}: the removal door must state the requirement the write \
                     door states, got {:?} against {:?}",
                    message_of(&refused),
                    message_of(&written)
                );

                let after = reported(&router, &arn).await;
                assert_eq!(
                    after, before,
                    "case {case:?}: a refused removal must leave every tag in place, \
                     ListTagsForResource reported {after:?}"
                );
                let held = persisted_client_tags(&engine, &arn);
                assert!(
                    held.contains_key("env") && held.contains_key("team"),
                    "case {case:?}: the keys named beside the reserved one must still be \
                     held, the store holds {held:?}"
                );
            }
        }
    }
}

/// The other side of the rule: a key the reservation does not cover is removed as always,
/// so the refusal is about the reserved PREFIX and not about untagging.
#[tokio::test]
async fn a_key_outside_the_reserved_namespace_is_still_removed() {
    let engine = build_engine();
    let router = build_router(&engine);
    let arn = create(&router, "gw-removable-keys").await;

    for (case, key) in removable_keys() {
        let written = tag(&router, &arn, key, "value").await;
        assert_eq!(
            written.status, 200,
            "case {case:?}: writing {key:?} must be accepted, got {} {:?}",
            written.status, written.body
        );
        let held = persisted_client_tags(&engine, &arn);
        assert_eq!(
            held.get(key).map(String::as_str),
            Some("value"),
            "case {case:?}: the written key must be held, the store holds {held:?}"
        );

        let removed = untag(&router, &arn, &[key]).await;
        assert_eq!(
            (removed.status, removed.str_at("/ResourceARN")),
            (200, Some(arn.as_str())),
            "case {case:?}: removing {key:?} must answer 200 echoing the stored ARN, got \
             {} {:?}",
            removed.status,
            removed.body
        );
        let held = persisted_client_tags(&engine, &arn);
        assert!(
            !held.contains_key(key),
            "case {case:?}: {key:?} must be gone, the store holds {held:?}"
        );
    }

    // And the AWS-assigned pairs are still reported after all of it: no accepted removal
    // reached the namespace the rule protects.
    let listed = reported(&router, &arn).await;
    let assigned: Vec<&str> = listed
        .iter()
        .map(|(key, _)| key.as_str())
        .filter(|key| backup_gateway::state::is_reserved_tag_key(key))
        .collect();
    assert_eq!(
        assigned,
        vec![CREATED_BY_TAG_KEY, CREATED_DATE_TAG_KEY],
        "the AWS-assigned pairs must still be reported, got {listed:?}"
    );
}

/// The rule is a fact of the REQUEST alone, so it is answered ahead of the ARN gate: one
/// reserved key, one answer, whether the `ResourceARN` beside it names a live resource, a
/// record that was never created, a resource type this service does not name, or another
/// region — exactly as the write door orders the two
/// (`tag_rules_precede_the_resource_lookup`).
#[tokio::test]
async fn the_reserved_key_rule_is_answered_the_same_way_whatever_the_arn_names() {
    let engine = build_engine();
    let router = build_router(&engine);
    let gateway = create(&router, "gw-reserved-order").await;
    let hypervisor = import(&router, "hv-reserved-order", "198.51.100.131").await;

    // (case, an ARN) — the live resources first, whose answer is the one the rest must
    // match, then ARNs this endpoint resolves no record for at all.
    let arns: Vec<(String, String)> = vec![
        ("a live gateway".to_string(), gateway.clone()),
        ("a live hypervisor".to_string(), hypervisor),
        (
            "a gateway that was never created".to_string(),
            never_created_arn(),
        ),
        (
            "a hypervisor that was never imported".to_string(),
            arn_of("hypervisor", "hv-6666666666666666"),
        ),
        (
            "a virtual machine no sync ever reported".to_string(),
            arn_of("vm", "vm-6666666666666666"),
        ),
        (
            "a resource type this service does not name".to_string(),
            arn_of("appliance", "ap-6666666666666666"),
        ),
        (
            "a gateway of another region".to_string(),
            format!(
                "arn:aws:backup-gateway:eu-west-1:{}:gateway/bgw-0000000000000666",
                engine::EMULATOR_ACCOUNT_ID
            ),
        ),
    ];

    for (case, key) in reserved_keys() {
        let reference = untag(&router, &gateway, &[key.as_str()]).await;
        assert_removal_refused(&format!("{case} on a live gateway"), 1, &key, &reference);
        let expected: (u16, Option<String>, Option<String>, String) = (
            reference.status,
            reference.code.clone(),
            reference.str_at("/ErrorCode").map(str::to_string),
            message_of(&reference),
        );

        for (arn_case, arn) in &arns {
            let refused = untag(&router, arn, &[key.as_str()]).await;
            let answer: (u16, Option<String>, Option<String>, String) = (
                refused.status,
                refused.code.clone(),
                refused.str_at("/ErrorCode").map(str::to_string),
                message_of(&refused),
            );
            assert_eq!(
                answer, expected,
                "case {case:?} on {arn_case:?}: a reserved key must be answered exactly as \
                 it is for a resource that exists, got {:?}",
                refused.body
            );
        }
    }

    // A key the reservation does not cover leaves nothing for the request half to refuse,
    // so an ARN that names no record still takes that ARN's own refusal: the rule above
    // did not swallow the lookup.
    let missing = untag(&router, &never_created_arn(), &["env"]).await;
    assert_eq!(
        (missing.status, missing.code.as_deref()),
        (400, Some("ResourceNotFoundException")),
        "an acceptable key sent to an ARN this store holds no record under must be refused \
         as that missing resource, got {} {:?}",
        missing.status,
        missing.body
    );

    // The live gateway kept every tag it had: nothing above removed anything, and the two
    // keys this service assigned it are the two it still reports.
    let listed = reported(&router, &gateway).await;
    let keys: Vec<&str> = listed.iter().map(|(key, _)| key.as_str()).collect();
    assert_eq!(
        keys,
        vec![CREATED_BY_TAG_KEY, CREATED_DATE_TAG_KEY],
        "the live gateway must still report exactly the pairs this service assigned it, \
         got {listed:?}"
    );
}
