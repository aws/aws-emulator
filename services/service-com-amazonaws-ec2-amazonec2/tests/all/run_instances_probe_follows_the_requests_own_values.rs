// SPDX-License-Identifier: CC0-1.0

//! WHERE a launch's `DryRun` probe is answered relative to the values the launch states, driven
//! over the wire the service speaks (`ec2Query`, through the crate's shared
//! [`super::ec2_query`] harness).
//!
//! The rule under test: a launch answers the probe only once it has read the values the
//! request states for ITS OWN members that this service validates itself — "if you have the
//! required permissions, the error response is DryRunOperation"
//! (`RunInstancesRequest$DryRun`), whose sentence says the request WOULD HAVE SUCCEEDED. So a
//! launch carrying a value the member it was stated on does not publish, where EC2 words the
//! refusal of that parameter ITSELF, is refused for THAT value, with the code and the sentence
//! EC2 words for it, whether or not the flag is set; and only a launch whose every such value
//! is one its member publishes is answered the probe's own verdict (HTTP 412,
//! `DryRunOperation`), having created nothing.
//!
//! What stands in front of the verdict is keyed on the VALUE and not on the operation: a value
//! held only to the rules the MODEL declares — one whose refusal keeps the framework's own
//! clause — is answered the verdict instead, which
//! [`super::dry_run_precedes_modelled_value_rules`] tables, the launch among its rows. What
//! this suite owns is the other half: the launch's own members whose catalog EC2 words a
//! refusal for.
//!
//! No row is the specification: each is one input along what the rule generalises over — which
//! member carries the value (the four metadata options, the maintenance option, the placement's
//! tenancy), how the value is wrong (a published word in another case, a near miss, another
//! vocabulary's word, the empty string), how deep in the input the member sits, and which code
//! EC2 answers for it.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message};
use super::wire::{param, Param};

/// The Region every call of this suite is signed for.
const REGION: &str = "us-east-1";

/// The status a refusal of a launch's own value carries.
const REFUSAL_STATUS: u16 = 400;

/// EC2's answer to a probe the caller may make, and the status it carries it on.
const DRY_RUN_CODE: &str = "DryRunOperation";
const DRY_RUN_STATUS: u16 = 412;

/// One member a launch states a value on, the value it states, and the refusal EC2 answers for
/// that parameter.
struct Row {
    case: &'static str,
    /// The parameter as the wire spells it on `RunInstancesRequest`.
    member: &'static str,
    value: &'static str,
    code: &'static str,
    message: &'static str,
}

/// The rows: every member of the launch's option sets whose catalog EC2 words its own refusal
/// for, each stated wrongly in a different way.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a session-token setting in another vocabulary",
            member: "MetadataOptions.HttpTokens",
            value: "requires",
            code: "InvalidParameterValue",
            message: "A value of 'requires' is not valid for HttpTokens. Specify either \
                      'optional' or 'required' and try again.",
        },
        Row {
            case: "a published session-token word in another ASCII case",
            member: "MetadataOptions.HttpTokens",
            value: "Required",
            code: "InvalidParameterValue",
            message: "A value of 'Required' is not valid for HttpTokens. Specify either \
                      'optional' or 'required' and try again.",
        },
        Row {
            case: "a metadata endpoint setting one letter short",
            member: "MetadataOptions.HttpEndpoint",
            value: "enable",
            code: "InvalidParameterValue",
            message: "A value of 'enable' is not valid for HttpEndpoint. Specify either \
                      'enabled' or 'disabled' and try again.",
        },
        Row {
            case: "an IPv6 metadata setting naming the protocol instead of the state",
            member: "MetadataOptions.HttpProtocolIpv6",
            value: "ipv6",
            code: "InvalidParameterValue",
            message: "A value of 'ipv6' is not valid for HttpProtocolIpv6. Specify either \
                      'enabled' or 'disabled' and try again.",
        },
        Row {
            case: "a metadata tags setting of no characters at all",
            member: "MetadataOptions.InstanceMetadataTags",
            value: "",
            code: "InvalidParameterValue",
            message: "A value of '' is not valid for InstanceMetadataTags. Specify either \
                      'enabled' or 'disabled' and try again.",
        },
        Row {
            case: "an auto-recovery setting outside the two the member publishes",
            member: "MaintenanceOptions.AutoRecovery",
            value: "enabled",
            code: "InvalidParameterValue",
            message: "\"enabled\" is an invalid option for auto recovery. Specify \"default\" \
                      or \"disabled\" and try again.",
        },
        Row {
            case: "a placement tenancy of the word a host's own tenancy uses",
            member: "Placement.Tenancy",
            value: "shared",
            code: "InvalidParameterValue",
            message: "Value (shared) for parameter tenancy is invalid.",
        },
    ]
}

/// One `RunInstances` call carrying `params`.
async fn launch(router: &MultiServiceRouter, params: &[Param]) -> (u16, String) {
    call(router, REGION, "RunInstances", params).await
}

/// An image of the account a launch can name, so a launch whose values are all published gets
/// past the image the handler resolves before it answers the probe.
async fn image_id(router: &MultiServiceRouter) -> String {
    let (status, body) = call(router, REGION, "DescribeImages", &[]).await;
    assert_eq!(
        status, 200,
        "setup: the published images must be readable, got {status} with body {body}"
    );
    elements(&body, "imageId")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("setup: no published image to launch from in {body}"))
}

/// The launch every row states its value on: one instance from a published image.
fn launch_of(image: &str, extra: &[Param]) -> Vec<Param> {
    let mut params = vec![
        param("ImageId", image),
        param("InstanceType", "t3.micro"),
        param("MinCount", "1"),
        param("MaxCount", "1"),
    ];
    params.extend_from_slice(extra);
    params
}

/// How many instances the account holds, read back through `DescribeInstances`.
async fn instances_held(router: &MultiServiceRouter) -> usize {
    let (status, body) = call(router, REGION, "DescribeInstances", &[]).await;
    assert_eq!(
        status, 200,
        "the read back must be served, got {status} with body {body}"
    );
    elements(&body, "instanceId").len()
}

/// RULE: a launch carrying a value its member does not publish is refused for that value with
/// the code and the sentence EC2 words for that parameter — with the probe's flag set exactly as
/// without it — because the launch answers the probe only once it has read the request.
#[tokio::test]
async fn a_launch_states_a_value_its_member_does_not_publish_and_is_refused_for_it_probe_or_not() {
    let (router, _engine) = super::ec2_query::emulator();
    let image = image_id(&router).await;
    let before = instances_held(&router).await;

    for row in rows() {
        let Row {
            case,
            member,
            value,
            code,
            message,
        } = row;
        // Both the probe and the real call, so the ORDERING is what is asserted rather than the
        // wording alone: the flag changes nothing about the answer.
        for (flagged, probe) in [("with the probe's flag", true), ("without it", false)] {
            let mut extra = vec![param(member, value)];
            if probe {
                extra.push(param("DryRun", "true"));
            }
            let (status, body) = launch(&router, &launch_of(&image, &extra)).await;
            assert_eq!(
                status, REFUSAL_STATUS,
                "case {case:?} ({member}={value:?}, {flagged}): expected HTTP \
                 {REFUSAL_STATUS}, got {status} with body {body}"
            );
            let answered = error_code(&body);
            assert_eq!(
                answered, code,
                "case {case:?} ({member}={value:?}, {flagged}): expected code {code:?}, got \
                 {answered:?} in {body}"
            );
            let sentence = error_message(&body);
            assert_eq!(
                sentence, message,
                "case {case:?} ({member}={value:?}, {flagged}): expected EC2's own sentence \
                 for that parameter, got {sentence:?}"
            );
        }
    }

    let after = instances_held(&router).await;
    assert_eq!(
        after, before,
        "a refused launch must create nothing: the account held {before} instances and now \
         holds {after}"
    );
}

/// RULE, the other side: a launch whose every value IS one its member publishes is answered the
/// probe's own verdict, and nothing is created — so the refusals above are the values' doing and
/// not the flag going unanswered.
#[tokio::test]
async fn a_launch_whose_values_are_all_published_is_answered_the_probes_verdict() {
    let (router, _engine) = super::ec2_query::emulator();
    let image = image_id(&router).await;
    let before = instances_held(&router).await;

    // Every member the rows above state wrongly, stated with a word its catalog publishes.
    let published = [
        param("MetadataOptions.HttpTokens", "required"),
        param("MetadataOptions.HttpEndpoint", "enabled"),
        param("MetadataOptions.HttpProtocolIpv6", "disabled"),
        param("MetadataOptions.InstanceMetadataTags", "enabled"),
        param("MaintenanceOptions.AutoRecovery", "default"),
        param("Placement.Tenancy", "default"),
        param("DryRun", "true"),
    ];
    let case = "a launch whose every value is published";
    let (status, body) = launch(&router, &launch_of(&image, &published)).await;
    assert_eq!(
        status, DRY_RUN_STATUS,
        "case {case:?}: expected HTTP {DRY_RUN_STATUS}, got {status} with body {body}"
    );
    let answered = error_code(&body);
    assert_eq!(
        answered, DRY_RUN_CODE,
        "case {case:?}: expected code {DRY_RUN_CODE:?}, got {answered:?} in {body}"
    );
    assert!(
        element(&body, "instanceId").is_none(),
        "case {case:?}: a probe must launch nothing, got {body}"
    );

    let after = instances_held(&router).await;
    assert_eq!(
        after, before,
        "a probe must create nothing: the account held {before} instances and now holds {after}"
    );
}
