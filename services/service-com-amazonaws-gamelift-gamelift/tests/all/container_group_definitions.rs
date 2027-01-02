// SPDX-License-Identifier: CC0-1.0

//! The container group definition contract, over the wire:
//! `CreateContainerGroupDefinition` persists the container group the request describes —
//! settling the values the service itself decides (the version, the ARN, the status, each
//! container's resolved image digest, and the game server container's vCPU reservation when
//! the group's total limit decides it) — and `DescribeContainerGroupDefinition` serves that
//! one stored version back, selected by name, by ARN, and by either of those with an explicit
//! version number.
//!
//! The harness (`GameLift`, `gamelift_arn`, `settle_due_transitions`) is the one
//! `hosting_loop` already drives the production dispatch path with.

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::hosting_loop::{
    error_code, error_message, gamelift_arn, settle_due_transitions, GameLift,
};

/// A container image in an Amazon ECR repository, in the "[i]mage ID and tag" form
/// `GameServerContainerDefinitionInput$ImageUri` documents.
const GAME_SERVER_IMAGE: &str = "123456789012.dkr.ecr.us-west-2.amazonaws.com/game-server:1-0-0";

/// A second image, for the support containers — a different image, so a digest taken from one
/// is not the other's.
const SUPPORT_IMAGE: &str = "123456789012.dkr.ecr.us-west-2.amazonaws.com/log-router:2-1";

/// A server SDK version in the form `GameServerContainerDefinitionInput$ServerSdkVersion`
/// declares (`^\d+\.\d+\.\d+$`), of the generation its doc names: "[o]nly game servers using
/// 5.2.0 or higher are compatible with container fleets".
const SERVER_SDK_VERSION: &str = "5.2.0";

/// The modelled bounds of `CreateContainerGroupDefinitionInput$TotalMemoryLimitMebibytes`
/// (`ContainerTotalMemoryLimit`, range 4..1024000).
const MEMORY_BOUNDS: (i64, i64) = (4, 1_024_000);

/// The modelled bounds of `CreateContainerGroupDefinitionInput$TotalVcpuLimit`
/// (`ContainerTotalVcpuLimit`, range 0.125..10).
const VCPU_BOUNDS: (f64, f64) = (0.125, 10.0);

/// The port configuration a container that accepts inbound connections declares: one range,
/// in a protocol the modelled `IpProtocol` names (`smithy_query shape=IpProtocol`: TCP | UDP).
fn port_configuration() -> Value {
    json!({"ContainerPortRanges": [{"FromPort": 1024, "ToPort": 1124, "Protocol": "TCP"}]})
}

/// A game server container definition: the members
/// `GameServerContainerDefinitionInput` marks required, plus whatever `extra` adds.
fn game_server_container(name: &str, extra: Value) -> Value {
    let mut container = json!({
        "ContainerName": name,
        "ImageUri": GAME_SERVER_IMAGE,
        "ServerSdkVersion": SERVER_SDK_VERSION,
        "PortConfiguration": port_configuration(),
    });
    merge(&mut container, extra);
    container
}

/// A support container definition: the members `SupportContainerDefinitionInput` marks
/// required, plus whatever `extra` adds.
fn support_container(name: &str, extra: Value) -> Value {
    let mut container = json!({"ContainerName": name, "ImageUri": SUPPORT_IMAGE});
    merge(&mut container, extra);
    container
}

/// Copy every member of `extra` onto `target`.
fn merge(target: &mut Value, extra: Value) {
    let Value::Object(members) = extra else {
        return;
    };
    for (member, value) in members {
        target[member] = value;
    }
}

/// The digest this service must report for the image at `image_uri`:
/// `ResolvedImageDigest` is "a unique and immutable identifier for the container image[, a]
/// SHA 256 hash of the container image manifest", rendered as the modelled `Sha256` pattern
/// `^sha256:[a-fA-F0-9]{64}$`. Computed here from the image reference with the hash crate
/// itself, so the suite states the value rather than reading the handler's own.
fn expected_image_digest(image_uri: &str) -> String {
    let digest = Sha256::digest(image_uri.as_bytes());
    let rendered: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("sha256:{rendered}")
}

/// A request body for a game server container group definition under `name`, with one game
/// server container whose own vCPU reservation the group relies on.
fn game_server_request(name: &str) -> Value {
    json!({
        "Name": name,
        "OperatingSystem": "AMAZON_LINUX_2023",
        "TotalMemoryLimitMebibytes": 1024,
        "GameServerContainerDefinition": game_server_container("game-server", json!({"Vcpu": 1.0})),
    })
}

/// The `ContainerGroupDefinition` a response carries.
fn definition_of(response: &Value) -> Value {
    response["ContainerGroupDefinition"].clone()
}

/// The same definition with its `Status` left out: the status is the one member the CLOCK
/// carries forward ([`container_group_definition_images_are_copied_before_it_is_ready`] is
/// where that progression is asserted), so a comparison of two reads of one version is made
/// on everything else.
fn without_status(definition: &Value) -> Value {
    let mut without = definition.clone();
    if let Value::Object(members) = &mut without {
        members.remove("Status");
    }
    without
}

/// `CreateContainerGroupDefinition` stores the container group the request describes and
/// reports the stored version; `DescribeContainerGroupDefinition` serves the same version
/// back, member for member, selected by every form the operation documents.
///
/// The rows differ along what the rule generalises over: the container group type, how many
/// support containers the group defines (none, one, and each type's documented maximum),
/// where the group's vCPU reservation comes from, each modelled bound of the memory and vCPU
/// limits, and which optional container members the request sets.
#[tokio::test]
async fn a_created_container_group_definition_is_reported_as_stored_by_create_and_by_describe() {
    struct Case {
        label: &'static str,
        name: &'static str,
        /// The request, already carrying its `Name`.
        request: Value,
        /// The members the stored version must report beyond its ARN, version number,
        /// creation time and status.
        expected: Value,
    }

    let game_server_digest = expected_image_digest(GAME_SERVER_IMAGE);
    let support_digest = expected_image_digest(SUPPORT_IMAGE);

    let cases = [
        Case {
            label: "a game server group that names no type, with no support containers",
            name: "game-server-only",
            request: game_server_request("game-server-only"),
            expected: json!({
                // "Default value: GAME_SERVER".
                "ContainerGroupType": "GAME_SERVER",
                "OperatingSystem": "AMAZON_LINUX_2023",
                "TotalMemoryLimitMebibytes": 1024,
                "GameServerContainerDefinition": {
                    "ContainerName": "game-server",
                    "ImageUri": GAME_SERVER_IMAGE,
                    "ServerSdkVersion": SERVER_SDK_VERSION,
                    "PortConfiguration": port_configuration(),
                    "ResolvedImageDigest": &game_server_digest,
                    "Vcpu": 1.0,
                },
            }),
        },
        Case {
            label: "a game server group whose total vCPU limit decides the game server \
                    container's reservation, with support containers and every optional \
                    container member",
            name: "game-server-with-support",
            request: json!({
                "Name": "game-server-with-support",
                "ContainerGroupType": "GAME_SERVER",
                "OperatingSystem": "AMAZON_LINUX_2023",
                "TotalMemoryLimitMebibytes": 4096,
                "TotalVcpuLimit": 4.0,
                "VersionDescription": "the first cut",
                "GameServerContainerDefinition": game_server_container(
                    "game-server",
                    json!({
                        "DependsOn": [{"ContainerName": "log-router", "Condition": "START"}],
                        "MountPoints": [{
                            "InstancePath": "/local/logs",
                            "ContainerPath": "/logs",
                            "AccessLevel": "READ_AND_WRITE",
                        }],
                        "EnvironmentOverride": [{"Name": "TIER", "Value": "beta"}],
                        "LinuxCapabilities": {"Include": ["NET_BIND_SERVICE"]},
                    }),
                ),
                "SupportContainerDefinitions": [
                    support_container(
                        "log-router",
                        json!({
                            "Essential": true,
                            "Vcpu": 1.0,
                            "MemoryHardLimitMebibytes": 512,
                            "PortConfiguration": port_configuration(),
                            "HealthCheck": {
                                "Command": ["CMD-SHELL", "exit 0"],
                                "Interval": 60,
                                "Retries": 5,
                                "StartPeriod": 100,
                                "Timeout": 30,
                            },
                        }),
                    ),
                    support_container("metrics", json!({"Vcpu": 0.5})),
                ],
                "Tags": [{"Key": "fleet", "Value": "beta"}],
            }),
            expected: json!({
                "ContainerGroupType": "GAME_SERVER",
                "TotalMemoryLimitMebibytes": 4096,
                "TotalVcpuLimit": 4.0,
                "VersionDescription": "the first cut",
                "GameServerContainerDefinition": {
                    "ContainerName": "game-server",
                    "ImageUri": GAME_SERVER_IMAGE,
                    "ServerSdkVersion": SERVER_SDK_VERSION,
                    "PortConfiguration": port_configuration(),
                    "ResolvedImageDigest": &game_server_digest,
                    "DependsOn": [{"ContainerName": "log-router", "Condition": "START"}],
                    "MountPoints": [{
                        "InstancePath": "/local/logs",
                        "ContainerPath": "/logs",
                        "AccessLevel": "READ_AND_WRITE",
                    }],
                    "EnvironmentOverride": [{"Name": "TIER", "Value": "beta"}],
                    "LinuxCapabilities": {"Include": ["NET_BIND_SERVICE"]},
                    // "Amazon GameLift Servers calculates the game server container's vCPU as
                    // the total vCPU limit minus the sum of the vCPU units reserved for the
                    // group's support containers": 4.0 - (1.0 + 0.5).
                    "Vcpu": 2.5,
                },
                "SupportContainerDefinitions": [
                    {
                        "ContainerName": "log-router",
                        "ImageUri": SUPPORT_IMAGE,
                        "ResolvedImageDigest": &support_digest,
                        "Essential": true,
                        "Vcpu": 1.0,
                        "MemoryHardLimitMebibytes": 512,
                        "PortConfiguration": port_configuration(),
                        "HealthCheck": {
                            "Command": ["CMD-SHELL", "exit 0"],
                            "Interval": 60,
                            "Retries": 5,
                            "StartPeriod": 100,
                            "Timeout": 30,
                        },
                    },
                    {
                        "ContainerName": "metrics",
                        "ImageUri": SUPPORT_IMAGE,
                        "ResolvedImageDigest": &support_digest,
                        "Vcpu": 0.5,
                    },
                ],
            }),
        },
        Case {
            label: "a per-instance group at the lower memory and vCPU bounds",
            name: "per-instance-minimal",
            request: json!({
                "Name": "per-instance-minimal",
                "ContainerGroupType": "PER_INSTANCE",
                "OperatingSystem": "AMAZON_LINUX_2023",
                "TotalMemoryLimitMebibytes": MEMORY_BOUNDS.0,
                "TotalVcpuLimit": VCPU_BOUNDS.0,
                "SupportContainerDefinitions": [
                    support_container("housekeeping", json!({"Essential": true})),
                ],
            }),
            expected: json!({
                "ContainerGroupType": "PER_INSTANCE",
                "TotalMemoryLimitMebibytes": MEMORY_BOUNDS.0,
                "TotalVcpuLimit": VCPU_BOUNDS.0,
                "SupportContainerDefinitions": [{
                    "ContainerName": "housekeeping",
                    "ImageUri": SUPPORT_IMAGE,
                    "ResolvedImageDigest": &support_digest,
                    "Essential": true,
                }],
            }),
        },
        Case {
            label: "a per-instance group at the upper bounds with the ten support containers \
                    it may define",
            name: "per-instance-full",
            request: json!({
                "Name": "per-instance-full",
                "ContainerGroupType": "PER_INSTANCE",
                "OperatingSystem": "AMAZON_LINUX_2023",
                "TotalMemoryLimitMebibytes": MEMORY_BOUNDS.1,
                "TotalVcpuLimit": VCPU_BOUNDS.1,
                "SupportContainerDefinitions": (0..10)
                    .map(|index| support_container(
                        &format!("support-{index}"),
                        json!({"Essential": index == 0}),
                    ))
                    .collect::<Vec<Value>>(),
            }),
            expected: json!({
                "ContainerGroupType": "PER_INSTANCE",
                "TotalMemoryLimitMebibytes": MEMORY_BOUNDS.1,
                "TotalVcpuLimit": VCPU_BOUNDS.1,
            }),
        },
        Case {
            label: "a game server group with the eight support containers it may define",
            name: "game-server-full",
            request: json!({
                "Name": "game-server-full",
                "OperatingSystem": "AMAZON_LINUX_2023",
                "TotalMemoryLimitMebibytes": 2048,
                "GameServerContainerDefinition": game_server_container(
                    "game-server",
                    json!({"Vcpu": 2.0}),
                ),
                "SupportContainerDefinitions": (0..8)
                    .map(|index| support_container(&format!("support-{index}"), json!({})))
                    .collect::<Vec<Value>>(),
            }),
            expected: json!({"ContainerGroupType": "GAME_SERVER"}),
        },
    ];

    let gamelift = GameLift::new();
    for case in cases {
        let created = definition_of(
            &gamelift
                .ok("CreateContainerGroupDefinition", case.request.clone())
                .await,
        );

        let members = case
            .expected
            .as_object()
            .expect("each case states the members it expects as an object");
        for (member, expected) in members {
            assert_eq!(
                &created[member], expected,
                "case {:?}: member {member}: expected {expected}, got {}",
                case.label, created[member]
            );
        }

        // "If successful, this request creates a ContainerGroupDefinition resource": the
        // version the service minted for it, the ARN that names that version, and the
        // status a definition whose images are being copied carries.
        let arn = gamelift_arn(&format!("containergroupdefinition/{}:1", case.name));
        assert_eq!(
            created["Name"],
            json!(case.name),
            "case {:?}: expected the created definition to report Name {:?}, got {}",
            case.label,
            case.name,
            created["Name"]
        );
        assert_eq!(
            created["ContainerGroupDefinitionArn"],
            json!(&arn),
            "case {:?}: expected the ARN {arn}, got {}",
            case.label,
            created["ContainerGroupDefinitionArn"]
        );
        assert_eq!(
            created["VersionNumber"],
            json!(1),
            "case {:?}: a created definition is its first version, got {}",
            case.label,
            created["VersionNumber"]
        );
        assert_eq!(
            created["Status"],
            json!("COPYING"),
            "case {:?}: a created definition's images are still being copied, got {}",
            case.label,
            created["Status"]
        );
        assert!(
            created["CreationTime"].is_number(),
            "case {:?}: a created definition reports a CreationTime, got {}",
            case.label,
            created["CreationTime"]
        );
        // "A container group definition might have zero support container definitions", and
        // a group that defines none reports no list of them.
        if case.request["SupportContainerDefinitions"].is_null() {
            assert!(
                created["SupportContainerDefinitions"].is_null(),
                "case {:?}: a group that defines no support containers reports none, got {}",
                case.label,
                created["SupportContainerDefinitions"]
            );
        }

        // Every form the describe documents for naming this version selects it, and serves
        // the one stored record back.
        let selectors = [
            json!({"Name": case.name}),
            json!({"Name": &arn}),
            json!({"Name": case.name, "VersionNumber": 1}),
            json!({"Name": &arn, "VersionNumber": 1}),
        ];
        for selector in selectors {
            let described = definition_of(
                &gamelift
                    .ok("DescribeContainerGroupDefinition", selector.clone())
                    .await,
            );
            assert_eq!(
                without_status(&described),
                without_status(&created),
                "case {:?}: DescribeContainerGroupDefinition {selector} must serve the stored \
                 version back, got {described}",
                case.label
            );
        }
    }
}

/// A created definition's container images are being copied, and the definition is `READY`
/// once that copying is due to have finished — a change the store's own clock owes, whether
/// or not anybody called in between.
#[tokio::test]
async fn container_group_definition_images_are_copied_before_it_is_ready() {
    let gamelift = GameLift::new();
    let created = definition_of(
        &gamelift
            .ok(
                "CreateContainerGroupDefinition",
                game_server_request("copy-progress"),
            )
            .await,
    );
    assert_eq!(
        created["Status"],
        json!("COPYING"),
        "a created definition reports COPYING while its images are copied, got {}",
        created["Status"]
    );

    settle_due_transitions(&gamelift);

    let described = definition_of(
        &gamelift
            .ok(
                "DescribeContainerGroupDefinition",
                json!({"Name": "copy-progress"}),
            )
            .await,
    );
    assert_eq!(
        described["Status"],
        json!("READY"),
        "once the images are copied the definition is READY, got {}",
        described["Status"]
    );
    assert!(
        described["StatusReason"].is_null(),
        "a definition that did not fail carries no StatusReason, got {}",
        described["StatusReason"]
    );
}

/// Each container of a group carries the digest of its own image: the same image resolves to
/// the same digest however often it is read or in whichever group it is defined, and a
/// different image resolves to a different one.
#[tokio::test]
async fn each_container_reports_the_digest_of_its_own_image() {
    let gamelift = GameLift::new();
    let first = definition_of(
        &gamelift
            .ok(
                "CreateContainerGroupDefinition",
                game_server_request("digest-one"),
            )
            .await,
    );
    let second = definition_of(
        &gamelift
            .ok(
                "CreateContainerGroupDefinition",
                json!({
                    "Name": "digest-two",
                    "OperatingSystem": "AMAZON_LINUX_2023",
                    "TotalMemoryLimitMebibytes": 1024,
                    "GameServerContainerDefinition": game_server_container(
                        "game-server",
                        json!({"Vcpu": 1.0}),
                    ),
                    "SupportContainerDefinitions": [support_container("metrics", json!({}))],
                }),
            )
            .await,
    );

    let game_server_digest = |definition: &Value| {
        definition["GameServerContainerDefinition"]["ResolvedImageDigest"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    };
    let expected = expected_image_digest(GAME_SERVER_IMAGE);
    for (case, definition) in [("digest-one", &first), ("digest-two", &second)] {
        let reported = game_server_digest(definition);
        assert_eq!(
            reported, expected,
            "case {case:?}: the game server container's image {GAME_SERVER_IMAGE} resolves to \
             {expected}, got {reported:?}"
        );
    }
    let support_digest = second["SupportContainerDefinitions"][0]["ResolvedImageDigest"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        support_digest,
        expected_image_digest(SUPPORT_IMAGE),
        "a support container running another image reports that image's digest, got \
         {support_digest:?}"
    );
    assert_ne!(
        support_digest,
        game_server_digest(&second),
        "two different images must not resolve to one digest, both reported {support_digest:?}"
    );
}

/// A request that does not describe a container group the operation documents is refused,
/// with the error the class of defect is modelled under, and stores nothing: one row per rule
/// the operation states for the group it creates.
#[tokio::test]
async fn a_request_that_describes_no_container_group_is_refused() {
    // (case, the request, the modelled error it is refused with)
    let cases: [(&str, Value, &str); 14] = [
        (
            "a game server group with no game server container",
            json!({
                "Name": "no-game-server",
                "OperatingSystem": "AMAZON_LINUX_2023",
                "TotalMemoryLimitMebibytes": 1024,
                "TotalVcpuLimit": 1.0,
                "SupportContainerDefinitions": [support_container("metrics", json!({}))],
            }),
            "InvalidRequestException",
        ),
        (
            "a per-instance group that defines a game server container",
            json!({
                "Name": "per-instance-game-server",
                "ContainerGroupType": "PER_INSTANCE",
                "OperatingSystem": "AMAZON_LINUX_2023",
                "TotalMemoryLimitMebibytes": 1024,
                "TotalVcpuLimit": 1.0,
                "GameServerContainerDefinition": game_server_container("game-server", json!({})),
                "SupportContainerDefinitions": [
                    support_container("metrics", json!({"Essential": true})),
                ],
            }),
            "InvalidRequestException",
        ),
        (
            "a per-instance group with no support containers",
            json!({
                "Name": "per-instance-empty",
                "ContainerGroupType": "PER_INSTANCE",
                "OperatingSystem": "AMAZON_LINUX_2023",
                "TotalMemoryLimitMebibytes": 1024,
                "TotalVcpuLimit": 1.0,
            }),
            "InvalidRequestException",
        ),
        (
            "a per-instance group with no total vCPU limit",
            json!({
                "Name": "per-instance-no-vcpu",
                "ContainerGroupType": "PER_INSTANCE",
                "OperatingSystem": "AMAZON_LINUX_2023",
                "TotalMemoryLimitMebibytes": 1024,
                "SupportContainerDefinitions": [
                    support_container("metrics", json!({"Essential": true})),
                ],
            }),
            "InvalidRequestException",
        ),
        (
            "a per-instance group with no essential support container",
            json!({
                "Name": "per-instance-none-essential",
                "ContainerGroupType": "PER_INSTANCE",
                "OperatingSystem": "AMAZON_LINUX_2023",
                "TotalMemoryLimitMebibytes": 1024,
                "TotalVcpuLimit": 1.0,
                "SupportContainerDefinitions": [
                    support_container("metrics", json!({"Essential": false})),
                ],
            }),
            "InvalidRequestException",
        ),
        (
            "a game server group with more support containers than it may define",
            json!({
                "Name": "game-server-nine-support",
                "OperatingSystem": "AMAZON_LINUX_2023",
                "TotalMemoryLimitMebibytes": 1024,
                "GameServerContainerDefinition": game_server_container(
                    "game-server",
                    json!({"Vcpu": 1.0}),
                ),
                "SupportContainerDefinitions": (0..9)
                    .map(|index| support_container(&format!("support-{index}"), json!({})))
                    .collect::<Vec<Value>>(),
            }),
            "InvalidRequestException",
        ),
        (
            "two containers under one name",
            json!({
                "Name": "repeated-container-name",
                "OperatingSystem": "AMAZON_LINUX_2023",
                "TotalMemoryLimitMebibytes": 1024,
                "GameServerContainerDefinition": game_server_container(
                    "shared-name",
                    json!({"Vcpu": 1.0}),
                ),
                "SupportContainerDefinitions": [support_container("shared-name", json!({}))],
            }),
            "InvalidRequestException",
        ),
        (
            "a dependency on a container the group does not define",
            json!({
                "Name": "unknown-dependency",
                "OperatingSystem": "AMAZON_LINUX_2023",
                "TotalMemoryLimitMebibytes": 1024,
                "GameServerContainerDefinition": game_server_container(
                    "game-server",
                    json!({
                        "Vcpu": 1.0,
                        "DependsOn": [{"ContainerName": "absent", "Condition": "START"}],
                    }),
                ),
            }),
            "InvalidRequestException",
        ),
        (
            "a container that depends on itself",
            json!({
                "Name": "self-dependency",
                "OperatingSystem": "AMAZON_LINUX_2023",
                "TotalMemoryLimitMebibytes": 1024,
                "GameServerContainerDefinition": game_server_container(
                    "game-server",
                    json!({
                        "Vcpu": 1.0,
                        "DependsOn": [{"ContainerName": "game-server", "Condition": "START"}],
                    }),
                ),
            }),
            "InvalidRequestException",
        ),
        (
            "a container reserving the group's whole memory allocation",
            json!({
                "Name": "memory-overrun",
                "OperatingSystem": "AMAZON_LINUX_2023",
                "TotalMemoryLimitMebibytes": 1024,
                "GameServerContainerDefinition": game_server_container(
                    "game-server",
                    json!({"Vcpu": 1.0}),
                ),
                "SupportContainerDefinitions": [
                    support_container("metrics", json!({"MemoryHardLimitMebibytes": 1024})),
                ],
            }),
            "InvalidRequestException",
        ),
        (
            "containers reserving more vCPU than the group's total limit",
            json!({
                "Name": "vcpu-overrun",
                "OperatingSystem": "AMAZON_LINUX_2023",
                "TotalMemoryLimitMebibytes": 1024,
                "TotalVcpuLimit": 1.0,
                "GameServerContainerDefinition": game_server_container(
                    "game-server",
                    json!({"Vcpu": 0.5}),
                ),
                "SupportContainerDefinitions": [
                    support_container("metrics", json!({"Vcpu": 1.0})),
                ],
            }),
            "InvalidRequestException",
        ),
        (
            "a game server group with neither a total vCPU limit nor a container reservation",
            json!({
                "Name": "no-vcpu-anywhere",
                "OperatingSystem": "AMAZON_LINUX_2023",
                "TotalMemoryLimitMebibytes": 1024,
                "GameServerContainerDefinition": game_server_container("game-server", json!({})),
            }),
            "InvalidRequestException",
        ),
        (
            "a total vCPU limit its support containers reserve entirely",
            json!({
                "Name": "vcpu-exhausted",
                "OperatingSystem": "AMAZON_LINUX_2023",
                "TotalMemoryLimitMebibytes": 1024,
                "TotalVcpuLimit": 1.0,
                "GameServerContainerDefinition": game_server_container("game-server", json!({})),
                "SupportContainerDefinitions": [
                    support_container("metrics", json!({"Vcpu": 1.0})),
                ],
            }),
            "InvalidRequestException",
        ),
        (
            "tags assigning one key twice",
            json!({
                "Name": "repeated-tag-key",
                "OperatingSystem": "AMAZON_LINUX_2023",
                "TotalMemoryLimitMebibytes": 1024,
                "GameServerContainerDefinition": game_server_container(
                    "game-server",
                    json!({"Vcpu": 1.0}),
                ),
                "Tags": [{"Key": "fleet", "Value": "beta"}, {"Key": "fleet", "Value": "prod"}],
            }),
            "TaggingFailedException",
        ),
    ];

    let gamelift = GameLift::new();
    for (case, request, expected) in cases {
        let (status, body) = gamelift
            .call("CreateContainerGroupDefinition", &request)
            .await;
        let code = error_code(&body);
        assert_eq!(
            (status, code.as_str()),
            (400, expected),
            "case {case:?}: expected HTTP 400 {expected}, got {status} {code} with body {body}"
        );

        // A refused request records nothing: the name it asked for still names no definition.
        let name = request["Name"].as_str().unwrap_or_default();
        let (status, body) = gamelift
            .call("DescribeContainerGroupDefinition", &json!({"Name": name}))
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "NotFoundException"),
            "case {case:?}: a refused create stores nothing, but {name} is now described as \
             {body}"
        );
    }
}

/// A container group definition name is unique in a Region: a second create under a name a
/// definition already holds is refused, and the stored definition is left as it was.
#[tokio::test]
async fn a_second_definition_under_one_name_is_refused() {
    let gamelift = GameLift::new();
    let created = definition_of(
        &gamelift
            .ok(
                "CreateContainerGroupDefinition",
                game_server_request("unique-name"),
            )
            .await,
    );

    let mut second = game_server_request("unique-name");
    second["TotalMemoryLimitMebibytes"] = json!(2048);
    let (status, body) = gamelift
        .call("CreateContainerGroupDefinition", &second)
        .await;
    let code = error_code(&body);
    assert_eq!(
        (status, code.as_str()),
        (400, "ConflictException"),
        "a name another definition holds must be refused, got {status} {code} with body {body}"
    );

    let described = definition_of(
        &gamelift
            .ok(
                "DescribeContainerGroupDefinition",
                json!({"Name": "unique-name"}),
            )
            .await,
    );
    assert_eq!(
        without_status(&described),
        without_status(&created),
        "the refused create must leave the stored definition as it was, got {described}"
    );
}

/// A describe that names no stored version answers the modelled `NotFoundException`, naming
/// the identifier the caller supplied: one row per form of identifier that resolves to
/// nothing.
#[tokio::test]
async fn a_describe_that_names_no_stored_version_is_refused() {
    let gamelift = GameLift::new();
    gamelift
        .ok(
            "CreateContainerGroupDefinition",
            game_server_request("described-definition"),
        )
        .await;

    let arn = |resource: &str| gamelift_arn(&format!("containergroupdefinition/{resource}"));
    let cases: [(&str, Value, String); 5] = [
        (
            "a name no definition holds",
            json!({"Name": "absent-definition"}),
            "absent-definition".to_string(),
        ),
        (
            "an ARN no definition holds",
            json!({"Name": arn("absent-definition:1")}),
            arn("absent-definition:1"),
        ),
        (
            "a version number the definition has not reached",
            json!({"Name": "described-definition", "VersionNumber": 2}),
            "described-definition".to_string(),
        ),
        (
            "an ARN naming a version the definition has not reached",
            json!({"Name": arn("described-definition:2")}),
            arn("described-definition:2"),
        ),
        (
            "a stored name with another definition's ARN version",
            json!({"Name": "described-definition", "VersionNumber": 7}),
            "described-definition".to_string(),
        ),
    ];

    for (case, request, named) in cases {
        let (status, body) = gamelift
            .call("DescribeContainerGroupDefinition", &request)
            .await;
        let code = error_code(&body);
        assert_eq!(
            (status, code.as_str()),
            (400, "NotFoundException"),
            "case {case:?}: expected HTTP 400 NotFoundException, got {status} {code} with body \
             {body}"
        );
        let message = error_message(&body);
        assert_eq!(
            message,
            format!("Container group definition ({named}) not found."),
            "case {case:?}: the refusal names the identifier the caller supplied, got \
             {message:?}"
        );
    }
}
