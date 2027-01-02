// SPDX-License-Identifier: CC0-1.0

//! The service-level census of the reads that answer from a resource's ATTACHED policies,
//! held to the handlers that answer from them.
//!
//! The rule under test: where this crate states a rule once for a CLASS of handlers and
//! glosses that class by naming its operations, the gloss names EVERY handler whose code
//! the rule governs, and each state resolver the statement cites is attributed to the
//! handler that calls it — so a maintainer who reads the statement to learn which handlers
//! the rule binds is told about all of them rather than some of them.
//!
//! The rows are read off disk on both sides — the census as `state.rs` states it, and the
//! class as the bodies of `src/ops` really are — rather than listed here, so a read added
//! to either side later cannot escape the rule. They differ along what the rule generalises
//! over: the resolver (the plural one that answers a whole attachment list, the singular
//! one that answers one attachment of it), the handler each belongs to, and which part of
//! the statement the names are read from (the gloss of the class, and the clause that
//! attributes one resolver).
//!
//! The end-to-end rows then show the class is the one the census states it is: both named
//! reads answer from the attachment list the SHARED resolver resolves out of the store —
//! for a resource that carries attachments and for a recorded resource that carries none —
//! so neither read holds a second copy of that list.
//!
//! Every request goes over the wire through the `MultiServiceRouter` the harness in
//! `approval_team_lifecycle.rs` mounts, so the route, the URI label, the JSON envelope and
//! the HTTP status are all exercised.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::{Duration, SystemTime};

use serde_json::Value;
use service_com_amazonaws_mpa_awsfluffycoreservice::state;

use crate::approval_team_lifecycle::{
    encode_label, error_code, recorded_policy_document, text, Harness,
};
use crate::clock_materialisation_rule::handler_modules;
use crate::identity_source_deletion::create_source;
use crate::resource_arn_existence_membership::{model, shapes};
use crate::resource_policies::{create_body, get_resource_policy};

/// The heading of the section `state.rs` states the attachment rule under.
const SECTION_HEADING: &str = "# Policies attached to a resource";

/// The words that gloss the class of handlers that rule governs.
const CLASS_MARKER: &str = "the resource-policy reads";

/// The state type the census links its resolvers on.
const STATE_TYPE: &str = "ComAmazonawsMpaAwsfluffycoreserviceState";

/// The prefix a resolver of this class is named with: the one that answers the whole
/// attachment list and the one that answers a single attachment of it.
const RESOLVER_PREFIX: &str = "resource_polic";

/// The policy category the recorded catalog entries below are filed under, the one a fresh
/// store's own catalog uses.
const POLICY_CATEGORY: &str = "IdentityCenter";

/// A policy name the catalog does not hold, so a row can ask both reads for an attachment
/// no resource carries.
const UNATTACHED_POLICY_NAME: &str = "NoPolicyOfThisNameIsInTheCatalog";

/// The doc lines of the census section, with the `//!` marker stripped, as they stand on
/// disk.
fn census_section() -> Vec<String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/state.rs");
    let source = std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()));
    let mut section = Vec::new();
    let mut inside = false;
    for line in source.lines() {
        let Some(text) = line.strip_prefix("//!") else {
            if inside {
                break;
            }
            continue;
        };
        let text = text.trim();
        if text == SECTION_HEADING {
            inside = true;
            continue;
        }
        if inside {
            if text.starts_with("# ") {
                break;
            }
            section.push(text.to_string());
        }
    }
    assert!(
        !section.is_empty(),
        "state.rs must state the attachment rule under {SECTION_HEADING:?}"
    );
    section
}

/// That section as one run of prose: a sentence of a header wraps over several lines, so
/// nothing may be read a line at a time.
fn census_text() -> String {
    census_section().join(" ")
}

/// The sentence the census glosses the class of handlers in: from the words that name the
/// class to the end of that sentence.
fn class_gloss(text: &str) -> &str {
    let (_, from_marker) = text
        .split_once(CLASS_MARKER)
        .unwrap_or_else(|| panic!("the census must gloss {CLASS_MARKER:?}: {text:?}"));
    from_marker
        .split_once(". ")
        .map_or(from_marker, |(sentence, _)| sentence)
}

/// The clause the census attributes `resolver` in: the prose from that resolver's link up
/// to the next link or the end of the statement.
fn attribution_clause<'a>(text: &'a str, resolver: &str) -> &'a str {
    let link = format!("{STATE_TYPE}::{resolver}`]");
    let position = text
        .find(link.as_str())
        .unwrap_or_else(|| panic!("the census must link {resolver:?}: {text:?}"));
    let after = &text[position + link.len()..];
    after.split_once("[`").map_or(after, |(clause, _)| clause)
}

/// The tokens a run of prose backquotes.
fn backquoted(text: &str) -> Vec<&str> {
    text.split('`').skip(1).step_by(2).collect()
}

/// Every operation this service's model declares, by short name — what makes a backquoted
/// token an OPERATION name rather than a shape or a member.
fn modelled_operations() -> BTreeSet<String> {
    let model = model();
    shapes(&model)
        .iter()
        .filter(|(_, shape)| shape.get("type").and_then(Value::as_str) == Some("operation"))
        .map(|(id, _)| {
            id.rsplit('#')
                .next()
                .expect("a shape id has a name")
                .to_string()
        })
        .collect()
}

/// The operations a run of prose names.
fn named_operations(text: &str, operations: &BTreeSet<String>) -> BTreeSet<String> {
    backquoted(text)
        .into_iter()
        .filter(|token| operations.contains(*token))
        .map(str::to_string)
        .collect()
}

/// The resolvers of this class the census CITES, read off the links it carries.
fn cited_resolvers(text: &str) -> BTreeSet<String> {
    let prefix = format!("{STATE_TYPE}::");
    backquoted(text)
        .into_iter()
        .filter_map(|token| token.strip_prefix(prefix.as_str()))
        .filter(|method| method.starts_with(RESOLVER_PREFIX))
        .map(str::to_string)
        .collect()
}

/// The resolvers of this class a line of CODE calls: an identifier that starts with
/// [`RESOLVER_PREFIX`], reached as a method and applied to arguments.
fn called_resolvers(code: &str) -> Vec<String> {
    let needle = format!(".{RESOLVER_PREFIX}");
    let mut found = Vec::new();
    let mut rest = code;
    while let Some(position) = rest.find(needle.as_str()) {
        let after = &rest[position + 1..];
        let identifier: String = after
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if after[identifier.len()..].starts_with('(') {
            found.push(identifier);
        }
        rest = after;
    }
    found
}

/// The operation a handler module implements, from the `@op` line its header opens with.
fn implemented_operation(module: &str, source: &str) -> String {
    source
        .lines()
        .find_map(|line| line.strip_prefix("//! @op "))
        .unwrap_or_else(|| panic!("case {module:?}: a handler module names its operation with @op"))
        .trim()
        .to_string()
}

/// Every call a handler BODY makes to a resolver of this class, as `resolver -> the
/// operations whose handlers call it`. Prose is skipped: what the rule governs is the code.
fn resolver_calls() -> BTreeMap<String, BTreeSet<String>> {
    let mut calls: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (module, source) in handler_modules() {
        let operation = implemented_operation(&module, &source);
        for line in source.lines() {
            let code = line.trim_start();
            if code.starts_with("//") {
                continue;
            }
            for resolver in called_resolvers(code) {
                calls.entry(resolver).or_default().insert(operation.clone());
            }
        }
    }
    calls
}

/// The gloss of the class names every handler whose code resolves an attachment.
#[test]
fn the_census_names_every_read_that_answers_from_an_attachment() {
    let text = census_text();
    let calls = resolver_calls();
    let class: BTreeSet<String> = calls.values().flatten().cloned().collect();
    assert!(
        class.len() >= 2,
        "the class must span every handler that resolves an attachment, found {class:?} over \
         the resolvers {:?}",
        calls.keys().collect::<Vec<_>>()
    );

    let gloss = class_gloss(&text);
    let named = named_operations(gloss, &modelled_operations());
    assert_eq!(
        named, class,
        "case {SECTION_HEADING:?}: the census glosses {CLASS_MARKER:?} as {named:?}, and the \
         handlers whose code resolves an attachment are {class:?} ({gloss:?})"
    );
}

/// Each resolver the census cites is attributed to the handler that calls it, so the links
/// under the gloss and the gloss itself name the same reads.
#[test]
fn each_cited_resolver_is_attributed_to_the_read_that_calls_it() {
    let text = census_text();
    let calls = resolver_calls();
    let operations = modelled_operations();

    let called: BTreeSet<String> = calls.keys().cloned().collect();
    assert_eq!(
        cited_resolvers(&text),
        called,
        "case {SECTION_HEADING:?}: the census cites {:?} and the handlers call {called:?}",
        cited_resolvers(&text)
    );

    for (resolver, callers) in &calls {
        assert!(
            !callers.is_empty(),
            "case {resolver:?}: a resolver of this class must have a caller"
        );
        let clause = attribution_clause(&text, resolver);
        let named = named_operations(clause, &operations);
        assert_eq!(
            &named, callers,
            "case {resolver:?}: the census attributes it to {named:?}, its callers are \
             {callers:?} ({clause:?})"
        );
    }
}

/// A fixed instant the recorded catalog versions are dated from, so no assertion below
/// depends on when the test ran.
fn base_instant() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000)
}

/// Record a one-version catalog entry and answer the attachment reference a team carries
/// for it, qualified with `$DEFAULT` or with an explicit version id — the two forms
/// `QualifiedPolicyArn` allows. No modelled operation mints a policy, the catalog being
/// AWS's own, so an entry a row needs is written to the store as the suites beside this
/// one write theirs.
fn record_attachment(
    harness: &Harness,
    name: &str,
    policy_type: state::PolicyType,
    qualify_default: bool,
) -> String {
    let policy = state::CatalogPolicy::with_first_version(
        POLICY_CATEGORY,
        name,
        policy_type,
        base_instant(),
        &recorded_policy_document(name, 1),
    );
    let arn = policy.arn.clone();
    let store = state::service_state(&*harness.engine).expect("the service store");
    store.lock().insert_policy(policy);
    if qualify_default {
        format!("{arn}/$DEFAULT")
    } else {
        state::policy_version_arn(&arn, state::FIRST_POLICY_VERSION)
    }
}

/// `POST /resource-policies/{ResourceArn}/?List` — `ListResourcePolicies`.
async fn list_resource_policies(harness: &Harness, resource_arn: &str) -> (u16, Value) {
    harness
        .call(
            "POST",
            &format!("/resource-policies/{}/?List", encode_label(resource_arn)),
            None,
        )
        .await
}

/// The attachment list the SHARED resolver resolves out of the store, as the
/// `(PolicyName, PolicyType)` pairs both reads key an attachment by.
fn stored_attachments(harness: &Harness, resource_arn: &str) -> Vec<(String, String)> {
    let store = state::service_state(&*harness.engine).expect("the service store");
    let guard = store.lock();
    guard
        .resource_policies(resource_arn)
        .expect("a recorded resource to resolve attachments for")
        .into_iter()
        .map(|policy| {
            (
                policy.policy_name,
                policy.policy_type.as_wire().to_string(),
            )
        })
        .collect()
}

/// Both reads the census names answer from the one attachment list the store resolves:
/// the list read reports it entry for entry, the single read answers for each of its
/// entries, and a policy the list does not report is refused by the single read as well.
#[tokio::test]
async fn both_named_reads_answer_from_the_shared_attachment_list() {
    let harness = Harness::new();

    let attachments = vec![
        record_attachment(
            &harness,
            "MPACensusPolicyDefault",
            state::PolicyType::AwsManaged,
            true,
        ),
        record_attachment(
            &harness,
            "MPACensusPolicyPinned",
            state::PolicyType::AwsRam,
            false,
        ),
    ];
    let (status, created) = harness.create(&create_body("census-team", &attachments)).await;
    assert_eq!(
        status, 200,
        "case \"a team carrying attachments\": CreateApprovalTeam returned {status} with \
         {created:?}"
    );
    let team_arn = text(&created, "Arn");

    // A recorded resource of a kind no policy attaches to: it carries an EMPTY attachment
    // list rather than none at all, and both reads must say so.
    let source_arn = create_source(&harness, 1, 0).await;

    let rows = [
        ("a team carrying attachments", team_arn),
        ("an identity source, which carries none", source_arn),
    ];
    for (case, resource_arn) in rows {
        let stored = stored_attachments(&harness, &resource_arn);

        let (status, page) = list_resource_policies(&harness, &resource_arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListResourcePolicies returned {status} with {page:?}"
        );
        let listed: Vec<(String, String)> = page["ResourcePolicies"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|entry| (text(entry, "PolicyName"), text(entry, "PolicyType")))
            .collect();
        assert_eq!(
            listed, stored,
            "case {case:?}: the list read reports {listed:?}, the store resolves {stored:?}"
        );

        for (name, policy_type) in &stored {
            let (status, single) =
                get_resource_policy(&harness, &resource_arn, name, policy_type).await;
            assert_eq!(
                status, 200,
                "case {case:?}: GetResourcePolicy({name:?}, {policy_type:?}) returned {status} \
                 with {single:?}"
            );
            assert_eq!(
                (text(&single, "PolicyName"), text(&single, "PolicyType")),
                (name.clone(), policy_type.clone()),
                "case {case:?}: the single read answers with {single:?}, not the listed \
                 attachment {name:?}/{policy_type:?}"
            );
        }

        assert!(
            !listed
                .iter()
                .any(|(name, _)| name == UNATTACHED_POLICY_NAME),
            "case {case:?}: the list read reports a policy nothing attached: {listed:?}"
        );
        let (status, missing) = get_resource_policy(
            &harness,
            &resource_arn,
            UNATTACHED_POLICY_NAME,
            state::PolicyType::AwsManaged.as_wire(),
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: an attachment neither read reports must be the not-found refusal, \
             got {status} with {missing:?}"
        );
        assert_eq!(
            error_code(&missing),
            "ResourceNotFoundException",
            "case {case:?}: the refusal is {missing:?}"
        );
    }
}
