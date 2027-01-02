// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a value outside the catalog ONE member publishes, driven over the
//! wire the service actually speaks: `ec2Query`, through the crate's shared
//! [`super::ec2_query`] harness.
//!
//! The rule under test: EC2 declares no error SHAPES at all
//! (`smithy_query(query="operation", …)` reports `errors: []` for every operation), so the
//! `<Code>` is the whole contract a client branches on — and a value outside a member's
//! catalog is answered with the code and the sentence EC2 words for THAT PARAMETER, never the
//! framework's model-constraint code over a clause that states the whole value set. Which code
//! and which sentence is a fact of the parameter, named by the member together with the value
//! set it failed:
//!
//! * an `HttpTokens` outside `HttpTokensState` is `InvalidParameterValue` naming the value, the
//!   member and the two words it accepts;
//! * an `AutoRecovery` outside `InstanceAutoRecoveryState` is `InvalidParameterValue` naming
//!   the setting in words;
//! * a `Tenancy` outside the tenancy catalog is `InvalidParameterValue` in the template every
//!   refused parameter value of this API is stated in, which states no value set at all;
//! * a placement group's `Strategy` or `SpreadLevel` outside its catalog is
//!   `InvalidParameterValue` with the one fixed sentence about the strategy specification,
//!   which echoes nothing of the request;
//! * a `VolumeType` outside `VolumeType` is EC2's own `UnknownVolumeType` naming the type.
//!
//! Each table spans the class: the value is wrong in a different way in every row (another
//! case of a published word, a near miss, another vocabulary's word, the empty string), and
//! the parameter is carried on each operation of this model that has it — the modify of one
//! instance's settings, the launch that chooses them, a launch template's own data, the create
//! and the modify of a volume — so the rule is asserted over the parameter rather than over the
//! one operation a recording happened to carry. Each table closes with the control that the
//! words the catalog DOES publish pass the boundary, so the refusals are the value's doing.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, error_code, error_message};
use super::wire::{param, Param};

/// The Region every call of this suite is signed for: every refusal here is decided before any
/// Region-scoped store is read, so the Region only selects the endpoint that answers.
const REGION: &str = "us-east-1";

/// The framework's own code for a value it refused against a rule the model declares — the one
/// code no row of this suite may answer, because EC2 answers none of its refusals with it.
const MODEL_CONSTRAINT_CODE: &str = "ValidationError";

/// An instance id of the form EC2 issues, which this account holds no instance for: every row
/// of the instance tables is answered before the handler resolves it.
const WELL_FORMED_INSTANCE_ID: &str = "i-0123456789abcdef0";

/// A volume id of the same kind, for the volume table.
const WELL_FORMED_VOLUME_ID: &str = "vol-0123456789abcdef0";

/// An AMI id of the same kind, so a launch row is refused for the member under test rather
/// than for an image it could not read.
const WELL_FORMED_IMAGE_ID: &str = "ami-0123456789abcdef0";

/// One refused call, as the `(code, message)` of its ec2Query error envelope.
async fn refused(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> (String, String) {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 from {action}, got {status} with body {body}"
    );
    (error_code(&body), error_message(&body))
}

/// Assert that `action` with `params` is refused with exactly `(code, message)`.
async fn assert_refusal(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    params: &[Param],
    expected: (&str, &str),
) {
    let (code, message) = refused(case, router, action, params).await;
    assert_eq!(
        (code.as_str(), message.as_str()),
        expected,
        "case {case:?}: expected {expected:?}, got {:?}",
        (code.as_str(), message.as_str())
    );
}

/// Assert that `action` with `params` is NOT refused for the member under test: neither the
/// code EC2 answers for that parameter nor the framework's model-constraint code. Whatever else
/// the call answers — a resource this account does not hold, or a served response — is another
/// rule's business.
async fn assert_not_refused_for_the_member(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    params: &[Param],
    member_code: &str,
) {
    let (_status, body) = call(router, REGION, action, params).await;
    let code = error_code(&body);
    assert_ne!(
        code, member_code,
        "case {case:?}: a word the catalog publishes must pass the boundary, got {body}"
    );
    assert_ne!(
        code, MODEL_CONSTRAINT_CODE,
        "case {case:?}: a word the catalog publishes must pass the boundary, got {body}"
    );
}

/// The ways a catalog value can be wrong, shared by every table below: a published word in
/// another case, a near miss, another vocabulary's word, and the empty string. The words are
/// filled in per member by the tables themselves.
///
/// Spelled out per member rather than generated from the catalog, so each row states a value a
/// reader can check against the member's own documentation.
type WrongValues = &'static [&'static str];

/// The form fields an operation carries BESIDE the member under test, as `(name, value)`.
type Fields = &'static [(&'static str, &'static str)];

/// One surface a parameter is carried on: the operation, the fields it carries beside the
/// member, and the member as the wire spells it on that shape.
type Surface = (&'static str, Fields, &'static str);

/// One member of a table that varies the MEMBER rather than the operation: the member, the
/// fields it is carried beside, and the values outside its catalog.
type MemberRow = (&'static str, Fields, WrongValues);

/// One member of an option set carried on several shapes: the member, the words its catalog
/// offers in EC2's sentence, the generated catalog, and the values outside it.
type OptionMemberRow = (
    &'static str,
    &'static str,
    &'static [&'static str],
    WrongValues,
);

/// One row of the placement table: the operation, the fields beside the member, the path the
/// member is carried under, the values outside its catalog, the code EC2 answers, how EC2 words
/// the sentence for that member, and the catalog the member publishes.
type PlacementRow = (
    &'static str,
    Fields,
    &'static str,
    WrongValues,
    &'static str,
    PlacementSentence,
    &'static [&'static str],
);

/// How EC2 words the refusal of one word-valued placement member: the two sentence forms this
/// surface answers, which differ by the MEMBER and not by the value.
#[derive(Debug, Clone, Copy)]
enum PlacementSentence {
    /// `Invalid value '<value>' for <Member>.` — the parameter layer's sentence for a value it
    /// cannot read for one member, naming the member as the API spells it.
    InvalidValueForMember,
    /// `Value (<value>) for parameter <parameter> is invalid.` — the template every refused
    /// parameter value of this API is stated in, naming the parameter as the wire spells it.
    ValueForParameter,
}

impl PlacementSentence {
    /// This form's sentence for `value` under `member`, as the request spells that member.
    fn message(self, member: &str, value: &str) -> String {
        match self {
            Self::InvalidValueForMember => format!("Invalid value '{value}' for {member}."),
            Self::ValueForParameter => {
                let mut characters = member.chars();
                let parameter: String = match characters.next() {
                    None => String::new(),
                    Some(first) => first.to_lowercase().chain(characters).collect(),
                };
                format!("Value ({value}) for parameter {parameter} is invalid.")
            }
        }
    }
}

/// The form fields each operation carries beside the member under test, so the row is refused
/// for the value and not for a member the request left out.
fn with(base: &[(&str, &str)], member: &str, value: &str) -> Vec<Param> {
    let mut params: Vec<Param> = base.iter().map(|(name, value)| param(name, value)).collect();
    params.push(param(member, value));
    params
}

/// A metadata option outside the catalog its member publishes is `InvalidParameterValue` with
/// EC2's one sentence for that option set, naming the member and the words it accepts —
/// whichever member of the set carries the value and whichever shape of this model it sits on.
///
/// The rows differ along the MEMBER (all four options the set has), along the VALUE and along
/// the OPERATION: the modify of one instance's metadata options, the launch that chooses them,
/// and a launch template's own data — three shapes, one option set, one refusal.
#[tokio::test]
async fn a_metadata_option_outside_its_catalog_names_the_member_and_its_words() {
    let (router, _engine) = super::ec2_query::emulator();

    // (the member, the words its catalog publishes as EC2's sentence offers them, the
    // generated catalog itself, the values outside it)
    let members: [OptionMemberRow; 4] = [
        (
            "HttpTokens",
            "'optional' or 'required'",
            ec2::ops::types::HTTP_TOKENS_STATE_VALUES,
            &["requires", "Optional", "REQUIRED", "none", ""],
        ),
        (
            "HttpEndpoint",
            "'enabled' or 'disabled'",
            ec2::ops::types::INSTANCE_METADATA_ENDPOINT_STATE_VALUES,
            &["enable", "Enabled", "off", ""],
        ),
        (
            "HttpProtocolIpv6",
            "'enabled' or 'disabled'",
            ec2::ops::types::INSTANCE_METADATA_PROTOCOL_STATE_VALUES,
            &["ipv6", "Disabled", "on", ""],
        ),
        (
            "InstanceMetadataTags",
            "'enabled' or 'disabled'",
            ec2::ops::types::INSTANCE_METADATA_TAGS_STATE_VALUES,
            &["on", "ENABLED", "tags", ""],
        ),
    ];

    // (the operation, the fields it carries beside the member, the path the option set sits
    // under on that shape)
    let surfaces: [Surface; 3] = [
        (
            "ModifyInstanceMetadataOptions",
            &[("InstanceId", WELL_FORMED_INSTANCE_ID)],
            "",
        ),
        (
            "RunInstances",
            &[
                ("ImageId", WELL_FORMED_IMAGE_ID),
                ("MinCount", "1"),
                ("MaxCount", "1"),
            ],
            "MetadataOptions.",
        ),
        (
            "CreateLaunchTemplate",
            &[("LaunchTemplateName", "metadata-option-rows")],
            "LaunchTemplateData.MetadataOptions.",
        ),
    ];

    for (action, base, prefix) in surfaces {
        for (member, words, catalog, wrong) in members {
            let carried = format!("{prefix}{member}");
            for value in wrong {
                let case = format!("{action} with {carried}={value:?}");
                let expected = format!(
                    "A value of '{value}' is not valid for {member}. Specify either {words} and \
                     try again."
                );
                assert_refusal(
                    &case,
                    &router,
                    action,
                    &with(base, &carried, value),
                    (ec2::state::INVALID_PARAMETER_VALUE, expected.as_str()),
                )
                .await;
            }

            // The control: every word the GENERATED catalog publishes passes the boundary on
            // each of the three shapes, so the rows above are refused for the value they carry.
            for value in catalog {
                let case = format!("{action} with {carried}={value:?}");
                assert_not_refused_for_the_member(
                    &case,
                    &router,
                    action,
                    &with(base, &carried, value),
                    ec2::state::INVALID_PARAMETER_VALUE,
                )
                .await;
            }
        }
    }
}

/// An `AutoRecovery` outside the catalog the member publishes is `InvalidParameterValue` with
/// EC2's sentence for that setting, on the modify that changes it and on the launch that chooses
/// it.
#[tokio::test]
async fn an_auto_recovery_outside_its_catalog_names_the_setting_in_words() {
    let (router, _engine) = super::ec2_query::emulator();
    const WRONG: WrongValues = &["enabled", "Default", "DISABLED", "on", ""];

    let surfaces: [Surface; 2] = [
        (
            "ModifyInstanceMaintenanceOptions",
            &[("InstanceId", WELL_FORMED_INSTANCE_ID)],
            "AutoRecovery",
        ),
        (
            "RunInstances",
            &[
                ("ImageId", WELL_FORMED_IMAGE_ID),
                ("MinCount", "1"),
                ("MaxCount", "1"),
            ],
            "MaintenanceOptions.AutoRecovery",
        ),
    ];

    for (action, base, member) in surfaces {
        for value in WRONG {
            let case = format!("{action} with {member}={value:?}");
            let expected = format!(
                "\"{value}\" is an invalid option for auto recovery. Specify \"default\" or \
                 \"disabled\" and try again."
            );
            assert_refusal(
                &case,
                &router,
                action,
                &with(base, member, value),
                (ec2::state::INVALID_PARAMETER_VALUE, expected.as_str()),
            )
            .await;
        }

        for value in ec2::ops::types::INSTANCE_AUTO_RECOVERY_STATE_VALUES {
            let case = format!("{action} with {member}={value:?}");
            assert_not_refused_for_the_member(
                &case,
                &router,
                action,
                &with(base, member, value),
                ec2::state::INVALID_PARAMETER_VALUE,
            )
            .await;
        }
    }
}

/// A word-valued member of an instance's PLACEMENT outside its catalog is refused under the code
/// EC2 publishes for THAT member, in the sentence EC2 words for it: the TENANCY in the template
/// every refused parameter value of this API is stated in (`Value (<value>) for parameter
/// tenancy is invalid.`, under the parameter-value code its clients branch on), the AFFINITY in
/// the parameter layer's own `Invalid value '<value>' for <Member>.` under the code EC2 publishes
/// for that member — neither of them a generic model-constraint code.
///
/// The rows differ along the MEMBER, along the VALUE — including the tenancy another EC2
/// surface does publish (`shared`, which a VPC's own tenancy member once offered) — and, for
/// the member the launch carries too, along the operation.
#[tokio::test]
async fn a_placement_member_outside_its_catalog_names_the_member_and_its_value() {
    let (router, _engine) = super::ec2_query::emulator();
    const WRONG_TENANCY: WrongValues = &["shared", "Dedicated", "HOST", "dedicated-host", ""];
    const WRONG_AFFINITY: WrongValues = &["sticky", "Host", "DEFAULT", ""];

    // The modify of one instance's placement carries both members; the launch that places an
    // instance carries the tenancy (its `Placement$Affinity` is a free-text member, which no
    // catalog refuses).
    let instance = &[("InstanceId", WELL_FORMED_INSTANCE_ID)];
    let launch = &[
        ("ImageId", WELL_FORMED_IMAGE_ID),
        ("MinCount", "1"),
        ("MaxCount", "1"),
    ];

    // (the operation, the fields it carries beside the member, the member as the wire spells
    // it on that shape, the values outside its catalog, the code EC2 answers, the sentence form
    // it words for that member, the catalog it publishes)
    let rows: [PlacementRow; 3] = [
        (
            "ModifyInstancePlacement",
            instance,
            "Tenancy",
            WRONG_TENANCY,
            "InvalidParameterValue",
            PlacementSentence::ValueForParameter,
            ec2::ops::types::HOST_TENANCY_VALUES,
        ),
        (
            "RunInstances",
            launch,
            "Placement.Tenancy",
            WRONG_TENANCY,
            "InvalidParameterValue",
            PlacementSentence::ValueForParameter,
            ec2::ops::types::TENANCY_VALUES,
        ),
        (
            "ModifyInstancePlacement",
            instance,
            "Affinity",
            WRONG_AFFINITY,
            ec2::state::INVALID_AFFINITY,
            PlacementSentence::InvalidValueForMember,
            ec2::ops::types::AFFINITY_VALUES,
        ),
    ];

    for (action, base, carried, wrong, code, sentence, catalog) in rows {
        // The sentence names the member itself, which is the last segment of the path the
        // request carried it under.
        let member = carried.rsplit('.').next().unwrap_or(carried);
        for value in wrong {
            let case = format!("{action} with {carried}={value:?}");
            let expected = sentence.message(member, value);
            assert_refusal(
                &case,
                &router,
                action,
                &with(base, carried, value),
                (code, expected.as_str()),
            )
            .await;
        }

        for value in catalog {
            let case = format!("{action} with {carried}={value:?}");
            assert_not_refused_for_the_member(&case, &router, action, &with(base, carried, value), code)
                .await;
        }
    }
}

/// A placement group's `Strategy`, or the `SpreadLevel` that is the other half of the same
/// specification, outside its catalog is `InvalidParameterValue` with EC2's one fixed sentence
/// about that specification — which states neither the value the request sent nor the words the
/// catalog publishes.
#[tokio::test]
async fn a_placement_strategy_outside_its_catalog_is_one_fixed_sentence() {
    let (router, _engine) = super::ec2_query::emulator();

    // (the member, the fields it carries beside it, the values outside its catalog)
    let members: [MemberRow; 2] = [
        (
            "Strategy",
            &[("GroupName", "strategy-rows")],
            &["clustered", "Cluster", "PARTITION", "spread-level", ""],
        ),
        (
            "SpreadLevel",
            &[("GroupName", "spread-level-rows"), ("Strategy", "spread")],
            &["cabinet", "Rack", "HOST", "availability-zone", ""],
        ),
    ];

    for (member, base, wrong) in members {
        for value in wrong {
            let case = format!("CreatePlacementGroup with {member}={value:?}");
            assert_refusal(
                &case,
                &router,
                "CreatePlacementGroup",
                &with(base, member, value),
                (
                    ec2::state::INVALID_PARAMETER_VALUE,
                    "The placement strategy is invalid.",
                ),
            )
            .await;
        }
    }

    // The control: every strategy the generated catalog publishes passes the boundary and
    // creates a group, so the rows above are refused for the value they carry. Each group is a
    // distinct name, so none is refused as a duplicate.
    for value in ec2::ops::types::PLACEMENT_STRATEGY_VALUES {
        let case = format!("CreatePlacementGroup with Strategy={value:?}");
        assert_not_refused_for_the_member(
            &case,
            &router,
            "CreatePlacementGroup",
            &with(&[("GroupName", value)], "Strategy", value),
            ec2::state::INVALID_PARAMETER_VALUE,
        )
        .await;
    }
    for value in ec2::ops::types::SPREAD_LEVEL_VALUES {
        let case = format!("CreatePlacementGroup with SpreadLevel={value:?}");
        let name = format!("spread-{value}");
        assert_not_refused_for_the_member(
            &case,
            &router,
            "CreatePlacementGroup",
            &with(
                &[("GroupName", name.as_str()), ("Strategy", "spread")],
                "SpreadLevel",
                value,
            ),
            ec2::state::INVALID_PARAMETER_VALUE,
        )
        .await;
    }
}

/// A `VolumeType` outside the catalog the member publishes is EC2's own `UnknownVolumeType`,
/// naming the type the request asked for — on the create of a volume and on the modify of one.
#[tokio::test]
async fn a_volume_type_outside_its_catalog_is_ec2s_own_unknown_type_code() {
    let (router, _engine) = super::ec2_query::emulator();
    const WRONG: WrongValues = &["gp4", "GP3", "io3", "ssd", ""];

    let surfaces: [Surface; 2] = [
        (
            "ModifyVolume",
            &[("VolumeId", WELL_FORMED_VOLUME_ID)],
            "VolumeType",
        ),
        (
            "CreateVolume",
            &[("AvailabilityZone", "us-east-1a"), ("Size", "8")],
            "VolumeType",
        ),
    ];

    for (action, base, member) in surfaces {
        for value in WRONG {
            let case = format!("{action} with {member}={value:?}");
            let expected = format!("Unsupported volume type '{value}' for volume creation.");
            assert_refusal(
                &case,
                &router,
                action,
                &with(base, member, value),
                (ec2::state::UNKNOWN_VOLUME_TYPE, expected.as_str()),
            )
            .await;
        }

        for value in ec2::ops::types::VOLUME_TYPE_VALUES {
            let case = format!("{action} with {member}={value:?}");
            assert_not_refused_for_the_member(
                &case,
                &router,
                action,
                &with(base, member, value),
                ec2::state::UNKNOWN_VOLUME_TYPE,
            )
            .await;
        }
    }
}
