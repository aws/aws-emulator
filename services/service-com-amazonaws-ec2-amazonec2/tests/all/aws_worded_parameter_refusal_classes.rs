// SPDX-License-Identifier: CC0-1.0

//! THE RULE: a request EC2 refuses for one of its PARAMETERS answers the error code AWS
//! publishes for that refusal class and the sentence AWS words for that parameter — never a
//! code this emulator authored and never a generic constraint report over an internal member
//! path. Driven over the wire the service speaks (`ec2Query`, through the crate's shared
//! [`super::ec2_query`] harness).
//!
//! EC2 declares no error shapes at all (`smithy_query(query="operation", …)` reports
//! `errors: []` for every operation), so the `<Code>` and the `<Message>` of a refusal are the
//! whole contract a client can branch on: a client keying retry-or-correct logic on
//! `InvalidParameterValue` or `InvalidRequest` takes no branch at all when a model-constraint
//! code answers instead, and an operator reading the sentence is pointed at a member path no
//! AWS Region states.
//!
//! The classes tabled here, each with the parameter AWS names in its sentence:
//!
//! * an ENTRY of one of the two instance-type lists of an `InstanceRequirements` specification,
//!   longer than the member admits — the list is named, the maximum an entry may carry is named,
//!   and the entry itself is not echoed;
//! * a PAGE SIZE outside the window the Recycle Bin report serves — the parameter as the CLI
//!   spells it and the whole window it serves;
//! * an ARCHITECTURE an AMI is registered for, outside the catalog the member publishes;
//! * the TENANCY of the hardware a resource is placed on, outside the catalog its member
//!   publishes;
//! * the list of AMI IDS a fleet would launch from, where the configuration names none — AWS's
//!   sentence for a parameter a request left with no value at all.
//!
//! Beside them, the ORDER a request with several faults is answered in, which is the other half
//! of answering AWS's refusal: a statement this EMULATOR makes about the capacity it can place —
//! which AWS places, so AWS has no such refusal — stands behind every refusal AWS itself answers
//! for that request.
//!
//! No row is the specification: the rows differ along what the rule generalises over — WHICH
//! member carries the value, WHICH operation carries the member (the same specification on the
//! instance-type preview and inside a fleet's launch template overrides), HOW the value is wrong
//! (one character past a bound and far past it, a published word in another case, another
//! vocabulary's word), and WHICH bound of a window the value fell outside. The counter-rows hold
//! the other half: the value AT each published bound, and a published word, are served rather
//! than refused, so what the rows show is the rule and not a refusal of the parameter as such.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, error_message};
use super::wire::{param, Param};

/// The Region every call here is signed for: none of these refusals is Region-scoped, so the
/// Region only selects the ec2Query envelope.
const REGION: &str = "us-east-1";

/// The status every refusal here carries: a fault of the request.
const REFUSAL_STATUS: u16 = 400;

/// The code EC2 answers for a parameter whose VALUE it cannot use.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// EC2's generic code for a request it will not carry out.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The largest number of characters one entry of an instance-type list may carry: the `@length`
/// maximum of `AllowedInstanceTypeSet`'s and `ExcludedInstanceTypeSet`'s members
/// (`smithy_query(query="shape",shape="AllowedInstanceTypeSet")`).
const LONGEST_INSTANCE_TYPE_ENTRY: usize = 30;

/// The window of page sizes the Recycle Bin report serves: the `@range` of
/// `ListImagesInRecycleBinMaxResults`
/// (`smithy_query(query="operation",operation="ListImagesInRecycleBin")`).
const RECYCLE_BIN_PAGE_SIZES: (i32, i32) = (1, 1000);

/// One call through the shared harness.
async fn api(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// An instance-type list entry of exactly `characters` characters, every one of them inside the
/// character set the member publishes (`^[a-zA-Z0-9\.\*\-]+$`), so a row is about the LENGTH of
/// the entry and not about its characters.
fn entry_of(characters: usize) -> String {
    let mut entry = String::from("m5.large");
    while entry.chars().count() < characters {
        entry.push('x');
    }
    entry.chars().take(characters).collect()
}

/// The sentence EC2 words for an entry of `list` past the maximum an entry may carry.
fn entry_too_long(list: &str, maximum: usize) -> String {
    format!(
        "{list} contains an instance type that has more than the maximum allowed number of \
         characters ({maximum})."
    )
}

/// The `@required` members of `GetInstanceTypesFromInstanceRequirements` — the two lists and the
/// requirement set's own two bounded attributes
/// (`smithy_query(query="operation",operation="GetInstanceTypesFromInstanceRequirements")`) —
/// with `extra` beside them, so a row is about its own member rather than about one the request
/// left out.
fn preview(extra: Vec<Param>) -> Vec<Param> {
    let mut params = vec![
        param("ArchitectureType.1", "x86_64"),
        param("VirtualizationType.1", "hvm"),
        param("InstanceRequirements.VCpuCount.Min", "0"),
        param("InstanceRequirements.MemoryMiB.Min", "0"),
    ];
    params.extend(extra);
    params
}

/// The `@required` members of `CreateFleet` (the same `smithy_query` call on that operation),
/// with the requirement set of ONE launch template override stated beside them: the same
/// specification the preview above carries, several structures deep.
fn fleet_override(extra: Vec<Param>) -> Vec<Param> {
    let mut params = vec![
        param("TargetCapacitySpecification.TotalTargetCapacity", "1"),
        param(
            "LaunchTemplateConfigs.1.LaunchTemplateSpecification.LaunchTemplateName",
            "fleet-template",
        ),
        param(
            "LaunchTemplateConfigs.1.Overrides.1.InstanceRequirements.VCpuCount.Min",
            "0",
        ),
        param(
            "LaunchTemplateConfigs.1.Overrides.1.InstanceRequirements.MemoryMiB.Min",
            "0",
        ),
    ];
    params.extend(extra);
    params
}

/// The members a launch needs beside the placement it states, so a row is about the placement's
/// own value.
fn launch(extra: Vec<Param>) -> Vec<Param> {
    let mut params = vec![
        param("ImageId", "ami-0123456789abcdef0"),
        param("InstanceType", "t3.micro"),
        param("MinCount", "1"),
        param("MaxCount", "1"),
    ];
    params.extend(extra);
    params
}

/// One refused request: the call that carries the value, and the refusal it earns.
struct Row {
    /// What makes this row a different input.
    case: &'static str,
    /// The ec2Query action.
    action: &'static str,
    /// The request's own fields.
    params: Vec<Param>,
    /// The `<Code>` AWS answers for that class.
    code: &'static str,
    /// The `<Message>` AWS words for that parameter.
    message: String,
}

/// The rows the rule is asserted over.
fn rows() -> Vec<Row> {
    let past_the_bound = entry_of(LONGEST_INSTANCE_TYPE_ENTRY + 1);
    let far_past_it = entry_of(LONGEST_INSTANCE_TYPE_ENTRY * 2);
    vec![
        // One character past the bound: the sentence states the bound rather than the distance,
        // and names the LIST the entry sat in.
        Row {
            case: "an allowed instance type one character too long",
            action: "GetInstanceTypesFromInstanceRequirements",
            params: preview(vec![param(
                "InstanceRequirements.AllowedInstanceType.1",
                &past_the_bound,
            )]),
            code: INVALID_PARAMETER_VALUE,
            message: entry_too_long("AllowedInstanceTypes", LONGEST_INSTANCE_TYPE_ENTRY),
        },
        Row {
            case: "an allowed instance type far past the bound, in that same sentence",
            action: "GetInstanceTypesFromInstanceRequirements",
            params: preview(vec![param(
                "InstanceRequirements.AllowedInstanceType.1",
                &far_past_it,
            )]),
            code: INVALID_PARAMETER_VALUE,
            message: entry_too_long("AllowedInstanceTypes", LONGEST_INSTANCE_TYPE_ENTRY),
        },
        // The other list of the same specification publishes the same rule, and EC2 names THAT
        // list in the same sentence.
        Row {
            case: "an excluded instance type one character too long",
            action: "GetInstanceTypesFromInstanceRequirements",
            params: preview(vec![param(
                "InstanceRequirements.ExcludedInstanceType.1",
                &past_the_bound,
            )]),
            code: INVALID_PARAMETER_VALUE,
            message: entry_too_long("ExcludedInstanceTypes", LONGEST_INSTANCE_TYPE_ENTRY),
        },
        // An entry the request sent at a later POSITION of the list is the same parameter: the
        // sentence names the list, not the entry that broke the rule.
        Row {
            case: "the second entry of the excluded list, past the bound",
            action: "GetInstanceTypesFromInstanceRequirements",
            params: preview(vec![
                param("InstanceRequirements.ExcludedInstanceType.1", "m5.*"),
                param(
                    "InstanceRequirements.ExcludedInstanceType.2",
                    &past_the_bound,
                ),
            ]),
            code: INVALID_PARAMETER_VALUE,
            message: entry_too_long("ExcludedInstanceTypes", LONGEST_INSTANCE_TYPE_ENTRY),
        },
        // The same member, carried inside a LIST entry of a fleet's launch template configs: the
        // parameter is the member and not the operation that carried it.
        Row {
            case: "an allowed instance type inside a fleet's launch template overrides",
            action: "CreateFleet",
            params: fleet_override(vec![param(
                "LaunchTemplateConfigs.1.Overrides.1.InstanceRequirements.AllowedInstanceType.1",
                &past_the_bound,
            )]),
            code: INVALID_PARAMETER_VALUE,
            message: entry_too_long("AllowedInstanceTypes", LONGEST_INSTANCE_TYPE_ENTRY),
        },
        // A page size past the ceiling of the window the Recycle Bin report serves: the sentence
        // names the parameter as the CLI spells it and states the whole window, echoing no part
        // of the request.
        Row {
            case: "one page past the Recycle Bin report's ceiling",
            action: "ListImagesInRecycleBin",
            params: vec![param(
                "MaxResults",
                &(RECYCLE_BIN_PAGE_SIZES.1 + 1).to_string(),
            )],
            code: INVALID_REQUEST,
            message: recycle_bin_page_size_message(),
        },
        Row {
            case: "far past the Recycle Bin report's ceiling, in that same sentence",
            action: "ListImagesInRecycleBin",
            params: vec![param("MaxResults", "100000")],
            code: INVALID_REQUEST,
            message: recycle_bin_page_size_message(),
        },
        Row {
            case: "a page of none, below the Recycle Bin report's floor",
            action: "ListImagesInRecycleBin",
            params: vec![param(
                "MaxResults",
                &(RECYCLE_BIN_PAGE_SIZES.0 - 1).to_string(),
            )],
            code: INVALID_REQUEST,
            message: recycle_bin_page_size_message(),
        },
        // An architecture outside the catalog the member publishes: the sentence names the
        // member as the WIRE spells it and the value the request sent, and states no value set.
        Row {
            case: "an architecture of another vocabulary",
            action: "RegisterImage",
            params: vec![
                param("Name", "refusal-class-architecture"),
                param("Architecture", "sparc64"),
            ],
            code: INVALID_PARAMETER_VALUE,
            message: "Invalid value 'sparc64' for architecture.".to_string(),
        },
        Row {
            case: "a published architecture in another ASCII case",
            action: "RegisterImage",
            params: vec![
                param("Name", "refusal-class-architecture-case"),
                param("Architecture", "X86_64"),
            ],
            code: INVALID_PARAMETER_VALUE,
            message: "Invalid value 'X86_64' for architecture.".to_string(),
        },
        // The tenancy of the hardware a launch is placed on: EC2 states it in the template every
        // refused parameter value of this API is stated in, naming the member as the wire spells
        // it.
        Row {
            case: "a launch placed on a tenancy the catalog does not publish",
            action: "RunInstances",
            params: launch(vec![param("Placement.Tenancy", "shared")]),
            code: INVALID_PARAMETER_VALUE,
            message: "Value (shared) for parameter tenancy is invalid.".to_string(),
        },
        Row {
            case: "a launch placed on a published tenancy in another ASCII case",
            action: "RunInstances",
            params: launch(vec![param("Placement.Tenancy", "Dedicated")]),
            code: INVALID_PARAMETER_VALUE,
            message: "Value (Dedicated) for parameter tenancy is invalid.".to_string(),
        },
        // The same member on the surface that MOVES an instance, whose catalog is the host
        // tenancy one: the two publish the same words, so either is the same parameter.
        Row {
            case: "an instance moved to a tenancy the catalog does not publish",
            action: "ModifyInstancePlacement",
            params: vec![
                param("InstanceId", "i-0123456789abcdef0"),
                param("Tenancy", "shared"),
            ],
            code: INVALID_PARAMETER_VALUE,
            message: "Value (shared) for parameter tenancy is invalid.".to_string(),
        },
    ]
}

/// AWS's sentence for a page size outside the window the Recycle Bin report serves.
fn recycle_bin_page_size_message() -> String {
    format!(
        "The value for 'max-results' is not valid. Specify a value between {minimum} and \
         {maximum}.",
        minimum = RECYCLE_BIN_PAGE_SIZES.0,
        maximum = RECYCLE_BIN_PAGE_SIZES.1,
    )
}

/// RULE: every one of those refusals carries AWS's own code for the class and AWS's own sentence
/// for the parameter.
#[tokio::test]
async fn a_refused_parameter_carries_aws_own_code_and_sentence() {
    let (router, _engine) = super::ec2_query::emulator();

    for row in rows() {
        let Row {
            case,
            action,
            params,
            code,
            message,
        } = row;
        let (status, body) = api(&router, action, &params).await;
        assert_eq!(
            status, REFUSAL_STATUS,
            "case {case:?}: expected HTTP {REFUSAL_STATUS} from {action}, got {status} with \
             body {body}"
        );
        let answered = error_code(&body);
        assert_eq!(
            answered, code,
            "case {case:?}: expected the code {code:?} from {action}, got {answered:?} in {body}"
        );
        let sentence = error_message(&body);
        assert_eq!(
            sentence, message,
            "case {case:?}: expected AWS's sentence {message:?} from {action}, got {sentence:?}"
        );
    }
}

/// One launch template of the account, named `name`, whose data names `image_id` when the row
/// wants one — and nothing but an instance type when it does not, which is a template a fleet
/// can resolve but cannot launch from.
async fn launch_template(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    image_id: Option<&str>,
) -> String {
    let mut params = vec![
        param("LaunchTemplateName", name),
        param("LaunchTemplateData.InstanceType", "t3.micro"),
    ];
    if let Some(image_id) = image_id {
        params.push(param("LaunchTemplateData.ImageId", image_id));
    }
    let (status, body) = api(router, "CreateLaunchTemplate", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the fixture launch template must be created, got {status} with body \
         {body}"
    );
    element(&body, "launchTemplateId")
        .unwrap_or_else(|| panic!("case {case:?}: the create must report the template it minted"))
}

/// An AMI of the account a launch template can name.
async fn an_image(router: &MultiServiceRouter) -> String {
    let (status, body) = api(router, "DescribeImages", &[]).await;
    assert_eq!(
        status, 200,
        "the published images must be readable, got {status} with body {body}"
    );
    elements(&body, "imageId")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("no published image to launch from in {body}"))
}

/// The fields naming one launch template configuration of the fleet, with the version the
/// configuration has to state ("the launch template version number, `$Latest`, or `$Default`.
/// You must specify a value, otherwise the request fails",
/// `FleetLaunchTemplateSpecificationRequest$Version`).
fn fleet_of(template_id: &str, extra: Vec<Param>) -> Vec<Param> {
    let mut params = vec![
        param("TargetCapacitySpecification.TotalTargetCapacity", "1"),
        param(
            "LaunchTemplateConfigs.1.LaunchTemplateSpecification.LaunchTemplateId",
            template_id,
        ),
        param(
            "LaunchTemplateConfigs.1.LaunchTemplateSpecification.Version",
            "$Default",
        ),
    ];
    params.extend(extra);
    params
}

/// RULE: a fleet whose configuration names no AMI to launch from is refused for the list of AMI
/// ids that came out empty, in AWS's sentence for a parameter a request left with no value.
///
/// The rows differ along WHERE the AMI is missing: a launch template version that names none at
/// all, and an override that states one with no value — the empty string being no AMI id — so the
/// refusal is about the list the fleet's AMIs come from rather than about one member's form.
#[tokio::test]
async fn a_fleet_that_names_no_ami_is_refused_for_the_empty_ami_id_list() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "a fleet whose launch template names no AMI";
    let image_id = an_image(&router).await;
    let without_an_image = launch_template(&router, case, "refusal-class-no-ami", None).await;
    let with_an_image =
        launch_template(&router, case, "refusal-class-with-ami", Some(&image_id)).await;
    let expected = "Parameter 'amiIdList' cannot be empty.";

    // (the case, the fleet the row asks for)
    let rows: Vec<(&str, Vec<Param>)> = vec![
        (case, fleet_of(&without_an_image, Vec::new())),
        (
            "a fleet whose override states an AMI of no characters at all",
            fleet_of(
                &with_an_image,
                vec![param("LaunchTemplateConfigs.1.Overrides.1.ImageId", "")],
            ),
        ),
    ];

    for (case, params) in rows {
        let (status, body) = api(&router, "CreateFleet", &params).await;
        assert_eq!(
            status, REFUSAL_STATUS,
            "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, INVALID_PARAMETER_VALUE,
            "case {case:?}: expected the code {INVALID_PARAMETER_VALUE:?}, got {code:?} in {body}"
        );
        let sentence = error_message(&body);
        assert_eq!(
            sentence, expected,
            "case {case:?}: expected AWS's sentence {expected:?}, got {sentence:?}"
        );
    }

    // The counter-row: the same fleet over the template that DOES name an AMI is served, so the
    // refusals above are the missing AMI's doing.
    let served = "a fleet whose launch template names an AMI";
    let (status, body) = api(&router, "CreateFleet", &fleet_of(&with_an_image, Vec::new())).await;
    assert_eq!(
        status, 200,
        "case {served:?}: expected HTTP 200, got {status} with body {body}"
    );
}

/// RULE: a refusal this emulator words about the capacity it can PLACE — a statement about what
/// it serves rather than one EC2 makes — stands BEHIND every refusal EC2 itself answers for the
/// same request: the launch template each configuration names is resolved first, and a `DryRun`
/// probe is answered first, so a caller reads AWS's answer wherever AWS has one.
#[tokio::test]
async fn the_capacity_this_service_cannot_place_is_refused_last() {
    let (router, _engine) = super::ec2_query::emulator();
    let case = "a fleet drawing its capacity from a reservation";
    let image_id = an_image(&router).await;
    let template = launch_template(&router, case, "refusal-class-reserved", Some(&image_id)).await;
    // A launch template id of the form EC2 issues that this account holds no template under.
    let unheld_template = "lt-0123456789abcdef0";
    // The capacity type this service does not place, beside the member that states the
    // preferences for it (`CreateFleetRequest$ReservedCapacityOptions`).
    let reserved = |extra: Vec<Param>| {
        let mut params = vec![param(
            "TargetCapacitySpecification.DefaultTargetCapacityType",
            "reserved-capacity",
        )];
        params.extend(extra);
        params
    };

    // The launch template the configuration names is resolved FIRST: a request naming one the
    // account holds no template under reads that refusal, whichever capacity it asked for.
    for (case, params) in [
        (
            "a reserved-capacity fleet naming a template the account does not hold",
            fleet_of(unheld_template, reserved(Vec::new())),
        ),
        (
            "a fleet naming reserved-capacity options and a template it does not hold",
            fleet_of(
                unheld_template,
                vec![param(
                    "ReservedCapacityOptions.AllocationStrategy",
                    "prioritized",
                )],
            ),
        ),
    ] {
        let (status, body) = api(&router, "CreateFleet", &params).await;
        assert_eq!(
            status, REFUSAL_STATUS,
            "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, "InvalidLaunchTemplateId.Malformed",
            "case {case:?}: expected the launch template refusal, got {code:?} in {body}"
        );
        let sentence = error_message(&body);
        assert_eq!(
            sentence,
            format!("The specified launch template ID '{unheld_template}' is malformed."),
            "case {case:?}: expected AWS's sentence for that id, got {sentence:?}"
        );
    }

    // The probe is answered next: a request that asks only whether the caller MAY make it reads
    // the verdict rather than this service's statement about the capacity.
    let probed = "a reserved-capacity fleet asking only whether the caller may make it";
    let (status, body) = api(
        &router,
        "CreateFleet",
        &fleet_of(&template, reserved(vec![param("DryRun", "true")])),
    )
    .await;
    assert_eq!(
        status, 412,
        "case {probed:?}: expected the probe's verdict, got {status} with body {body}"
    );
    let code = error_code(&body);
    assert_eq!(
        code, "DryRunOperation",
        "case {probed:?}: expected DryRunOperation, got {code:?} in {body}"
    );

    // And only then this service's own statement: a request EC2 would have SERVED reads it.
    for (case, params) in [
        (
            "a reserved-capacity fleet over a template the account holds",
            fleet_of(&template, reserved(Vec::new())),
        ),
        (
            "a fleet naming reserved-capacity options over a template it holds",
            fleet_of(
                &template,
                vec![param(
                    "ReservedCapacityOptions.AllocationStrategy",
                    "prioritized",
                )],
            ),
        ),
    ] {
        let (status, body) = api(&router, "CreateFleet", &params).await;
        assert_eq!(
            status, REFUSAL_STATUS,
            "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, "UnsupportedOperation",
            "case {case:?}: expected this service's own capability refusal, got {code:?} in \
             {body}"
        );
    }
}

/// THE COUNTER-RULE: the value AT each published bound, and a published word, are SERVED — so
#[tokio::test]
async fn a_value_the_member_admits_is_served_rather_than_refused() {
    let (router, _engine) = super::ec2_query::emulator();

    // An entry of exactly the maximum length is one the preview reads as a pattern: the call is
    // served, and it names no instance type, because no published type is 30 characters long.
    let longest = entry_of(LONGEST_INSTANCE_TYPE_ENTRY);
    let case = "an allowed instance type at the published maximum";
    let (status, body) = api(
        &router,
        "GetInstanceTypesFromInstanceRequirements",
        &preview(vec![param(
            "InstanceRequirements.AllowedInstanceType.1",
            &longest,
        )]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    let named = elements(&body, "instanceType");
    assert!(
        named.is_empty(),
        "case {case:?}: no published instance type is named {longest:?}, got {named:?}"
    );

    // Each published bound of the Recycle Bin report's window is a page size it serves.
    for page_size in [RECYCLE_BIN_PAGE_SIZES.0, RECYCLE_BIN_PAGE_SIZES.1] {
        let case = format!("the Recycle Bin report asked for a page of {page_size}");
        let (status, body) = api(
            &router,
            "ListImagesInRecycleBin",
            &[param("MaxResults", &page_size.to_string())],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} with body {body}"
        );
    }

    // A published architecture is not refused FOR THE ARCHITECTURE: the register is refused for
    // the AMI source it names instead, which is a different parameter and a different rule.
    for architecture in ["i386", "x86_64", "arm64", "x86_64_mac", "arm64_mac"] {
        let case = format!("a register of an AMI for the published architecture {architecture}");
        let (status, body) = api(
            &router,
            "RegisterImage",
            &[
                param("Name", &format!("refusal-class-{architecture}")),
                param("ImageLocation", "amzn-image-bucket/probe/image.manifest.xml"),
                param("Architecture", architecture),
            ],
        )
        .await;
        assert_eq!(
            status, REFUSAL_STATUS,
            "case {case:?}: expected the AMI source to be what is refused, got {status} with \
             body {body}"
        );
        let sentence = error_message(&body);
        assert_ne!(
            sentence,
            format!("Invalid value '{architecture}' for architecture."),
            "case {case:?}: a published architecture must not be refused for the architecture"
        );
    }
}
