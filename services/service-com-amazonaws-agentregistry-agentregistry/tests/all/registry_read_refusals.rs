// SPDX-License-Identifier: CC0-1.0

//! How the three Agent Registry discovery reads WORD a refusal, end-to-end over the
//! same `MultiServiceRouter::dispatch` the emulator serves on its socket.
//!
//! Three rules, each asserted over a set of inputs rather than one:
//!
//! 1. a request naming a registry this service does not hold is refused with
//!    `404 ResourceNotFoundException` and one sentence — the fixed text plus the
//!    registry identifier exactly as the request supplied it. The per-entry `errors`
//!    list of `BatchGetDiscoverableRegistryRecord` is for record ids a registry that
//!    EXISTS does not expose, which the contrast rows pin;
//! 2. no constraint clause quotes a value: each names the member it was stated at and
//!    the requirement that member's value had to satisfy, whatever the request carried
//!    — over a collection's `@length`, a scalar's `@pattern` and `@range`, a string's
//!    `@length` and an absent `@required` member;
//! 3. a constraint the ELEMENTS of a collection declare is stated at that MEMBER with
//!    the element shape's whole declared set nested inside the clause, and a `@pattern`
//!    inside or outside that set is quoted as the service advertises the expression:
//!    without the pair of whole-value anchors the model wraps it in;
//! 4. a registry-record filter narrows ONE dimension to the values its own entry carries,
//!    and how many values it may carry is that dimension's own: a dimension a record
//!    carries a SET of values in matches a record whose values include ANY of them — the
//!    page it returns is the union of what its values return one at a time — while a
//!    dimension a record has exactly one value in is narrowed to exactly one value and an
//!    entry naming it with any other number is refused; a value the dimension it names
//!    does not have is refused too, with
//!    `400 ValidationException` before the caller is authorized, before the registry is
//!    resolved and before any record is read — over both members of
//!    `RegistryRecordFilterName`, every value count the modelled list admits, every
//!    position in the filter list and whatever else the request carries;
//! 5. a page size past the upper bound in force for the request — the modelled `@range`
//!    maximum, or the narrower maximum the request's own ranking method documents — is
//!    refused `400 ValidationException` in that same constraint-violation envelope,
//!    naming the member and the bound in force and quoting no value, while a page size at
//!    that bound is served;
//! 6. resolving the registry a request names fails in exactly two ways — the store holds
//!    no such registry, and this engine carries no such store — and each of them is
//!    answered by ONE modelled error at ONE status with ONE sentence, whichever of the
//!    three reads asked, over both failures, every identifier form and two engine types
//!    that carry no store;
//! 7. which values a filter dimension admits and how a record is read in that dimension
//!    are ONE table, so a value the list read admits is exactly a value it can read off a
//!    record — over both members of `RegistryRecordFilterName`, every value each of them
//!    admits, records carrying one value of a dimension and none of it, every pair of
//!    values the two dimensions can be filtered on at once, and values outside the sets;
//! 8. which NAMES a `filters` entry may carry comes from that same one table, so a name is
//!    admissible exactly when the read can narrow by it: every name the model declares is
//!    served and narrows the page, a name the enumerated type does not declare is answered
//!    by that type's own clause, and the only filter refusal a caller reads back is about a
//!    filter's `values` — over both members, the first and last value each admits, values
//!    outside those sets, five forms of undeclared name and requests carrying two filters;
//! 9. a `nextToken` this service never ISSUED and one it DID issue that the request may not
//!    resume with are two classes of mistake, answered in the two modelled shapes those
//!    classes get: `reason` `CannotParse` naming no field for a value that is no position at
//!    all, and `reason` `FieldValidationFailed` with a `fieldList` entry naming `nextToken`
//!    and stating the rule the request broke for a token this service minted — over both
//!    paginated reads, every form of a value no read issued, and every rule either read
//!    states about a token it did.
//!
//! Two tests pin the other direction: a value AT each published bound is served, and a
//! registry that DOES resolve is served by every read — so the refusals above are about
//! values outside the model's bounds and about registries that did not resolve.
//!
//! Every bound, pattern and member path below comes from the model
//! (`smithy_query(query="closure", operation="BatchGetDiscoverableRegistryRecord,\
//! ListDiscoverableRegistryRecords,SearchDiscoverableRegistryRecords")`), cited per row.
//! The harness (`seeded_router`, `post`, `list_path`, `encode_label`) is the one
//! `tests/all/discovery_read_path.rs` already drives this service with.

use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use service_com_amazonaws_agentregistry_agentregistry::ops::types::{
    RECORD_TYPE_VALUES, REGISTRY_RECORD_FILTER_NAME_VALUES,
};
use service_com_amazonaws_agentregistry_agentregistry::state::search_page::{
    self, Page, SearchFingerprint,
};
use service_com_amazonaws_agentregistry_agentregistry::state::{
    page_tokens, DESCRIPTOR_TYPE_KEYS, STATUS_APPROVED,
};
use service_com_amazonaws_agentregistrycontrol_agentregistrycontrol::ops::types::{
    A2aAgentCardDescriptor, AgUiDescriptor, AgentSkillsDefinitionDescriptor, CustomDescriptor,
    Descriptors, HttpDescriptor, McpServerDescriptor, SignatureAgentCardDescriptor,
};
use service_com_amazonaws_agentregistrycontrol_agentregistrycontrol::state as owner;
use smithy_server_runtime::MultiServiceRouter;

use crate::discovery_read_path::{
    caller_assembled, encode_label, first_page_token, list_path, list_token, post, post_response,
    record_ids, search_body, seed_record, seeded_router, seeded_router_with_engine,
    store_token_key, Seeded, BULK_REGISTRY, DISCOVERABLE, EMPTY_REGISTRY, KEYWORD, REGION,
    REGISTRY, SEARCH_PATH, TOKEN_PREFIX,
};

/// The fixed text every discovery read states for a registry it does not hold; the
/// identifier the request carried is the only variable part.
///
/// `pub(crate)` so the suite that pins how long a refusal may be reads the same fixed text
/// this one pins the wording of, and the two cannot drift.
pub(crate) const NOT_FOUND_PREFIX: &str = "Registry not found: ";

/// `com.amazonaws.agentregistry#RegistryIdentifier`'s `@pattern` as the service
/// advertises it: the modelled expression
/// `^(arn:aws(-[^:]+)?:agent-registry:[a-z0-9-]+:[0-9]{12}:registry/)?[a-zA-Z0-9]{12,16}$`
/// without the pair of whole-value anchors the model wraps it in.
const REGISTRY_IDENTIFIER_PATTERN: &str =
    r"(arn:aws(-[^:]+)?:agent-registry:[a-z0-9-]+:[0-9]{12}:registry/)?[a-zA-Z0-9]{12,16}";

/// `com.amazonaws.agentregistry#RecordIdentifier`'s `@pattern` (the element shape of
/// `RegistryRecordsEntry$recordIds`), advertised the same way.
const RECORD_IDENTIFIER_PATTERN: &str = r"(arn:aws(-[^:]+)?:agent-registry:[a-z0-9-]+:[0-9]{12}:registry/[a-zA-Z0-9]{12,16}/record/)?[a-zA-Z0-9]{12}";

/// A record id that satisfies `RecordIdentifier` (12 alphanumerics), so a refusal of a
/// batch request is about the registry it names and nothing else.
const WELL_FORMED_RECORD_ID: &str = "rec000000001";

/// The `message` member of a refusal body.
fn stated(body: &Value) -> String {
    body["message"].as_str().unwrap_or_default().to_string()
}

/// The error code a refusal body carries (`__type` on restJson1).
fn error_code(body: &Value) -> String {
    body["__type"].as_str().unwrap_or_default().to_string()
}

/// The AWS envelope over one constraint clause.
fn one_error(clause: &str) -> String {
    format!("1 validation error detected: {clause}")
}

/// Every discovery read, as the request that reaches it for `registry`: the operation's
/// path and the body that names that registry and nothing else wrong.
fn reads_of(registry: &str) -> [(&'static str, String, Value); 3] {
    [
        (
            "ListDiscoverableRegistryRecords",
            list_path(registry),
            json!({}),
        ),
        (
            "SearchDiscoverableRegistryRecords",
            "/discoverable-records-search".to_string(),
            json!({ "searchQuery": "", "registryIds": [registry], "maxResults": 10 }),
        ),
        (
            "BatchGetDiscoverableRegistryRecord",
            "/discoverable-records-batch".to_string(),
            json!({ "entries": [
                { "registryId": registry, "recordIds": [WELL_FORMED_RECORD_ID] },
            ] }),
        ),
    ]
}

/// A registry identifier the model admits but this store does not hold is refused by
/// every one of the three reads, with the one sentence and the identifier as supplied.
#[tokio::test]
async fn a_registry_this_service_does_not_hold_is_refused_by_every_read() {
    let router = seeded_router();
    // Well-formed `RegistryIdentifier` values (bare id of 12, 14 and 16 characters —
    // the pattern's `[a-zA-Z0-9]{12,16}` run and both of its bounds — and the ARN form
    // in two partitions) that name no seeded registry.
    let absent: [(&str, &str); 5] = [
        ("bare id at the pattern's minimum length", "zzz999999999"),
        ("bare id of mixed case", "Zz9MissingXyz1"),
        ("bare id at the pattern's maximum length", "ZZ99missing00000"),
        (
            "registry ARN",
            "arn:aws:agent-registry:us-east-1:000000000000:registry/zzz999999999",
        ),
        (
            "registry ARN in another partition",
            "arn:aws-us-gov:agent-registry:us-gov-west-1:000000000000:registry/zzz999999999",
        ),
    ];

    for (form, identifier) in absent {
        for (operation, path, body) in reads_of(identifier) {
            let case = format!("{operation} with a {form}");
            let (status, response) = post(&router, &path, &body).await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected 404, got {status}: {response}"
            );
            let code = error_code(&response);
            assert!(
                code.contains("ResourceNotFoundException"),
                "case {case:?}: expected ResourceNotFoundException, got {code:?}: {response}"
            );
            let expected = format!("{NOT_FOUND_PREFIX}{identifier}");
            let actual = stated(&response);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}

/// The contrast: a registry this store DOES hold is served, whatever it holds — the
/// 404 above is about the registry's existence and not about the records a request
/// asked for. `BatchGetDiscoverableRegistryRecord` reports those per entry, as its
/// `errors` list is modelled to.
#[tokio::test]
async fn a_registry_that_exists_is_served_and_missing_records_are_reported_per_entry() {
    let router = seeded_router();
    // (case, the registry an entry names, the ids it asks for, records returned, errors)
    let cases: [(&str, &str, Value, usize, usize); 4] = [
        (
            "a seeded registry, every id resolvable",
            REGISTRY,
            json!([WELL_FORMED_RECORD_ID]),
            1,
            0,
        ),
        (
            "a seeded registry, one id it does not expose",
            REGISTRY,
            json!([WELL_FORMED_RECORD_ID, "zzz999999999"]),
            1,
            1,
        ),
        (
            // Exists, holds no record whose status is discoverable.
            "a registry holding no discoverable record",
            EMPTY_REGISTRY,
            json!([WELL_FORMED_RECORD_ID]),
            0,
            1,
        ),
        (
            "the same registry named by its ARN",
            "arn:aws:agent-registry:us-east-1:000000000000:registry/abc123def456",
            json!([WELL_FORMED_RECORD_ID]),
            1,
            0,
        ),
    ];

    for (case, registry, record_id_list, records, errors) in cases {
        let (status, response) = post(
            &router,
            "/discoverable-records-batch",
            &json!({ "entries": [{ "registryId": registry, "recordIds": record_id_list }] }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status}: {response}"
        );
        assert_eq!(
            record_ids(case, &response).len(),
            records,
            "case {case:?}: expected {records} records, got {response}"
        );
        assert_eq!(
            response["errors"].as_array().map(Vec::len),
            Some(errors),
            "case {case:?}: expected {errors} per-entry errors, got {response}"
        );
    }

    // And every read answers 200 for a registry that exists but holds nothing
    // discoverable, so the refusal above cannot be read as "this registry is empty".
    for (operation, path, body) in reads_of(EMPTY_REGISTRY) {
        let (status, response) = post(&router, &path, &body).await;
        assert_eq!(
            status, 200,
            "case {operation:?}: an existing registry must be served, got {status}: {response}"
        );
    }
}

/// The account every ARN this emulator publishes carries, read from the one place that
/// states it rather than spelled here.
fn emulator_account() -> &'static str {
    ::engine::emulator_account_id()
}

/// A registry ARN with the four fields a case varies spelled as that case names them, in the
/// layout `RegistryIdentifier`'s own `@pattern` admits
/// ([`REGISTRY_IDENTIFIER_PATTERN`]).
fn registry_arn_spelling(
    partition: &str,
    region: &str,
    account: &str,
    registry_id: &str,
) -> String {
    format!("arn:{partition}:agent-registry:{region}:{account}:registry/{registry_id}")
}

/// A record ARN: the ARN of the registry holding the record, then the record segment and the
/// record's own id, as `RecordIdentifier`'s `@pattern` admits it
/// ([`RECORD_IDENTIFIER_PATTERN`]).
fn record_arn_under(registry_arn: &str, record_id: &str) -> String {
    format!("{registry_arn}/record/{record_id}")
}

/// An account that is not the one this emulator publishes its resources under, spelled as
/// `RegistryIdentifier`'s `@pattern` requires an account field to be (`[0-9]{12}`).
const ANOTHER_ACCOUNT: &str = "999999999999";

/// RULE: an identifier in ARN form names the ONE resource that ARN spells, so a requested
/// `RecordIdentifier` belongs to the entry's registry only when the registry ARN it carries
/// names that very registry — which it does only when its partition, service namespace and
/// account are the ones every ARN this emulator publishes carries. A record ARN naming
/// another partition's, another account's or another registry's record is a record this
/// registry does not expose, so it is reported in `errors` with `RESOURCE_NOT_FOUND` like
/// every other identifier that does not resolve, and never answered with this registry's
/// record of the same id.
///
/// The Region is the registry's OWN property — read off the registry the owning plane holds,
/// not off the identifier asking for it, and one endpoint serves every Region — so an ARN
/// spelling another Region still names the registry it names.
#[tokio::test]
async fn a_requested_record_arn_resolves_only_under_the_registry_its_own_arn_names() {
    let router = seeded_router();
    let account = emulator_account();
    // The ARNs the owning plane PUBLISHED for the two seeded registries, minted by its own
    // builder, so no row spells this emulator's partition or account itself.
    let published = owner::registry_arn(REGION, REGISTRY);
    let other_registry = owner::registry_arn(REGION, BULK_REGISTRY);
    // (case, the identifier the entry asks for, whether it resolves under REGISTRY). Each
    // row varies ONE field of the registry the requested ARN names, against an entry that
    // names REGISTRY itself; `BULK_REGISTRY` holds a record of this very id, so a row that
    // does not resolve cannot be read as "no registry holds it".
    let rows: [(&str, String, bool); 8] = [
        (
            "a bare record id",
            WELL_FORMED_RECORD_ID.to_string(),
            true,
        ),
        (
            "the record's own published ARN",
            record_arn_under(&published, WELL_FORMED_RECORD_ID),
            true,
        ),
        (
            "an ARN spelling another Region, which is the registry's own property",
            record_arn_under(
                &registry_arn_spelling("aws", "eu-west-1", account, REGISTRY),
                WELL_FORMED_RECORD_ID,
            ),
            true,
        ),
        (
            "an ARN in another partition",
            record_arn_under(
                &registry_arn_spelling("aws-us-gov", "us-gov-west-1", account, REGISTRY),
                WELL_FORMED_RECORD_ID,
            ),
            false,
        ),
        (
            "an ARN in another account",
            record_arn_under(
                &registry_arn_spelling("aws", REGION, ANOTHER_ACCOUNT, REGISTRY),
                WELL_FORMED_RECORD_ID,
            ),
            false,
        ),
        (
            "an ARN in another partition and another account",
            record_arn_under(
                &registry_arn_spelling("aws-us-gov", "us-gov-west-1", ANOTHER_ACCOUNT, REGISTRY),
                WELL_FORMED_RECORD_ID,
            ),
            false,
        ),
        (
            "an ARN naming another registry of this store, which holds that record",
            record_arn_under(&other_registry, WELL_FORMED_RECORD_ID),
            false,
        ),
        (
            "the registry's own ARN with a record id it does not hold",
            record_arn_under(&published, "zzz999999999"),
            false,
        ),
    ];

    for (case, requested, resolves) in rows {
        let (status, response) = post(
            &router,
            "/discoverable-records-batch",
            &json!({ "entries": [
                { "registryId": REGISTRY, "recordIds": [requested.as_str()] },
            ] }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected a partial-success 200, got {status}: {response}"
        );
        let returned = record_ids(case, &response);
        let errors = response["errors"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: errors must be a list, got {response}"))
            .clone();
        if resolves {
            assert_eq!(
                returned,
                vec![WELL_FORMED_RECORD_ID],
                "case {case:?}: expected the record to be returned, got {response}"
            );
            assert!(
                errors.is_empty(),
                "case {case:?}: expected no per-record error, got {response}"
            );
            continue;
        }
        assert!(
            returned.is_empty(),
            "case {case:?}: expected no record at all, got {returned:?} in {response}"
        );
        let reported: Vec<(&str, &str, &str)> = errors
            .iter()
            .map(|error| {
                (
                    error["registryId"].as_str().unwrap_or_default(),
                    error["recordId"].as_str().unwrap_or_default(),
                    error["errorCode"].as_str().unwrap_or_default(),
                )
            })
            .collect();
        assert_eq!(
            reported,
            vec![(REGISTRY, requested.as_str(), "RESOURCE_NOT_FOUND")],
            "case {case:?}: expected the identifier reported as supplied with \
             RESOURCE_NOT_FOUND, got {response}"
        );
    }
}

/// RULE: the same reading of a registry identifier decides WHICH registry a read is about,
/// so an identifier naming a registry of another partition or another account names no
/// registry of this store — whatever its id segment repeats — and every discovery read
/// answers it the one refusal it answers for a registry it does not hold. An identifier of
/// this emulator's own partition and account names the registry it spells, whichever Region
/// it carries.
#[tokio::test]
async fn a_registry_identifier_naming_another_partition_or_account_names_no_registry_here() {
    let router = seeded_router();
    let account = emulator_account();
    // Registry ids this store DOES hold, named by an ARN of somewhere else.
    let elsewhere: [(&str, String); 4] = [
        (
            "another partition",
            registry_arn_spelling("aws-us-gov", "us-gov-west-1", account, REGISTRY),
        ),
        (
            "another account",
            registry_arn_spelling("aws", REGION, ANOTHER_ACCOUNT, REGISTRY),
        ),
        (
            "another partition and another account",
            registry_arn_spelling("aws-cn", "cn-north-1", ANOTHER_ACCOUNT, REGISTRY),
        ),
        (
            // A second registry of this store, so the refusal is not about one registry.
            "another account, for another registry of this store",
            registry_arn_spelling("aws", REGION, ANOTHER_ACCOUNT, BULK_REGISTRY),
        ),
    ];

    for (form, identifier) in elsewhere {
        for (operation, path, body) in reads_of(&identifier) {
            let case = format!("{operation} with a registry ARN in {form}");
            let (status, response) = post(&router, &path, &body).await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected 404, got {status}: {response}"
            );
            let code = error_code(&response);
            assert!(
                code.contains("ResourceNotFoundException"),
                "case {case:?}: expected ResourceNotFoundException, got {code:?}: {response}"
            );
            let expected = format!("{NOT_FOUND_PREFIX}{identifier}");
            let actual = stated(&response);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    // The contrast: an identifier of this emulator's own partition and account names the
    // registry it spells, and is served by every read.
    let here: [(&str, String); 3] = [
        ("the registry's bare id", REGISTRY.to_string()),
        (
            "the registry's own published ARN",
            owner::registry_arn(REGION, REGISTRY),
        ),
        (
            "an ARN spelling a Region the registry was not created in",
            registry_arn_spelling("aws", "eu-west-1", account, REGISTRY),
        ),
    ];
    for (form, identifier) in here {
        for (operation, path, body) in reads_of(&identifier) {
            let case = format!("{operation} with {form}");
            let (status, response) = post(&router, &path, &body).await;
            assert_eq!(
                status, 200,
                "case {case:?}: an existing registry must be served, got {status}: {response}"
            );
        }
    }
}

/// A collection member outside its modelled `@length` names the member and the bound
/// and quotes nothing: a list has no scalar rendering, so neither its element count nor
/// its elements reach the sentence.
#[tokio::test]
async fn a_collection_outside_its_length_quotes_nothing_of_the_collection() {
    let router = seeded_router();
    let eleven_filters: Vec<Value> = (0..11)
        .map(|_| json!({ "name": "recordType", "values": ["MCP"] }))
        .collect();
    // (case, path, body, the clause the envelope carries). Every bound is the model's:
    // `entries` and `registryIds` are `@length{min:1,max:1}`, `filters` is
    // `@length{max:10}`.
    let cases: [(&str, &str, Value, String); 5] = [
        (
            "entries over its maximum of one",
            "/discoverable-records-batch",
            json!({ "entries": [
                { "registryId": REGISTRY, "recordIds": [WELL_FORMED_RECORD_ID] },
                { "registryId": REGISTRY, "recordIds": [WELL_FORMED_RECORD_ID] },
            ] }),
            "Value at 'entries' failed to satisfy constraint: Member must have length less \
             than or equal to 1"
                .to_string(),
        ),
        (
            "entries below its minimum of one",
            "/discoverable-records-batch",
            json!({ "entries": [] }),
            "Value at 'entries' failed to satisfy constraint: Member must have length \
             greater than or equal to 1"
                .to_string(),
        ),
        (
            "registryIds over its maximum of one",
            "/discoverable-records-search",
            json!({ "searchQuery": "", "maxResults": 10,
                    "registryIds": [REGISTRY, "bulkreg00001"] }),
            "Value at 'registryIds' failed to satisfy constraint: Member must have length \
             less than or equal to 1"
                .to_string(),
        ),
        (
            "registryIds below its minimum of one",
            "/discoverable-records-search",
            json!({ "searchQuery": "", "maxResults": 10, "registryIds": [] }),
            "Value at 'registryIds' failed to satisfy constraint: Member must have length \
             greater than or equal to 1"
                .to_string(),
        ),
        (
            // A member the issue this suite closes did not cite: the same rule, a
            // different bound, on the other operation.
            "filters over its maximum of ten",
            &list_path(REGISTRY),
            json!({ "filters": eleven_filters }),
            "Value at 'filters' failed to satisfy constraint: Member must have length less \
             than or equal to 10"
                .to_string(),
        ),
    ];

    for (case, path, body, clause) in cases {
        let (status, response) = post(&router, path, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {response}"
        );
        let code = error_code(&response);
        assert!(
            code.contains("ValidationException"),
            "case {case:?}: expected ValidationException, got {code:?}: {response}"
        );
        let expected = one_error(&clause);
        let actual = stated(&response);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

/// The same rule where the collection is nested inside a list element: the clause still
/// states the member and the bound and quotes no count.
/// `RegistryRecordsEntry$recordIds` is `@length{min:1,max:100}`.
#[tokio::test]
async fn a_nested_collection_outside_its_length_quotes_nothing_either() {
    let router = seeded_router();
    let hundred_and_one: Vec<String> = (1..=101).map(|n| format!("rec{n:09}")).collect();
    for (case, record_id_list, bound) in [
        ("recordIds over its maximum", json!(hundred_and_one), "less than or equal to 100"),
        ("recordIds below its minimum", json!([]), "greater than or equal to 1"),
    ] {
        let (status, response) = post(
            &router,
            "/discoverable-records-batch",
            &json!({ "entries": [{ "registryId": REGISTRY, "recordIds": record_id_list }] }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {response}"
        );
        let actual = stated(&response);
        assert!(
            actual.starts_with("1 validation error detected: Value at '")
                && actual.ends_with(&format!(
                    "failed to satisfy constraint: Member must have length {bound}"
                )),
            "case {case:?}: expected the member and the bound with no value, got {actual:?}"
        );
        assert!(
            !actual.contains("items") && !actual.contains("Value '"),
            "case {case:?}: nothing of the collection may be quoted, got {actual:?}"
        );
    }
}

/// A value outside its member's `@pattern` is refused with the expression that member
/// admits, quoted without the whole-value anchors the model wraps it in, and with no
/// value quoted: the requirement is the expression, not the one value that missed it.
#[tokio::test]
async fn a_pattern_violation_states_the_unanchored_expression_and_quotes_no_value() {
    let router = seeded_router();
    // Values outside `RegistryIdentifier`'s pattern, reached through the `@httpLabel`
    // `registryId` of ListDiscoverableRegistryRecords.
    let bad_ids: [(&str, &str); 5] = [
        ("a space and a punctuation character", "bad id!"),
        ("shorter than the pattern's run", "short"),
        ("longer than the pattern's run", "abcdefghijklmnopqr"),
        ("a punctuation character inside the run", "abc123def456!"),
        (
            "an ARN whose registry segment is malformed",
            "arn:aws:agent-registry:us-east-1:000000000000:registry/nope",
        ),
    ];
    let expected = one_error(&format!(
        "Value at 'registryId' failed to satisfy constraint: Member must satisfy regular \
         expression pattern: {REGISTRY_IDENTIFIER_PATTERN}"
    ));

    for (case, bad_id) in bad_ids {
        let path = format!(
            "/registries/{}/discoverable-records-list",
            encode_label(bad_id)
        );
        let (status, response) = post(&router, &path, &json!({})).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {response}"
        );
        let actual = stated(&response);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        assert!(
            !actual.contains(bad_id)
                // The anchors the model wraps the expression in would show as the
                // first and last characters of the quoted expression; the `^` inside
                // `[^:]` is part of the expression itself.
                && !actual.contains("pattern: ^")
                && !actual.ends_with('$'),
            "case {case:?}: neither the refused value nor an anchor may reach the sentence, \
             got {actual:?}"
        );
    }
}

/// The same class on members the issue this suite closes did not cite: a constraint
/// broken by the ELEMENTS of a collection is stated at that MEMBER, carrying the whole
/// set of requirements its elements have — the element shape's declared set, not just
/// the constraint one value happened to break, since the set is a property of the model
/// rather than of the request.
#[tokio::test]
async fn a_constraint_its_elements_broke_is_stated_at_the_collection_with_its_whole_set() {
    let router = seeded_router();
    // (case, path, body, the member the clause names, the set its elements must satisfy).
    // Every element shape is the model's: `RegistryIdList` over `RegistryIdentifier`
    // (@length 1..2048, @pattern), `RegistryRecordIdList` over `RecordIdentifier`
    // (@length 1..2048, @pattern) and `DiscoverableFilterValues` over `FilterValue`
    // (@length 1..255, no pattern).
    let cases: [(&str, &str, Value, &str, String); 3] = [
        (
            "a registryIds element outside RegistryIdentifier's pattern",
            "/discoverable-records-search",
            json!({ "searchQuery": "", "maxResults": 10, "registryIds": ["bad id!"] }),
            "registryIds",
            format!(
                "Member must have length less than or equal to 2048, Member must have \
                 length greater than or equal to 1, Member must satisfy regular expression \
                 pattern: {REGISTRY_IDENTIFIER_PATTERN}"
            ),
        ),
        (
            // Declared inside `RegistryRecordsEntry`, so the clause is stated at the
            // nested member path the walk reported the element at.
            "a recordIds element outside RecordIdentifier's pattern",
            "/discoverable-records-batch",
            json!({ "entries": [{ "registryId": REGISTRY, "recordIds": ["bad id!"] }] }),
            "entries.1.member.recordIds",
            format!(
                "Member must have length less than or equal to 2048, Member must have \
                 length greater than or equal to 1, Member must satisfy regular expression \
                 pattern: {RECORD_IDENTIFIER_PATTERN}"
            ),
        ),
        (
            // An element shape that declares a `@length` and no pattern, so the set is
            // the two length requirements alone.
            "a filter values element shorter than FilterValue's minimum",
            "",
            json!({ "filters": [{ "name": "recordType", "values": [""] }] }),
            "filters.1.member.values",
            "Member must have length less than or equal to 255, Member must have length \
             greater than or equal to 1"
                .to_string(),
        ),
    ];

    for (case, path, body, member, set) in cases {
        // An empty path row addresses the list operation, whose path carries a label.
        let path = if path.is_empty() {
            list_path(REGISTRY)
        } else {
            path.to_string()
        };
        let (status, response) = post(&router, &path, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {response}"
        );
        let expected = one_error(&format!(
            "Value at '{member}' failed to satisfy constraint: Member must satisfy \
             constraint: [{set}]"
        ));
        let actual = stated(&response);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

/// The rule the two tests above are instances of, over every OTHER constraint class
/// this model declares: a clause names the member and the requirement and quotes no
/// value, whatever the request carried — so the refusal a caller reads back is the same
/// for every value outside the same bound.
#[tokio::test]
async fn no_constraint_clause_quotes_the_value_the_request_carried() {
    let router = seeded_router();
    let search = "/discoverable-records-search";
    let list = list_path(REGISTRY);
    let over_long_query = "q".repeat(300);
    // (case, path, body, the clause the envelope carries). `maxResults` is
    // `@range{min:1,max:100}` on the list and `@range{min:1,max:50}` on the search;
    // `searchQuery` is `@length{min:0,max:256}` and `@sensitive`; `entries` is
    // `@required`.
    let cases: [(&str, &str, Value, &str); 6] = [
        (
            "list maxResults one past its maximum",
            &list,
            json!({ "maxResults": 101 }),
            "Value at 'maxResults' failed to satisfy constraint: Member must have value \
             less than or equal to 100",
        ),
        (
            "list maxResults one below its minimum",
            &list,
            json!({ "maxResults": 0 }),
            "Value at 'maxResults' failed to satisfy constraint: Member must have value \
             greater than or equal to 1",
        ),
        (
            "search maxResults one past its maximum",
            search,
            json!({ "searchQuery": "", "registryIds": [REGISTRY], "maxResults": 51 }),
            "Value at 'maxResults' failed to satisfy constraint: Member must have value \
             less than or equal to 50",
        ),
        (
            "search maxResults below its minimum",
            search,
            json!({ "searchQuery": "", "registryIds": [REGISTRY], "maxResults": -1 }),
            "Value at 'maxResults' failed to satisfy constraint: Member must have value \
             greater than or equal to 1",
        ),
        (
            "searchQuery past its maximum length",
            search,
            json!({ "searchQuery": over_long_query, "registryIds": [REGISTRY],
                    "maxResults": 10 }),
            "Value at 'searchQuery' failed to satisfy constraint: Member must have length \
             less than or equal to 256",
        ),
        (
            "entries absent altogether",
            "/discoverable-records-batch",
            json!({}),
            "Value at 'entries' failed to satisfy constraint: Member must not be null",
        ),
    ];

    for (case, path, body, clause) in cases {
        let (status, response) = post(&router, path, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {response}"
        );
        let expected = one_error(clause);
        let actual = stated(&response);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        assert!(
            !actual.contains("Value '"),
            "case {case:?}: no clause may quote a value, got {actual:?}"
        );
    }
}

/// Each bound at its published edge is SERVED, so the refusals above are about values
/// outside the model's bounds and not about the members themselves.
#[tokio::test]
async fn a_value_at_a_published_bound_is_served() {
    let router = seeded_router();
    let cases: [(&str, String, Value); 5] = [
        (
            "list maxResults at its minimum",
            list_path(REGISTRY),
            json!({ "maxResults": 1 }),
        ),
        (
            "list maxResults at its maximum",
            list_path(REGISTRY),
            json!({ "maxResults": 100 }),
        ),
        (
            // The modelled maximum, which `maxResults`'s doc admits for a `KEYWORD`
            // search: "Valid values are 1 through 50 when searchType is KEYWORD".
            "search maxResults at its maximum",
            "/discoverable-records-search".to_string(),
            json!({ "searchQuery": "", "registryIds": [REGISTRY], "maxResults": 50,
                    "searchType": "KEYWORD" }),
        ),
        (
            // And at the maximum the same doc admits for the other two search types:
            // "1 through 20 when it is HYBRID or SEMANTIC".
            "search maxResults at the maximum of its default search type",
            "/discoverable-records-search".to_string(),
            json!({ "searchQuery": "", "registryIds": [REGISTRY], "maxResults": 20 }),
        ),
        (
            "recordIds at its minimum of one",
            "/discoverable-records-batch".to_string(),
            json!({ "entries": [
                { "registryId": REGISTRY, "recordIds": [WELL_FORMED_RECORD_ID] },
            ] }),
        ),
    ];

    for (case, path, body) in cases {
        let (status, response) = post(&router, &path, &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status}: {response}"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 4: what a registry-record filter's own `values` may carry.
// ---------------------------------------------------------------------------

/// `ValidationExceptionReason`'s modelled default, which every `ValidationException` of
/// this service carries unless it states another
/// (`smithy_query(query="shape", shape="ValidationException")`).
pub(crate) const REASON_FIELD_VALIDATION_FAILED: &str = "FieldValidationFailed";

/// `DiscoverableFilterValues` is modelled `@length{min:1,max:10}`
/// (`smithy_query(query="shape", shape="DiscoverableFilterValues")`), so ten values is
/// the most one `filters` entry can carry before the modelled bound refuses it first.
pub(crate) const MOST_FILTER_VALUES: usize = 10;

/// `FilterValue` is modelled `@length{min:1,max:255}`, so a value of this length is at
/// the published maximum: it is refused for what it NAMES, not for its length.
const LONGEST_FILTER_VALUE: usize = 255;

/// `RegistryRecordFilterList` is modelled `@length{max:10}`, so this is the widest
/// position an offending filter can sit at.
const MOST_FILTERS: usize = 10;

/// The whole set of values the dimension `filter_name` narrows, from the model: the
/// `RecordType` enum for `recordType` (through this crate's generated catalogue of it),
/// and the descriptor entry keys the `Descriptors` structure models for `descriptorType`
/// — the values `DiscoverableRegistryRecordSummary$descriptorTypes` carries. Nothing
/// here spells a value set by hand.
pub(crate) fn dimension_values(filter_name: &str) -> Vec<&'static str> {
    match filter_name {
        "recordType" => RECORD_TYPE_VALUES.to_vec(),
        "descriptorType" => DESCRIPTOR_TYPE_KEYS.to_vec(),
        other => panic!("{other:?} is no member of RegistryRecordFilterName"),
    }
}

/// One value the dimension `filter_name` narrows, for the elements of a filter list
/// whose offending element sits somewhere else.
pub(crate) fn admissible_value(filter_name: &str) -> &'static str {
    dimension_values(filter_name)[0]
}

/// The sentence a value the named dimension does not have is refused with: fixed text
/// plus the filter name and the offending value, both as the request carried them.
fn invalid_value(filter_name: &str, value: &str) -> String {
    format!("Invalid value for filter {filter_name}: {value}")
}

/// The sentence a filter of a dimension a record has ONE value in is refused with when it
/// carries any other number of values: fixed text plus the filter name, as the request
/// carried it.
pub(crate) fn exactly_one_value(filter_name: &str) -> String {
    format!("Filter {filter_name} must specify exactly one value.")
}

/// Whether one filter of the dimension `filter_name` names may carry a SET of values.
///
/// A record carries a set of descriptor entries
/// (`DiscoverableRegistryRecordSummary$descriptorTypes`, a list) and exactly one
/// `recordType` (`DiscoverableRegistryRecordSummary$recordType`, the `RecordType` enum), so
/// only the first is a dimension a filter can name alternatives in.
pub(crate) fn admits_a_set_of_values(filter_name: &str) -> bool {
    match filter_name {
        "recordType" => false,
        "descriptorType" => true,
        other => panic!("{other:?} is no member of RegistryRecordFilterName"),
    }
}

/// The values a filter of `filter_name` carries in a row that pairs two dimensions: a set
/// where the dimension admits one, and its single value where it does not.
fn values_one_filter_may_carry(filter_name: &str) -> Vec<&'static str> {
    let admitted = if admits_a_set_of_values(filter_name) {
        2
    } else {
        1
    };
    dimension_values(filter_name).into_iter().take(admitted).collect()
}

/// A `filters` entry naming `filter_name` and carrying `values`.
fn filter(filter_name: &str, values: &[&str]) -> Value {
    json!({ "name": filter_name, "values": values })
}

/// The list read of `registry` carrying `body` is refused with HTTP 400, the
/// `ValidationException` errortype both on the wire and in the body, the `reason` the
/// model defaults that error to, `expected` as its whole sentence — and no page.
async fn assert_filter_refused(
    router: &MultiServiceRouter,
    case: &str,
    registry: &str,
    body: &Value,
    expected: &str,
) {
    let response = post_response(router, &list_path(registry), body).await;
    let status = response.status().as_u16();
    let errortype = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400, got {status}: {parsed}"
    );
    assert!(
        errortype.contains("ValidationException"),
        "case {case:?}: expected the ValidationException errortype on the wire, got {errortype:?}"
    );
    let code = error_code(&parsed);
    assert!(
        code.contains("ValidationException"),
        "case {case:?}: expected a ValidationException, got {code:?}: {parsed}"
    );
    let actual = stated(&parsed);
    assert_eq!(
        actual, expected,
        "case {case:?}: expected {expected:?}, got {actual:?}"
    );
    let reason = parsed["reason"].as_str().unwrap_or_default();
    assert_eq!(
        reason, REASON_FIELD_VALIDATION_FAILED,
        "case {case:?}: expected reason {REASON_FIELD_VALIDATION_FAILED:?}, got {reason:?}"
    );
    assert!(
        parsed.get("registryRecords").is_none(),
        "case {case:?}: a refused read returns no page, got {parsed}"
    );
}

/// The page the list read of `registry` answers `filters` with: asserted served, and
/// reported as the record ids it carried, in page order.
async fn served_page(
    router: &MultiServiceRouter,
    case: &str,
    registry: &str,
    filters: Vec<Value>,
) -> Vec<String> {
    let (status, body) = post(router, &list_path(registry), &json!({ "filters": filters })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200, got {status}: {body}"
    );
    record_ids(case, &body)
}

/// A `filters` entry carries "[t]he values to match for the attribute", each element
/// being "[a] single filter value", so ONE filter of a dimension a record carries a SET of
/// values in holds for a record whose own values include ANY of the values that entry
/// carries: the page such a filter returns is exactly the UNION of the pages its values
/// return one at a time. A dimension a record has ONE value in is narrowed to one value
/// instead, so a filter of it carrying any other number is refused
/// ([`exactly_one_value`]) rather than read as alternatives.
///
/// The rows span both members of `RegistryRecordFilterName`, every value count the modelled
/// bound admits past one — two, three and its published maximum of ten — distinct values and
/// one value repeated, and both orders of the same values; one past that maximum is refused by
/// the modelled bound before the handler reads the entry at all, and an entry carrying a value
/// no dimension has is still reported as that value
/// (`a_filter_value_the_named_dimension_does_not_have_is_refused`). The single-value side is
/// the control: each value of each dimension serves on its own, and two entries of different
/// dimensions stay conjunctive.
#[tokio::test]
async fn a_filter_matches_a_record_carrying_any_one_of_its_values() {
    let router = seeded_router();
    for filter_name in REGISTRY_RECORD_FILTER_NAME_VALUES.iter().copied() {
        let values = dimension_values(filter_name);

        // The control: every single value of this dimension is served, and the dimension has
        // more than one value with a record behind it — so a row below is refused for the
        // COUNT it carries rather than for naming values nothing holds.
        let mut alone: Vec<(&str, Vec<String>)> = Vec::with_capacity(values.len());
        for value in values.iter().copied() {
            let case = format!("{filter_name}={value} alone");
            let page = served_page(
                &router,
                &case,
                REGISTRY,
                vec![filter(filter_name, &[value])],
            )
            .await;
            alone.push((value, page));
        }
        let with_records = alone.iter().filter(|(_, ids)| !ids.is_empty()).count();
        assert!(
            with_records >= 2,
            "case {filter_name:?}: this store must hold records under at least two values \
             of the dimension, got {alone:?}"
        );

        // (what the entry carries, how the row reads)
        let mut carried: Vec<(Vec<&str>, String)> = Vec::new();
        for count in [2_usize, 3, MOST_FILTER_VALUES] {
            // Distinct values of the dimension, cycling once it has fewer than `count`.
            let distinct: Vec<&str> = (0..count)
                .map(|index| values[index % values.len()])
                .collect();
            carried.push((distinct.clone(), format!("{count} of its own values")));
            let mut reversed = distinct.clone();
            reversed.reverse();
            carried.push((reversed, format!("{count} of its own values, reversed")));
            carried.push((
                vec![values[0]; count],
                format!("{count} copies of one value"),
            ));
        }

        for (entry, reads) in carried {
            let case = format!("{filter_name} carrying {reads}: {entry:?}");
            // A dimension a record has one value in admits one value and nothing else, so
            // every wider entry is refused instead of narrowing to a union.
            if !admits_a_set_of_values(filter_name) && entry.len() != 1 {
                assert_filter_refused(
                    &router,
                    &case,
                    REGISTRY,
                    &json!({ "filters": [filter(filter_name, &entry)] }),
                    &exactly_one_value(filter_name),
                )
                .await;
                continue;
            }
            // Every record any one of the carried values admits, in the record-id order
            // every page of this read is reported in.
            let expected: Vec<String> = {
                let mut union: std::collections::BTreeSet<String> =
                    std::collections::BTreeSet::new();
                for value in &entry {
                    let (_, ids) = alone
                        .iter()
                        .find(|(admitted, _)| admitted == value)
                        .expect("every carried value is one the dimension admits");
                    union.extend(ids.iter().cloned());
                }
                union.into_iter().collect()
            };
            let ids = served_page(&router, &case, REGISTRY, vec![filter(filter_name, &entry)]).await;
            assert_eq!(
                ids, expected,
                "case {case:?}: expected the union {expected:?} of what its values admit \
                 one at a time, got {ids:?}"
            );
        }

        // One past the list's modelled maximum is refused by that bound before the
        // handler reads a value at all, so this row asserts the refusal only.
        let over_long = vec![values[0]; MOST_FILTER_VALUES + 1];
        let case = format!("{filter_name} carrying one value past the modelled maximum");
        let (status, response) = post(
            &router,
            &list_path(REGISTRY),
            &json!({ "filters": [filter(filter_name, &over_long)] }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {response}"
        );
        let code = error_code(&response);
        assert!(
            code.contains("ValidationException"),
            "case {case:?}: expected a ValidationException, got {code:?}: {response}"
        );
    }

    // Separate filters narrow separate dimensions and stay CONJUNCTIVE: a record is on
    // the page only when every entry holds for it. The rows pair one entry per dimension
    // with the page that pairing is owed, read back from each entry applied on its own.
    for first in REGISTRY_RECORD_FILTER_NAME_VALUES.iter().copied() {
        for second in REGISTRY_RECORD_FILTER_NAME_VALUES.iter().copied() {
            if first == second {
                continue;
            }
            let first_values: Vec<&str> = values_one_filter_may_carry(first);
            let second_values: Vec<&str> = values_one_filter_may_carry(second);
            let case = format!("{first}={first_values:?} together with {second}={second_values:?}");
            let first_alone =
                served_page(&router, &case, REGISTRY, vec![filter(first, &first_values)]).await;
            let second_alone =
                served_page(&router, &case, REGISTRY, vec![filter(second, &second_values)]).await;
            let expected: Vec<String> = first_alone
                .iter()
                .filter(|id| second_alone.contains(id))
                .cloned()
                .collect();
            let ids = served_page(
                &router,
                &case,
                REGISTRY,
                vec![
                    filter(first, &first_values),
                    filter(second, &second_values),
                ],
            )
            .await;
            assert_eq!(
                ids, expected,
                "case {case:?}: two filters are conjunctive, so the page is the \
                 intersection {expected:?} of what each admits, got {ids:?}"
            );
        }
    }
}

/// RULE: a filter names ONE dimension and how many values it may narrow it to is that
/// dimension's own — a dimension a record has exactly one value in (`recordType`) is
/// narrowed to exactly one value, so an entry naming it with any other number of values is
/// refused with that one sentence, while a dimension a record carries a SET of values in
/// (`descriptorType`) takes every count the modelled `values` list admits.
///
/// The rows span what the rule generalises over: both members of
/// `RegistryRecordFilterName`, every count the modelled `@length{min:1,max:10}` admits
/// above one, distinct values and one value repeated, both orders of the same values, the
/// position the offending entry sits at in a full-length filter list, and the control that
/// the very same dimension narrowed to ONE value is served.
#[tokio::test]
async fn a_filter_of_a_single_valued_dimension_must_carry_exactly_one_value() {
    let router = seeded_router();
    for filter_name in REGISTRY_RECORD_FILTER_NAME_VALUES.iter().copied() {
        let values = dimension_values(filter_name);
        // Every count above one the modelled list admits, as distinct values, as one value
        // repeated, and reversed.
        let mut entries: Vec<(Vec<&str>, String)> = Vec::new();
        for count in [2_usize, 3, MOST_FILTER_VALUES] {
            let distinct: Vec<&str> = (0..count)
                .map(|index| values[index % values.len()])
                .collect();
            let mut reversed = distinct.clone();
            reversed.reverse();
            entries.push((distinct, format!("{count} of its own values")));
            entries.push((reversed, format!("{count} of its own values, reversed")));
            entries.push((
                vec![values[0]; count],
                format!("{count} copies of one value"),
            ));
        }

        for (entry, reads) in entries {
            let case = format!("{filter_name} carrying {reads}: {entry:?}");
            let body = json!({ "filters": [filter(filter_name, &entry)] });
            if admits_a_set_of_values(filter_name) {
                // The control dimension: a set is what one of its filters narrows to, so
                // the same entry is served rather than refused.
                let (status, response) = post(&router, &list_path(REGISTRY), &body).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: a dimension a record carries a set of values in takes \
                     the set, got {status}: {response}"
                );
                continue;
            }
            assert_filter_refused(
                &router,
                &case,
                REGISTRY,
                &body,
                &exactly_one_value(filter_name),
            )
            .await;

            // The same entry is refused alike wherever it sits in the list, every other
            // element a filter the service applies.
            for position in [1_usize, MOST_FILTERS] {
                let filters: Vec<Value> = (1..=MOST_FILTERS)
                    .map(|at| {
                        if at == position {
                            filter(filter_name, &entry)
                        } else {
                            filter(filter_name, &[values[0]])
                        }
                    })
                    .collect();
                let case = format!("{case} at position {position} of {MOST_FILTERS}");
                assert_filter_refused(
                    &router,
                    &case,
                    REGISTRY,
                    &json!({ "filters": filters }),
                    &exactly_one_value(filter_name),
                )
                .await;
            }
        }

        // The control: the same dimension narrowed to ONE value is served, whichever of
        // its values that is, so the refusal is about the COUNT and not about the
        // dimension.
        for value in values {
            let case = format!("{filter_name}={value} alone");
            let (status, response) = post(
                &router,
                &list_path(REGISTRY),
                &json!({ "filters": [filter(filter_name, &[value])] }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: one value of the dimension is served, got {status}: \
                 {response}"
            );
        }
    }
}

/// RULE: whether a filter of a dimension a record has exactly ONE value in may carry two
/// values is decided by the COUNT it carries and never by WHICH values those are, so every
/// pair of that dimension's own values is refused `400 ValidationException` with the one
/// sentence that names the filter and quotes none of its values — while every pair of the
/// values of a dimension a record carries a SET of values in is served, and so is every single
/// value of either.
///
/// The rows span every ORDERED pair of distinct values each member of
/// `RegistryRecordFilterName` declares, read off the model's own value sets
/// ([`dimension_values`]), so no pair is the one the rule was written for: a handler refusing
/// only the values of one recorded request would pass no other row. The count-and-position
/// axes of the same rule are
/// `a_filter_of_a_single_valued_dimension_must_carry_exactly_one_value`'s.
#[tokio::test]
async fn a_single_valued_dimension_is_refused_for_every_pair_of_its_own_values() {
    let router = seeded_router();
    for filter_name in REGISTRY_RECORD_FILTER_NAME_VALUES.iter().copied() {
        let values = dimension_values(filter_name);
        assert!(
            values.len() > 1,
            "case {filter_name:?}: a dimension with one value has no pair to narrow to, got \
             {values:?}"
        );
        for first in values.iter().copied() {
            // The control: that same value ALONE is served, so a pair below is refused for
            // being a pair and not for naming a value the dimension does not have.
            let case = format!("{filter_name}={first} alone");
            let (status, body) = post(
                &router,
                &list_path(REGISTRY),
                &json!({ "filters": [filter(filter_name, &[first])] }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: one value of the dimension is served, got {status}: {body}"
            );

            for second in values.iter().copied().filter(|value| *value != first) {
                let case = format!("{filter_name}={first:?} together with {second:?}");
                let body = json!({ "filters": [filter(filter_name, &[first, second])] });
                if admits_a_set_of_values(filter_name) {
                    // The contrast dimension: a record carries a SET of its values, so a
                    // filter of it narrows to the alternatives it names rather than being
                    // refused for naming two.
                    let (status, response) = post(&router, &list_path(REGISTRY), &body).await;
                    assert_eq!(
                        status, 200,
                        "case {case:?}: a dimension a record carries a set of values in takes \
                         a pair of them, got {status}: {response}"
                    );
                    continue;
                }
                assert_filter_refused(
                    &router,
                    &case,
                    REGISTRY,
                    &body,
                    &exactly_one_value(filter_name),
                )
                .await;
            }
        }
    }
}

/// A filter's single value must be one the dimension it names HAS, whatever form the
/// offending value takes: a value of the other dimension, one of its own values in
/// another casing or with a suffix, a value of another enumerated type of this model, a
/// one-character value, and a value at `FilterValue`'s published maximum length.
#[tokio::test]
async fn a_filter_value_the_named_dimension_does_not_have_is_refused() {
    let router = seeded_router();
    let longest = "x".repeat(LONGEST_FILTER_VALUE);
    for filter_name in REGISTRY_RECORD_FILTER_NAME_VALUES.iter().copied() {
        let own = dimension_values(filter_name);
        let other_dimension = REGISTRY_RECORD_FILTER_NAME_VALUES
            .iter()
            .copied()
            .find(|name| *name != filter_name)
            .expect("RegistryRecordFilterName has another member");
        let candidates: Vec<(String, String)> = vec![
            (
                "a value of the other dimension".to_string(),
                admissible_value(other_dimension).to_string(),
            ),
            (
                "one of its own values lowercased".to_string(),
                own[0].to_lowercase(),
            ),
            (
                "one of its own values uppercased".to_string(),
                own[0].to_uppercase(),
            ),
            (
                "one of its own values with a suffix".to_string(),
                format!("{}s", own[0]),
            ),
            (
                // `RegistryRecordStatus` is another enumerated type of this model, and
                // no member of either dimension.
                "a value of another enumerated type of this model".to_string(),
                "APPROVED".to_string(),
            ),
            ("a one-character value".to_string(), "x".to_string()),
            (
                "a value at FilterValue's maximum length".to_string(),
                longest.clone(),
            ),
        ];

        for (form, value) in candidates
            .into_iter()
            // A casing variant that happens to BE one of the dimension's own values is
            // no offender, so it is not a case.
            .filter(|(_, value)| !own.contains(&value.as_str()))
        {
            let case = format!("{filter_name} given {form}");
            let body = json!({ "filters": [filter(filter_name, &[value.as_str()])] });
            assert_filter_refused(&router, &case, REGISTRY, &body, &invalid_value(filter_name, &value))
                .await;
        }
    }
}

/// Both forms of an offending `values` entry read alike at EVERY position the filter list
/// admits, so the sentence is about the offending filter and not about where it sits: one
/// offender walked across a full-length list, every other element a filter the service
/// applies.
#[tokio::test]
async fn a_filter_refusal_reads_alike_at_every_position_the_list_admits() {
    let router = seeded_router();
    for filter_name in REGISTRY_RECORD_FILTER_NAME_VALUES.iter().copied() {
        let admissible = admissible_value(filter_name);
        let outside = "no-such-value";
        // (what the offending element carries, the sentence it is refused with) — the
        // offending value alone, and beside a value the dimension HAS, since every value a
        // multi-value entry carries is read.
        let offenders: [(Vec<&str>, String); 3] = [
            (vec![outside], invalid_value(filter_name, outside)),
            (
                vec![admissible, outside],
                invalid_value(filter_name, outside),
            ),
            (
                vec![outside, admissible],
                invalid_value(filter_name, outside),
            ),
        ];
        for (carried, expected) in offenders {
            for position in 1..=MOST_FILTERS {
                let filters: Vec<Value> = (1..=MOST_FILTERS)
                    .map(|at| {
                        if at == position {
                            filter(filter_name, &carried)
                        } else {
                            filter(filter_name, &[admissible])
                        }
                    })
                    .collect();
                let case = format!(
                    "{filter_name} offending at position {position} of {MOST_FILTERS}: {carried:?}"
                );
                let body = json!({ "filters": filters });
                assert_filter_refused(&router, &case, REGISTRY, &body, &expected).await;
            }
        }
    }
}

/// Whether a filter is well formed is a property of the REQUEST: the same sentence
/// whatever else the read carries — the page members at their published bounds, a
/// resumption token this service never minted, either admitted form of the registry
/// identifier — and whatever the store holds for the registry named there, including a
/// registry holding no discoverable record and one the store does not hold at all, which
/// a 404 would otherwise pre-empt.
#[tokio::test]
async fn a_filter_is_refused_before_the_registry_is_resolved_or_a_record_is_read() {
    let router = seeded_router();
    let filter_name = "recordType";
    // A value the dimension does not have, carried beside one it does, so what is wrong
    // with the entry is the value and not how many it names.
    let outside = "no-such-value";
    let offending = json!([filter(
        filter_name,
        &[admissible_value(filter_name), outside]
    )]);
    let expected = invalid_value(filter_name, outside);
    // A `RegistryIdentifier` the model admits that the store does not hold.
    let absent_registry = "zzz999999999";
    let arn_form = owner::registry_arn(REGION, REGISTRY);
    // (case, the registry the path names, the body)
    let cases: [(&str, &str, Value); 6] = [
        (
            "the offending filter alone",
            REGISTRY,
            json!({ "filters": offending }),
        ),
        (
            "beside maxResults at its published minimum",
            REGISTRY,
            json!({ "filters": offending, "maxResults": 1 }),
        ),
        (
            "beside maxResults at its published maximum",
            REGISTRY,
            json!({ "filters": offending, "maxResults": 100 }),
        ),
        (
            "beside a token this service never minted",
            REGISTRY,
            json!({ "filters": offending, "nextToken": "cGFnZQ" }),
        ),
        (
            "a registry that holds no discoverable record",
            EMPTY_REGISTRY,
            json!({ "filters": offending }),
        ),
        (
            "a registry the store does not hold",
            absent_registry,
            json!({ "filters": offending }),
        ),
    ];
    for (case, registry, body) in cases {
        assert_filter_refused(&router, case, registry, &body, &expected).await;
    }

    // The same read addressed by the identifier's ARN form.
    assert_filter_refused(
        &router,
        "the registry named by its ARN",
        &arn_form,
        &json!({ "filters": offending }),
        &expected,
    )
    .await;
}

/// The contrast, and what the refusals above are about: EVERY value the filtered
/// dimension has is served as a single-value filter — including the values this suite's
/// store holds no record for — and the page it returns carries only records that value
/// matches.
#[tokio::test]
async fn every_value_the_filtered_dimension_has_is_served_and_narrows_the_page() {
    let router = seeded_router();
    for filter_name in REGISTRY_RECORD_FILTER_NAME_VALUES.iter().copied() {
        for value in dimension_values(filter_name) {
            let case = format!("{filter_name}={value}");
            let (status, body) = post(
                &router,
                &list_path(REGISTRY),
                &json!({ "filters": [filter(filter_name, &[value])] }),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200, got {status}: {body}"
            );
            let ids = record_ids(&case, &body);
            let records = body["registryRecords"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            for record in &records {
                if filter_name == "recordType" {
                    assert_eq!(
                        record["recordType"].as_str().unwrap_or_default(),
                        value,
                        "case {case:?}: every record of the page must match the filter, got {record}"
                    );
                } else {
                    let keys: Vec<String> = record["descriptorTypes"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default()
                        .iter()
                        .map(|key| key.as_str().unwrap_or_default().to_string())
                        .collect();
                    assert!(
                        keys.iter().any(|key| key == value),
                        "case {case:?}: every record of the page must carry the descriptor key, got {keys:?} in {ids:?}"
                    );
                }
            }
        }
    }

    // One filter per dimension, each at one value: both are applied together.
    let filters: Vec<Value> = REGISTRY_RECORD_FILTER_NAME_VALUES
        .iter()
        .copied()
        .map(|filter_name| filter(filter_name, &[admissible_value(filter_name)]))
        .collect();
    let case = "one single-value filter per dimension";
    let (status, body) = post(
        &router,
        &list_path(REGISTRY),
        &json!({ "filters": filters }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200, got {status}: {body}"
    );
}

/// An engine the Agent Registry store cannot be resolved in at all: every registry and
/// record a discovery read reports is the CONTROL plane's resource, held in its slot of
/// the emulator's in-memory engine, so a service mounted on any other engine type can
/// resolve no registry. That is the second way resolving a registry fails, and it is
/// reachable no other way.
#[derive(Debug)]
struct ForeignEngine;

/// A second, unrelated engine type, so the agreement asserted below cannot be keyed to
/// one shape of foreign engine.
#[derive(Debug)]
struct ForeignEngineWithState {
    #[allow(dead_code)]
    label: String,
}

/// This service mounted on `engine`, behind the same router the emulator serves it on.
fn mounted_on<Eng: Send + Sync + 'static>(engine: Eng) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_agentregistry_agentregistry::EmulatedService::with_engine(
            std::sync::Arc::new(engine),
        ),
    );
    router
}

/// What one read answered: the HTTP status, the error code and the sentence.
async fn answer_of(
    router: &MultiServiceRouter,
    path: &str,
    body: &Value,
) -> (u16, String, String) {
    let (status, response) = post(router, path, body).await;
    (status, error_code(&response), stated(&response))
}

/// RULE: resolving the registry a request names fails in exactly two ways — the store
/// holds no such registry, and this engine carries no such store — and each of them is
/// answered by ONE modelled error at ONE status with ONE sentence, whichever of the three
/// discovery reads is the one that asked.
///
/// The rows differ along which read asked (all three, each of which resolved its registry
/// in its own handler before), which failure resolving it hit, which form of
/// `RegistryIdentifier` the request named it by (bare id at both bounds of the pattern's
/// `[a-zA-Z0-9]{12,16}` run, and the ARN form in two partitions) and — for the engine
/// condition — which engine type the service was mounted on.
///
/// The statuses and codes are the modelled ones: `ResourceNotFoundException` is
/// `httpError` 404 and `InternalServerException` is `httpError` 500
/// (`smithy_query(query="operation",
/// operation="BatchGetDiscoverableRegistryRecord,ListDiscoverableRegistryRecords,\
/// SearchDiscoverableRegistryRecords")`). Which part of the request may reach the
/// sentence follows from what the condition is a property of: the identifier for a
/// registry the store does not hold (the caller reads its own value back), and nothing of
/// the request for a store that cannot be reached.
#[tokio::test]
async fn every_read_states_a_registry_that_does_not_resolve_one_way() {
    // (the form of `RegistryIdentifier`, a value in that form naming no seeded registry)
    let identifiers: [(&str, &str); 4] = [
        ("bare id at the pattern's minimum length", "zzz999999999"),
        ("bare id at the pattern's maximum length", "ZZ99missing00000"),
        (
            "registry ARN",
            "arn:aws:agent-registry:us-east-1:000000000000:registry/zzz999999999",
        ),
        (
            "registry ARN in another partition",
            "arn:aws-us-gov:agent-registry:us-gov-west-1:000000000000:registry/zzz999999999",
        ),
    ];

    // (the condition, the router serving it, the modelled status and code it is answered
    //  with, whether the identifier the request named is part of the sentence)
    let conditions: [(&str, MultiServiceRouter, u16, &str, bool); 3] = [
        (
            "a registry the store does not hold",
            seeded_router(),
            404,
            "ResourceNotFoundException",
            true,
        ),
        (
            "an engine carrying no Agent Registry store",
            mounted_on(ForeignEngine),
            500,
            "InternalServerException",
            false,
        ),
        (
            "an engine of another shape carrying no Agent Registry store",
            mounted_on(ForeignEngineWithState {
                label: "no Agent Registry store".to_string(),
            }),
            500,
            "InternalServerException",
            false,
        ),
    ];

    for (condition, router, expected_status, expected_code, states_identifier) in conditions {
        for (form, identifier) in identifiers {
            let mut stated_by: Vec<(&str, String)> = Vec::new();
            for (operation, path, body) in reads_of(identifier) {
                let case = format!("{operation} on {condition}, named by a {form}");
                let (status, code, message) = answer_of(&router, &path, &body).await;
                assert_eq!(
                    status, expected_status,
                    "case {case:?}: expected {expected_status}, got {status} ({code:?}: \
                     {message:?})"
                );
                assert!(
                    code.contains(expected_code),
                    "case {case:?}: expected {expected_code}, got {code:?}: {message:?}"
                );
                assert_eq!(
                    message.contains(identifier),
                    states_identifier,
                    "case {case:?}: expected the identifier stated in the sentence: \
                     {states_identifier}, got {message:?}"
                );
                assert!(
                    !message.is_empty(),
                    "case {case:?}: expected a sentence, got {message:?}"
                );
                stated_by.push((operation, message));
            }
            let (first_read, first_sentence) = stated_by
                .first()
                .cloned()
                .expect("every condition is asked of the three reads");
            for (operation, message) in &stated_by {
                assert_eq!(
                    message, &first_sentence,
                    "case {condition:?} named by a {form:?}: {operation} words it \
                     {message:?} where {first_read} words it {first_sentence:?}"
                );
            }
        }
    }
}

/// The contrast, so the agreement above is about a registry that did not resolve and not
/// about the reads answering alike whatever happens: on the engine that DOES carry the
/// store, every one of the three reads serves the registries it holds.
#[tokio::test]
async fn a_registry_that_resolves_is_served_by_every_read() {
    let router = seeded_router();
    for registry in [REGISTRY, EMPTY_REGISTRY] {
        for (operation, path, body) in reads_of(registry) {
            let case = format!("{operation} on {registry}");
            let (status, code, message) = answer_of(&router, &path, &body).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200, got {status} ({code:?}: {message:?})"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The page-size bound in force, and the refusal of a value past it
// ---------------------------------------------------------------------------

/// The upper bounds `maxResults` carries on the two paginated reads, from the model:
/// `@range{min:1,max:100}` on `ListDiscoverableRegistryRecords` and
/// `@range{min:1,max:50}` with `@default: 10` on `SearchDiscoverableRegistryRecords`,
/// whose own member doc narrows the search's range per ranking method — "Valid values
/// are 1 through 50 when `searchType` is `KEYWORD`, and 1 through 20 when it is `HYBRID`
/// or `SEMANTIC`" (`smithy_query(query="operation",
/// operation="ListDiscoverableRegistryRecords,SearchDiscoverableRegistryRecords")`).
const LIST_MAX_RESULTS_MAX: usize = 100;
const SEARCH_KEYWORD_MAX_RESULTS_MAX: usize = 50;
const SEARCH_SIMILARITY_MAX_RESULTS_MAX: usize = 20;

/// The requirement clause a value above an inclusive upper bound broke, as a constraint
/// violation states it.
fn at_most(bound: usize) -> String {
    format!("Member must have value less than or equal to {bound}")
}

/// The whole sentence a refusal of `member` for that bound carries: the clause inside
/// the error-count envelope, with no value half.
fn past_the_bound(member: &str, bound: usize) -> String {
    one_error(&format!(
        "Value at '{member}' failed to satisfy constraint: {}",
        at_most(bound)
    ))
}

/// A search over `registry` for a page of `max_results`, ranked by `search_type` when the
/// case names one — so a request that names none really carries none on the wire. The
/// query has no term, so every discoverable record of the registry is a result and what
/// bounds the answer is the page size alone.
fn search_page_of(registry: &str, search_type: Option<&str>, max_results: i64) -> Value {
    let mut body = json!({
        "searchQuery": "",
        "registryIds": [registry],
        "maxResults": max_results,
    });
    if let Some(named) = search_type {
        body["searchType"] = json!(named);
    }
    body
}

/// RULE: a page size past the upper bound IN FORCE for the request — the `@range` maximum
/// the model declares, or the narrower maximum the request's own ranking method documents
/// — is refused `400 ValidationException` in the one constraint-violation envelope this
/// endpoint states: the error count, `Value at '<member>' failed to satisfy constraint:`
/// and the requirement naming that bound. Which bound was in force is the only thing that
/// varies with the request; the value it carried is quoted nowhere, so a caller reads the
/// limit it must respect rather than its own value back.
///
/// The rows span what the rule generalises over: which read was asked, which ranking
/// method the search names (including none), whether the bound in force is the modelled
/// one or the narrower documented one, and how far past it the value sits.
#[tokio::test]
async fn a_page_size_past_the_bound_in_force_states_that_bound_and_quotes_no_value() {
    let router = seeded_router();
    let search = "/discoverable-records-search";
    let list = list_path(REGISTRY);
    // (case, path, body, the bound in force, the value the request carried)
    let cases: [(&str, &str, Value, usize, i64); 7] = [
        (
            "search naming no ranking method, one past the bound its default documents",
            search,
            search_page_of(REGISTRY, None, 21),
            SEARCH_SIMILARITY_MAX_RESULTS_MAX,
            21,
        ),
        (
            "search HYBRID, well past its documented bound",
            search,
            search_page_of(REGISTRY, Some("HYBRID"), 35),
            SEARCH_SIMILARITY_MAX_RESULTS_MAX,
            35,
        ),
        (
            "search SEMANTIC at the modelled maximum, which its own bound refuses",
            search,
            search_page_of(REGISTRY, Some("SEMANTIC"), 50),
            SEARCH_SIMILARITY_MAX_RESULTS_MAX,
            50,
        ),
        (
            "search KEYWORD one past the maximum its own bound admits",
            search,
            search_page_of(REGISTRY, Some("KEYWORD"), 51),
            SEARCH_KEYWORD_MAX_RESULTS_MAX,
            51,
        ),
        (
            "search KEYWORD far past that maximum",
            search,
            search_page_of(REGISTRY, Some("KEYWORD"), 9_999),
            SEARCH_KEYWORD_MAX_RESULTS_MAX,
            9_999,
        ),
        (
            "list one past its modelled maximum",
            &list,
            json!({ "maxResults": 101 }),
            LIST_MAX_RESULTS_MAX,
            101,
        ),
        (
            "list far past its modelled maximum",
            &list,
            json!({ "maxResults": 4_096 }),
            LIST_MAX_RESULTS_MAX,
            4_096,
        ),
    ];

    for (case, path, body, bound, carried) in cases {
        let (status, response) = post(&router, path, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {response}"
        );
        let code = error_code(&response);
        assert!(
            code.contains("ValidationException"),
            "case {case:?}: expected a ValidationException, got {code:?}: {response}"
        );
        let expected = past_the_bound("maxResults", bound);
        let actual = stated(&response);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
        assert!(
            !actual.contains(&carried.to_string()),
            "case {case:?}: the refusal may not carry the rejected value {carried}, \
             got {actual:?}"
        );
        if let Some(reason) = response["reason"].as_str() {
            assert_eq!(
                reason, REASON_FIELD_VALIDATION_FAILED,
                "case {case:?}: expected reason {REASON_FIELD_VALIDATION_FAILED:?}, \
                 got {reason:?}"
            );
        }
        // The structured member list, where the refusal carries one, states the same
        // member and the same requirement as the sentence.
        if let Some(fields) = response["fieldList"].as_array() {
            let reported: Vec<(String, String)> = fields
                .iter()
                .map(|field| {
                    (
                        field["name"].as_str().unwrap_or_default().to_string(),
                        field["message"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect();
            assert_eq!(
                reported,
                vec![("maxResults".to_string(), at_most(bound))],
                "case {case:?}: expected the member list to name maxResults and its bound, \
                 got {reported:?}"
            );
        }
    }
}

/// The other direction, so the refusals above are about the bound in force and not about
/// the member: a page size AT the bound each ranking method admits is served, and the page
/// carries every discoverable record up to that many.
#[tokio::test]
async fn a_page_size_at_the_bound_in_force_is_served_by_every_ranking_method() {
    let router = seeded_router();
    let search = "/discoverable-records-search";
    let bulk = list_path(BULK_REGISTRY);
    // The registry's whole discoverable set, read at the list's published maximum: the
    // count a page bounded above it carries, taken from the store rather than restated.
    let (status, response) = post(
        &router,
        &bulk,
        &json!({ "maxResults": LIST_MAX_RESULTS_MAX }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the whole discoverable set must be served, got {status}: {response}"
    );
    let discoverable = record_ids("the whole discoverable set", &response).len();
    assert!(
        discoverable > 1,
        "the bulk registry must hold more than one discoverable record, got {discoverable}"
    );

    // (case, path, body, the page size asked for)
    let cases: [(&str, &str, Value, usize); 7] = [
        (
            "search SEMANTIC at the maximum its doc admits",
            search,
            search_page_of(BULK_REGISTRY, Some("SEMANTIC"), 20),
            SEARCH_SIMILARITY_MAX_RESULTS_MAX,
        ),
        (
            "search HYBRID at the maximum its doc admits",
            search,
            search_page_of(BULK_REGISTRY, Some("HYBRID"), 20),
            SEARCH_SIMILARITY_MAX_RESULTS_MAX,
        ),
        (
            "search naming no ranking method, at that same maximum",
            search,
            search_page_of(BULK_REGISTRY, None, 20),
            SEARCH_SIMILARITY_MAX_RESULTS_MAX,
        ),
        (
            "search KEYWORD at the modelled maximum",
            search,
            search_page_of(BULK_REGISTRY, Some("KEYWORD"), 50),
            SEARCH_KEYWORD_MAX_RESULTS_MAX,
        ),
        (
            "search HYBRID below its bound",
            search,
            search_page_of(BULK_REGISTRY, Some("HYBRID"), 2),
            2,
        ),
        (
            "list at its modelled maximum",
            &bulk,
            json!({ "maxResults": LIST_MAX_RESULTS_MAX }),
            LIST_MAX_RESULTS_MAX,
        ),
        (
            "list below its modelled maximum",
            &bulk,
            json!({ "maxResults": 3 }),
            3,
        ),
    ];

    for (case, path, body, requested) in cases {
        let (status, response) = post(&router, path, &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status}: {response}"
        );
        let served = record_ids(case, &response).len();
        let expected = requested.min(discoverable);
        assert_eq!(
            served, expected,
            "case {case:?}: expected {expected} records, got {served}"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 7: the values a filter dimension admits and how a record is read in it
// are one and the same table.
// ---------------------------------------------------------------------------

/// The registry this rule seeds its own records into, so every value either dimension
/// admits is carried by a record and absent from another. A bare `RegistryIdentifier`
/// (`[a-zA-Z0-9]{12,16}`).
const FILTER_TABLE_REGISTRY: &str = "filtertbl001";

/// A `FilterValue` no member of `RegistryRecordFilterName` has, so it is refused whichever
/// dimension names it.
pub(crate) const NO_DIMENSION_HAS_IT: &str = "no-such-value";

/// 2026-01-01T00:00:00Z, the instant every record below was created: this rule is about
/// which dimension a filter reads, so no row varies over a timestamp.
const DIMENSION_CREATED_AT_SECS: i64 = 1_767_225_600;

/// One seeded record, stated by what each filter dimension reads off it.
struct DimensionRow {
    record_id: String,
    record_type: &'static str,
    descriptor_keys: Vec<&'static str>,
}

/// One record per value of each dimension, plus one carrying no descriptor entry at all.
///
/// `RecordType` has six values and `Descriptors` seven entry keys, so the longer of the two
/// model sets decides the record count and the shorter one cycles. Every value of either
/// dimension is then carried by at least one record and absent from at least one other, so
/// a filter that is applied narrows the page, and one that reads nothing off a record shows
/// up as a page that is empty.
fn dimension_rows() -> Vec<DimensionRow> {
    let records = RECORD_TYPE_VALUES.len().max(DESCRIPTOR_TYPE_KEYS.len());
    let mut rows: Vec<DimensionRow> = (0..records)
        .map(|index| DimensionRow {
            // `RecordIdentifier` is modelled `[a-zA-Z0-9]{12}`, and the page is cut in
            // record-id order, which these ids ascend in.
            record_id: format!("fil{index:09}"),
            record_type: RECORD_TYPE_VALUES[index % RECORD_TYPE_VALUES.len()],
            descriptor_keys: vec![DESCRIPTOR_TYPE_KEYS[index % DESCRIPTOR_TYPE_KEYS.len()]],
        })
        .collect();
    rows.push(DimensionRow {
        record_id: format!("fil{records:09}"),
        record_type: RECORD_TYPE_VALUES[0],
        descriptor_keys: Vec::new(),
    });
    rows
}

/// The owner-held descriptor set carrying exactly `keys`, one arm per descriptor entry key
/// the model declares (`DESCRIPTOR_TYPE_KEYS`, the member names of
/// `smithy_query(query="shape", shape="Descriptors")`). Each entry is at its empty value:
/// this rule reads the KEYS a record carries, not what one holds.
fn descriptors_carrying(keys: &[&str]) -> Descriptors {
    let mut descriptors = Descriptors::default();
    for key in keys {
        match *key {
            "mcpServer" => descriptors.mcp_server = Some(McpServerDescriptor::default()),
            "a2aAgentCard" => descriptors.a2a_agent_card = Some(A2aAgentCardDescriptor::default()),
            "agentSkillsDefinition" => {
                descriptors.agent_skills_definition =
                    Some(AgentSkillsDefinitionDescriptor::default())
            }
            "custom" => descriptors.custom = Some(CustomDescriptor::default()),
            "http" => descriptors.http = Some(HttpDescriptor::default()),
            "agui" => descriptors.agui = Some(AgUiDescriptor::default()),
            "signatureAgentCard" => {
                descriptors.signature_agent_card = Some(SignatureAgentCardDescriptor::default())
            }
            other => panic!("{other:?} is no member of Descriptors"),
        }
    }
    descriptors
}

/// A router over a store holding `rows` as the discoverable records of
/// [`FILTER_TABLE_REGISTRY`], written through the plane that OWNS registry records.
fn dimension_router(rows: &[DimensionRow]) -> MultiServiceRouter {
    let (router, engine) = seeded_router_with_engine();
    for row in rows {
        seed_record(
            &engine,
            FILTER_TABLE_REGISTRY,
            Seeded::new(
                row.record_id.clone(),
                format!("record-{}", row.record_id),
                row.record_type,
                "1.0.0",
                STATUS_APPROVED,
                DateTime::from_secs(DIMENSION_CREATED_AT_SECS),
            )
            .with_descriptors(descriptors_carrying(&row.descriptor_keys)),
        );
    }
    router
}

/// Whether `row` carries `value` in the dimension `filter_name` names, as the rows STATE
/// the record rather than as the handler reads it.
fn row_carries(row: &DimensionRow, filter_name: &str, value: &str) -> bool {
    match filter_name {
        "recordType" => row.record_type == value,
        "descriptorType" => row.descriptor_keys.contains(&value),
        other => panic!("{other:?} is no member of RegistryRecordFilterName"),
    }
}

/// The record ids of the rows carrying every `(dimension, value)` pair of `carried`, in the
/// record-id order a page is cut in: what the list read owes for those filters.
fn records_carrying(rows: &[DimensionRow], carried: &[(&str, &str)]) -> Vec<String> {
    rows.iter()
        .filter(|row| {
            carried
                .iter()
                .all(|(filter_name, value)| row_carries(row, filter_name, value))
        })
        .map(|row| row.record_id.clone())
        .collect()
}

/// The record ids the list read of [`FILTER_TABLE_REGISTRY`] serves for `body`, in page
/// order.
async fn listed(router: &MultiServiceRouter, case: &str, body: &Value) -> Vec<String> {
    let (status, response) = post(router, &list_path(FILTER_TABLE_REGISTRY), body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200, got {status}: {response}"
    );
    record_ids(case, &response)
}

/// THE RULE: which values a registry-record filter dimension admits and how a record is
/// read in that dimension are ONE table, so a value the list read ADMITS is exactly a value
/// it can read off a record: every value of every `RegistryRecordFilterName` member is
/// served and returns the records carrying it, a value outside that set is refused instead
/// of narrowing to nothing, and two filters are applied as the conjunction of the same
/// readers.
///
/// The cases span what that rule generalises over: both members of
/// `RegistryRecordFilterName`, every value each of them admits (`RECORD_TYPE_VALUES` and
/// `DESCRIPTOR_TYPE_KEYS`, the model's own sets), records carrying one value of a dimension
/// and a record carrying none of it, every pair of values the two dimensions can be filtered
/// on at once, and — the other half of the same table — a value of the other dimension and
/// a value no dimension has.
#[tokio::test]
async fn every_value_a_filter_dimension_admits_is_also_read_off_a_record() {
    let rows = dimension_rows();
    let router = dimension_router(&rows);

    // What the store holds, so every expectation below is about the filter and not about
    // the seeding: an unfiltered read serves every seeded record.
    let every_record: Vec<String> = rows.iter().map(|row| row.record_id.clone()).collect();
    let case = "no filter";
    let ids = listed(&router, case, &json!({})).await;
    assert_eq!(
        ids, every_record,
        "case {case:?}: expected every seeded record {every_record:?}, got {ids:?}"
    );

    // The reader half: every value a dimension admits is served, and the page is the
    // records that carry it.
    for filter_name in REGISTRY_RECORD_FILTER_NAME_VALUES.iter().copied() {
        for value in dimension_values(filter_name) {
            let case = format!("{filter_name}={value}");
            let expected = records_carrying(&rows, &[(filter_name, value)]);
            assert!(
                !expected.is_empty(),
                "case {case:?}: a record must carry this value for the read to be exercised"
            );
            assert!(
                expected.len() < every_record.len(),
                "case {case:?}: the value must narrow the page, got all {} records",
                expected.len()
            );
            let body = json!({ "filters": [filter(filter_name, &[value])] });
            let ids = listed(&router, &case, &body).await;
            assert_eq!(
                ids, expected,
                "case {case:?}: expected {expected:?}, got {ids:?}"
            );
        }
    }

    // Both dimensions at once: the page is the conjunction of those same readers, over
    // every pair of values the two dimensions admit.
    for record_type in RECORD_TYPE_VALUES.iter().copied() {
        for key in DESCRIPTOR_TYPE_KEYS {
            let case = format!("recordType={record_type} and descriptorType={key}");
            let expected = records_carrying(
                &rows,
                &[("recordType", record_type), ("descriptorType", key)],
            );
            let body = json!({ "filters": [
                filter("recordType", &[record_type]),
                filter("descriptorType", &[key]),
            ] });
            let ids = listed(&router, &case, &body).await;
            assert_eq!(
                ids, expected,
                "case {case:?}: expected {expected:?}, got {ids:?}"
            );
        }
    }

    // The admissibility half of the same table: a value outside the set a dimension admits
    // is refused rather than applied, so the values a dimension serves are exactly the ones
    // the table pairs with the reader above.
    for filter_name in REGISTRY_RECORD_FILTER_NAME_VALUES.iter().copied() {
        let mut outside: Vec<(String, String)> = REGISTRY_RECORD_FILTER_NAME_VALUES
            .iter()
            .copied()
            .filter(|name| *name != filter_name)
            .map(|other| {
                (
                    format!("a value of the {other} dimension"),
                    admissible_value(other).to_string(),
                )
            })
            .collect();
        outside.push((
            "a value no dimension has".to_string(),
            NO_DIMENSION_HAS_IT.to_string(),
        ));
        for (form, value) in outside {
            let case = format!("{filter_name} given {form}");
            let body = json!({ "filters": [filter(filter_name, &[value.as_str()])] });
            assert_filter_refused(
                &router,
                &case,
                FILTER_TABLE_REGISTRY,
                &body,
                &invalid_value(filter_name, &value),
            )
            .await;
        }
    }
}

// ---------------------------------------------------------------------------
// Rule 8: which NAMES a `filters` entry may carry comes from that same one table.
// ---------------------------------------------------------------------------

/// Names `RegistryRecordFilterName` does not declare, in the forms a caller reaches for: a
/// name this model spells nowhere, a declared name in another casing, a declared name with a
/// suffix, a declared name written with a separator, and the empty string. Each is a value
/// outside the enumerated type `RegistryRecordFilter$name` targets
/// (`smithy_query(query="shape", shape="RegistryRecordFilter")`), so the validating walk
/// refuses it before the read's own handler runs.
const NAMES_THE_TYPE_DOES_NOT_DECLARE: [&str; 5] = [
    "no-such-filter-name",
    "RECORDTYPE",
    "recordTypes",
    "descriptor_type",
    "",
];

/// The member path the validating walk states a clause about the FIRST filter's name at, as
/// `tests/all/enum_value_set_order.rs` pins the whole sentence.
const FIRST_FILTER_NAME_PATH: &str = "filters.1.member.name";

/// What tells a refusal about a filter's NAME from one about its value: the fixed part of
/// the sentence a read would state for a name no dimension of its table is read in. The
/// enumerated type above answers such a name first, so this fragment reaches no caller — and
/// a declared name, which that type admits, must never draw it either.
const NAME_REFUSAL_FRAGMENT: &str = "is not a supported filter name";

/// THE RULE: which names a `filters` entry may carry and which values each of those names
/// narrows its dimension to come from the ONE dimension table, so a name is admissible
/// exactly when the read can narrow by it: every name `RegistryRecordFilterName` declares is
/// served and narrows the page by that dimension's own reader, a name the type does not
/// declare is answered by that type's own constraint clause, and the only filter refusals a
/// caller can read back are the ones about a filter's `values` — never one about a name the
/// type already admitted.
///
/// The rows span what the rule generalises over: both members of
/// `RegistryRecordFilterName` (through this crate's generated catalogue of it), the first and
/// the last value each of those dimensions admits, values outside a dimension's set (a value
/// of the other dimension and one no dimension has), five forms of name the type does not
/// declare, and — since one loop now decides a filter's name, its value count and its value
/// — requests carrying two filters, where the refusal is the first offending filter's in
/// request order.
#[tokio::test]
async fn the_names_a_filter_may_carry_are_the_dimensions_whose_values_it_narrows() {
    let rows = dimension_rows();
    let router = dimension_router(&rows);

    // Every name the model declares resolves to a dimension of that table: the read serves
    // it and narrows the page by that dimension's own reader, rather than refusing it as a
    // name it reads no record in.
    for filter_name in REGISTRY_RECORD_FILTER_NAME_VALUES.iter().copied() {
        let values = dimension_values(filter_name);
        let first = values[0];
        let last = *values.last().expect("a dimension admits at least one value");
        for value in [first, last] {
            let case = format!("{filter_name}={value} is admitted and narrows the page");
            let expected = records_carrying(&rows, &[(filter_name, value)]);
            assert!(
                !expected.is_empty(),
                "case {case:?}: a record must carry this value for the read to be exercised"
            );
            let body = json!({ "filters": [filter(filter_name, &[value])] });
            let ids = listed(&router, &case, &body).await;
            assert_eq!(
                ids, expected,
                "case {case:?}: expected {expected:?}, got {ids:?}"
            );
        }

        // A name the type declares is never refused for its NAME: a filter carrying it and
        // a value its dimension does not have is refused about that VALUE, whichever form
        // the offending value takes.
        let other = REGISTRY_RECORD_FILTER_NAME_VALUES
            .iter()
            .copied()
            .find(|name| *name != filter_name)
            .expect("RegistryRecordFilterName has another member");
        for value in [admissible_value(other), NO_DIMENSION_HAS_IT] {
            let case = format!("{filter_name} given {value}");
            let body = json!({ "filters": [filter(filter_name, &[value])] });
            assert_filter_refused(
                &router,
                &case,
                FILTER_TABLE_REGISTRY,
                &body,
                &invalid_value(filter_name, value),
            )
            .await;
        }
    }

    // A name the enumerated type does not declare is answered by that type's own clause,
    // stated at the member the name sits at — so the sentence a read would state for a name
    // no dimension is read in reaches no caller, which is why the admissible-name set has to
    // be the table the values come from.
    let well_formed_value = admissible_value(REGISTRY_RECORD_FILTER_NAME_VALUES[0]);
    for name in NAMES_THE_TYPE_DOES_NOT_DECLARE {
        let case = format!("a filter named {name:?}");
        let body = json!({ "filters": [filter(name, &[well_formed_value])] });
        let (status, response) = post(&router, &list_path(FILTER_TABLE_REGISTRY), &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {response}"
        );
        let code = error_code(&response);
        assert!(
            code.contains("ValidationException"),
            "case {case:?}: expected a ValidationException, got {code:?}: {response}"
        );
        let actual = stated(&response);
        assert!(
            actual.contains(FIRST_FILTER_NAME_PATH),
            "case {case:?}: expected a clause at {FIRST_FILTER_NAME_PATH:?}, got {actual:?}"
        );
        assert!(
            !actual.contains(NAME_REFUSAL_FRAGMENT),
            "case {case:?}: no caller reads a sentence about an unsupported filter name, got \
             {actual:?}"
        );
    }

    // One loop decides a filter's name and its values, so a request carrying two filters is
    // refused about the first offending filter in request order — and a request whose filters
    // are all well formed is served.
    let first_name = REGISTRY_RECORD_FILTER_NAME_VALUES[0];
    let second_name = REGISTRY_RECORD_FILTER_NAME_VALUES
        .iter()
        .copied()
        .find(|name| *name != first_name)
        .expect("RegistryRecordFilterName has another member");
    let admitted_first = admissible_value(first_name);
    let admitted_second = admissible_value(second_name);
    // (case, the two filters the request carries, the sentence it is refused with)
    let ordered: [(&str, Value, String); 3] = [
        (
            "the first filter's multi-value entry offends and the second's value does too",
            json!([
                filter(first_name, &[admitted_first, NO_DIMENSION_HAS_IT]),
                filter(second_name, &[NO_DIMENSION_HAS_IT]),
            ]),
            invalid_value(first_name, NO_DIMENSION_HAS_IT),
        ),
        (
            "the first filter is well formed and the second's value offends",
            json!([
                filter(first_name, &[admitted_first]),
                filter(second_name, &[NO_DIMENSION_HAS_IT]),
            ]),
            invalid_value(second_name, NO_DIMENSION_HAS_IT),
        ),
        (
            "the first filter's value offends and the second's multi-value entry does too",
            json!([
                filter(first_name, &[NO_DIMENSION_HAS_IT]),
                filter(second_name, &[admitted_second, NO_DIMENSION_HAS_IT]),
            ]),
            invalid_value(first_name, NO_DIMENSION_HAS_IT),
        ),
    ];
    for (case, filters, expected) in ordered {
        let body = json!({ "filters": filters });
        assert_filter_refused(&router, case, FILTER_TABLE_REGISTRY, &body, &expected).await;
    }

    let case = "both dimensions filtered at once, each by a value it admits";
    let expected = records_carrying(
        &rows,
        &[(first_name, admitted_first), (second_name, admitted_second)],
    );
    let body = json!({ "filters": [
        filter(first_name, &[admitted_first]),
        filter(second_name, &[admitted_second]),
    ] });
    let ids = listed(&router, case, &body).await;
    assert_eq!(
        ids, expected,
        "case {case:?}: expected {expected:?}, got {ids:?}"
    );
}

// ---------------------------------------------------------------------------
// RULE 9: which modelled shape a refused `nextToken` is answered in.
//
// `reason` is a modelled enum member of `ValidationException` and `fieldList` a modelled
// list member of it (`smithy_query(query="shape", shape="ValidationException")`), so those
// are the members a client tells one class of refused token from the other by. This service
// has two paginated reads and they answer those classes alike: a string this service never
// issued is no position at all and so cannot be PARSED as one (`CannotParse`, naming no
// field, because the value is no field's value gone wrong), while a token it DID issue that
// the request may not resume with is a well-formed value of the member it arrived in that
// broke a rule on it (`FieldValidationFailed`, with a `fieldList` entry naming `nextToken`
// and stating that rule).
// ---------------------------------------------------------------------------

/// The whole sentence a paginated read answers a string it never issued with. Spelled here
/// rather than read off the crate, so the wording this suite pins is the wording a client
/// reads.
pub(crate) const TOKEN_NOT_ISSUED: &str =
    "nextToken is not a pagination token this service issued.";

/// The rule a request replaying a LIST token issued for another registry broke: the registry
/// a token was issued for is part of the position it names.
pub(crate) const TOKEN_OTHER_REGISTRY: &str =
    "the request must name the registryId of the request this pagination token was returned \
     for.";

/// The rule a request replaying a SEARCH token for another search broke — `nextToken`'s own
/// doc: "send the same `searchQuery`, `registryIds`, `filters`, and `searchType` that you
/// used for the first page".
const TOKEN_OTHER_SEARCH: &str =
    "the request must repeat the searchQuery, registryIds, filters and searchType of the \
     request this pagination token was returned for.";

/// The rule a request replaying a SEARCH token past its documented lifetime broke, in the
/// unit `nextToken`'s doc states it in: "A pagination token expires 15 minutes after the
/// service returns the first page."
const TOKEN_EXPIRED: &str =
    "the pagination token expired: a token expires 15 minutes after the first page is \
     returned.";

/// `ValidationExceptionReason$CannotParse`, one of the model's own members of that enum.
pub(crate) const REASON_CANNOT_PARSE: &str = "CannotParse";

/// The query the bulk registry is searched for below, and the page size that truncates that
/// search — so a first page carries a token at all.
const BULK_QUERY: &str = "bulk";
const BULK_PAGE: usize = 5;

/// What a refused `nextToken` IS, which is what decides the modelled shape of the refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TokenClass {
    /// No token this service issued: it names no position at all.
    NotIssued,
    /// A token this service issued that the request may not resume with, carrying the rule
    /// the request broke.
    NotResumable(&'static str),
}

/// A registry's ARN, the other form a `RegistryIdentifier` may name one in.
fn registry_arn_of(registry_id: &str) -> String {
    format!("arn:aws:agent-registry:{REGION}:000000000000:registry/{registry_id}")
}

/// The modelled shape `class` is answered in: the status, the error code, the `reason`, the
/// whole sentence, and the `fieldList` — naming `nextToken` for a token this service issued,
/// absent for a value it did not.
fn assert_token_refused(case: &str, class: TokenClass, status: u16, body: &Value) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400, got {status}: {body}"
    );
    assert!(
        error_code(body).contains("ValidationException"),
        "case {case:?}: expected a ValidationException, got {body}"
    );
    let (expected_reason, expected_message, expected_field_list) = match class {
        TokenClass::NotIssued => (REASON_CANNOT_PARSE, TOKEN_NOT_ISSUED.to_string(), None),
        TokenClass::NotResumable(rule) => (
            REASON_FIELD_VALIDATION_FAILED,
            format!("nextToken: {rule}"),
            Some(json!([{ "name": "nextToken", "message": rule }])),
        ),
    };
    assert_eq!(
        body["reason"].as_str(),
        Some(expected_reason),
        "case {case:?}: expected reason {expected_reason:?}, got {body}"
    );
    assert_eq!(
        stated(body),
        expected_message,
        "case {case:?}: expected {expected_message:?}, got {body}"
    );
    assert_eq!(
        body.get("fieldList"),
        expected_field_list.as_ref(),
        "case {case:?}: expected fieldList {expected_field_list:?}, got {body}"
    );
    assert!(
        body.get("registryRecords").is_none(),
        "case {case:?}: a refused read must report no page, got {body}"
    );
}

/// Values no paginated read of this service ever issued, in the forms a caller can send
/// them: (case, the value).
///
/// `position` is the payload the read under test writes INSIDE a token, so the assembled rows
/// name a position of exactly the right shape and are refused for carrying no authenticator
/// this store accepts rather than for how they are spelled.
fn never_issued(position: &str) -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = [
        ("a value that is no token at all", "not-a-token"),
        ("a record id sent as a token", WELL_FORMED_RECORD_ID),
        ("hexadecimal carrying no token payload", "ffff"),
        // `nextToken` is modelled a string of 1..4096 characters with no pattern
        // (`smithy_query(query="operation", operation="ListDiscoverableRegistryRecords")`),
        // so a caller may send a value in any encoding inside that length; one this service
        // does not mint tokens in is one it did not mint.
        ("a token in another encoding", "cGFnZQ"),
    ]
    .iter()
    .map(|(case, token)| ((*case).to_string(), (*token).to_string()))
    .collect();
    rows.extend(caller_assembled(position));
    rows
}

/// The LIST read answers the two classes of refused `nextToken` in the two modelled shapes
/// they get, and serves the token the registry the request names was issued for.
///
/// The rows span the form of a value no read issued (a plain string, a record id,
/// hexadecimal carrying no payload, another encoding, a position the caller assembled —
/// alone, behind an authenticator it made up, and under another store's key — and a token
/// the sibling search read issued, whose position is of another shape) and, for a token this
/// read DID issue, the registry it is replayed against: another registry the store holds, one
/// holding no discoverable record, one the store does not hold, and another registry named by
/// its ARN.
#[tokio::test]
async fn the_list_read_answers_each_class_of_refused_token_in_its_own_shape() {
    let router = seeded_router();

    for (case, token) in never_issued(&format!("{TOKEN_PREFIX}{REGISTRY}:{}", DISCOVERABLE[0])) {
        let (status, body) = post(
            &router,
            &list_path(REGISTRY),
            &json!({ "nextToken": token }),
        )
        .await;
        assert_token_refused(&case, TokenClass::NotIssued, status, &body);
    }

    // The sibling SEARCH read mints its position under the same version tag, so a token IT
    // issued is no position of this walk — the payload is of another shape — rather than one
    // naming another registry: the class is "no token this read issued".
    let mut search = search_body(BULK_REGISTRY, BULK_QUERY, Some(KEYWORD));
    search["maxResults"] = json!(BULK_PAGE);
    let search_token =
        first_page_token(&router, "the first page of a keyword search", &search).await;
    let (status, body) = post(
        &router,
        &list_path(BULK_REGISTRY),
        &json!({ "nextToken": search_token }),
    )
    .await;
    assert_token_refused(
        "a token the sibling search read issued",
        TokenClass::NotIssued,
        status,
        &body,
    );

    // A token this read really issued, replayed against a registry it was not issued for.
    // The refusal is about the REQUEST, so it does not wait for the registry to resolve.
    let issued_for_bulk = list_token(&router, BULK_REGISTRY).await;
    let issued_for_registry = list_token(&router, REGISTRY).await;
    let other_arn = registry_arn_of(BULK_REGISTRY);
    let replays: [(&str, &str, &str); 5] = [
        (
            "a token issued for another registry the store holds",
            &issued_for_bulk,
            REGISTRY,
        ),
        (
            "a token issued for the first registry, replayed against the bulk one",
            &issued_for_registry,
            BULK_REGISTRY,
        ),
        (
            "a token replayed against a registry holding no discoverable record",
            &issued_for_registry,
            EMPTY_REGISTRY,
        ),
        (
            "a token replayed against a registry the store does not hold",
            &issued_for_registry,
            "zzz999999999",
        ),
        (
            "a token replayed against another registry named by its ARN",
            &issued_for_registry,
            &other_arn,
        ),
    ];
    for (case, token, registry) in replays {
        let (status, body) = post(
            &router,
            &list_path(registry),
            &json!({ "nextToken": token, "maxResults": 1 }),
        )
        .await;
        assert_token_refused(
            case,
            TokenClass::NotResumable(TOKEN_OTHER_REGISTRY),
            status,
            &body,
        );
    }

    // The contrast: the same token replayed by the request it WAS issued for resumes the
    // walk, in either form that request may name its registry in.
    for (case, identifier) in [
        ("the registry the token was issued for", REGISTRY.to_string()),
        ("that registry named by its ARN", registry_arn_of(REGISTRY)),
    ] {
        let (status, body) = post(
            &router,
            &list_path(&identifier),
            &json!({ "nextToken": issued_for_registry.clone(), "maxResults": 1 }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a token issued for this registry must resume it, got {status}: {body}"
        );
        assert_eq!(
            record_ids(case, &body),
            vec![DISCOVERABLE[1].to_string()],
            "case {case:?}: the walk must resume after the record its page stopped on, got {body}"
        );
    }
}

/// The SEARCH read answers those same two classes in those same two shapes: one class of
/// mistake cannot read one way from one paginated read and another way from its sibling.
///
/// The rows span the same forms of a value no read issued — the sibling list read's own token
/// among them — and every rule this read states about a token it DID issue: each of the four
/// members `nextToken`'s doc names changed in turn, and a token whose documented lifetime has
/// passed.
#[tokio::test]
async fn the_search_read_answers_each_class_of_refused_token_in_its_own_shape() {
    let (router, engine) = seeded_router_with_engine();
    let mut request = search_body(BULK_REGISTRY, BULK_QUERY, Some(KEYWORD));
    request["maxResults"] = json!(BULK_PAGE);
    let fingerprint =
        SearchFingerprint::of(BULK_QUERY, &[BULK_REGISTRY.to_string()], None, KEYWORD);
    // Inside the documented lifetime, so an assembled row is refused for its authenticator
    // and not for the expiry it carries.
    let expires_at = search_page::now_secs() + search_page::TOKEN_LIFETIME.as_secs() / 2;

    for (case, token) in never_issued(&format!(
        "{TOKEN_PREFIX}{expires_at}:{BULK_PAGE}:{}",
        fingerprint.as_str()
    )) {
        let mut body = request.clone();
        body["nextToken"] = json!(token);
        let (status, response) = post(&router, SEARCH_PATH, &body).await;
        assert_token_refused(&case, TokenClass::NotIssued, status, &response);
    }

    // And the mirror of the list read's row: a token the sibling LIST read issued carries a
    // position of another shape, so it names no page of this search either.
    let list_issued = list_token(&router, BULK_REGISTRY).await;
    let mut body = request.clone();
    body["nextToken"] = json!(list_issued);
    let (status, response) = post(&router, SEARCH_PATH, &body).await;
    assert_token_refused(
        "a token the sibling list read issued",
        TokenClass::NotIssued,
        status,
        &response,
    );

    let issued = first_page_token(&router, "the first page of a keyword search", &request).await;
    // A token this read mints the same way, already past its documented lifetime: read at a
    // chosen instant rather than by waiting for one to pass.
    let expired = search_page::token(
        &store_token_key(&engine),
        &Page {
            served: BULK_PAGE,
            expires_at: search_page::now_secs(),
        },
        BULK_PAGE,
        &fingerprint,
    );
    let with = |member: &str, value: Value| {
        let mut body = request.clone();
        body[member] = value;
        body
    };
    let replays: [(&str, Value, &str, &str); 5] = [
        (
            "another searchQuery",
            with("searchQuery", json!("bulk-service-01")),
            &issued,
            TOKEN_OTHER_SEARCH,
        ),
        (
            "another registry",
            with("registryIds", json!([REGISTRY])),
            &issued,
            TOKEN_OTHER_SEARCH,
        ),
        (
            "another searchType",
            with("searchType", json!("HYBRID")),
            &issued,
            TOKEN_OTHER_SEARCH,
        ),
        (
            "a metadata filter the first page did not carry",
            with("filters", json!({ "recordType": { "$eq": "CUSTOM" } })),
            &issued,
            TOKEN_OTHER_SEARCH,
        ),
        (
            "a token past its documented lifetime",
            request.clone(),
            &expired,
            TOKEN_EXPIRED,
        ),
    ];
    for (case, mut body, token, rule) in replays {
        body["nextToken"] = json!(token);
        let (status, response) = post(&router, SEARCH_PATH, &body).await;
        assert_token_refused(case, TokenClass::NotResumable(rule), status, &response);
    }

    // The contrast: the token this read handed back resumes the search it was issued for.
    let mut body = request.clone();
    body["nextToken"] = json!(issued);
    let (status, response) = post(&router, SEARCH_PATH, &body).await;
    assert_eq!(
        status, 200,
        "a token issued for this search must resume it, got {status}: {response}"
    );
    assert!(
        !record_ids("the token this read issued", &response).is_empty(),
        "a resumed page carries the records after the first, got {response}"
    );
}

/// Both reads word and shape those two classes alike, whichever rule a read states: driven
/// through the one place the service decides that shape, so a paginated read added later
/// cannot word its own token refusals differently.
#[test]
fn one_class_of_refused_token_takes_one_shape_whichever_read_answers_it() {
    let not_issued = page_tokens::not_issued();
    assert_eq!(
        (not_issued.reason.as_str(), not_issued.message.as_str()),
        (REASON_CANNOT_PARSE, TOKEN_NOT_ISSUED),
        "a string this service never issued cannot be parsed as a position, got {not_issued:?}"
    );
    assert!(
        not_issued.field_list.is_none(),
        "a value that is no token names no input field that failed validation, got \
         {not_issued:?}"
    );
    for rule in [TOKEN_OTHER_REGISTRY, TOKEN_OTHER_SEARCH, TOKEN_EXPIRED] {
        let refused = page_tokens::not_resumable(rule);
        assert_eq!(
            refused.reason.as_str(),
            REASON_FIELD_VALIDATION_FAILED,
            "case {rule:?}: a token this service issued is a field validation failure, got \
             {refused:?}"
        );
        assert_eq!(
            refused.message,
            format!("nextToken: {rule}"),
            "case {rule:?}: the sentence must name the member and the rule, got {refused:?}"
        );
        let named: Vec<(&str, &str)> = refused
            .field_list
            .iter()
            .flatten()
            .map(|field| (field.name.as_str(), field.message.as_str()))
            .collect();
        assert_eq!(
            named,
            vec![("nextToken", rule)],
            "case {rule:?}: fieldList must name nextToken and state the rule, got {refused:?}"
        );
    }
}

/// Both paginated reads frame the position inside their `nextToken` by ONE rule — a version
/// tag, the READ the position belongs to, then the fields of that read's position — so a
/// payload framed for the other read, or over another field count, names no position of it.
/// That is what tells one read's position from its sibling's, and it is decided by the
/// framing the two share rather than by a layout either module declares for itself: the two
/// frame the same number of fields, so the read a position names is what separates them.
///
/// Every row below is a position framed through that shared rule under the store's OWN key,
/// so the authenticator accepts all of them and what each read answers is decided by the
/// framing alone. The rows span what the rule generalises over: the read a position is framed
/// for (each read's own position framed for itself and for its sibling) and the field count
/// framed (what each read writes, fewer, and more). Every row is sent to BOTH reads, so at
/// most the read it belongs to serves it and the other answers the single `CannotParse`
/// verdict the framing gives.
#[tokio::test]
async fn a_position_framed_for_another_read_or_field_count_names_no_page_of_either_read() {
    let (router, engine) = seeded_router_with_engine();
    let key = store_token_key(&engine);

    // The search the rows resume, at a page well inside the documented lifetime — so a row
    // the search read refuses is refused for its framing and not for its expiry.
    let fingerprint =
        SearchFingerprint::of(BULK_QUERY, &[BULK_REGISTRY.to_string()], None, KEYWORD);
    let expires_at =
        (search_page::now_secs() + search_page::TOKEN_LIFETIME.as_secs() / 2).to_string();
    let served = BULK_PAGE.to_string();
    let mut search_request = search_body(BULK_REGISTRY, BULK_QUERY, Some(KEYWORD));
    search_request["maxResults"] = json!(BULK_PAGE);

    // The fields the LIST read frames a position of its own over, read out of a token it
    // just issued for the unfiltered walk over [`REGISTRY`] — so the rows carry the position
    // that read really mints, the digest of the filters the page was cut with included,
    // rather than a layout this test spells for it.
    let issued = list_token(&router, REGISTRY).await;
    let minted = page_tokens::payload(&key, &issued)
        .unwrap_or_else(|| panic!("an issued token's position reads back under the store's key"));
    let spelled: Vec<&str> = minted.split(':').collect();
    assert_eq!(
        spelled.first().map(|tag| format!("{tag}:")).as_deref(),
        Some(TOKEN_PREFIX),
        "a minted position must open with this service's version tag, got {minted:?}"
    );
    assert_eq!(
        spelled.get(1).copied(),
        Some(page_tokens::LIST_POSITION),
        "a minted list position must name the read it belongs to, got {minted:?}"
    );
    let list_position: Vec<&str> = spelled[2..].to_vec();
    assert_eq!(
        list_position.last().copied(),
        Some(DISCOVERABLE[0]),
        "the position must name the record the page stopped on, got {minted:?}"
    );

    let search_position: [&str; 3] = [
        expires_at.as_str(),
        served.as_str(),
        fingerprint.as_str(),
    ];
    let mut fewer: Vec<&str> = list_position.clone();
    fewer.truncate(1);
    let mut more: Vec<&str> = list_position.clone();
    more.push("0");

    // (case, the read the position is framed for, its fields, the read that must serve it)
    let framings: [(&str, &str, &[&str], Option<&str>); 8] = [
        (
            "the list read's own position, framed for it",
            page_tokens::LIST_POSITION,
            &list_position,
            Some(page_tokens::LIST_POSITION),
        ),
        (
            "the list read's own position, framed for the search read",
            page_tokens::SEARCH_POSITION,
            &list_position,
            None,
        ),
        (
            "the search read's own position, framed for it",
            page_tokens::SEARCH_POSITION,
            &search_position,
            Some(page_tokens::SEARCH_POSITION),
        ),
        (
            "the search read's own position, framed for the list read",
            page_tokens::LIST_POSITION,
            &search_position,
            None,
        ),
        (
            "a position of one field, framed for the list read",
            page_tokens::LIST_POSITION,
            &fewer,
            None,
        ),
        (
            "a position of one field, framed for the search read",
            page_tokens::SEARCH_POSITION,
            &fewer,
            None,
        ),
        (
            "a position of one field more than either read frames, for the list read",
            page_tokens::LIST_POSITION,
            &more,
            None,
        ),
        (
            "a position of one field more than either read frames, for the search read",
            page_tokens::SEARCH_POSITION,
            &more,
            None,
        ),
    ];

    for (case, framed_for, fields, served_by) in framings {
        let token = page_tokens::framed(&key, framed_for, fields);

        let (status, body) = post(
            &router,
            &list_path(REGISTRY),
            &json!({ "nextToken": token, "maxResults": 1 }),
        )
        .await;
        if served_by == Some(page_tokens::LIST_POSITION) {
            assert_eq!(
                status, 200,
                "case {case:?}: the list read must resume the position it frames, got \
                 {status}: {body}"
            );
            assert_eq!(
                record_ids(case, &body),
                vec![DISCOVERABLE[1].to_string()],
                "case {case:?}: the walk must resume after the record the position names, got \
                 {body}"
            );
        } else {
            assert_token_refused(
                &format!("the list read sent {case}"),
                TokenClass::NotIssued,
                status,
                &body,
            );
        }

        let mut request = search_request.clone();
        request["nextToken"] = json!(token);
        let (status, response) = post(&router, SEARCH_PATH, &request).await;
        if served_by == Some(page_tokens::SEARCH_POSITION) {
            assert_eq!(
                status, 200,
                "case {case:?}: the search read must resume the position it frames, got \
                 {status}: {response}"
            );
            assert!(
                !record_ids(case, &response).is_empty(),
                "case {case:?}: a resumed search page carries the records after the ones already \
                 served, got {response}"
            );
        } else {
            assert_token_refused(
                &format!("the search read sent {case}"),
                TokenClass::NotIssued,
                status,
                &response,
            );
        }
    }
}

// ---------------------------------------------------------------------------
// RULE 10: what a paginated read's `nextToken` NAMES.
//
// A resumption token names a position in ONE result set, so every input member that SELECTS
// that set is part of the position and a request changing any of them may not resume with
// it: the position would index into a record set the request did not ask for, and every
// record of that set sorting below it would be served by no page of the walk. The members
// that merely SIZE the page are no part of the position, so `maxResults` may differ from
// page to page as any paginated read allows.
//
// For the list read the selecting members are the registry whose records are walked and the
// `filters` those records are admitted by; for the sibling search read they are the four its
// `nextToken` doc names, pinned above.
// ---------------------------------------------------------------------------

/// The rule a request replaying a LIST token under other filters broke: the filters a page
/// was cut with select the record set its position indexes into, so a walk is resumed only by
/// a request repeating them.
const TOKEN_OTHER_FILTERS: &str = "the request must repeat the filters of the request this \
                                   pagination token was returned for.";

/// The dimension one filter may narrow to a SET of values, and the one it narrows to exactly
/// one — read off the model's own set of filter names, so the rows below name no dimension by
/// hand.
fn dimension_admitting(a_set: bool) -> &'static str {
    REGISTRY_RECORD_FILTER_NAME_VALUES
        .iter()
        .copied()
        .find(|name| admits_a_set_of_values(name) == a_set)
        .unwrap_or_else(|| {
            panic!("RegistryRecordFilterName must declare a dimension admitting a_set={a_set}")
        })
}

/// The page the list read of [`FILTER_TABLE_REGISTRY`] answers `body` with.
async fn list_page(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    post(router, &list_path(FILTER_TABLE_REGISTRY), body).await
}

/// THE RULE: a list `nextToken` names the WALK it was issued for — the registry and the
/// filters the page it names was cut with — so a request that changes the filters mid-walk is
/// refused instead of being served a page cut from another record set at a position
/// established in this one, while a request that asks for the same records resumes however it
/// spelled its filters and at whatever page size.
///
/// The rows span what the rule generalises over: a replay repeating the selection (the same
/// filters, at another page size, with the filters in the other order, with one filter's
/// values in the other order, and with a filter repeated — all of which admit exactly the same
/// records) and a replay selecting other records (the filters dropped altogether, one of the
/// two dropped, one narrowed to another value, and one widened and narrowed by a value).
#[tokio::test]
async fn a_list_token_resumes_only_the_filters_the_walk_was_cut_with() {
    let rows = dimension_rows();
    let router = dimension_router(&rows);
    let set_dimension = dimension_admitting(true);
    let single_dimension = dimension_admitting(false);

    // A walk over the records of ONE value of the single-valued dimension, narrowed to the
    // values the set-valued dimension reads off them: a record set of more than one record,
    // so its first page carries a token at all.
    let narrowed_to = admissible_value(single_dimension);
    let admitted: Vec<&str> = rows
        .iter()
        .filter(|row| row_carries(row, single_dimension, narrowed_to))
        .flat_map(|row| row.descriptor_keys.clone())
        .collect();
    let walk: Vec<String> = rows
        .iter()
        .filter(|row| {
            row_carries(row, single_dimension, narrowed_to)
                && admitted
                    .iter()
                    .any(|value| row_carries(row, set_dimension, value))
        })
        .map(|row| row.record_id.clone())
        .collect();
    assert!(
        walk.len() > 1,
        "the walk must span more than one page of one record, got {walk:?}"
    );

    let selection = json!([
        filter(single_dimension, &[narrowed_to]),
        filter(set_dimension, &admitted),
    ]);
    let first = json!({ "maxResults": 1, "filters": selection });
    let (status, body) = list_page(&router, &first).await;
    assert_eq!(
        status, 200,
        "the first page of the filtered walk must be 200, got {status}: {body}"
    );
    assert_eq!(
        record_ids("the first page of the filtered walk", &body),
        vec![walk[0].clone()],
        "the first page must carry the first record the filters admit, got {body}"
    );
    let token = body["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("the first page must carry a token: {body}"))
        .to_string();

    // A value of the set-valued dimension the walk's records do NOT carry, so adding or
    // removing it selects another record set.
    let outside = dimension_values(set_dimension)
        .into_iter()
        .find(|value| !admitted.contains(value))
        .unwrap_or_else(|| panic!("{set_dimension} must have a value the walk does not admit"));
    let mut widened: Vec<&str> = admitted.clone();
    widened.push(outside);
    let other_value = dimension_values(single_dimension)
        .into_iter()
        .find(|value| *value != narrowed_to)
        .unwrap_or_else(|| panic!("{single_dimension} must have more than one value"));

    // (case, the body the token is replayed with, whether the walk is resumed)
    let replays: [(&str, Value, bool); 9] = [
        ("the same filters", first.clone(), true),
        (
            "the same filters at another page size, which the token does not name",
            json!({ "maxResults": walk.len(), "filters": selection }),
            true,
        ),
        (
            "the same filters in the other order, which admits the same records",
            json!({ "maxResults": 1, "filters": [
                filter(set_dimension, &admitted),
                filter(single_dimension, &[narrowed_to]),
            ] }),
            true,
        ),
        (
            "one filter's values in the other order, which admits the same records",
            json!({ "maxResults": 1, "filters": [
                filter(single_dimension, &[narrowed_to]),
                filter(set_dimension, &admitted.iter().rev().copied().collect::<Vec<_>>()),
            ] }),
            true,
        ),
        (
            "a filter repeated, which narrows the same dimension to the same values",
            json!({ "maxResults": 1, "filters": [
                filter(single_dimension, &[narrowed_to]),
                filter(set_dimension, &admitted),
                filter(set_dimension, &admitted),
            ] }),
            true,
        ),
        (
            "no filters at all, which admits every discoverable record",
            json!({ "maxResults": 1 }),
            false,
        ),
        (
            "one of the two filters dropped",
            json!({ "maxResults": 1, "filters": [filter(single_dimension, &[narrowed_to])] }),
            false,
        ),
        (
            "one filter narrowed to another value",
            json!({ "maxResults": 1, "filters": [
                filter(single_dimension, &[other_value]),
                filter(set_dimension, &admitted),
            ] }),
            false,
        ),
        (
            "one filter widened by a value the walk does not admit",
            json!({ "maxResults": 1, "filters": [
                filter(single_dimension, &[narrowed_to]),
                filter(set_dimension, &widened),
            ] }),
            false,
        ),
    ];

    for (case, mut body, is_resumed) in replays {
        body["nextToken"] = json!(token);
        let (status, response) = list_page(&router, &body).await;
        if is_resumed {
            assert_eq!(
                status, 200,
                "case {case:?}: a replay asking for the same records must resume the walk, got \
                 {status}: {response}"
            );
            let served = record_ids(case, &response);
            assert_eq!(
                served.first(),
                Some(&walk[1]),
                "case {case:?}: the walk must resume strictly after the record its first page \
                 stopped on, got {served:?}"
            );
            continue;
        }
        assert_token_refused(case, TokenClass::NotResumable(TOKEN_OTHER_FILTERS), status, &response);
    }

    // The mirror: a token issued for an UNFILTERED walk names that walk too, so it is resumed
    // by a request carrying no filters and refused for one that narrows the records.
    let (status, body) = list_page(&router, &json!({ "maxResults": 1 })).await;
    assert_eq!(
        status, 200,
        "the first page of the unfiltered walk must be 200, got {status}: {body}"
    );
    let unfiltered_first = record_ids("the first page of the unfiltered walk", &body);
    let unfiltered_token = body["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("the first page must carry a token: {body}"))
        .to_string();
    let (status, response) = list_page(
        &router,
        &json!({ "maxResults": 1, "nextToken": unfiltered_token, "filters": selection }),
    )
    .await;
    assert_token_refused(
        "a token issued for an unfiltered walk, replayed under filters",
        TokenClass::NotResumable(TOKEN_OTHER_FILTERS),
        status,
        &response,
    );
    let (status, response) = list_page(
        &router,
        &json!({ "maxResults": 1, "nextToken": unfiltered_token }),
    )
    .await;
    assert_eq!(
        status, 200,
        "a token issued for an unfiltered walk must resume it, got {status}: {response}"
    );
    let resumed = record_ids("the unfiltered walk resumed", &response);
    assert!(
        resumed.first().is_some_and(|record| unfiltered_first
            .first()
            .is_some_and(|stopped_on| record > stopped_on)),
        "the unfiltered walk must resume strictly after {unfiltered_first:?}, got {resumed:?}"
    );
}
