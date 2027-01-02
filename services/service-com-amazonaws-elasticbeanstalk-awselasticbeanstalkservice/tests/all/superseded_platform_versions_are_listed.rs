// SPDX-License-Identifier: CC0-1.0

//! The set of platform versions a supported platform branch OFFERS, driven end to
//! end over the service's awsQuery HTTP surface.
//!
//! RULE under test: a platform branch offers every release it has published that
//! the service still serves — the release it recommends and the release(s) that
//! one superseded — so `ListPlatformVersions` names them ALL, each with
//! `PlatformStatus` `Ready`, and exactly one of them, the highest, carries
//! `PlatformLifecycleState` (`PlatformSummary$PlatformLifecycleState`: "Possible
//! values: `recommended` | empty. If an empty value is returned, the platform
//! version is supported but isn't the recommended one for its branch") while each
//! superseded release carries none. That is what lets a client resolve a branch to
//! a version BELOW its recommended one — the state a minor platform update is
//! available from.
//!
//! The rows are discovered over the WIRE: the branches from `ListPlatformBranches`
//! filtered to the state Elastic Beanstalk supports, their versions from
//! `ListPlatformVersions`. The readings span how a client asks for them — the
//! branch's own listing, that listing narrowed to `Ready`, the two documented ways
//! to ask for the versions BELOW the recommended one (`PlatformVersion <` and
//! `PlatformLifecycleState !=`), the same listing read one row at a time through
//! `NextToken`, and the listing in a SECOND region, since a platform version's ARN
//! names the region it is addressed in.
//!
//! The HTTP harness ([`crate::lifecycle::Emulator`]) and the branch reader
//! ([`crate::platform_branches`]) are the ones the other platform suites use, so
//! this suite adds no second copy of either.

use std::collections::BTreeSet;

use crate::lifecycle::{Answer, Emulator, TEST_REGION};
use crate::platform_branches::{branches, filter_params, list};

/// `PlatformStatus` of a platform version an environment can be launched on, from
/// `PlatformDescription$PlatformStatus` ("Possible values: `Creating` | `Failed` |
/// `Ready` | `Deleting` | `Deleted`").
const READY: &str = "Ready";

/// `PlatformLifecycleState` of the one version of a branch that is its recommended
/// one, in the spelling a response carries
/// (`PlatformDescription$PlatformLifecycleState`: "Possible values: `Recommended`
/// | `null`").
const RECOMMENDED: &str = "Recommended";

/// The same state as a FILTER term spells it (`PlatformFilter$Values`:
/// "`PlatformLifecycleState`: `recommended`"), which is the spelling a client
/// writes.
const RECOMMENDED_FILTER_VALUE: &str = "recommended";

/// The `LifecycleState` a `ListPlatformBranches` term selects the branches Elastic
/// Beanstalk currently supports by, in the lower-case spelling
/// `ListPlatformBranchesRequest$Filters` documents.
const SUPPORTED: &str = "supported";

/// A second region, so the rule is read where a platform version's ARN names
/// another region than the one every other reading uses.
const OTHER_REGION: &str = "eu-central-1";

/// How many rows one page of the paged reading carries: one, so a branch offering
/// several versions is only assembled by following `NextToken` to the end.
const PAGE_SIZE: &str = "1";

/// One platform version as a listing reported it.
#[derive(Debug, Clone)]
struct Listed {
    arn: String,
    version: String,
    status: String,
    /// `PlatformLifecycleState`, or the empty string when the summary carries no
    /// such element at all — "absent" and "present but empty" are one answer to a
    /// client picking a version.
    lifecycle_state: String,
}

/// The `PlatformSummaryList` of one answer.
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
                .values_at_including_empty("PlatformLifecycleState")
                .first()
                .unwrap_or(&"")
                .to_string(),
        })
        .collect()
}

/// Every summary the request `params` serves in `region`, following `NextToken` to
/// the end when `page_size` bounds a page.
async fn served(
    emulator: &Emulator,
    case: &str,
    region: &str,
    params: &[(&str, &str)],
    page_size: Option<&str>,
) -> Vec<Listed> {
    let mut collected: Vec<Listed> = Vec::new();
    let mut next_token: Option<String> = None;
    loop {
        let mut params: Vec<(&str, &str)> = params.to_vec();
        if let Some(page_size) = page_size {
            params.push(("MaxRecords", page_size));
        }
        if let Some(token) = next_token.as_deref() {
            params.push(("NextToken", token));
        }
        let answer = emulator
            .call_in_region(region, "ListPlatformVersions", &params)
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected 200 from ListPlatformVersions, got {} and body {}",
            answer.status, answer.body
        );
        collected.extend(summaries(&answer));
        next_token = answer.value("NextToken").map(str::to_string);
        if next_token.is_none() {
            break;
        }
        assert!(
            collected.len() <= 10_000,
            "case {case:?}: a paged listing must terminate, got {} rows",
            collected.len()
        );
    }
    collected
}

/// The filter term selecting one branch's versions, as awsQuery form parameters.
fn branch_term(branch_name: &str) -> Vec<(&str, &str)> {
    vec![
        ("Filters.member.1.Type", "PlatformBranchName"),
        ("Filters.member.1.Operator", "="),
        ("Filters.member.1.Values.member.1", branch_name),
    ]
}

/// Whether the dotted-numeric `left` orders BELOW `right`, compared component by
/// component numerically, so `4.0.9` is below `4.0.11` where a byte comparison
/// would put it above. Stated here rather than taken from the service, so the
/// ordering the rule rests on is this suite's own.
fn orders_below(left: &str, right: &str) -> bool {
    let components = |version: &str| {
        version
            .split('.')
            .map(|component| component.parse::<u64>().ok())
            .collect::<Option<Vec<u64>>>()
    };
    match (components(left), components(right)) {
        (Some(left), Some(right)) => left < right,
        _ => left < right,
    }
}

/// The versions of `listed`, as a set.
fn version_set(listed: &[Listed]) -> BTreeSet<String> {
    listed
        .iter()
        .map(|version| version.version.clone())
        .collect()
}

#[tokio::test]
async fn a_supported_branch_offers_its_superseded_releases_beside_the_recommended_one() {
    let emulator = Emulator::new();

    // The branches a client picking a platform reads.
    let params = filter_params(0, "LifecycleState", "=", &[SUPPORTED.to_string()]);
    let answer = list(&emulator, &params).await;
    let supported: Vec<String> = branches(&answer, SUPPORTED)
        .into_iter()
        .map(|branch| branch.branch_name)
        .collect();
    assert!(
        supported.len() > 1,
        "case \"supported branches\": expected several supported branches, got {supported:?}"
    );

    let mut with_versions = 0usize;
    let mut with_a_superseded_release = 0usize;
    for branch_name in &supported {
        let term = branch_term(branch_name);
        let offered = served(&emulator, branch_name, TEST_REGION, &term, None).await;
        // A branch that is no runtime an application is deployed on at all (the
        // custom-platform builder) offers no version; every branch that offers one
        // is a row of the rule.
        if offered.is_empty() {
            continue;
        }
        with_versions += 1;

        // Every version a branch still offers is launchable, and names itself and
        // its branch in its own ARN.
        for version in &offered {
            assert_eq!(
                version.status, READY,
                "case {branch_name:?}: every version a branch offers is launchable, so {:?} must \
                 be {READY}, got {:?}",
                version.version, version.status
            );
            assert!(
                version
                    .arn
                    .ends_with(&format!("/{branch_name}/{}", version.version)),
                "case {branch_name:?}: a version's ARN names its branch and itself, got {:?}",
                version.arn
            );
        }

        // Exactly one of them is the branch's recommended version, and it is the
        // highest of them.
        let recommended: Vec<&Listed> = offered
            .iter()
            .filter(|version| version.lifecycle_state == RECOMMENDED)
            .collect();
        assert_eq!(
            recommended.len(),
            1,
            "case {branch_name:?}: a branch has a single recommended platform version, got \
             {offered:?}"
        );
        let recommended = recommended[0].clone();
        let superseded: Vec<Listed> = offered
            .iter()
            .filter(|version| version.version != recommended.version)
            .cloned()
            .collect();
        for version in &superseded {
            assert_eq!(
                version.lifecycle_state, "",
                "case {branch_name:?}: a version that is not the branch's recommended one is \
                 supported but not recommended, so it carries no PlatformLifecycleState, got {:?}",
                version.lifecycle_state
            );
            assert!(
                orders_below(&version.version, &recommended.version),
                "case {branch_name:?}: the superseded {:?} must order below the recommended {:?}",
                version.version,
                recommended.version
            );
        }
        if superseded.is_empty() {
            // A branch whose first release is still its current one has nothing
            // below it; the spread assertion below holds the catalog to offering
            // branches that do.
            continue;
        }
        with_a_superseded_release += 1;

        // The same set, however the client asks for it: narrowed to the launchable
        // status, read one row at a time through `NextToken`, and addressed in a
        // second region.
        let mut ready_term = term.clone();
        ready_term.extend([
            ("Filters.member.2.Type", "PlatformStatus"),
            ("Filters.member.2.Operator", "="),
            ("Filters.member.2.Values.member.1", READY),
        ]);
        for (case, reading, page_size, region) in [
            ("PlatformStatus = Ready", ready_term, None, TEST_REGION),
            ("read one row at a time", term.clone(), Some(PAGE_SIZE), TEST_REGION),
            ("in a second region", term.clone(), None, OTHER_REGION),
        ] {
            let case = &format!("{branch_name}: {case}");
            let also = served(&emulator, case, region, &reading, page_size).await;
            assert_eq!(
                version_set(&also),
                version_set(&offered),
                "case {case:?}: expected the versions the branch offers, got {also:?}"
            );
            for version in &also {
                assert!(
                    version.arn.starts_with(&format!(
                        "arn:aws:elasticbeanstalk:{region}::platform/"
                    )),
                    "case {case:?}: a platform version is addressed in the region the request was \
                     signed for, got {:?}",
                    version.arn
                );
            }
        }

        // And the two documented ways to ask for the versions BELOW the one the
        // branch recommends both serve exactly those.
        let below: BTreeSet<String> = superseded
            .iter()
            .map(|version| version.version.clone())
            .collect();
        let mut version_below = term.clone();
        version_below.extend([
            ("Filters.member.2.Type", "PlatformVersion"),
            ("Filters.member.2.Operator", "<"),
            ("Filters.member.2.Values.member.1", recommended.version.as_str()),
        ]);
        let mut not_recommended = term.clone();
        not_recommended.extend([
            ("Filters.member.2.Type", "PlatformLifecycleState"),
            ("Filters.member.2.Operator", "!="),
            (
                "Filters.member.2.Values.member.1",
                RECOMMENDED_FILTER_VALUE,
            ),
        ]);
        for (case, reading) in [
            ("PlatformVersion < the recommended one", version_below),
            ("PlatformLifecycleState != recommended", not_recommended),
        ] {
            let case = &format!("{branch_name}: {case}");
            let selected = served(&emulator, case, TEST_REGION, &reading, None).await;
            assert_eq!(
                version_set(&selected),
                below,
                "case {case:?}: expected exactly the releases below the recommended {:?}, got \
                 {selected:?}",
                recommended.version
            );
        }
    }

    assert!(
        with_versions > 1,
        "case \"catalog spread\": expected several supported branches to offer versions, got \
         {with_versions}"
    );
    // The premise the managed-platform-update surface rests on: a client can find
    // a supported branch offering a version below its recommended one.
    assert!(
        with_a_superseded_release > 1,
        "case \"catalog spread\": expected several supported branches to offer a release below \
         the one they recommend, got {with_a_superseded_release}"
    );
}
