// SPDX-License-Identifier: CC0-1.0

//! DISCOVERING A PUBLISHED AMI BY THE NAME PATTERN ITS FAMILY IS DOCUMENTED UNDER, driven over
//! the wire the service speaks (`ec2Query`, an `application/x-www-form-urlencoded` POST
//! answered with XML; README.md / OPERATIONS.md "Wire protocol").
//!
//! The rule under test: A PUBLISHED FAMILY'S NAME CARRIES THE RELEASE VERSION AMAZON PUBLISHES
//! IT UNDER, AND A `DescribeImages` THAT DOES NOT ASK FOR DEPRECATED IMAGES REPORTS THE BUILDS
//! THE FAMILY OFFERS AND NONE IT HAS SUPERSEDED. Amazon publishes every AMI with the date it is
//! to be deprecated on ("the date and time to deprecate the AMI", `Image$DeprecationTime`): a
//! build the family offers carries one that is still AHEAD, so it is reported, and a build the
//! family has superseded carries one that has PASSED, so it is left out until the request asks
//! for deprecated images ("specifies whether to include deprecated AMIs. Default: No deprecated
//! AMIs are included in the response", `DescribeImagesRequest$IncludeDeprecated`). That is what
//! a client's own discovery depends on twice over: the name pattern it writes has to match the
//! build the family offers, and the set it gets back has to be the offered builds rather than
//! every build ever published.
//!
//! The rows span what the rule generalises over: the family (Amazon Linux 2, Amazon Linux 2023),
//! the variant within it (unqualified, kernel-pinned, minimal), the architecture, the
//! root-device form, whether the family publishes superseded builds at all, and the WILDCARD
//! FORM the pattern is written with — Amazon's own Amazon Linux 2 example pins the eight digits
//! of the build date and the build number with `?`, which no name of another build number
//! matches, while the Amazon Linux 2023 patterns use `*`. The expected names are read off the
//! catalog the service publishes rather than written out here: a published family is
//! republished on a schedule, so its build dates move, while the FORM of its name and the
//! offered/superseded split do not. That expectation is computed through the crate's own
//! filter matcher, so what this suite weighs is the offered/superseded split, the dates on
//! either side of now, the publication order and the parameter each pattern resolves to —
//! the wildcard semantics themselves are the subject of
//! [`super::vpc_classic_link`]'s filter-matching test.

use std::time::SystemTime;

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::as_timestamp;
use super::published_amazon_linux_catalog::{described, resolve_by_name, Image, OwnerForm};
use super::wire::{param, Param};

/// One family variant to discover, as a client writes it.
struct Variant {
    case: &'static str,
    /// The name pattern the family's published name form gives a client resolving it.
    ///
    /// SOURCE: the name forms Amazon documents for the published Amazon Linux families
    /// (`amzn2-ami[-minimal][-kernel-<kernel>]-hvm-<version>-<architecture>-{ebs,gp2}` and
    /// `al2023-ami[-minimal]-<version>-kernel-<kernel>-<architecture>`), the Amazon Linux 2 rows
    /// written with the `2.0.????????.0` version the Amazon EC2 User Guide's own "find a Linux
    /// AMI" example matches that family with.
    pattern: &'static str,
    /// Whether the catalog publishes superseded builds this pattern matches, so the rows cover
    /// both answers rather than one.
    supersedes: bool,
}

/// The variants: both Amazon Linux 2 architectures of the unqualified name, its kernel-pinned
/// and minimal variants, the `ebs` root-device form beside the `gp2` one, and the Amazon Linux
/// 2023 standard and minimal variants in both architectures — the Amazon Linux 2 x86_64 gp2
/// variant being the one the catalog publishes superseded builds of, and every other row the
/// contrast that the rule is about supersession rather than about one pattern.
const VARIANTS: &[Variant] = &[
    Variant {
        case: "Amazon Linux 2, the documented version pattern, x86_64 gp2",
        pattern: "amzn2-ami-hvm-2.0.????????.0-x86_64-gp2",
        supersedes: true,
    },
    Variant {
        case: "Amazon Linux 2, the documented version pattern, arm64 gp2",
        pattern: "amzn2-ami-hvm-2.0.????????.0-arm64-gp2",
        supersedes: false,
    },
    Variant {
        case: "Amazon Linux 2, the kernel-pinned variant",
        pattern: "amzn2-ami-kernel-5.10-hvm-2.0.????????.0-x86_64-gp2",
        supersedes: false,
    },
    Variant {
        case: "Amazon Linux 2, the minimal variant on the ebs root-device form",
        pattern: "amzn2-ami-minimal-hvm-2.0.????????.0-x86_64-ebs",
        supersedes: false,
    },
    Variant {
        case: "Amazon Linux 2023, x86_64",
        pattern: "al2023-ami-2023.*-x86_64",
        supersedes: false,
    },
    Variant {
        case: "Amazon Linux 2023, the minimal variant, x86_64",
        pattern: "al2023-ami-minimal-2023.*-x86_64",
        supersedes: false,
    },
    Variant {
        case: "Amazon Linux 2023, arm64",
        pattern: "al2023-ami-2023.*-arm64",
        supersedes: false,
    },
];

/// The names of the catalog builds `pattern` matches, split into the ones the family OFFERS and
/// the ones it has SUPERSEDED.
///
/// Read off the published catalog through the crate's own reading of both questions — the EC2
/// filter matcher (`filter_value_matches`) and whether a build's deprecation time has passed
/// (`image_spec_is_deprecated`) — so the expectation is the catalog's own content rather than a
/// second copy of it that could drift from what a fresh account holds.
fn matching_names(pattern: &str) -> (Vec<String>, Vec<String>) {
    let now = SystemTime::now();
    let mut offered = Vec::new();
    let mut superseded = Vec::new();
    for spec in ec2::state::published_image_specs() {
        if !ec2::state::filter_value_matches(pattern, &spec.name) {
            continue;
        }
        if ec2::state::image_spec_is_deprecated(&spec, now) {
            superseded.push(spec.name);
        } else {
            offered.push(spec.name);
        }
    }
    offered.sort();
    superseded.sort();
    (offered, superseded)
}

/// The names `reported` carries, sorted, for comparing one set of rows with another.
fn names(reported: &[Image]) -> Vec<String> {
    let mut names: Vec<String> = reported.iter().map(|image| image.name.clone()).collect();
    names.sort();
    names
}

/// The images a client resolving `pattern` under the `amazon` owner is reported, with the
/// deprecated builds included when `include`.
async fn discovered(
    router: &MultiServiceRouter,
    case: &str,
    pattern: &str,
    include: bool,
) -> Vec<Image> {
    let mut params: Vec<Param> = resolve_by_name(OwnerForm::OwnersMember, Some(pattern));
    if include {
        params.push(param("IncludeDeprecated", "true"));
    }
    described(case, router, &params).await
}

/// `timestamp` as the seconds between it and now — positive for an instant still ahead.
fn seconds_ahead(case: &str, timestamp: &str) -> f64 {
    let at = as_timestamp(timestamp)
        .unwrap_or_else(|| panic!("case {case:?}: {timestamp:?} must be an ISO 8601 instant"));
    let now = SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64();
    at - now
}

/// A default read of a family's own documented name pattern reports exactly the builds the
/// family offers, each carrying a deprecation date that is still ahead.
#[tokio::test]
async fn a_documented_name_pattern_reports_the_builds_its_family_offers() {
    let (router, _engine) = super::ec2_query::emulator();

    for variant in VARIANTS {
        let case = variant.case;
        let (offered, superseded) = matching_names(variant.pattern);
        assert!(
            !offered.is_empty(),
            "case {case:?}: the catalog must publish a build of that variant for the pattern \
             {:?} a client writes to resolve it",
            variant.pattern
        );
        assert_eq!(
            !superseded.is_empty(),
            variant.supersedes,
            "case {case:?}: expected superseded builds: {}, got {superseded:?}",
            variant.supersedes
        );

        let reported = discovered(&router, case, variant.pattern, false).await;
        assert_eq!(
            names(&reported),
            offered,
            "case {case:?}: a read that does not ask for deprecated images must report the \
             builds the family offers, got {reported:?}"
        );
        for image in &reported {
            // Amazon publishes every AMI with the date it is to be deprecated on, and a build
            // a default read reports is one whose date has not been reached.
            let at = image.deprecation_time.clone().unwrap_or_else(|| {
                panic!("case {case:?}: a published build reports when it is deprecated: {image:?}")
            });
            let ahead = seconds_ahead(case, &at);
            assert!(
                ahead > 0.0,
                "case {case:?}: expected a deprecation time still ahead for {:?}, got {at:?} \
                 ({ahead} seconds from now)",
                image.name
            );
        }
    }
}

/// The same read with `IncludeDeprecated` adds exactly the builds the family has superseded,
/// each carrying a deprecation date that has passed — so a build is left out of the default
/// answer because of that date and nothing else.
#[tokio::test]
async fn asking_for_deprecated_images_adds_exactly_the_superseded_builds() {
    let (router, _engine) = super::ec2_query::emulator();

    for variant in VARIANTS {
        let case = variant.case;
        let (offered, superseded) = matching_names(variant.pattern);
        let mut every = offered.clone();
        every.extend(superseded.iter().cloned());
        every.sort();

        let reported = discovered(&router, case, variant.pattern, true).await;
        assert_eq!(
            names(&reported),
            every,
            "case {case:?}: IncludeDeprecated must add the superseded builds beside the \
             offered ones, got {reported:?}"
        );
        for name in &superseded {
            let image = reported
                .iter()
                .find(|image| &image.name == name)
                .unwrap_or_else(|| panic!("case {case:?}: {name:?} must be reported"));
            let at = image.deprecation_time.clone().unwrap_or_else(|| {
                panic!("case {case:?}: a superseded build reports when it was deprecated: \
                        {image:?}")
            });
            let ahead = seconds_ahead(case, &at);
            assert!(
                ahead < 0.0,
                "case {case:?}: expected a deprecation time that has passed for {name:?}, got \
                 {at:?} ({ahead} seconds from now)"
            );
            // A build cannot have been deprecated before it was published.
            let built = seconds_ahead(case, &image.creation_date);
            assert!(
                built < ahead,
                "case {case:?}: {name:?} reports being published at {:?} and deprecated at \
                 {at:?}",
                image.creation_date
            );
            // And a superseded build was published BEFORE every build that superseded it: a
            // family is republished on a schedule, so the builds it offers are its newest
            // ones. Without this, "the newest `CreationDate` matching the pattern" — the
            // documented way to resolve an AMI — could pick a build the family no longer
            // offers out of a read that asked for deprecated images.
            for current in reported.iter().filter(|other| offered.contains(&other.name)) {
                assert!(
                    image.creation_date < current.creation_date,
                    "case {case:?}: the superseded build {name:?} ({:?}) must pre-date the \
                     offered build {:?} ({:?})",
                    image.creation_date,
                    current.name,
                    current.creation_date
                );
            }
        }
    }
}

/// The build a client picks out of a read of a family's own documented pattern — the newest
/// `CreationDate` of the matches — is the build that variant's public Systems Manager parameter
/// resolves to, whether or not the read asked for deprecated images: discovery by name pattern
/// and discovery by parameter name answer with the same AMI, and a build the family has
/// superseded never displaces the one it offers.
#[tokio::test]
async fn the_newest_build_the_documented_pattern_reports_is_the_one_the_parameter_resolves_to() {
    let (router, engine) = super::ec2_query::emulator();
    let published = engine
        .state::<ec2::state::ComAmazonawsEc2Amazonec2State>()
        .lock()
        .public_ssm_parameter_image_ids(engine::emulator_account_id());

    // Rows: one per published alias, across the family the catalog publishes superseded builds
    // of and the family it publishes none of, in both architectures and both root-device forms
    // — the pattern a client writes, and the parameter Amazon publishes that variant's current
    // build under. A pattern spanning several release lines is not a row: each of those lines
    // publishes a parameter of its own, so "the newest match" is not what any one of them
    // resolves to.
    //
    // SOURCE: the `/aws/service/ami-amazon-linux-latest/` names the Amazon EC2 User Guide lists
    // under "use a Systems Manager parameter instead of an AMI ID".
    let rows: &[(&str, &str)] = &[
        (
            "amzn2-ami-hvm-2.0.????????.0-x86_64-gp2",
            "/aws/service/ami-amazon-linux-latest/amzn2-ami-hvm-x86_64-gp2",
        ),
        (
            "amzn2-ami-hvm-2.0.????????.0-arm64-gp2",
            "/aws/service/ami-amazon-linux-latest/amzn2-ami-hvm-arm64-gp2",
        ),
        (
            "amzn2-ami-kernel-5.10-hvm-2.0.????????.0-x86_64-gp2",
            "/aws/service/ami-amazon-linux-latest/amzn2-ami-kernel-5.10-hvm-x86_64-gp2",
        ),
        (
            "amzn2-ami-minimal-hvm-2.0.????????.0-x86_64-ebs",
            "/aws/service/ami-amazon-linux-latest/amzn2-ami-minimal-hvm-x86_64-ebs",
        ),
        (
            "al2023-ami-2023.*-kernel-6.18-x86_64",
            "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-6.18-x86_64",
        ),
        (
            "al2023-ami-minimal-2023.*-kernel-6.18-arm64",
            "/aws/service/ami-amazon-linux-latest/al2023-ami-minimal-kernel-6.18-arm64",
        ),
    ];

    for (pattern, parameter) in rows {
        // Both answers to `IncludeDeprecated`: a read that asks for deprecated images sees the
        // superseded builds too, and the build the parameter names must still be the newest of
        // them all.
        for include in [false, true] {
            let case = format!("{pattern} resolved through {parameter} (IncludeDeprecated={include})");
            let reported = discovered(&router, &case, pattern, include).await;
            let newest = reported
                .iter()
                .max_by(|left, right| left.creation_date.cmp(&right.creation_date))
                .unwrap_or_else(|| panic!("case {case:?}: a non-empty set has a newest build"));
            let resolved = published
                .get(*parameter)
                .unwrap_or_else(|| panic!("case {case:?}: that parameter must resolve to an AMI"));
            assert_eq!(
                resolved, &newest.image_id,
                "case {case:?}: the parameter must resolve to the newest build the pattern \
                 reports ({:?}), got {resolved:?}",
                newest.name
            );
        }
    }
}
