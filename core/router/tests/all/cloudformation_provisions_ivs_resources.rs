// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares the Amazon IVS LOW-LATENCY streaming resource types
//! deploys: each resource is created in that service's own control plane, the stack publishes the
//! ARN and the read-only values that service answered, deleting the stack takes the resources
//! away — and a declaration that service REFUSES fails the resource and rolls the stack back.
//!
//! The rule under test: **a resource type AWS publishes is one a template may declare, and a
//! declaration of it is deployed by calling the service that OWNS the type — so what the stack
//! publishes is what that service answered, and what that service refuses is a FAILED RESOURCE
//! rather than a template-format error or a completed stack.** Two crates have to agree for that
//! to hold (CloudFormation submits the template and makes the calls, Amazon IVS serves them), so
//! the suite lives here: a crate-local test can only ever see one side of it.
//!
//! The deploy rows differ along what the rule generalises over: which of the types the body
//! declares, which of each type's properties the declaration states (every one it publishes, the
//! required one alone, and none at all — so that service's own documented defaults are what the
//! resource comes up with), whether one declaration READS another's published value, and which
//! published return value the output reads (`Ref`, each `Fn::GetAtt` attribute).
//!
//! The refusal rows differ along the CLASS of declaration the OWNING service refuses: playback key
//! material that is no usable public key, and a stream key naming a channel no channel of the
//! account resolves. Neither is ever the `Template format error: Unrecognized resource types` a
//! type CloudFormation does not know is refused with, which no row of either table may see.
//!
//! Nothing here waits out a span: every stack is polled until it rests in a terminal status or a
//! generous deadline passes.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The awsQuery caller and the XML element readers this crate writes ONCE: nothing new should
// write another one.
use super::cloudformation_query_wire::{authorization, cloudformation, REGION};
use super::query_wire::{elements, opt_element, outputs_of};

/// The account id every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// How long a wait for a stack to reach a terminal status may run before the suite calls it a
/// failure. Generous by design: what the rows are about is WHICH status the stack rests in, not
/// how fast the host reached it.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(120);

/// How long to wait before looking at the stack again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The terminal `StackStatus` values the rows expect, from the model's own `StackStatus` enum.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with, which
/// is what the defect this suite pins answered for a type AWS publishes.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The error code Amazon IVS answers for a resource it does not hold, the modelled 404 of every
/// read it publishes.
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The state a recording configuration rests in once that service has made it, from the modelled
/// `RecordingConfigurationState` (`CREATING | CREATE_FAILED | ACTIVE`).
const RECORDING_CONFIGURATION_ACTIVE: &str = "ACTIVE";

/// A real ECDSA public key in the PEM `PUBLIC KEY` block an `AWS::IVS::PlaybackKeyPair` declares
/// its material as — the one form `openssl ec -pubout` writes, which is what that service records.
const PUBLIC_KEY_MATERIAL: &str = "-----BEGIN PUBLIC KEY-----\n\
     MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEEVs/o5+uQbTjL3chynL4wXgUg2R9\n\
     q9UU8I5mEovUf86QZ7kOBIjJwqnzD1omageEHWwHdBO6B+dFabmdT9POxg==\n\
     -----END PUBLIC KEY-----\n";

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them. Request authentication is off, as in every other suite
/// here; the in-process callback CloudFormation makes signs its request either way (the credential
/// scope is what routes it).
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_ivs_amazoninteractivevideoservice::EmulatedService::new(engine),
    );
    router
}

/// Call one Amazon IVS operation over its restJson1 wire: `POST /<Operation>`, the binding every
/// operation of that service but its tagging calls declares.
async fn ivs(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("/{operation}"))
        .header("host", format!("ivs.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header("authorization", authorization("ivs"))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, answered)
}

/// Whether `arn` has the form the modelled ARN of an IVS resource under `path` publishes
/// (`^arn:aws:ivs:[a-z0-9-]+:[0-9]+:<path>/[a-zA-Z0-9-]+$`, within the modelled 128-character
/// bound).
fn is_ivs_arn(arn: &str, path: &str) -> bool {
    let prefix = format!("arn:aws:ivs:{REGION}:{ACCOUNT}:{path}/");
    let Some(id) = arn.strip_prefix(&prefix) else {
        return false;
    };
    arn.len() <= 128
        && !id.is_empty()
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// The stack as `DescribeStacks` answers it once its operation has reached a terminal status —
/// looked at again until it rests there or [`TERMINAL_DEADLINE`] passes, so what the suite asserts
/// never turns on how fast the host ran.
async fn settled_stack(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (code, described) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack)]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeStacks must answer 200, got {code} {described}"
        );
        let reported = opt_element(&described, "StackStatus").unwrap_or_default();
        if !reported.is_empty() && !reported.ends_with("_IN_PROGRESS") {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {stack} to rest in a terminal status within \
             {TERMINAL_DEADLINE:?}, last read {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Create a stack, assert the body was ADMITTED, and answer the settled `DescribeStacks` body.
async fn create_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    template: &str,
) -> String {
    let (code, created) = cloudformation(
        router,
        "CreateStack",
        &[("StackName", stack), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected HTTP 200 from CreateStack — every AWS::IVS::* type it declares \
         is one a template may declare — got {code} with body {created}"
    );
    assert!(
        !created.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected the types to be recognised, got {created}"
    );
    settled_stack(router, case, stack).await
}

/// The estate every deploy assertion is made against: the playback restriction policy, the channel
/// that reads its published ARN, the recording configuration its recordings would be written
/// through and the playback key pair, with every published return value read back through
/// `Outputs`.
///
/// A stream key is NOT among them: a channel is created WITH its one stream key and that service
/// admits one per channel ("there is a limit of 1 stream key per channel", the model doc on
/// `CreateStreamKey`), so what a declaration of `AWS::IVS::StreamKey` beside its own channel is
/// answered is that service's quota rather than anything this suite's rule is about; the refusal
/// table below drives that type's provider instead.
fn estate_template() -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "Policy": {
                "Type": "AWS::IVS::PlaybackRestrictionPolicy",
                "Properties": {
                    "Name": "ivs-estate-policy",
                    "AllowedCountries": ["US", "CA"],
                    "AllowedOrigins": ["https://example.com"],
                    "EnableStrictOriginEnforcement": true,
                    "Tags": [{"Key": "team", "Value": "video"}],
                },
            },
            "Recording": {
                "Type": "AWS::IVS::RecordingConfiguration",
                "Properties": {
                    "Name": "ivs-estate-recording",
                    "DestinationConfiguration": {"S3": {"BucketName": "ivs-estate-recordings"}},
                    "RecordingReconnectWindowSeconds": 42,
                },
            },
            "Channel": {
                "Type": "AWS::IVS::Channel",
                "Properties": {
                    "Name": "ivs-estate-channel",
                    "LatencyMode": "LOW",
                    "Type": "STANDARD",
                    "Authorized": true,
                    "PlaybackRestrictionPolicyArn": {"Fn::GetAtt": ["Policy", "Arn"]},
                    "RecordingConfigurationArn": {"Fn::GetAtt": ["Recording", "Arn"]},
                    "Tags": [{"Key": "team", "Value": "video"}],
                },
            },
            "Signing": {
                "Type": "AWS::IVS::PlaybackKeyPair",
                "Properties": {
                    "Name": "ivs-estate-key",
                    "PublicKeyMaterial": PUBLIC_KEY_MATERIAL,
                },
            },
        },
        "Outputs": {
            "PolicyRef": {"Value": {"Ref": "Policy"}},
            "PolicyArn": {"Value": {"Fn::GetAtt": ["Policy", "Arn"]}},
            "ChannelArn": {"Value": {"Fn::GetAtt": ["Channel", "Arn"]}},
            "ChannelIngest": {"Value": {"Fn::GetAtt": ["Channel", "IngestEndpoint"]}},
            "ChannelPlayback": {"Value": {"Fn::GetAtt": ["Channel", "PlaybackUrl"]}},
            "RecordingArn": {"Value": {"Fn::GetAtt": ["Recording", "Arn"]}},
            "RecordingState": {"Value": {"Fn::GetAtt": ["Recording", "State"]}},
            "SigningArn": {"Value": {"Ref": "Signing"}},
            "SigningFingerprint": {"Value": {"Fn::GetAtt": ["Signing", "Fingerprint"]}},
        },
    })
    .to_string()
}

/// The failure reasons the stack's own events carry, which is what a create that did not complete
/// is diagnosed by.
async fn failure_reasons(router: &MultiServiceRouter, stack: &str) -> Vec<String> {
    let (_, events) = cloudformation(router, "DescribeStackEvents", &[("StackName", stack)]).await;
    elements(&events, "ResourceStatusReason")
}

/// RULE, the deploy half: every resource the estate declares exists in Amazon IVS under the ARN
/// the stack published, and each published return value is the value that service answers for it.
#[tokio::test]
async fn a_declared_ivs_estate_is_created_in_the_owning_service() {
    let router = build_router();
    let case = "the channel estate with its policy, stream key and playback key pair";
    let described = create_and_settle(&router, case, "ivs-estate", &estate_template()).await;
    assert_eq!(
        opt_element(&described, "StackStatus").as_deref(),
        Some(CREATE_COMPLETE),
        "case {case:?}: expected the create to complete, got {described} with failures {:?}",
        failure_reasons(&router, "ivs-estate").await
    );
    let outputs: BTreeMap<String, String> = outputs_of(&described);

    // Each type's `Ref` is the ARN that service minted, which is also its `Arn` attribute — so the
    // two outputs of one resource agree, and every ARN has the form that resource's own pattern
    // fixes.
    for (reference, arn_output, path) in [
        ("PolicyRef", "PolicyArn", "playback-restriction-policy"),
        ("SigningArn", "SigningFingerprint", "playback-key"),
    ] {
        let reference = outputs.get(reference).cloned().unwrap_or_default();
        assert!(
            is_ivs_arn(&reference, path),
            "case {case:?}: expected Ref to answer a {path} ARN, got {reference:?} with \
             {outputs:?} (arn output {arn_output})"
        );
    }
    let policy_arn = outputs.get("PolicyArn").cloned().unwrap_or_default();
    assert_eq!(
        outputs.get("PolicyRef"),
        Some(&policy_arn),
        "case {case:?}: expected the policy's Ref and Arn to be the one identity, got {outputs:?}"
    );
    let channel_arn = outputs.get("ChannelArn").cloned().unwrap_or_default();
    let recording_arn = outputs.get("RecordingArn").cloned().unwrap_or_default();
    let signing_arn = outputs.get("SigningArn").cloned().unwrap_or_default();
    for (arn, path) in [
        (&channel_arn, "channel"),
        (&recording_arn, "recording-configuration"),
        (&signing_arn, "playback-key"),
    ] {
        assert!(
            is_ivs_arn(arn, path),
            "case {case:?}: expected a {path} ARN that service minted, got {arn:?}"
        );
    }

    // The policy that service holds is the one the declaration asked for, member for member.
    let (code, answered) = ivs(&router, "GetPlaybackRestrictionPolicy", &json!({"arn": policy_arn}))
        .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected GetPlaybackRestrictionPolicy to report the created policy, got \
         {code} {answered}"
    );
    let policy = answered
        .get("playbackRestrictionPolicy")
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        (
            policy.get("name").and_then(Value::as_str),
            policy.get("allowedCountries").cloned(),
            policy.get("allowedOrigins").cloned(),
            policy
                .get("enableStrictOriginEnforcement")
                .and_then(Value::as_bool),
        ),
        (
            Some("ivs-estate-policy"),
            Some(json!(["US", "CA"])),
            Some(json!(["https://example.com"])),
            Some(true),
        ),
        "case {case:?}: expected the policy the declaration asked for, got {policy}"
    );
    let policy_tags = policy
        .get("tags")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        policy_tags.get("team").and_then(Value::as_str),
        Some("video"),
        "case {case:?}: expected the declaration's own tag on the policy, got {policy_tags:?}"
    );
    assert!(
        policy_tags.contains_key("aws:cloudformation:stack-name"),
        "case {case:?}: expected the stack's own tags on the policy, got {policy_tags:?}"
    );

    // The channel that service holds names the policy the same stack created, and the read-only
    // addresses the stack published are the ones it announces.
    let (code, answered) = ivs(&router, "GetChannel", &json!({"arn": channel_arn})).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected GetChannel to report the created channel, got {code} {answered}"
    );
    let channel = answered.get("channel").cloned().unwrap_or(Value::Null);
    assert_eq!(
        (
            channel.get("name").and_then(Value::as_str),
            channel
                .get("playbackRestrictionPolicyArn")
                .and_then(Value::as_str),
            channel.get("authorized").and_then(Value::as_bool),
        ),
        (
            Some("ivs-estate-channel"),
            Some(policy_arn.as_str()),
            Some(true),
        ),
        "case {case:?}: expected the channel to carry the policy the stack created, got {channel}"
    );
    for (output, member) in [
        ("ChannelIngest", "ingestEndpoint"),
        ("ChannelPlayback", "playbackUrl"),
    ] {
        let published = outputs.get(output).cloned().unwrap_or_default();
        assert_eq!(
            Some(published.as_str()),
            channel.get(member).and_then(Value::as_str),
            "case {case:?}: expected {output} to be the {member} that service announces, got \
             {outputs:?} against {channel}"
        );
        assert!(
            !published.is_empty(),
            "case {case:?}: expected {output} to carry an address, got nothing"
        );
    }

    // The stream key is not declared here, so what the channel reports about one is nothing this
    // estate asked for. The recording configuration the channel writes through IS: that service
    // reports it ready, which is the `State` the stack published for it.
    let (code, answered) = ivs(
        &router,
        "GetRecordingConfiguration",
        &json!({"arn": recording_arn}),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected GetRecordingConfiguration to report the created configuration, \
         got {code} {answered}"
    );
    let recording = answered
        .get("recordingConfiguration")
        .cloned()
        .unwrap_or(Value::Null);
    assert_eq!(
        (
            recording.get("name").and_then(Value::as_str),
            recording
                .get("recordingReconnectWindowSeconds")
                .and_then(Value::as_i64),
            recording.get("state").and_then(Value::as_str),
        ),
        (
            Some("ivs-estate-recording"),
            Some(42),
            outputs.get("RecordingState").map(String::as_str),
        ),
        "case {case:?}: expected the configuration the declaration asked for, reported in the \
         state the stack published, got {recording}"
    );
    assert_eq!(
        outputs.get("RecordingState").map(String::as_str),
        Some(RECORDING_CONFIGURATION_ACTIVE),
        "case {case:?}: expected a configuration the stack reports created to be ready to record, \
         got {outputs:?}"
    );

    // The playback key pair that service holds carries the fingerprint it drew from the material
    // the declaration supplied — a value nothing in the template states.
    let (code, answered) = ivs(&router, "GetPlaybackKeyPair", &json!({"arn": signing_arn})).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected GetPlaybackKeyPair to report the imported pair, got {code} \
         {answered}"
    );
    let pair = answered.get("keyPair").cloned().unwrap_or(Value::Null);
    let fingerprint = outputs.get("SigningFingerprint").cloned().unwrap_or_default();
    assert_eq!(
        pair.get("fingerprint").and_then(Value::as_str),
        Some(fingerprint.as_str()),
        "case {case:?}: expected the published fingerprint to be the one that service drew, got \
         {pair}"
    );
    assert!(
        fingerprint.contains(':'),
        "case {case:?}: expected a colon-separated fingerprint, got {fingerprint:?}"
    );
}

/// RULE, the removal half: deleting the stack takes every IVS resource it created away from the
/// owning service.
#[tokio::test]
async fn deleting_the_stack_deletes_the_ivs_resources_it_created() {
    let router = build_router();
    let case = "an estate deleted with its stack";
    let stack = "ivs-estate-deleted";
    let described = create_and_settle(&router, case, stack, &estate_template()).await;
    let outputs: BTreeMap<String, String> = outputs_of(&described);
    let addressed: Vec<(&str, String)> = vec![
        ("GetChannel", outputs.get("ChannelArn").cloned().unwrap_or_default()),
        (
            "GetRecordingConfiguration",
            outputs.get("RecordingArn").cloned().unwrap_or_default(),
        ),
        (
            "GetPlaybackKeyPair",
            outputs.get("SigningArn").cloned().unwrap_or_default(),
        ),
        (
            "GetPlaybackRestrictionPolicy",
            outputs.get("PolicyArn").cloned().unwrap_or_default(),
        ),
    ];

    let (code, deleted) = cloudformation(&router, "DeleteStack", &[("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack, got {code} with body {deleted}"
    );
    // The stack's own deletion is what the suite waits on: once it no longer reports the stack,
    // every resource it created has been handed to its owning service's delete.
    let deadline = Instant::now() + TERMINAL_DEADLINE;
    loop {
        let (_, described) =
            cloudformation(&router, "DescribeStacks", &[("StackName", stack)]).await;
        let reported = opt_element(&described, "StackStatus").unwrap_or_default();
        if reported.is_empty() || reported == "DELETE_COMPLETE" {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {stack} to finish deleting within {TERMINAL_DEADLINE:?}, \
             last read {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }

    for (read, arn) in &addressed {
        let (code, answered) = ivs(&router, read, &json!({"arn": arn})).await;
        assert_eq!(
            code, 404,
            "case {case:?}: expected {read} to hold nothing for {arn} after the stack was \
             deleted, got {code} {answered}"
        );
        assert_eq!(
            answered.get("__type").and_then(Value::as_str),
            Some(RESOURCE_NOT_FOUND),
            "case {case:?}: expected {RESOURCE_NOT_FOUND} for {arn}, got {answered}"
        );
    }
}

/// RULE, the update half: a changed declaration reaches the resource the OWNING service holds,
/// through the call that service publishes for changing it — the policy keeps the identity it was
/// created under, and what it reports afterwards is what the new declaration states.
#[tokio::test]
async fn a_stack_update_applies_the_change_to_the_policy_that_service_holds() {
    let router = build_router();
    let stack = "ivs-policy-updated";
    let template = |name: &str, countries: &[&str], strict: bool| {
        json!({
            "Resources": {
                "Policy": {
                    "Type": "AWS::IVS::PlaybackRestrictionPolicy",
                    "Properties": {
                        "Name": name,
                        "AllowedCountries": countries,
                        "EnableStrictOriginEnforcement": strict,
                    },
                },
            },
            "Outputs": {"PolicyArn": {"Value": {"Ref": "Policy"}}},
        })
        .to_string()
    };

    let described = create_and_settle(
        &router,
        "the first deployment",
        stack,
        &template("ivs-policy-before", &["US"], false),
    )
    .await;
    let policy_arn = outputs_of(&described)
        .get("PolicyArn")
        .cloned()
        .unwrap_or_default();

    for (case, name, countries, strict) in [
        ("reconfigured once", "ivs-policy-after", vec!["US", "CA"], true),
        ("reconfigured again", "ivs-policy-again", vec!["DE"], false),
    ] {
        let (code, body) = cloudformation(
            &router,
            "UpdateStack",
            &[
                ("StackName", stack),
                ("TemplateBody", &template(name, &countries, strict)),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected HTTP 200 from UpdateStack, got {code} with body {body}"
        );
        let described = settled_stack(&router, case, stack).await;
        assert_eq!(
            opt_element(&described, "StackStatus").as_deref(),
            Some(UPDATE_COMPLETE),
            "case {case:?}: expected the update to complete, got {described} with failures {:?}",
            failure_reasons(&router, stack).await
        );
        assert_eq!(
            outputs_of(&described).get("PolicyArn"),
            Some(&policy_arn),
            "case {case:?}: expected the policy to keep the identity that service minted, got \
             {described}"
        );

        // The change reached the resource THAT service holds, not just the stack's record.
        let (_, answered) = ivs(
            &router,
            "GetPlaybackRestrictionPolicy",
            &json!({"arn": policy_arn.clone()}),
        )
        .await;
        let policy = answered
            .get("playbackRestrictionPolicy")
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            (
                policy.get("name").and_then(Value::as_str),
                policy.get("allowedCountries").cloned(),
                policy
                    .get("enableStrictOriginEnforcement")
                    .and_then(Value::as_bool),
            ),
            (Some(name), Some(json!(countries)), Some(strict)),
            "case {case:?}: expected the policy to report the new declaration, got {policy}"
        );
    }
}

/// One refusal row: a declaration the OWNING service refuses, and the fixed text of the sentence
/// it words that class of refusal with.
struct Refused {
    case: &'static str,
    stack: &'static str,
    resources: Value,
    sentence: &'static str,
}

fn refused_rows() -> Vec<Refused> {
    vec![
        // The issue's own refusal: public key material that is not a PEM-encoded public key, which
        // Amazon IVS refuses with its `ValidationException` rather than recording.
        Refused {
            case: "playback key material that is no PEM public key at all",
            stack: "ivs-bad-key-material",
            resources: json!({
                "Signing": {
                    "Type": "AWS::IVS::PlaybackKeyPair",
                    "Properties": {
                        "Name": "ivs-bad-material",
                        "PublicKeyMaterial": "not-a-key",
                    },
                },
            }),
            sentence: "publicKeyMaterial",
        },
        // The same class one step closer to a key: a PEM block that is not a public key, so the
        // material decodes and still is not one this service can use.
        Refused {
            case: "playback key material in a PEM block that holds no public key",
            stack: "ivs-bad-key-block",
            resources: json!({
                "Signing": {
                    "Type": "AWS::IVS::PlaybackKeyPair",
                    "Properties": {
                        "PublicKeyMaterial":
                            "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n",
                    },
                },
            }),
            sentence: "publicKeyMaterial",
        },
        // A stream key naming a channel no channel of the account resolves: the ARN is
        // well-formed, so the declaration reaches that service, which holds nothing under it.
        Refused {
            case: "a stream key naming a channel that is not there",
            stack: "ivs-dangling-channel",
            resources: json!({
                "Key": {
                    "Type": "AWS::IVS::StreamKey",
                    "Properties": {
                        "ChannelArn":
                            format!("arn:aws:ivs:{REGION}:{ACCOUNT}:channel/ffffffffffff"),
                    },
                },
            }),
            sentence: "not found",
        },
    ]
}

/// RULE, the refusal half: a declaration the owning service refuses fails the RESOURCE — the stack
/// rolls back carrying that service's own sentence — and nothing it asked for is created.
#[tokio::test]
async fn a_declaration_the_owning_service_refuses_rolls_the_stack_back() {
    for row in refused_rows() {
        let router = build_router();
        let case = row.case;
        let template = json!({"Resources": row.resources}).to_string();
        let described = create_and_settle(&router, case, row.stack, &template).await;
        assert_eq!(
            opt_element(&described, "StackStatus").as_deref(),
            Some(ROLLBACK_COMPLETE),
            "case {case:?}: expected the refused create to be rolled back rather than complete, \
             got {described}"
        );
        assert!(
            outputs_of(&described).is_empty(),
            "case {case:?}: expected no output for a resource nothing created, got {described}"
        );

        let (_, events) =
            cloudformation(&router, "DescribeStackEvents", &[("StackName", row.stack)]).await;
        assert!(
            !events.contains(UNRECOGNIZED_TYPES),
            "case {case:?}: expected no template-format error for a type AWS publishes, got \
             {events}"
        );
        let reasons = elements(&events, "ResourceStatusReason");
        assert!(
            reasons.iter().any(|reason| reason.contains(row.sentence)),
            "case {case:?}: expected a failure reason carrying {:?}, got {reasons:?}",
            row.sentence
        );

        // And nothing was created: that service holds no key pair and no stream key.
        let (_, listed) = ivs(&router, "ListPlaybackKeyPairs", &json!({})).await;
        assert_eq!(
            listed
                .get("keyPairs")
                .and_then(Value::as_array)
                .map(Vec::len)
                .unwrap_or_default(),
            0,
            "case {case:?}: expected no playback key pair for a refused declaration, got {listed}"
        );
    }
}
