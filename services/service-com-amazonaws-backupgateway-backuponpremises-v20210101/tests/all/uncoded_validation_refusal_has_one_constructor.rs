// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for ONE rule: every refusal this service states NO error code for is
//! composed in ONE place — the service-common `ValidationException` with no `ErrorCode`
//! member, carrying the sentence of whichever rule refused the request, at the 400 that
//! shape's `@httpError` declares — so the shape, the deliberate absence of that member and
//! the status are decided once rather than once per handler.
//!
//! The behaviour is not new: the answer used to be written out beside each condition that
//! reaches it — the tag-pair rules on a request's `Tags`, the same rules on the AWS half of a
//! property mapping, and the per-resource tag ceiling each composed the shape themselves in
//! their own handler — and this suite is what holds every one of those conditions to the one
//! constructor now that they reach it through
//! `backup_gateway::state::uncoded_validation_refusal`, as the sibling
//! `store_ceiling_refusal_has_one_constructor` holds the two bounded stores to one answer and
//! `missing_resource_refusal_has_one_constructor` holds every operation that cannot resolve a
//! resource to one. A handler that stopped calling the shared constructor, or a constructor
//! that lost a part of the answer, fails here rather than in whichever operation happens to be
//! read next.
//!
//! The table spans the class the rule generalises over: every condition this service answers
//! without a code that is a fact of the REQUEST — the reserved tag-key prefix and the spaced
//! tag value on a request's `Tags`, through each operation that carries that member
//! (`TagResource`, `CreateGateway`, `ImportHypervisorConfiguration`), the same rules on the
//! AWS half of a property mapping, the per-resource tag ceiling a merge is judged against,
//! and a pagination token no listing of this service issued — so what the rows differ in is
//! the operation, the member the rule is read off and the sentence that rule states. The two
//! conditions that are facts of the STORE rather than of the request reach the same
//! constructor through `BoundedStore::admits_another`, which the sibling suite drives at each
//! store's ceiling.
//!
//! Each sentence is written out HERE as the clause the rule states, rather than read off the
//! code under test, so re-wording a rule has to fail in this suite too; the pagination
//! sentence is the one fixed constant of the crate, pinned by `page_token_refusal_wording`.
//!
//! Every wire case drives a real `POST /` awsJson1_0 request through the `MultiServiceRouter`
//! — the harness of `gateway_lifecycle` — so what is asserted is the wire behaviour.

use std::collections::BTreeMap;
use std::fs;

use serde_json::{json, Value};

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::scaffolded::Scaffolded;
use backup_gateway::state::{
    uncoded_validation_refusal, MAX_TAGS_PER_RESOURCE, PAGE_TOKEN_INVALID_MESSAGE,
};

use crate::aws_tag_rules_span_every_tag_pair::{role_arn, served_hypervisor};
use crate::gateway_lifecycle::{
    build_engine, build_router, call, create, create_body, issued_activation_key,
};
use crate::gateway_server_association::message_of;
use crate::validation_census_names_every_cause::{
    pairs_past_the_tag_ceiling, source_files, src_dir,
};

/// The reserved tag-key prefix and a value carrying a space: the two pairs the model refuses
/// in PROSE alone — "The key can't start with `aws:`" (`Tag$Key`) and "Spaces are not allowed
/// in tag values" (the `Tag` shape), neither expressed by a trait
/// (`smithy_query(query="shape",shape="Tag")`) — written out here rather than read off the
/// crate.
const RESERVED_KEY: &str = "aws:owner";
const SPACED_VALUE: &str = "two words";

/// The clause this service states for each of those two rules, as the refusal words it: the
/// requirement half, which every sentence below carries after the member and the value it
/// refused (`refusal_names_the_member_one_way` pins the one form of the clause itself).
fn reserved_prefix_clause(at: &str) -> String {
    format!(
        "Value '{RESERVED_KEY}' at '{at}' failed to satisfy constraint: a tag key must not \
         start with the reserved prefix 'aws:'"
    )
}

fn spaced_value_clause(at: &str) -> String {
    format!(
        "Value '{SPACED_VALUE}' at '{at}' failed to satisfy constraint: a tag value must not \
         contain spaces"
    )
}

/// One condition this service refuses without an error code, the request that reaches it, and
/// the request the same operation SERVES once the offending part is corrected — so each
/// refusal is the condition it names and not the operation refusing everything.
struct Row {
    case: &'static str,
    /// The operation, as `X-Amz-Target` names it.
    operation: &'static str,
    refused: Value,
    admitted: Value,
    /// What the refusal's sentence states, written out here.
    states: String,
}

/// RULE: every condition this service answers with the uncoded shape is answered with the
/// SAME three parts — 400, the common `ValidationException`, and no `ErrorCode` member —
/// whichever operation and whichever rule reached it, while the sentence stays each rule's
/// own.
#[tokio::test]
async fn every_uncoded_condition_is_answered_with_the_one_shape() {
    let engine = build_engine();
    let router = build_router(&engine);

    // The scene every row's request is addressed to: a gateway to tag, and a hypervisor a
    // gateway is associated with, which is the scene a property-mapping put can succeed in.
    let gateway = create(&router, "gw-uncoded-refusals").await;
    let hypervisor = served_hypervisor(&router, "hvuncoded", "198.51.100.120").await;
    let role = role_arn("uncoded-refusals");
    // One activation per create: a key is minted by an appliance's activation handshake and
    // redeemed by one create, so the refused create and the served one carry their own.
    let refused_key = issued_activation_key(&router).await;
    let admitted_key = issued_activation_key(&router).await;

    let one_pair: BTreeMap<String, String> =
        [("Owner".to_string(), "platform".to_string())].into_iter().collect();
    let plain_mapping = json!({
        "VmwareCategory": "department",
        "VmwareTagName": "finance",
        "AwsTagKey": "Department",
        "AwsTagValue": "Finance",
    });

    let rows = [
        Row {
            case: "the reserved tag-key prefix on a request's Tags, through TagResource",
            operation: "TagResource",
            refused: json!({
                "ResourceARN": gateway,
                "Tags": [{ "Key": RESERVED_KEY, "Value": "platform" }],
            }),
            admitted: json!({
                "ResourceARN": gateway,
                "Tags": [{ "Key": "Owner", "Value": "platform" }],
            }),
            states: reserved_prefix_clause("tags.1.member.key"),
        },
        Row {
            case: "a spaced tag value on a request's Tags, through TagResource",
            operation: "TagResource",
            refused: json!({
                "ResourceARN": gateway,
                "Tags": [{ "Key": "Owner", "Value": SPACED_VALUE }],
            }),
            admitted: json!({
                "ResourceARN": gateway,
                "Tags": [{ "Key": "Owner", "Value": "two-words" }],
            }),
            states: spaced_value_clause("tags.1.member.value"),
        },
        Row {
            case: "the per-resource tag ceiling a merge is judged against, through TagResource",
            operation: "TagResource",
            refused: json!({ "ResourceARN": gateway, "Tags": pairs_past_the_tag_ceiling() }),
            admitted: json!({
                "ResourceARN": gateway,
                "Tags": [{ "Key": "Tier", "Value": "gold" }],
            }),
            // The value the clause names is the merged COUNT, which depends on what the
            // resource already carries, so what is pinned here is the requirement half.
            states: format!(
                "failed to satisfy constraint: a resource must carry at most \
                 {MAX_TAGS_PER_RESOURCE} tags"
            ),
        },
        Row {
            case: "the reserved tag-key prefix on a create's Tags, through CreateGateway",
            operation: "CreateGateway",
            refused: create_body(
                "gw-uncoded-refused",
                &refused_key,
                &[(RESERVED_KEY.to_string(), "platform".to_string())]
                    .into_iter()
                    .collect(),
            ),
            admitted: create_body("gw-uncoded-admitted", &admitted_key, &one_pair),
            states: reserved_prefix_clause("tags.1.member.key"),
        },
        Row {
            case: "a spaced tag value on an import's Tags, through \
                   ImportHypervisorConfiguration",
            operation: "ImportHypervisorConfiguration",
            refused: json!({
                "Name": "hv-uncoded-refused",
                "Host": "198.51.100.121",
                "Tags": [{ "Key": "Owner", "Value": SPACED_VALUE }],
            }),
            admitted: json!({
                "Name": "hv-uncoded-admitted",
                "Host": "198.51.100.122",
                "Tags": [{ "Key": "Owner", "Value": "platform" }],
            }),
            states: spaced_value_clause("tags.1.member.value"),
        },
        Row {
            case: "the reserved tag-key prefix on the AWS half of a property mapping, \
                   through PutHypervisorPropertyMappings",
            operation: "PutHypervisorPropertyMappings",
            refused: json!({
                "HypervisorArn": hypervisor,
                "IamRoleArn": role,
                "VmwareToAwsTagMappings": [{
                    "VmwareCategory": "department",
                    "VmwareTagName": "finance",
                    "AwsTagKey": RESERVED_KEY,
                    "AwsTagValue": "platform",
                }],
            }),
            admitted: json!({
                "HypervisorArn": hypervisor,
                "IamRoleArn": role,
                "VmwareToAwsTagMappings": [plain_mapping],
            }),
            states: reserved_prefix_clause("vmwareToAwsTagMappings.1.member.awsTagKey"),
        },
        Row {
            case: "a pagination token no listing of this service issued, through ListGateways",
            operation: "ListGateways",
            refused: json!({ "MaxResults": 1, "NextToken": "not-a-token" }),
            admitted: json!({ "MaxResults": 1 }),
            states: PAGE_TOKEN_INVALID_MESSAGE.to_string(),
        },
    ];

    for row in &rows {
        let case = row.case;
        let refused = call(&router, row.operation, &row.refused).await;
        assert_eq!(
            (
                refused.status,
                refused.code.as_deref(),
                refused.str_at("/ErrorCode")
            ),
            (400, Some("ValidationException"), None),
            "case {case:?}: {} must be refused with the common ValidationException at 400 \
             carrying no ErrorCode member, got {} {:?}",
            row.operation,
            refused.status,
            refused.body
        );
        let stated = message_of(&refused);
        assert!(
            stated.contains(&row.states),
            "case {case:?}: the refusal must state this rule's own sentence ({:?}), got \
             {stated:?}",
            row.states
        );

        let admitted = call(&router, row.operation, &row.admitted).await;
        assert_eq!(
            (admitted.status, admitted.code.as_deref()),
            (200, None),
            "case {case:?}: with the offending part corrected the same operation must be \
             served, got {} {:?}",
            admitted.status,
            admitted.body
        );
    }
}

/// RULE, at the constructor itself: it states the shape with NO `ErrorCode` member and the
/// caller's own sentence, in the modelled channel of the operation that refused — whatever
/// the sentence says.
///
/// The sentences span what the conditions above hand it: a clause naming a member and the
/// value it refused, a sentence naming no member at all, and the empty string, which no
/// condition states but which must not be turned into an absent message.
#[test]
fn the_constructor_states_the_shape_without_a_code_and_the_callers_sentence() {
    for case in [
        "Value 'aws:owner' at 'tags.1.member.key' failed to satisfy constraint: a tag key \
         must not start with the reserved prefix 'aws:'",
        PAGE_TOKEN_INVALID_MESSAGE,
        "",
    ] {
        match uncoded_validation_refusal(case.to_string(), |refusal| refusal) {
            Scaffolded::Modeled(exception) => {
                assert_eq!(
                    (exception.error_code.as_deref(), exception.message.as_deref()),
                    (None, Some(case)),
                    "case {case:?}: the refusal must carry no ErrorCode member and the \
                     sentence it was given, got {exception:?}"
                );
            }
            other => panic!(
                "case {case:?}: the refusal must be stated in the modelled channel, got \
                 {other:?}"
            ),
        }
    }
}

/// The text that opens a construction of the service-common `ValidationException`.
const CONSTRUCTS_THE_SHAPE: &str = "ValidationException {";

/// The member a refusal that states a CODE fills and one that states none deliberately leaves
/// out, so a construction of the uncoded shape is the one carrying this.
const WITHOUT_A_CODE: &str = "error_code: None";

/// Whether what precedes `at` on its own line is a COMMENT rather than code: a doc comment
/// names the shape, and only code refuses a request with one.
fn commented_out(text: &str, at: usize) -> bool {
    let line_start = text[..at].rfind('\n').map_or(0, |newline| newline + 1);
    text[line_start..at].trim_start().starts_with("//")
}

/// How many times `text` constructs the shape WITHOUT an `ErrorCode` member — the struct
/// literal read from the shape's name to the brace that closes it, which is where the members
/// it fills are written.
fn uncoded_constructions_in(text: &str) -> usize {
    text.match_indices(CONSTRUCTS_THE_SHAPE)
        .filter(|(at, _)| !commented_out(text, *at))
        .filter(|(at, _)| {
            let rest = &text[*at..];
            let literal = rest.find('}').map_or(rest, |closed| &rest[..closed]);
            literal.contains(WITHOUT_A_CODE)
        })
        .count()
}

/// RULE, the other half: that one answer is composed in exactly ONE place in this crate's own
/// source — the module that composes this service's other refusal classes — so a change to
/// the shape, to the absent `ErrorCode` member or to the channel it is stated in cannot leave
/// one of the conditions above behind.
///
/// Derived from the source rather than claimed in prose: every `.rs` file of `src/` is walked
/// (the walk the sibling censuses of this crate share) and its constructions of the uncoded
/// shape are counted.
#[test]
fn the_uncoded_shape_is_constructed_in_one_place_of_the_source() {
    let mut composed: BTreeMap<String, usize> = BTreeMap::new();
    for file in source_files() {
        let path = src_dir().join(&file);
        let text = fs::read_to_string(&path).unwrap_or_else(|error| {
            panic!(
                "the source file {} must be readable, got {error}",
                path.display()
            )
        });
        let constructions = uncoded_constructions_in(&text);
        if constructions > 0 {
            composed.insert(file, constructions);
        }
    }
    assert_eq!(
        composed,
        BTreeMap::from([("state.rs".to_string(), 1usize)]),
        "case the derivation: the uncoded ValidationException must be composed once, in the \
         module that composes this service's refusals, got {composed:?}"
    );
}
