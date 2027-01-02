// SPDX-License-Identifier: CC0-1.0

//! @op CreateCluster
//!
//! Mints and persists a cluster: a fresh lowercase-ULID `identifier`, the ARN
//! derived from it and the request's region, the connection endpoint this
//! emulator is served at (`state::cluster_endpoint`), `CREATING` with the clock
//! owing it the status its configuration settles into — `ACTIVE` for a
//! single-Region cluster, and `PENDING_SETUP` for one created with a
//! `multiRegionProperties` configuration — whether it names a witness Region or
//! peer clusters or only switches the cluster on with `multiRegionEnabled` —
//! whose peering is not established on
//! both sides yet — and the `tags` / `kmsEncryptionKey` / `multiRegionProperties`
//! / `policy` / `metricGroups` the caller supplied. A repeated `clientToken` with the same
//! parameters mints no second cluster and answers with the RESULT the first call
//! produced — the status it reported and the configuration it reported, not the
//! ones the clock and a later `UpdateCluster` have left on the cluster since;
//! the same token with different parameters is refused as a conflict. A token is
//! recognised only at the endpoint that recorded it
//! (`crate::state::TokenLedger`), so the same token presented to another
//! Region's endpoint names no earlier request there and mints a cluster of that
//! endpoint's own Region.
//! A `multiRegionProperties.witnessRegion` naming the request's OWN Region — the
//! Region the minted cluster belongs to — is refused with `ValidationException`
//! (400) and nothing is created, as is a `multiRegionProperties.clusters` naming
//! more peers than `state::MAX_MULTI_REGION_PEERS`, as is a `multiRegionProperties`
//! that configures nothing at all and one whose `multiRegionEnabled` is false
//! beside a witness Region or a peer cluster
//! (`state::validate_multi_region_configuration`, the check `UpdateCluster`
//! applies to the same member), and so is a `policy` that is
//! not a JSON policy document or — unless `bypassPolicyLockoutSafetyCheck` is set
//! — one that would leave nobody able to replace it
//! (`state::validate_cluster_policy`, the check `PutClusterPolicy` applies to the
//! same document) — or one granting to an identity this account's IAM does not hold
//! (`state::unresolved_policy_principal`, the same), and so is a `kmsEncryptionKey`
//! naming a key KMS holds none of (`state::kms_key`, the check `UpdateCluster`
//! applies to the same member), and so is a `metricGroups` naming one metric group
//! twice (`state::duplicated_metric_group`, the check `UpdateCluster` applies to the
//! same member).
//!
//! A request that names a `source` creates the cluster FROM another cluster's data
//! at a point in time: the cluster it names — by id or by ARN, live or deleted with
//! its recovery window still open — is resolved against the store, one this service
//! holds none of is `ResourceNotFoundException` (404), and the cluster that IS held
//! has its database COPIED by the engine's own backup, the new cluster's endpoint
//! being served over that copy (`state::cluster_restore`), so it holds the source's
//! tables and rows. The created cluster reports that source for the rest of its
//! life (`state::reported_source`) and takes the source's `recoveryPeriodInDays`
//! when the request names none of its own (`state::created_recovery_period`); while
//! the clock still owes it the status its restore settles into, `GetCluster` reports
//! how far through that restore it is. A point in time OUTSIDE the source cluster's
//! recovery window is not a refusal: the cluster is created and the clock settles it
//! into `FAILED`, carrying the reason code for exactly that case
//! (`state::STATUS_REASON_SOURCE_TIME_OUT_OF_RANGE`), which is the one status a
//! cluster reports a `statusReason` with. Such a cluster also runs the SOURCE
//! cluster's major version, the request being unable to name one of its own.
//!
//! A request may also name the cluster's EARLY-ACCESS options — the `ephemeral`
//! lifetime after which Aurora DSQL deletes the cluster automatically, the
//! `earlyAccess` features to enable on it and the major `versions` to create it on.
//! The three are interlocked, each stating conditions that weigh it against the
//! others, against the cluster's Region count and against its recovery period, and a
//! request contradicting one of them is refused with `ValidationException` (400) with
//! nothing created (`state::requested_early_access`, which also reads the lifetime's
//! span). The cluster holds what the request asked for, every read reports it, and
//! the clock — not a later caller, and whatever the cluster's deletion protection
//! says, since that refuses a CALL — starts the deletion of an ephemeral cluster at
//! the instant its lifetime runs out
//! (`state::ComAmazonawsDsqlDsqlState::start_cluster_deletion`).
//!
//! ## Shape of an operation
//!
//! Each operation is a struct that owns the shared engine and implements
//! [`smithy_server_runtime::Operation`]. The framework constructs one per service via
//! `CreateCluster::new(engine)` and drives it through the centralized request walk:
//! deserialize → validate → `handle` → serialize. You write ONLY the `handle` body.
//!
//! ## Reaching this service's state
//!
//! The engine is held on `self` (constructor-injected), NOT passed per request — so
//! engine access is guaranteed by the time any request runs. Reach the store through
//! [`crate::state::service_state`] and read and write it through the guard it hands back:
//!
//! ```ignore
//!     let state = crate::state::service_state(&*self.engine)
//!         .ok_or(/* a modelled server error */)?;
//!     state.lock().your_field = /* ... */;
//! ```
//!
//! `ctx` ([`smithy_server_runtime::OperationContext`]) carries request metadata only —
//! headers, URI, method, and anything middleware placed in `ctx.parts().extensions`.
//! The engine is NOT reached through `ctx`.
//!
//! @generated by the emulator core scaffold op-stub generator.
//! Shared types live in `super::types`; the error channel in `crate::scaffolded`.
//!
//! ---
//!
//! # Modeled contract for `CreateCluster`
//!
//! What AWS documents for this operation, from this service's Smithy model. HTML is
//! stripped and long entries are clipped at ` …`. For the FULL text of any one item,
//! ask the model rather than reading the raw JSON:
//!
//! ```text
//! smithy_query(query="doc",shape="<Shape>",member="<Member>",model_path="services/service-com-amazonaws-dsql-dsql/smithy-model/com-amazonaws-dsql-dsql.json")
//! ```
//!
//! The CreateCluster API allows you to create both single-Region clusters and multi-Region
//! clusters. With the addition of the multiRegionProperties parameter, you can create a
//! cluster with witness Region support and establish peer relationships with clusters in
//! other Regions during creation. Creating multi-Region clusters requires additional IAM
//! permissions beyond those needed for single-Region clusters, as detailed in the Required
//! permissions section below. Required permissions dsql:CreateCluster Required to create a
//! cluster. Resources: arn:aws:dsql:region:account-id:cluster/* dsql:TagResource Permission
//! to add tags to a resource. Resources: arn:aws:dsql:region:account-id:cluster/*
//! dsql:PutMultiRegionProperties Permission to configure multi-Region properties for a
//! cluster. Resources: arn:aws:dsql:region:account-id:cluster/* dsql:AddPeerCluster When
//! specifying multiRegionProperties.clusters, permission to add peer clusters. Resources:
//! Local cluster: arn:aws:dsql:region:account-id:cluster/* Each peer cluster: exact ARN of
//! each specified peer cluster dsql:PutWitnessRegion When specifying
//! multiRegionProperties.witnessRegion, permission to set a witness Region. This permission
//! is checked both in the cluster Region and in the witness Region. Resources:
//! arn:aws:dsql:region:account-id:cluster/* Condition Keys: dsql:WitnessRegion (matching
//! the specified witness region) The witness Region specified in
//! multiRegionProperties.witnessRegion cannot be the same as the cluster's Region.
//!
//! ## Input
//!
//! * `bypassPolicyLockoutSafetyCheck` (BypassPolicyLockoutSafetyCheck, default false)
//!   **required** — An optional field that controls whether to bypass the lockout prevention
//!   check. When set to true, this parameter allows you to apply a policy that might lock you
//!   out of the cluster. Use with caution.
//! * `clientToken` (ClientToken, len 1..128, pattern ^[!-~]+$, @idempotencyToken) — A unique,
//!   case-sensitive identifier that you provide to ensure the idempotency of the request.
//!   Idempotency ensures that an API request completes only once. With an idempotent request,
//!   if the original request completes successfully, the subsequent retries with the same
//!   client token return the result from the original successful request and they have no
//!   additional effect. If you don't specify a client token, the Amazon Web Services SDK
//!   automatically generates one.
//! * `deletionProtectionEnabled` (DeletionProtectionEnabled, default true) **required** — If
//!   enabled, you can't delete your cluster. You must first disable this property before you
//!   can delete your cluster.
//! * `kmsEncryptionKey` (KmsEncryptionKey, len 1..2048, pattern ^[a-zA-Z0-9:/_-]+$) — The KMS
//!   key that encrypts and protects the data on your cluster. You can specify the ARN, ID, or
//!   alias of an existing key or have Amazon Web Services create a default key for you.
//! * `multiRegionProperties` (MultiRegionProperties) — The configuration settings when
//!   creating a multi-Region cluster, including the witness region and linked cluster
//!   properties.
//! * `policy` (PolicyDocument, len 1..20480) — An optional resource-based policy document in
//!   JSON format that defines access permissions for the cluster.
//! * `tags` (TagMap, len 0..200) — A map of key and value pairs to use to tag your cluster.
//!
//! ## Output
//!
//! * `arn` (ClusterArn, pattern
//!   ^arn:aws(-[^:]+)?:dsql:[a-z0-9-]{1,20}:[0-9]{12}:cluster/[a-z0-9]{26}$) **required** —
//!   The ARN of the created cluster.
//! * `creationTime` (ClusterCreationTime) **required** — The time of when created the
//!   cluster.
//! * `deletionProtectionEnabled` (DeletionProtectionEnabled) **required** — Whether deletion
//!   protection is enabled on this cluster.
//! * `encryptionDetails` (EncryptionDetails) — The encryption configuration for the cluster
//!   that was specified during the creation process, including the KMS key identifier and
//!   encryption state.
//! * `endpoint` (Endpoint, pattern ^[a-zA-Z0-9.-]+$) — The connection endpoint for the
//!   created cluster.
//! * `identifier` (ClusterId, pattern ^[a-z0-9]{26}$) **required** — The ID of the created
//!   cluster.
//! * `multiRegionProperties` (MultiRegionProperties) — The multi-Region cluster configuration
//!   details that were set during cluster creation
//! * `status` (ClusterStatus, one of: ACTIVE | CREATING | DELETED | DELETING | FAILED | IDLE
//!   | INACTIVE | PENDING_DELETE | PENDING_SETUP | UPDATING) **required** — The status of the
//!   created cluster.
//!
//! ## Errors
//!
//! * `ConflictException` (HTTP 409) — The submitted action has conflicts.
//! * `ResourceNotFoundException` (HTTP 404) — The resource could not be found.
//! * `ServiceQuotaExceededException` (HTTP 402) — The service limit was exceeded.
//! * `ValidationException` (HTTP 400) — The input failed to satisfy the constraints specified
//!   by an Amazon Web Services service.

#[allow(unused_imports)]
use super::types::*;

// `#[operation_error]` below expands to an invocation of the LOCAL declarative
// `smithy!` macro, which this line is what emits into the module. Without it the
// expansion fails with `cannot find macro 'smithy' in this scope` and the
// `CreateClusterError` enum is never produced.
smithy_macros::smithy_model!("smithy-model/com-amazonaws-dsql-dsql.json");

// The operation's MODELED errors. `#[operation_error]` accepts only variants the
// model declares for this operation, so the scaffold's `NotImplemented` cannot live
// here — hence the `CreateClusterError` alias below. An operation that models no errors
// generates an UNINHABITED enum here, which is correct and expected: there is nothing
// to construct until the model says otherwise.
// The operation's MODELED errors, plus the service-common `InternalServerException`
// widened in with `extra_errors`: the service declares it for every operation (its
// `common_errors` are AccessDenied / InternalServer / Throttling / Validation), but the
// per-operation list the macro checks against does not repeat it.
#[smithy_macros::operation_error(
    "com.amazonaws.dsql#CreateCluster",
    extra_errors = ["InternalServerException"]
)]
#[derive(Debug)]
pub enum CreateClusterErrorModeled {
    ConflictException(ConflictException),
    ResourceNotFoundException(ResourceNotFoundException),
    ServiceQuotaExceededException(ServiceQuotaExceededException),
    ValidationException(ValidationException),
    InternalServerException(InternalServerException),
}

/// This operation's error channel, as the generated `impl Operation` names it
/// (`crate::ops::create_cluster::CreateClusterError`). Wrapping the modeled enum is what
/// lets a scaffolded operation answer 501 for one whose model declares no errors at all.
pub type CreateClusterError = crate::scaffolded::Scaffolded<CreateClusterErrorModeled>;

/// Lets `?` and `.into()` lift a modeled failure into the error channel, so an
/// implemented handler writes `Err(SomeModeledError.into())` rather than naming the
/// wrapper variant. See `crate::scaffolded` for how to drop the wrapper entirely once
/// this operation is implemented.
impl From<CreateClusterErrorModeled> for CreateClusterError {
    fn from(modeled: CreateClusterErrorModeled) -> Self {
        crate::scaffolded::Scaffolded::Modeled(modeled)
    }
}

/// The `CreateCluster` operation.
///
/// Owns the shared engine (the constructor seam) and implements
/// [`smithy_server_runtime::Operation`]. Generic over the engine type `Eng`, so this
/// crate names no concrete engine type: a migrated service that needs state picks a
/// concrete engine where it mounts the service, not here.
pub struct CreateCluster<Eng> {
    engine: ::std::sync::Arc<Eng>,
}

impl<Eng> CreateCluster<Eng> {
    /// Construct the operation from the shared engine. INFALLIBLE — the engine is a
    /// construction-time dependency, so engine access is guaranteed by the time any
    /// request runs. Called by the generated `EmulatedService::new(engine)` constructor.
    pub fn new(engine: ::std::sync::Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: ::std::marker::Send + ::std::marker::Sync + 'static> smithy_server_runtime::Operation
    for CreateCluster<Eng>
{
    type Input = CreateClusterInput;
    type Output = CreateClusterOutput;
    type Error = CreateClusterError;

    const NAME: &'static str = "CreateCluster";
    const INPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::CREATE_CLUSTER_INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static ::aws_smithy_schema::Schema = super::types::CREATE_CLUSTER_OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = 200u16;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &smithy_server_runtime::OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        let Some(state) = crate::state::service_state(&*self.engine) else {
            return Err(CreateClusterErrorModeled::InternalServerException(
                InternalServerException {
                    message: "the dsql cluster store is unavailable".to_string(),
                    retry_after_seconds: None,
                },
            )
            .into());
        };

        let region = crate::state::request_region(ctx);
        let now = std::time::SystemTime::now();

        // The key this cluster's data would be encrypted under has to BE a key: the
        // member admits an ARN, an id or an alias and none of those says whether a key
        // exists, so the value is resolved against KMS — the component that owns keys —
        // before any cluster is minted (`crate::state::kms_key`). Reached with no store
        // guard held, like the policy-principal resolution below.
        if let Some(kms_encryption_key) = input.kms_encryption_key.as_deref() {
            if let Some(invalid) = crate::state::kms_key::unresolved_encryption_key(
                ctx,
                &region,
                kms_encryption_key,
            )
            .await
            {
                return Err(CreateClusterErrorModeled::ValidationException(invalid).into());
            }
        }

        // The request's own members are read against the store while it is held; the
        // store is RELEASED again before the document's principals are resolved
        // below, which is a call out to this account's IAM.
        let (identifier, arn, vpc_endpoint_service_suffix, restore, early_access) = {
            let mut state = state.lock();
            state.settle(now);

            // A multi-Region configuration's WITNESS Region cannot be the cluster's own
            // Region (this operation's documented constraint), and the cluster this call
            // mints belongs to the request's Region — so a request naming that Region as
            // the witness is refused with the modelled 400 and nothing is created, ahead
            // of the idempotency ledger and the quota check, which decide what to do with
            // a request whose input is valid in the first place.
            if let Err(invalid) = crate::state::validate_witness_region(
                input.multi_region_properties.as_ref(),
                &region,
            ) {
                return Err(CreateClusterErrorModeled::ValidationException(invalid).into());
            }

            // The peer clusters a configuration names are held on the cluster record
            // and walked whenever a peering is resolved, so the member is bounded:
            // a configuration naming more peers than one multi-Region cluster is
            // formed from is refused before any cluster is minted.
            if let Err(invalid) =
                crate::state::validate_multi_region_peers(input.multi_region_properties.as_ref())
            {
                return Err(CreateClusterErrorModeled::ValidationException(invalid).into());
            }

            // The configuration's own switch: a `multiRegionProperties` that
            // configures nothing at all, and one that asks for a single-Region
            // cluster while naming the parts of a multi-Region one, are refused
            // with the modelled 400 and nothing is created
            // (`crate::state::validate_multi_region_configuration`, the check
            // `UpdateCluster` applies to the same member).
            if let Err(invalid) = crate::state::validate_multi_region_configuration(
                input.multi_region_properties.as_ref(),
                crate::state::MultiRegionWrite::Create,
            ) {
                return Err(CreateClusterErrorModeled::ValidationException(invalid).into());
            }

            // The `tags` a create carries are written exactly as `TagResource` writes
            // them, so they are held to the same rule: a key or value outside the
            // constraints `TagKey` and `TagValue` declare is not a tag this service
            // can hold, and a key under the prefix AWS reserves for its own tags is
            // not the caller's to write — so the request is refused before any
            // cluster is minted.
            if let Err(refusal) = crate::state::validate_tag_map_constraints(
                crate::state::TAGS_MEMBER,
                input
                    .tags
                    .iter()
                    .flat_map(|tags| tags.iter())
                    .map(|(key, value)| (key.as_str(), value.as_str())),
            ) {
                return Err(
                    refusal.into_modeled_error(CreateClusterErrorModeled::ValidationException),
                );
            }
            if let Err(invalid) = crate::state::validate_tag_keys(
                crate::state::TAGS_MEMBER,
                input
                    .tags
                    .iter()
                    .flat_map(|tags| tags.keys().map(String::as_str)),
            ) {
                return Err(CreateClusterErrorModeled::ValidationException(invalid).into());
            }

            // The advanced monitoring a create asks for names each group at most
            // once (`MetricGroupRequestList` is `@uniqueItems`), a constraint the
            // boundary walk does not reach over a list of structures, so a list
            // naming one twice is refused here before any cluster is minted
            // (`crate::state::duplicated_metric_group`).
            if let Some(invalid) = crate::state::duplicated_metric_group(
                crate::state::METRIC_GROUPS_MEMBER,
                input.metric_groups.as_deref(),
            ) {
                return Err(CreateClusterErrorModeled::ValidationException(invalid).into());
            }

            // The EARLY-ACCESS options the request asks for: how long an ephemeral
            // cluster exists, the features in effect on it and the major version it
            // runs on. The three members are interlocked — each states conditions
            // weighing it against the others, against the cluster's Region count and
            // against the recovery period, none of which the model can express — so a
            // request whose members contradict one another is refused here, before
            // any cluster is minted, and a request whose members agree yields the
            // options the cluster is stored with
            // (`crate::state::requested_early_access`).
            let requested_early_access = crate::state::RequestedEarlyAccess {
                ephemeral: input.ephemeral.as_deref(),
                early_access: input.early_access.as_deref(),
                versions: input.versions.as_deref(),
                configures_a_multi_region_cluster: crate::state::multi_region_cluster_requested(
                    input.multi_region_properties.as_ref(),
                ),
                recovery_period_in_days: input.recovery_period_in_days,
                names_a_source: input.source.is_some(),
            };
            let early_access =
                match crate::state::requested_early_access(&requested_early_access) {
                    Ok(options) => options,
                    Err(invalid) => {
                        return Err(CreateClusterErrorModeled::ValidationException(invalid).into());
                    }
                };

            // The cluster a `source` names is resolved against the store BEFORE
            // anything is minted, because what it names decides what this call
            // creates: "the source cluster must be in the same partition, Amazon
            // Web Services Region, and account as the new cluster. You can specify a
            // deleted cluster whose recovery window hasn't closed"
            // (`PointInTimeSource$sourceClusterIdentifier`). A value that is neither
            // a cluster id nor a cluster ARN of this endpoint's own scope names no
            // cluster at all, which is a bad request; a value that DOES name one this
            // service holds no record of is the modelled 404 this operation declares
            // for exactly that case, and either way nothing is created.
            let restore = match input.source.as_ref() {
                None => None,
                Some(source) => {
                    let (named, at) = crate::state::requested_point_in_time(source);
                    let Some(source_identifier) = source_cluster_identifier(named, &region) else {
                        return Err(CreateClusterErrorModeled::ValidationException(
                            crate::state::invalid_member_value(
                                SOURCE_CLUSTER_IDENTIFIER_MEMBER,
                                SOURCE_CLUSTER_IDENTIFIER_FORM,
                                named,
                            ),
                        )
                        .into());
                    };
                    let Some(source_cluster) = state.source_cluster(&source_identifier, now)
                    else {
                        return Err(CreateClusterErrorModeled::ResourceNotFoundException(
                            crate::state::cluster_not_found(&region, &source_identifier),
                        )
                        .into());
                    };
                    // The point in the source's history the request asks for. The
                    // union spells one instant (`state::target_instant`), so a value
                    // naming none is a member this service cannot read rather than a
                    // point outside a window.
                    let Some(at) = at else {
                        return Err(CreateClusterErrorModeled::ValidationException(
                            crate::state::invalid_member_value(
                                POINT_IN_TIME_TARGET_MEMBER,
                                POINT_IN_TIME_TARGET_FORM,
                                named,
                            ),
                        )
                        .into());
                    };
                    Some(PlannedRestore {
                        source_cluster_arn: source_cluster.arn.clone(),
                        source_recovery_period_in_days: source_cluster.recovery_period_in_days,
                        // "A cluster that you create from a source uses the source
                        // cluster's version" (`smithy_query(query="doc",
                        // shape="CreateClusterInput", member="versions")`), so the
                        // created cluster runs on the version the source serves its
                        // connections on, read off the source's own record
                        // (`crate::state::default_version_names`).
                        source_versions: crate::state::default_version_names(
                            &source_cluster.versions,
                        ),
                        source_database: source_cluster.database.clone(),
                        within_the_window: crate::state::is_within_the_recovery_window(
                            source_cluster,
                            at,
                            now,
                        ),
                    })
                }
            };

            // A `policy` supplied here is persisted as the cluster's own policy record
            // and reported by `GetClusterPolicy` exactly as one `PutClusterPolicy`
            // attached, so the document is held to the same rule: it has to parse, and
            // unless the caller sets `bypassPolicyLockoutSafetyCheck` it may not leave
            // nobody able to replace it. The cluster the document would be attached to
            // is the one this call mints, so its identifier — and the ARN the
            // document's `Resource` set is read against — is drawn first; nothing is
            // created when the check refuses.
            let identifier = state.mint_cluster_identifier();
            let arn = crate::state::cluster_arn(&region, &identifier);
            if let Some(document) = input.policy.as_deref() {
                if let Err(invalid) = crate::state::validate_cluster_policy(
                    document,
                    &arn,
                    input.bypass_policy_lockout_safety_check,
                ) {
                    return Err(CreateClusterErrorModeled::ValidationException(invalid).into());
                }
            }
            // The endpoint service that fronts this cluster is named once, here, and
            // read back by `GetVpcEndpointServiceName` from the record: a read reports
            // the endpoint service, it does not name it. The endpoint service has a
            // name and not a host (`crate::state::vpc_endpoint_service_name`), so the
            // suffix is the cluster's identity rather than part of an address.
            let vpc_endpoint_service_suffix = state.mint_vpc_endpoint_service_suffix();
            (
                identifier,
                arn,
                vpc_endpoint_service_suffix,
                restore,
                early_access,
            )
        };

        // The same rule the other entry point applies to a document it attaches: a
        // resource-based policy states WHO it grants to, so the identities an inline
        // `policy` names are resolved against this account's IAM before anything is
        // written, and a document granting to an identity IAM does not hold is
        // refused — minting no cluster at all.
        if let Some(document) = input.policy.as_deref() {
            if let Some(invalid) =
                crate::state::unresolved_policy_principal(ctx, &region, document).await
            {
                return Err(CreateClusterErrorModeled::ValidationException(invalid).into());
            }
        }

        // The cluster's DATA plane, opened BEFORE any record is written: a cluster
        // publishes a connection endpoint, and what that member carries is an
        // address a client afterwards dials with a PostgreSQL driver, so no cluster
        // is stored without the listener that serves it
        // (`crate::state::cluster_data_plane`). The core owns the socket, the bind
        // interface and the port; this hands it the wire.
        //
        // EVERY session on that listener AUTHENTICATES its caller, and this call
        // arranges it: the handler that is handed to the core
        // (`crate::state::cluster_data_plane::StoredClusterFacts`) answers the
        // shared plane's login question (`ServedDatabase::verified_login`) by
        // judging the credential the startup presented — the presigned Aurora DSQL
        // auth token, against its action, the cluster's OWN announced host
        // (`endpoint_host`, passed in here for exactly that) and its lifetime
        // (`crate::state::connection_auth::admits`) — and the cluster holds no
        // password, so a login presenting anything else, an empty password
        // included, is refused and the connection closed. The cluster's own status
        // is the SECOND condition, not the only one: the plane admits a session
        // only once that status says it is up, which is the status the clock settles
        // a settle span from now. A call that ends up minting no cluster at all (an
        // idempotent replay, a refusal below) drops the plane unused, which closes
        // the port with it.
        //
        // An emulator whose engine can open no listener at all leaves the cluster
        // without one rather than refusing a create every caller of such a host
        // would then see: the control plane answers the same either way, and
        // nothing reports a session it could not serve.
        // The DATA a create from a source is served on, taken while no store guard
        // is held: a COPY of the source cluster's database, made by the engine's own
        // backup (`crate::state::cluster_restore`). The plane below is opened OVER
        // that copy, so the endpoint the new cluster publishes serves the data it
        // was made from rather than an empty database.
        //
        // The second half of the answer is the `ClusterStatusReasonCode` the restore
        // failed with, or `None` when there was nothing to restore or the copy was
        // made: a point in time outside the source's recovery window, and a copy the
        // engine could not make, leave the cluster in `FAILED` with that reason
        // rather than reporting data nothing holds. It runs before the ledger below
        // for the same reason the plane does, and a call that ends up minting no
        // cluster drops both unused.
        let (restored, failure) = restored_database(restore.as_ref(), &identifier).await;

        let endpoint_host = crate::state::cluster_endpoint(ctx);
        let opened = match crate::state::cluster_data_plane::open_cluster_data_plane(
            &*self.engine,
            &identifier,
            &endpoint_host,
            restored,
        )
        .await
        {
            Ok(plane) => Some(plane),
            Err(why) => {
                ::tracing::warn!(
                    cluster = %identifier,
                    "the cluster's PostgreSQL data plane could not be opened: {why}"
                );
                None
            }
        };

        let mut state = state.lock();

        // `@idempotencyToken`: a repeat of the SAME request returns the result of
        // the original call and has no additional effect; the same token with
        // DIFFERENT parameters is a different request wearing a used token, which
        // is a conflict rather than a retry.
        let fingerprint = create_fingerprint(&input);
        if let Some(token) = input.client_token.as_deref() {
            match state
                .tokens_of(crate::state::TokenScope::CreateCluster)
                .verdict(&region, token, &fingerprint)
            {
                crate::state::TokenVerdict::Replay(recorded) => {
                    if let Some(existing) = state.clusters.get(&recorded.resource) {
                        // The members a later call can write again — the status
                        // the clock moves on, and the configuration
                        // `UpdateCluster` replaces — are not read off the live
                        // cluster: they are what the FIRST call answered, kept
                        // with the token. Only the cluster's minted identity is
                        // rendered from its stored record.
                        let Some(answered) =
                            crate::state::RecordedClusterCreation::from_record(&recorded)
                        else {
                            // A served create always keeps what it answered, so
                            // there is nothing to serve here and nothing this
                            // request may mint in its place.
                            return Err(CreateClusterErrorModeled::InternalServerException(
                                crate::state::recorded_result_unavailable(),
                            )
                            .into());
                        };
                        return Ok(replayed_cluster_output(
                            existing,
                            answered,
                            &endpoint_host,
                        ));
                    }
                }
                crate::state::TokenVerdict::Mismatch => {
                    // The token belongs to another request, so this one minted no
                    // cluster to name: the refusal reports the resource a create
                    // addresses, which is the account that holds the clusters.
                    return Err(CreateClusterErrorModeled::ConflictException(
                        crate::state::ResourceIdentity::account().client_token_mismatch(),
                    )
                    .into());
                }
                crate::state::TokenVerdict::Unused => {}
            }
        }

        // The store is bounded: once it is full a further create is refused with
        // this operation's own `ServiceQuotaExceededException` rather than growing
        // the emulator's heap. Checked AFTER the idempotency lookup, so a repeat of
        // a request already served still answers from the store at the ceiling.
        //
        // The resource whose quota was exceeded is the one that HOLDS the
        // collection at its ceiling — here the account that owns the clusters, not
        // a cluster, and least of all the cluster this refused call never minted —
        // so the identity pair is built from that resource through the one helper
        // every refusal of this crate reports an identity with
        // (`crate::state::ResourceIdentity`).
        if state.clusters.len() >= crate::state::MAX_CLUSTERS {
            return Err(CreateClusterErrorModeled::ServiceQuotaExceededException(
                crate::state::ResourceIdentity::account().quota_exceeded(
                    format!(
                        "The maximum number of clusters ({}) has already been created.",
                        crate::state::MAX_CLUSTERS
                    ),
                    QUOTA_CODE_CLUSTERS_PER_ACCOUNT,
                ),
            )
            .into());
        }

        // The reserved `AWS_OWNED_KMS_KEY` names no customer key: it selects the
        // key owned by Amazon Web Services, so the cluster is stored with no
        // customer key, exactly as a request carrying no `kmsEncryptionKey` is.
        let customer_key =
            crate::state::customer_managed_key(input.kms_encryption_key.as_deref());
        // A cluster created on the key owned by Amazon Web Services has nothing to
        // put in place, so its encryption is in place in this call's own answer; a
        // customer-managed key has to be established for this cluster, which is
        // work the clock owes, so the member reports it as arriving until then
        // (`crate::state::initial_encryption_status`).
        let encryption_status = crate::state::initial_encryption_status(customer_key);
        let mut cluster = crate::state::Cluster {
            arn,
            status: crate::state::STATUS_CREATING.to_string(),
            creation_time: now,
            deletion_protection_enabled: input.deletion_protection_enabled,
            encryption_details: Some(crate::state::encryption_details(
                &region,
                customer_key,
                encryption_status,
            )),
            encryption_pending: crate::state::encryption_settlement(encryption_status, now),
            kms_encryption_key: customer_key.map(str::to_string),
            // The configuration the request asked for, as the cluster carries it:
            // the request-only switch is not part of it
            // (`crate::state::configured_multi_region_properties`), so no read of
            // this cluster ever reports the member back.
            multi_region_properties: crate::state::configured_multi_region_properties(
                input.multi_region_properties.clone(),
            ),
            // Whether the request switched this cluster into a multi-Region
            // cluster, which is what the switch decides beyond this call: such a
            // cluster waits for its peering even before a peer or a witness Region
            // is configured (`crate::state::Cluster::is_multi_region`).
            multi_region_enabled: crate::state::multi_region_switch_requested(
                input.multi_region_properties.as_ref(),
            ),
            tags: input.tags.clone().unwrap_or_default().into_iter().collect(),
            // The advanced monitoring this cluster collects: the groups the request
            // names, and none for a request that names none
            // (`crate::state::metric_groups`).
            metric_groups: crate::state::requested_metric_groups(
                input.metric_groups.as_deref(),
            ),
            policy: None,
            // The cluster's policy versions are positions in its own change
            // sequence, so the sequence starts where the cluster does: a document
            // supplied inline below takes the position right after it
            // (`crate::state::change_sequence_position`).
            last_policy_version: crate::state::change_sequence_position(now),
            streams: std::collections::BTreeMap::new(),
            pending: None,
            identifier: identifier.clone(),
            vpc_endpoint_service_suffix,
            // How far back this cluster can be recovered to: the period the
            // request named, the SOURCE cluster's when it named a source and no
            // period of its own, and none otherwise
            // (`crate::state::created_recovery_period`). An EPHEMERAL cluster
            // takes no period from its source: "you can't recover an ephemeral
            // cluster to an earlier point in time. Its recovery period is 0, even
            // if you create it from a source cluster that has a recovery period"
            // (`smithy_query(query="doc", shape="CreateClusterInput",
            // member="ephemeral")`) — and a request naming a period above 0 beside
            // a lifetime is refused above, so the period such a cluster is stored
            // with is 0 either way.
            recovery_period_in_days: crate::state::created_recovery_period(
                input.recovery_period_in_days,
                restore
                    .as_ref()
                    .filter(|_| early_access.ephemeral_lifetime.is_none())
                    .map(|planned| planned.source_recovery_period_in_days),
            ),
            // The cluster this one's data was created FROM, which every read of it
            // reports from here on (`crate::state::reported_source`).
            source_cluster_arn: restore
                .as_ref()
                .map(|planned| planned.source_cluster_arn.clone()),
            // Nobody has deleted this cluster, so no recovery window of its own is
            // closing.
            deletion_time: None,
            // The clock has yet to carry this cluster into `ACTIVE`, so its recovery
            // window has not opened ([`crate::state::Cluster::has_been_active`]).
            has_been_active: false,
            // Why the clock will leave this cluster in `FAILED`, when the restore
            // it was asked for could not be performed; `None` for every cluster
            // that is coming up.
            failure,
            // The cluster's own database, the engine behind the endpoint this call
            // published: held on the record as well as on the plane, so the DATA of
            // this cluster outlives its listener for as long as its recovery window
            // stays open and a later create can be made FROM it.
            database: opened
                .as_ref()
                .map(|plane| ::std::sync::Arc::clone(plane.database())),
            // WHEN the clock deletes this cluster automatically, for a cluster
            // created with an `ephemeral` lifetime: the instant that lifetime runs
            // out, measured from the creation this call is performing
            // (`crate::state::ephemeral_deletion_due_at`).
            ephemeral_deleted_at: crate::state::ephemeral_deletion_due_at(
                now,
                early_access.ephemeral_lifetime,
            ),
            // The early-access features the request enabled, which are fixed for
            // the cluster's whole life.
            early_access: early_access.features.clone(),
            // The major version this cluster runs on: the one the request named,
            // or the SOURCE cluster's for a cluster created from a source — the
            // two cannot both be named (`crate::state::requested_early_access`) —
            // carrying the action a cluster's own version carries while the cluster
            // comes up on it (`crate::state::created_versions`).
            versions: crate::state::created_versions(match restore.as_ref() {
                Some(planned) => &planned.source_versions,
                None => &early_access.versions,
            }),
        };
        // The clock, not a later caller, owes this cluster the status its
        // configuration settles into: `ACTIVE` for a single-Region cluster, and
        // `PENDING_SETUP` for one created with a multi-Region configuration,
        // whose peering is not established on both sides yet — no peer cluster
        // can already name a cluster whose ARN this call has just minted. A
        // cluster whose restore could not be performed settles into `FAILED`
        // instead, which is terminal: the clock owes it nothing after that.
        let settles_to = match failure {
            Some(_) => crate::state::STATUS_FAILED,
            None => crate::state::settled_cluster_status(&cluster, &state.clusters),
        };
        cluster.pending = Some(crate::state::PendingTransition {
            due_at: now + crate::state::SETTLE_AFTER,
            next_status: settles_to,
        });
        // A policy supplied at creation is attached through the cluster's own one
        // attach ([`crate::state::Cluster::attach_policy`]), so it takes the first
        // version of this cluster's policy and `GetClusterPolicy` reports it exactly
        // as it reports one `PutClusterPolicy` attached.
        if let Some(document) = input.policy.clone() {
            cluster.attach_policy(document);
        }

        let created = created_cluster_output(&cluster, &endpoint_host);
        state.clusters.insert(identifier.clone(), cluster);
        // The plane goes on the store beside the record, which is what keeps its
        // port open: it is dropped, and the port closed, when the clock-settled
        // deletion retires the cluster.
        if let Some(plane) = opened {
            state.cluster_planes.insert(identifier.clone(), plane);
        }
        if let Some(token) = input.client_token {
            let answered = crate::state::RecordedClusterCreation {
                status: created.status.clone(),
                deletion_protection_enabled: created.deletion_protection_enabled,
                encryption_details: created.encryption_details.clone(),
                multi_region_properties: created.multi_region_properties.clone(),
                metric_groups: crate::state::requested_metric_groups(
                    input.metric_groups.as_deref(),
                ),
                // The `recoveryDetails` this call answered is decided by the
                // period it reported, which a later `UpdateCluster` can rewrite.
                recovery_period_in_days: created
                    .recovery_details
                    .as_ref()
                    .map(|details| details.recovery_period_in_days)
                    .unwrap_or_default(),
                // The `versions` this call answered: the status each entry reports
                // follows the cluster's own status, which the clock moves on
                // (`crate::state::RecordedClusterCreation`).
                versions: created.versions.clone(),
            };
            state
                .tokens(crate::state::TokenScope::CreateCluster)
                .record(
                    &region,
                    token,
                    fingerprint,
                    answered.into_record(&identifier),
                );
        }
        Ok(created)
    }
}

/// The `quotaCode` the refusal at the cluster ceiling carries: the quota bounds
/// how many clusters ONE account holds.
const QUOTA_CODE_CLUSTERS_PER_ACCOUNT: &str = "clusters-per-account";

/// The parameters a `CreateCluster` `clientToken` is bound to: every member of
/// the request except the token itself, so a retry carrying the same token is
/// recognised only when it asks for the same cluster.
///
/// The Region the answer's identity is minted in is NOT one of them: it is not a
/// member of the request but a property of the endpoint the request reached, and
/// the ledger a token is looked up in is keyed by that endpoint's Region
/// already (`crate::state::TokenLedger`) — so a token first used at another
/// Region's endpoint is not this request's token at all, rather than this
/// request's token carrying different parameters.
fn create_fingerprint(input: &CreateClusterInput) -> String {
    let mut parts = vec![
        input.deletion_protection_enabled.to_string(),
        crate::state::fingerprint_optional(input.kms_encryption_key.as_deref()),
        crate::state::fingerprint_multi_region(input.multi_region_properties.as_ref()),
        crate::state::fingerprint_optional(input.policy.as_deref()),
        input.bypass_policy_lockout_safety_check.to_string(),
        crate::state::fingerprint_metric_groups(input.metric_groups.as_deref()),
        crate::state::fingerprint_tags(input.tags.as_ref()),
        crate::state::fingerprint_optional(
            input.recovery_period_in_days.map(|days| days.to_string()),
        ),
        crate::state::fingerprint_source(input.source.as_ref()),
    ];
    // The early-access members are part of what the cluster IS, so a token
    // presented again with different ones names a different request
    // (`crate::state::fingerprint_early_access`).
    parts.extend(crate::state::fingerprint_early_access(
        &crate::state::RequestedEarlyAccess {
            ephemeral: input.ephemeral.as_deref(),
            early_access: input.early_access.as_deref(),
            versions: input.versions.as_deref(),
            ..crate::state::RequestedEarlyAccess::default()
        },
    ));
    crate::state::request_fingerprint(&parts)
}

/// The member a create's source cluster arrives in, as the caller spells it on
/// the wire (`smithy_query(query="operation", operation="CreateCluster")`:
/// `source`, whose one member is `pointInTime`).
const SOURCE_CLUSTER_IDENTIFIER_MEMBER: &str = "source.pointInTime.sourceClusterIdentifier";

/// The form that member has to be in, as a refusal of a value that is not in it
/// states it: `ClusterIdentifier` is "a cluster's ID or ARN"
/// (`smithy_query(query="shape", shape="ClusterIdentifier")`), and an ARN names a
/// cluster of this endpoint only in this endpoint's own Region, account and
/// partition ([`crate::state::ArnResource::is_scoped_to`]).
const SOURCE_CLUSTER_IDENTIFIER_FORM: &str =
    "must be the ID or the ARN of a cluster of this Region and account";

/// The member the point in time arrives in, as the caller spells it on the wire.
const POINT_IN_TIME_TARGET_MEMBER: &str = "source.pointInTime.target";

/// The form that member has to be in: `PointInTimeTarget` "specifies a point in a
/// source cluster's history, either as a timestamp to millisecond precision or as
/// a `Timespec` to nanosecond precision" (`smithy_query(query="shape",
/// shape="PointInTimeTarget")`), so a value that names no instant at all names no
/// point of the source.
const POINT_IN_TIME_TARGET_FORM: &str = "must name a point in time";

/// What a create from a point-in-time source resolved to: the cluster it is made
/// FROM, the data to copy out of it, and whether the point in time asked for is
/// one that cluster can be recovered to.
///
/// Read off the source cluster's record while the store is held, so the restore
/// itself runs with no guard held and reads a decided plan rather than the store.
struct PlannedRestore {
    /// The ARN of the source cluster, which the created cluster reports as its
    /// `source` for the rest of its life.
    source_cluster_arn: String,
    /// The source cluster's own recovery period, which the created cluster copies
    /// when the request names none ([`crate::state::created_recovery_period`]).
    source_recovery_period_in_days: i32,
    /// The major versions the source cluster runs on, which the created cluster runs
    /// on too: "a cluster that you create from a source uses the source cluster's
    /// version" ([`crate::state::default_version_names`]).
    source_versions: Vec<String>,
    /// The source cluster's database, or `None` when this emulator holds none for
    /// it — a cluster whose data plane could not be opened.
    source_database: Option<crate::state::cluster_restore::ClusterDatabase>,
    /// Whether the point in time the request named is inside the source cluster's
    /// recovery window ([`crate::state::is_within_the_recovery_window`]).
    within_the_window: bool,
}

/// Take the COPY of the source cluster's database the create `planned` is served
/// on, and the `ClusterStatusReasonCode` the restore failed with — `None` for a
/// create that names no source, or whose copy was made.
///
/// A point in time outside the source cluster's recovery window is the one failure
/// that is about the REQUEST: "the point in time is outside the source cluster's
/// recovery window" is a status reason code of its own
/// (`smithy_query(query="shape", shape="ClusterStatusReasonCode")`), so the create
/// is served and the cluster it created is the one that fails. Everything else is
/// internal: a source whose database this emulator does not hold, and a copy the
/// engine refused.
async fn restored_database(
    planned: Option<&PlannedRestore>,
    identifier: &str,
) -> (
    Option<crate::state::cluster_restore::ClusterDatabase>,
    Option<&'static str>,
) {
    let Some(planned) = planned else {
        return (None, None);
    };
    if !planned.within_the_window {
        return (
            None,
            Some(crate::state::STATUS_REASON_SOURCE_TIME_OUT_OF_RANGE),
        );
    }
    let Some(source_database) = planned.source_database.clone() else {
        ::tracing::warn!(
            cluster = %identifier,
            source = %planned.source_cluster_arn,
            "the cluster could not be restored: this emulator holds no database of its source \
             to copy"
        );
        return (None, Some(crate::state::STATUS_REASON_INTERNAL_ERROR));
    };
    // BLOCKING: the engine's backup runs on the calling thread, so it runs on the
    // blocking pool rather than on this runtime's worker.
    let copied = ::tokio::task::spawn_blocking(move || {
        crate::state::cluster_restore::copied_cluster_database(&source_database)
    })
    .await;
    match copied {
        Ok(Ok(database)) => (Some(database), None),
        Ok(Err(why)) => {
            ::tracing::warn!(
                cluster = %identifier,
                source = %planned.source_cluster_arn,
                "the cluster could not be restored from its source: {why}"
            );
            (None, Some(crate::state::STATUS_REASON_INTERNAL_ERROR))
        }
        Err(why) => {
            ::tracing::warn!(
                cluster = %identifier,
                source = %planned.source_cluster_arn,
                "the restore of the cluster could not be run: {why}"
            );
            (None, Some(crate::state::STATUS_REASON_INTERNAL_ERROR))
        }
    }
}

/// The cluster identifier a `sourceClusterIdentifier` names, or `None` when the
/// value names no cluster of this endpoint at all.
///
/// The member admits either form — "the source cluster ID" or "the source cluster
/// ARN" (`smithy_query(query="doc", shape="PointInTimeSource",
/// member="sourceClusterIdentifier")`) — so an ARN is read through the one reading
/// of an ARN this service has ([`crate::state::parse_resource_arn`]) and has to
/// name a CLUSTER in the scope this endpoint serves, because "the source cluster
/// must be in the same partition, Amazon Web Services Region, and account as the
/// new cluster". A bare id has to be one of the values an identifier is minted
/// from, exactly as the cluster-addressed operations require of their own label
/// ([`crate::state::validate_minted_cluster_identifier`]).
fn source_cluster_identifier(named: &str, endpoint_region: &str) -> Option<String> {
    if let Some(resource) = crate::state::parse_resource_arn(named) {
        return (resource.resource_type == crate::state::RESOURCE_TYPE_CLUSTER
            && resource.is_scoped_to(endpoint_region))
        .then_some(resource.resource_id);
    }
    crate::state::validate_minted_cluster_identifier(SOURCE_CLUSTER_IDENTIFIER_MEMBER, named)
        .ok()
        .map(|()| named.to_string())
}

/// `CreateClusterOutput` for the call that MINTS the cluster, read off the
/// record it just persisted, with `endpoint` the address this emulator answers on
/// ([`crate::state::cluster_endpoint`]) rather than a member of that record.
fn created_cluster_output(
    cluster: &crate::state::Cluster,
    endpoint: &str,
) -> CreateClusterOutput {
    CreateClusterOutput {
        identifier: cluster.identifier.clone(),
        arn: cluster.arn.clone(),
        status: cluster.status.clone(),
        creation_time: ::aws_smithy_types::DateTime::from(cluster.creation_time),
        multi_region_properties: cluster.multi_region_properties.clone(),
        encryption_details: cluster.encryption_details.clone(),
        deletion_protection_enabled: cluster.deletion_protection_enabled,
        endpoint: Some(endpoint.to_string()),
        // How far back the created cluster can be recovered to, read off the
        // record it was just stored with: a cluster the clock has yet to carry out
        // of `CREATING` has no window open yet and closes none
        // (`crate::state::created_recovery_details`).
        recovery_details: Some(crate::state::created_recovery_details(
            cluster.recovery_period_in_days,
        )),
        // The cluster this one was created FROM, for a create that named a source
        // (`crate::state::reported_source`).
        source: crate::state::reported_source(cluster),
        // The advanced monitoring the created cluster collects, read off the record
        // it was just stored with — the empty list for a cluster collecting none
        // (`crate::state::reported_metric_groups`).
        metric_groups: Some(crate::state::reported_metric_groups(&cluster.metric_groups)),
        // The major versions the created cluster runs on, with the most recent
        // action for each and the status of that action
        // (`crate::state::reported_versions`).
        versions: crate::state::reported_versions(cluster),
        // When the clock deletes the created cluster automatically, for an
        // ephemeral cluster (`crate::state::ephemeral_details`).
        ephemeral: crate::state::ephemeral_details(cluster),
        // The early-access features in effect on the created cluster
        // (`crate::state::reported_early_access`).
        early_access: crate::state::reported_early_access(cluster),
    }
}

/// `CreateClusterOutput` for a RETRY the ledger recognised: the result the
/// original call produced.
///
/// The cluster's minted identity — `identifier`, `arn` and `creationTime` — is
/// fixed for its whole life, so it is rendered from the stored record, and
/// `endpoint` is where this emulator answers NOW
/// ([`crate::state::cluster_endpoint`]), which is the one address every report of
/// this cluster names; every member a later call can write again comes from what
/// the original call answered
/// ([`crate::state::RecordedClusterCreation`]), because the live cluster's
/// configuration — its advanced monitoring among it — is not that result once an
/// `UpdateCluster` or the clock has changed it.
fn replayed_cluster_output(
    cluster: &crate::state::Cluster,
    answered: crate::state::RecordedClusterCreation,
    endpoint: &str,
) -> CreateClusterOutput {
    CreateClusterOutput {
        identifier: cluster.identifier.clone(),
        arn: cluster.arn.clone(),
        creation_time: ::aws_smithy_types::DateTime::from(cluster.creation_time),
        endpoint: Some(endpoint.to_string()),
        status: answered.status,
        multi_region_properties: answered.multi_region_properties,
        encryption_details: answered.encryption_details,
        deletion_protection_enabled: answered.deletion_protection_enabled,
        // The `recoveryDetails` the original call answered: the period comes off
        // the record, because an `UpdateCluster` can have rewritten the cluster's
        // since, and the window it opened is the one a cluster created at that
        // instant had (`crate::state::created_recovery_details`).
        recovery_details: Some(crate::state::created_recovery_details(
            answered.recovery_period_in_days,
        )),
        // The cluster this one was created from, which no later call rewrites, so
        // it is rendered from the stored record like the rest of its identity.
        source: crate::state::reported_source(cluster),
        metric_groups: Some(crate::state::reported_metric_groups(
            &answered.metric_groups,
        )),
        // The entries the original call answered: the versions a cluster runs on do
        // not change, but the status each entry reports follows the cluster's own
        // status, which the clock has moved on since
        // ([`crate::state::RecordedClusterCreation`]).
        versions: answered.versions,
        // Both members are fixed at creation and no later call writes either, so
        // they are rendered from the stored record like the rest of the cluster's
        // identity.
        ephemeral: crate::state::ephemeral_details(cluster),
        early_access: crate::state::reported_early_access(cluster),
    }
}
