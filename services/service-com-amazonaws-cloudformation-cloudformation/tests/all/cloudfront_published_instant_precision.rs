// SPDX-License-Identifier: CC0-1.0

//! The INSTANT a stack publishes for an `Fn::GetAtt` over a timestamp-typed Amazon CloudFront
//! attribute, end to end over each service's own wire.
//!
//! **The rule under test.** CloudFormation publishes an instant it read off the service that owns
//! the resource as UTC ISO-8601 with a FIXED-WIDTH millisecond field — exactly three zero-padded
//! fractional digits and a trailing `Z`, whatever precision that service rendered its own answer
//! at — naming the instant that service reports for the resource the stack published the
//! identifier of. The two assertions below are that rule: the FORM of the `OutputValue`, and that
//! it names the same instant as the owning service's own read of the same attribute. Together
//! they are the byte-identity a client gets when it renders that read at millisecond precision
//! and compares it to the Output — what any drift or consistency checker does — because a value
//! of that form naming that instant IS that rendering. An Output a digit short
//! (`…:25.53Z` against a read of `…:25.530Z`) is one instant written two ways, which a
//! fixed-width millisecond parser rejects and a string comparison calls a difference.
//!
//! The rows differ along what the rule generalises over: WHICH CloudFront type publishes the
//! attribute (a public key, a key group that names it, the three policy kinds and a connection
//! function), which timestamp attribute it is (`CreatedTime` and `LastModifiedTime`), how many
//! instants one resource publishes (one, and two from a single read), and which of this crate's
//! CloudFront provisioning arms read it back off the create's answer. The instant itself is a
//! per-run value from the emulator's own state, so what every row is held to is the FORM and the
//! AGREEMENT with the owning service, never a literal.
//!
//! The deterministic half of the rule — that a service answer carrying fewer (or more) fractional
//! digits than three is published with exactly three — is pinned beside the rendering itself, in
//! `src/state/provisioning/cloudfront_resources/tests.rs`
//! (`a_published_instant_carries_exactly_three_fractional_digits`, whose rows span none through
//! nine answered digits); what cannot be arranged from out here is the instant the clock hands a
//! create, whose millisecond field ends in a zero about once in ten runs — so these rows hold the
//! WIRING of that rendering to every CloudFront attribute it governs, and that test holds the
//! rendering.
//!
//! Everything goes through the one router `harness.rs` builds: CloudFormation over awsQuery,
//! Amazon CloudFront over the restXml wire it speaks.

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    cloudfront, create_stack, physical_resource_id, router, settled_stack, xml_text,
    CLOUDFRONT_API_VERSION, REGION,
};

use crate::stack_lifecycle::output_value;
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The one stack every row is declared in.
const STACK: &str = "cfn-cf-published-instants";

/// How many fractional digits a published instant carries: the milliseconds, zero-padded to a
/// fixed width.
const PUBLISHED_FRACTION_DIGITS: usize = 3;

/// The key material the declared public key carries.
///
/// `PublicKeyConfig$EncodedKey` is a public key in the PEM `SubjectPublicKeyInfo` envelope, of
/// whatever algorithm — CloudFront admits a key of an algorithm other than RSA, and documents a
/// width only for the RSA signer's key pair (that service's own
/// `state::is_admitted_public_key_material`) — so one well-formed block serves here. The material
/// is immaterial to the rule under test, which is about the instant the upload is recorded at.
const ENCODED_KEY: &str = "-----BEGIN PUBLIC KEY-----\n\
     MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAEEVs/o5+uQbTjL3chynL4wXgUg2R9\n\
     q9UU8I5mEovUf86QZ7kOBIjJwqnzD1omageEHWwHdBO6B+dFabmdT9POxg==\n\
     -----END PUBLIC KEY-----\n";

/// The code the declared connection function carries.
const CONNECTION_FUNCTION_CODE: &str = "function handler(event) { return event.request; }";

/// One declared resource whose type publishes at least one timestamp attribute through
/// `Fn::GetAtt`.
struct Declared {
    /// The logical id the template declares it under, which is also the prefix of every output
    /// key that reads it.
    logical_id: &'static str,
    resource_type: &'static str,
    /// The `Properties` the declaration states.
    properties: Value,
    /// The TIMESTAMP attributes the type publishes, each of which the owning service's own read
    /// reports under the same member name.
    instants: &'static [&'static str],
    /// The CloudFront path that reads the resource: what comes before the physical resource id
    /// the stack publishes, and what comes after it.
    read_path: (&'static str, &'static str),
}

/// Every declared resource, each paired with the read that reports the same attribute.
///
/// The attributes and the read paths come from those types' own operations in CloudFront's model
/// (`smithy_query(query="operation",operation="GetPublicKey,GetKeyGroup,GetCachePolicy,
/// GetOriginRequestPolicy,GetResponseHeadersPolicy,DescribeConnectionFunction")`): `PublicKey`
/// publishes `CreatedTime`, each of the three policy kinds and a key group `LastModifiedTime`,
/// and a connection function both.
fn declared() -> Vec<Declared> {
    vec![
        Declared {
            logical_id: "PublicKey",
            resource_type: "AWS::CloudFront::PublicKey",
            properties: json!({"PublicKeyConfig": {
                "CallerReference": "cfn-cf-published-instants-key",
                "Name": "cfn-cf-published-instants-key",
                "EncodedKey": ENCODED_KEY,
            }}),
            instants: &["CreatedTime"],
            read_path: ("public-key/", ""),
        },
        Declared {
            logical_id: "KeyGroup",
            resource_type: "AWS::CloudFront::KeyGroup",
            // The group names the public key above by the id the stack published for it, which
            // is the same shape the recorded deployment of this pair declares.
            properties: json!({"KeyGroupConfig": {
                "Name": "cfn-cf-published-instants-group",
                "Items": [{"Ref": "PublicKey"}],
            }}),
            instants: &["LastModifiedTime"],
            read_path: ("key-group/", ""),
        },
        Declared {
            logical_id: "CachePolicy",
            resource_type: "AWS::CloudFront::CachePolicy",
            properties: json!({"CachePolicyConfig": {
                "Name": "cfn-cf-published-instants-cache",
                "MinTTL": 1,
                "DefaultTTL": 50,
                "MaxTTL": 100,
                "ParametersInCacheKeyAndForwardedToOrigin": {
                    "EnableAcceptEncodingGzip": false,
                    "HeadersConfig": {"HeaderBehavior": "none"},
                    "CookiesConfig": {"CookieBehavior": "none"},
                    "QueryStringsConfig": {"QueryStringBehavior": "none"},
                },
            }}),
            instants: &["LastModifiedTime"],
            read_path: ("cache-policy/", ""),
        },
        Declared {
            logical_id: "OriginRequestPolicy",
            resource_type: "AWS::CloudFront::OriginRequestPolicy",
            properties: json!({"OriginRequestPolicyConfig": {
                "Name": "cfn-cf-published-instants-origin-request",
                "HeadersConfig": {"HeaderBehavior": "none"},
                "CookiesConfig": {"CookieBehavior": "none"},
                "QueryStringsConfig": {"QueryStringBehavior": "none"},
            }}),
            instants: &["LastModifiedTime"],
            read_path: ("origin-request-policy/", ""),
        },
        Declared {
            logical_id: "ResponseHeadersPolicy",
            resource_type: "AWS::CloudFront::ResponseHeadersPolicy",
            properties: json!({"ResponseHeadersPolicyConfig": {
                "Name": "cfn-cf-published-instants-response-headers",
                "SecurityHeadersConfig": {
                    "FrameOptions": {"FrameOption": "DENY", "Override": true},
                },
            }}),
            instants: &["LastModifiedTime"],
            read_path: ("response-headers-policy/", ""),
        },
        Declared {
            logical_id: "ConnFn",
            resource_type: "AWS::CloudFront::ConnectionFunction",
            properties: json!({
                "Name": "cfn-cf-published-instants-connfn",
                "AutoPublish": false,
                "ConnectionFunctionConfig": {
                    "Comment": "the connection function the stack declared",
                    "Runtime": "cloudfront-js-2.0",
                },
                "ConnectionFunctionCode": CONNECTION_FUNCTION_CODE,
            }),
            // Both instants a connection function publishes, read off ONE answer.
            instants: &["CreatedTime", "LastModifiedTime"],
            read_path: ("connection-function/", "/describe"),
        },
    ]
}

/// The template the rows are deployed as: each declaration, with one `Output` per timestamp
/// attribute resolved through `Fn::GetAtt`.
fn template(declared: &[Declared]) -> String {
    let mut resources = Map::new();
    let mut outputs = Map::new();
    for resource in declared {
        let logical_id = resource.logical_id;
        resources.insert(
            logical_id.to_string(),
            json!({"Type": resource.resource_type, "Properties": resource.properties}),
        );
        for attribute in resource.instants {
            outputs.insert(
                format!("{logical_id}{attribute}"),
                json!({"Value": {"Fn::GetAtt": [logical_id, attribute]}}),
            );
        }
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": Value::Object(resources),
        "Outputs": Value::Object(outputs),
    })
    .to_string()
}

/// CloudFront's own read of one declared resource, addressed by the physical resource id the
/// stack published for it.
async fn read_back(router: &MultiServiceRouter, resource: &Declared, id: &str) -> (u16, String) {
    let (before, after) = resource.read_path;
    cloudfront(
        router,
        "GET",
        &format!("/{CLOUDFRONT_API_VERSION}/{before}{id}{after}"),
    )
    .await
}

/// The millisecond `value` names, or `None` for text that is no UTC instant at all.
///
/// The modelled `date-time` parse, so what decides whether a published value is an instant — and
/// which instant — is the same reading the answering service serialized it through rather than a
/// scan of its characters.
fn millisecond_of(value: &str) -> Option<i64> {
    ::aws_smithy_types::DateTime::from_str(value, ::aws_smithy_types::date_time::Format::DateTime)
        .ok()?
        .to_millis()
        .ok()
}

/// Whether `value` carries the FORM a stack publishes an instant in: UTC with a literal `Z`, a
/// fractional field of exactly [`PUBLISHED_FRACTION_DIGITS`] digits, and a body that parses as an
/// instant.
fn is_fixed_width_millisecond_utc(value: &str) -> bool {
    let Some(head) = value.strip_suffix('Z') else {
        return false;
    };
    let Some((_, fraction)) = head.split_once('.') else {
        return false;
    };
    fraction.len() == PUBLISHED_FRACTION_DIGITS
        && fraction.chars().all(|digit| digit.is_ascii_digit())
        && millisecond_of(value).is_some()
}

/// Every timestamp attribute a CloudFront resource publishes reaches the stack's `Outputs` as a
/// fixed-width millisecond UTC instant that names the instant Amazon CloudFront itself reports for
/// the resource the stack published the identifier of.
#[tokio::test]
async fn a_published_cloudfront_instant_is_the_services_own_at_fixed_millisecond_width() {
    let router = router();
    let declared = declared();
    let case = "a stack publishing every timestamp attribute its CloudFront resources carry";

    let (code, body) = create_stack(&router, STACK, &template(&declared), &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must be accepted, got {code} {body}"
    );
    // The settled stack, read once: its status and the outputs it published come off the same
    // answer.
    let described = settled_stack(case, &router, REGION, STACK).await;
    let settled = xml_text(&described, "StackStatus").unwrap_or_default();
    assert_eq!(
        settled,
        status::CREATE_COMPLETE,
        "case {case:?}: the stack must reach CREATE_COMPLETE, got {settled:?} in {described}"
    );

    for resource in &declared {
        let logical_id = resource.logical_id;
        let id = physical_resource_id(&router, case, STACK, logical_id).await;
        let (code, held) = read_back(&router, resource, &id).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CloudFront must hold {logical_id} under {id}, got {code} {held}"
        );
        for attribute in resource.instants {
            let row = format!("{logical_id}.{attribute}");
            let published = output_value(&described, &format!("{logical_id}{attribute}"))
                .unwrap_or_else(|| {
                    panic!("case {row:?}: expected an OutputValue, got {described}")
                });
            assert!(
                is_fixed_width_millisecond_utc(&published),
                "case {row:?}: expected a UTC instant with exactly {PUBLISHED_FRACTION_DIGITS} \
                 zero-padded fractional digits and a Z, got {published:?}"
            );
            // ...and the instant it names is the one CloudFront reports for that resource, so
            // the published value IS that read rendered at millisecond precision.
            let answered = xml_text(&held, attribute).unwrap_or_else(|| {
                panic!("case {row:?}: expected CloudFront to report {attribute}, got {held}")
            });
            assert_eq!(
                millisecond_of(&published),
                millisecond_of(&answered),
                "case {row:?}: expected the instant CloudFront reports ({answered:?}), got \
                 {published:?}"
            );
        }
    }
}
