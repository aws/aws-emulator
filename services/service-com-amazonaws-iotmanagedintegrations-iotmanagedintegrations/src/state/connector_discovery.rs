// SPDX-License-Identifier: CC0-1.0

//! The DEVICE DISCOVERY a cloud connector carries out, and the devices it reports back.
//!
//! A discovery whose surface is a third-party cloud cannot be answered out of this store:
//! the devices on that surface are the connector's to find, and a `LAMBDA` endpoint is how
//! the connector is reached ([`super::CloudConnector::endpoint_config`]). So a started
//! discovery of that kind ASKS the connector — the same one hop the end-user activation
//! makes ([`super::connector_activation`]), under the connector operation that discovers
//! devices ([`DISCOVER_DEVICES_OPERATION`]), naming the discovery the connector is to report
//! under — and the connector reports what it found by calling `SendConnectorEvent` back with
//! `Operation=DEVICE_DISCOVERY`, whose devices this module projects onto the discovery's own
//! result.
//!
//! The two halves are therefore:
//!
//! * the HOP ([`discover_devices`]): made through this emulator, over the in-process
//!   transport the framework hands this crate and through the one Lambda client this crate
//!   builds ([`super::references`]) — nothing is dialled and no connection is opened — and
//!   bounded, so a connector that never answers cannot hold a start open for ever;
//! * the REPORT
//!   ([`super::ComAmazonawsIotmanagedintegrationsIotmanagedintegrationsState::record_connector_report`]):
//!   every device the connector named becomes one `DiscoveredDeviceSummary` of the named
//!   discovery, built from the report itself — the connector's device id and name, the
//!   device types its capability report's endpoints declare, the brand and model its
//!   metadata carries — and carrying the modification that the discoveries of this region
//!   have, or have not, reported the device before.
//!
//! Nothing here invents a device: a discovery whose connector reports none finds none.

use ::std::time::SystemTime;

use ::serde_json::{json, Value};

use crate::ops::types::{Device, DiscoveredDeviceSummary, MatterCapabilityReport};

use super::connector_activation::{
    HANDLED_RESPONSE_CODE, HEADER_MEMBER, OPERATION_NAME_MEMBER, PAYLOAD_MEMBER,
    RESPONSE_CODE_MEMBER,
};

/// The connector operation that SEARCHES the third-party cloud for the end user's devices,
/// which a started cloud discovery invokes the destination's connector for — named the way
/// this connector surface names its operations
/// ([`super::connector_activation::ACTIVATE_USER_OPERATION`]).
pub const DISCOVER_DEVICES_OPERATION: &str = "AWS.DiscoverDevices";

/// The member the discovery event names the DISCOVERY on: the id the connector reports its
/// devices back under, which is the one thing a connector needs to answer a discovery at all
/// ("The id for the device discovery job", `SendConnectorEvent$DeviceDiscoveryId`).
const DEVICE_DISCOVERY_ID_MEMBER: &str = "deviceDiscoveryId";

/// The member the discovery event names the CONNECTOR on: `SendConnectorEvent` is addressed
/// at a `ConnectorId` (`@required`, on the URI), so the connector is told which connector
/// this service reaches it as.
const CONNECTOR_ID_MEMBER: &str = "connectorId";

/// The member the discovery event names the ACCOUNT ASSOCIATION on: the cloud-to-cloud
/// association whose end user's devices are being discovered
/// (`StartDeviceDiscovery$AccountAssociationId`).
const ACCOUNT_ASSOCIATION_ID_MEMBER: &str = "accountAssociationId";

/// The text an `AuthenticationMaterial` of a cloud-discovered device opens with, and the
/// separator between its two variable parts.
///
/// A discovered device's `AuthenticationMaterial` is "the authentication material required
/// for connecting to the discovered device"
/// (`smithy_query(query="shape",shape="DiscoveredDeviceSummary")`), and for a device a CLOUD
/// discovery's connector reported it names that route: the fixed text below, the discovery
/// the device was reported under, and the connector's own id for the device. Both variable
/// parts come from the discovery and the report; nothing of it is invented.
const CLOUD_AUTHENTICATION_MATERIAL_PREFIX: &str = "CLOUD";
/// See [`CLOUD_AUTHENTICATION_MATERIAL_PREFIX`].
const AUTHENTICATION_MATERIAL_SEPARATOR: char = ':';

/// The longest `AuthMaterialString` the summary's own member admits (len 1..512), which is
/// what keeps a material built from two caller-supplied parts inside the shape it is
/// reported on.
const MAX_AUTH_MATERIAL_LENGTH: usize = 512;

/// The most connector devices one region's report index holds — one entry per connector
/// device a discovery of that region has reported, which outlives the discovery that
/// reported it, so it is capped like every other map keyed by something a request supplies:
/// past the cap the oldest entry is evicted. Same bound, for the same reason, as
/// [`super::MAX_DISCOVERY_LAST_SEEN`].
pub const MAX_CONNECTOR_DEVICE_REPORTS: usize = super::MAX_DISCOVERY_LAST_SEEN;

/// What a connector's answer to [`DISCOVER_DEVICES_OPERATION`] establishes about the
/// discovery — read for ATTRIBUTION only: the devices themselves arrive on the connector's
/// own `SendConnectorEvent` call, not in this answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectorDiscovery {
    /// The connector answered that it carried the discovery out.
    Accepted,
    /// The connector answered reporting the operation itself unhandled.
    Unhandled,
    /// Nothing was established: there was no connector function to ask, it could not be
    /// invoked, it raised, or it answered nothing this service can read.
    NotAsked,
}

/// Ask the cloud-connector function `lambda_arn` to discover the devices of the end user's
/// third-party account, reporting them under the discovery `discovery_id`.
///
/// Synchronous and bounded by [`super::connector_activation::CONNECTOR_DEADLINE`], exactly
/// as the activation hop beside it is: the connector reports its devices by calling back
/// into this service while it runs, so the start that asked waits for the run to end rather
/// than answering a discovery nothing has reported to yet. A function that could not be
/// invoked, one that RAISED (Lambda's `FunctionError`) and one that answered something other
/// than a JSON document each establish nothing — the discovery then reports whatever, if
/// anything, the connector did manage to send.
pub async fn discover_devices(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    lambda_arn: &str,
    event: &DiscoveryEvent<'_>,
) -> ConnectorDiscovery {
    let call = super::references::lambda_client(ctx, region, lambda_arn)
        .invoke()
        .function_name(lambda_arn)
        // "RequestResponse (default) – Invoke the function synchronously": the connector's
        // report arrives while the function runs, so there is nothing to carry on with until
        // the run ends.
        .invocation_type(::aws_sdk_lambda::types::InvocationType::RequestResponse)
        // A `Value` renders as JSON text infallibly, so there is no serialization failure
        // here that could hand the connector an event it cannot read.
        .payload(::aws_sdk_lambda::primitives::Blob::new(
            discover_devices_event(event).to_string().into_bytes(),
        ))
        .send();
    let answered = match ::tokio::time::timeout(
        super::connector_activation::CONNECTOR_DEADLINE,
        call,
    )
    .await
    {
        Ok(answered) => answered,
        Err(_elapsed) => {
            ::tracing::warn!(
                lambda = ?lambda_arn,
                "the cloud connector did not answer the device discovery in time"
            );
            return ConnectorDiscovery::NotAsked;
        }
    };
    let output = match answered {
        Ok(output) => output,
        Err(error) => {
            // An assembly with no Lambda to ask lands here too, so this establishes nothing
            // about the discovery. The caller's own value is rendered in its escaped `Debug`
            // form, so a value carrying a newline cannot forge a log line.
            ::tracing::warn!(
                lambda = ?lambda_arn,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "a cloud connector could not be invoked for the device discovery"
            );
            return ConnectorDiscovery::NotAsked;
        }
    };
    if output
        .function_error
        .as_deref()
        .is_some_and(|signal| !signal.trim().is_empty())
    {
        ::tracing::warn!(
            lambda = ?lambda_arn,
            "the cloud connector raised while discovering devices"
        );
        return ConnectorDiscovery::NotAsked;
    }
    let bytes = output
        .payload
        .map(::aws_sdk_lambda::primitives::Blob::into_inner)
        .unwrap_or_default();
    match ::serde_json::from_slice::<Value>(&bytes) {
        Ok(answer) => discovery_of(&answer),
        Err(error) => {
            ::tracing::warn!(
                lambda = ?lambda_arn,
                error = %error,
                "a cloud connector answered the device discovery with no JSON document"
            );
            ConnectorDiscovery::NotAsked
        }
    }
}

/// What the discovery event names: the discovery the connector reports under, the connector
/// it is reached as, and the account association whose end user's devices are searched for.
#[derive(Debug, Clone, Copy)]
pub struct DiscoveryEvent<'a> {
    pub discovery_id: &'a str,
    pub connector_id: &'a str,
    pub account_association_id: Option<&'a str>,
}

/// The event a connector is handed for [`DISCOVER_DEVICES_OPERATION`]: the operation it is
/// being asked to carry out and what it needs to report the devices it finds, on the
/// `payload` of the exchange envelope — the same envelope the activation event uses, since
/// it is the same connector surface.
///
/// Nothing else is put on it. The credentials the connector reaches the third-party cloud
/// with live in the Secrets Manager secret its destination names, whose CONTENT this
/// emulator never reads ([`super::supplied_secrets_manager_arn`]), so any further member
/// here could only be invented.
pub fn discover_devices_event(event: &DiscoveryEvent<'_>) -> Value {
    let mut payload = ::serde_json::Map::new();
    payload.insert(
        OPERATION_NAME_MEMBER.to_string(),
        json!(DISCOVER_DEVICES_OPERATION),
    );
    payload.insert(
        DEVICE_DISCOVERY_ID_MEMBER.to_string(),
        json!(event.discovery_id),
    );
    payload.insert(CONNECTOR_ID_MEMBER.to_string(), json!(event.connector_id));
    if let Some(association) = event.account_association_id {
        payload.insert(
            ACCOUNT_ASSOCIATION_ID_MEMBER.to_string(),
            json!(association),
        );
    }
    json!({ PAYLOAD_MEMBER: Value::Object(payload) })
}

/// What `answer` — the JSON document a connector answered [`DISCOVER_DEVICES_OPERATION`]
/// with — establishes about the discovery, on the same envelope reading as the activation
/// beside it: an answer whose envelope reports any response code other than the handled one
/// is a connector that did not carry the discovery out.
pub fn discovery_of(answer: &Value) -> ConnectorDiscovery {
    let reported = answer
        .get(HEADER_MEMBER)
        .and_then(|header| header.get(RESPONSE_CODE_MEMBER));
    match reported {
        None => ConnectorDiscovery::Accepted,
        Some(code) if code.as_i64() == Some(HANDLED_RESPONSE_CODE) => ConnectorDiscovery::Accepted,
        Some(_) => ConnectorDiscovery::Unhandled,
    }
}

/// What a connector REPORTED about one device, as a later report of the same device is
/// compared against to classify it ([`super::DISCOVERY_MODIFICATION_UPDATED`] against
/// [`super::DISCOVERY_MODIFICATION_NO_CHANGE`]).
///
/// The facts are the ones the discovered-device summary reports out of the report itself;
/// the discovery it was reported under and the instant it was reported are not among them,
/// since every report differs in those.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportedDeviceFacts {
    pub connector_device_name: Option<String>,
    pub device_types: Option<Vec<String>>,
    pub brand: Option<String>,
    pub model: Option<String>,
}

/// One region's record of a connector device an earlier discovery reported: what was
/// reported about it, and when — the instant being what the index's own bound evicts by.
#[derive(Debug, Clone)]
pub struct ReportedConnectorDevice {
    pub reported_at: SystemTime,
    pub facts: ReportedDeviceFacts,
}

/// The facts [`ReportedDeviceFacts`] holds, read off the device the connector reported.
pub fn reported_device_facts(device: &Device) -> ReportedDeviceFacts {
    ReportedDeviceFacts {
        connector_device_name: reported_device_name(device),
        device_types: reported_device_types(&device.capability_report),
        brand: reported_metadata_value(device, BRAND_METADATA_MEMBER),
        model: reported_metadata_value(device, MODEL_METADATA_MEMBER),
    }
}

/// The member of a reported device's `DeviceMetadata` that names its brand, and the one that
/// names its model — the facts the discovered-device summary reports on its own `Brand` and
/// `Model` members.
///
/// `DeviceMetadata` is a `document` (`smithy_query(query="shape",shape="Device")`), so the
/// model declares no member of it; these are the names the metadata of a reported device
/// carries them under, matched without regard to case because a document's keys are the
/// connector's own spelling rather than a modelled member name.
const BRAND_METADATA_MEMBER: &str = "brand";
/// See [`BRAND_METADATA_MEMBER`].
const MODEL_METADATA_MEMBER: &str = "model";

/// The `DiscoveredDeviceSummary` the discovery `discovery_id` reports for the device
/// `device` its connector named at `reported_at`, with the `DiscoveryModification` the store
/// computed for it and the managed thing this region holds for it, if any.
///
/// Every member comes from the REPORT or from this store: nothing is defaulted and nothing
/// invented. A value the report carries outside the member's own modelled shape is reported
/// as absent rather than on a member whose shape forbids it, which is how this service
/// reports every other projected value ([`super::device_types_of`]).
pub fn reported_device_summary(
    discovery_id: &str,
    device: &Device,
    modification: &str,
    managed_thing_id: Option<String>,
    reported_at: SystemTime,
) -> DiscoveredDeviceSummary {
    let facts = reported_device_facts(device);
    DiscoveredDeviceSummary {
        connector_device_id: Some(device.connector_device_id.clone()),
        connector_device_name: facts.connector_device_name,
        device_types: facts.device_types,
        managed_thing_id,
        modification: Some(modification.to_string()),
        discovered_at: Some(super::timestamp(reported_at)),
        brand: facts.brand,
        model: facts.model,
        authentication_material: cloud_authentication_material(
            discovery_id,
            &device.connector_device_id,
        ),
    }
}

/// The `ConnectorDeviceName` a reported device is summarised under: the name the connector
/// gave it, where that name satisfies the member's own shape (`ConnectorDeviceName`, which
/// the report carries it on too, so a reported name always does).
fn reported_device_name(device: &Device) -> Option<String> {
    device
        .connector_device_name
        .as_deref()
        .filter(|name| !name.is_empty())
        .map(str::to_string)
}

/// The `DeviceTypes` a reported device is summarised under: the device types the endpoints
/// of its capability report declare ("The type of device",
/// `smithy_query(query="shape",shape="MatterCapabilityReportEndpoint")` -> `deviceTypes`),
/// in the order the report declares them and each one once.
///
/// That member is where a capability report states what KIND of device it describes, and it
/// targets the very `DeviceTypes` list the summary reports — so the summary's types are the
/// report's own, never a name derived from them. A report whose endpoints declare none is
/// summarised with no device type rather than with an empty list, since `DeviceTypeList`
/// reports a device's types and a device whose report names none has none to report.
///
/// The walk is bounded by this code rather than only by the constraint walk ahead of a
/// handler: at most [`MAX_REPORT_ENDPOINTS`] endpoints and
/// [`MAX_ENDPOINT_DEVICE_TYPES`] types of each are read, and a type already held is found by
/// HASH rather than by a scan of the ones before it — so one report cannot make this cost
/// grow with the square of what it declares.
pub fn reported_device_types(report: &MatterCapabilityReport) -> Option<Vec<String>> {
    let mut held: ::std::collections::HashSet<&str> = ::std::collections::HashSet::new();
    let mut types: Vec<String> = Vec::new();
    for endpoint in report.endpoints.iter().take(MAX_REPORT_ENDPOINTS) {
        for device_type in endpoint
            .device_types
            .iter()
            .take(MAX_ENDPOINT_DEVICE_TYPES)
        {
            if !device_type.is_empty() && held.insert(device_type.as_str()) {
                types.push(device_type.clone());
            }
        }
    }
    Some(types).filter(|types| !types.is_empty())
}

/// The most endpoints of one capability report, and the most device types of one endpoint,
/// that are read out of a report.
///
/// Both are the MODEL's own bounds on those lists
/// (`smithy_query(query="shape",shape="MatterCapabilityReport")` ->
/// `MatterCapabilityReportEndpoints` and
/// `smithy_query(query="shape",shape="MatterCapabilityReportEndpoint")` -> `DeviceTypes`, each
/// `@length(0..50)`), restated here so the work one report can drive is bounded by this code
/// too and not only by the constraint walk that refuses an oversized list before a handler
/// runs.
const MAX_REPORT_ENDPOINTS: usize = 50;
/// See [`MAX_REPORT_ENDPOINTS`].
const MAX_ENDPOINT_DEVICE_TYPES: usize = 50;

/// The value the reported device's `DeviceMetadata` carries under `member`, where it is a
/// string the summary's `Brand`/`Model` member admits (len 1..128, `^[A-Za-z0-9-_ ]+$`).
///
/// The key is matched without regard to case: `DeviceMetadata` is a document, so its keys
/// are the connector's own spelling rather than modelled member names. A value outside the
/// member's shape, or of another JSON type, is reported as absent.
fn reported_metadata_value(device: &Device, member: &str) -> Option<String> {
    let ::aws_smithy_types::Document::Object(metadata) = device.device_metadata.as_ref()? else {
        return None;
    };
    metadata
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(member))
        .and_then(|(_, value)| match value {
            ::aws_smithy_types::Document::String(text) => Some(text.as_str()),
            _ => None,
        })
        .filter(|text| {
            (1..=MAX_BRAND_OR_MODEL_LENGTH).contains(&text.chars().count())
                && text
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || "-_ ".contains(character))
        })
        .map(str::to_string)
}

/// The longest `Brand` and `Model` the summary's own members admit (len 1..128).
const MAX_BRAND_OR_MODEL_LENGTH: usize = 128;

/// The `AuthenticationMaterial` a device a CLOUD discovery's connector reported is
/// summarised under: [`CLOUD_AUTHENTICATION_MATERIAL_PREFIX`], the discovery the device was
/// reported under, and the connector's own id for the device, held apart by
/// [`AUTHENTICATION_MATERIAL_SEPARATOR`].
///
/// `None` where the value that builds would fall outside the member's own shape
/// (`AuthMaterialString`, len 1..512, whose pattern admits neither a dot nor a comma, both
/// of which a `ConnectorDeviceId` may carry): the material is then not reported, rather than
/// reported on a member whose shape forbids it.
pub fn cloud_authentication_material(
    discovery_id: &str,
    connector_device_id: &str,
) -> Option<String> {
    let material = format!(
        "{CLOUD_AUTHENTICATION_MATERIAL_PREFIX}{AUTHENTICATION_MATERIAL_SEPARATOR}\
         {discovery_id}{AUTHENTICATION_MATERIAL_SEPARATOR}{connector_device_id}"
    );
    (material.chars().count() <= MAX_AUTH_MATERIAL_LENGTH
        && material.chars().all(|character| {
            character.is_ascii_alphanumeric() || AUTH_MATERIAL_PUNCTUATION.contains(character)
        }))
    .then_some(material)
}

/// The punctuation `AuthMaterialString` admits beside letters and digits, read off the
/// member's own pattern
/// (`smithy_query(query="shape",shape="DiscoveredDeviceSummary")` -> `AuthenticationMaterial`,
/// `^[0-9A-Za-z!#$%&()*\+\-;<=>?@^_`{|}~\/: {},\\"]+$`).
const AUTH_MATERIAL_PUNCTUATION: &str = "!#$%&()*+-;<=>?@^_`{|}~/: {},\\\"";

impl super::ComAmazonawsIotmanagedintegrationsIotmanagedintegrationsState {
    /// The cloud connector a discovery against the account association `account_association_id`
    /// of `region` is carried out by: the `CloudConnectorId` of the C2C connector the
    /// destination that association was created against names, and the `arn` of its `LAMBDA`
    /// endpoint.
    ///
    /// `None` where there is no connector to ask — this region holds no such association or
    /// destination, the connector it names is gone, or that connector's endpoint configures no
    /// Lambda at all — which is what leaves a discovery with nothing asked
    /// ([`ConnectorDiscovery::NotAsked`]). A pure READ of all three records.
    pub fn association_connector_endpoint(
        &self,
        region: &str,
        account_association_id: &str,
    ) -> Option<(String, String)> {
        let association = self.account_association_in(region, account_association_id)?;
        let destination =
            self.connector_destination_in(region, &association.connector_destination_id)?;
        let connector = self.cloud_connector_in(region, &destination.cloud_connector_id)?;
        let lambda_arn = connector.endpoint_config.lambda.as_ref()?.arn.clone();
        Some((connector.id.clone(), lambda_arn))
    }

    /// The managed thing `region` holds for the connector device `connector_device_id`, if
    /// any — "the identifier of the managed thing created for this discovered device, if one
    /// exists" (`smithy_query(query="shape",shape="DiscoveredDeviceSummary")`), which is the
    /// thing whose stored `ConnectorDeviceId` attribute is that id.
    pub fn managed_thing_for_connector_device(
        &self,
        region: &str,
        connector_device_id: &str,
    ) -> Option<String> {
        self.managed_thing_order
            .iter()
            .filter_map(|id| self.managed_things.get(id))
            .filter(|thing| thing.region == region)
            .find(|thing| {
                super::CONNECTOR_DEVICE_ID.of(thing).as_deref() == Some(connector_device_id)
            })
            .map(|thing| thing.id.clone())
    }

    /// The `DiscoveryModification` a report of the connector device `connector_device_id`
    /// carries in `region`: a device no earlier discovery of this region reported is
    /// [`super::DISCOVERY_MODIFICATION_DISCOVERED`]; one an earlier discovery reported is
    /// [`super::DISCOVERY_MODIFICATION_UPDATED`] when what is reported about it has changed
    /// since, and [`super::DISCOVERY_MODIFICATION_NO_CHANGE`] when it has not — the same rule
    /// a hub discovery classifies a managed thing by ([`Self::discovery_modification`]), read
    /// in ONE lookup rather than a scan over the stored discoveries.
    pub fn connector_device_modification(
        &self,
        region: &str,
        connector_device_id: &str,
        facts: &ReportedDeviceFacts,
    ) -> &'static str {
        match self
            .connector_device_reports
            .get(&super::RegionalName::new(region, connector_device_id))
        {
            None => super::DISCOVERY_MODIFICATION_DISCOVERED,
            Some(held) if held.facts != *facts => super::DISCOVERY_MODIFICATION_UPDATED,
            Some(_) => super::DISCOVERY_MODIFICATION_NO_CHANGE,
        }
    }

    /// Record, on the discovery `discovery_id` of `region`, the devices a connector reported
    /// for it at `reported_at` — the one place a connector's report enters the store.
    ///
    /// Each device becomes one `DiscoveredDeviceSummary` of that discovery's result, which is
    /// what `ListDiscoveredDevices` pages over. A device the discovery already holds is
    /// REPLACED by what was reported now, keeping the modification it was classified with when
    /// that discovery first saw it, so a connector that reports a device twice leaves the
    /// discovery holding it once. The result stays bounded by
    /// [`super::MAX_DISCOVERED_DEVICES_PER_DISCOVERY`] — a report past it leaves the
    /// discovery's earlier devices in place — and the report index by
    /// [`MAX_CONNECTOR_DEVICE_REPORTS`].
    ///
    /// Answers how many devices the discovery holds as a result; `None` where `region` holds
    /// no discovery under that id, which the caller refuses rather than records.
    pub fn record_connector_report(
        &mut self,
        region: &str,
        discovery_id: &str,
        devices: &[Device],
        reported_at: SystemTime,
    ) -> Option<usize> {
        self.device_discovery_in(region, discovery_id)?;
        // At most one discovery's worth of devices is read out of ONE event, so neither the
        // work this call does nor the memory it retains grows with the length of a list the
        // model puts no bound on.
        for device in devices
            .iter()
            .take(super::MAX_DISCOVERED_DEVICES_PER_DISCOVERY)
        {
            let facts = reported_device_facts(device);
            let modification =
                self.connector_device_modification(region, &device.connector_device_id, &facts);
            let managed_thing_id =
                self.managed_thing_for_connector_device(region, &device.connector_device_id);
            let summary = reported_device_summary(
                discovery_id,
                device,
                modification,
                managed_thing_id,
                reported_at,
            );
            self.connector_device_reports.insert(
                super::RegionalName::new(region, &device.connector_device_id),
                ReportedConnectorDevice { reported_at, facts },
            );
            if let Some(discovery) = self.device_discoveries.get_mut(discovery_id) {
                let held = discovery.discovered_devices.iter().position(|reported| {
                    reported.connector_device_id.as_deref()
                        == Some(device.connector_device_id.as_str())
                });
                match held.and_then(|at| discovery.discovered_devices.get_mut(at)) {
                    Some(reported) => {
                        // The discovery classified this device when it first saw it; seeing it
                        // again inside the same discovery is not a second classification.
                        let modification = reported.modification.clone();
                        *reported = DiscoveredDeviceSummary {
                            modification,
                            ..summary
                        };
                    }
                    None => {
                        if discovery.discovered_devices.len()
                            < super::MAX_DISCOVERED_DEVICES_PER_DISCOVERY
                        {
                            discovery.discovered_devices.push(summary);
                        }
                    }
                }
            }
        }
        self.make_room_for_connector_device_reports();
        self.device_discovery_in(region, discovery_id)
            .map(|discovery| discovery.discovered_devices.len())
    }

    /// Evict the oldest connector-device reports while the index is past
    /// [`MAX_CONNECTOR_DEVICE_REPORTS`], so recording one more cannot push it beyond the cap.
    pub fn make_room_for_connector_device_reports(&mut self) {
        while self.connector_device_reports.len() > MAX_CONNECTOR_DEVICE_REPORTS {
            let oldest = self
                .connector_device_reports
                .iter()
                .min_by_key(|(_, reported)| reported.reported_at)
                .map(|(key, _)| key.clone());
            match oldest {
                Some(key) => {
                    self.connector_device_reports.remove(&key);
                }
                None => break,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        cloud_authentication_material, discover_devices_event, discovery_of, reported_device_types,
        ConnectorDiscovery, DiscoveryEvent, DISCOVER_DEVICES_OPERATION,
    };

    use crate::ops::types::{Device, MatterCapabilityReport, MatterCapabilityReportEndpoint};

    use ::serde_json::{json, Value};

    /// One capability report whose endpoints declare `types`, each endpoint carrying one of
    /// the lists given.
    fn report(endpoints: &[&[&str]]) -> MatterCapabilityReport {
        MatterCapabilityReport {
            version: "1.0.0".to_string(),
            node_id: None,
            endpoints: endpoints
                .iter()
                .enumerate()
                .map(|(at, types)| MatterCapabilityReportEndpoint {
                    id: at.to_string(),
                    device_types: types.iter().map(|value| (*value).to_string()).collect(),
                    clusters: Vec::new(),
                    parts: None,
                    semantic_tags: None,
                    client_clusters: None,
                })
                .collect(),
        }
    }

    /// RULE: the device types a reported device is summarised under are the ones the
    /// endpoints of its capability report declare, in the order declared and each once.
    ///
    /// The rows differ along the SHAPE of the report, which is what the rule generalises
    /// over: one endpoint with one type, one with several, several endpoints, the same type
    /// on two endpoints, an endpoint declaring none, and a report with no endpoint at all.
    #[test]
    fn the_device_types_are_the_ones_the_capability_report_declares() {
        let rows: Vec<(&str, MatterCapabilityReport, Option<Vec<&str>>)> = vec![
            (
                "one endpoint declaring one type",
                report(&[&["On/Off Light"]]),
                Some(vec!["On/Off Light"]),
            ),
            (
                "one endpoint declaring several types",
                report(&[&["Dimmable Light", "On/Off Light"]]),
                Some(vec!["Dimmable Light", "On/Off Light"]),
            ),
            (
                "two endpoints each declaring a type",
                report(&[&["On/Off Light"], &["Color Temperature Light"]]),
                Some(vec!["On/Off Light", "Color Temperature Light"]),
            ),
            (
                "the same type declared by two endpoints",
                report(&[&["On/Off Light"], &["On/Off Light"]]),
                Some(vec!["On/Off Light"]),
            ),
            ("an endpoint declaring none", report(&[&[]]), None),
            ("a report with no endpoint", report(&[]), None),
        ];

        for (case, report, expected) in rows {
            let actual = reported_device_types(&report);
            let expected: Option<Vec<String>> = expected.map(|types| {
                types
                    .into_iter()
                    .map(::std::string::ToString::to_string)
                    .collect()
            });
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a cloud-discovered device's authentication material names the route it is
    /// reached over — the fixed text, the discovery it was reported under and the connector's
    /// own id for it — and is reported only where that value stays inside the member's own
    /// shape.
    ///
    /// The rows differ along the FORM of the connector's device id, which is the variable
    /// part the member's pattern constrains: a plain id, one carrying the punctuation the
    /// member admits, one carrying a dot (which `ConnectorDeviceId` admits and
    /// `AuthMaterialString` does not), one carrying a comma (which both admit), and one long
    /// enough to take the value past the member's length.
    #[test]
    fn the_authentication_material_names_the_discovery_and_the_device() {
        // One id long enough that the material built from it is past the member's length.
        let overlong = "d".repeat(512);
        let rows: Vec<(&str, &str, &str, Option<String>)> = vec![
            (
                "a plain connector device id",
                "d1scovery",
                "partner-device-1",
                Some("CLOUD:d1scovery:partner-device-1".to_string()),
            ),
            (
                "an id carrying an at sign and an underscore",
                "d1scovery",
                "device_1@partner",
                Some("CLOUD:d1scovery:device_1@partner".to_string()),
            ),
            ("an id carrying a dot", "d1scovery", "device.one", None),
            (
                "an id carrying a comma, which the member admits",
                "d1scovery",
                "device,one",
                Some("CLOUD:d1scovery:device,one".to_string()),
            ),
            (
                "an id that takes the material past its length",
                "d1scovery",
                &overlong,
                None,
            ),
        ];

        for (case, discovery, device, expected) in rows {
            let actual = cloud_authentication_material(discovery, device);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the event a connector is handed names the operation it is being asked to carry
    /// out and the discovery it is to report its devices under, on the payload of the
    /// exchange envelope — which is where a connector function reads them from.
    #[test]
    fn the_event_names_the_operation_and_the_discovery() {
        let event = discover_devices_event(&DiscoveryEvent {
            discovery_id: "d1scovery",
            connector_id: "connector-1",
            account_association_id: Some("a55ociation"),
        });
        let payload = event.get("payload").expect("the event carries a payload");
        for (member, expected) in [
            ("operationName", DISCOVER_DEVICES_OPERATION),
            ("deviceDiscoveryId", "d1scovery"),
            ("connectorId", "connector-1"),
            ("accountAssociationId", "a55ociation"),
        ] {
            let actual = payload.get(member).and_then(Value::as_str);
            assert_eq!(
                actual,
                Some(expected),
                "case {member:?}: expected {expected:?} on the event's payload, got {event:?}"
            );
        }

        // An association the request named none of is not named on the event.
        let unassociated = discover_devices_event(&DiscoveryEvent {
            discovery_id: "d1scovery",
            connector_id: "connector-1",
            account_association_id: None,
        });
        assert!(
            unassociated
                .get("payload")
                .and_then(|payload| payload.get("accountAssociationId"))
                .is_none(),
            "case \"no account association\": expected no association member, got {unassociated:?}"
        );
    }

    /// RULE: only an answer whose envelope reports the operation HANDLED is a connector that
    /// carried the discovery out; any other response code is one that did not.
    ///
    /// The rows differ along the FORM of the answer's envelope, which is what the rule reads.
    #[test]
    fn the_answer_says_whether_the_connector_carried_the_discovery_out() {
        let rows: Vec<(&str, Value, ConnectorDiscovery)> = vec![
            (
                "an envelope reporting the operation handled",
                json!({"header": {"responseCode": 200}, "payload": {}}),
                ConnectorDiscovery::Accepted,
            ),
            (
                "an answer carrying no envelope at all",
                json!({"payload": {}}),
                ConnectorDiscovery::Accepted,
            ),
            (
                "an envelope reporting the operation unhandled",
                json!({"header": {"responseCode": 400}}),
                ConnectorDiscovery::Unhandled,
            ),
            (
                "an envelope whose response code is no integer",
                json!({"header": {"responseCode": "200"}}),
                ConnectorDiscovery::Unhandled,
            ),
        ];

        for (case, answer, expected) in rows {
            let actual = discovery_of(&answer);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// The region every store case below is recorded in.
    const REGION: &str = "eu-west-1";

    /// One device a connector reports: `id`, named after it, with one on/off-light endpoint
    /// and metadata naming `brand`.
    fn reported_device(id: &str, brand: &str) -> Device {
        Device {
            connector_device_id: id.to_string(),
            connector_device_name: Some(format!("device {id}")),
            capability_report: report(&[&["On/Off Light"]]),
            capability_schemas: None,
            device_metadata: Some(::aws_smithy_types::Document::Object(
                [(
                    "Brand".to_string(),
                    ::aws_smithy_types::Document::String(brand.to_string()),
                )]
                .into_iter()
                .collect(),
            )),
        }
    }

    /// One started discovery of [`REGION`], recorded under `id`.
    fn started_discovery(
        id: &str,
        started_at: ::std::time::SystemTime,
    ) -> super::super::DeviceDiscovery {
        super::super::DeviceDiscovery {
            id: id.to_string(),
            arn: super::super::device_discovery_arn(REGION, id),
            region: REGION.to_string(),
            discovery_type: "CLOUD".to_string(),
            controller_id: None,
            connector_association_id: None,
            account_association_id: None,
            started_at,
            finishes_at: started_at + super::super::DEVICE_DISCOVERY_DURATION,
            outcome: super::super::DEVICE_DISCOVERY_STATUS_SUCCEEDED.to_string(),
            tags: ::std::collections::HashMap::new(),
            discovered_devices: Vec::new(),
            sequence: 0,
        }
    }

    /// The `Modification` the discovery `id` reported for the device `device`.
    fn modification_of(
        store: &super::super::ComAmazonawsIotmanagedintegrationsIotmanagedintegrationsState,
        id: &str,
        device: &str,
    ) -> Option<String> {
        store
            .device_discovery_in(REGION, id)?
            .discovered_devices
            .iter()
            .find(|reported| reported.connector_device_id.as_deref() == Some(device))?
            .modification
            .clone()
    }

    /// RULE: a device a connector reports is recorded on the discovery the event names, and
    /// carries the modification this region's discoveries give it — first reported, reported
    /// again unchanged, or reported again differently — while a discovery this region does not
    /// hold records nothing at all.
    #[test]
    fn a_reported_device_is_recorded_on_the_discovery_it_is_reported_for() {
        let mut store =
            super::super::ComAmazonawsIotmanagedintegrationsIotmanagedintegrationsState::default();
        let at = ::std::time::SystemTime::now();
        for id in ["first", "second", "third"] {
            store.insert_device_discovery(started_discovery(id, at));
        }

        // (case, the discovery reported to, the device reported, the modification expected)
        let rows: Vec<(&str, &str, Device, &str)> = vec![
            (
                "a device no earlier discovery reported",
                "first",
                reported_device("dev1", "Lumen Works"),
                super::super::DISCOVERY_MODIFICATION_DISCOVERED,
            ),
            (
                "the same device reported again unchanged",
                "second",
                reported_device("dev1", "Lumen Works"),
                super::super::DISCOVERY_MODIFICATION_NO_CHANGE,
            ),
            (
                "the same device reported again with another brand",
                "third",
                reported_device("dev1", "Other Works"),
                super::super::DISCOVERY_MODIFICATION_UPDATED,
            ),
        ];

        for (case, discovery, device, expected) in rows {
            let held = store.record_connector_report(REGION, discovery, &[device], at);
            assert_eq!(
                held,
                Some(1),
                "case {case:?}: expected the discovery to hold the one device, got {held:?}"
            );
            let actual = modification_of(&store, discovery, "dev1");
            assert_eq!(
                actual.as_deref(),
                Some(expected),
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }

        // A device reported TWICE inside one discovery is held once, keeping the
        // classification that discovery gave it when it first saw the device.
        let held = store.record_connector_report(
            REGION,
            "first",
            &[reported_device("dev1", "Other Works")],
            at,
        );
        assert_eq!(
            held,
            Some(1),
            "case \"a device reported twice in one discovery\": expected one device, got {held:?}"
        );
        let actual = modification_of(&store, "first", "dev1");
        assert_eq!(
            actual.as_deref(),
            Some(super::super::DISCOVERY_MODIFICATION_DISCOVERED),
            "case \"a device reported twice in one discovery\": expected the classification of \
             the first report, got {actual:?}"
        );

        // A discovery this region does not hold records nothing, and neither does one another
        // region started.
        for (case, region, discovery) in [
            ("an id nothing started", REGION, "nothingstartedthis"),
            ("another region's endpoint", "us-east-1", "first"),
        ] {
            let held = store.record_connector_report(
                region,
                discovery,
                &[reported_device("dev2", "Lumen Works")],
                at,
            );
            assert_eq!(
                held, None,
                "case {case:?}: expected no discovery to record against, got {held:?}"
            );
        }
    }
}
