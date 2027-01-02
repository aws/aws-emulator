// SPDX-License-Identifier: CC0-1.0

//! The per-type provisioning arms of the Amazon IVS LOW-LATENCY streaming control plane: the
//! five `AWS::IVS::*` low-latency resources a template declares. One file of [`super`]'s
//! per-type arms and of its catalogue, dispatched to by its `Provisioner::IvsResource` variant,
//! which carries which of the five the declaration is ([`Resource`]).
//!
//! Each of them is created by that service's own create call — `CreateChannel`,
//! `CreateStreamKey`, `ImportPlaybackKeyPair`, `CreateRecordingConfiguration`,
//! `CreatePlaybackRestrictionPolicy` — read back by its own `Get…` and removed by its own
//! `Delete…`, over the in-process transport a `restJson1` service is reached on
//! ([`call_rest_json_named`] on the URI each operation's own `@http` binding declares). So a
//! resource a stack creates is the same resource a client's own call would have created, and
//! that service's own read reports it — which is also what makes that service's REFUSALS the
//! stack's: key material that is not a usable public key, a channel ARN no channel of the
//! account resolves, a reconnect window outside the range its create admits, each fails the
//! resource and rolls the stack back rather than publishing an ARN for a resource nothing holds.
//!
//! None of the five identities is a value a naming rule could compute: every one of those
//! creates takes no identifier at all and answers the ARN that service minted — a `ChannelArn`,
//! a `StreamKeyArn`, a `PlaybackKeyPairArn`, a `RecordingConfigurationArn`, a
//! `PlaybackRestrictionPolicyArn`, each carrying a resource path and twelve id characters its
//! own pattern fixes — which is why [`super::super::template::identity_is_service_assigned`]
//! names all five: the values the naming rules computed for one are stand-ins until its create
//! has answered. That ARN becomes the resource's physical id, the value the type's `Ref`
//! returns, the `Arn` attribute it publishes and the handle every later call on the resource
//! takes.
//!
//! The read-only values the owning service decides travel the same way, read off its own report
//! of the resource the create just made rather than composed here: a channel's `IngestEndpoint`
//! and `PlaybackUrl` (the addresses this emulator really serves that channel at), a stream
//! key's `Value`, a playback key pair's `Fingerprint` and a recording configuration's `State`.
//!
//! A declared property IS the member of the same name with its initial lower-cased
//! ([`camel_cased`], which does the same to the members nested inside a structured property),
//! and a declared property no arm maps onto the request is REFUSED rather than dropped, so a
//! stack never reports a resource configured with less than its declaration asked for.
//!
//! The tags CloudFormation gives a resource travel beside the declaration's own on the create
//! itself, as the tag MAP every one of those calls takes — which is what makes a stack's tags
//! visible through that service's `ListTagsForResource`.

use super::*;

/// Which of the five low-latency resources a declaration is, carried by the one `Provisioner`
/// variant these arms are reached through so the five share one set of arms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Resource {
    /// `AWS::IVS::Channel`.
    Channel,
    /// `AWS::IVS::StreamKey`.
    StreamKey,
    /// `AWS::IVS::PlaybackKeyPair`.
    PlaybackKeyPair,
    /// `AWS::IVS::RecordingConfiguration`.
    RecordingConfiguration,
    /// `AWS::IVS::PlaybackRestrictionPolicy`.
    PlaybackRestrictionPolicy,
}

/// The resource-type names of the five, which the registry of recognised types, the
/// return-value catalogue and the primary-identifier table each key an entry by
/// ([`super::super::template`] re-exports them), re-exported here so an arm names the type it
/// serves by the same const.
pub(in crate::state) use super::super::template::{
    IVS_CHANNEL, IVS_PLAYBACK_KEY_PAIR, IVS_PLAYBACK_RESTRICTION_POLICY,
    IVS_RECORDING_CONFIGURATION, IVS_STREAM_KEY,
};

/// The error code that service answers for a resource it does not hold
/// (`ResourceNotFoundException`, the modelled 404 of every read and delete it publishes).
const IVS_RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The member every read and delete of one of these resources addresses it by, which is the ARN
/// that service minted — this resource's physical id.
const ARN_MEMBER: &str = "arn";

/// The `Fn::GetAtt` attribute every one of the five publishes its ARN as.
const ARN_ATTRIBUTE: &str = "Arn";

/// The tag MAP every one of those creates takes its tags as (`Tags`, a `map` of key to value).
const TAGS_MEMBER: &str = "tags";

/// The `Tags` property every one of the five publishes, which is carried onto the call as
/// [`TAGS_MEMBER`] rather than re-cased with the rest.
const TAGS_PROPERTY: &str = "Tags";

/// The `State` a recording configuration is in while that service is still making it, from the
/// modelled `RecordingConfigurationState` (`CREATING | CREATE_FAILED | ACTIVE`): the one
/// non-terminal status any of these five resources comes up in.
const RECORDING_CONFIGURATION_CREATING: &str = "CREATING";

/// The member a recording configuration's state is reported in.
const STATE_MEMBER: &str = "state";

/// How long to wait before looking at a settling recording configuration again, and how many
/// looks a create takes before it publishes whatever that service reports: CloudFormation
/// reports a resource created once the provider says it is ready, so the create waits out the
/// `CREATING` the owning service starts one in rather than publishing that status.
const RECORDING_CONFIGURATION_READY_INTERVAL: ::std::time::Duration =
    ::std::time::Duration::from_millis(50);
/// See [`RECORDING_CONFIGURATION_READY_INTERVAL`].
const RECORDING_CONFIGURATION_READY_CHECKS: usize = 400;

/// Every property of each type these arms carry onto the owning API, so a declaration stating
/// one outside the set is REFUSED rather than reported as created without it
/// ([`refuse_unmapped_properties`]).
///
/// Source: each type's own entry in the "AWS resource and property types reference", checked
/// against the create it is passed to (`smithy_query(query="operation",
/// operation="CreateChannel,CreateStreamKey,ImportPlaybackKeyPair,\
/// CreateRecordingConfiguration,CreatePlaybackRestrictionPolicy")`): every property is the
/// member of the same name with a lower-cased initial, which is what [`camel_cased`] produces,
/// so this is the mapping as well as the admitted set.
fn mapped_properties(resource_kind: Resource) -> &'static [&'static str] {
    match resource_kind {
        Resource::Channel => &[
            "Name",
            "Authorized",
            "ContainerFormat",
            "InsecureIngest",
            "LatencyMode",
            "MultitrackInputConfiguration",
            "PlaybackRestrictionPolicyArn",
            "Preset",
            "RecordingConfigurationArn",
            "Type",
            TAGS_PROPERTY,
        ],
        Resource::StreamKey => &["ChannelArn", TAGS_PROPERTY],
        Resource::PlaybackKeyPair => &["Name", "PublicKeyMaterial", TAGS_PROPERTY],
        Resource::RecordingConfiguration => &[
            "Name",
            "DestinationConfiguration",
            "RecordingReconnectWindowSeconds",
            "RenditionConfiguration",
            "ThumbnailConfiguration",
            TAGS_PROPERTY,
        ],
        Resource::PlaybackRestrictionPolicy => &[
            "Name",
            "AllowedCountries",
            "AllowedOrigins",
            "EnableStrictOriginEnforcement",
            TAGS_PROPERTY,
        ],
    }
}

/// The read-only values the OWNING service decides for a resource of one kind, as
/// `(attribute, member)` pairs: the attribute the type publishes and the member that service's
/// own report of the resource carries it in.
///
/// Each is that service's own and is never composed here — a channel's ingest endpoint and
/// playback URL are the addresses this emulator really serves it at, a stream key's value is the
/// secret that service generated, a key pair's fingerprint is drawn from the material it
/// recorded and a recording configuration's state is the one it reports — so each reaches the
/// resource off its report of the resource the create just made, EMPTY where that report carries
/// no value for it.
fn reported_attributes(resource_kind: Resource) -> &'static [(&'static str, &'static str)] {
    match resource_kind {
        Resource::Channel => &[
            ("IngestEndpoint", "ingestEndpoint"),
            ("PlaybackUrl", "playbackUrl"),
        ],
        // `Value` is the stream key itself, which this type publishes as a return value: AWS
        // documents `Fn::GetAtt` on an `AWS::IVS::StreamKey` reading it, and that service's own
        // single-key read is where it comes from.
        Resource::StreamKey => &[("Value", "value")],
        Resource::PlaybackKeyPair => &[("Fingerprint", "fingerprint")],
        Resource::RecordingConfiguration => &[("State", STATE_MEMBER)],
        Resource::PlaybackRestrictionPolicy => &[],
    }
}

/// The members one read reports under the names the type declares them as, which is what a drift
/// read compares the declaration against. Every one of them is the member of the same name with
/// a lower-cased initial, exactly as the create's are.
///
/// A property the read does not report is not evidence of anything ([`super::drift`]), which is
/// why only the members each read really answers are mapped.
fn drift_members(resource_kind: Resource) -> &'static [(&'static str, &'static str)] {
    match resource_kind {
        Resource::Channel => &[
            ("Name", "name"),
            ("Authorized", "authorized"),
            ("ContainerFormat", "containerFormat"),
            ("InsecureIngest", "insecureIngest"),
            ("LatencyMode", "latencyMode"),
            (
                "PlaybackRestrictionPolicyArn",
                "playbackRestrictionPolicyArn",
            ),
            ("Preset", "preset"),
            ("RecordingConfigurationArn", "recordingConfigurationArn"),
            ("Type", "type"),
        ],
        Resource::StreamKey => &[("ChannelArn", "channelArn")],
        Resource::PlaybackKeyPair => &[("Name", "name")],
        Resource::RecordingConfiguration => &[
            ("Name", "name"),
            (
                "RecordingReconnectWindowSeconds",
                "recordingReconnectWindowSeconds",
            ),
        ],
        Resource::PlaybackRestrictionPolicy => &[
            ("Name", "name"),
            ("AllowedCountries", "allowedCountries"),
            ("AllowedOrigins", "allowedOrigins"),
            (
                "EnableStrictOriginEnforcement",
                "enableStrictOriginEnforcement",
            ),
        ],
    }
}

/// Create the low-latency resource a declaration of one of the five types asks for, so a client
/// that read the stack's outputs finds it in that service's own `Get…` and
/// `ListTagsForResource`.
///
/// Everything the declaration states is resolved by that service exactly as it is for a client's
/// own call: public key material that is not a PEM-encoded ECDSA public key, a channel ARN no
/// channel of the account resolves, a container format a multitrack channel cannot hold, a
/// bucket no object store holds — each is that service's refusal, which fails the resource and
/// rolls the stack back rather than publishing an ARN for a resource nothing holds.
///
/// The identity in force is that service's: the ARN its create minted becomes this resource's
/// physical id — the value the type's `Ref` returns and the handle every later call on the
/// resource takes — and it is published as the `Arn` attribute beside the read-only values that
/// service decided for the resource.
pub(super) async fn create_ivs_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    propagated: &[(String, String)],
) -> Result<Created, Refusal> {
    refuse_unmapped_properties(resource, mapped_properties(resource_kind))?;
    let properties = resource
        .properties
        .as_object()
        .cloned()
        .unwrap_or_else(Map::new);
    let mut request = Map::new();
    for property in mapped_properties(resource_kind) {
        if *property == TAGS_PROPERTY {
            continue;
        }
        if let Some(value) = properties.get(*property) {
            // The property IS the member with a lower-cased initial, and so is every member
            // nested inside a structured one, which is the one re-casing this file does.
            request.insert(lower_initial(property), camel_cased(value, 0)?);
        }
    }
    // Every create of that service takes a tag MAP of its own, so a resource a stack creates
    // carries the tags CloudFormation gives it beside the ones its declaration asks for — the
    // set a client then reads back with `ListTagsForResource`.
    let tags = tags_as_map(&tags_of(&resource.properties, propagated));
    if !tags.is_empty() {
        request.insert(TAGS_MEMBER.to_string(), Value::Object(tags));
    }

    let create = create_operation(resource_kind);
    let answered = call_ivs(ctx, region, create, Some(&Value::Object(request))).await?;
    let record = record_member(resource_kind);
    let created = answered.get(record).ok_or_else(|| Refusal {
        // There would be nothing for the stack to publish and no handle a client could call
        // that service with, so this is a failed create rather than a created resource.
        code: "InternalFailure".to_string(),
        message: format!(
            "the Amazon IVS low-latency control plane answered {create} without a {record}"
        ),
    })?;
    let arn = reported_text(created, ARN_MEMBER)
        .filter(|arn| !arn.is_empty())
        .ok_or_else(|| Refusal {
            code: "InternalFailure".to_string(),
            message: format!(
                "the Amazon IVS low-latency control plane answered a created {record} without an \
                 {ARN_MEMBER}"
            ),
        })?;

    // A recording configuration comes up in `CREATING` and that service turns it `ACTIVE` on its
    // own, so the create waits for the status it settles in before the stack reports the resource
    // created — which is also what the `State` the type publishes then carries.
    if resource_kind == Resource::RecordingConfiguration {
        await_recording_configuration_ready(ctx, region, resource_kind, &arn).await;
    }

    // The values the stack publishes are the ones that service reports for the resource it just
    // created: reading them back is also what establishes that the ARN the stack is about to
    // publish is one that service resolves. A resource it does not report right after it
    // answered the create is a FAILED create rather than a created one — the resource would
    // otherwise keep the ARN the naming rules computed as a stand-in, and the stack would publish
    // an ARN the owning service resolves nothing for.
    let read = read_operation(resource_kind);
    let reported = reported_resource(ctx, region, resource_kind, &arn)
        .await?
        .ok_or_else(|| Refusal {
            code: "InternalFailure".to_string(),
            message: format!(
                "the Amazon IVS low-latency control plane answered a created resource that its \
                 own {read} does not report"
            ),
        })?;
    Ok(Created {
        physical_resource_id: Some(arn.clone()),
        attributes: attributes_of(resource_kind, &reported, &arn),
    })
}

/// Apply a changed declaration to the low-latency resource the stack created, through the one
/// call of that service that changes a resource of that kind, or `Ok(None)` for a kind it
/// publishes no update for.
///
/// `UpdateChannel` takes a channel's `arn` with every member its create took bar the tags, and
/// `UpdatePlaybackRestrictionPolicy` takes a policy's `arn` with its two allow-lists, its
/// strict-origin flag and a new name — so a declaration restating one of those is applied to the
/// resource rather than replacing it. Every property of the other three kinds is fixed when the
/// resource is made ([`super::super::template::replacement_properties`]).
pub(super) async fn update_ivs_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    resource: &StoredResource,
    declared: &Value,
) -> Result<Option<Created>, Refusal> {
    let Some((operation, members)) = update_members(resource_kind) else {
        return Ok(None);
    };
    let arn = resource.physical_resource_id.clone();
    let mut request = Map::new();
    request.insert(ARN_MEMBER.to_string(), Value::String(arn.clone()));
    for property in members {
        if let Some(value) = declared.get(*property) {
            request.insert(lower_initial(property), camel_cased(value, 0)?);
        }
    }
    call_ivs(ctx, region, operation, Some(&Value::Object(request))).await?;
    // What the resource now reports is read off that service's own report of it, so the
    // attributes the stack publishes after a change are the ones a client's own read answers.
    let reported = reported_resource(ctx, region, resource_kind, &arn)
        .await?
        .unwrap_or(Value::Null);
    Ok(Some(Created::attributes(attributes_of(
        resource_kind,
        &reported,
        &arn,
    ))))
}

/// Delete the low-latency resource a stack created, by the ARN it was created under — this
/// resource's physical id.
///
/// One that service no longer holds (`ResourceNotFoundException`, judged on the CODE and never
/// on a message that carries the request's own values) is already in the state the delete asks
/// for — which is also what a stream key removed with the channel it belonged to answers.
pub(super) async fn delete_ivs_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<(), Refusal> {
    let mut request = Map::new();
    request.insert(
        ARN_MEMBER.to_string(),
        Value::String(physical_resource_id.to_string()),
    );
    match call_ivs(
        ctx,
        region,
        delete_operation(resource_kind),
        Some(&Value::Object(request)),
    )
    .await
    {
        Ok(_) => Ok(()),
        Err(refusal) if refusal.code == IVS_RESOURCE_NOT_FOUND => Ok(()),
        Err(refusal) => Err(refusal),
    }
}

/// The resource's configuration as that service reports it, for drift detection: its own read of
/// the resource this physical id names, under the properties the type declares those members as.
/// One that service no longer holds was deleted, which is what `None` reports.
pub(super) async fn describe_ivs_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    Ok(
        reported_resource(ctx, region, resource_kind, physical_resource_id)
            .await?
            .map(|reported| reported_as_properties(&reported, drift_members(resource_kind))),
    )
}

/// Which of the five a resource type is, or `None` for a type that is none of them — which is
/// what leaves every other type to the answer [`super::provisioner_for`] already gave it.
pub(super) fn ivs_provisioner_for(resource_type: &str) -> Option<Resource> {
    match resource_type {
        IVS_CHANNEL => Some(Resource::Channel),
        IVS_STREAM_KEY => Some(Resource::StreamKey),
        IVS_PLAYBACK_KEY_PAIR => Some(Resource::PlaybackKeyPair),
        IVS_RECORDING_CONFIGURATION => Some(Resource::RecordingConfiguration),
        IVS_PLAYBACK_RESTRICTION_POLICY => Some(Resource::PlaybackRestrictionPolicy),
        _ => None,
    }
}

/// The attributes one reported resource gives the stack: the ARN that service minted, plus the
/// read-only values it decided for the resource ([`reported_attributes`]).
///
/// A read-only value that service reports as nothing — or does not report at all, which is the
/// same statement about a value it has not drawn — is published EMPTY rather than left to the
/// stand-in the naming rules computed: what the type publishes is what that service answers for
/// the resource.
fn attributes_of(
    resource_kind: Resource,
    reported: &Value,
    arn: &str,
) -> BTreeMap<String, String> {
    let mut attributes = BTreeMap::new();
    attributes.insert(ARN_ATTRIBUTE.to_string(), arn.to_string());
    for (attribute, member) in reported_attributes(resource_kind) {
        let value = reported
            .get(member)
            .and_then(scalar_text)
            .unwrap_or_default();
        attributes.insert((*attribute).to_string(), value);
    }
    attributes
}

/// Wait until that service reports the recording configuration out of the `CREATING` it is made
/// in, so the stack reports the resource created once it is ready to record.
///
/// Returns as soon as it is no longer creating, and gives up after
/// [`RECORDING_CONFIGURATION_READY_CHECKS`] looks. A configuration that service does not hold,
/// and a read it refused, end the wait at once: neither says the configuration is coming up, and
/// the read the create makes next is what reports either.
async fn await_recording_configuration_ready(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    arn: &str,
) {
    for _ in 0..RECORDING_CONFIGURATION_READY_CHECKS {
        match reported_resource(ctx, region, resource_kind, arn).await {
            Ok(Some(reported)) => {
                let state = reported_text(&reported, STATE_MEMBER).unwrap_or_default();
                if state != RECORDING_CONFIGURATION_CREATING {
                    return;
                }
            }
            Ok(None) | Err(_) => return,
        }
        ::tokio::time::sleep(RECORDING_CONFIGURATION_READY_INTERVAL).await;
    }
}

/// That service's own report of ONE resource, by the ARN it minted for it, or `None` where it no
/// longer holds one under that ARN — judged on its own not-found CODE.
async fn reported_resource(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    resource_kind: Resource,
    physical_resource_id: &str,
) -> Result<Option<Value>, Refusal> {
    let mut request = Map::new();
    request.insert(
        ARN_MEMBER.to_string(),
        Value::String(physical_resource_id.to_string()),
    );
    match call_ivs(
        ctx,
        region,
        read_operation(resource_kind),
        Some(&Value::Object(request)),
    )
    .await
    {
        Ok(answered) => Ok(answered.get(record_member(resource_kind)).cloned()),
        Err(refusal) if refusal.code == IVS_RESOURCE_NOT_FOUND => Ok(None),
        Err(refusal) => Err(refusal),
    }
}

/// Call one operation of that service on the `restJson1` wire its model declares, on the URI that
/// operation's own `@http` binding states (`POST /<Operation>` for every one of them) and naming
/// the operation so a refusal is reported the way that service's own SDK raises it — which is
/// also what identifies the low-latency plane among the surfaces sharing the `ivs` signing name
/// ([`IVS_SIGNING_NAME`], stated once beside the real-time arms).
async fn call_ivs(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    operation: &str,
    request: Option<&Value>,
) -> Result<Value, Refusal> {
    call_rest_json_named(
        ctx,
        IVS_SIGNING_NAME,
        region,
        operation,
        "POST",
        &format!("/{operation}"),
        request,
    )
    .await
}

/// The call that creates a resource of one kind. A playback key pair is IMPORTED rather than
/// created — that service mints no key material, it records the material the declaration
/// supplies — which is why this is per kind rather than the type's noun with `Create` in front of
/// it.
fn create_operation(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Channel => "CreateChannel",
        Resource::StreamKey => "CreateStreamKey",
        Resource::PlaybackKeyPair => "ImportPlaybackKeyPair",
        Resource::RecordingConfiguration => "CreateRecordingConfiguration",
        Resource::PlaybackRestrictionPolicy => "CreatePlaybackRestrictionPolicy",
    }
}

/// The call that reads ONE resource of one kind, which is where the ARN and the read-only values
/// the stack publishes are read from.
fn read_operation(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Channel => "GetChannel",
        Resource::StreamKey => "GetStreamKey",
        Resource::PlaybackKeyPair => "GetPlaybackKeyPair",
        Resource::RecordingConfiguration => "GetRecordingConfiguration",
        Resource::PlaybackRestrictionPolicy => "GetPlaybackRestrictionPolicy",
    }
}

/// The call that removes a resource of one kind.
fn delete_operation(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Channel => "DeleteChannel",
        Resource::StreamKey => "DeleteStreamKey",
        Resource::PlaybackKeyPair => "DeletePlaybackKeyPair",
        Resource::RecordingConfiguration => "DeleteRecordingConfiguration",
        Resource::PlaybackRestrictionPolicy => "DeletePlaybackRestrictionPolicy",
    }
}

/// The member every create and every read of one kind answers the resource itself in, which is
/// where the ARN and the read-only values are read off. A channel's create answers the first
/// stream key beside the channel; this type publishes nothing of it, so the `channel` member is
/// the record either way.
fn record_member(resource_kind: Resource) -> &'static str {
    match resource_kind {
        Resource::Channel => "channel",
        Resource::StreamKey => "streamKey",
        Resource::PlaybackKeyPair => "keyPair",
        Resource::RecordingConfiguration => "recordingConfiguration",
        Resource::PlaybackRestrictionPolicy => "playbackRestrictionPolicy",
    }
}

/// The call that changes a resource of one kind and the properties it takes, or `None` for a kind
/// that service publishes no update of at all.
fn update_members(resource_kind: Resource) -> Option<(&'static str, &'static [&'static str])> {
    match resource_kind {
        Resource::Channel => Some((
            "UpdateChannel",
            &[
                "Name",
                "Authorized",
                "ContainerFormat",
                "InsecureIngest",
                "LatencyMode",
                "MultitrackInputConfiguration",
                "PlaybackRestrictionPolicyArn",
                "Preset",
                "RecordingConfigurationArn",
                "Type",
            ],
        )),
        Resource::PlaybackRestrictionPolicy => Some((
            "UpdatePlaybackRestrictionPolicy",
            &[
                "Name",
                "AllowedCountries",
                "AllowedOrigins",
                "EnableStrictOriginEnforcement",
            ],
        )),
        Resource::StreamKey
        | Resource::PlaybackKeyPair
        | Resource::RecordingConfiguration => None,
    }
}
