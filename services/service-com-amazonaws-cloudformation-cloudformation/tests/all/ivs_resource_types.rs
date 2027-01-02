// SPDX-License-Identifier: CC0-1.0

//! The five `AWS::IVS::*` LOW-LATENCY resource types are types a template may DECLARE, and the
//! catalogue entries that decide what a stack then does with such a declaration are the ones each
//! type's own contract publishes — end to end over the awsQuery wire.
//!
//! The rule under test: **a resource type Amazon Web Services publishes belongs to the catalogue
//! a submitted template is held to, so a body declaring it is admitted and the declaration is
//! judged by that type's own published contract instead.** It is the mirror of
//! `unrecognized_resource_types.rs`, which pins the other direction: a type CloudFormation does
//! NOT know is refused `Template format error: Unrecognized resource types: [<types>]`, and that
//! refusal must never be the answer for a type AWS publishes.
//!
//! What a stack then DOES with an admitted declaration — the call to that service's own
//! `CreateChannel`, `CreateStreamKey`, `ImportPlaybackKeyPair`, `CreateRecordingConfiguration`
//! and `CreatePlaybackRestrictionPolicy`, the ARNs it mints, the resources' removal with the
//! stack and the refusals it answers — needs that service mounted beside this one, so it lives in
//! the router's own cross-service suite
//! (`core/router/tests/all/cloudformation_provisions_ivs_resources.rs`). This suite asserts
//! admission and the catalogue an admitted declaration is read through.
//!
//! The admission rows differ along what the rule generalises over: which of the five types the
//! body declares, which of each type's properties the declaration states, the template spelling
//! (JSON and YAML), how many resources one body declares, and whether the declaration stands
//! beside a resource of another type.

use service_com_amazonaws_cloudformation_cloudformation::state::primary_identifier;
use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::template::{
    identity_is_service_assigned, name_is_create_only, published_attribute_names,
    replacement_properties, IMPLEMENTED_RESOURCE_TYPES, IVS_CHANNEL, IVS_PLAYBACK_KEY_PAIR,
    IVS_PLAYBACK_RESTRICTION_POLICY, IVS_RECORDING_CONFIGURATION, IVS_STREAM_KEY,
};

use crate::harness::{call, create_stack, member, router, xml_text};

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which no
/// row here may ever see.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// A public key in the PEM `PUBLIC KEY` block an `AWS::IVS::PlaybackKeyPair` declares its material
/// as. The catalogue stage never decodes it — that is the owning service's own check, exercised in
/// the router suite — so a well-formed block serves here.
const PUBLIC_KEY_MATERIAL: &str = "-----BEGIN PUBLIC KEY-----\n\
     MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEEVs/o5+uQbTjL3chynL4wXgUg2R9\n\
     q9UU8I5mEovUf86QZ7kOBIjJwqnzD1omageEHWwHdBO6B+dFabmdT9POxg==\n\
     -----END PUBLIC KEY-----\n";

/// One admission row: a template body declaring one or more of the types, and the name of the
/// stack it is submitted under.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    template: String,
}

fn rows() -> Vec<Row> {
    vec![
        // The issue's own body: the channel estate with the playback restriction policy beside
        // the stream key and the playback key pair, with every return value read back.
        Row {
            case: "the channel estate with a restriction policy, every return value read back",
            stack_name: "ivs-channel-estate",
            template: format!(
                r#"{{"AWSTemplateFormatVersion": "2010-09-09",
                     "Resources": {{
                       "Policy": {{"Type": "{IVS_PLAYBACK_RESTRICTION_POLICY}",
                         "Properties": {{"Name": "ivs-policy",
                           "AllowedCountries": ["US", "CA"],
                           "AllowedOrigins": ["https://example.com"],
                           "EnableStrictOriginEnforcement": true}}}},
                       "Channel": {{"Type": "{IVS_CHANNEL}",
                         "Properties": {{"Name": "ivs-channel", "LatencyMode": "LOW",
                           "Type": "STANDARD", "Authorized": true,
                           "PlaybackRestrictionPolicyArn": {{"Fn::GetAtt": ["Policy", "Arn"]}}}}}},
                       "Key": {{"Type": "{IVS_STREAM_KEY}",
                         "Properties": {{"ChannelArn": {{"Fn::GetAtt": ["Channel", "Arn"]}}}}}},
                       "Signing": {{"Type": "{IVS_PLAYBACK_KEY_PAIR}",
                         "Properties": {{"Name": "ivs-key", "PublicKeyMaterial": {}}}}}}},
                     "Outputs": {{
                       "PolicyRef": {{"Value": {{"Ref": "Policy"}}}},
                       "ChannelArn": {{"Value": {{"Fn::GetAtt": ["Channel", "Arn"]}}}},
                       "Ingest": {{"Value": {{"Fn::GetAtt": ["Channel", "IngestEndpoint"]}}}},
                       "Playback": {{"Value": {{"Fn::GetAtt": ["Channel", "PlaybackUrl"]}}}},
                       "KeyArn": {{"Value": {{"Fn::GetAtt": ["Key", "Arn"]}}}},
                       "Fingerprint": {{"Value": {{"Fn::GetAtt": ["Signing", "Fingerprint"]}}}}}}}}"#,
                serde_json::Value::String(PUBLIC_KEY_MATERIAL.to_string())
            ),
        },
        // One channel stating NO property at all: every property of the type is optional, so a
        // declaration that leaves the channel to that service's own documented defaults is still
        // a body the catalogue admits.
        Row {
            case: "a channel declaring no property at all",
            stack_name: "ivs-channel-bare",
            template: format!(r#"{{"Resources": {{"Channel": {{"Type": "{IVS_CHANNEL}"}}}}}}"#),
        },
        // A policy that states none of its properties either: both allow-lists default to "all"
        // at the owning service.
        Row {
            case: "a playback restriction policy declaring no property at all",
            stack_name: "ivs-policy-bare",
            template: format!(
                r#"{{"Resources": {{"Policy": {{"Type": "{IVS_PLAYBACK_RESTRICTION_POLICY}"}}}}}}"#
            ),
        },
        // The YAML spelling, with a short-form intrinsic and each type's own `Tags`.
        Row {
            case: "the YAML spelling, with each type's own Tags",
            stack_name: "ivs-yaml-tags",
            template: format!(
                "\
Resources:
  Recording:
    Type: {IVS_RECORDING_CONFIGURATION}
    Properties:
      Name: ivs-yaml-recording
      DestinationConfiguration:
        S3:
          BucketName: ivs-yaml-recordings
      Tags:
        - Key: team
          Value: video
  Policy:
    Type: {IVS_PLAYBACK_RESTRICTION_POLICY}
    Properties:
      Name: ivs-yaml-policy
      AllowedCountries:
        - US
      Tags:
        - Key: team
          Value: video
Outputs:
  RecordingState:
    Value: !GetAtt Recording.State
  PolicyArn:
    Value: !GetAtt Policy.Arn
"
            ),
        },
        // Two policies in one body, beside a resource of another type: the catalogue admits every
        // type a body declares or none of them.
        Row {
            case: "two restriction policies beside a resource of another type",
            stack_name: "ivs-mixed",
            template: format!(
                r#"{{"Resources": {{
                     "First": {{"Type": "{IVS_PLAYBACK_RESTRICTION_POLICY}",
                       "Properties": {{"Name": "ivs-first"}}}},
                     "Second": {{"Type": "{IVS_PLAYBACK_RESTRICTION_POLICY}",
                       "Properties": {{"Name": "ivs-second", "AllowedOrigins": []}}}},
                     "Topic": {{"Type": "AWS::SNS::Topic",
                       "Properties": {{"TopicName": "ivs-topic"}}}}}}}}"#
            ),
        },
        // A recording configuration stating every property its type publishes, including the two
        // nested configurations and the reconnect window.
        Row {
            case: "a recording configuration stating every property the type publishes",
            stack_name: "ivs-recording-full",
            template: format!(
                r#"{{"Resources": {{"Recording": {{"Type": "{IVS_RECORDING_CONFIGURATION}",
                     "Properties": {{"Name": "ivs-recording-full",
                       "DestinationConfiguration": {{"S3": {{"BucketName": "ivs-full"}}}},
                       "RecordingReconnectWindowSeconds": 42,
                       "RenditionConfiguration": {{"RenditionSelection": "ALL"}},
                       "ThumbnailConfiguration": {{"RecordingMode": "INTERVAL",
                         "TargetIntervalSeconds": 60}}}}}}}},
                     "Outputs": {{"RecordingRef": {{"Value": {{"Ref": "Recording"}}}}}}}}"#
            ),
        },
    ]
}

/// Assert one answer admitted the body rather than refusing its resource types.
fn assert_admitted(case: &str, status: u16, body: &str) {
    let message = xml_text(body, "Message").unwrap_or_default();
    assert!(
        !message.starts_with(UNRECOGNIZED_PREFIX),
        "case {case:?}: expected a type Amazon Web Services publishes to be recognised, got \
         {message:?}"
    );
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 for a body declaring a published type, got {status} \
         with body {body}"
    );
}

/// Every operation that submits a template for deployment admits a body declaring the types, and
/// so does the operation whose whole answer is a verdict on the body.
#[tokio::test]
async fn every_operation_that_takes_a_template_admits_the_ivs_low_latency_types() {
    for row in rows() {
        let router = router();
        let (status, body) = create_stack(&router, row.stack_name, &row.template, &[]).await;
        assert_admitted(row.case, status, &body);
        let stack_id = xml_text(&body, "StackId").unwrap_or_default();
        assert!(
            stack_id.contains(":stack/"),
            "case {:?}: expected CreateStack to answer a stack id, got {body}",
            row.case
        );

        let (status, body) = call(
            &router,
            "ValidateTemplate",
            &[member("TemplateBody", &row.template)],
        )
        .await;
        assert_admitted(row.case, status, &body);

        let (status, body) = call(
            &router,
            "CreateChangeSet",
            &[
                member("StackName", &format!("{}-change-set", row.stack_name)),
                member("ChangeSetName", "a-change-set"),
                member("ChangeSetType", "CREATE"),
                member("TemplateBody", &row.template),
            ],
        )
        .await;
        assert_admitted(row.case, status, &body);
    }
}

/// The catalogue entries the rule rests on: each of the five types is published and recognised, a
/// near-miss spelling of one still is not, and each type reports the identity and the return
/// values its own "Return values" section publishes.
#[test]
fn the_catalogue_publishes_the_five_low_latency_types_and_what_they_return() {
    // (type, the attributes it publishes, its create-only properties beyond its name, whether its
    // name is fixed when the resource is created).
    let expected: &[(&str, &[&str], &[&str], bool)] = &[
        // `UpdateChannel` takes the channel's ARN together with a new name and every other
        // member its create took, so a channel is changed in place and no property of the type is
        // create-only.
        (
            IVS_CHANNEL,
            &["Arn", "IngestEndpoint", "PlaybackUrl"],
            &[],
            false,
        ),
        (IVS_STREAM_KEY, &["Arn", "Value"], &["ChannelArn"], true),
        (
            IVS_PLAYBACK_KEY_PAIR,
            &["Arn", "Fingerprint"],
            &["PublicKeyMaterial"],
            true,
        ),
        (
            IVS_RECORDING_CONFIGURATION,
            &["Arn", "State"],
            &[
                "DestinationConfiguration",
                "RecordingReconnectWindowSeconds",
                "RenditionConfiguration",
                "ThumbnailConfiguration",
            ],
            true,
        ),
        // `UpdatePlaybackRestrictionPolicy` takes the policy's ARN together with a new name, its
        // two allow-lists and its strict-origin flag, so a policy too is changed in place.
        (IVS_PLAYBACK_RESTRICTION_POLICY, &["Arn"], &[], false),
    ];
    for (resource_type, attributes, create_only, name_fixed) in expected {
        assert!(
            AWS_RESOURCE_TYPES.contains(resource_type),
            "expected {resource_type:?} in the published catalogue, it is absent"
        );
        assert!(
            is_published(resource_type) && is_recognized(resource_type),
            "expected {resource_type:?} to be a type a template may declare, it is not"
        );
        assert!(
            IMPLEMENTED_RESOURCE_TYPES.contains(resource_type),
            "expected {resource_type:?} among the types whose return values are carried, it is \
             absent"
        );
        // That service mints the ARN every one of these resources is addressed by, so the
        // identifier in force is the one it answered rather than a name computed here.
        assert!(
            identity_is_service_assigned(resource_type),
            "expected {resource_type:?} to take the identity that service assigns, it does not"
        );
        assert_eq!(
            primary_identifier::properties(resource_type),
            vec!["Arn".to_string()],
            "expected the ARN to be {resource_type:?}'s primary identifier, got {:?}",
            primary_identifier::properties(resource_type)
        );
        assert_eq!(
            published_attribute_names(resource_type),
            *attributes,
            "expected {resource_type:?} to publish {attributes:?}, got {:?}",
            published_attribute_names(resource_type)
        );
        assert_eq!(
            replacement_properties(resource_type),
            *create_only,
            "expected {resource_type:?}'s create-only properties {create_only:?}, got {:?}",
            replacement_properties(resource_type)
        );
        assert_eq!(
            name_is_create_only(resource_type),
            *name_fixed,
            "expected {resource_type:?}'s name to be create-only: {name_fixed}, it is not"
        );
    }
    // The catalogue is a list of names, not a shape test: a name it does not carry stays
    // unrecognised however close it is to one it does.
    for misspelled in [
        "AWS::IVS::Channels",
        "AWS::IVS::StreamKeys",
        "AWS::IVS::PlaybackKeyPairs",
        "AWS::IVS::PlaybackRestrictionPolicies",
        "AWS::IVS::PlaybackRestriction",
        "AWS::IVS::RecordingConfig",
    ] {
        assert!(
            !is_recognized(misspelled),
            "expected {misspelled:?} to stay unrecognised, it is recognised"
        );
    }
}
