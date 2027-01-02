// SPDX-License-Identifier: CC0-1.0

//! Tests for ONE rule about the cross-operation SCOPE claims an operation's own contract
//! makes about a refusal this service composes in one place.
//!
//! The rule under test: a refusal several operations share is scoped once, where it is
//! composed, so a per-operation contract that restates that scope restates the one the
//! shared source states — the operations the resource record is the SUBJECT of — and no
//! operation's contract claims the refusal is the answer of every operation that merely
//! RESOLVES such a resource. This crate holds operations that resolve a hypervisor ARN for
//! something else and answer the missing-hypervisor refusal nowhere, so the unqualified
//! claim is false of it: a maintainer reading one handler's contract to learn which refusal
//! an operation resolving a hypervisor must answer would be told the wrong thing about the
//! rest of the service.
//!
//! The first test derives both sets from the handlers themselves — which operations resolve
//! a hypervisor ARN, and which can answer the missing-hypervisor refusal — and holds them
//! against each other, so what makes the unqualified claim false is read off the source
//! rather than restated here. The second spans the class the rule generalises over: every
//! operation of this service, crossed with every sentence of its own contract, so a scope
//! claim anywhere in any operation's doc is held to the qualification, not only in the two
//! entries this rule was filed against. The third drives the wire for an operation of each
//! side of the scope, so what the contracts state and what the service answers are pinned to
//! each other.
//!
//! The sibling `a_resolved_hypervisor_is_not_always_the_subject` suite drives EVERY
//! operation that resolves a hypervisor ARN over the wire; this suite is about what the
//! operations' own contracts STATE about that scope.

use std::collections::BTreeSet;
use std::fs;

use serde_json::json;

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::state::HYPERVISOR_NOT_FOUND;

use crate::census_names_the_code_each_answer_carries::{handler_code, kinds_the_handler_can_miss};
use crate::error_census_states_what_the_handler_answers::{
    census_entry_for, census_shape, operation_sources, states_it_is_not_answered,
};
use crate::gateway_lifecycle::{build_engine, build_router, call, create, Reply};
use crate::gateway_server_association::arn_of;
use crate::hypervisor_credentials::test_with;
use crate::hypervisor_property_mappings::{expected_mappings, mapping};
use crate::metadata_sync_over_the_wire::role_arn;
use crate::validation_census_names_every_cause::{error_census, ops_dir};

/// The module doc of one operation's file — every `//!` line of it, the whole contract a
/// maintainer reads for that operation — as one run of words, the comment markers dropped
/// and every run of whitespace reduced to one space, so what the contract STATES is what is
/// asserted wherever its lines happen to wrap.
///
/// Shared with the sibling `census_enumerations_name_every_answering_operation` suite, which
/// holds the operations a contract ENUMERATES against the handlers, so both read one
/// rendering of what a contract states.
pub(crate) fn contract_of(source: &str) -> String {
    let path = ops_dir().join(source);
    let text = fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "case {source:?}: the operation's own file must be readable at {}, got {error}",
            path.display()
        )
    });
    text.lines()
        .filter_map(|line| line.strip_prefix("//!"))
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}

/// The sentences of one contract: a claim is made in a sentence, so a sentence is the span a
/// scope claim and its qualification are read in.
pub(crate) fn sentences(contract: &str) -> Vec<&str> {
    contract.split(". ").collect()
}

/// The ways a contract quantifies a claim over the OPERATIONS of this service, rather than
/// over the shapes a model declares or the conditions one handler decides.
///
/// Shared with the sibling `record_less_arn_scope_claims_are_qualified` suite, which holds the
/// same rule over every COMMENT of a handler and whose own catalog is asserted to be a
/// superset of this one, so the two cannot drift apart silently.
pub(crate) const QUANTIFIES_OVER_OPERATIONS: [&str; 3] =
    ["every operation", "every other operation", "no operation"];

/// What a sentence that quantifies a REFUSAL over the operations of this service has to
/// carry: the scope the shared source states, which is what the record is the subject of —
/// worded as the subject of the call, or spelled out as resolving the resource in order to
/// act on the record it names.
const NAMES_THE_SCOPE: [&str; 2] = ["subject", "in order to read, write or act on"];

/// Whether one sentence claims, of the operations of this service at large, what a refusal
/// is the answer of when they RESOLVE one of this service's resources.
fn claims_a_scope_over_other_operations(sentence: &str) -> bool {
    let sentence = sentence.to_lowercase();
    sentence.contains("resolv")
        && QUANTIFIES_OVER_OPERATIONS
            .iter()
            .any(|quantifier| sentence.contains(quantifier))
}

/// Whether one sentence states the scope the shared refusal really has.
fn states_the_scope(sentence: &str) -> bool {
    let sentence = sentence.to_lowercase();
    NAMES_THE_SCOPE
        .iter()
        .any(|qualification| sentence.contains(qualification))
}

/// Whether a handler RESOLVES a hypervisor ARN at all, whatever it resolves it FOR: every
/// ARN a request carries goes through the one gate (`crate::state::resolve_resource_arn`),
/// which is handed the kinds that member accepts — the hypervisor outright, or the whole
/// catalog for a member that takes any resource this service holds.
fn resolves_a_hypervisor_arn(code: &str) -> bool {
    code.contains("MintedResource::Hypervisor") || code.contains("MintedResource::EVERY_KIND")
}

/// RULE (what makes the unqualified claim false): the operations of this service that
/// RESOLVE a hypervisor ARN are not the operations that can ANSWER the missing-hypervisor
/// refusal — both sets read off the handlers themselves, so an operation moving from one
/// side to the other is caught here.
#[test]
fn resolving_a_hypervisor_arn_is_not_the_same_set_as_answering_a_missing_one() {
    let mut resolvers: BTreeSet<String> = BTreeSet::new();
    let mut answerers: BTreeSet<String> = BTreeSet::new();
    for source in operation_sources() {
        let code = handler_code(&source);
        if resolves_a_hypervisor_arn(&code) {
            resolvers.insert(source.clone());
        }
        if kinds_the_handler_can_miss(&code).contains(HYPERVISOR_NOT_FOUND) {
            answerers.insert(source);
        }
    }
    assert!(
        resolvers.len() > 1 && answerers.len() > 1,
        "case the operations directory: both sets must be read off the handlers, got \
         resolvers {resolvers:?} and answerers {answerers:?}"
    );

    // The carve-out: an operation that resolves a hypervisor ARN for something ELSE settles
    // that something else first and never asks the store whether it holds the record, so it
    // answers the refusal nowhere.
    let carve_outs = &resolvers - &answerers;
    assert_eq!(
        carve_outs,
        BTreeSet::from([
            "list_virtual_machines.rs".to_string(),
            "start_virtual_machines_metadata_sync.rs".to_string(),
        ]),
        "case the operations directory: these are the operations that resolve a hypervisor \
         ARN and answer the missing-hypervisor refusal nowhere, got {carve_outs:?}"
    );

    // And the other direction: a record is named by its HOST in one operation, which carries
    // no hypervisor ARN at all, so answering the refusal does not require resolving one.
    let by_another_member = &answerers - &resolvers;
    assert_eq!(
        by_another_member,
        BTreeSet::from(["test_hypervisor_configuration.rs".to_string()]),
        "case the operations directory: these are the operations that answer the \
         missing-hypervisor refusal without resolving a hypervisor ARN, got \
         {by_another_member:?}"
    );

    // Each carve-out's own contract has to say so where it lists that shape, rather than
    // leaving the reader to the claim another operation's contract makes about it. An
    // operation whose model declares the shape nowhere, and whose census therefore lists it
    // nowhere, states nothing to disagree with.
    for source in &carve_outs {
        let Some(entry) = error_census(source)
            .into_iter()
            .find(|entry| census_shape(entry) == Some("ResourceNotFoundException"))
        else {
            continue;
        };
        assert!(
            states_it_is_not_answered(&entry),
            "case {source:?}: it resolves a hypervisor ARN and answers the \
             missing-hypervisor refusal nowhere, so its own entry must state that, got \
             {entry:?}"
        );
    }
}

/// RULE: a sentence of any operation's contract that quantifies a refusal over the
/// operations of this service states the scope the shared source states — the operations the
/// record is the SUBJECT of — so no contract tells a reader that every operation resolving
/// such a resource answers it.
///
/// The span is every operation of this service crossed with every sentence of its contract,
/// so the rule is held wherever a scope claim is made and not only in the entries it was
/// filed against.
#[test]
fn every_scope_claim_in_a_contract_states_the_scope_the_shared_refusal_has() {
    let mut claimed: BTreeSet<String> = BTreeSet::new();
    for source in operation_sources() {
        let contract = contract_of(&source);
        for sentence in sentences(&contract) {
            if !claims_a_scope_over_other_operations(sentence) {
                continue;
            }
            assert!(
                states_the_scope(sentence),
                "case {source:?}: a claim about what the operations of this service answer \
                 when they resolve a resource must state the scope the shared refusal has \
                 ({NAMES_THE_SCOPE:?}), got {sentence:?}"
            );
            claimed.insert(source.clone());
        }
    }

    // The detection is live: these two contracts restate the scope of the missing-hypervisor
    // refusal, so a change that stopped finding a scope claim at all cannot pass this test
    // by checking nothing.
    assert!(
        claimed.contains("put_hypervisor_property_mappings.rs")
            && claimed.contains("test_hypervisor_configuration.rs"),
        "case the operations directory: the contracts that restate this refusal's scope must \
         have been read, got {claimed:?}"
    );
}

/// What one operation's contract predicts about the missing-hypervisor refusal, and what it
/// answered a request that meets the condition with.
fn answered_the_missing_hypervisor(reply: &Reply) -> bool {
    reply.code.as_deref() == Some("ResourceNotFoundException")
        && reply.str_at("/ErrorCode") == Some(HYPERVISOR_NOT_FOUND)
}

/// RULE (text against wire): what an operation's `ResourceNotFoundException` entry states
/// about this refusal is what that operation answers for a hypervisor this service holds no
/// record of — on both sides of the scope, so the corrected claim is not merely consistent
/// prose.
#[tokio::test]
async fn each_side_of_the_scope_answers_what_its_own_entry_states() {
    let engine = build_engine();
    let router = build_router(&engine);

    // A gateway this store really holds, so the operation that carries one beside the
    // hypervisor is judged on its hypervisor end.
    let gateway = create(&router, "gw-scope-claim").await;
    // An ARN of this endpoint, and a host of this endpoint, that name no record at all.
    let nothing = arn_of("hypervisor", "hype-6f6f6f6f");
    let unknown_host = "198.51.100.84";

    let put = call(
        &router,
        "PutHypervisorPropertyMappings",
        &json!({
            "HypervisorArn": nothing,
            "IamRoleArn": role_arn("aws", "backup-gateway-scope-claim"),
            "VmwareToAwsTagMappings": expected_mappings(&[mapping(
                "department",
                "finance",
                "Department",
                "Finance",
            )]),
        }),
    )
    .await;
    let tested = test_with(&router, &gateway, unknown_host, None, None).await;
    let synced = call(
        &router,
        "StartVirtualMachinesMetadataSync",
        &json!({ "HypervisorArn": nothing }),
    )
    .await;

    for (source, reply) in [
        ("put_hypervisor_property_mappings.rs", &put),
        ("test_hypervisor_configuration.rs", &tested),
        ("start_virtual_machines_metadata_sync.rs", &synced),
    ] {
        let entry = census_entry_for(source, "ResourceNotFoundException");
        let predicted = !states_it_is_not_answered(&entry);
        assert_eq!(
            answered_the_missing_hypervisor(reply),
            predicted,
            "case {source:?}: its own entry states the refusal is {} answered here, got {} {:?}",
            if predicted { "" } else { "not" },
            reply.status,
            reply.body
        );
    }
}
