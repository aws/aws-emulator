// SPDX-License-Identifier: CC0-1.0

//! The VALUES EC2 reads BEFORE it answers a `DryRun` probe, driven over the wire the service
//! speaks (`ec2Query`, through the crate's shared [`super::ec2_query`] harness).
//!
//! The rule under test: "if you have the required permissions, the error response is
//! `DryRunOperation`" (the flag's own doc, carried by every input shape that declares it) is the
//! answer to a request EC2 would OTHERWISE HAVE CARRIED OUT — so a probe whose parameters EC2
//! itself holds to a catalog is answered THAT parameter's own refusal, with the code, the status
//! and the sentence the same request WITHOUT the flag is refused with, and only a request that
//! would have succeeded reads "Request would have succeeded, but DryRun flag is set."
//!
//! WHICH of a request's values are read that early is a fact of the MEMBER rather than of the
//! operation carrying it, which is what these tables span: one member is read the same way
//! wherever the input carries it — on the request itself, in an option structure, or in a
//! structure nested under a list entry — and a value outside any OTHER catalog the model
//! declares is answered the verdict instead (`dry_run_precedes_modelled_value_rules` tables that
//! half). Each row differs along what the rule generalises over: which member carries the value,
//! which operation the request names, how deep in the input the member sits, whether EC2 answers
//! its own code or the parameter-value one, and which kind of rule the value breaks — a catalog
//! or a `@range`.
//!
//! Every row is driven twice, with the flag and without it, and both are answered identically:
//! that is the whole of the rule. No row is the specification.

use std::sync::Arc;

use service_com_amazonaws_ec2_amazonec2 as ec2;
use service_com_amazonaws_ec2_amazonec2::state::ComAmazonawsEc2Amazonec2State as Ec2State;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message};
use super::wire::{param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The status every refusal below carries.
const REFUSAL_STATUS: u16 = 400;

/// EC2's answer to a probe of a request it would have carried out, and the status it carries it
/// on — what NONE of the rows below may be answered with.
const DRY_RUN_CODE: &str = ec2::state::DRY_RUN_OPERATION;
const DRY_RUN_STATUS: u16 = ec2::state::DRY_RUN_OPERATION_STATUS;

/// The code EC2 answers a value its catalog does not hold with, whichever operation carried it.
const CATALOG_RULE_CODE: &str = "InvalidParameterValue";

/// One row: the case, the action, the members beside the flag, and the code and sentence EC2
/// answers for the value at fault.
struct Row {
    case: &'static str,
    action: &'static str,
    params: Vec<Param>,
    code: &'static str,
    message: String,
}

/// The emulator the rows drive.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    super::ec2_query::emulator()
}

/// Assert that `row` is answered its own refusal both as a probe and as a real call.
async fn assert_the_value_is_read_ahead_of_the_probe(router: &MultiServiceRouter, row: &Row) {
    for flag in [None, Some("true")] {
        let case = match flag {
            Some(_) => format!("{} (a probe)", row.case),
            None => format!("{} (the real call)", row.case),
        };
        let mut sent = row.params.clone();
        if let Some(flag) = flag {
            sent.push(param("DryRun", flag));
        }
        let (status, body) = call(router, REGION, row.action, &sent).await;
        assert_eq!(
            status, REFUSAL_STATUS,
            "case {case:?}: expected HTTP {REFUSAL_STATUS} from {}, got {status} with body \
             {body}",
            row.action
        );
        let answered = error_code(&body);
        assert_ne!(
            answered, DRY_RUN_CODE,
            "case {case:?}: the probe's verdict must not stand in front of this value, got \
             {body}"
        );
        assert_eq!(
            answered, row.code,
            "case {case:?}: expected {} from {}, got {answered:?} in {body}",
            row.code, row.action
        );
        let message = error_message(&body);
        assert_eq!(
            message, row.message,
            "case {case:?}: expected {:?}, got {message:?}",
            row.message
        );
    }
}

/// The members every `CreateFleet` row carries beside the one it is about: the two the model
/// makes `@required` (`smithy_query(query="operation",operation="CreateFleet")`), so the row is
/// about its own member rather than about a member the request left out.
fn fleet(extra: Vec<Param>) -> Vec<Param> {
    let mut params = vec![
        param("TargetCapacitySpecification.TotalTargetCapacity", "1"),
        param(
            "LaunchTemplateConfigs.1.LaunchTemplateSpecification.LaunchTemplateName",
            "probe-template",
        ),
    ];
    params.extend(extra);
    params
}

/// RULE: a value outside the catalog one of the members EC2 reads ahead of the probe publishes is
/// answered that member's own refusal — its code and its sentence — whether or not the request
/// carries the flag, and never the probe's verdict.
#[tokio::test]
async fn a_value_read_ahead_of_the_probe_is_refused_with_or_without_the_flag() {
    let (router, engine) = emulator();
    let defaults = || {
        engine
            .state::<Ec2State>()
            .lock()
            .instance_metadata_defaults()
    };
    let before = defaults();

    let rows = vec![
        // The TYPE a fleet is of, on the request itself: EC2 names the enum and the types it
        // takes (`smithy_query(query="shape",shape="FleetType")` publishes instant, maintain
        // and request).
        Row {
            case: "a fleet type outside the catalog its member publishes",
            action: "CreateFleet",
            params: fleet(vec![param("Type", "persistent")]),
            code: CATALOG_RULE_CODE,
            message: ec2::state::fleet_type_refusal_message(),
        },
        // The same member on the OTHER surface that carries it, where it sits one structure
        // deep: a Spot Fleet's request configuration
        // (`smithy_query(query="shape",shape="SpotFleetRequestConfigData")`).
        Row {
            case: "a Spot Fleet's own type outside that same catalog",
            action: "RequestSpotFleet",
            params: vec![
                param("SpotFleetRequestConfig.TargetCapacity", "1"),
                param("SpotFleetRequestConfig.IamFleetRole", "fleet-role"),
                param("SpotFleetRequestConfig.Type", "persistent"),
            ],
            code: CATALOG_RULE_CODE,
            message: ec2::state::fleet_type_refusal_message(),
        },
        // The TENANCY of the hardware a resource is placed on, in a structure nested under a
        // LIST ENTRY — as deep as a fleet's input goes — stated in the template every refused
        // parameter value of this API is stated in, which names the parameter as the wire spells
        // it (`smithy_query(query="shape",shape="Tenancy")` publishes default, dedicated and
        // host).
        Row {
            case: "a tenancy outside its catalog, in a launch template override's placement",
            action: "CreateFleet",
            params: fleet(vec![param(
                "LaunchTemplateConfigs.1.Overrides.1.Placement.Tenancy",
                "shared",
            )]),
            code: CATALOG_RULE_CODE,
            message: ec2::state::value_for_parameter_is_invalid_message("tenancy", "shared"),
        },
        // Each member of the ACCOUNT-WIDE instance metadata defaults, which are refused in one
        // wording across the option set
        // (`smithy_query(query="operation",operation="ModifyInstanceMetadataDefaults")`). A value
        // differing from a published one only in ASCII CASE is not that word either.
        Row {
            case: "an account-wide metadata endpoint state outside its catalog",
            action: "ModifyInstanceMetadataDefaults",
            params: vec![param("HttpEndpoint", "enable")],
            code: CATALOG_RULE_CODE,
            message: ec2::state::metadata_default_refusal_message(
                "HttpEndpoint",
                "\"enabled\", \"disabled\", or \"no-preference\"",
            ),
        },
        Row {
            case: "an account-wide token requirement spelled in another case",
            action: "ModifyInstanceMetadataDefaults",
            params: vec![param("HttpTokens", "Required")],
            code: CATALOG_RULE_CODE,
            message: ec2::state::metadata_default_refusal_message(
                "HttpTokens",
                "\"optional\", \"required\", or \"no-preference\"",
            ),
        },
        Row {
            case: "an account-wide metadata tag setting outside its catalog",
            action: "ModifyInstanceMetadataDefaults",
            params: vec![param("InstanceMetadataTags", "on")],
            code: CATALOG_RULE_CODE,
            message: ec2::state::metadata_default_refusal_message(
                "InstanceMetadataTags",
                "\"enabled\", \"disabled\", or \"no-preference\"",
            ),
        },
        // The type a VPC ENDPOINT is created as, the one value of this class EC2 answers a code
        // of its OWN for (`smithy_query(query="shape",shape="VpcEndpointType")`).
        Row {
            case: "an endpoint type outside the catalog its member publishes",
            action: "CreateVpcEndpoint",
            params: vec![
                param("VpcId", "vpc-0123456789abcdef0"),
                param("ServiceName", "com.amazonaws.us-east-1.s3"),
                param("VpcEndpointType", "interface"),
            ],
            code: ec2::state::INVALID_VPC_ENDPOINT_TYPE,
            message: ec2::state::unrecognized_vpc_endpoint_type_message("interface"),
        },
    ];

    for row in &rows {
        assert_the_value_is_read_ahead_of_the_probe(&router, row).await;
    }

    // Nothing any row asked for was performed: each was refused, flag or no flag.
    let after = defaults();
    assert_eq!(
        after, before,
        "a refused modify must change nothing: the defaults read {before:?} and now read \
         {after:?}"
    );
}

/// A public Systems Manager parameter of the published catalog that resolves to an AMI, read out
/// of the service's OWN state so this suite names no parameter the emulator does not publish.
fn published_image_parameter() -> String {
    let store = Ec2State::default();
    store
        .images
        .values()
        .find_map(|image| {
            let parameter = image.public_ssm_parameter_name.as_deref()?;
            Some(ec2::state::public_ssm_parameter_name_of(parameter))
        })
        .expect("a fresh account must publish an AMI under a Systems Manager parameter")
}

/// RULE, on the other side of the same ordering: what a request NAMES rather than states is
/// resolved AFTER the probe, so a probe of a fleet is answered its verdict where the real call
/// is refused for — or served from — the launch template the configuration names, its version
/// and the AMI that version's `ImageId` stands for.
///
/// "Alternatively, you can specify a Systems Manager parameter … The Systems Manager parameter
/// will resolve to an AMI ID on launch" (`RequestLaunchTemplateData$ImageId`): such a reference
/// is an AMI the fleet resolves on the launch, so a probe over a template carrying one is
/// answered the verdict rather than an id refusal.
#[tokio::test]
async fn a_fleet_probe_is_answered_before_what_its_configurations_name_is_resolved() {
    let (router, _engine) = emulator();

    // A launch template the account does not hold: the probe reads the verdict, the real call
    // reads that template's own refusal.
    let case = "a configuration naming a launch template the account does not hold";
    let unheld = vec![
        param("TargetCapacitySpecification.TotalTargetCapacity", "1"),
        param(
            "LaunchTemplateConfigs.1.LaunchTemplateSpecification.LaunchTemplateName",
            "no-such-template",
        ),
        param("LaunchTemplateConfigs.1.LaunchTemplateSpecification.Version", "1"),
    ];
    let mut probe = unheld.clone();
    probe.push(param("DryRun", "true"));
    let (status, body) = call(&router, REGION, "CreateFleet", &probe).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (DRY_RUN_STATUS, DRY_RUN_CODE),
        "case {case:?} (a probe): expected the probe's verdict, got {status} with body {body}"
    );
    let (status, body) = call(&router, REGION, "CreateFleet", &unheld).await;
    assert_eq!(
        status, REFUSAL_STATUS,
        "case {case:?} (the real call): expected HTTP {REFUSAL_STATUS}, got {status} with body \
         {body}"
    );
    assert_ne!(
        error_code(&body),
        DRY_RUN_CODE,
        "case {case:?} (the real call): expected the template's own refusal, got {body}"
    );

    // A launch template whose `ImageId` is a Systems Manager parameter reference: the probe
    // reads the verdict rather than an AMI id refusal, and the real call resolves the reference
    // and is served.
    let case = "a configuration over a template whose ImageId is a parameter reference";
    let reference = format!(
        "{}{}",
        ec2::state::SSM_IMAGE_ALIAS_PREFIX,
        published_image_parameter()
    );
    let (status, body) = call(
        &router,
        REGION,
        "CreateLaunchTemplate",
        &[
            param("LaunchTemplateName", "probe-ssm-reference"),
            param("LaunchTemplateData.ImageId", &reference),
            param("LaunchTemplateData.InstanceType", "t3.micro"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateLaunchTemplate must answer 200, got {status} with body {body}"
    );
    let template_id = element(&body, "launchTemplateId")
        .unwrap_or_else(|| panic!("case {case:?}: no launchTemplateId in {body}"));
    let referenced = vec![
        param("TargetCapacitySpecification.TotalTargetCapacity", "1"),
        param(
            "LaunchTemplateConfigs.1.LaunchTemplateSpecification.LaunchTemplateId",
            &template_id,
        ),
        param("LaunchTemplateConfigs.1.LaunchTemplateSpecification.Version", "1"),
    ];
    let mut probe = referenced.clone();
    probe.push(param("DryRun", "true"));
    let (status, body) = call(&router, REGION, "CreateFleet", &probe).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (DRY_RUN_STATUS, DRY_RUN_CODE),
        "case {case:?} (a probe): expected the probe's verdict, got {status} with body {body}"
    );
    let (status, body) = call(&router, REGION, "CreateFleet", &referenced).await;
    assert_eq!(
        status, 200,
        "case {case:?} (the real call): the reference must resolve and the fleet be created, \
         got {status} with body {body}"
    );
}

/// id the copy below names is one this account's mint really issued, and what the rows vary is
/// the completion duration alone.
async fn issued_snapshot(router: &MultiServiceRouter) -> String {
    let zone = format!("{REGION}a");
    let (status, body) = call(
        router,
        REGION,
        "CreateVolume",
        &[param("AvailabilityZone", &zone), param("Size", "1")],
    )
    .await;
    assert_eq!(
        status, 200,
        "creating the source volume must answer 200, got {status} with {body}"
    );
    let volume_id = element(&body, "volumeId")
        .unwrap_or_else(|| panic!("CreateVolume must report the volume it minted, got {body}"));
    let (status, body) = call(
        router,
        REGION,
        "CreateSnapshot",
        &[param("VolumeId", &volume_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "creating the source snapshot must answer 200, got {status} with {body}"
    );
    element(&body, "snapshotId")
        .unwrap_or_else(|| panic!("CreateSnapshot must report the snapshot it minted, got {body}"))
}

/// RULE, over a rule the model states as a `@range` rather than as a catalog: the completion
/// duration a time-based snapshot copy is asked for is read ahead of the probe too, and every
/// value outside the rule — past the published maximum, below a single increment, and not a
/// whole number of increments — is answered the ONE sentence EC2 words for that parameter.
///
/// The bounds come from the member's own `@range`
/// (`smithy_query(query="shape",shape="SnapshotCompletionDurationMinutesRequest")` reports
/// `min: 1, max: 2880`) and from "specify a completion duration, in 15 minute increments"
/// (`CopySnapshotRequest$CompletionDurationMinutes`); the rows walk each published bound and one
/// step past it.
#[tokio::test]
async fn a_requested_completion_duration_is_read_ahead_of_the_probe() {
    let (router, _engine) = emulator();
    let increment = ec2::state::COMPLETION_DURATION_INCREMENT_MINUTES;
    let maximum = ec2::state::MAX_COMPLETION_DURATION_MINUTES;
    let source = issued_snapshot(&router).await;

    // (case, the value the request states, whether the rule admits it)
    let rows: Vec<(&str, i32, bool)> = vec![
        ("one minute past the largest the rule admits", maximum + 1, false),
        ("the largest the rule admits", maximum, true),
        ("one increment below the largest", maximum - increment, true),
        ("a value inside the range that is no whole number of increments", increment + 1, false),
        ("the smallest the rule admits", increment, true),
        ("one minute below the smallest", increment - 1, false),
        ("the smallest the model's own range admits", 1, false),
    ];

    for (case, minutes, admitted) in rows {
        let params = vec![
            param("SourceRegion", REGION),
            param("SourceSnapshotId", &source),
            param("CompletionDurationMinutes", &minutes.to_string()),
            param("DryRun", "true"),
        ];
        let (status, body) = call(&router, REGION, "CopySnapshot", &params).await;
        let answered = error_code(&body);
        if admitted {
            // A duration the rule admits leaves the probe to answer: this request would have
            // been carried out.
            assert_eq!(
                (status, answered.as_str()),
                (DRY_RUN_STATUS, DRY_RUN_CODE),
                "case {case:?} ({minutes} minutes): expected the probe's verdict, got {status} \
                 with body {body}"
            );
            continue;
        }
        assert_eq!(
            (status, answered.as_str()),
            (REFUSAL_STATUS, CATALOG_RULE_CODE),
            "case {case:?} ({minutes} minutes): expected HTTP {REFUSAL_STATUS} \
             {CATALOG_RULE_CODE}, got {status} with body {body}"
        );
        let message = error_message(&body);
        let expected = ec2::state::completion_duration_refusal_message(&minutes.to_string());
        assert_eq!(
            message, expected,
            "case {case:?} ({minutes} minutes): expected {expected:?}, got {message:?}"
        );
    }
}
