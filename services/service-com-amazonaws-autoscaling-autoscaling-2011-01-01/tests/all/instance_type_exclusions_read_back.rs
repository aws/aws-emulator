// SPDX-License-Identifier: CC0-1.0

//! What a created group REPORTS for the two members a client configures its instance-type
//! selection and its health checks with — driven end to end over the wire this service speaks
//! (`awsQuery`), with Amazon EC2 on the same engine so the launch template the policy names is
//! the account's own.
//!
//! RULE under test: a group reports the configuration the create the service ACCEPTED
//! submitted, VERBATIM — a collection element for element in submission order, with nothing
//! inserted, dropped, re-ordered or de-duplicated, and a free-form string character for
//! character with no element of the service's own added — and a create the service refuses
//! stores nothing at all, so the value a refused request carried can never be read back off a
//! group and the create that follows it under the same name is served.
//!
//! The two members this holds for here, with what bounds each:
//!
//! * `InstanceRequirements$ExcludedInstanceTypes` is a list of exclusion expressions — "you can
//!   use strings with one or more wild cards, represented by an asterisk (`*`) … The following
//!   are examples: `m5.8xlarge`, `c5*.*`, `m5a.*`, `r*`, `*3*`"
//!   (`smithy_query(query="shape",shape="InstanceRequirements")`) — declaring `@length`
//!   min 0 max 400 over an element of `@length` min 1 max 30 and pattern
//!   `^[a-zA-Z0-9\.\*\-]+$` (`smithy_query(query="shape",shape="ExcludedInstanceTypes")`). The
//!   service neither normalises nor resolves those expressions, so a list the bound admits is
//!   stored as written, and one past the bound refuses the create whole.
//! * `AutoScalingGroup$HealthCheckType` is "one or more comma-separated health check types"
//!   (`smithy_query(query="doc",shape="AutoScalingGroup",member="HealthCheckType")`) targeting
//!   `XmlStringMaxLen32` (`@length` min 1 max 32), with no enumerated set of its own — so the
//!   submitted string is stored as written, never augmented with the default check and never
//!   re-ordered. What this suite adds for that member is the ORDER half alone: its refusals —
//!   a value outside the published set, a value past that maximum, and a list naming the default
//!   check beside another type — are already asserted by `accepted_create_read_back.rs`,
//!   `unreadable_argument_values.rs` and `nested_member_constraint_clauses.rs`.
//!
//! The rows span what the rule generalises over: the SHAPE of an exclusion expression (a wild
//! card, a family prefix, a whole instance type name, a single character), the COUNT of them
//! (one, a handful, and one inside the maximum the member admits — with one PAST it refused),
//! their ORDER (an order no sort of the list would produce) and their repetition, the LENGTH of
//! one element at the element's own bound, and — for the health check types — how MANY types the
//! list names and in which order.

use crate::support::{
    borrowed, create_launch_template, described_groups, emulator, group_exists, list_members, p,
    query, tag_value, tag_values, xml_unescape,
};

/// The launch template every policy here launches from, created over Amazon EC2's own wire.
const TEMPLATE: &str = "lt-exclusions-read-back";

/// The zone every group here places its instances in.
const ZONE: &str = "us-west-2a";

/// The group every row creates and reads back.
const GROUP: &str = "asg-exclusions-read-back";

/// The code Amazon EC2 Auto Scaling answers a request whose values it cannot use.
const VALIDATION_ERROR: &str = "ValidationError";

/// The first override of the mixed instances policy every row states.
const FIRST_OVERRIDE: &str = "MixedInstancesPolicy.LaunchTemplate.Overrides.member.1";

/// The member path the validating walk names that override's exclusion list at, as this
/// service's recorded refusals spell one: the element's 1-based position, then the collection
/// step.
const EXCLUSIONS_MEMBER: &str =
    "mixedInstancesPolicy.launchTemplate.overrides.1.member.instanceRequirements.\
     excludedInstanceTypes";

/// The maximum number of exclusion expressions the member admits
/// (`smithy_query(query="shape",shape="ExcludedInstanceTypes")`), and the maximum length of one
/// of them — written out here rather than imported so a wrong bound in the implementation
/// cannot make a row pass.
const MAX_EXCLUSIONS: usize = 400;
const MAX_EXCLUSION_LENGTH: usize = 30;

/// The members every create here carries beside the ones a row states: the group's name, its
/// size bounds, its zone, the mixed instances policy's own launch template and the two members
/// `InstanceRequirements` requires (`$VCpuCount` and `$MemoryMiB`).
fn standing() -> Vec<(String, String)> {
    vec![
        p("AutoScalingGroupName", GROUP),
        p("MinSize", "0"),
        p("MaxSize", "1"),
        p("AvailabilityZones.member.1", ZONE),
        p(
            "MixedInstancesPolicy.LaunchTemplate.LaunchTemplateSpecification.LaunchTemplateName",
            TEMPLATE,
        ),
        p(
            &format!("{FIRST_OVERRIDE}.InstanceRequirements.VCpuCount.Min"),
            "2",
        ),
        p(
            &format!("{FIRST_OVERRIDE}.InstanceRequirements.MemoryMiB.Min"),
            "1024",
        ),
    ]
}

/// [`standing`] carrying `exclusions` as the override's `ExcludedInstanceTypes`, each element
/// at its own 1-based position, in the order the row states them.
fn creating_with(exclusions: &[String]) -> Vec<(String, String)> {
    let mut params = standing();
    for (index, exclusion) in exclusions.iter().enumerate() {
        params.push(p(
            &format!(
                "{FIRST_OVERRIDE}.InstanceRequirements.ExcludedInstanceTypes.member.{}",
                index + 1
            ),
            exclusion.clone(),
        ));
    }
    params
}

/// The error code and message of a refusal body.
fn refusal(body: &str) -> (String, String) {
    (
        tag_value(body, "Code"),
        xml_unescape(&tag_value(body, "Message")),
    )
}

/// The clause AWS answers a collection past its own `@length` maximum with: the whole submitted
/// collection as the value, the member it arrived on, and the bound that was broken. Written
/// out here rather than imported for the reason the bounds above are.
fn past_the_maximum(submitted: &[String], member: &str, maximum: usize) -> String {
    format!(
        "1 validation error detected: Value '[{}]' at '{member}' failed to satisfy constraint: \
         Member must have length less than or equal to {maximum}",
        submitted.join(", ")
    )
}

/// `count` exclusion expressions, each distinct: the single characters the element's pattern
/// admits, then the two-character combinations of them, which is the shape of a list a client
/// excludes by generation or family prefix with.
fn exclusions(count: usize) -> Vec<String> {
    let alphabet: Vec<char> = ('a'..='z').chain('0'..='9').collect();
    let mut out: Vec<String> = alphabet.iter().map(::std::string::ToString::to_string).collect();
    let mut at = 0usize;
    while out.len() < count {
        let first = alphabet[(at / alphabet.len()) % alphabet.len()];
        let second = alphabet[at % alphabet.len()];
        out.push(format!("{first}{second}"));
        at += 1;
    }
    out.truncate(count);
    out
}

/// One exclusion-list row: the case and the expressions it submits.
struct Exclusions {
    case: &'static str,
    expressions: Vec<String>,
}

/// The lists a row submits: the expression forms the member documents, an order no sort would
/// produce, a repeated expression, an element at the element's own maximum length, and a count
/// one inside the maximum the member admits.
///
/// The rows stop ONE expression inside that maximum deliberately: the recorded create this
/// report was filed from carries a list OF EXACTLY THAT MANY instance type NAMES and is refused
/// by AWS, through a layer whose requirement clause the recording does not carry, so what the
/// service answers a list of exactly 400 long expressions is not settled here — while the count
/// one PAST the maximum is the member's own modelled bound and is asserted below.
fn accepted_lists() -> Vec<Exclusions> {
    vec![
        Exclusions {
            case: "one wild-card expression",
            expressions: vec!["c5*.*".to_string()],
        },
        Exclusions {
            case: "the expression forms the member documents, in an order no sort would produce",
            expressions: ["m5.8xlarge", "*3*", "a1.2xlarge", "r*", "m5a.*"]
                .iter()
                .map(::std::string::ToString::to_string)
                .collect(),
        },
        Exclusions {
            case: "single-character expressions",
            expressions: ["a", "b", "c", "d", "e", "f", "g", "h"]
                .iter()
                .map(::std::string::ToString::to_string)
                .collect(),
        },
        Exclusions {
            case: "the same expression twice, which the member does not de-duplicate",
            expressions: vec!["r*".to_string(), "c5*".to_string(), "r*".to_string()],
        },
        Exclusions {
            case: "an expression at the element's own maximum length",
            expressions: vec![
                "z".repeat(MAX_EXCLUSION_LENGTH),
                "t3.micro".to_string(),
            ],
        },
        Exclusions {
            case: "one expression inside the count the member admits",
            expressions: exclusions(MAX_EXCLUSIONS - 1),
        },
    ]
}

/// RULE: every exclusion expression a create the service accepted submitted is reported back by
/// the group, element for element and in submission order.
#[tokio::test]
async fn the_exclusion_list_is_read_back_exactly_as_submitted() {
    for row in accepted_lists() {
        let case = format!("{} ({} expressions)", row.case, row.expressions.len());
        let (router, _engine) = emulator();
        create_launch_template(&router, TEMPLATE).await;
        let params = creating_with(&row.expressions);
        let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a list the member admits must be accepted, got {status}: {body}"
        );
        let described = described_groups(&router, GROUP).await;
        let reported: Vec<String> = list_members(&described, "ExcludedInstanceTypes")
            .into_iter()
            .map(xml_unescape)
            .collect();
        assert_eq!(
            reported, row.expressions,
            "case {case:?}: expected the submitted expressions in submission order, got \
             {reported:?}"
        );
    }
}

/// RULE: a list one expression past the member's maximum refuses the create whole — so nothing
/// is stored — and the create that follows it under the same name is served and reads ITS OWN
/// list back, never the refused one's.
#[tokio::test]
async fn a_list_past_the_maximum_stores_nothing_and_the_accepted_one_reads_back() {
    let past = exclusions(MAX_EXCLUSIONS + 1);
    let (router, _engine) = emulator();
    create_launch_template(&router, TEMPLATE).await;
    let (status, body) =
        query(&router, "CreateAutoScalingGroup", &borrowed(&creating_with(&past))).await;
    assert_eq!(
        status, 400,
        "a list past the member's maximum must be refused, got {status}: {body}"
    );
    let answered = refusal(&body);
    assert_eq!(
        (answered.0.as_str(), answered.1.as_str()),
        (
            VALIDATION_ERROR,
            past_the_maximum(&past, EXCLUSIONS_MEMBER, MAX_EXCLUSIONS).as_str()
        ),
        "the refusal must state the submitted list, the member and the bound, got {answered:?}"
    );
    assert!(
        !group_exists(&router, GROUP).await,
        "the refused create must leave no group behind"
    );

    // The create that follows it under the SAME name is served, and the group reports the list
    // IT submitted rather than the one the refused create carried.
    let accepted = exclusions(MAX_EXCLUSIONS - 1);
    let (status, body) = query(
        &router,
        "CreateAutoScalingGroup",
        &borrowed(&creating_with(&accepted)),
    )
    .await;
    assert_eq!(
        status, 200,
        "the create that follows the refused one must be served, got {status}: {body}"
    );
    let described = described_groups(&router, GROUP).await;
    let reported: Vec<String> = list_members(&described, "ExcludedInstanceTypes")
        .into_iter()
        .map(xml_unescape)
        .collect();
    assert_eq!(
        reported, accepted,
        "the group must report the accepted create's list, got {} expressions",
        reported.len()
    );
}

/// One health-check row: the case and the string it submits. Every row here is a string the
/// member ADMITS: the refusals of a `HealthCheckType` — a value outside the published set, a
/// value past `XmlStringMaxLen32` and a list naming the default check beside another type — are
/// already asserted by `accepted_create_read_back.rs`, `unreadable_argument_values.rs` and
/// `nested_member_constraint_clauses.rs`, so this suite asserts only what none of them does:
/// that the comma-separated list is reported back in the ORDER it was submitted, with no type
/// of the service's own inserted.
struct HealthChecks {
    case: &'static str,
    value: &'static str,
}

/// The health check strings a row submits: one type on its own, the list the member documents
/// ("one or more comma-separated health check types") over the types it publishes besides the
/// default, and the same types in orders no sort of them would produce.
const HEALTH_CHECK_ROWS: &[HealthChecks] = &[
    HealthChecks {
        case: "one type besides the default",
        value: "ELB",
    },
    HealthChecks {
        case: "every type the member publishes besides the default",
        value: "EBS,ELB,VPC_LATTICE",
    },
    HealthChecks {
        case: "the same types in an order no sort would produce",
        value: "VPC_LATTICE,ELB,EBS",
    },
    HealthChecks {
        case: "two of them in the other order again",
        value: "ELB,EBS",
    },
];

/// RULE: the health check types a create the service accepted submitted are reported back
/// character for character — no type of the service's own inserted, and the list in the order it
/// was submitted rather than in the order the service lists the set.
#[tokio::test]
async fn the_health_check_types_are_read_back_exactly_as_submitted() {
    for row in HEALTH_CHECK_ROWS {
        let case = format!("{:?}: {}", row.value, row.case);
        let (router, _engine) = emulator();
        create_launch_template(&router, TEMPLATE).await;
        let mut params = standing();
        params.push(p("HealthCheckType", row.value));
        let (status, body) = query(&router, "CreateAutoScalingGroup", &borrowed(&params)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a string the member admits must be accepted, got {status}: {body}"
        );
        let described = described_groups(&router, GROUP).await;
        let reported = tag_values(&described, "HealthCheckType");
        assert_eq!(
            reported,
            vec![row.value.to_string()],
            "case {case:?}: expected the submitted string verbatim, got {reported:?}"
        );
    }
}
