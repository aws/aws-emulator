// SPDX-License-Identifier: CC0-1.0

//! Tests for ONE rule about what a handler's own COMMENTS claim, about the operations of
//! this service at large, for an ARN this service holds no record under.
//!
//! The rule under test: an ARN of this endpoint that names no record is answered with what
//! AWS is recorded giving THAT operation, so the missing-resource refusal is the answer of
//! the operations the record is the SUBJECT of and not of every operation that carries or
//! resolves such an ARN — this service answers one the other way (the whole REQUEST refused
//! as carrying invalid parameters) and answers it nowhere in two more. A comment that
//! quantifies that answer over the operations of this service therefore has to carry the
//! qualification the one place that composes the refusal states, because a comment is the
//! contract a maintainer reads for "which refusal must an operation resolving one of these
//! ARNs answer?".
//!
//! The sibling `census_scope_claims_match_the_shared_refusal` suite holds the same rule over
//! the `//!` module doc of each operation — the census a reader of the contract sees. This
//! suite spans the class one level wider: EVERY comment of every operation's file, the `///`
//! doc of a helper and the `//` comment inside the handler body included, since a maintainer
//! reads the comment beside the arm that answers the refusal just as much as the census
//! above it, and a scope claim there is unchecked by the census suites.
//!
//! The second test derives the two halves of the scope for a GATEWAY ARN from the handlers
//! themselves — which operations resolve one, which can answer the missing-gateway refusal,
//! and which route a record-less one to the request refusal — and the third drives one
//! operation of each half over the wire, so what the comments state and what the service
//! answers are pinned to each other rather than to prose alone.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use serde_json::json;

use crate::census_names_the_code_each_answer_carries::{handler_code, kinds_the_handler_can_miss};
use crate::census_scope_claims_match_the_shared_refusal::{
    sentences, QUANTIFIES_OVER_OPERATIONS as QUANTIFIERS_OVER_A_CONTRACT,
};
use crate::error_census_states_what_the_handler_answers::operation_sources;
use crate::gateway_arn_refusal_depends_on_what_it_names::{
    invalid_parameters, not_found, refusal_of, GATEWAY_NOT_FOUND, GATEWAY_NOT_FOUND_MESSAGE,
    REFUSING_THE_REQUEST,
};
use crate::gateway_lifecycle::{build_engine, build_router, call, create, never_created_arn};
use crate::gateway_server_association::{arn_of, import};
use crate::validation_census_names_every_cause::ops_dir;

/// A `Host` the modelled `@length(min: 3, max: 128)` accepts, for the hypervisor the
/// association's other end needs.
const HOST: &str = "198.51.100.96";

/// Every comment of one operation's file, grouped into BLOCKS of consecutive comment lines —
/// the span a claim is written in. Each block is one run of words, the comment markers
/// (`//`, `///`, `//!`) dropped and every run of whitespace reduced to one space, so what a
/// comment STATES is what is asserted wherever its lines happen to wrap, and a claim in one
/// block is never read together with the code or the comment that follows it.
fn comment_blocks(source: &str) -> Vec<String> {
    let path = ops_dir().join(source);
    let text = fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "case {source:?}: the operation's own file must be readable at {}, got {error}",
            path.display()
        )
    });
    let mut blocks: Vec<Vec<&str>> = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        match trimmed.strip_prefix("//") {
            Some(comment) => {
                if !inside {
                    blocks.push(Vec::new());
                }
                inside = true;
                let comment = comment.trim_start_matches(['/', '!']);
                blocks
                    .last_mut()
                    .expect("a block was just opened")
                    .extend(comment.split_whitespace());
            }
            None => inside = false,
        }
    }
    blocks
        .into_iter()
        .filter(|words| !words.is_empty())
        .map(|words| words.join(" "))
        .collect()
}

/// The ways a comment of this crate quantifies a claim over the OPERATIONS of this service,
/// rather than over the shapes a model declares or the conditions one handler decides.
///
/// A superset of the catalog the sibling suite applies to a contract
/// ([`QUANTIFIERS_OVER_A_CONTRACT`], asserted below), since a comment beside an arm words the
/// same quantification more ways than a census entry does.
const QUANTIFIES_OVER_OPERATIONS: [&str; 8] = [
    "every operation",
    "every other operation",
    "no operation",
    "whichever operation",
    "the ones that resolve",
    "the rest of this service",
    "the rest of the service",
    "everywhere else in this service",
];

/// The ways a comment of this crate says "an ARN this service holds no record under" — the
/// condition whose answer is a recorded fact per operation.
const SPEAKS_OF_A_RECORD_LESS_ARN: [&str; 10] = [
    "holds no record",
    "holds nothing under",
    "reports no record",
    "resolves to no",
    "resolves to nothing",
    "names no record",
    "naming no record",
    "no record of",
    "no record for",
    "such an arn",
];

/// What a sentence claiming, over the operations of this service, how a record-less ARN is
/// answered has to carry: the scope the shared refusal really has — the operations the
/// record is the SUBJECT of, worded that way or spelled out as the operations that REPORT
/// THE resource missing or resolve the ARN in order to act on the record — or the OTHER
/// answer this service gives for such an ARN, which a sentence naming it has carved out
/// rather than swept in. Each is a phrase rather than a stem, so an incidental "reported"
/// elsewhere in a sentence does not pass a claim.
const QUALIFIES_THE_SCOPE: [&str; 4] = [
    "subject",
    "reports the",
    "in order to read, write or act on",
    "invalid_parameter",
];

/// Whether one sentence claims, over the operations of this service at large, how an ARN
/// this service holds no record under is answered.
fn claims_a_scope_for_a_record_less_arn(sentence: &str) -> bool {
    let sentence = sentence.to_lowercase();
    QUANTIFIES_OVER_OPERATIONS
        .iter()
        .any(|quantifier| sentence.contains(quantifier))
        && SPEAKS_OF_A_RECORD_LESS_ARN
            .iter()
            .any(|condition| sentence.contains(condition))
}

/// Whether one sentence carries the qualification that claim needs.
fn qualifies_the_scope(sentence: &str) -> bool {
    let sentence = sentence.to_lowercase();
    QUALIFIES_THE_SCOPE
        .iter()
        .any(|qualification| sentence.contains(qualification))
}

/// Whether a handler RESOLVES a gateway ARN at all, whatever it resolves it FOR: every ARN a
/// request carries goes through the one gate (`crate::state::resolve_resource_arn`), which is
/// handed the kinds that member accepts — the gateway outright, or the whole catalog for a
/// member that takes any resource this service holds.
fn resolves_a_gateway_arn(code: &str) -> bool {
    code.contains("MintedResource::Gateway") || code.contains("MintedResource::EVERY_KIND")
}

/// Whether a handler routes a condition to the refusal of the whole REQUEST, the other answer
/// this service gives for an ARN it holds no record under. Named for what it reads off the
/// SOURCE, beside the sibling `refuses_the_request`, which answers the same question of an
/// operation NAME.
fn routes_to_the_request_refusal(code: &str) -> bool {
    code.contains("invalid_request_parameters")
}

/// The operation a handler serves, read off the handler's own `NAME` rather than guessed from
/// its file name.
fn operation_name(code: &str, source: &str) -> String {
    code.split("const NAME: &'static str = \"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .unwrap_or_else(|| panic!("case {source:?}: the handler must name the operation it serves"))
        .to_string()
}

/// RULE: every comment of every operation of this service that quantifies, over the
/// operations of this service, how an ARN it holds no record under is answered states the
/// scope that answer really has — so no comment tells a maintainer that every operation
/// carrying such an ARN answers the missing resource.
///
/// The span is every operation's file crossed with every comment block of it and every
/// sentence of that block, so the rule is held wherever the claim is made — a census line, a
/// helper's doc or the comment beside the arm that answers it — and not only in the two
/// handlers it was filed against.
#[test]
fn every_comment_claiming_a_scope_for_a_record_less_arn_qualifies_it() {
    // The catalog applied here covers every way the sibling suite reads a claim over this
    // service's operations, so a quantifier added there is read here too.
    for quantifier in QUANTIFIERS_OVER_A_CONTRACT {
        assert!(
            QUANTIFIES_OVER_OPERATIONS.contains(&quantifier),
            "case {quantifier:?}: the catalog of this suite must cover the one the contract \
             suite applies, got {QUANTIFIES_OVER_OPERATIONS:?}"
        );
    }

    let mut claimed: BTreeMap<String, usize> = BTreeMap::new();
    for source in operation_sources() {
        for block in comment_blocks(&source) {
            for sentence in sentences(&block) {
                if !claims_a_scope_for_a_record_less_arn(sentence) {
                    continue;
                }
                assert!(
                    qualifies_the_scope(sentence),
                    "case {source:?}: a comment claiming how the operations of this service \
                     answer an ARN they hold no record under must state the scope that answer \
                     has ({QUALIFIES_THE_SCOPE:?}), got {sentence:?}"
                );
                *claimed.entry(source.clone()).or_default() += 1;
            }
        }
    }

    // The detection is live: these handlers' comments really do quantify this answer over the
    // operations of this service, so a change that stopped finding a claim at all cannot pass
    // this test by checking nothing. The two association handlers are the copies this rule was
    // filed against; the others carry the same sentence beside their own arm.
    for source in [
        "associate_gateway_to_server.rs",
        "disassociate_gateway_from_server.rs",
        "delete_gateway.rs",
        "get_hypervisor_property_mappings.rs",
        "put_maintenance_start_time.rs",
    ] {
        assert!(
            claimed.contains_key(source),
            "case {source:?}: its comments claim this scope, so they must have been read, got \
             {claimed:?}"
        );
    }
}

/// RULE (what the claim would be false of): the operations of this service that RESOLVE a
/// gateway ARN are not the operations that answer the missing-gateway refusal — each resolver
/// belongs to exactly one half, the half that reports the record missing or the half that
/// refuses the whole request, both halves read off the handlers themselves so an operation
/// moving from one to the other is caught here.
#[test]
fn resolving_a_gateway_arn_is_not_the_same_set_as_answering_a_missing_one() {
    let mut resolvers: BTreeSet<String> = BTreeSet::new();
    let mut answerers: BTreeSet<String> = BTreeSet::new();
    let mut refusing_the_request: BTreeSet<String> = BTreeSet::new();
    for source in operation_sources() {
        let code = handler_code(&source);
        if !resolves_a_gateway_arn(&code) {
            continue;
        }
        resolvers.insert(source.clone());
        if kinds_the_handler_can_miss(&code).contains(GATEWAY_NOT_FOUND) {
            answerers.insert(source.clone());
        }
        if routes_to_the_request_refusal(&code) {
            refusing_the_request.insert(operation_name(&code, &source));
        }
    }
    assert!(
        resolvers.len() > answerers.len() && answerers.len() > 1,
        "case the operations directory: both sets must be read off the handlers and the \
         resolvers must outnumber the answerers, got resolvers {resolvers:?} and answerers \
         {answerers:?}"
    );

    // The carve-out, and the reason an unqualified claim is false of this service: an
    // operation whose recordings refuse the whole request for a record-less gateway ARN
    // answers the missing resource nowhere.
    let carve_outs: BTreeSet<String> = (&resolvers - &answerers)
        .iter()
        .map(|source| operation_name(&handler_code(source), source))
        .collect();
    let recorded: BTreeSet<String> = REFUSING_THE_REQUEST
        .iter()
        .map(|operation| (*operation).to_string())
        .collect();
    assert_eq!(
        carve_outs, recorded,
        "case the operations directory: the operations that resolve a gateway ARN and answer \
         the missing-gateway refusal nowhere are exactly the ones whose recordings refuse the \
         whole request, got {carve_outs:?}"
    );
    assert_eq!(
        refusing_the_request, recorded,
        "case the operations directory: only those operations may route a condition to the \
         request refusal, got {refusing_the_request:?}"
    );
}

/// RULE (comments against wire): an operation the gateway is the SUBJECT of answers a
/// record-less gateway ARN with the missing-resource refusal its comments claim, and an
/// operation the same ARN is only a parameter of answers the request refusal — so the
/// qualified scope is what the service really does and not merely consistent prose.
#[tokio::test]
async fn each_half_of_the_scope_answers_what_its_own_comments_claim() {
    let engine = build_engine();
    let router = build_router(&engine);

    // A hypervisor this store really holds, so the association is judged on its gateway end,
    // and a gateway ARN of this endpoint that names no record at all.
    let server = import(&router, "hv-scope-claim-gateway", HOST).await;
    let live = create(&router, "gw-scope-claim-live").await;

    let missing = not_found(GATEWAY_NOT_FOUND, GATEWAY_NOT_FOUND_MESSAGE);
    let refused = invalid_parameters();

    // (case, the ARN that names no gateway, the operation, its request, the answer its half
    // of the scope states)
    let nothing = never_created_arn();
    let unminted = arn_of("gateway", "bgw-notaMintedGatewayId");
    let rows = [
        (
            "the subject of an association",
            "AssociateGatewayToServer",
            json!({ "GatewayArn": &nothing, "ServerArn": &server }),
            &missing,
        ),
        (
            "the subject of a disassociation",
            "DisassociateGatewayFromServer",
            json!({ "GatewayArn": &unminted }),
            &missing,
        ),
        (
            "the subject of a delete",
            "DeleteGateway",
            json!({ "GatewayArn": &nothing }),
            &missing,
        ),
        (
            "a parameter of a read whose recordings refuse the request",
            "GetGateway",
            json!({ "GatewayArn": &nothing }),
            &refused,
        ),
        (
            "a parameter of the configuration under test",
            "TestHypervisorConfiguration",
            json!({ "GatewayArn": &unminted, "Host": HOST }),
            &refused,
        ),
    ];

    for (case, operation, body, expected) in rows {
        let reply = call(&router, operation, &body).await;
        let answer = refusal_of(&reply);
        assert_eq!(
            &answer, expected,
            "case {case:?}: {operation} must answer the refusal its own half of the scope \
             states, got {answer:?}"
        );
    }

    // Nothing above wrote: the gateway that exists still reads back unchanged.
    let fetched = call(&router, "GetGateway", &json!({ "GatewayArn": live })).await;
    assert_eq!(
        (fetched.status, fetched.str_at("/Gateway/GatewayDisplayName")),
        (200, Some("gw-scope-claim-live")),
        "the gateway that exists must be unchanged, got {} {:?}",
        fetched.status,
        fetched.body
    );
}
