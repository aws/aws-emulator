// SPDX-License-Identifier: CC0-1.0

//! The census the policy catalog states of its own READERS, and those readers over the
//! wire.
//!
//! The rule under test: where a doc comment of this crate states an EXHAUSTIVE census of
//! the paths that reach one piece of state — "every reader … answers out of this one map" —
//! that census names every path the crate really has, because a maintainer reads it as the
//! whole list before adding a read or changing how an entry is keyed. The census is held to
//! the crate here by deriving that list from the CODE: the catalog's accessors are the
//! functions of the state module that reach the map, directly or through another one, and a
//! reader is a handler that calls one of them on the store.
//!
//! The rows are read off disk rather than written down here, so a handler that starts
//! reading the catalog later cannot escape the census, and they span the two censuses this
//! state states — the FIELD's (every reader of the map) and the qualified-ARN RESOLVER's
//! (every reader that resolves a version through it), which are different sets, since the
//! two listings that read the map by its own key resolve no qualified ARN.
//!
//! Beside the census, the property it exists to state is asserted end-to-end: every one of
//! those readers answers out of that one map, so re-recording an entry in it moves every
//! answer at once, and the attach gate's decision follows the same map. Those rows span the
//! catalog entry (the one a fresh store seeds, and entries recorded for the test), its
//! `PolicyType`, how many versions it holds, which one is the default, whether the version
//! ids are contiguous, and the form of the attached reference (`$DEFAULT` or an explicit
//! version id).
//!
//! Every request goes over the wire through the `MultiServiceRouter` the harness in
//! `approval_team_lifecycle.rs` mounts, so the routes, the URI labels, the JSON envelope and
//! the HTTP status are all exercised.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;
use service_com_amazonaws_mpa_awsfluffycoreservice::state;

use crate::approval_team_lifecycle::{encode_label, error_code, text, Harness};
use crate::clock_materialisation_rule::{handler_modules, snake_case};
use crate::policy_versions::{base_instant, stored_policy};
use crate::resource_policies::{create_body, get_resource_policy};

/// `MaxResults` is modelled `range(min: 1, max: 20)`; the widest page a listing may ask
/// for, so the collectors below reach the last page in as few calls as the model allows.
const MAX_RESULTS_MAX: i64 = 20;

/// How many pages a collector follows before it gives up, so a listing that never stops
/// handing out tokens fails instead of looping.
const PAGE_LIMIT: usize = 50;

/// The line the catalog map is declared on, which its census is written above.
const CATALOG_FIELD: &str = "pub policies: BTreeMap<String, CatalogPolicy>,";

/// The line the one resolver of a qualified policy ARN is declared on, which its own census
/// is written above.
const VERSION_RESOLVER: &str = "pub fn policy_version(&self, arn: &str)";

/// The catalog map, the field every accessor below is reached from.
const CATALOG_MAP: &str = "policies";

/// The resolver the second census is stated on.
const RESOLVER: &str = "policy_version";

/// Accessors the state module really defines on the catalog, asserted to be among the ones
/// derived from disk so an empty or mis-collected closure cannot pass these tests.
const KNOWN_ACCESSORS: [&str; 4] = [
    "policy",
    "policy_version",
    "resource_policies",
    "unattachable_policy_reference",
];

// ---------------------------------------------------------------------------
// The census, derived from the crate as it stands.
// ---------------------------------------------------------------------------

/// The sources of this service's state module: `src/state.rs` and every file of
/// `src/state/`.
fn state_sources() -> Vec<String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut paths: Vec<PathBuf> = vec![root.join("state.rs")];
    let directory = root.join("state");
    if directory.is_dir() {
        let entries = std::fs::read_dir(&directory)
            .unwrap_or_else(|error| panic!("reading {}: {error}", directory.display()));
        for entry in entries {
            let path = entry
                .unwrap_or_else(|error| panic!("reading {}: {error}", directory.display()))
                .path();
            if path.extension().is_some_and(|extension| extension == "rs") {
                paths.push(path);
            }
        }
    }
    paths.sort();
    paths
        .iter()
        .map(|path| {
            std::fs::read_to_string(path)
                .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()))
        })
        .collect()
}

/// `src/state.rs` as it stands on disk — the file both censuses are written in.
fn state_module() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/state.rs");
    std::fs::read_to_string(&path)
        .unwrap_or_else(|error| panic!("reading {}: {error}", path.display()))
}

/// The name a line declares a function with, if it declares one.
fn declared_function(code: &str) -> Option<&str> {
    let mut rest = code;
    for modifier in ["pub(crate) ", "pub(super) ", "pub ", "const ", "async ", "unsafe "] {
        rest = rest.strip_prefix(modifier).unwrap_or(rest);
    }
    let rest = rest.strip_prefix("fn ")?;
    let name = rest
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .next()?;
    (!name.is_empty()).then_some(name)
}

/// Every function one source defines, as `(name, its code)`. A function runs from its own
/// `fn` line to the next one, which is all it takes to see what it calls; comment lines are
/// dropped, so prose that NAMES a function is never read as a call to it.
fn functions(source: &str) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    for line in source.lines() {
        let code = line.trim_start();
        if code.starts_with("//") {
            continue;
        }
        if let Some(name) = declared_function(code) {
            found.push((name.to_string(), String::new()));
            continue;
        }
        if let Some((_, body)) = found.last_mut() {
            body.push_str(code);
            body.push('\n');
        }
    }
    found
}

/// Whether `text` holds `needle` as a whole path: not followed by another identifier
/// character, so `self.policy` does not match `self.policy_version`.
fn mentions(text: &str, needle: &str) -> bool {
    text.match_indices(needle).any(|(at, _)| {
        text[at + needle.len()..]
            .chars()
            .next()
            .is_none_or(|c| !(c.is_ascii_alphanumeric() || c == '_'))
    })
}

/// Whether a function's code reaches `target` on the store itself.
fn reaches(code: &str, target: &str) -> bool {
    mentions(code, &format!("self.{target}")) || mentions(code, &format!("Self::{target}"))
}

/// The accessors that reach `seed`: `seed` itself, and every function of the state module
/// whose code reaches it, directly or through another accessor.
fn accessors_reaching(seed: &str) -> BTreeSet<String> {
    let defined: Vec<(String, String)> = state_sources()
        .iter()
        .flat_map(|source| functions(source))
        .collect();
    let mut reaching: BTreeSet<String> = BTreeSet::new();
    reaching.insert(seed.to_string());
    loop {
        let mut grew = false;
        for (name, code) in &defined {
            if reaching.contains(name) {
                continue;
            }
            if reaching.iter().any(|target| reaches(code, target)) {
                reaching.insert(name.clone());
                grew = true;
            }
        }
        if !grew {
            return reaching;
        }
    }
}

/// Every handler module of this crate, by file name.
fn handler_files() -> BTreeSet<String> {
    handler_modules().into_iter().map(|(name, _)| name).collect()
}

/// The handler modules that reach one of `accessors` on the store guard, by file name. Each
/// handler binds that guard as `state`, so a call on it is `state.<accessor>`; a field of
/// the request or of a record that happens to share a name is not one.
fn reader_modules(accessors: &BTreeSet<String>) -> BTreeSet<String> {
    handler_modules()
        .into_iter()
        .filter(|(_, source)| {
            source.lines().any(|line| {
                let code = line.trim_start();
                !code.starts_with("//")
                    && accessors
                        .iter()
                        .any(|accessor| mentions(code, &format!("state.{accessor}")))
            })
        })
        .map(|(name, _)| name)
        .collect()
}

/// The doc block written directly above the first line of `source` holding `anchor`, as one
/// string. Attributes between the doc and the item it documents are stepped over.
fn doc_above(source: &str, anchor: &str) -> String {
    let lines: Vec<&str> = source.lines().collect();
    let at = lines
        .iter()
        .position(|line| line.contains(anchor))
        .unwrap_or_else(|| panic!("src/state.rs must declare {anchor:?}"));
    let mut doc: Vec<&str> = Vec::new();
    for line in lines[..at].iter().rev() {
        let text = line.trim_start();
        if let Some(rest) = text.strip_prefix("///") {
            doc.push(rest.trim());
            continue;
        }
        if text.starts_with("#[") {
            continue;
        }
        break;
    }
    doc.reverse();
    doc.join(" ")
}

/// The handler modules a census NAMES: its backquoted tokens that spell an operation this
/// crate has a handler for, as `<snake_case>.rs`. A backquoted token that names anything
/// else — a type, a member, a function of this module — names no handler and is skipped.
fn named_modules(census: &str, handlers: &BTreeSet<String>) -> BTreeSet<String> {
    census
        .split('`')
        .skip(1)
        .step_by(2)
        .map(|token| format!("{}.rs", snake_case(token)))
        .filter(|file| handlers.contains(file))
        .collect()
}

/// The accessors derived from disk really are the crate's, so the censuses below are
/// checked against a closure that walked the state module rather than against an empty set.
#[test]
fn the_catalog_accessors_are_read_off_the_state_module() {
    let accessors = accessors_reaching(CATALOG_MAP);
    for known in KNOWN_ACCESSORS {
        assert!(
            accessors.contains(known),
            "case {known:?}: the accessors that reach the catalog must hold it, got \
             {accessors:?}"
        );
    }
    let handlers = handler_files();
    assert!(
        handlers.len() >= 20,
        "the handler modules must span this service's operations, found {}: {handlers:?}",
        handlers.len()
    );
}

/// The field's census is held to the crate: the readers it names are exactly the handlers
/// that reach the catalog map.
#[test]
fn the_catalog_census_names_every_reader_of_the_map() {
    let source = state_module();
    let census = doc_above(&source, CATALOG_FIELD);
    assert!(
        !census.is_empty(),
        "the catalog map must carry the census of its readers"
    );

    let handlers = handler_files();
    let named = named_modules(&census, &handlers);
    let readers = reader_modules(&accessors_reaching(CATALOG_MAP));
    assert!(
        readers.len() >= 5,
        "the catalog is read by more handlers than {readers:?}; the scan found too few"
    );
    assert_eq!(
        named, readers,
        "case {CATALOG_FIELD:?}: the census names {named:?}, and the handlers that answer \
         out of the map are {readers:?}"
    );
}

/// The resolver's census is held to the crate the same way: the readers it names are exactly
/// the handlers that resolve a qualified policy ARN through it — a different set, since the
/// listings that read the map by its own key resolve none.
#[test]
fn the_version_resolver_census_names_every_reader_that_resolves_through_it() {
    let source = state_module();
    let census = doc_above(&source, VERSION_RESOLVER);
    assert!(
        !census.is_empty(),
        "the qualified-ARN resolver must carry the census of its readers"
    );

    let handlers = handler_files();
    let named = named_modules(&census, &handlers);
    let readers = reader_modules(&accessors_reaching(RESOLVER));
    assert!(
        readers.len() >= 4,
        "a qualified policy ARN is resolved by more handlers than {readers:?}; the scan \
         found too few"
    );
    assert_eq!(
        named, readers,
        "case {VERSION_RESOLVER:?}: the census names {named:?}, and the handlers that \
         resolve through it are {readers:?}"
    );
    let catalog_readers = reader_modules(&accessors_reaching(CATALOG_MAP));
    assert!(
        readers.len() < catalog_readers.len(),
        "the two censuses must be different sets: {readers:?} against {catalog_readers:?}"
    );
}

// ---------------------------------------------------------------------------
// The property the census states, over the wire.
// ---------------------------------------------------------------------------

/// One row of the reader table: a catalog entry, and the reference a team attaches to it.
struct ReaderCase {
    case: &'static str,
    /// Category and name segments of the entry's ARN.
    category: &'static str,
    name: &'static str,
    policy_type: state::PolicyType,
    /// Whether the row RECORDS its entry. The row that does not reads the entry a fresh
    /// store seeds, so one row is a record no test wrote.
    records: bool,
    /// The version ids the row records, and which of them is the entry's default.
    versions: Vec<i32>,
    default_version: i32,
    /// The entry the very same ARN is RE-recorded with, so every reader is asked again over
    /// a catalog that moved under it.
    later_versions: Vec<i32>,
    later_default_version: i32,
    /// Whether the team attaches `$DEFAULT` (so the version in effect follows the entry's
    /// default) or the explicit id below.
    attach_default: bool,
    attach_version: i32,
}

impl ReaderCase {
    /// The entry's unqualified ARN, the key the catalog holds it under.
    fn policy_arn(&self) -> String {
        state::policy_arn(self.category, self.name)
    }

    /// The reference the team attaches: the ARN qualified by `$DEFAULT` or by an explicit
    /// version id, the two forms `QualifiedPolicyArn` allows.
    fn reference(&self) -> String {
        let policy_arn = self.policy_arn();
        if self.attach_default {
            format!("{policy_arn}/$DEFAULT")
        } else {
            state::policy_version_arn(&policy_arn, self.attach_version)
        }
    }
}

/// The reader table. Rows differ along the catalog entry (the seeded one and entries this
/// table records), its `PolicyType`, its version count, which version is the default,
/// whether the ids are contiguous, and the form of the attached reference.
fn reader_cases() -> Vec<ReaderCase> {
    vec![
        ReaderCase {
            case: "the entry a fresh store seeds, attached as $DEFAULT",
            // The seeded entry, asserted against `state::seeded_policy_catalog` below.
            category: "IdentityCenter",
            name: "MPAApprovalTeamPolicy",
            policy_type: state::PolicyType::AwsManaged,
            records: false,
            versions: vec![1],
            default_version: 1,
            later_versions: vec![1, 2],
            later_default_version: 2,
            attach_default: true,
            attach_version: 1,
        },
        ReaderCase {
            case: "an AWS_RAM entry with a middle default, attached by an older version id",
            category: "ResourceAccessManager",
            name: "mpa.ram_team-policy",
            policy_type: state::PolicyType::AwsRam,
            records: true,
            versions: vec![1, 2, 3],
            default_version: 2,
            later_versions: vec![1, 2, 3, 4],
            later_default_version: 4,
            attach_default: false,
            attach_version: 1,
        },
        ReaderCase {
            case: "non-contiguous version ids, attached as $DEFAULT",
            category: "IdentityCenter",
            name: "SparseVersionPolicy",
            policy_type: state::PolicyType::AwsRam,
            records: true,
            versions: vec![1, 5, 8],
            default_version: 5,
            later_versions: vec![1, 5, 8, 13],
            later_default_version: 13,
            attach_default: true,
            attach_version: 5,
        },
    ]
}

/// The document a recorded version carries, one per `(policy, version, generation)` so no
/// two recorded versions share a document and a reader cannot pass by reporting another
/// version's — or the same version's before the catalog moved.
///
/// A published policy's document is the catalog's own (`state::SEEDED_POLICY_CATALOG` holds
/// it); this is a test's stand-in for one, in the same IAM policy grammar.
fn catalog_document(name: &str, version_id: i32, generation: u32) -> String {
    serde_json::json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": ["mpa:StartSession"],
            "Resource": "*",
            "Condition": {
                "StringEquals": {
                    "mpa:RequestedOperation": format!("{name}:v{version_id}:g{generation}"),
                },
            },
        }],
    })
    .to_string()
}

/// The status a recorded version carries: the one an attachment resolves to stays
/// attachable, since the attach gate refuses an attachment of any other status (the rule
/// `policy_attachment_status.rs` pins); the rest are the deprecated ones an older version
/// is.
fn status_for(version_id: i32, attachable: i32) -> state::PolicyStatus {
    if version_id == attachable {
        state::PolicyStatus::Attachable
    } else {
        state::PolicyStatus::Deprecated
    }
}

/// Record the entry `case` names, in `generation`, holding `versions` with
/// `default_version` as its default and `attachable` as the version an attachment resolves
/// to.
///
/// No modelled operation mints a policy or one of its versions — the catalog is AWS's — so a
/// table that needs an entry or a version history writes it directly, the way
/// `record_management_account` records an organization. Each version is dated from
/// `base_instant`, a minute apart, so every reported instant is a value read out of the
/// record.
fn record_entry(
    harness: &Harness,
    case: &ReaderCase,
    generation: u32,
    versions: &[i32],
    default_version: i32,
    attachable: i32,
) {
    let mut policy = state::CatalogPolicy {
        arn: case.policy_arn(),
        name: case.name.to_string(),
        policy_type: case.policy_type,
        default_version,
        versions: BTreeMap::new(),
    };
    for &version_id in versions {
        let created =
            base_instant() + Duration::from_secs(u64::from(version_id.unsigned_abs()) * 60);
        policy.insert_version(state::CatalogPolicyVersion {
            version_id,
            status: status_for(version_id, attachable),
            creation_time: created,
            last_updated_time: created + Duration::from_secs(u64::from(generation)),
            document: catalog_document(case.name, version_id, generation),
        });
    }
    let store = state::service_state(&*harness.engine).expect("the service store");
    store.lock().insert_policy(policy);
}

/// Every entry of one listing, following `NextToken` to the last page. `path` carries the
/// listing's own `?List` marker; `member` is the list member of its output.
async fn all_entries(harness: &Harness, path: &str, member: &str) -> Vec<Value> {
    let mut entries: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    for _ in 0..PAGE_LIMIT {
        let uri = match &token {
            None => format!("{path}&MaxResults={MAX_RESULTS_MAX}"),
            Some(next) => format!("{path}&MaxResults={MAX_RESULTS_MAX}&NextToken={next}"),
        };
        let (status, body) = harness.call("POST", &uri, None).await;
        assert_eq!(
            status, 200,
            "the listing {path:?} returned {status} with {body:?}"
        );
        entries.extend(
            body.get(member)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
        );
        match body.get("NextToken").and_then(Value::as_str) {
            None => return entries,
            Some(next) => token = Some(next.to_string()),
        }
    }
    panic!("the listing {path:?} never reached its last page")
}

/// `GET /policy-versions/{PolicyVersionArn}` — `GetPolicyVersion`.
async fn get_policy_version(harness: &Harness, version_arn: &str) -> (u16, Value) {
    harness
        .call(
            "GET",
            &format!("/policy-versions/{}", encode_label(version_arn)),
            None,
        )
        .await
}

/// Every reader of the catalog, asked over the wire and held to the entry the ONE map
/// holds: the two listings that page the map, the version read, and both resource-policy
/// reads of a resource the entry is attached to. Answers the document the version in effect
/// carries, so a caller can see that the second pass is not the first one over again.
async fn assert_every_reader(
    case: &str,
    pass: &str,
    harness: &Harness,
    team_arn: &str,
    policy_arn: &str,
    effective_version: i32,
) -> String {
    let stored = stored_policy(harness, policy_arn);
    let version = stored.versions.get(&effective_version).unwrap_or_else(|| {
        panic!("case {case:?} ({pass}): the map holds no version {effective_version}")
    });
    let version_arn = state::policy_version_arn(policy_arn, effective_version);

    // `ListPolicies`, over the map itself.
    let listed = all_entries(harness, "/policies/?List", "Policies").await;
    let entry = listed
        .iter()
        .find(|entry| text(entry, "Arn") == policy_arn)
        .unwrap_or_else(|| {
            panic!("case {case:?} ({pass}): ListPolicies does not report {policy_arn:?}: {listed:?}")
        });
    assert_eq!(
        text(entry, "Name"),
        stored.name,
        "case {case:?} ({pass}): ListPolicies reports a Name the map does not hold: {entry:?}"
    );
    assert_eq!(
        text(entry, "PolicyType"),
        stored.policy_type.as_wire(),
        "case {case:?} ({pass}): ListPolicies reports a PolicyType the map does not hold: \
         {entry:?}"
    );
    assert_eq!(
        entry.get("DefaultVersion").and_then(Value::as_i64),
        Some(i64::from(stored.default_version)),
        "case {case:?} ({pass}): expected DefaultVersion {}, got {entry:?}",
        stored.default_version
    );

    // `ListPolicyVersions`, over one entry of the map.
    let path = format!("/policies/{}/?List", encode_label(policy_arn));
    let versions = all_entries(harness, &path, "PolicyVersions").await;
    let reported: Vec<i64> = versions
        .iter()
        .filter_map(|listed| listed.get("VersionId").and_then(Value::as_i64))
        .collect();
    let held: Vec<i64> = stored.versions.keys().map(|id| i64::from(*id)).collect();
    assert_eq!(
        reported, held,
        "case {case:?} ({pass}): ListPolicyVersions reports {reported:?}, and the map holds \
         {held:?}"
    );
    for listed in &versions {
        let id = listed.get("VersionId").and_then(Value::as_i64);
        assert_eq!(
            listed.get("IsDefault").and_then(Value::as_bool),
            Some(id == Some(i64::from(stored.default_version))),
            "case {case:?} ({pass}): IsDefault must hold exactly for the map's \
             DefaultVersion {}, got {listed:?}",
            stored.default_version
        );
    }

    // `GetPolicyVersion`, by the version's own id and through the `$DEFAULT` qualifier.
    let (status, body) = get_policy_version(harness, &version_arn).await;
    assert_eq!(
        status, 200,
        "case {case:?} ({pass}): GetPolicyVersion returned {status} with {body:?}"
    );
    let detail = &body["PolicyVersion"];
    assert_eq!(
        detail.get("VersionId").and_then(Value::as_i64),
        Some(i64::from(effective_version)),
        "case {case:?} ({pass}): expected VersionId {effective_version}, got {detail:?}"
    );
    assert_eq!(
        text(detail, "Name"),
        stored.name,
        "case {case:?} ({pass}): GetPolicyVersion reports a Name the map does not hold: \
         {detail:?}"
    );
    assert_eq!(
        text(detail, "Status"),
        version.status.as_wire(),
        "case {case:?} ({pass}): GetPolicyVersion reports a Status the map does not hold: \
         {detail:?}"
    );
    assert_eq!(
        text(detail, "Document"),
        version.document,
        "case {case:?} ({pass}): GetPolicyVersion reports a Document the map does not hold: \
         {detail:?}"
    );
    let (status, by_default) =
        get_policy_version(harness, &format!("{policy_arn}/$DEFAULT")).await;
    assert_eq!(
        status, 200,
        "case {case:?} ({pass}): GetPolicyVersion of $DEFAULT returned {status} with \
         {by_default:?}"
    );
    assert_eq!(
        by_default["PolicyVersion"]
            .get("VersionId")
            .and_then(Value::as_i64),
        Some(i64::from(stored.default_version)),
        "case {case:?} ({pass}): $DEFAULT must resolve to the map's DefaultVersion {}, got \
         {by_default:?}",
        stored.default_version
    );

    // `GetResourcePolicy`, which resolves the attachment through the same map.
    let (status, resource) = get_resource_policy(
        harness,
        team_arn,
        &stored.name,
        stored.policy_type.as_wire(),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?} ({pass}): GetResourcePolicy returned {status} with {resource:?}"
    );
    assert_eq!(
        text(&resource, "PolicyVersionArn"),
        version_arn,
        "case {case:?} ({pass}): the attachment resolves to a version the map does not put \
         in effect: {resource:?}"
    );
    assert_eq!(
        text(&resource, "PolicyDocument"),
        version.document,
        "case {case:?} ({pass}): GetResourcePolicy reports a document the map does not hold: \
         {resource:?}"
    );

    // `ListResourcePolicies`, over the same attachments.
    let path = format!("/resource-policies/{}/?List", encode_label(team_arn));
    let attachments = all_entries(harness, &path, "ResourcePolicies").await;
    let attachment = attachments
        .iter()
        .find(|entry| text(entry, "PolicyArn") == policy_arn)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?} ({pass}): ListResourcePolicies does not report \
                 {policy_arn:?}: {attachments:?}"
            )
        });
    assert_eq!(
        text(attachment, "PolicyName"),
        stored.name,
        "case {case:?} ({pass}): ListResourcePolicies reports a PolicyName the map does not \
         hold: {attachment:?}"
    );
    assert_eq!(
        text(attachment, "PolicyType"),
        stored.policy_type.as_wire(),
        "case {case:?} ({pass}): ListResourcePolicies reports a PolicyType the map does not \
         hold: {attachment:?}"
    );

    version.document.clone()
}

/// Every reader answers out of the one map: each is held to the entry the map holds, and
/// when that entry is RE-recorded every one of them moves with it — there is no second copy
/// for any of them to answer out of.
#[tokio::test]
async fn every_catalog_reader_answers_out_of_the_one_map() {
    for (index, case) in reader_cases().iter().enumerate() {
        let harness = Harness::new();
        let policy_arn = case.policy_arn();
        if case.records {
            let attachable = if case.attach_default {
                case.default_version
            } else {
                case.attach_version
            };
            record_entry(
                &harness,
                case,
                1,
                &case.versions,
                case.default_version,
                attachable,
            );
        } else {
            assert!(
                state::seeded_policy_catalog().contains_key(&policy_arn),
                "case {:?}: the seeded row must name the entry a fresh store seeds, and \
                 {policy_arn:?} is not one of {:?}",
                case.case,
                state::seeded_policy_catalog().keys().collect::<Vec<_>>()
            );
        }

        let reference = case.reference();
        let (status, created) = harness
            .create(&create_body(
                &format!("catalog-reader-{index}"),
                std::slice::from_ref(&reference),
            ))
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: the attach gate refused {reference:?}: {created:?}",
            case.case
        );
        let team_arn = text(&created, "Arn");

        let first_effective = if case.attach_default {
            stored_policy(&harness, &policy_arn).default_version
        } else {
            case.attach_version
        };
        let first = assert_every_reader(
            case.case,
            "as the map held it",
            &harness,
            &team_arn,
            &policy_arn,
            first_effective,
        )
        .await;

        // The same ARN, re-recorded: the one map moved, so every reader above must move
        // with it.
        let later_attachable = if case.attach_default {
            case.later_default_version
        } else {
            case.attach_version
        };
        record_entry(
            &harness,
            case,
            2,
            &case.later_versions,
            case.later_default_version,
            later_attachable,
        );
        let later_effective = if case.attach_default {
            case.later_default_version
        } else {
            case.attach_version
        };
        let later = assert_every_reader(
            case.case,
            "after the map moved",
            &harness,
            &team_arn,
            &policy_arn,
            later_effective,
        )
        .await;
        assert_ne!(
            first, later,
            "case {:?}: the second pass must read a catalog that really moved",
            case.case
        );
    }
}

/// The attach gate decides out of that same map: a reference the map holds nothing under is
/// refused, and the very same reference is accepted once the map holds the policy and the
/// version it names — after which every read of the resource resolves it.
#[tokio::test]
async fn the_attach_gate_decides_out_of_the_same_map() {
    let harness = Harness::new();
    let absent = state::policy_arn("IdentityCenter", "NoSuchCatalogPolicy");
    let seeded = state::seeded_policy_catalog();
    let (present, _) = seeded
        .iter()
        .next()
        .expect("a fresh store seeds the catalog");

    let rows = [
        (
            "a policy the map holds nothing under, by version id",
            state::policy_version_arn(&absent, 1),
        ),
        (
            "a policy the map holds nothing under, as $DEFAULT",
            format!("{absent}/$DEFAULT"),
        ),
        (
            "a version of a policy the map DOES hold, that it holds no version for",
            state::policy_version_arn(present, 99),
        ),
    ];
    for (index, (case, reference)) in rows.iter().enumerate() {
        let (status, body) = harness
            .create(&create_body(
                &format!("catalog-gate-{index}"),
                std::slice::from_ref(reference),
            ))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: attaching {reference:?} returned {status} with {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected error code ValidationException, got {body:?}"
        );
    }

    // The same reference the first row was refused for, once the map holds it.
    let recorded = ReaderCase {
        case: "recorded after the refusal",
        category: "IdentityCenter",
        name: "NoSuchCatalogPolicy",
        policy_type: state::PolicyType::AwsManaged,
        records: true,
        versions: vec![1],
        default_version: 1,
        later_versions: vec![1],
        later_default_version: 1,
        attach_default: false,
        attach_version: 1,
    };
    record_entry(&harness, &recorded, 1, &recorded.versions, 1, 1);
    let reference = recorded.reference();
    let (status, created) = harness
        .create(&create_body(
            "catalog-gate-accepted",
            std::slice::from_ref(&reference),
        ))
        .await;
    assert_eq!(
        status, 200,
        "the gate must accept {reference:?} once the map holds it, got {status} with \
         {created:?}"
    );
    let team_arn = text(&created, "Arn");
    assert_every_reader(
        recorded.case,
        "once the map holds it",
        &harness,
        &team_arn,
        &recorded.policy_arn(),
        1,
    )
    .await;
}
