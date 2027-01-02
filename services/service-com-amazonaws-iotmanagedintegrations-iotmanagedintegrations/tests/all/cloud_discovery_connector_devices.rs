// SPDX-License-Identifier: CC0-1.0

//! The CONNECTOR behind a third-party-connected device discovery, run: a `CLOUD` discovery
//! started against an account association whose cloud connector is a Lambda function really
//! invokes that function, and lists exactly the devices that function reported back.
//!
//! THE RULE: searching a third-party cloud for an end user's devices is the CONNECTOR's work,
//! so `StartDeviceDiscovery` for a third-party-connected discovery asks the cloud connector of
//! the destination its account association points at — the function its `LAMBDA` endpoint
//! names — to discover them, naming the discovery it started; the connector reports what it
//! found by calling `SendConnectorEvent` back with `Operation=DEVICE_DISCOVERY` and that
//! discovery's id, and every device it names becomes one item of that discovery's
//! `ListDiscoveredDevices`, carrying the connector's own device id and name, the device types
//! its capability report's endpoints declare, the brand and model its metadata carries, the
//! modification this region's discoveries give it and the authentication material naming the
//! discovery and the device. The discovery itself leaves `RUNNING` when the clock makes its run
//! due, reporting `SUCCEEDED` with the `DiscoveryType` and `AccountAssociationId` it was started
//! for — or `FAILED`, where the connector answered that it did not carry the discovery out.
//!
//! What the rows span — what the connector REPORTS, which is what the rule generalises over:
//! one device with one device type and full metadata, two devices of which one declares several
//! device types over several endpoints and carries no metadata at all, a connector that reports
//! no device whatsoever, and a connector that reports the discovery itself as not carried out —
//! whose discovery comes to the modelled failure rather than to a success with no device. Every
//! row drives the same trace; only the report differs.
//!
//! Lambda is mounted beside this service on ONE shared engine, exactly as the assembled router
//! mounts them, and every connector function here is created through Lambda's OWN
//! `CreateFunction` with a real deployment archive whose handler RUNS and calls this service
//! back through the SDK its runtime supplies — so a row that passes is a row where this service
//! really handed that handler the discovery event and really recorded what it answered with. A
//! handler asked for any other operation answers a failure, which no passing row sees.

use std::io::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_iotmanagedintegrations_iotmanagedintegrations::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every call below is signed for.
const REGION: &str = "eu-west-1";

/// The account id every generated emulator presents (`engine::EMULATOR_ACCOUNT_ID`).
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The routes under test (`smithy_query(query="digest")`: POST `/cloud-connectors`, POST
/// `/connector-destinations`, POST `/account-associations`, POST `/device-discoveries`, GET
/// `/device-discoveries/{Identifier}`, GET `/device-discoveries/{Identifier}/devices`, POST
/// `/connector-event/{ConnectorId}`).
const CONNECTORS: &str = "/cloud-connectors";
const CONNECTOR_DESTINATIONS: &str = "/connector-destinations";
const ASSOCIATIONS: &str = "/account-associations";
const DISCOVERIES: &str = "/device-discoveries";
const CONNECTOR_EVENT: &str = "/connector-event";

/// Where Lambda binds `CreateFunction` and the read of one function's configuration.
const LAMBDA_FUNCTIONS: &str = "/2015-03-31/functions";

/// The `DeviceDiscoveryStatus` values a job reports
/// (`smithy_query(query="shape",shape="DeviceDiscoveryStatus")`).
const RUNNING: &str = "RUNNING";
const SUCCEEDED: &str = "SUCCEEDED";
const FAILED: &str = "FAILED";

/// The `DiscoveryModification` a device no earlier discovery of the region reported carries
/// (`smithy_query(query="shape",shape="DiscoveryModification")`).
const DISCOVERED: &str = "DISCOVERED";

/// The `DiscoveryType` a third-party-connected discovery is started with.
const CLOUD: &str = "CLOUD";

/// The `State` a function AWS Lambda takes invocations on reports; "during this time, you
/// can't invoke or modify the function" is what every other state means for an invocation.
const STATE_ACTIVE: &str = "Active";

/// How long this suite waits for a created function to leave the provisioning window Lambda
/// refuses invocations in, how long it waits for a discovery to leave `RUNNING`, and how often
/// it looks. Generous: what a row asserts is what the connector reported, never how quickly
/// this host got there.
const ACTIVE_BUDGET: Duration = Duration::from_secs(120);
const TERMINAL_BUDGET: Duration = Duration::from_secs(120);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The environment variables the connector reads what to answer out of, so ONE handler serves
/// every row: the devices it reports, and the response code it reports its own outcome with.
const DISCOVERED_DEVICES_VARIABLE: &str = "DISCOVERED_DEVICES";
const ANSWER_CODE_VARIABLE: &str = "ANSWER_CODE";

/// The connector implementation. Asked to discover devices, it reports the devices its own
/// environment names by calling this service back — which is what a C2C connector does — and
/// answers with the response code its environment names; a code other than the handled one is a
/// connector reporting that it did NOT carry the discovery out, and it reports no device then.
/// Any OTHER operation it is handed is answered as unhandled, so a row only passes if this
/// service really asked it to discover devices.
const CONNECTOR_HANDLER: &str = r#"
import json
import os

import boto3


def handler(event, context):
    payload = event["payload"]
    if payload.get("operationName") != "AWS.DiscoverDevices":
        return {"header": {"responseCode": 400}, "payload": {"responseMessage": "unhandled"}}
    code = int(os.environ["ANSWER_CODE"])
    if code != 200:
        return {"header": {"responseCode": code}, "payload": {"responseMessage": "not run"}}
    client = boto3.client("iot-managed-integrations")
    client.send_connector_event(
        ConnectorId=payload["connectorId"],
        DeviceDiscoveryId=payload["deviceDiscoveryId"],
        Operation="DEVICE_DISCOVERY",
        Devices=json.loads(os.environ["DISCOVERED_DEVICES"]),
    )
    return {"header": {"responseCode": 200}, "payload": {"responseMessage": "handled"}}
"#;

/// The module of the deployment package that handler lives in, and so the `Handler` the
/// function names.
const HANDLER_MODULE: &str = "index.py";
const HANDLER: &str = "index.handler";

/// The runtime the connector function runs on.
const RUNTIME: &str = "python3.13";

/// An execution role ARN inside Lambda's own `RoleArn` pattern.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/service-role/connector-exec";

/// The name of the authorization material every destination below carries, which is also the
/// `GeneralAuthorization` each create names.
const AUTH_MATERIAL_NAME: &str = "token";

/// One HTTP answer, reduced to what the assertions read.
struct Reply {
    status: u16,
    /// The restJson1 error code, from `x-amzn-errortype`.
    error_type: Option<String>,
    body: Value,
}

impl Reply {
    fn member(&self, name: &str) -> Option<&Value> {
        self.body.get(name).filter(|value| !value.is_null())
    }

    fn string(&self, name: &str) -> Option<&str> {
        self.member(name).and_then(Value::as_str)
    }

    /// The items a listing reports, in the order it reports them.
    fn items(&self) -> Vec<&Value> {
        self.member("Items")
            .and_then(Value::as_array)
            .map(|items| items.iter().collect())
            .unwrap_or_default()
    }
}

/// An emulator with managed integrations and Lambda mounted on ONE shared engine — the
/// assembly `core/router` performs.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature itself is not under test here, so requests are unauthenticated.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router
}

/// Send one request to `signing_name`'s endpoint in [`REGION`] and reduce the answer. The
/// `Authorization` credential scope is what routes the request to a service and names its
/// region.
async fn call_signed(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    path_and_query: &str,
    body: Option<Value>,
) -> Reply {
    let payload = body.map_or_else(bytes::Bytes::new, |value| {
        bytes::Bytes::from(serde_json::to_vec(&value).expect("serialize the request body"))
    });
    let request = http::Request::builder()
        .method(method)
        .uri(format!(
            "https://{signing_name}.{REGION}.amazonaws.com{path_and_query}"
        ))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTTESTTESTTEST/20260101/{REGION}/\
                 {signing_name}/aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .header("content-type", "application/json")
        .body(payload)
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    Reply {
        status,
        error_type,
        body,
    }
}

/// One managed-integrations request.
async fn call_in(
    router: &MultiServiceRouter,
    method: &str,
    path_and_query: &str,
    body: Option<Value>,
) -> Reply {
    call_signed(
        router,
        "iotmanagedintegrations",
        method,
        path_and_query,
        body,
    )
    .await
}

/// A .zip deployment package holding [`CONNECTOR_HANDLER`], written in memory the way a caller
/// uploads one — which is what `FunctionCode$ZipFile` carries.
fn package() -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file(HANDLER_MODULE, options)
            .expect("the archive entry starts");
        writer
            .write_all(CONNECTOR_HANDLER.as_bytes())
            .expect("the archive entry is written");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// Deploy the connector function `name` through Lambda's own `CreateFunction`, reporting
/// `devices` when it is asked to discover devices and answering `answer_code` as its own
/// outcome.
async fn deploy_connector(
    case: &str,
    router: &MultiServiceRouter,
    name: &str,
    devices: &Value,
    answer_code: u16,
) -> String {
    let created = call_signed(
        router,
        "lambda",
        "POST",
        LAMBDA_FUNCTIONS,
        Some(json!({
            "FunctionName": name,
            "Role": ROLE_ARN,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Environment": {
                "Variables": {
                    DISCOVERED_DEVICES_VARIABLE: devices.to_string(),
                    ANSWER_CODE_VARIABLE: answer_code.to_string(),
                },
            },
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD.encode(package()),
            },
        })),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: expected Lambda to create {name}, got {} with body {:?}",
        created.status, created.body
    );
    created
        .string("FunctionArn")
        .expect("Lambda answers a create with the function ARN it minted")
        .to_string()
}

/// Wait until Lambda reports `name` invocable, which a discovery needs it to be.
///
/// Waits for the CONDITION — the function reporting itself [`STATE_ACTIVE`] — rather than for
/// any span of time.
async fn await_invocable(case: &str, router: &MultiServiceRouter, name: &str) {
    let deadline = Instant::now() + ACTIVE_BUDGET;
    loop {
        let configuration = call_signed(
            router,
            "lambda",
            "GET",
            &format!("{LAMBDA_FUNCTIONS}/{name}/configuration"),
            None,
        )
        .await;
        if configuration.status == 200 && configuration.string("State") == Some(STATE_ACTIVE) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {name} to report {STATE_ACTIVE}, it reports {} with body \
             {:?}",
            configuration.status,
            configuration.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create a cloud connector whose `LAMBDA` endpoint names `lambda_arn`, a connector
/// destination against it and an account association against that destination, and answer the
/// `CloudConnectorId` and the `AccountAssociationId` they minted.
async fn connector_chain(
    case: &str,
    router: &MultiServiceRouter,
    lambda_arn: &str,
) -> (String, String) {
    let connector = call_in(
        router,
        "POST",
        CONNECTORS,
        Some(json!({
            "Name": "partner cloud connector",
            "EndpointType": "LAMBDA",
            "EndpointConfig": { "lambda": { "arn": lambda_arn } },
        })),
    )
    .await;
    assert_eq!(
        connector.status, 201,
        "case {case:?}: seeding a cloud connector: expected HTTP 201, got {} with body {:?}",
        connector.status, connector.body
    );
    let connector_id = connector
        .string("Id")
        .expect("a create answers with the CloudConnectorId it minted")
        .to_string();

    let destination = call_in(
        router,
        "POST",
        CONNECTOR_DESTINATIONS,
        Some(json!({
            "CloudConnectorId": connector_id,
            // `AuthConfig$GeneralAuthorization` is the authorization material list a General
            // Authorization destination carries, each entry naming the Secrets Manager secret
            // its credentials live in (`smithy_query(query="shape",shape="AuthMaterial")`).
            "AuthConfig": {
                "GeneralAuthorization": [{
                    "AuthMaterialName": AUTH_MATERIAL_NAME,
                    "SecretsManager": {
                        "arn": format!(
                            "arn:aws:secretsmanager:{REGION}:{ACCOUNT}:secret:destination-A1b2C3"
                        ),
                        "versionId": "a".repeat(32),
                    },
                }],
            },
        })),
    )
    .await;
    assert_eq!(
        destination.status, 201,
        "case {case:?}: seeding a connector destination: expected HTTP 201, got {} with body \
         {:?}",
        destination.status, destination.body
    );
    let destination_id = destination
        .string("Id")
        .expect("a create answers with the ConnectorDestinationId it minted")
        .to_string();

    let association = call_in(
        router,
        "POST",
        ASSOCIATIONS,
        Some(json!({
            "ConnectorDestinationId": destination_id,
            "GeneralAuthorization": { "AuthMaterialName": AUTH_MATERIAL_NAME },
        })),
    )
    .await;
    assert_eq!(
        association.status, 201,
        "case {case:?}: seeding an account association: expected HTTP 201, got {} with body {:?}",
        association.status, association.body
    );
    let association_id = association
        .string("AccountAssociationId")
        .expect("a create answers with the AccountAssociationId it minted")
        .to_string();

    (connector_id, association_id)
}

/// Poll `GetDeviceDiscovery` until the discovery `id` has left [`RUNNING`], and answer what it
/// reported then.
///
/// Waits for the CONDITION — a terminal status — rather than for any span of time.
async fn await_terminal(case: &str, router: &MultiServiceRouter, id: &str) -> Reply {
    let deadline = Instant::now() + TERMINAL_BUDGET;
    loop {
        let read = call_in(router, "GET", &format!("{DISCOVERIES}/{id}"), None).await;
        if read.status == 200 && read.string("Status") != Some(RUNNING) {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the discovery to leave {RUNNING}, it reports {} with body \
             {:?}",
            read.status,
            read.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One capability report endpoint declaring `device_types`, as a connector reports one.
fn endpoint(id: &str, device_types: &[&str]) -> Value {
    json!({
        "id": id,
        "deviceTypes": device_types,
        // The Matter On/Off cluster (0x0006), so the report describes a real capability
        // (`smithy_query(query="shape",shape="MatterCapabilityReportCluster")`).
        "clusters": [{ "id": "0x0006", "revision": 1 }],
    })
}

/// One device a connector reports, with the capability report endpoints and metadata given.
fn device(id: &str, name: &str, endpoints: Vec<Value>, metadata: Option<Value>) -> Value {
    let mut device = json!({
        "ConnectorDeviceId": id,
        "ConnectorDeviceName": name,
        "CapabilityReport": { "version": "1.0.0", "endpoints": endpoints },
    });
    if let Some(metadata) = metadata {
        device["DeviceMetadata"] = metadata;
    }
    device
}

/// What a row expects ONE listed device to report.
struct ExpectedDevice {
    connector_device_id: &'static str,
    connector_device_name: &'static str,
    device_types: Vec<&'static str>,
    brand: Option<&'static str>,
    model: Option<&'static str>,
}

/// One row: what the connector reports, the response code it reports its own outcome with,
/// the status the discovery's run then comes to, and what the discovery lists.
struct Row {
    case: &'static str,
    reported: Value,
    answer_code: u16,
    terminal: &'static str,
    expected: Vec<ExpectedDevice>,
}

/// RULE: the devices a third-party-connected discovery lists are exactly the ones the
/// destination's cloud connector reported for it, each projected from that report.
#[tokio::test]
async fn a_cloud_discovery_lists_what_the_connector_reported() {
    let rows: Vec<Row> = vec![
        Row {
            case: "one device with one device type and metadata",
            reported: json!([device(
                "partner-device-1",
                "Desk Lamp",
                vec![endpoint("1", &["On/Off Light"])],
                Some(json!({ "Brand": "Lumen Works", "Model": "Desk Lamp 2" })),
            )]),
            answer_code: 200,
            terminal: SUCCEEDED,
            expected: vec![ExpectedDevice {
                connector_device_id: "partner-device-1",
                connector_device_name: "Desk Lamp",
                device_types: vec!["On/Off Light"],
                brand: Some("Lumen Works"),
                model: Some("Desk Lamp 2"),
            }],
        },
        Row {
            case: "two devices, one of several endpoints and no metadata",
            reported: json!([
                device(
                    "partner-device-2",
                    "Hall Light",
                    vec![
                        endpoint("1", &["On/Off Light"]),
                        endpoint("2", &["Dimmable Light"]),
                    ],
                    // The metadata's members are the connector's own spelling, so the brand
                    // and model are read whatever case it spells them in.
                    Some(json!({ "brand": "Lumen Works", "model": "Hall 9" })),
                ),
                device(
                    "partner-device-3",
                    "Porch Plug",
                    vec![endpoint("1", &["On/Off Plug-in Unit"])],
                    None,
                ),
            ]),
            answer_code: 200,
            terminal: SUCCEEDED,
            expected: vec![
                ExpectedDevice {
                    connector_device_id: "partner-device-2",
                    connector_device_name: "Hall Light",
                    device_types: vec!["On/Off Light", "Dimmable Light"],
                    brand: Some("Lumen Works"),
                    model: Some("Hall 9"),
                },
                ExpectedDevice {
                    connector_device_id: "partner-device-3",
                    connector_device_name: "Porch Plug",
                    device_types: vec!["On/Off Plug-in Unit"],
                    brand: None,
                    model: None,
                },
            ],
        },
        Row {
            case: "a connector that reports no device at all",
            reported: json!([]),
            answer_code: 200,
            terminal: SUCCEEDED,
            expected: Vec::new(),
        },
        Row {
            // A discovery the connector did not carry out did not succeed.
            case: "a connector that reports the discovery unhandled",
            reported: json!([device(
                "partner-device-4",
                "Never Reported",
                vec![endpoint("1", &["On/Off Light"])],
                None,
            )]),
            answer_code: 500,
            terminal: FAILED,
            expected: Vec::new(),
        },
    ];

    let router = emulator();

    // Every function is deployed first, so the rows wait on one provisioning window rather
    // than one each.
    let mut functions: Vec<String> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let name = format!("discovery-connector-{index}");
        deploy_connector(row.case, &router, &name, &row.reported, row.answer_code).await;
        functions.push(name);
    }

    for (row, function) in rows.iter().zip(functions.iter()) {
        let case = row.case;
        await_invocable(case, &router, function).await;
        let (_connector_id, association_id) = connector_chain(case, &router, function).await;

        let started = call_in(
            &router,
            "POST",
            DISCOVERIES,
            Some(json!({
                "DiscoveryType": CLOUD,
                "AccountAssociationId": association_id,
            })),
        )
        .await;
        assert_eq!(
            started.status, 201,
            "case {case:?}: expected HTTP 201, got {} with body {:?}",
            started.status, started.body
        );
        let id = started
            .string("Id")
            .expect("a start answers with the DeviceDiscoveryId it minted")
            .to_string();

        // The discovery leaves RUNNING on its own, and reports what it was started for.
        let terminal = await_terminal(case, &router, &id).await;
        assert_eq!(
            terminal.string("Status"),
            Some(row.terminal),
            "case {case:?}: expected the discovery to report {:?}, got body {:?}",
            row.terminal,
            terminal.body
        );
        assert_eq!(
            terminal.string("DiscoveryType"),
            Some(CLOUD),
            "case {case:?}: expected the discovery to report {CLOUD}, got body {:?}",
            terminal.body
        );
        assert_eq!(
            terminal.string("AccountAssociationId"),
            Some(association_id.as_str()),
            "case {case:?}: expected the discovery to name the association it was started for, \
             got body {:?}",
            terminal.body
        );

        let listed = call_in(&router, "GET", &format!("{DISCOVERIES}/{id}/devices"), None).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected HTTP 200, got {} with body {:?}",
            listed.status, listed.body
        );
        let items = listed.items();
        assert_eq!(
            items.len(),
            row.expected.len(),
            "case {case:?}: expected {} discovered device(s), got body {:?}",
            row.expected.len(),
            listed.body
        );
        for (expected, item) in row.expected.iter().zip(items.iter()) {
            let device_case = expected.connector_device_id;
            let string = |member: &str| item.get(member).and_then(Value::as_str);
            assert_eq!(
                string("ConnectorDeviceId"),
                Some(expected.connector_device_id),
                "case {case:?}/{device_case:?}: expected the connector's device id, got {item:?}"
            );
            assert_eq!(
                string("ConnectorDeviceName"),
                Some(expected.connector_device_name),
                "case {case:?}/{device_case:?}: expected the connector's device name, got \
                 {item:?}"
            );
            let types: Vec<&str> = item
                .get("DeviceTypes")
                .and_then(Value::as_array)
                .map(|types| types.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            assert_eq!(
                types, expected.device_types,
                "case {case:?}/{device_case:?}: expected the capability report's device types, \
                 got {item:?}"
            );
            assert_eq!(
                string("Brand"),
                expected.brand,
                "case {case:?}/{device_case:?}: expected the metadata's brand, got {item:?}"
            );
            assert_eq!(
                string("Model"),
                expected.model,
                "case {case:?}/{device_case:?}: expected the metadata's model, got {item:?}"
            );
            assert_eq!(
                string("Modification"),
                Some(DISCOVERED),
                "case {case:?}/{device_case:?}: expected a device no earlier discovery \
                 reported to be {DISCOVERED}, got {item:?}"
            );
            assert_eq!(
                string("AuthenticationMaterial"),
                Some(format!("CLOUD:{id}:{}", expected.connector_device_id).as_str()),
                "case {case:?}/{device_case:?}: expected the material naming the discovery and \
                 the device, got {item:?}"
            );
            assert!(
                item.get("DiscoveredAt").is_some(),
                "case {case:?}/{device_case:?}: expected the instant the device was reported, \
                 got {item:?}"
            );
        }
    }
}

/// RULE: a connector event is relayed only for a connector and a discovery this region holds —
/// an event of the discovery operation naming no discovery is refused as the request it is,
/// one naming a connector or a discovery that is not there is the modelled 404, and none of
/// them records a device.
///
/// The rows differ along WHICH reference of the event is not resolvable, which is what the
/// rule generalises over; no connector function is needed for any of them, since the event
/// arrives on this service's own route.
#[tokio::test]
async fn a_connector_event_is_relayed_only_for_resolvable_references() {
    let router = emulator();

    // A connector whose endpoint names no function at all, which is enough to address an
    // event at: what the rows test is the event's own references.
    let connector = call_in(
        &router,
        "POST",
        CONNECTORS,
        Some(json!({ "Name": "partner cloud connector", "EndpointConfig": {} })),
    )
    .await;
    assert_eq!(
        connector.status, 201,
        "seeding a cloud connector: expected HTTP 201, got {} with body {:?}",
        connector.status, connector.body
    );
    let connector_id = connector
        .string("Id")
        .expect("a create answers with the CloudConnectorId it minted")
        .to_string();

    let rows: Vec<(&str, String, Value, u16, &str)> = vec![
        (
            "a connector id this region holds no connector under",
            "c0nnectorThatIsNotThere".to_string(),
            json!({ "Operation": "DEVICE_DISCOVERY", "DeviceDiscoveryId": "d1scovery" }),
            404,
            "ResourceNotFoundException",
        ),
        (
            "a discovery id nothing started",
            connector_id.clone(),
            json!({ "Operation": "DEVICE_DISCOVERY", "DeviceDiscoveryId": "d1scovery" }),
            404,
            "ResourceNotFoundException",
        ),
        (
            "a discovery event naming no discovery",
            connector_id.clone(),
            json!({ "Operation": "DEVICE_DISCOVERY" }),
            400,
            "ValidationException",
        ),
    ];

    for (case, addressed, event, status, error_type) in rows {
        let answered = call_in(
            &router,
            "POST",
            &format!("{CONNECTOR_EVENT}/{addressed}"),
            Some(event),
        )
        .await;
        assert_eq!(
            answered.status, status,
            "case {case:?}: expected HTTP {status}, got {} with body {:?}",
            answered.status, answered.body
        );
        assert_eq!(
            answered.error_type.as_deref(),
            Some(error_type),
            "case {case:?}: expected the modelled {error_type} code, got {:?}",
            answered.error_type
        );
    }

    // And an event of an operation this store holds no state for is relayed, answering the
    // connector it was relayed for, exactly as the model declares.
    let relayed = call_in(
        &router,
        "POST",
        &format!("{CONNECTOR_EVENT}/{connector_id}"),
        Some(json!({ "Operation": "DEVICE_EVENT", "Message": "a device said something" })),
    )
    .await;
    assert_eq!(
        relayed.status, 202,
        "case \"a device event\": expected HTTP 202, got {} with body {:?}",
        relayed.status, relayed.body
    );
    assert_eq!(
        relayed.string("ConnectorId"),
        Some(connector_id.as_str()),
        "case \"a device event\": expected the answer to name the connector, got body {:?}",
        relayed.body
    );
}
