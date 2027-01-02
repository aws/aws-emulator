// SPDX-License-Identifier: CC0-1.0

//! A `ComposeEnvironments` call CREATES the environments its manifests name, and
//! TAKES every one of those names.
//!
//! The rule under test: the composition launches one environment per version
//! label it TARGETS, so the name that label's manifest declares is HELD after the
//! call. A `CreateEnvironment` asking
//! for one of them is refused for a name another environment already holds
//! (`Environment <name> already exists.`), which is what says the composition
//! took it: "this name must be unique within a region in your account. If the
//! specified name already exists in the region, Elastic Beanstalk returns an
//! InvalidParameterValue error" (`CreateEnvironmentMessage$EnvironmentName`).
//!
//! The rows span the components of one application, each naming the environment
//! it describes in full. A name a manifest declares through the group
//! placeholder is completed by the request's `GroupName` — the
//! `composed_group_names` suite's rule — so no row here names one.
//!
//! The manifest writer, the version upload and the composition call are the ones
//! the `composed_environments` suite owns; the harness (the router, the form
//! encoder, the XML reader and the polls) is `lifecycle`'s.

use crate::composed_environments::{
    compose, composed_environment_names, given_application, given_version, manifest, APPLICATION,
};
use crate::harness::{Answer, Emulator, SOLUTION_STACK};

/// One manifest of the application: the version label whose source bundle
/// carries it, the `EnvironmentName` it declares, and the name that declaration
/// asks for — written out rather than recomputed.
struct Manifest {
    case: &'static str,
    version_label: &'static str,
    manifest_name: &'static str,
    requested_name: &'static str,
}

fn manifests() -> Vec<Manifest> {
    vec![
        Manifest {
            case: "the web-server component",
            version_label: "cgc-v-front",
            manifest_name: "cgc-front",
            requested_name: "cgc-front",
        },
        Manifest {
            case: "the worker component",
            version_label: "cgc-v-worker",
            manifest_name: "cgc-worker",
            requested_name: "cgc-worker",
        },
    ]
}

/// The environments `DescribeEnvironments` reports under `name`, deleted ones
/// included — so a name nothing answers to is reported as nothing rather than as
/// something merely filtered out.
async fn described_by_name(emulator: &Emulator, case: &str, name: &str) -> Answer {
    let described = emulator
        .call(
            "DescribeEnvironments",
            &[
                ("EnvironmentNames.member.1", name),
                ("IncludeDeleted", "true"),
            ],
        )
        .await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: expected 200 from DescribeEnvironments, got {} and body {}",
        described.status, described.body
    );
    described
}

/// RULE: the call creates the environments of the group, and every name its
/// manifests asked for is HELD afterwards.
#[tokio::test]
async fn a_composition_creates_the_group_and_takes_its_names() {
    let emulator = Emulator::with_object_storage();
    given_application(&emulator, "setup").await;
    let stack = SOLUTION_STACK.as_str().to_string();
    let manifests = manifests();
    for row in &manifests {
        given_version(
            &emulator,
            row.case,
            row.version_label,
            &[(
                "env.yaml",
                &manifest(row.manifest_name, Some(&stack), None, &[], &[]),
            )],
        )
        .await;
    }

    let labels: Vec<&str> = manifests.iter().map(|row| row.version_label).collect();
    let composed = compose(&emulator, None, &labels).await;
    assert_eq!(
        composed.status, 200,
        "case \"the composition\": expected HTTP 200 from ComposeEnvironments, got {} and body {}",
        composed.status, composed.body
    );
    let expected: Vec<String> = manifests
        .iter()
        .map(|row| row.requested_name.to_string())
        .collect();
    assert_eq!(
        composed_environment_names(&composed),
        expected,
        "case \"the composition\": expected the composed environments to be reported, got {:?} and \
         body {}",
        composed_environment_names(&composed),
        composed.body
    );

    for row in &manifests {
        let case = row.case;
        // The name the manifest asked for answers to the environment the
        // composition launched …
        let described = described_by_name(&emulator, case, row.requested_name).await;
        assert_eq!(
            composed_environment_names(&described),
            vec![row.requested_name.to_string()],
            "case {case:?}: expected an environment under {:?}, got {:?} and body {}",
            row.requested_name,
            composed_environment_names(&described),
            described.body
        );
        // … and the name is TAKEN, which a launch asking for it is the proof of:
        // a name an environment already holds is refused with `Environment
        // <name> already exists.`
        let launched = emulator
            .call(
                "CreateEnvironment",
                &[
                    ("ApplicationName", APPLICATION),
                    ("EnvironmentName", row.requested_name),
                    ("SolutionStackName", stack.as_str()),
                ],
            )
            .await;
        assert_eq!(
            launched.status, 400,
            "case {case:?}: the name {:?} the composition took must no longer be free, got {} \
             and body {}",
            row.requested_name,
            launched.status,
            launched.body
        );
        assert_eq!(
            launched.error_message(),
            format!("Environment {} already exists.", row.requested_name),
            "case {case:?}: unexpected refusal for {:?}, got {:?}",
            row.requested_name,
            launched.error_message()
        );
    }
}
