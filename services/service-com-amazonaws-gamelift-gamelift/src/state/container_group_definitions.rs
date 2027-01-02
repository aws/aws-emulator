// SPDX-License-Identifier: CC0-1.0

//! The CONTAINER GROUP DEFINITIONS this service holds: the container sets a container fleet
//! deploys to each of its instances.
//!
//! `CreateContainerGroupDefinition`'s own doc states what the resource is — "[c]reates a
//! `ContainerGroupDefinition` that describes a set of containers for hosting your game server
//! ... A container group definition determines how Amazon GameLift Servers deploys your
//! containers to each instance in a container fleet" — and that a definition is VERSIONED:
//! "[y]ou can maintain multiple versions of a container group definition."
//!
//! So a definition is held as the list of its versions under the name it was created with,
//! whose uniqueness the create keeps ("[t]he name value must be unique in an Amazon Web
//! Services Region"), and each version is the one projection every read of that version is
//! served from.

use std::collections::{HashMap, HashSet};
use std::time::SystemTime;

use sha2::{Digest, Sha256};

use crate::ops::types::{
    ContainerGroupDefinition, GameServerContainerDefinition, GameServerContainerDefinitionInput,
    SupportContainerDefinition, SupportContainerDefinitionInput, Tag,
};
use crate::state::{gamelift_arn, to_date_time, ComAmazonawsGameliftGameliftState, WORKFLOW_DELAY};

/// `ContainerGroupDefinitionStatus` values this slice uses (`smithy_query
/// shape=ContainerGroupDefinitionStatus`), as `ContainerGroupDefinition$Status` documents
/// them: "`COPYING` -- Amazon GameLift Servers is in the process of making copies of all
/// container images that are defined in the group. While in this state, the resource can't be
/// used to create a container fleet."
pub const CONTAINER_GROUP_DEFINITION_STATUS_COPYING: &str = "COPYING";
/// "`READY` -- Amazon GameLift Servers has copied the registry images for all containers that
/// are defined in the group. You can use a container group definition in this status to create
/// a container fleet."
pub const CONTAINER_GROUP_DEFINITION_STATUS_READY: &str = "READY";

/// `ContainerGroupType` values the model declares (`smithy_query shape=ContainerGroupType`),
/// i.e. the two kinds of container group a definition describes.
pub const CONTAINER_GROUP_TYPE_GAME_SERVER: &str = "GAME_SERVER";
/// See [`CONTAINER_GROUP_TYPE_GAME_SERVER`].
pub const CONTAINER_GROUP_TYPE_PER_INSTANCE: &str = "PER_INSTANCE";

/// The container group type a create that names none describes:
/// `CreateContainerGroupDefinitionInput$ContainerGroupType` — "Default value: `GAME_SERVER`".
pub const DEFAULT_CONTAINER_GROUP_TYPE: &str = CONTAINER_GROUP_TYPE_GAME_SERVER;

/// The version number the first version of a container group definition carries.
///
/// `ContainerGroupDefinition$VersionNumber` is "the version of a particular container group
/// definition[, which] is incremented automatically when you update a container group
/// definition", and the modelled `PositiveInteger` it targets has `range(min: 1)`, so the
/// version a create mints is the first one.
pub const FIRST_CONTAINER_GROUP_DEFINITION_VERSION: i32 = 1;

/// The most support containers a GAME SERVER container group holds.
///
/// `CreateContainerGroupDefinition`'s own doc: "Support container. This container runs software
/// in parallel with your game server. You can define up to 8 support containers in a game server
/// group."
pub const MAX_SUPPORT_CONTAINERS_IN_GAME_SERVER_GROUP: usize = 8;

/// The most support containers a PER-INSTANCE container group holds.
///
/// `CreateContainerGroupDefinition`'s own doc: "When building a per-instance container group,
/// you can define up to 10 support containers." The modelled
/// `SupportContainerDefinitionInputList` length (0..10) bounds the request at the same figure.
pub const MAX_SUPPORT_CONTAINERS_IN_PER_INSTANCE_GROUP: usize = 10;

/// The most container group definitions this store holds for the account.
///
/// Each definition lives until it is deleted, so the quota is what keeps the store bounded as
/// well as what makes the modelled `LimitExceededException` reachable. Amazon GameLift Servers
/// publishes no figure for it, so this is the bound this store keeps — the same one its other
/// account-wide collections keep ([`crate::state::MAX_FLEETS_PER_ACCOUNT`]).
pub const MAX_CONTAINER_GROUP_DEFINITIONS_PER_ACCOUNT: usize = 100;

/// The ARN segment a container group definition's ARN carries, from the modelled pattern
/// `^arn:.*:containergroupdefinition\/[a-zA-Z0-9\-]+(:[0-9]+)?$` (`smithy_query
/// shape=ContainerGroupDefinitionArn`).
pub const CONTAINER_GROUP_DEFINITION_ARN_KIND: &str = "containergroupdefinition";

/// The fewest vCPU units a container may reserve: the modelled `ContainerVcpu` range
/// (`smithy_query shape=GameServerContainerDefinition` member `Vcpu`: range 0.125..10), which
/// is also the least a vCPU reservation this service CALCULATES may come to.
pub const MIN_CONTAINER_VCPU: f64 = 0.125;

/// The ARN of version `version_number` of the container group definition `name`.
///
/// `ContainerGroupDefinition$ContainerGroupDefinitionArn`: "Format is
/// `arn:aws:gamelift:[region]::containergroupdefinition/[container group definition
/// name]:[version]`" — so the version the ARN names is part of it, and an ARN without one
/// names the definition rather than one of its versions. The account segment is populated the
/// way every other ARN of this service populates it ([`gamelift_arn`]).
pub fn container_group_definition_arn(region: &str, name: &str, version_number: i32) -> String {
    gamelift_arn(
        region,
        &format!("{CONTAINER_GROUP_DEFINITION_ARN_KIND}/{name}:{version_number}"),
    )
}

/// The definition name, and the version the caller named with it, that a
/// `ContainerGroupDefinitionNameOrArn` selects.
///
/// `DescribeContainerGroupDefinition`'s own doc gives the two forms: "[s]pecify the container
/// group definition name only, or use an ARN value without a version number" for the latest
/// version, and "use an ARN value that includes the version number" for a particular one. So
/// the ARN's trailing `:[version]` is a version selector, and a bare name selects none.
pub fn container_group_definition_selector(name_or_arn: &str) -> (&str, Option<i32>) {
    if !name_or_arn.starts_with("arn:") {
        return (name_or_arn, None);
    }
    let resource = name_or_arn.rsplit('/').next().unwrap_or(name_or_arn);
    match resource.split_once(':') {
        Some((name, version)) => (name, version.parse().ok()),
        None => (resource, None),
    }
}

/// What the service answers when no container group definition version is stored under the
/// `ContainerGroupDefinitionNameOrArn` an operation was asked to act on — the message of the
/// modelled `NotFoundException` ("The requested resource was not found. The resource was either
/// not created yet or deleted"), shared by every operation that names ONE container group
/// definition so the same missing resource reads the same way whichever of them was called.
///
/// The resource kind leads the sentence and the identifier the CALLER supplied is its one
/// variable part, carried verbatim in parentheses: every form the member accepts selects the
/// same definition, so the refusal states what was asked for rather than anything the service
/// resolved it to. This is the wording this service's other single-resource lookups answer with
/// ([`crate::state::script_not_found_message`]).
pub fn container_group_definition_not_found_message(name_or_arn: &str) -> String {
    format!("Container group definition ({name_or_arn}) not found.")
}

/// What the service answers a create whose `Name` a container group definition already holds —
/// the message of the modelled `ConflictException` ("[t]he requested operation would cause a
/// conflict with the current state of a service resource associated with the request"), which
/// a name already in use is: `CreateContainerGroupDefinitionInput$Name` is "[a] descriptive
/// identifier for the container group definition[; t]he name value must be unique in an Amazon
/// Web Services Region."
pub fn container_group_definition_name_taken_message(name: &str) -> String {
    format!(
        "A container group definition named {name} already exists in this Region; container \
         group definition names are unique in an Amazon Web Services Region."
    )
}

/// The image digest this service reports for the container image at `image_uri`.
///
/// `GameServerContainerDefinition$ResolvedImageDigest`: "A unique and immutable identifier for
/// the container image. The digest is a SHA 256 hash of the container image manifest", and
/// `ImageUri`'s own doc calls the digest "a more specific identifier" for the same image. The
/// emulator pulls nothing from a container registry, so the manifest it hashes is the image
/// reference the request named: the digest is therefore the same for the same image however
/// often it is read, different for a different image, and immutable once the version holds it
/// — the invariants the member documents — and it renders as the modelled `Sha256` pattern
/// `^sha256:[a-fA-F0-9]{64}$`.
pub fn resolved_image_digest(image_uri: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(image_uri.as_bytes());
    let digest: [u8; 32] = hasher.finalize().into();
    format!("sha256:{}", hex::encode(digest))
}

/// A container group definition VERSION, as a create or an update persisted it — the one
/// projection every read of that version is served from.
#[derive(Debug, Clone)]
pub struct ContainerGroupDefinitionRecord {
    pub name: String,
    pub container_group_definition_arn: String,
    /// "Indicates the version of a particular container group definition."
    pub version_number: i32,
    /// "An optional description that was provided for a container group definition update.
    /// Each version can have a unique description."
    pub version_description: Option<String>,
    pub container_group_type: String,
    pub operating_system: String,
    pub total_memory_limit_mebibytes: i32,
    /// "The amount of vCPU units on a fleet instance to allocate for the container group",
    /// which only a group that reserves the instance's vCPU in advance carries.
    pub total_vcpu_limit: Option<f64>,
    /// "The definition for the game server container in this group. This property is used
    /// only when the container group type is `GAME_SERVER`."
    pub game_server_container_definition: Option<GameServerContainerDefinition>,
    /// "The set of definitions for support containers in this group. A container group
    /// definition might have zero support container definitions."
    pub support_container_definitions: Vec<SupportContainerDefinition>,
    pub status: String,
    pub status_reason: Option<String>,
    pub creation_time: SystemTime,
    /// When the copying of this group's container images is due to finish, after which the
    /// version is `READY` — `None` once it is ([`settle_due_container_group_definitions`]).
    pub ready_at: Option<SystemTime>,
    /// The labels assigned to the container group definition resource.
    pub tags: Vec<Tag>,
    /// The Region of the request that created the definition, which its ARN names.
    pub region: String,
}

impl ContainerGroupDefinitionRecord {
    /// This version as the modelled `ContainerGroupDefinition`.
    pub fn to_modelled(&self) -> ContainerGroupDefinition {
        ContainerGroupDefinition {
            container_group_definition_arn: Some(self.container_group_definition_arn.clone()),
            creation_time: Some(to_date_time(self.creation_time)),
            operating_system: Some(self.operating_system.clone()),
            name: self.name.clone(),
            container_group_type: Some(self.container_group_type.clone()),
            total_memory_limit_mebibytes: Some(self.total_memory_limit_mebibytes),
            total_vcpu_limit: self.total_vcpu_limit,
            game_server_container_definition: self.game_server_container_definition.clone(),
            // "A container group definition might have zero support container definitions",
            // and the modelled `SupportContainerDefinitionList` holds at least one, so a group
            // that defines none carries no list rather than an empty one.
            support_container_definitions: (!self.support_container_definitions.is_empty())
                .then(|| self.support_container_definitions.clone()),
            version_number: Some(self.version_number),
            version_description: self.version_description.clone(),
            status: Some(self.status.clone()),
            status_reason: self.status_reason.clone(),
        }
    }
}

/// The container group a create or an update describes, once the request that carries it has
/// been checked against what the operation documents.
///
/// Built by [`Self::from_request`], which is the one place those checks live, so every
/// operation that writes a version of a container group definition writes one that satisfies
/// them.
#[derive(Debug, Clone)]
pub struct ContainerGroupDefinitionDraft {
    pub container_group_type: String,
    pub operating_system: String,
    pub total_memory_limit_mebibytes: i32,
    pub total_vcpu_limit: Option<f64>,
    pub game_server_container_definition: Option<GameServerContainerDefinition>,
    pub support_container_definitions: Vec<SupportContainerDefinition>,
    pub version_description: Option<String>,
}

impl ContainerGroupDefinitionDraft {
    /// The group a request describes, or the sentence refusing the request that does not
    /// describe one — the modelled `InvalidRequestException`'s message ("[o]ne or more
    /// parameter values in the request are invalid").
    ///
    /// Every check here is one the operation's own doc states for the container group, beyond
    /// the modelled constraints the request walk has already refused: which container
    /// definitions each group type takes, where the group's vCPU comes from, and that the
    /// containers of one group are distinct, addressable by each other and fit inside the
    /// group's limits.
    pub fn from_request(
        container_group_type: Option<&str>,
        operating_system: &str,
        total_memory_limit_mebibytes: i32,
        total_vcpu_limit: Option<f64>,
        game_server_container: Option<&GameServerContainerDefinitionInput>,
        support_containers: &[SupportContainerDefinitionInput],
        version_description: Option<&str>,
    ) -> Result<Self, String> {
        let container_group_type = container_group_type
            .unwrap_or(DEFAULT_CONTAINER_GROUP_TYPE)
            .to_string();
        let per_instance = container_group_type == CONTAINER_GROUP_TYPE_PER_INSTANCE;

        // "A game server container group has the containers that run your game server
        // application and supporting software", and a create of one provides "[a]t least one
        // GameServerContainerDefinition"; for a per-instance group, "[d]efine a game server
        // container only when the container group type is GAME_SERVER" and the create provides
        // "[a]t least one SupportContainerDefinition" instead.
        match (per_instance, game_server_container) {
            (false, None) => {
                return Err(format!(
                    "A {CONTAINER_GROUP_TYPE_GAME_SERVER} container group definition must \
                     define a GameServerContainerDefinition."
                ))
            }
            (true, Some(_)) => {
                return Err(format!(
                    "GameServerContainerDefinition is defined only for a \
                     {CONTAINER_GROUP_TYPE_GAME_SERVER} container group definition."
                ))
            }
            _ => {}
        }
        if per_instance && support_containers.is_empty() {
            return Err(format!(
                "A {CONTAINER_GROUP_TYPE_PER_INSTANCE} container group definition must define \
                 at least one SupportContainerDefinition."
            ));
        }

        // "You can define up to 8 support containers in a game server group", and "up to 10
        // support containers" in a per-instance group.
        let support_limit = if per_instance {
            MAX_SUPPORT_CONTAINERS_IN_PER_INSTANCE_GROUP
        } else {
            MAX_SUPPORT_CONTAINERS_IN_GAME_SERVER_GROUP
        };
        if support_containers.len() > support_limit {
            return Err(format!(
                "A {container_group_type} container group definition defines at most \
                 {support_limit} support containers; the request defines {}.",
                support_containers.len()
            ));
        }

        // "At least one support container in a per-instance container group must be
        // essential" (`SupportContainerDefinitionInput$Essential`).
        if per_instance
            && !support_containers
                .iter()
                .any(|container| container.essential.unwrap_or_default())
        {
            return Err(format!(
                "At least one support container in a {CONTAINER_GROUP_TYPE_PER_INSTANCE} \
                 container group definition must be essential."
            ));
        }

        // "Container names are unique within a container group definition"
        // (`GameServerContainerDefinition$ContainerName`), so the same name twice in one group
        // names one container twice rather than two containers.
        let mut names: HashSet<&str> = HashSet::new();
        for container_name in game_server_container
            .map(|container| container.container_name.as_str())
            .into_iter()
            .chain(
                support_containers
                    .iter()
                    .map(|container| container.container_name.as_str()),
            )
        {
            if !names.insert(container_name) {
                return Err(format!(
                    "The container group definition defines the container name \
                     {container_name} more than once; container names are unique within a \
                     container group definition."
                ));
            }
        }

        // A dependency "[e]stablishes dependencies between this container and the status of
        // other containers in the same container group", so one on a container the group does
        // not define, or on the container itself, establishes nothing.
        let dependencies = game_server_container
            .map(|container| (container.container_name.as_str(), &container.depends_on))
            .into_iter()
            .chain(
                support_containers
                    .iter()
                    .map(|container| (container.container_name.as_str(), &container.depends_on)),
            );
        for (container_name, depends_on) in dependencies {
            for dependency in depends_on.iter().flatten() {
                if dependency.container_name == container_name {
                    return Err(format!(
                        "The container {container_name} depends on itself; a container depends \
                         on other containers in the same container group."
                    ));
                }
                if !names.contains(dependency.container_name.as_str()) {
                    return Err(format!(
                        "The container {container_name} depends on {}, which the container \
                         group definition does not define; a container depends on other \
                         containers in the same container group.",
                        dependency.container_name
                    ));
                }
            }
        }

        // "If you specify memory limits for an individual container, the total value must be
        // greater than any individual container's memory limit"
        // (`CreateContainerGroupDefinitionInput$TotalMemoryLimitMebibytes`).
        for container in support_containers {
            if container
                .memory_hard_limit_mebibytes
                .is_some_and(|limit| limit >= total_memory_limit_mebibytes)
            {
                return Err(format!(
                    "TotalMemoryLimitMebibytes {total_memory_limit_mebibytes} must be greater \
                     than the MemoryHardLimitMebibytes {} reserved for the container {}.",
                    container.memory_hard_limit_mebibytes.unwrap_or_default(),
                    container.container_name
                ));
            }
        }

        // "If you set vCPU reservations for individual containers, the total value must be
        // equal to or greater than the sum of the Vcpu values for all containers in the
        // group" (`CreateContainerGroupDefinitionInput$TotalVcpuLimit`).
        let reserved_by_support: f64 = support_containers
            .iter()
            .filter_map(|container| container.vcpu)
            .sum();
        let reserved_by_game_server = game_server_container
            .and_then(|container| container.vcpu)
            .unwrap_or_default();
        if let Some(limit) = total_vcpu_limit {
            if reserved_by_support + reserved_by_game_server > limit {
                return Err(format!(
                    "TotalVcpuLimit {limit} must be at least the sum {} of the Vcpu values \
                     reserved for the containers in the group.",
                    reserved_by_support + reserved_by_game_server
                ));
            }
        }

        // "This property is required for a per-instance container group. For a game server
        // container group, Amazon GameLift Servers requires either a total vCPU limit or a
        // Vcpu value for the game server container"
        // (`CreateContainerGroupDefinitionInput$TotalVcpuLimit`).
        let game_server_vcpu = match (total_vcpu_limit, game_server_container) {
            (None, _) if per_instance => {
                return Err(format!(
                    "A {CONTAINER_GROUP_TYPE_PER_INSTANCE} container group definition must \
                     state a TotalVcpuLimit."
                ))
            }
            (None, Some(container)) if container.vcpu.is_none() => {
                return Err(format!(
                    "A {CONTAINER_GROUP_TYPE_GAME_SERVER} container group definition must state \
                     either a TotalVcpuLimit or a Vcpu value for its game server container."
                ))
            }
            // "If the container group has a total vCPU limit and the request doesn't set this
            // value, Amazon GameLift Servers calculates the game server container's vCPU as
            // the total vCPU limit minus the sum of the vCPU units reserved for the group's
            // support containers" (`GameServerContainerDefinitionInput$Vcpu`).
            (Some(limit), Some(container)) if container.vcpu.is_none() => {
                let calculated = limit - reserved_by_support;
                if calculated < MIN_CONTAINER_VCPU {
                    return Err(format!(
                        "TotalVcpuLimit {limit} leaves {calculated} vCPU units for the game \
                         server container once the group's support containers are reserved, \
                         which is below the {MIN_CONTAINER_VCPU} units a container reserves."
                    ));
                }
                Some(calculated)
            }
            (_, Some(container)) => container.vcpu,
            (_, None) => None,
        };

        Ok(Self {
            container_group_type,
            operating_system: operating_system.to_string(),
            total_memory_limit_mebibytes,
            total_vcpu_limit,
            game_server_container_definition: game_server_container.map(|container| {
                GameServerContainerDefinition {
                    container_name: Some(container.container_name.clone()),
                    depends_on: container.depends_on.clone(),
                    mount_points: container.mount_points.clone(),
                    environment_override: container.environment_override.clone(),
                    image_uri: Some(container.image_uri.clone()),
                    port_configuration: Some(container.port_configuration.clone()),
                    resolved_image_digest: Some(resolved_image_digest(&container.image_uri)),
                    server_sdk_version: Some(container.server_sdk_version.clone()),
                    linux_capabilities: container.linux_capabilities.clone(),
                    vcpu: game_server_vcpu,
                }
            }),
            support_container_definitions: support_containers
                .iter()
                .map(|container| SupportContainerDefinition {
                    container_name: Some(container.container_name.clone()),
                    depends_on: container.depends_on.clone(),
                    mount_points: container.mount_points.clone(),
                    environment_override: container.environment_override.clone(),
                    essential: container.essential,
                    health_check: container.health_check.clone(),
                    image_uri: Some(container.image_uri.clone()),
                    memory_hard_limit_mebibytes: container.memory_hard_limit_mebibytes,
                    port_configuration: container.port_configuration.clone(),
                    resolved_image_digest: Some(resolved_image_digest(&container.image_uri)),
                    vcpu: container.vcpu,
                    linux_capabilities: container.linux_capabilities.clone(),
                })
                .collect(),
            version_description: version_description.map(str::to_string),
        })
    }

    /// This group as the stored version `version_number` of the definition `name`, created at
    /// `now` in `region` and carrying `tags`.
    ///
    /// A fresh version is `COPYING` — "Amazon GameLift Servers is in the process of making
    /// copies of all container images that are defined in the group" — and becomes `READY` a
    /// span later ([`crate::state::WORKFLOW_DELAY`]), so a caller acting straight after the
    /// create still sees the status a definition whose images are still being copied has.
    pub fn into_record(
        self,
        name: &str,
        region: &str,
        version_number: i32,
        now: SystemTime,
        tags: Vec<Tag>,
    ) -> ContainerGroupDefinitionRecord {
        ContainerGroupDefinitionRecord {
            name: name.to_string(),
            container_group_definition_arn: container_group_definition_arn(
                region,
                name,
                version_number,
            ),
            version_number,
            version_description: self.version_description,
            container_group_type: self.container_group_type,
            operating_system: self.operating_system,
            total_memory_limit_mebibytes: self.total_memory_limit_mebibytes,
            total_vcpu_limit: self.total_vcpu_limit,
            game_server_container_definition: self.game_server_container_definition,
            support_container_definitions: self.support_container_definitions,
            status: CONTAINER_GROUP_DEFINITION_STATUS_COPYING.to_string(),
            // "Additional information about a container group definition that's in FAILED
            // status": a definition this store accepted is not in that status.
            status_reason: None,
            creation_time: now,
            ready_at: Some(now + WORKFLOW_DELAY),
            tags,
            region: region.to_string(),
        }
    }
}

/// Carry every container group definition version whose image copying the clock has already
/// finished into `READY`, so each read reports the status the service would be in at `now`
/// whether or not anybody called in between.
pub fn settle_due_container_group_definitions(
    definitions: &mut HashMap<String, Vec<ContainerGroupDefinitionRecord>>,
    now: SystemTime,
) {
    for version in definitions.values_mut().flatten() {
        if version.status == CONTAINER_GROUP_DEFINITION_STATUS_COPYING
            && version.ready_at.is_some_and(|due| now >= due)
        {
            version.status = CONTAINER_GROUP_DEFINITION_STATUS_READY.to_string();
            version.ready_at = None;
        }
    }
}

impl ComAmazonawsGameliftGameliftState {
    /// The container group definition version a `ContainerGroupDefinitionNameOrArn` and an
    /// explicit `VersionNumber` name, or `None` when this store holds no such version.
    ///
    /// `DescribeContainerGroupDefinition`'s own doc gives the selection: the latest version for
    /// "the container group definition name only, or ... an ARN value without a version
    /// number", and a particular one for "the container group definition name and a version
    /// number, or ... an ARN value that includes the version number". The explicit member is
    /// read first and the ARN's own version next, so either way of naming a version selects it.
    pub fn resolve_container_group_definition(
        &self,
        name_or_arn: &str,
        version_number: Option<i32>,
    ) -> Option<&ContainerGroupDefinitionRecord> {
        let (name, arn_version) = container_group_definition_selector(name_or_arn);
        let versions = self.container_group_definitions.get(name)?;
        match version_number.or(arn_version) {
            Some(version) => versions
                .iter()
                .find(|record| record.version_number == version),
            None => versions.iter().max_by_key(|record| record.version_number),
        }
    }

    /// How many container group definition versions this store holds, across every definition:
    /// what the account's quota bounds ([`MAX_CONTAINER_GROUP_DEFINITIONS_PER_ACCOUNT`]).
    pub fn container_group_definition_version_count(&self) -> usize {
        self.container_group_definitions
            .values()
            .map(Vec::len)
            .sum()
    }
}
