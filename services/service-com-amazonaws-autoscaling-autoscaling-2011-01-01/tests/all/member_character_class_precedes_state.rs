// SPDX-License-Identifier: CC0-1.0

//! What this service answers a request whose `AutoScalingGroupName` its MODEL does not admit,
//! over the awsQuery wire.
//!
//! The rule under test: every input member is held to the constraints the model declares for
//! it BEFORE any state is resolved, so whether the group, the instance or a pending lifecycle
//! action exists is irrelevant to the answer. A value outside the character class the member
//! declares is refused with HTTP 400 `ValidationError` and the one validation-error template,
//! naming the member that failed and printing the class the model declares; the clause states
//! NO value, because no character outside that class can be carried by the XML document the
//! answer is written in.
//!
//! The second half: a member that admits a name OR an Amazon Resource Name is PARSED as part
//! of admitting the request, so a value written in the ARN form that is not a well-formed ARN
//! of the resource the member takes is refused with HTTP 400 `InvalidParameterValue` and the
//! fixed sentence AWS states for it — again before any lookup.
//!
//! Each table spans what its rule generalises over: which operation and member carry the
//! constraint, which character of the class the value broke and where in the value it sat,
//! and — for the group's own existence — whether the account holds the group at all.

use crate::support::{borrowed, new_engine, p, query, router_with, tag_value, xml_unescape};

/// The error code Amazon EC2 Auto Scaling answers a refusal of a request's arguments with.
/// Spelled out here rather than imported, so a wrong constant in the implementation cannot
/// make a row pass.
const VALIDATION_ERROR: &str = "ValidationError";

/// The error code it answers a value it could only read as an ARN and could not with.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The expression `XmlStringMaxLen255`, `XmlStringMaxLen19` and `ResourceName` all declare, as
/// the MODEL writes it
/// (`smithy_query(query="shape",shape="XmlStringMaxLen255,XmlStringMaxLen19,ResourceName")`)
/// — the printable range of XML, with the planes above the Basic Multilingual Plane written as
/// the UTF-16 surrogate-pair range that encodes them.
const XML_STRING_PATTERN: &str =
    r"^[\u0020-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$";

/// The whole message one validation error about a member outside its `@pattern` states: the
/// member path, the expression's body, and no value at all.
fn pattern_error(member: &str, expression: &str) -> String {
    let printed = expression
        .strip_prefix('^')
        .and_then(|body| body.strip_suffix('$'))
        .unwrap_or(expression);
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: Member \
         must satisfy regular expression pattern: {printed}"
    )
}

/// The sentence AWS states for a value on a name-or-ARN member written in the ARN form that it
/// could not read as an ARN of the resource that member takes: fixed text, naming neither the
/// member nor the value.
const INVALID_ARN: &str = "Invalid ARN specified";

/// The group every row names, and the hook and instance a callback addresses: a request this
/// suite drives is refused on its arguments, so nothing it names is ever created.
const GROUP: &str = "asg-member-class";
const HOOK: &str = "launch-wait";
const INSTANCE: &str = "i-0123456789abcdef0";

/// Post `action` with `params` on a fresh emulator and answer the status, the wire error code
/// and the message a client reads.
async fn answered(action: &str, params: &[(String, String)]) -> (u16, String, String) {
    let router = router_with(new_engine());
    let (status, body) = query(&router, action, &borrowed(params)).await;
    (
        status,
        tag_value(&body, "Code"),
        xml_unescape(&tag_value(&body, "Message")),
    )
}

/// The members a callback carries beside the group name, so only the group name is under test.
fn callback_members() -> Vec<(String, String)> {
    vec![
        p("LifecycleHookName", HOOK),
        p("InstanceId", INSTANCE),
        p("LifecycleActionResult", "CONTINUE"),
    ]
}

/// The members a heartbeat carries beside the group name.
fn heartbeat_members() -> Vec<(String, String)> {
    vec![p("LifecycleHookName", HOOK), p("InstanceId", INSTANCE)]
}

/// The members a termination carries beside the group name.
fn termination_members() -> Vec<(String, String)> {
    vec![
        p("InstanceId", INSTANCE),
        p("ShouldDecrementDesiredCapacity", "false"),
    ]
}

/// One row of the character-class table: the case, the action, the members it carries beside
/// the group name, and the group name submitted.
type ClassRow = (String, &'static str, Vec<(String, String)>, String);

/// One row of the tables that vary only the OPERATION: the case, the action, and the members
/// it carries beside the group name.
type DoorRow = (&'static str, &'static str, Vec<(String, String)>);

/// RULE: a value outside the character class its member declares is refused before any state
/// is resolved, with the one validation-error template naming the member and printing the
/// class — and no value, which the answer's document could not carry.
///
/// The rows span the three operations whose group-name member the recorded requests reach, the
/// kind of character that put the value outside the class, and where in the value it sat.
#[tokio::test]
async fn a_group_name_outside_its_character_class_is_refused_before_any_lookup() {
    let mut rows: Vec<ClassRow> = Vec::new();
    // (case, the character outside the class, where in the name it sits)
    let outside: [(&str, char); 4] = [
        ("a C0 control character", '\u{1}'),
        ("the bell character", '\u{7}'),
        ("a unit separator", '\u{1F}'),
        ("a noncharacter past the second range", '\u{FFFE}'),
    ];
    for (what, character) in outside {
        for (where_, name) in [
            ("leading", format!("{character}{GROUP}")),
            ("inside", format!("asg{character}group")),
            ("trailing", format!("{GROUP}{character}")),
        ] {
            for (action, members) in [
                (
                    "TerminateInstanceInAutoScalingGroup",
                    termination_members(),
                ),
                ("CompleteLifecycleAction", callback_members()),
                ("RecordLifecycleActionHeartbeat", heartbeat_members()),
            ] {
                rows.push((
                    format!("{what} {where_} in a name {action} reads"),
                    action,
                    members,
                    name.clone(),
                ));
            }
        }
    }

    let expected = pattern_error("autoScalingGroupName", XML_STRING_PATTERN);
    for (case, action, members, name) in rows {
        let mut params = members;
        params.push(p("AutoScalingGroupName", name.clone()));
        let (status, code, message) = answered(action, &params).await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (400, VALIDATION_ERROR, expected.as_str()),
            "case {case:?}: expected a 400 {VALIDATION_ERROR} stating {expected:?}, got {status} \
             {code:?} with {message:?}"
        );
    }
}

/// RULE: the refusal is the same whether or not the account holds a group, an instance or a
/// pending lifecycle action, because the member is judged before any of them is looked for.
///
/// The rows differ in what the account holds when the refused request arrives, which is the
/// state the previous table proves irrelevant — the group created here is the very group whose
/// name the rows then spell with one character outside the class.
#[tokio::test]
async fn the_refusal_does_not_depend_on_what_the_account_holds() {
    let router = router_with(new_engine());
    let (status, body) = query(
        &router,
        "CreateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", GROUP),
            ("LaunchTemplate.LaunchTemplateName", "lt-1"),
            ("MinSize", "0"),
            ("MaxSize", "3"),
            ("DesiredCapacity", "0"),
            ("AvailabilityZones.member.1", "us-west-2a"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "creating {GROUP:?} must succeed, got {status} with {body:?}"
    );

    let expected = pattern_error("autoScalingGroupName", XML_STRING_PATTERN);
    // (case, the action, the members it carries beside the group name)
    let rows: Vec<DoorRow> = vec![
        (
            "a termination against the group the account holds",
            "TerminateInstanceInAutoScalingGroup",
            termination_members(),
        ),
        (
            "a callback against the group the account holds",
            "CompleteLifecycleAction",
            callback_members(),
        ),
        (
            "a heartbeat against the group the account holds",
            "RecordLifecycleActionHeartbeat",
            heartbeat_members(),
        ),
    ];
    for (case, action, members) in rows {
        let mut params = members;
        // The group the account DOES hold, with one character the class excludes appended.
        params.push(p("AutoScalingGroupName", format!("{GROUP}\u{1}")));
        let (status, body) = query(&router, action, &borrowed(&params)).await;
        let message = xml_unescape(&tag_value(&body, "Message"));
        assert_eq!(
            (status, tag_value(&body, "Code").as_str(), message.as_str()),
            (400, VALIDATION_ERROR, expected.as_str()),
            "case {case:?}: expected a 400 {VALIDATION_ERROR} stating {expected:?}, got {status} \
             with {message:?}"
        );
    }
}

/// RULE: a member that admits a group NAME or a group ARN reads a value that can only be an
/// ARN as one — one written in the ARN form, or one longer than a group name may be — and
/// refuses a value that is not a well-formed Auto Scaling group ARN with HTTP 400
/// `InvalidParameterValue` and one fixed sentence, before any lifecycle action is looked for.
///
/// The rows span how such a value can fail to be a group ARN: too few fields, an empty field
/// the form requires, another vendor's namespace, another resource type, no group name after
/// the identifier, and a value no group NAME could be — one character past the 255 every other
/// operation's `AutoScalingGroupName` admits (`XmlStringMaxLen255`), and one at the 1600 this
/// member admits.
#[tokio::test]
async fn a_group_reference_that_is_no_group_arn_is_refused_before_any_lookup() {
    let account = ::engine::emulator_account_id();
    // (case, the value the group-name member carries)
    let rows: Vec<(&str, String)> = vec![
        ("an ARN prefix and nothing else", "arn:".to_string()),
        (
            "too few fields for an ARN",
            format!("arn:aws:autoscaling:us-west-2:{account}"),
        ),
        (
            "no partition",
            format!("arn::autoscaling:us-west-2:{account}:autoScalingGroup:1:autoScalingGroupName/{GROUP}"),
        ),
        (
            "no vendor",
            format!("arn:aws::us-west-2:{account}:autoScalingGroup:1:autoScalingGroupName/{GROUP}"),
        ),
        (
            "another vendor's namespace",
            format!("arn:aws:ec2:us-west-2:{account}:autoScalingGroup:1:autoScalingGroupName/{GROUP}"),
        ),
        (
            "another resource type of this vendor",
            format!("arn:aws:autoscaling:us-west-2:{account}:scalingPolicy:1:autoScalingGroupName/{GROUP}"),
        ),
        (
            "a group ARN naming no group",
            format!("arn:aws:autoscaling:us-west-2:{account}:autoScalingGroup:1"),
        ),
        (
            "a group ARN whose name is empty",
            format!("arn:aws:autoscaling:us-west-2:{account}:autoScalingGroup:1:autoScalingGroupName/"),
        ),
        (
            "one character past the longest a group name may be",
            "v".repeat(256),
        ),
        (
            "a value at the longest the member itself admits",
            "v".repeat(1600),
        ),
    ];
    for (case, reference) in rows {
        for (action, members) in [
            ("CompleteLifecycleAction", callback_members()),
            ("RecordLifecycleActionHeartbeat", heartbeat_members()),
        ] {
            let mut params = members;
            params.push(p("AutoScalingGroupName", reference.clone()));
            let (status, code, message) = answered(action, &params).await;
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                (400, INVALID_PARAMETER_VALUE, INVALID_ARN),
                "case {case:?} through {action}: expected a 400 {INVALID_PARAMETER_VALUE} stating \
                 {INVALID_ARN:?}, got {status} {code:?} with {message:?}"
            );
        }
    }
}

/// RULE: where that reading STOPS — a callback that names neither a token nor an instance
/// addresses no lifecycle action at all, and is refused for THAT ahead of the group reference
/// it carried, exactly as it is ahead of every lookup.
///
/// The rows differ in the group reference the unaddressed callback carries, including the two
/// a reference can only be read as an ARN from, so no row depends on the reference at all.
#[tokio::test]
async fn an_unaddressed_callback_is_refused_for_its_address_first() {
    let account = ::engine::emulator_account_id();
    let expected = "No Lifecycle Action found because no token or instance ID is provided";
    // (case, the group reference the callback carries)
    let rows: Vec<(&str, String)> = vec![
        ("a plain group name", GROUP.to_string()),
        (
            "a value in the ARN form that names no group",
            format!("arn:aws:autoscaling:us-west-2:{account}:autoScalingGroup:1"),
        ),
        (
            "a value longer than a group name may be",
            "v".repeat(1600),
        ),
    ];
    for (case, reference) in rows {
        for (action, members) in [
            ("CompleteLifecycleAction", vec![p("LifecycleHookName", HOOK), p("LifecycleActionResult", "CONTINUE")]),
            ("RecordLifecycleActionHeartbeat", vec![p("LifecycleHookName", HOOK)]),
        ] {
            let mut params = members;
            params.push(p("AutoScalingGroupName", reference.clone()));
            let (status, code, message) = answered(action, &params).await;
            assert_eq!(
                (status, code.as_str(), message.as_str()),
                (400, VALIDATION_ERROR, expected),
                "case {case:?} through {action}: expected a 400 {VALIDATION_ERROR} stating \
                 {expected:?}, got {status} {code:?} with {message:?}"
            );
        }
    }
}

/// RULE: the other side of that reading — a well-formed Auto Scaling group ARN ADDRESSES the
/// group it names, so a callback carrying one is answered exactly as one carrying the group's
/// own name is, and a name no group answers to is still a name rather than an ARN.
///
/// The rows differ in HOW the request addresses the group: by name, and by the ARN the service
/// itself reports for that group.
#[tokio::test]
async fn a_well_formed_group_arn_addresses_the_group_it_names() {
    let router = router_with(new_engine());
    let (status, body) = query(
        &router,
        "CreateAutoScalingGroup",
        &[
            ("AutoScalingGroupName", GROUP),
            ("LaunchTemplate.LaunchTemplateName", "lt-1"),
            ("MinSize", "0"),
            ("MaxSize", "3"),
            ("DesiredCapacity", "0"),
            ("AvailabilityZones.member.1", "us-west-2a"),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "creating {GROUP:?} must succeed, got {status} with {body:?}"
    );
    let (status, body) = query(
        &router,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", GROUP)],
    )
    .await;
    assert_eq!(
        status, 200,
        "reading {GROUP:?} back must succeed, got {status} with {body:?}"
    );
    let arn = tag_value(&body, "AutoScalingGroupARN");
    assert!(
        !arn.is_empty(),
        "the group the account holds must report its own ARN, got {body:?}"
    );

    // (case, how the request addresses the group)
    let rows: Vec<(&str, String)> = vec![
        ("by its name", GROUP.to_string()),
        ("by the ARN the service reports for it", arn.clone()),
    ];
    for (case, reference) in rows {
        for (action, members) in [
            ("CompleteLifecycleAction", callback_members()),
            ("RecordLifecycleActionHeartbeat", heartbeat_members()),
        ] {
            let mut params = members;
            params.push(p("AutoScalingGroupName", reference.clone()));
            let (status, body) = query(&router, action, &borrowed(&params)).await;
            let message = xml_unescape(&tag_value(&body, "Message"));
            // The group holds no instance and no hook, so both doors answer for the ACTION
            // they were addressed at — which is what proves the ARN resolved to this group
            // rather than being read as a name nothing answers to.
            assert_eq!(
                (status, tag_value(&body, "Code").as_str()),
                (400, VALIDATION_ERROR),
                "case {case:?} through {action}: expected a 400 {VALIDATION_ERROR}, got {status} \
                 with {message:?}"
            );
            assert!(
                message.contains(INSTANCE) && !message.contains(INVALID_ARN),
                "case {case:?} through {action}: expected the refusal to be about the lifecycle \
                 action it addressed, got {message:?}"
            );
        }
    }
}
