// SPDX-License-Identifier: CC0-1.0

//! `ComposeEnvironments` composes the environments of a GROUP, driven end to end
//! over the service's awsQuery HTTP surface.
//!
//! The rule under test: `ComposeEnvironmentsMessage$GroupName` is "the name of
//! the group to which the TARGET ENVIRONMENTS belong. Specify a group name only
//! if the environment name defined in each target environment's manifest ends
//! with a + (plus) character", so a manifest name ending in that placeholder is
//! a per-group TEMPLATE the request's group COMPLETES, and the call still does
//! what the operation is documented to do — "create or update a group of
//! environments that each run a separate component of a single application" —
//! for every component it resolves: it answers `200` with one
//! `EnvironmentDescription` per manifest, named by that manifest with the
//! placeholder replaced by the group, and leaves each of those environments
//! standing for `DescribeEnvironments`.
//!
//! The rows span what the group decides: a request naming a group beside
//! manifests that name complete environments, a manifest declaring the
//! placeholder under its group, the SAME manifest under another group (another
//! environment, so one manifest set serves two groups), a placeholder-declaring
//! manifest with no group to complete it, and a two-tier linked manifest set
//! under its group — plus the ungrouped control, so the group completion is
//! read on names that differ from the manifest's own.
//!
//! The manifest writer, the version upload and the composition call are the ones
//! the `composed_environments` suite owns; the harness (the router, the form
//! encoder, the XML reader and the polls) is `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, described_environments, given_application, given_version,
    manifest, WORKER_TIER_TYPE,
};
use crate::harness::{Answer, Emulator, SOLUTION_STACK};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

/// The web tier and the worker tier, as a manifest's `EnvironmentTier` declares
/// them (`EnvironmentTier$Name`: "for Standard-mode EC2-based web server —
/// `WebServer`", "for Standard-mode EC2-based backend application with Amazon SQS
/// — `Worker`").
const WEB_SERVER_TIER: Option<(&str, &str)> = Some((
    eb::state::TIER_NAME_WEB_SERVER,
    eb::state::TIER_TYPE_STANDARD,
));
/// See [`WEB_SERVER_TIER`].
const WORKER_TIER: Option<(&str, &str)> = Some((eb::state::TIER_NAME_WORKER, WORKER_TIER_TYPE));

/// One manifest a row uploads: the version label whose source bundle carries it,
/// the `EnvironmentName` it declares, the tier it declares and the links it
/// declares, as the manifest writes them.
type ManifestRow = (
    &'static str,
    &'static str,
    Option<(&'static str, &'static str)>,
    &'static [(&'static str, &'static str)],
);

/// One row of the table: the manifests it uploads, the group the request names,
/// the labels it carries, and the environment names the call must compose —
/// written out as literal data rather than recomputed from the service, since
/// what the row asserts is the completed name itself.
struct Row {
    case: &'static str,
    manifests: &'static [ManifestRow],
    group_name: Option<&'static str>,
    labels: &'static [&'static str],
    composed: &'static [&'static str],
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            // The control: no group, and every manifest names a complete
            // environment, so each name is composed as the manifest wrote it.
            case: "the control: no group, complete environment names",
            manifests: &[
                ("cgw-v-kept", "cgw-kept", WEB_SERVER_TIER, &[]),
                ("cgw-v-held", "cgw-held", WORKER_TIER, &[]),
            ],
            group_name: None,
            labels: &["cgw-v-kept", "cgw-v-held"],
            composed: &["cgw-kept", "cgw-held"],
        },
        Row {
            // A group named beside a COMPLETE environment name: there is no
            // placeholder for the group to complete, so the name stands as the
            // manifest wrote it.
            case: "a group named beside a complete environment name",
            manifests: &[("cgw-v-plain", "cgw-plain", None, &[])],
            group_name: Some("dev"),
            labels: &["cgw-v-plain"],
            composed: &["cgw-plain"],
        },
        Row {
            case: "one manifest declaring the group placeholder, under its group",
            manifests: &[("cgw-v-solo", "cgw-solo+", None, &[])],
            group_name: Some("dev"),
            labels: &["cgw-v-solo"],
            composed: &["cgw-solo-dev"],
        },
        Row {
            // The same manifest under ANOTHER group asks for another name, so
            // one manifest set composes one environment per group rather than
            // colliding on a single name.
            case: "the same manifest under another group",
            manifests: &[],
            group_name: Some("prod"),
            labels: &["cgw-v-solo"],
            composed: &["cgw-solo-prod"],
        },
        Row {
            // A request that names no group has no group to complete the
            // placeholder with, so the name is the manifest's stem.
            case: "a manifest declaring the group placeholder, with no group named",
            manifests: &[],
            group_name: None,
            labels: &["cgw-v-solo"],
            composed: &["cgw-solo"],
        },
        Row {
            // The two-tier, linked manifest set a client composes a group from:
            // a web-server component linked to a worker one, both named through
            // the placeholder and both completed by the group.
            case: "a two-tier linked manifest set under its group",
            manifests: &[
                (
                    "cgw-v-front",
                    "cgw-front+",
                    WEB_SERVER_TIER,
                    &[("WORKERQUEUE", "cgw-worker+")],
                ),
                ("cgw-v-worker", "cgw-worker+", WORKER_TIER, &[]),
            ],
            group_name: Some("dev"),
            labels: &["cgw-v-front", "cgw-v-worker"],
            composed: &["cgw-front-dev", "cgw-worker-dev"],
        },
    ]
}

/// What `DescribeEnvironments` reports for `names`, deleted environments
/// included — so a name nothing answers to is reported as nothing rather than as
/// something merely filtered out.
async fn described_by_names(emulator: &Emulator, case: &str, names: &[&str]) -> Answer {
    let params: Vec<(String, String)> = names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            (
                format!("EnvironmentNames.member.{}", index + 1),
                (*name).to_string(),
            )
        })
        .chain([("IncludeDeleted".to_string(), "true".to_string())])
        .collect();
    let params: Vec<(&str, &str)> = params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let described = emulator.call("DescribeEnvironments", &params).await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: expected 200 from DescribeEnvironments, got {} and body {}",
        described.status, described.body
    );
    described
}

/// RULE: every composition is served `200` and composes one environment per
/// manifest it resolved, under the name that manifest declares with the group
/// placeholder completed by the request's `GroupName`.
#[tokio::test]
async fn a_grouped_composition_composes_one_environment_per_manifest() {
    // ONE emulator for the whole table: the last assertion is that the account
    // holds exactly the environments the rows composed and no other.
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, "the table's application").await;
    let stack = SOLUTION_STACK.as_str().to_string();
    let mut composed_so_far: Vec<String> = Vec::new();

    for row in rows() {
        let case = row.case;
        for (version_label, manifest_name, tier, links) in row.manifests {
            given_version(
                &emulator,
                case,
                version_label,
                &[(
                    "env.yaml",
                    &manifest(manifest_name, Some(&stack), *tier, &[], links),
                )],
            )
            .await;
        }

        let composed = compose(&emulator, row.group_name, row.labels).await;
        assert_eq!(
            composed.status, 200,
            "case {case:?}: a well-formed composition is served, expected HTTP 200, got {} and \
             body {}",
            composed.status, composed.body
        );
        let answered = composed_environment_names(&composed);
        assert_eq!(
            answered,
            row.composed.to_vec(),
            "case {case:?}: expected the composed environments {:?}, got {answered:?} and body {}",
            row.composed,
            composed.body
        );

        // And the account holds an environment under exactly those names: the
        // composition wrote the record every later read of it reads.
        let after = described_by_names(&emulator, case, row.composed).await;
        let mut held = composed_environment_names(&after);
        held.sort();
        let mut expected: Vec<String> =
            row.composed.iter().map(|name| (*name).to_string()).collect();
        expected.sort();
        assert_eq!(
            held, expected,
            "case {case:?}: expected the account to hold {expected:?}, got {held:?} and body {}",
            after.body
        );
        composed_so_far.extend(expected);
    }

    // Over the whole table: the application holds one environment per manifest
    // the rows composed, so no row composed a second environment under a name.
    let (_environments, described) =
        described_environments(&emulator, "the application's environments").await;
    let mut held = composed_environment_names(&described);
    held.sort();
    composed_so_far.sort();
    assert_eq!(
        held, composed_so_far,
        "case \"the application's environments\": expected the application to hold exactly the \
         environments the table composed, got body {}",
        described.body
    );
}

/// RULE, per group: the environment a grouped composition names is keyed on the
/// COMPLETED name, so composing one manifest set twice under one group updates
/// the environment the first call launched — one `EnvironmentId` for that name —
/// while the same set under another group is an environment of its own.
#[tokio::test]
async fn composing_one_group_twice_keeps_one_environment_id() {
    let case = "one grouped manifest composed twice";
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, case).await;
    let stack = SOLUTION_STACK.as_str().to_string();
    given_version(
        &emulator,
        case,
        "cgi-v-front",
        &[(
            "env.yaml",
            &manifest("cgi-front+", Some(&stack), None, &[], &[]),
        )],
    )
    .await;

    let first = compose(&emulator, Some("dev"), &["cgi-v-front"]).await;
    let again = compose(&emulator, Some("dev"), &["cgi-v-front"]).await;
    let other = compose(&emulator, Some("prod"), &["cgi-v-front"]).await;
    for (answer, group) in [(&first, "dev"), (&again, "dev"), (&other, "prod")] {
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200 from the composition under {group:?}, got {} and \
             body {}",
            answer.status, answer.body
        );
    }
    assert_eq!(
        (
            composed_environment_names(&first),
            composed_environment_names(&again),
            composed_environment_names(&other),
        ),
        (
            vec!["cgi-front-dev".to_string()],
            vec!["cgi-front-dev".to_string()],
            vec!["cgi-front-prod".to_string()],
        ),
        "case {case:?}: expected the group to complete the manifest name on every call, got \
         bodies {} | {} | {}",
        first.body,
        again.body,
        other.body
    );

    let first_id = first.value("Environments/member/EnvironmentId");
    assert!(
        first_id.is_some_and(|id| !id.is_empty()),
        "case {case:?}: expected the composition to report an EnvironmentId, got body {}",
        first.body
    );
    assert_eq!(
        again.value("Environments/member/EnvironmentId"),
        first_id,
        "case {case:?}: expected the second composition of the group to report the environment \
         the first one launched, got body {}",
        again.body
    );
    assert_ne!(
        other.value("Environments/member/EnvironmentId"),
        first_id,
        "case {case:?}: expected another group to carry an environment of its own, got body {}",
        other.body
    );

    // The account holds one environment per group, not one per call.
    let (_environments, described) = described_environments(&emulator, case).await;
    let mut held = composed_environment_names(&described);
    held.sort();
    assert_eq!(
        held,
        vec![
            "cgi-front-dev".to_string(),
            "cgi-front-prod".to_string()
        ],
        "case {case:?}: expected one environment per group, got body {}",
        described.body
    );
}
