// SPDX-License-Identifier: CC0-1.0

//! What the AWS-managed platform catalog REPORTS about the platforms it
//! publishes, driven end to end over the service's awsQuery HTTP surface.
//!
//! Three rules, each asserted over a SET of inputs rather than over one recorded
//! case:
//!
//! 1. The catalog publishes every platform Elastic Beanstalk has published under
//!    the `PlatformName` it groups that platform's branches by — including a
//!    platform whose whole branch history has retired, which is published under
//!    its own platform name — so a `PlatformName` filter reports that platform's
//!    branches instead of an empty list.
//! 2. The managed catalog lists every release a branch publishes — a `Ready`
//!    summary for the release it recommends, carrying `PlatformLifecycleState`
//!    `Recommended` (`PlatformDescription$PlatformLifecycleState`: "Each platform
//!    branch has a single recommended platform version, typically the most recent
//!    one"), and one for each release that version superseded, which stays `Ready`,
//!    describable and launchable under its own ARN and carries no state at all,
//!    the documented "supported but isn't the recommended one for its branch"
//!    value; `DescribePlatformVersion` reports the same state for the same ARN.
//! 3. Every `CustomAmiList` entry of a published platform version names its
//!    virtualization type AND the machine image the version runs for that type:
//!    the entry for the virtualization type the version ships an image for
//!    carries an image id of the form EC2 issues one in, the same id on every
//!    read, and no two versions share an image.
//!
//! The expectations are computed from the service's own published catalog
//! (`eb::state::SOLUTION_STACKS`, what `ListAvailableSolutionStacks` reports) and
//! from the rules above; the one hand-written table names its source and covers
//! platforms this issue did not cite.
//!
//! The HTTP harness ([`crate::lifecycle::Emulator`]) and the branch reader
//! ([`crate::platform_branches`]) are the ones the other platform suites use, so
//! this suite adds no second copy of either.

use std::collections::{BTreeMap, BTreeSet};

use service_com_amazonaws_elasticbeanstalk_awselasticbeanstalkservice as eb;

use crate::lifecycle::{Answer, Emulator, TEST_REGION};
use crate::platform_branches::{branches, filter_params, full_catalog, list, Branch, TIERS};

/// `PlatformLifecycleState` of a version that is its branch's recommended one,
/// from `PlatformSummary$PlatformLifecycleState` ("Possible values:
/// `recommended` | empty"), in the capitalized spelling the service reports.
const RECOMMENDED: &str = "Recommended";

/// A second region, so an assertion about a REGIONAL value (a machine image is
/// an EC2 resource of one region) spans more than one.
const OTHER_REGION: &str = "eu-west-1";

/// The `CustomAmi$VirtualizationType` values a published platform version
/// reports an entry for, in the order `DescribePlatformVersion` lists them, and
/// which of them a current platform version ships an image for.
///
/// SOURCE: the two EC2 virtualization types. HVM is the one every current EC2
/// instance generation boots, so it is the one Elastic Beanstalk builds a
/// published platform version's image for; the paravirtual type precedes those
/// generations, so no current version ships an image for it. Spelled out here
/// rather than read from the service, so this suite states the rule itself.
const VIRTUALIZATION_TYPES: &[(&str, bool)] = &[("pv", false), ("hvm", true)];

/// The prefix and the digit count of an image id EC2 has issued, which is the
/// form an `ImageId` naming one takes ("THe ID of the image used to create the
/// custom AMI").
///
/// SOURCE: EC2's own published AMI id form — `ami-` followed by 17 lowercase
/// hexadecimal digits under a leading `0`, the shape of the documented
/// `ami-0123456789abcdef0` examples.
pub(crate) const IMAGE_ID_PREFIX: &str = "ami-";
/// See [`IMAGE_ID_PREFIX`].
pub(crate) const IMAGE_ID_DIGITS: usize = 17;

/// One row of the legacy-platform table below: a branch of Elastic Beanstalk's
/// published platform-branch inventory that belongs to a platform published
/// under its own `PlatformName`.
struct LegacyBranch {
    platform_name: &'static str,
    branch_name: &'static str,
    /// The REPORTED (capitalized) life-cycle state.
    lifecycle_state: &'static str,
    branch_order: i32,
    /// Whether the branch runs worker environments as well as web server ones.
    both_tiers: bool,
}

/// The legacy platforms the catalog publishes under a platform name of their
/// own, with the branches, life-cycle states and ordinals Elastic Beanstalk
/// publishes for them.
///
/// SOURCE: the "Elastic Beanstalk supported platforms" and "Retired platform
/// branches" documents, which is what the real `ListPlatformBranches`
/// enumerates. The rows span the legacy IIS-on-Windows-Server platform (web
/// server tier only, both branches published together so they share one
/// ordinal) AND the legacy Java SE platform this issue did not cite, so the rule
/// is asserted beyond the one platform the divergence named.
const LEGACY_BRANCHES: &[LegacyBranch] = &[
    LegacyBranch {
        platform_name: "Windows",
        branch_name: "Legacy - IIS 7.5 running on 64bit Windows Server",
        lifecycle_state: "Retired",
        branch_order: 9700,
        both_tiers: false,
    },
    LegacyBranch {
        platform_name: "Windows",
        branch_name: "Legacy - IIS 8 running on 64bit Windows Server",
        lifecycle_state: "Retired",
        branch_order: 9700,
        both_tiers: false,
    },
    LegacyBranch {
        platform_name: "Java",
        branch_name: "Java 8 running on 64bit Amazon Linux",
        lifecycle_state: "Retired",
        branch_order: 8900,
        both_tiers: true,
    },
    LegacyBranch {
        platform_name: "Java",
        branch_name: "Java 7 running on 64bit Amazon Linux",
        lifecycle_state: "Retired",
        branch_order: 8800,
        both_tiers: true,
    },
];

/// The branches of `platform`, as the server reports them for a
/// `PlatformName = <platform>` filter.
async fn of_platform(emulator: &Emulator, platform: &str) -> Vec<Branch> {
    let params = filter_params(0, "PlatformName", "=", &[platform.to_string()]);
    let answer = list(emulator, &params).await;
    branches(&answer, platform)
}

#[tokio::test]
async fn every_published_platform_reports_its_branches_under_its_platform_name() {
    let emulator = Emulator::new();
    let catalog = full_catalog(&emulator).await;

    // The platform names the catalog publishes, read off the catalog itself, so
    // the case set grows with it.
    let mut expected: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for branch in &catalog {
        expected
            .entry(branch.platform_name.clone())
            .or_default()
            .push(branch.branch_name.clone());
    }
    assert!(
        expected.len() > 1,
        "case \"catalog\": expected the catalog to publish several platforms, got {:?}",
        expected.keys().collect::<Vec<&String>>()
    );

    for (platform_name, branch_names) in &expected {
        let case = platform_name.as_str();
        let reported: Vec<String> = of_platform(&emulator, platform_name)
            .await
            .into_iter()
            .map(|branch| branch.branch_name)
            .collect();
        assert!(
            !reported.is_empty(),
            "case {case:?}: a platform the catalog publishes reports its branches, got an empty \
             list"
        );
        assert_eq!(
            &reported, branch_names,
            "case {case:?}: expected the branches the catalog publishes for this platform, got \
             {reported:?}"
        );
    }
}

#[tokio::test]
async fn a_legacy_platform_publishes_the_branches_aws_publishes_for_it() {
    let emulator = Emulator::new();

    for row in LEGACY_BRANCHES {
        let case = row.branch_name;
        let reported = of_platform(&emulator, row.platform_name).await;
        let branch = reported
            .iter()
            .find(|branch| branch.branch_name == row.branch_name)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected the platform {:?} to publish this branch, got {:?}",
                    row.platform_name,
                    reported
                        .iter()
                        .map(|branch| branch.branch_name.clone())
                        .collect::<Vec<String>>()
                )
            });
        assert_eq!(
            branch.lifecycle_state, row.lifecycle_state,
            "case {case:?}: unexpected LifecycleState, got {:?}",
            branch.lifecycle_state
        );
        assert_eq!(
            branch.branch_order, row.branch_order,
            "case {case:?}: unexpected BranchOrder, got {}",
            branch.branch_order
        );
        let expected_tiers: Vec<String> = match row.both_tiers {
            true => TIERS.iter().map(|tier| (*tier).to_string()).collect(),
            false => vec![TIERS[0].to_string()],
        };
        assert_eq!(
            branch.supported_tiers, expected_tiers,
            "case {case:?}: unexpected SupportedTierList, got {:?}",
            branch.supported_tiers
        );
    }
}

/// One listed platform version: its branch, its version, its ARN and the
/// `PlatformLifecycleState` elements the summary carries — an EMPTY element
/// included, since "absent" and "present and empty" are different answers here.
struct Listed {
    branch_name: String,
    version: String,
    arn: String,
    status: String,
    lifecycle_states: Vec<String>,
}

fn summaries(answer: &Answer) -> Vec<Listed> {
    answer
        .elements_at("PlatformSummaryList/member")
        .into_iter()
        .map(|member| Listed {
            branch_name: member
                .value("PlatformBranchName")
                .unwrap_or_default()
                .to_string(),
            version: member
                .value("PlatformVersion")
                .unwrap_or_default()
                .to_string(),
            arn: member.value("PlatformArn").unwrap_or_default().to_string(),
            status: member
                .value("PlatformStatus")
                .unwrap_or_default()
                .to_string(),
            lifecycle_states: member
                .values_at_including_empty("PlatformLifecycleState")
                .into_iter()
                .map(str::to_string)
                .collect(),
        })
        .collect()
}

/// `PlatformStatus` of a platform version an environment can be launched on,
/// from `PlatformDescription$PlatformStatus` ("Possible values: `Creating` |
/// `Failed` | `Ready` | `Deleting` | `Deleted`").
const READY: &str = "Ready";

/// One listing the rule below is asserted over: the parameters of a
/// `ListPlatformVersions` request, and whether the request's own filter narrows it
/// to the release each branch recommends.
struct ListingCase {
    case: &'static str,
    params: &'static [(&'static str, &'static str)],
    recommended_only: bool,
}

/// The listings the rule spans: the unfiltered catalog, the AWS-owned subset a
/// client picking a platform reads, and the documented
/// `PlatformLifecycleState = recommended` filter — whose value
/// `PlatformFilter$Values` spells in lower case while a response reports it
/// capitalized, so the filter is driven in the documented spelling. The first two
/// name every release each branch publishes; the third names the recommended one
/// alone, by asking for exactly that state.
const LISTINGS: &[ListingCase] = &[
    ListingCase {
        case: "unfiltered",
        params: &[],
        recommended_only: false,
    },
    ListingCase {
        case: "PlatformOwner = AWSElasticBeanstalk",
        params: &[
            ("Filters.member.1.Type", "PlatformOwner"),
            ("Filters.member.1.Operator", "="),
            ("Filters.member.1.Values.member.1", "AWSElasticBeanstalk"),
        ],
        recommended_only: false,
    },
    ListingCase {
        case: "PlatformLifecycleState = recommended",
        params: &[
            ("Filters.member.1.Type", "PlatformLifecycleState"),
            ("Filters.member.1.Operator", "="),
            ("Filters.member.1.Values.member.1", "recommended"),
        ],
        recommended_only: true,
    },
];

/// The `PlatformLifecycleState` elements the summary of `platform_version` of
/// `stack` must carry: the one `Recommended` element on the branch's newest
/// release, and NO element at all on a release it superseded — "supported but
/// isn't the recommended one for its branch"
/// (`PlatformSummary$PlatformLifecycleState`).
fn expected_lifecycle_states(
    stack: &eb::state::SolutionStack,
    platform_version: &str,
) -> Vec<String> {
    match platform_version == stack.platform_version {
        true => vec![RECOMMENDED.to_string()],
        false => Vec::new(),
    }
}

#[tokio::test]
async fn a_listing_names_every_release_a_branch_publishes() {
    let emulator = Emulator::new();

    for ListingCase {
        case,
        params,
        recommended_only,
    } in LISTINGS
    {
        // What the rule says the listing holds, computed from the service's own
        // catalog: every release each branch publishes — or the release each branch
        // RECOMMENDS alone, where the request's own filter asks for that state.
        let expected: BTreeMap<String, Vec<String>> = eb::state::SOLUTION_STACKS
            .iter()
            .map(|stack| {
                let mut versions = match recommended_only {
                    true => vec![stack.platform_version.to_string()],
                    false => stack.published_versions(),
                };
                versions.sort();
                (stack.branch_name.to_string(), versions)
            })
            .collect();
        assert!(
            expected.len() > 1,
            "case {case:?}: expected the catalog to publish several branches, got {expected:?}"
        );

        let answer = emulator.call("ListPlatformVersions", params).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected 200 from ListPlatformVersions, got {} and body {}",
            answer.status, answer.body
        );
        let listed = summaries(&answer);
        assert!(
            !listed.is_empty(),
            "case {case:?}: expected the published catalog to report platform versions, got body \
             {}",
            answer.body
        );

        let mut reported: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for summary in &listed {
            let row = &format!("{case}: {} v{}", summary.branch_name, summary.version);
            let stack = eb::state::SOLUTION_STACKS
                .iter()
                .find(|stack| stack.branch_name == summary.branch_name)
                .unwrap_or_else(|| {
                    panic!(
                        "case {row:?}: expected the branch to be one the catalog publishes, got \
                         {:?}",
                        summary.branch_name
                    )
                });
            assert_eq!(
                summary.lifecycle_states,
                expected_lifecycle_states(stack, &summary.version),
                "case {row:?}: only the newest release of a branch is its recommended one, \
                 got {:?}",
                summary.lifecycle_states
            );
            assert_eq!(
                summary.status, READY,
                "case {row:?}: every version a listing names is launchable, got {:?}",
                summary.status
            );
            assert!(
                reported
                    .entry(summary.branch_name.clone())
                    .or_default()
                    .iter()
                    .all(|seen| *seen != summary.version),
                "case {row:?}: a version is named by exactly one summary, got a second one"
            );
            reported
                .get_mut(&summary.branch_name)
                .expect("the entry was just inserted")
                .push(summary.version.clone());

            // The same ARN described reports the same state, so a client that
            // read the summary needs no second read to learn it.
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
            assert_eq!(
                described
                    .value("PlatformDescription/PlatformLifecycleState")
                    .map(str::to_string),
                expected_lifecycle_states(stack, &summary.version)
                    .first()
                    .cloned(),
                "case {row:?}: the description must agree with the summary, got body {}",
                described.body
            );
        }

        for versions in reported.values_mut() {
            versions.sort();
        }
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the versions each branch offers, got body {}",
            answer.body
        );
    }
}

#[tokio::test]
async fn a_superseded_release_is_listed_ready_and_launchable_without_the_recommended_state() {
    let emulator = Emulator::new();

    let answer = emulator.call("ListPlatformVersions", &[]).await;
    assert_eq!(
        answer.status, 200,
        "case \"unfiltered\": expected 200 from ListPlatformVersions, got {} and body {}",
        answer.status, answer.body
    );
    let listed: BTreeMap<String, Listed> = summaries(&answer)
        .into_iter()
        .map(|summary| (summary.arn.clone(), summary))
        .collect();

    let mut superseded_releases = 0usize;
    for stack in eb::state::SOLUTION_STACKS {
        let Some(superseded) = stack.superseded_version() else {
            continue;
        };
        superseded_releases += 1;
        let case = &format!("{} v{superseded}", stack.branch_name);
        let arn = eb::state::platform_arn_of(TEST_REGION, stack.branch_name, &superseded);
        // A listing names every release a branch publishes, so the release the
        // recommended one superseded is a row of it — `Ready`, and carrying no
        // life-cycle state.
        let summary = listed.get(&arn).unwrap_or_else(|| {
            panic!(
                "case {case:?}: a listing names every release a branch publishes, so it must name \
                 the release that version superseded"
            )
        });
        assert_eq!(
            summary.status, READY,
            "case {case:?}: a superseded release stays launchable, got {:?}",
            summary.status
        );
        assert_eq!(
            summary.lifecycle_states,
            Vec::<String>::new(),
            "case {case:?}: only a branch's newest release is its recommended one, got {:?}",
            summary.lifecycle_states
        );

        // It is still a platform version the service serves in full: that is
        // what an environment already running it reads, and the state a minor
        // platform update starts from.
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
            "case {case:?}: a superseded release stays launchable, got body {}",
            described.body
        );
        assert_eq!(
            described.value("PlatformDescription/PlatformLifecycleState"),
            None,
            "case {case:?}: only a branch's newest release is its recommended one, got body {}",
            described.body
        );
    }
    assert!(
        superseded_releases > 1,
        "case \"catalog spread\": expected several branches to hold a superseded release, got \
         {superseded_releases}"
    );
}

/// One case of the machine-image table: a published platform version, named by
/// the branch it is a version within and the region it is addressed in.
struct ImageCase {
    branch_name: &'static str,
    /// Whether this is the branch's CURRENT release (`true`) or the release that
    /// one superseded (`false`), both of which the catalog publishes.
    current: bool,
    region: &'static str,
}

/// The platform versions the machine-image rule is asserted over: branches of
/// different platform families and operating systems, a current release and a
/// superseded one of the same branch, and one version addressed in a second
/// region — the dimensions the rule generalises over. The branch names are read
/// from the service's own catalog below, so no row transcribes a version number.
const IMAGE_CASES: &[ImageCase] = &[
    ImageCase {
        branch_name: "Python 3.13 running on 64bit Amazon Linux 2023",
        current: true,
        region: TEST_REGION,
    },
    ImageCase {
        branch_name: "Python 3.13 running on 64bit Amazon Linux 2023",
        current: false,
        region: TEST_REGION,
    },
    ImageCase {
        branch_name: "Python 3.13 running on 64bit Amazon Linux 2023",
        current: true,
        region: OTHER_REGION,
    },
    ImageCase {
        branch_name: "IIS 10.0 running on 64bit Windows Server 2022",
        current: true,
        region: TEST_REGION,
    },
    ImageCase {
        branch_name: "Docker running on 64bit Amazon Linux 2023",
        current: true,
        region: TEST_REGION,
    },
    ImageCase {
        branch_name: "Tomcat 10 with Corretto 21 running on 64bit Amazon Linux 2023",
        current: true,
        region: TEST_REGION,
    },
];

/// Whether `value` is an image id of the form EC2 issues one in (see
/// [`IMAGE_ID_PREFIX`]): the prefix, then 17 lowercase hexadecimal digits under
/// a leading `0`, not all of them `0`.
pub(crate) fn is_issued_image_id(value: &str) -> bool {
    let Some(suffix) = value.strip_prefix(IMAGE_ID_PREFIX) else {
        return false;
    };
    suffix.len() == IMAGE_ID_DIGITS
        && suffix.starts_with('0')
        && suffix
            .chars()
            .all(|digit| digit.is_ascii_hexdigit() && !digit.is_ascii_uppercase())
        && suffix.chars().any(|digit| digit != '0')
}

/// The `(VirtualizationType, ImageId)` pairs of one `DescribePlatformVersion`
/// answer, keeping an `ImageId` element that carries no value.
fn custom_amis(answer: &Answer) -> Vec<(String, Vec<String>)> {
    answer
        .elements_at("PlatformDescription/CustomAmiList/member")
        .into_iter()
        .map(|member| {
            (
                member.value("VirtualizationType").unwrap_or_default().to_string(),
                member
                    .values_at_including_empty("ImageId")
                    .into_iter()
                    .map(str::to_string)
                    .collect(),
            )
        })
        .collect()
}

#[tokio::test]
async fn each_custom_ami_names_the_image_its_version_runs_for_that_virtualization_type() {
    let emulator = Emulator::new();
    // Every image id this suite read, so the ids of different versions can be
    // held apart: `case` -> the id of its HVM entry.
    let mut images: BTreeMap<String, String> = BTreeMap::new();

    for row in IMAGE_CASES {
        let stack = eb::state::SOLUTION_STACKS
            .iter()
            .find(|stack| stack.branch_name == row.branch_name)
            .unwrap_or_else(|| panic!("the catalog publishes the branch {:?}", row.branch_name));
        let published = stack.published_versions();
        let platform_version = match row.current {
            true => published
                .first()
                .expect("a published branch publishes its current release")
                .clone(),
            false => published
                .get(1)
                .expect("the catalog publishes the release the current one superseded")
                .clone(),
        };
        let case = format!("{} v{platform_version} in {}", row.branch_name, row.region);
        let arn = eb::state::platform_arn_of(row.region, row.branch_name, &platform_version);

        let answer = emulator
            .call_in_region(
                row.region,
                "DescribePlatformVersion",
                &[("PlatformArn", arn.as_str())],
            )
            .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected 200 from DescribePlatformVersion, got {} and body {}",
            answer.status, answer.body
        );

        let amis = custom_amis(&answer);
        assert_eq!(
            amis.iter()
                .map(|(virtualization_type, _)| virtualization_type.as_str())
                .collect::<Vec<&str>>(),
            VIRTUALIZATION_TYPES
                .iter()
                .map(|(virtualization_type, _)| *virtualization_type)
                .collect::<Vec<&str>>(),
            "case {case:?}: expected one entry per virtualization type, got body {}",
            answer.body
        );
        for ((virtualization_type, ships_an_image), (reported_type, image_ids)) in
            VIRTUALIZATION_TYPES.iter().zip(&amis)
        {
            let case = &format!("{case} ({reported_type})");
            assert_eq!(
                image_ids.len(),
                1,
                "case {case:?}: every entry reports exactly one ImageId element, got \
                 {image_ids:?}"
            );
            let image_id = image_ids[0].as_str();
            match ships_an_image {
                true => {
                    assert!(
                        is_issued_image_id(image_id),
                        "case {case:?}: the {virtualization_type:?} entry must name the image \
                         the version runs, as an id of the form EC2 issues, got {image_id:?}"
                    );
                    images.insert(case.clone(), image_id.to_string());
                }
                // A virtualization type the version ships no image for names
                // none, rather than an id this service would have invented.
                false => assert_eq!(
                    image_id, "",
                    "case {case:?}: the {virtualization_type:?} entry names no image, got \
                     {image_id:?}"
                ),
            }
        }

        // Reading the record again reports the same image: the image a version
        // runs is a fact of that version, not of the call.
        let again = emulator
            .call_in_region(
                row.region,
                "DescribePlatformVersion",
                &[("PlatformArn", arn.as_str())],
            )
            .await;
        assert_eq!(
            custom_amis(&again),
            amis,
            "case {case:?}: expected the same CustomAmiList on a second read, got body {}",
            again.body
        );
    }

    // No two of the versions above run one image: an image belongs to one
    // platform version in one region.
    let distinct: BTreeSet<&String> = images.values().collect();
    assert_eq!(
        distinct.len(),
        images.len(),
        "case \"distinct images\": expected one image per version and region, got {images:?}"
    );
}
