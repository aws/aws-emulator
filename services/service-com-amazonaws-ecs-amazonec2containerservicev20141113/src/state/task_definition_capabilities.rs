// SPDX-License-Identifier: CC0-1.0

//! The container-instance capabilities a task-definition revision requires, derived from
//! the stored revision and reported through `TaskDefinition$requiresAttributes` ("The
//! container instance attributes required by your task").
//!
//! EVERY revision requires the container-runtime API version its containers are CREATED
//! at, which is reported FIRST ([`container_create_api_version`]); beside it, every feature
//! a revision declares that only a container instance publishing a capability can serve
//! contributes that capability's attribute, and NOTHING a revision does not declare
//! contributes one — nothing is required of a revision for the CAPACITY it may be placed
//! on. Every other
//! `docker-remote-api.<version>` entry is derived from a field that the container runtime's
//! create call carries only from that version on. The
//! list is reported
//! in the order Amazon ECS derives it: the create version first, then the capabilities each
//! CONTAINER's own features need,
//! container by container and feature by feature, then the ones the revision
//! as a whole needs — its volumes', the namespaces its containers share, the task
//! role's, fault injection, the execution role's image pull, the
//! network stack its containers are created on and the Docker
//! remote-API version a container's probe and the startup-ordering feature are
//! served by last. A
//! capability two features need is reported ONCE, where it was first derived — and a
//! feature that needs the container runtime's API at a version another feature of the same
//! revision does not need carries its own entry, one per version a feature really needs.

use super::*;
use crate::ops::types::LinuxParameters;

/// The capability a container instance publishes when its agent can authenticate an image
/// pull against Amazon ECR, as the agent publishes it (Amazon ECS Developer Guide, the
/// `com.amazonaws.ecs.capability.ecr-auth` attribute): a revision whose containers run an
/// image a registry serves only to an authenticated principal
/// ([`needs_execution_role_to_pull`]) cannot be placed on an instance without it.
pub const ATTRIBUTE_ECR_AUTH: &str = "com.amazonaws.ecs.capability.ecr-auth";

/// The capability an agent publishes when it can make that pull AS the task execution role
/// (`ecs.capability.execution-role-ecr-pull`) — required by a revision that both runs such
/// an image and names the role the pull is made as
/// (`TaskDefinition$executionRoleArn`: "the task execution role that grants the Amazon ECS
/// container agent permission to make Amazon Web Services API calls on your behalf").
pub const ATTRIBUTE_EXECUTION_ROLE_ECR_PULL: &str = "ecs.capability.execution-role-ecr-pull";

/// The Docker remote-API version a container instance needs to give ONE container of a task a
/// NAME and the RESOLUTION it reaches other names through, as the agent publishes its API
/// versions (`com.amazonaws.ecs.capability.docker-remote-api.<version>`):
/// `ContainerDefinition$hostname`
/// "maps to `Hostname` in the docker container create command and the `--hostname` option to
/// docker run", `$dnsServers` maps to `Dns` and `$dnsSearchDomains` to `DnsSearch` in the same
/// command, so only an instance speaking an API that carries those options can run such a
/// container. RECORDED pairing — a revision whose container declares one of them carries this
/// version, and one that declares none carries it for no other reason.
pub const ATTRIBUTE_DOCKER_REMOTE_API_1_17: &str =
    "com.amazonaws.ecs.capability.docker-remote-api.1.17";

/// The Docker remote-API version that carries log-driver OPTIONS, as the agent publishes
/// its API versions (`com.amazonaws.ecs.capability.docker-remote-api.<version>`): a
/// container whose `logConfiguration` passes `options` to its driver needs an instance
/// speaking it, beside the version that carries the driver itself
/// ([`ATTRIBUTE_DOCKER_REMOTE_API_1_18`]).
pub const ATTRIBUTE_DOCKER_REMOTE_API_1_19: &str =
    "com.amazonaws.ecs.capability.docker-remote-api.1.19";

/// The Docker remote-API version that carries the NAMESPACED KERNEL PARAMETERS a container
/// is created with: `ContainerDefinition$systemControls` "maps to `Sysctls` in the docker
/// container create command and the `--sysctl` option to docker run". A container setting
/// any needs an instance speaking it, which is the version recorded revisions pair the
/// member with.
///
/// The same version carries the PROCESS namespace a whole task's containers are created to
/// share (`TaskDefinition$pidMode` "maps to `PidMode` in the docker container create
/// command"), so it is the version the containers of such a revision are CREATED at
/// ([`container_create_api_version`]) rather than an entry beside the create version — the
/// recorded pairing for that member.
pub const ATTRIBUTE_DOCKER_REMOTE_API_1_24: &str =
    "com.amazonaws.ecs.capability.docker-remote-api.1.24";

/// The Docker remote-API version that carries the IPC namespace a whole task's containers
/// are created to share: `TaskDefinition$ipcMode` "maps to `IpcMode` in the docker container
/// create command", whose modes — the namespace confined to the task, the instance's own, and
/// the private namespace `none` names — that runtime's create call serves only from this
/// version on, later than the process namespace of [`ATTRIBUTE_DOCKER_REMOTE_API_1_24`]. So a
/// revision setting one has its containers CREATED at this version
/// ([`container_create_api_version`]), the RECORDED pairing for the member: a revision that
/// sets the process namespace alone is created at the earlier version, and one that sets
/// neither at the earlier one still.
pub const ATTRIBUTE_DOCKER_REMOTE_API_1_32: &str =
    "com.amazonaws.ecs.capability.docker-remote-api.1.32";

/// The Docker remote-API version a container instance needs to CREATE a task's containers
/// at all, as the agent publishes its API versions
/// (`com.amazonaws.ecs.capability.docker-remote-api.<version>`) — the version every
/// recorded revision requires of the instance it is placed on, reported as the first entry
/// of its list ([`container_create_api_version`]).
///
/// The same version carries the create-call options a container's own host entries and a
/// task's driver-backed volumes are created with: `ContainerDefinition$extraHosts` "maps to
/// `ExtraHosts` in the docker container create command" and
/// `DockerVolumeConfiguration$driver` "maps to `Driver` in the docker container create
/// command", so neither asks for a version beyond the one its container is created at.
pub const ATTRIBUTE_DOCKER_REMOTE_API_1_21: &str =
    "com.amazonaws.ecs.capability.docker-remote-api.1.21";

/// The capability a container instance publishes when its agent can create a task's
/// containers in a SHARED process or IPC namespace (`ecs.capability.pid-ipc-namespace-
/// sharing`) — what `TaskDefinition$pidMode` ("The process namespace to use for the
/// containers in the task") and `TaskDefinition$ipcMode` ("The IPC resource namespace to
/// use for the containers in the task") ask for. Only an instance whose agent arranges
/// those namespaces can run such a revision, so either member contributes this capability,
/// beside the runtime API version the namespaces are set at
/// ([`ATTRIBUTE_DOCKER_REMOTE_API_1_24`], the version recorded revisions pair the two
/// members with).
pub const ATTRIBUTE_PID_IPC_NAMESPACE_SHARING: &str = "ecs.capability.pid-ipc-namespace-sharing";

/// The prefix of the capability a container instance publishes for ONE Docker volume
/// PLUGIN its agent can create volumes through, completed by the driver's own name
/// (`ecs.capability.docker-plugin.<driver>`): `DockerVolumeConfiguration$driver` is "the
/// Docker volume driver to use", whose value "must match the driver name provided by Docker
/// because it is used for TASK PLACEMENT" — which is this list's whole purpose, so a
/// revision declaring such a volume can only be placed on an instance publishing that
/// driver's capability.
pub const ATTRIBUTE_DOCKER_PLUGIN_PREFIX: &str = "ecs.capability.docker-plugin.";

/// The capability a container instance publishes when its agent can RESTART a container of a
/// task in place rather than replacing the task (`ecs.capability.container-restart-policy`) —
/// what `ContainerDefinition$restartPolicy` turns on ("When you enable a restart policy for a
/// container, Amazon ECS can restart the container if it exits, without needing to replace
/// the task"). Only an instance whose agent does that can run such a revision, so the member
/// contributes its capability exactly as every other agent-served feature of a container
/// does.
pub const ATTRIBUTE_CONTAINER_RESTART_POLICY: &str = "ecs.capability.container-restart-policy";

/// The capability a container instance publishes when its agent PROBES a container's own
/// health check and reports what it finds, as the agent publishes it
/// (`ecs.capability.container-health-check`). The `HealthCheck` doc: "The Amazon ECS
/// container agent only monitors and reports on the health checks specified in the task
/// definition" and "Container health checks require version `1.17.0` or greater of the
/// Amazon ECS container agent" — so only an instance whose agent publishes this can run a
/// container that declares one.
pub const ATTRIBUTE_CONTAINER_HEALTH_CHECK: &str = "ecs.capability.container-health-check";

/// The capability a container instance publishes when its agent can hold a container's
/// start or stop back for ANOTHER container of the same task
/// (`ecs.capability.container-ordering`) — what the startup-ordering members declare
/// ([`declares_startup_ordering`]). `ContainerDefinition$dependsOn`: "the container
/// instances require at least version 1.26.0 of the container agent to turn on container
/// dependencies", the same floor `startTimeout` and `stopTimeout` state, so the three
/// members need one capability between them.
pub const ATTRIBUTE_CONTAINER_ORDERING: &str = "ecs.capability.container-ordering";

/// The Docker remote-API version a container instance needs to hold a container's start or
/// stop back for another, beside [`ATTRIBUTE_CONTAINER_ORDERING`] — the agent version that
/// feature's own members require is far newer than the one a log configuration needs
/// ([`ATTRIBUTE_DOCKER_REMOTE_API_1_18`]), and this is the API version recorded Amazon ECS
/// responses pair it with.
///
/// The same version carries the PROBE a container is created with: `ContainerDefinition$healthCheck`
/// "maps to `HealthCheck` in the docker container create command", and the whole probe Amazon ECS
/// models — the grace period `HealthCheck$startPeriod` holds the first failure back for included —
/// is carried by the container runtime's API only from this version on. So a revision that declares
/// a probe for any of its containers requires it, as recorded revisions carrying one do.
pub const ATTRIBUTE_DOCKER_REMOTE_API_1_29: &str =
    "com.amazonaws.ecs.capability.docker-remote-api.1.29";

/// The Docker remote-API version that carries the two `linuxParameters` members the model
/// maps onto the mount options a container runtime grew together
/// ([`needs_tmpfs_or_shared_memory`]): `LinuxParameters$tmpfs` "maps to the `--tmpfs`
/// option to docker run" and `LinuxParameters$sharedMemorySize` "maps to the `--shm-size`
/// option to docker run", both of which that runtime's API serves from 1.22 on — so a
/// container declaring either needs an instance speaking at least that version.
pub const ATTRIBUTE_DOCKER_REMOTE_API_1_22: &str =
    "com.amazonaws.ecs.capability.docker-remote-api.1.22";

/// The capability a container instance publishes when its agent accepts fault-injection
/// requests from the containers of a task (`ecs.capability.fault-injection`) — what
/// `TaskDefinition$enableFaultInjection` turns on ("Enables fault injection and allows for
/// fault injection requests to be accepted from the task's containers"). Only an instance
/// whose agent serves that endpoint can run such a revision, so the feature contributes its
/// capability exactly as every other agent-served feature of a revision does.
pub const ATTRIBUTE_FAULT_INJECTION: &str = "ecs.capability.fault-injection";

/// The capability a container instance publishes when its agent can present a task's containers
/// with an AMAZON EFS FILE SYSTEM (`ecs.capability.efs`) — what an `efsVolumeConfiguration`
/// volume asks for ("This parameter is specified when you're using an Amazon Elastic File System
/// file system for task storage"): the agent is what mounts the file system for the task, so
/// only an instance publishing this can run a revision that declares such a volume.
pub const ATTRIBUTE_EFS: &str = "ecs.capability.efs";

/// The capability its agent publishes when it can set a mount up as more than a plain NFS mount —
/// with its data encrypted in transit, through an Amazon EFS access point
/// (`EFSAuthorizationConfig$accessPointId`) or as the task's own role
/// (`EFSAuthorizationConfig$iam`, "whether to use the Amazon ECS task role defined in a task
/// definition when mounting the Amazon EFS file system") — which is a second thing the agent has
/// to be able to do beside mounting the file system at all
/// ([`super::efs_mount_needs_authorization_support`]).
pub const ATTRIBUTE_EFS_AUTH: &str = "ecs.capability.efsAuth";

/// The Docker remote-API version a container instance needs to create a container over a volume
/// the agent mounted for the task, as the agent publishes its API versions
/// (`com.amazonaws.ecs.capability.docker-remote-api.<version>`). RECORDED pairing: a revision
/// declaring an `efsVolumeConfiguration` volume carries this version, and one declaring none
/// carries it for no other reason.
///
/// A Docker volume the agent provisions for the task is created through the same runtime's
/// VOLUME API (`DockerVolumeConfiguration$driverOpts` "maps to `DriverOpts` in the docker
/// create-volume command", `$labels` to "the `xxlabel` option to docker volume create"), which
/// that API grew in this version too, so a revision declaring a `dockerVolumeConfiguration`
/// volume carries it as well.
pub const ATTRIBUTE_DOCKER_REMOTE_API_1_25: &str =
    "com.amazonaws.ecs.capability.docker-remote-api.1.25";

/// The capability a container instance publishes when its agent can SHARE one GPU between the
/// containers that ask for it, through NVIDIA Multi-Process Service
/// (`ecs.capability.gpu-sharing-mps`) — the one strategy `ResourceRequirement$sharingStrategy`
/// models (`smithy_query(query="shape", shape="com.amazonaws.ecs#SharingStrategy")`:
/// `nvidiaMps`), which that member's own doc serves "with tasks that run on Amazon EC2 instances
/// or Amazon ECS Managed Instances". Only an instance whose agent runs that service can run
/// such a container ([`super::shares_a_gpu`]).
pub const ATTRIBUTE_GPU_SHARING_MPS: &str = "ecs.capability.gpu-sharing-mps";

/// The capability a container instance publishes when its agent can redirect a task's network
/// traffic through an APP MESH PROXY (`ecs.capability.aws-appmesh`) — what
/// `TaskDefinition$proxyConfiguration` asks for ("The configuration details for the App Mesh
/// proxy"), whose own doc states the agent and `ecs-init` versions a container instance needs
/// "to use a proxy configuration". Only an instance publishing it can run such a revision.
pub const ATTRIBUTE_APP_MESH: &str = "ecs.capability.aws-appmesh";

/// Whether `parameters` asks for either of the two mount features the Docker remote API
/// carries only from the version [`ATTRIBUTE_DOCKER_REMOTE_API_1_22`] names: a `tmpfs`
/// mount, or a size for the container's `/dev/shm` volume
/// (`LinuxParameters$sharedMemorySize`). An EMPTY `tmpfs` list mounts nothing, so it asks
/// for no such version, the same reading taken of every other list a feature is derived
/// from.
fn needs_tmpfs_or_shared_memory(parameters: &LinuxParameters) -> bool {
    parameters.shared_memory_size.is_some()
        || parameters
            .tmpfs
            .as_ref()
            .is_some_and(|mounts| !mounts.is_empty())
}

/// Whether `container` declares the ORDER its task's containers start and stop in: a
/// dependency on another container of the same task (`ContainerDefinition$dependsOn`), or
/// one of the two waits that dependency is resolved under — `startTimeout` ("Time duration
/// (in seconds) to wait before giving up on resolving dependencies for a container") and
/// `stopTimeout`. Each of the three documents the SAME container-agent floor, so one
/// capability answers for all three ([`ATTRIBUTE_CONTAINER_ORDERING`]).
pub(super) fn declares_startup_ordering(container: &ContainerDefinition) -> bool {
    container
        .depends_on
        .as_ref()
        .is_some_and(|dependencies| !dependencies.is_empty())
        || container.start_timeout.is_some()
        || container.stop_timeout.is_some()
}

/// Whether `value_from` names a Secrets Manager secret rather than a Systems Manager
/// parameter. The `Secret$valueFrom` doc: "the full ARN of the Secrets Manager secret or
/// the full ARN or name of the Systems Manager Parameter Store parameter", so the
/// service that holds it is the ARN's own service segment.
pub(super) fn is_secrets_manager_reference(value_from: &str) -> bool {
    value_from
        .split(':')
        .nth(2)
        .is_some_and(|service| service == "secretsmanager")
}

/// Append `name` to `out` unless the list already requires that capability: one attribute
/// is reported once, at the position the feature that first needed it put it.
fn require(out: &mut Vec<String>, name: String) {
    if !out.contains(&name) {
        out.push(name);
    }
}

/// The container-runtime API version the containers of `definition` are CREATED at: the
/// version `TaskDefinition$requiresAttributes` reports FIRST for every revision, since no
/// instance whose agent speaks an earlier API can create the task's containers at all.
///
/// [`ATTRIBUTE_DOCKER_REMOTE_API_1_21`] for a revision that leaves the namespaces its
/// containers are created in to the instance's runtime, and the version the namespace it
/// DOES set is carried by for one that sets them itself: the IPC namespace of
/// [`ATTRIBUTE_DOCKER_REMOTE_API_1_32`] (`TaskDefinition$ipcMode`) over the process
/// namespace of [`ATTRIBUTE_DOCKER_REMOTE_API_1_24`] (`$pidMode`), those being create-call
/// options the runtime's API carries only from those versions on — so such a revision is
/// created at that version rather than requiring the earlier one beside it. A member left
/// out or left BLANK sets no
/// namespace ("If no value is specified, then the IPC resource namespace sharing depends on
/// the Docker daemon setting on the container instance"), the reading every other member a
/// feature is derived from is given.
///
/// This is the ONE entry a revision requires without declaring a feature of its own; every
/// other entry stands for something the revision DECLARES, never for the CAPACITY it may be
/// placed on.
pub(super) fn container_create_api_version(definition: &TaskDefinitionRecord) -> &'static str {
    if stated(&definition.ipc_mode).is_some() {
        ATTRIBUTE_DOCKER_REMOTE_API_1_32
    } else if stated(&definition.pid_mode).is_some() {
        ATTRIBUTE_DOCKER_REMOTE_API_1_24
    } else {
        ATTRIBUTE_DOCKER_REMOTE_API_1_21
    }
}

/// The container-instance attributes ONE container of a revision requires, appended to
/// `out`. `has_execution_role` is whether the REVISION carries an `executionRoleArn`,
/// which some container features need beside themselves. See
/// [`TaskDefinitionRecord::requires_attributes`] for the rule.
pub(super) fn container_required_attributes(
    container: &ContainerDefinition,
    has_execution_role: bool,
    out: &mut Vec<String>,
) {
    // A container that SHARES a GPU with the other containers of its task needs the agent
    // capability that service is served by ([`ATTRIBUTE_GPU_SHARING_MPS`]). The sharing
    // STRATEGY is what asks for it ([`super::shares_a_gpu_requirement`]): a requirement that
    // names none has "exclusive use of each GPU that Amazon ECS assigns to it", which the agent
    // needs nothing extra for.
    if container
        .resource_requirements
        .iter()
        .flatten()
        .any(shares_a_gpu_requirement)
    {
        require(out, ATTRIBUTE_GPU_SHARING_MPS.to_string());
    }
    // A container the agent probes, and one whose start or stop waits on another
    // container of the task, each need the agent capability that feature is served by.
    if container.health_check.is_some() {
        require(out, ATTRIBUTE_CONTAINER_HEALTH_CHECK.to_string());
    }
    // A container given a NAME of its own, or the resolvers and search domains it reaches
    // the resolvers and search domains it reaches other names through, needs an instance
    // whose runtime API carries those options
    // ([`ATTRIBUTE_DOCKER_REMOTE_API_1_17`]). A blank name and an empty list each configure
    // nothing, the same reading every other member a feature is derived from is given (and
    // the one the registration's own rules take of them,
    // [`super::awsvpc_container_member_violation`]).
    if container
        .hostname
        .as_deref()
        .map(str::trim)
        .is_some_and(|hostname| !hostname.is_empty())
        || container
            .dns_servers
            .as_ref()
            .is_some_and(|servers| !servers.is_empty())
        || container
            .dns_search_domains
            .as_ref()
            .is_some_and(|domains| !domains.is_empty())
    {
        require(out, ATTRIBUTE_DOCKER_REMOTE_API_1_17.to_string());
    }
    if declares_startup_ordering(container) {
        require(out, ATTRIBUTE_CONTAINER_ORDERING.to_string());
    }
    // A container created with host entries of its own is created with an option the same
    // API version carries ([`ATTRIBUTE_DOCKER_REMOTE_API_1_21`]), so it needs no version
    // beyond the one its container is created at.
    // A container the agent may RESTART in place needs the capability that feature is served
    // by ([`ATTRIBUTE_CONTAINER_RESTART_POLICY`]). The policy's PRESENCE is what asks for it:
    // a stored revision carries the policy's values whether or not `enabled` turns the
    // restarts on, and an instance without the capability could serve neither.
    if container.restart_policy.is_some() {
        require(out, ATTRIBUTE_CONTAINER_RESTART_POLICY.to_string());
    }
    // A container that asks for a tmpfs mount or a `/dev/shm` of its own needs an instance
    // speaking the API version those mounts arrived in
    // ([`ATTRIBUTE_DOCKER_REMOTE_API_1_22`]).
    if container
        .linux_parameters
        .as_ref()
        .is_some_and(needs_tmpfs_or_shared_memory)
    {
        require(out, ATTRIBUTE_DOCKER_REMOTE_API_1_22.to_string());
    }
    // The namespaced kernel parameters the agent sets in the container it creates need the
    // API version that carries them ([`ATTRIBUTE_DOCKER_REMOTE_API_1_24`]). An EMPTY list
    // configures nothing, the reading every other list a feature is derived from takes.
    if container
        .system_controls
        .as_ref()
        .is_some_and(|controls| !controls.is_empty())
    {
        require(out, ATTRIBUTE_DOCKER_REMOTE_API_1_24.to_string());
    }
    if let Some(logging) = container.log_configuration.as_ref() {
        // The DRIVER the container names is the first capability its log configuration
        // needs; the credentials that driver ships logs under come next where the revision
        // names an execution role; passing the driver its own `options` needs the Docker
        // remote-API version that carries those ([`ATTRIBUTE_DOCKER_REMOTE_API_1_19`]), so a
        // container that names a driver and nothing else needs no such version; and
        // configuring a log driver at all needs the version that carries a log
        // configuration, which the container's own features derive last
        // ([`ATTRIBUTE_DOCKER_REMOTE_API_1_18`]).
        require(
            out,
            format!("{ATTRIBUTE_LOGGING_DRIVER_PREFIX}{}", logging.log_driver),
        );
        if has_execution_role && logging.log_driver == LOG_DRIVER_AWSLOGS {
            require(out, ATTRIBUTE_EXECUTION_ROLE_AWSLOGS.to_string());
        }
        if logging
            .options
            .as_ref()
            .is_some_and(|options| !options.is_empty())
        {
            require(out, ATTRIBUTE_DOCKER_REMOTE_API_1_19.to_string());
        }
        require(out, ATTRIBUTE_DOCKER_REMOTE_API_1_18.to_string());
        for secret in logging.secret_options.iter().flatten() {
            require(
                out,
                if is_secrets_manager_reference(&secret.value_from) {
                    ATTRIBUTE_SECRETS_ASM_LOG_DRIVER
                } else {
                    ATTRIBUTE_SECRETS_SSM_LOG_DRIVER
                }
                .to_string(),
            );
        }
    }
    // An image a registry serves only to an authenticated principal is fetched with
    // credentials the agent has to obtain for it, which is its own capability.
    if container
        .image
        .as_deref()
        .is_some_and(|image| needs_execution_role_to_pull(::std::iter::once(image)))
    {
        require(out, ATTRIBUTE_ECR_AUTH.to_string());
    }
    for secret in container.secrets.iter().flatten() {
        require(
            out,
            if is_secrets_manager_reference(&secret.value_from) {
                ATTRIBUTE_SECRETS_ASM_ENVIRONMENT
            } else {
                ATTRIBUTE_SECRETS_SSM_ENVIRONMENT
            }
            .to_string(),
        );
    }
    for file in container.environment_files.iter().flatten() {
        if file.r#type.eq_ignore_ascii_case("s3") {
            require(out, ATTRIBUTE_ENV_FILES_S3.to_string());
        }
    }
    if container.privileged == Some(true) {
        require(out, ATTRIBUTE_PRIVILEGED_CONTAINER.to_string());
    }
    if let Some(firelens) = container.firelens_configuration.as_ref() {
        require(out, format!("{ATTRIBUTE_FIRELENS_PREFIX}{}", firelens.r#type));
    }
}

impl TaskDefinitionRecord {
    /// The container-instance attributes a task of this revision requires —
    /// `TaskDefinition$requiresAttributes`: "The container instance attributes required
    /// by your task."
    ///
    /// DERIVED from the stored revision: the container-runtime API version its containers
    /// are CREATED at comes first ([`container_create_api_version`]), and beside it every
    /// feature the revision declares that only a container
    /// instance publishing a capability can serve contributes that capability's
    /// attribute — a container's `logConfiguration` needs the Docker remote-API version
    /// that carries one, the attribute of the driver it names, the version that carries
    /// driver `options` when it passes any ([`ATTRIBUTE_DOCKER_REMOTE_API_1_19`]) and,
    /// for the `awslogs` driver on a revision that also carries an `executionRoleArn`,
    /// [`ATTRIBUTE_EXECUTION_ROLE_AWSLOGS`]; an image no registry serves unauthenticated
    /// needs [`ATTRIBUTE_ECR_AUTH`]; a `secrets` or `secretOptions` reference needs the
    /// attribute of the secret store it names; an S3 `environmentFiles` entry needs
    /// [`ATTRIBUTE_ENV_FILES_S3`]; a privileged container needs
    /// [`ATTRIBUTE_PRIVILEGED_CONTAINER`]; a `firelensConfiguration` needs the log-router
    /// capability of the router kind it names ([`ATTRIBUTE_FIRELENS_PREFIX`]); a container given
    /// a `hostname` of its own needs the runtime API version that carries that option
    /// ([`ATTRIBUTE_DOCKER_REMOTE_API_1_17`]); a container that SHARES a GPU with the other
    /// containers of its task needs [`ATTRIBUTE_GPU_SHARING_MPS`]; a volume mounting an Amazon
    /// EFS file system needs [`ATTRIBUTE_EFS`], the runtime API version such a mount is made at
    /// ([`ATTRIBUTE_DOCKER_REMOTE_API_1_25`]) and, where the agent has to set that mount up as
    /// more than a plain NFS mount ([`super::efs_mount_needs_authorization_support`]),
    /// [`ATTRIBUTE_EFS_AUTH`]; a DOCKER volume needs the runtime API version the agent
    /// creates one through ([`ATTRIBUTE_DOCKER_REMOTE_API_1_25`]) and, where it names a
    /// driver, that plugin's own capability ([`ATTRIBUTE_DOCKER_PLUGIN_PREFIX`]); a
    /// `pidMode` or an `ipcMode` needs
    /// [`ATTRIBUTE_PID_IPC_NAMESPACE_SHARING`], those namespaces being set at the version
    /// such a revision's containers are created at; a `proxyConfiguration`
    /// needs [`ATTRIBUTE_APP_MESH`] and the runtime API version the proxy's own user is set at;
    /// a
    /// `linuxParameters` that mounts a `tmpfs` or sizes the container's `/dev/shm` needs
    /// the API version those mounts arrived in ([`ATTRIBUTE_DOCKER_REMOTE_API_1_22`]); a
    /// `taskRoleArn` needs [`ATTRIBUTE_TASK_IAM_ROLE`]; a container the agent PROBES
    /// (`healthCheck`) needs [`ATTRIBUTE_CONTAINER_HEALTH_CHECK`] and the runtime API version
    /// that carries the probe it is created with ([`ATTRIBUTE_DOCKER_REMOTE_API_1_29`]); one
    /// whose start or stop
    /// waits on another container of the task ([`declares_startup_ordering`]) needs
    /// [`ATTRIBUTE_CONTAINER_ORDERING`] and the same version that feature is
    /// served by; a revision whose containers accept
    /// fault-injection requests (`enableFaultInjection`) needs
    /// [`ATTRIBUTE_FAULT_INJECTION`]; such an image TOGETHER with an
    /// `executionRoleArn` needs [`ATTRIBUTE_EXECUTION_ROLE_ECR_PULL`], the pull made as
    /// that role; and a task on the EC2 network stack (`awsvpc`
    /// or `host`) needs the runtime API version that stack is
    /// served at ([`ATTRIBUTE_DOCKER_REMOTE_API_1_18`]), with
    /// [`ATTRIBUTE_TASK_ENI`] beside it where the task is allocated an interface of its own.
    /// EVERY other entry stands for something the revision DECLARES: nothing is required of it
    /// for the CAPACITY it may be placed on, so a revision whose fields need no capability
    /// reads back with the create version alone however it is placed. Every other
    /// container-runtime API version is derived only from a FIELD the runtime's
    /// create call carries at that version (the kernel parameters of
    /// [`ATTRIBUTE_DOCKER_REMOTE_API_1_24`], the mounts of
    /// [`ATTRIBUTE_DOCKER_REMOTE_API_1_22`], and so on).
    /// Each name is FIXED text
    /// completed only by the feature it is derived from, never by the account, the family
    /// or the revision. The names are the Amazon ECS container-agent capabilities, which
    /// is what an instance registers them as, so
    /// `ListAttributes`/`DescribeContainerInstances` and this list speak the same
    /// vocabulary.
    ///
    /// Reported in the order the derivation takes them (see the module docs) and
    /// deduplicated, so a revision reads back one entry per capability, and one Docker
    /// remote-API entry per API VERSION a feature of it needs.
    pub fn requires_attributes(&self) -> Option<Vec<Attribute>> {
        let mut names = Vec::new();
        // The version the revision's containers are CREATED at comes first: no instance whose
        // agent speaks an earlier API can create them at all
        // ([`container_create_api_version`]).
        require(&mut names, container_create_api_version(self).to_string());
        let has_execution_role = self.execution_role_arn.is_some();
        for container in &self.container_definitions {
            container_required_attributes(container, has_execution_role, &mut names);
        }
        // The attributes a revision requires are the ones its containers' and its own
        // features need: nothing is required of a revision for the CAPACITY it may be placed
        // on, so no entry is added here for being run on a container instance at all.
        // The VOLUMES come first of those: an Amazon EFS file system is mounted for the task by
        // the agent itself ([`ATTRIBUTE_EFS`]), a mount the agent has to set up as more than a
        // plain NFS mount — encrypted in transit, through an access point or made as the task's
        // own role — needs the capability that serves one beside it ([`ATTRIBUTE_EFS_AUTH`]), and
        // the container created over such a volume needs an
        // instance speaking the runtime API version that mount is made at
        // ([`ATTRIBUTE_DOCKER_REMOTE_API_1_25`]) — in the order a recorded revision carries
        // them. Volume by volume, in the order the revision declares them, so a revision
        // mounting more than one kind requires what each of them needs. A volume that is a
        // plain bind mount of a host path, or one configured at launch, asks the agent for
        // nothing of the sort.
        for volume in &self.volumes {
            if let Some(configuration) = volume.efs_volume_configuration.as_ref() {
                if efs_mount_needs_authorization_support(configuration) {
                    require(&mut names, ATTRIBUTE_EFS_AUTH.to_string());
                }
                require(&mut names, ATTRIBUTE_EFS.to_string());
                require(&mut names, ATTRIBUTE_DOCKER_REMOTE_API_1_25.to_string());
            }
            // A DOCKER volume is provisioned for the task by the agent through the container
            // runtime's own volume API: the DRIVER it is created through is a create-call
            // option of the version [`ATTRIBUTE_DOCKER_REMOTE_API_1_21`] names, the driver
            // itself is a PLUGIN only an instance publishing that plugin's capability can
            // create a volume through ([`ATTRIBUTE_DOCKER_PLUGIN_PREFIX`]), and the volume
            // API the agent creates it with is served from
            // [`ATTRIBUTE_DOCKER_REMOTE_API_1_25`] on. A volume naming NO driver is created
            // through no plugin, so it needs neither the driver option nor a plugin's
            // capability.
            if let Some(configuration) = volume.docker_volume_configuration.as_ref() {
                if let Some(driver) = stated(&configuration.driver) {
                    require(&mut names, format!("{ATTRIBUTE_DOCKER_PLUGIN_PREFIX}{driver}"));
                }
                require(&mut names, ATTRIBUTE_DOCKER_REMOTE_API_1_25.to_string());
            }
        }
        // The process and IPC namespaces a task's containers are created in are arranged by
        // the agent, which is a capability of its own beside the API version those namespaces
        // are set at (the version such a revision's containers are created at,
        // [`container_create_api_version`]): a revision that names either mode needs it, and
        // one that names neither leaves each container in the namespace the instance's
        // runtime gives it by default, which asks for nothing.
        if stated(&self.pid_mode).is_some() || stated(&self.ipc_mode).is_some() {
            require(&mut names, ATTRIBUTE_PID_IPC_NAMESPACE_SHARING.to_string());
        }
        // A revision that names a TASK role has the agent serve that role's credentials to
        // its containers, which is its own capability ([`ATTRIBUTE_TASK_IAM_ROLE`]) — so a
        // revision that names none requires nothing of the kind.
        if self.task_role_arn.is_some() {
            require(&mut names, ATTRIBUTE_TASK_IAM_ROLE.to_string());
        }
        // A revision whose containers may be sent fault-injection requests needs the agent
        // capability that serves them ([`ATTRIBUTE_FAULT_INJECTION`]). A revision that
        // leaves the feature off needs nothing of the kind ("The default value is `false`").
        if self.enable_fault_injection == Some(true) {
            require(&mut names, ATTRIBUTE_FAULT_INJECTION.to_string());
        }
        // The pull of such an image is made AS the execution role where the revision names
        // one, which is a capability of its own beside authenticating the pull at all.
        if has_execution_role && self.pull_needs_authentication() {
            require(&mut names, ATTRIBUTE_EXECUTION_ROLE_ECR_PULL.to_string());
        }
        // The network stack a task's containers are created on is the one feature of the
        // MODE itself: a task on the EC2 network stack needs the API version that stack is
        // served at, and one allocated an interface of its OWN needs the agent capability
        // that attaches it too — in that order, as a recorded list carries them. The
        // virtualized stack the other modes give a task asks for nothing beyond the
        // container-create version every revision requires above.
        if self.runs_on_ec2_network_stack() {
            require(&mut names, ATTRIBUTE_DOCKER_REMOTE_API_1_18.to_string());
            if self.runs_awsvpc() {
                require(&mut names, ATTRIBUTE_TASK_ENI.to_string());
            }
        }
        // A revision whose task has its network traffic redirected through an App Mesh proxy
        // needs the agent capability that configures one, behind the runtime API version the
        // containers of such a task are created at: the proxy "ignores its own traffic" by the
        // user id of its container (`ProxyConfiguration$properties`' `IgnoredUID` is "the user
        // ID (UID) of the proxy container as defined by the `user` parameter in a container
        // definition"), an option the container runtime's create call carries from the version
        // [`ATTRIBUTE_DOCKER_REMOTE_API_1_17`] names. A revision carrying no proxy
        // configuration needs neither.
        if self.proxy_configuration.is_some() {
            require(&mut names, ATTRIBUTE_DOCKER_REMOTE_API_1_17.to_string());
            require(&mut names, ATTRIBUTE_APP_MESH.to_string());
        }
        // The Docker remote-API version the startup-ordering feature and a container's own
        // probe are served by is derived LAST, after the task-level attributes, as a recorded
        // list carries it: a revision that declares either carries ONE such entry, wherever in
        // its container list the feature sits.
        if self.container_definitions.iter().any(|container| {
            declares_startup_ordering(container) || container.health_check.is_some()
        }) {
            require(&mut names, ATTRIBUTE_DOCKER_REMOTE_API_1_29.to_string());
        }
        // A revision none of whose fields needs a capability still requires the
        // container-create version above, and reads back with that one entry.
        Some(
            names
                .into_iter()
                .map(|name| Attribute {
                    name,
                    ..Attribute::default()
                })
                .collect(),
        )
    }

    /// Whether an image this revision's containers run is one a registry serves only to an
    /// authenticated principal ([`needs_execution_role_to_pull`]), whichever role the
    /// revision names for the pull.
    ///
    /// The one question two of this revision's derived answers put: WHICH capabilities the
    /// pull needs ([`TaskDefinitionRecord::requires_attributes`]) and whether a launch type
    /// with no container instance to fall back on can run the revision at all
    /// ([`TaskDefinitionRecord::pull_needs_execution_role`]).
    pub fn pull_needs_authentication(&self) -> bool {
        needs_execution_role_to_pull(
            self.container_definitions
                .iter()
                .filter_map(|container| container.image.as_deref()),
        )
    }
}
