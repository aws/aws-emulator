// SPDX-License-Identifier: CC0-1.0

//! The managed platform catalog as a client that only reads the API sees it,
//! driven end to end over the service's awsQuery HTTP surface.
//!
//! RULE under test: `ListPlatformVersions` names every version each published
//! platform branch offers — a `Ready` summary for the release Elastic Beanstalk
//! RECOMMENDS for that branch, carrying
//! `PlatformLifecycleState` `Recommended`, which
//! `PlatformSummary$PlatformLifecycleState` documents as "Possible values:
//! `recommended` | empty", beside a `Ready` summary for each release that version
//! superseded, which is served in full under its own ARN and carries no
//! value at all, "supported but isn't the recommended one for its branch".
//!
//! Why it matters beyond the listing: a client picking a platform takes the
//! version the catalog recommends for its branch, and an environment running an
//! older release of that branch is exactly the state a managed PLATFORM UPDATE
//! starts from. So the second test follows the path a client takes — read the
//! supported branches, read the version each one recommends, launch on the older
//! release the service still serves, and read the managed action back.
//!
//! Every row is discovered over the wire rather than written out here: the
//! branches come from `ListPlatformBranches` and the versions from
//! `ListPlatformVersions`, so the first rule is asserted over every branch the
//! catalog currently supports rather than over the one an issue cited.
//!
//! The HTTP harness ([`crate::lifecycle::Emulator`]), the Ready-poll
//! ([`crate::lifecycle::wait_for_status`]) and the branch reader
//! ([`crate::platform_branches`]) are the ones the other suites of this binary
//! use, so this suite adds no second copy of any of them.

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

use crate::lifecycle::{wait_for_status, Answer, Emulator, PAST_DUE, TEST_REGION};
use crate::platform_branches::{branches, filter_params, list};

/// `PlatformStatus` of a platform version an environment can be launched on,
/// from `PlatformDescription$PlatformStatus` ("Possible values: `Creating` |
/// `Failed` | `Ready` | `Deleting` | `Deleted`").
const READY: &str = "Ready";

/// `PlatformLifecycleState` of the one version of a branch that is its
/// recommended one, in the spelling a response carries
/// (`PlatformDescription$PlatformLifecycleState`: "Possible values:
/// `Recommended` | `null`").
const RECOMMENDED: &str = "Recommended";

/// The `LifecycleState` a `ListPlatformBranches` term selects the branches
/// Elastic Beanstalk currently supports by, in the lower-case spelling
/// `ListPlatformBranchesRequest$Filters` documents.
const SUPPORTED: &str = "supported";

/// How many branches the launch rule below is driven over: three rows of
/// different platform families, so the rule is asserted over a set rather than
/// over one branch, and few enough that the suite launches three environments
/// rather than one per published branch.
const LAUNCHED_BRANCHES: usize = 3;

/// The managed-update configuration the launched environments carry, from
/// Elastic Beanstalk's published configuration-option reference: managed updates
/// enabled, a maintenance window, and the update level that admits a release
/// outside the version line the environment runs.
const MANAGED_ACTIONS: &str = "aws:elasticbeanstalk:managedactions";
/// See [`MANAGED_ACTIONS`].
const PLATFORM_UPDATE_NAMESPACE: &str = "aws:elasticbeanstalk:managedactions:platformupdate";
/// See [`MANAGED_ACTIONS`].
const MANAGED_ACTIONS_ENABLED: &str = "ManagedActionsEnabled";
/// See [`MANAGED_ACTIONS`].
const PREFERRED_START_TIME: &str = "PreferredStartTime";
/// See [`MANAGED_ACTIONS`].
const UPDATE_LEVEL: &str = "UpdateLevel";
/// "`UpdateLevel`: the highest level of update to apply with managed platform
/// updates", in the spelling the option publishes.
const MINOR: &str = "minor";

/// A maintenance window, as `PreferredStartTime` states one: a weekday and a
/// time of day in UTC.
const WINDOW: &str = "Tue:09:00";

/// The `ActionType` of a managed platform update, from the modelled set
/// (`eb::ops::types::ACTION_TYPE_VALUES`).
const PLATFORM_UPDATE_ACTION: &str = "PlatformUpdate";

/// The `ActionStatus` of an action the service has scheduled and not started,
/// from the modelled set (`eb::ops::types::ACTION_STATUS_VALUES`).
const SCHEDULED: &str = "Scheduled";

/// One platform version as `ListPlatformVersions` reported it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Listed {
    arn: String,
    version: String,
    status: String,
    /// `PlatformLifecycleState`, or the empty string when the summary carries no
    /// such element at all.
    lifecycle_state: String,
}

/// Read the `PlatformSummaryList` of one answer.
fn summaries(answer: &Answer) -> Vec<Listed> {
    answer
        .elements_at("PlatformSummaryList/member")
        .into_iter()
        .map(|member| Listed {
            arn: member.value("PlatformArn").unwrap_or_default().to_string(),
            version: member
                .value("PlatformVersion")
                .unwrap_or_default()
                .to_string(),
            status: member
                .value("PlatformStatus")
                .unwrap_or_default()
                .to_string(),
            lifecycle_state: member
                .value("PlatformLifecycleState")
                .unwrap_or_default()
                .to_string(),
        })
        .collect()
}

/// The names of the branches `ListPlatformBranches` reports in the life-cycle
/// state [`SUPPORTED`] — the inventory a client picking a platform reads.
async fn supported_branches(emulator: &Emulator) -> Vec<String> {
    let params = filter_params(0, "LifecycleState", "=", &[SUPPORTED.to_string()]);
    let answer = list(emulator, &params).await;
    let names: Vec<String> = branches(&answer, SUPPORTED)
        .into_iter()
        .map(|branch| branch.branch_name)
        .collect();
    assert!(
        names.len() > 1,
        "case \"supported branches\": expected the catalog to publish several supported branches, \
         got {names:?}"
    );
    names
}

/// Every version `ListPlatformVersions` names for `branch_name`.
async fn versions_of(emulator: &Emulator, branch_name: &str) -> Vec<Listed> {
    let answer = emulator
        .call(
            "ListPlatformVersions",
            &[
                ("Filters.member.1.Type", "PlatformBranchName"),
                ("Filters.member.1.Operator", "="),
                ("Filters.member.1.Values.member.1", branch_name),
            ],
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {branch_name:?}: expected 200 from ListPlatformVersions, got {} and body {}",
        answer.status, answer.body
    );
    summaries(&answer)
}

/// RULE: every supported branch that publishes a platform version is listed at every
/// `Ready` version it publishes, exactly one of which — the one it recommends — carries
/// the recommended state, since a branch has a single recommended platform version.
#[tokio::test]
async fn every_supported_branch_is_listed_at_every_ready_version_it_publishes() {
    let emulator = Emulator::new();

    let mut branches_with_versions = 0usize;
    for branch_name in supported_branches(&emulator).await {
        let case = branch_name.as_str();
        let versions = versions_of(&emulator, case).await;
        // A branch that is not a runtime an application is deployed on at all
        // (the custom-platform builder, which supports no environment tier)
        // publishes no version; every branch that publishes one is a row.
        if versions.is_empty() {
            continue;
        }
        branches_with_versions += 1;

        // Every version the service's own catalog PUBLISHES for the branch is a row of
        // the listing, and every one of them is launchable.
        let expected: Vec<String> = eb::state::SOLUTION_STACKS
            .iter()
            .filter(|stack| stack.branch_name == case)
            .flat_map(|stack| stack.published_versions())
            .collect();
        let listed: Vec<String> = versions
            .iter()
            .map(|version| version.version.clone())
            .collect();
        assert_eq!(
            listed, expected,
            "case {case:?}: a listing names every version a branch publishes, got {versions:?}"
        );
        for version in &versions {
            assert_eq!(
                version.status, READY,
                "case {case:?}: every version a branch offers is launchable, so {} must be \
                 {READY}, got {:?}",
                version.version, version.status
            );
        }

        // Exactly one row of the branch is the version it recommends, which is
        // what a client picking a platform selects on.
        let recommended: Vec<&Listed> = versions
            .iter()
            .filter(|version| version.lifecycle_state == RECOMMENDED)
            .collect();
        assert_eq!(
            recommended.len(),
            1,
            "case {case:?}: a branch has a single recommended platform version, got {versions:?}"
        );
    }
    assert!(
        branches_with_versions > 1,
        "case \"catalog spread\": expected several supported branches to publish versions, got \
         {branches_with_versions}"
    );
}

/// The release the recommended version of `branch_name` superseded, as the
/// service serves it: the ARN comes from the service's own catalog and
/// `DescribePlatformVersion` must answer for it — `Ready`, and carrying no
/// life-cycle state, since the branch recommends another version — before a launch
/// below uses it. `None` for a branch whose current release is its first.
async fn older_release(emulator: &Emulator, branch_name: &str) -> Option<Listed> {
    let superseded = eb::state::SOLUTION_STACKS
        .iter()
        .find(|stack| stack.branch_name == branch_name)?
        .superseded_version()?;
    let arn = eb::state::platform_arn_of(TEST_REGION, branch_name, &superseded);
    let described = emulator
        .call("DescribePlatformVersion", &[("PlatformArn", arn.as_str())])
        .await;
    assert_eq!(
        described.status, 200,
        "case {branch_name:?}: the release the recommended version superseded must be served, got \
         {} and body {}",
        described.status, described.body
    );
    assert_eq!(
        described.value("PlatformDescription/PlatformStatus"),
        Some(READY),
        "case {branch_name:?}: an older release stays launchable, so it is {READY}, got body {}",
        described.body
    );
    assert_eq!(
        described.value("PlatformDescription/PlatformLifecycleState"),
        None,
        "case {branch_name:?}: a branch has a single recommended platform version, so an older \
         release carries no PlatformLifecycleState, got body {}",
        described.body
    );
    Some(Listed {
        arn,
        version: superseded,
        status: READY.to_string(),
        lifecycle_state: String::new(),
    })
}

/// RULE: an older `Ready` version of a supported branch is launchable, and an
/// environment launched on it with managed platform updates enabled has a
/// `PlatformUpdate` managed action scheduled for it, which applying carries to the
/// release the listing recommends — the managed-update surface a client reaches by
/// reading the catalog and nothing else.
#[tokio::test]
async fn an_environment_launched_on_an_older_served_version_has_a_platform_update_scheduled() {
    let emulator = Emulator::new();

    // The rows: the first supported branches that hold a release their
    // recommended version superseded. The recommended version comes from the
    // listing and the older one is read back over the wire with
    // `DescribePlatformVersion` before it is used, so both ARNs below are ones
    // the SERVICE answered for.
    let mut rows: Vec<(String, Listed, Listed)> = Vec::new();
    for branch_name in supported_branches(&emulator).await {
        let versions = versions_of(&emulator, &branch_name).await;
        let recommended = versions
            .iter()
            .find(|version| version.lifecycle_state == RECOMMENDED && version.status == READY);
        let older = older_release(&emulator, &branch_name).await;
        if let (Some(recommended), Some(older)) = (recommended, older) {
            rows.push((branch_name.clone(), older, recommended.clone()));
        }
        if rows.len() == LAUNCHED_BRANCHES {
            break;
        }
    }
    assert_eq!(
        rows.len(),
        LAUNCHED_BRANCHES,
        "case \"catalog spread\": expected {LAUNCHED_BRANCHES} supported branches serving an \
         older {READY} version beside the recommended one, got {rows:?}"
    );

    let application = "listed-update-app";
    let created = emulator
        .call("CreateApplication", &[("ApplicationName", application)])
        .await;
    assert_eq!(
        created.status, 200,
        "fixture: CreateApplication answered {} with body {}",
        created.status, created.body
    );

    for (index, (branch_name, older, recommended)) in rows.iter().enumerate() {
        let case = branch_name.as_str();
        let name = format!("listed-update-env-{index}");

        let launched = emulator
            .call(
                "CreateEnvironment",
                &[
                    ("ApplicationName", application),
                    ("EnvironmentName", name.as_str()),
                    ("PlatformArn", older.arn.as_str()),
                    ("OptionSettings.member.1.Namespace", MANAGED_ACTIONS),
                    (
                        "OptionSettings.member.1.OptionName",
                        MANAGED_ACTIONS_ENABLED,
                    ),
                    ("OptionSettings.member.1.Value", "true"),
                    ("OptionSettings.member.2.Namespace", MANAGED_ACTIONS),
                    ("OptionSettings.member.2.OptionName", PREFERRED_START_TIME),
                    ("OptionSettings.member.2.Value", WINDOW),
                    (
                        "OptionSettings.member.3.Namespace",
                        PLATFORM_UPDATE_NAMESPACE,
                    ),
                    ("OptionSettings.member.3.OptionName", UPDATE_LEVEL),
                    ("OptionSettings.member.3.Value", MINOR),
                ],
            )
            .await;
        assert_eq!(
            launched.status, 200,
            "case {case:?}: an environment must launch on the older {READY} version the service \
             serves, got {} and body {}",
            launched.status, launched.body
        );
        assert_eq!(
            launched.value("PlatformArn"),
            Some(older.arn.as_str()),
            "case {case:?}: the environment must report the version it was launched on, got {}",
            launched.body
        );
        wait_for_status(&emulator, case, &name, eb::state::STATUS_READY).await;

        // The managed action the service has due for it: the update to the
        // release the same listing marks recommended.
        let actions = emulator
            .call(
                "DescribeEnvironmentManagedActions",
                &[("EnvironmentName", name.as_str())],
            )
            .await;
        assert_eq!(
            actions.status, 200,
            "case {case:?}: expected 200 from DescribeEnvironmentManagedActions, got {} and body \
             {}",
            actions.status, actions.body
        );
        let reported = actions.elements_at("ManagedActions/member");
        let update = reported
            .iter()
            .find(|action| action.value("ActionType") == Some(PLATFORM_UPDATE_ACTION))
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: an environment running a release its branch has superseded \
                     must have a {PLATFORM_UPDATE_ACTION} scheduled, got body {}",
                    actions.body
                )
            });
        assert_eq!(
            update.value("Status"),
            Some(SCHEDULED),
            "case {case:?}: an action waiting for its maintenance window is {SCHEDULED}, got body \
             {}",
            update.body
        );
        let action_id = update
            .value("ActionId")
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: a managed action is reported under an id, got body {}",
                    update.body
                )
            })
            .to_string();

        // "Applies a scheduled managed action immediately": the update runs, and
        // the environment then runs the release the listing recommends.
        let applied = emulator
            .call(
                "ApplyEnvironmentManagedAction",
                &[
                    ("EnvironmentName", name.as_str()),
                    ("ActionId", action_id.as_str()),
                ],
            )
            .await;
        assert_eq!(
            applied.status, 200,
            "case {case:?}: expected 200 from ApplyEnvironmentManagedAction, got {} and body {}",
            applied.status, applied.body
        );
        assert_eq!(
            applied.value("ActionId"),
            Some(action_id.as_str()),
            "case {case:?}: the apply answers for the action it was given, got {}",
            applied.body
        );

        // The work the clock owes once the action has been started.
        std::thread::sleep(PAST_DUE);
        wait_for_status(&emulator, case, &name, eb::state::STATUS_READY).await;

        let environments = emulator
            .call(
                "DescribeEnvironments",
                &[("EnvironmentNames.member.1", name.as_str())],
            )
            .await;
        assert_eq!(
            environments.value("Environments/member/PlatformArn"),
            Some(recommended.arn.as_str()),
            "case {case:?}: the applied update must move the environment to the release the \
             listing recommends ({}), got {}",
            recommended.version,
            environments.body
        );
    }
}
