// SPDX-License-Identifier: CC0-1.0

//! The life-cycle state an AWS-owned platform-version SUMMARY carries, driven end
//! to end over the service's awsQuery HTTP surface.
//!
//! RULE under test: `ListPlatformVersions` serves a summary for every version a
//! platform branch publishes, and that summary
//! carries `PlatformLifecycleState` — `PlatformSummary$PlatformLifecycleState`
//! documents "Possible values: `recommended` | empty", which a response spells
//! `Recommended`, and a version that is not the recommended one of its branch is
//! listed and described with no state at all, the documented "supported but isn't
//! the recommended
//! one for its branch" value. `DescribePlatformVersion` reports the IDENTICAL
//! value for the same `PlatformArn`, so a client that read a summary needs no
//! second read to learn which version to pick.
//!
//! The rows span how a client reads the catalog: the unfiltered listing, the
//! AWS-owned subset, the documented `PlatformLifecycleState = recommended`
//! filter, one branch's own listing, and a PAGED read that follows `NextToken` to
//! the end — and within each of them the rule is asserted on every row served,
//! which covers the rows whose `PlatformArn` sorts FIRST (what a client that sorts
//! the catalog by ARN reads) as well as the rest.
//!
//! The HTTP harness ([`crate::lifecycle::Emulator`]) is the one every other
//! platform suite of this binary drives the service with, so this suite adds no
//! second copy of it.

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

use crate::lifecycle::{Answer, Emulator, TEST_REGION};

/// `PlatformLifecycleState` of a version that is its branch's recommended one, in
/// the spelling a response carries (`PlatformDescription$PlatformLifecycleState`:
/// "Possible values: `Recommended` | `null`").
const RECOMMENDED: &str = "Recommended";

/// `PlatformStatus` of a platform version an environment can be launched on, from
/// `PlatformDescription$PlatformStatus` ("Possible values: `Creating` | `Failed` |
/// `Ready` | `Deleting` | `Deleted`").
const READY: &str = "Ready";

/// How many of a listing's rows are read back with `DescribePlatformVersion`:
/// the LOWEST `PlatformArn`s, the rows a client that sorts the catalog by ARN
/// reads first, plus enough beside them for the agreement to be asserted over a
/// set rather than one row.
const AGREEING_ROWS: usize = 3;

/// One summary of a listing: its ARN, its version and the
/// `PlatformLifecycleState` it carries, the empty string when the summary carries
/// no such element at all — "absent" and "present but empty" are the same answer
/// to a client selecting the recommended version, and both are a divergence here.
#[derive(Debug, Clone)]
struct Summary {
    arn: String,
    version: String,
    lifecycle_state: String,
}

/// The `PlatformSummaryList` of one answer.
fn summaries(answer: &Answer) -> Vec<Summary> {
    answer
        .elements_at("PlatformSummaryList/member")
        .into_iter()
        .map(|member| Summary {
            arn: member.value("PlatformArn").unwrap_or_default().to_string(),
            version: member
                .value("PlatformVersion")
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

/// One way a client reads the catalog: the request parameters, and how many rows
/// one page may carry (`None` for an unpaged read).
struct Reading {
    case: &'static str,
    params: &'static [(&'static str, &'static str)],
    page_size: Option<&'static str>,
}

/// The readings the rule is asserted over. The `PlatformLifecycleState` value is
/// driven in the lower-case spelling `PlatformFilter$Values` documents
/// ("`PlatformLifecycleState`: `recommended`"), which is the one a client writes.
const READINGS: &[Reading] = &[
    Reading {
        case: "unfiltered",
        params: &[],
        page_size: None,
    },
    Reading {
        case: "PlatformOwner = AWSElasticBeanstalk",
        params: &[
            ("Filters.member.1.Type", "PlatformOwner"),
            ("Filters.member.1.Operator", "="),
            ("Filters.member.1.Values.member.1", "AWSElasticBeanstalk"),
        ],
        page_size: None,
    },
    Reading {
        case: "PlatformLifecycleState = recommended",
        params: &[
            ("Filters.member.1.Type", "PlatformLifecycleState"),
            ("Filters.member.1.Operator", "="),
            ("Filters.member.1.Values.member.1", "recommended"),
        ],
        page_size: None,
    },
    Reading {
        case: "ProgrammingLanguageName = Python",
        params: &[
            ("Filters.member.1.Type", "ProgrammingLanguageName"),
            ("Filters.member.1.Operator", "="),
            ("Filters.member.1.Values.member.1", "Python"),
        ],
        page_size: None,
    },
    Reading {
        case: "AWS-owned, read page by page to the end",
        params: &[
            ("Filters.member.1.Type", "PlatformOwner"),
            ("Filters.member.1.Operator", "="),
            ("Filters.member.1.Values.member.1", "AWSElasticBeanstalk"),
        ],
        page_size: Some("4"),
    },
];

/// Every summary `reading` serves, following `NextToken` to the end when it is
/// read page by page.
async fn served(emulator: &Emulator, reading: &Reading) -> Vec<Summary> {
    let case = reading.case;
    let mut collected: Vec<Summary> = Vec::new();
    let mut next_token: Option<String> = None;
    loop {
        let mut params: Vec<(&str, &str)> = reading.params.to_vec();
        if let Some(page_size) = reading.page_size {
            params.push(("MaxRecords", page_size));
        }
        if let Some(token) = next_token.as_deref() {
            params.push(("NextToken", token));
        }
        let answer = emulator.call("ListPlatformVersions", &params).await;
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

#[tokio::test]
async fn every_served_summary_states_whether_its_branch_recommends_it_and_the_description_agrees() {
    let emulator = Emulator::new();

    for reading in READINGS {
        let case = reading.case;
        let mut served = served(&emulator, reading).await;
        assert!(
            served.len() > 1,
            "case {case:?}: expected the catalog to serve several platform versions, got {served:?}"
        );

        // Exactly the version its branch recommends carries the state, which is
        // the newest of the versions that branch publishes.
        for summary in &served {
            let recommends = eb::state::SOLUTION_STACKS.iter().any(|stack| {
                eb::state::platform_arn_of(TEST_REGION, stack.branch_name, stack.platform_version)
                    == summary.arn
            });
            let expected = match recommends {
                true => RECOMMENDED,
                false => "",
            };
            assert_eq!(
                summary.lifecycle_state, expected,
                "case {case:?}: the summary of version {:?} ({}) must carry the life-cycle state \
                 its branch's recommendation decides, got {:?}",
                summary.version, summary.arn, summary.lifecycle_state
            );
        }

        // What a client that sorts the catalog by ARN reads first — and the rows
        // the two reads must agree on without a second read per version.
        served.sort_by(|left, right| left.arn.cmp(&right.arn));
        for summary in served.iter().take(AGREEING_ROWS) {
            let row = &format!("{case}: {}", summary.arn);
            let described = emulator
                .call(
                    "DescribePlatformVersion",
                    &[("PlatformArn", summary.arn.as_str())],
                )
                .await;
            assert_eq!(
                described.status, 200,
                "case {row:?}: expected 200 from DescribePlatformVersion, got {} and body {}",
                described.status, described.body
            );
            // "Absent" and "present but empty" are one answer to a client
            // selecting the recommended version, so a summary carrying no state
            // agrees with a description that reports no element.
            assert_eq!(
                described
                    .value("PlatformDescription/PlatformLifecycleState")
                    .unwrap_or_default(),
                summary.lifecycle_state.as_str(),
                "case {row:?}: the description must report the summary's life-cycle state, got \
                 body {}",
                described.body
            );
            assert_eq!(
                described.value("PlatformDescription/PlatformVersion"),
                Some(summary.version.as_str()),
                "case {row:?}: the two reads must name one version, got body {}",
                described.body
            );
        }
    }
}

#[tokio::test]
async fn a_release_the_recommended_version_superseded_is_listed_without_the_state() {
    let emulator = Emulator::new();

    // The complement of the rule, over every branch of the service's own catalog
    // that holds an earlier release: a listing names that release too, carrying no
    // state because another version of its branch is the recommended one — and it is
    // a platform version the service serves in
    // full, which is what an environment already running it reads and what a minor
    // platform update starts from.
    let listed: Vec<Summary> = served(
        &emulator,
        &Reading {
            case: "unfiltered",
            params: &[],
            page_size: None,
        },
    )
    .await;

    let mut rows = 0usize;
    for stack in eb::state::SOLUTION_STACKS {
        let Some(superseded) = stack.superseded_version() else {
            continue;
        };
        rows += 1;
        let case = &format!("{} v{superseded}", stack.branch_name);
        let arn = eb::state::platform_arn_of(TEST_REGION, stack.branch_name, &superseded);
        let summary = listed
            .iter()
            .find(|summary| summary.arn == arn)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: a listing names every version a branch publishes, so it must \
                     name the release the recommended version superseded"
                )
            });
        assert_eq!(
            summary.lifecycle_state, "",
            "case {case:?}: a branch has a single recommended platform version, so an earlier \
             release carries none, got {:?}",
            summary.lifecycle_state
        );
        let described = emulator
            .call("DescribePlatformVersion", &[("PlatformArn", arn.as_str())])
            .await;
        assert_eq!(
            described.status, 200,
            "case {case:?}: expected 200 from DescribePlatformVersion, got {} and body {}",
            described.status, described.body
        );
        assert_eq!(
            described.value("PlatformDescription/PlatformStatus"),
            Some(READY),
            "case {case:?}: an earlier release stays launchable, got body {}",
            described.body
        );
        assert_eq!(
            described.value("PlatformDescription/PlatformLifecycleState"),
            None,
            "case {case:?}: a branch has a single recommended platform version, so an earlier \
             release carries none, got body {}",
            described.body
        );
    }
    assert!(
        rows > 1,
        "case \"catalog spread\": expected several branches to hold an earlier release, got {rows}"
    );
}
