// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for ONE rule about how this service names a LIST ELEMENT in a refusal.
//!
//! Every case drives a real `POST /` awsJson1_0 request through the `MultiServiceRouter`,
//! reusing the harness of `gateway_lifecycle`, the interval helpers of the
//! `bandwidth_rate_limit_schedule` suite, the mapping helpers of
//! `hypervisor_property_mappings` and the scene and clause reader of
//! `refusal_names_the_member_one_way`, so what is asserted is the wire behaviour and this
//! suite reads a refusal's member path the one way the crate's suites do.
//!
//! The rule under test: a refusal that names WHICH element of a list member it is about
//! numbers that element by its one-based place in the list as the request sent it — the
//! first element is `1` and the last is the list's length — so one service answers "which
//! element did you refuse?" in a single numbering, whichever member the refusal is about and
//! whether the element is named by a validation path (`tags.2.member.value`) or by a
//! sentence that states a rule the model carries only in prose.
//!
//! The tables below span that class rather than one request, over EVERY member of this
//! service a refusal names an element position of:
//!
//! * `BandwidthRateLimitIntervals`, numbered in prose — every way a bandwidth rate limit
//!   schedule can be refused for an element of it (an interval that ends before it starts,
//!   an interval naming a day of the week twice, and a pair of intervals that overlap,
//!   which names TWO elements), with the offending element at the front, in the middle and
//!   at the back of lists of one, two, three and twenty — the published maximum of that
//!   member, `@length(min: 0, max: 20)`
//!   (`smithy_query(query="shape",shape="BandwidthRateLimitIntervals")`);
//! * `Tags` and `VmwareToAwsTagMappings`, numbered in a validation path — each of the two
//!   prose tag-pair rules broken by the element at the front, in the middle and at the back
//!   of lists of one, two, three and twenty, through the operation that carries each member
//!   (`TagResource` and `PutHypervisorPropertyMappings`);
//! * `TagKeys`, numbered in a validation path that names the ELEMENT ITSELF
//!   (`tagKeys.2.member`) rather than a member inside it, because its elements are tag keys
//!   rather than structures (`smithy_query(query="shape",shape="TagKeys")`) — the reserved
//!   tag-key namespace broken by the element at the front, in the middle and at the back of
//!   lists of one, two, three and twenty, through `UntagResource`, the operation that
//!   carries that member.
//!
//! The last two tests are the cross-member rows: for the same ordinal element, the number
//! the prose refusal states and the number each validation path carries are the same
//! number; and that these four members are every member this service numbers an element of
//! is not left to hand maintenance —
//! [`the_tables_span_every_position_naming_refusal_the_source_carries`] derives that class
//! from the crate's own source, and holds the tables against the derivation, as this crate's
//! other censuses are held against theirs. The derivation reads EVERY helper the source
//! declares for building the validation path of a list element — recognised by its signature
//! ([`path_helpers`]) rather than named one at a time, so a helper this crate gains, and the
//! one it already has beside the first, is read like the first — every list member a call of
//! one of them builds a path for, and every refusal sentence that states a position.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_backupgateway_backuponpremises_v20210101 as backup_gateway;

use backup_gateway::ops::types::BandwidthRateLimitInterval;
use backup_gateway::state::BANDWIDTH_RATE_LIMIT_SCHEDULE_INVALID;

use crate::aws_tag_rules_span_every_tag_pair::put_mappings;
use crate::bandwidth_rate_limit_schedule::interval;
use crate::gateway_lifecycle::{build_engine, build_router, call, create, Reply};
use crate::gateway_server_association::message_of;
use crate::hypervisor_property_mappings::mapping;
use crate::put_bandwidth_rate_limit_schedule::put_schedule;
use crate::refusal_names_the_member_one_way::{named_member, scene, Scene};
use crate::reserved_tag_keys_are_not_removable::untag;
use crate::validation_census_names_every_cause::{source_files, src_dir};

/// A schedule of `len` intervals that holds together: one per hour of the day on a single
/// day of the week, so no two of them share a minute and none of them is refused. The rows
/// below replace one or two of these with the offending interval(s), so the refusal has to
/// state WHERE in the list the offence sits.
fn holding_list(len: usize) -> Vec<BandwidthRateLimitInterval> {
    (0..len)
        .map(|hour| interval(hour as i32, 0, hour as i32, 59, &[0], Some(51_200)))
        .collect()
}

/// Every element position a refusal's sentence names, in the order it names them: the
/// numbers that follow "position"/"positions", read back out of the message so the
/// assertion is independent of the rest of the wording, which AWS does not publish.
fn named_positions(message: &str) -> Vec<usize> {
    let mut positions = Vec::new();
    let mut words = message.split_whitespace().peekable();
    while let Some(word) = words.next() {
        if !word.starts_with("position") {
            continue;
        }
        while let Some(next) = words.peek() {
            if let Ok(number) = next.trim_end_matches([',', '.', ':']).parse::<usize>() {
                positions.push(number);
                words.next();
            } else if *next == "and" {
                words.next();
            } else {
                break;
            }
        }
    }
    positions
}

/// The element position the validation path inside a constraint clause carries:
/// `<list>.<position>.member.<member>` — read off the path the refusal NAMES
/// ([`named_member`], the one reader of a constraint clause's member path).
fn position_in_path(message: &str) -> usize {
    let path = named_member(message);
    let mut segments = path.split('.');
    segments.next();
    segments
        .next()
        .and_then(|segment| segment.parse().ok())
        .unwrap_or_else(|| panic!("no element position in path {path:?}"))
}

/// One row: the schedule sent, and the element position(s) the refusal must name.
struct Row {
    case: &'static str,
    intervals: Vec<BandwidthRateLimitInterval>,
    expected: Vec<usize>,
}

/// An interval that is no window of a single day — it ends in an earlier hour than it
/// starts — at `position` of a list of `len`.
fn inverted_at(len: usize, position: usize) -> Vec<BandwidthRateLimitInterval> {
    let mut intervals = holding_list(len);
    intervals[position - 1] = interval(22, 0, 6, 0, &[3], Some(51_200));
    intervals
}

/// An interval naming one day of the week twice, at `position` of a list of `len`.
fn repeated_day_at(len: usize, position: usize) -> Vec<BandwidthRateLimitInterval> {
    let mut intervals = holding_list(len);
    intervals[position - 1] = interval(9, 0, 10, 0, &[1, 1], None);
    intervals
}

/// Two intervals sharing a day of the week and a minute of it, at `first` and `second` of a
/// list of `len`. They sit on a day no other interval of the list names, so the pair the
/// refusal is about is exactly this one.
fn overlapping_at(
    len: usize,
    first: usize,
    second: usize,
) -> Vec<BandwidthRateLimitInterval> {
    let mut intervals = holding_list(len);
    intervals[first - 1] = interval(9, 0, 10, 0, &[3], Some(51_200));
    intervals[second - 1] = interval(9, 30, 10, 30, &[3], Some(102_400));
    intervals
}

/// The refusals, spanning each way an element of the schedule is refused and where in the
/// list the offending element sits.
fn rows() -> Vec<Row> {
    let row = |case, intervals, expected| Row {
        case,
        intervals,
        expected,
    };
    vec![
        row(
            "an inverted interval, the only element",
            inverted_at(1, 1),
            vec![1],
        ),
        row(
            "an inverted interval, first of two",
            inverted_at(2, 1),
            vec![1],
        ),
        row(
            "an inverted interval, second of two",
            inverted_at(2, 2),
            vec![2],
        ),
        row(
            "an inverted interval, second of three",
            inverted_at(3, 2),
            vec![2],
        ),
        row(
            "an inverted interval, last of three",
            inverted_at(3, 3),
            vec![3],
        ),
        row(
            "an inverted interval, last of the twenty-element maximum",
            inverted_at(20, 20),
            vec![20],
        ),
        row(
            "a repeated day of the week, the only element",
            repeated_day_at(1, 1),
            vec![1],
        ),
        row(
            "a repeated day of the week, second of two",
            repeated_day_at(2, 2),
            vec![2],
        ),
        row(
            "a repeated day of the week, third of three",
            repeated_day_at(3, 3),
            vec![3],
        ),
        row(
            "a repeated day of the week, last of the twenty-element maximum",
            repeated_day_at(20, 20),
            vec![20],
        ),
        row(
            "an overlapping pair, the first two elements",
            overlapping_at(2, 1, 2),
            vec![1, 2],
        ),
        row(
            "an overlapping pair, the last two of three",
            overlapping_at(3, 2, 3),
            vec![2, 3],
        ),
        row(
            "an overlapping pair straddling an element that holds",
            overlapping_at(3, 1, 3),
            vec![1, 3],
        ),
        row(
            "an overlapping pair, the last two of the twenty-element maximum",
            overlapping_at(20, 19, 20),
            vec![19, 20],
        ),
        row(
            "an overlapping pair, the first and the last of twenty",
            overlapping_at(20, 1, 20),
            vec![1, 20],
        ),
    ]
}

/// A refused schedule names the offending interval by its one-based place in the list the
/// request sent: never `0`, never past the list's length, and the last element of a list of
/// `n` is `n`.
#[tokio::test]
async fn a_refused_schedule_names_the_interval_by_its_one_based_position() {
    let engine = build_engine();
    let router = build_router(&engine);
    let arn = create(&router, "gw-positions").await;

    for Row {
        case,
        intervals,
        expected,
    } in rows()
    {
        let reply = put_schedule(&router, &arn, &intervals).await;
        assert_eq!(
            (
                reply.status,
                reply.code.as_deref(),
                reply
                    .body
                    .get("ErrorCode")
                    .and_then(serde_json::Value::as_str),
            ),
            (
                400,
                Some("ValidationException"),
                Some(BANDWIDTH_RATE_LIMIT_SCHEDULE_INVALID),
            ),
            "case {case:?}: the schedule must be refused with 400 ValidationException and \
             the {BANDWIDTH_RATE_LIMIT_SCHEDULE_INVALID:?} ErrorCode, got {} {:?}",
            reply.status,
            reply.body
        );

        let stated = message_of(&reply);
        let named = named_positions(&stated);
        assert_eq!(
            named, expected,
            "case {case:?}: the refusal must name the offending element(s) at position(s) \
             {expected:?}, got {named:?} in {stated:?}"
        );
        assert!(
            named
                .iter()
                .all(|position| (1..=intervals.len()).contains(position)),
            "case {case:?}: every named position must be a place in a list of {} elements, \
             counted from 1, got {named:?} in {stated:?}",
            intervals.len()
        );

        let fragment = match named.as_slice() {
            [only] => format!("at position {only} "),
            [first, second] => format!("at positions {first} and {second} "),
            other => panic!("case {case:?}: unexpected positions {other:?} in {stated:?}"),
        };
        assert!(
            stated.contains(&fragment),
            "case {case:?}: the refusal must state {fragment:?}, got {stated:?}"
        );
    }
}

/// A tag key the model's own prose reserves — "The key can't start with `aws:`"
/// (`smithy_query(query="shape",shape="Tag")`, member `Key`) — and inside `TagKey`'s
/// `@pattern`, so the boundary validator hands it to the handler that refuses it.
const RESERVED_KEY: &str = "aws:owner";

/// A tag value carrying a space, which the `Tag` shape's own prose refuses ("Spaces are not
/// allowed in tag values") and `TagValue`'s `@pattern` of `^[^\x00]*$` admits.
const SPACED_VALUE: &str = "two words";

/// Which HALF of an Amazon Web Services tag pair a row breaks a rule in: both prose rules
/// are about one half of the pair, so a refusal names either the key member or the value
/// member of the element it is about.
#[derive(Clone, Copy, Debug)]
enum Half {
    Key,
    Value,
}

/// A list member of this service whose refusal names an element position in a VALIDATION
/// PATH, and the operation a request carries it to.
#[derive(Clone, Copy, Debug)]
enum PathMember {
    /// A resource's `Tags`, as `TagResource` carries them.
    Tags,
    /// A hypervisor property mapping's Amazon Web Services half, as
    /// `PutHypervisorPropertyMappings` carries it.
    VmwareToAwsTagMappings,
    /// The tag keys a removal names, as `UntagResource` carries them — the list of this
    /// service whose elements are VALUES rather than structures, so the refused element is
    /// named by its own path and not by a member inside it.
    TagKeys,
}

impl PathMember {
    /// Every list member of this service a refusal names an element position of in a
    /// validation path — what the tables below drive, held against the derivation by
    /// [`the_tables_span_every_position_naming_refusal_the_source_carries`].
    const EVERY: [PathMember; 3] = [
        PathMember::Tags,
        PathMember::VmwareToAwsTagMappings,
        PathMember::TagKeys,
    ];

    /// The member as the model spells it, which is how a derived site below names it.
    fn modelled(self) -> &'static str {
        match self {
            PathMember::Tags => "Tags",
            PathMember::VmwareToAwsTagMappings => "VmwareToAwsTagMappings",
            PathMember::TagKeys => "TagKeys",
        }
    }

    /// The first segment of the validation path: the list member, lowerCamel.
    fn list_path(self) -> &'static str {
        match self {
            PathMember::Tags => "tags",
            PathMember::VmwareToAwsTagMappings => "vmwareToAwsTagMappings",
            PathMember::TagKeys => "tagKeys",
        }
    }

    /// Which half of a tag pair a refusal of this member can be about: both halves for a
    /// member whose element is a pair, and the key alone for a member whose element IS a
    /// tag key.
    fn halves(self) -> &'static [Half] {
        match self {
            PathMember::Tags | PathMember::VmwareToAwsTagMappings => &[Half::Key, Half::Value],
            PathMember::TagKeys => &[Half::Key],
        }
    }

    /// The last segment of the validation path: the half of the pair that broke a rule,
    /// lowerCamel, as the element's own member is spelled in each list
    /// (`smithy_query(query="shape",shape="Tag,VmwareToAwsTagMapping")`) — and `None` for a
    /// member whose element carries no member at all, where the path ends at the element.
    fn half_path(self, half: Half) -> Option<&'static str> {
        match (self, half) {
            (PathMember::Tags, Half::Key) => Some("key"),
            (PathMember::Tags, Half::Value) => Some("value"),
            (PathMember::VmwareToAwsTagMappings, Half::Key) => Some("awsTagKey"),
            (PathMember::VmwareToAwsTagMappings, Half::Value) => Some("awsTagValue"),
            (PathMember::TagKeys, _) => None,
        }
    }

    /// The whole validation path a refusal of the element at `position` must name: the list
    /// member, the element's place counted from 1, the step into the element, and the
    /// element's own member where it has one.
    fn expected_path(self, position: usize, half: Half) -> String {
        let element = format!("{}.{position}.member", self.list_path());
        match self.half_path(half) {
            Some(member) => format!("{element}.{member}"),
            None => element,
        }
    }
}

/// The pair at `place` of a list whose offending element sits at `position`: the pair that
/// breaks the rule `half` names, or a pair that breaks neither.
fn pair_at(place: usize, position: usize, half: Half) -> (String, String) {
    if place != position {
        return (format!("key{place}"), format!("value{place}"));
    }
    match half {
        Half::Key => (RESERVED_KEY.to_string(), format!("value{place}")),
        Half::Value => (format!("key{place}"), SPACED_VALUE.to_string()),
    }
}

/// Send `member` a list of `len` Amazon Web Services tag pairs whose element at `position`
/// breaks the rule `half` names, and hand back what the service answered.
async fn refuse_element(
    router: &MultiServiceRouter,
    scene: &Scene,
    member: PathMember,
    len: usize,
    position: usize,
    half: Half,
) -> Reply {
    match member {
        PathMember::Tags => {
            let pairs: Vec<Value> = (1..=len)
                .map(|place| {
                    let (key, value) = pair_at(place, position, half);
                    json!({ "Key": key, "Value": value })
                })
                .collect();
            call(
                router,
                "TagResource",
                &json!({ "ResourceARN": scene.gateway, "Tags": pairs }),
            )
            .await
        }
        PathMember::VmwareToAwsTagMappings => {
            let mappings: Vec<_> = (1..=len)
                .map(|place| {
                    let (key, value) = pair_at(place, position, half);
                    mapping(
                        &format!("category{place}"),
                        &format!("tag{place}"),
                        &key,
                        &value,
                    )
                })
                .collect();
            put_mappings(router, &scene.hypervisor, &scene.role, &mappings).await
        }
        PathMember::TagKeys => {
            // The element IS the key here, so the rule the element at `position` breaks is
            // the reserved namespace, and every other element is a key this service would
            // remove — nothing is removed, because the refusal precedes the removal.
            let keys: Vec<String> = (1..=len)
                .map(|place| pair_at(place, position, Half::Key).0)
                .collect();
            let keys: Vec<&str> = keys.iter().map(String::as_str).collect();
            untag(router, &scene.gateway, &keys).await
        }
    }
}

/// One row of the validation-path table: the member refused, how long the list was, where
/// in it the offending element sat and which half of that element broke a rule.
struct PathRow {
    case: String,
    member: PathMember,
    len: usize,
    position: usize,
    half: Half,
}

/// Where in a list the offending element sits, spanning the front, the middle and the back
/// of lists of one, two, three and twenty elements — twenty being well inside the tag
/// ceiling a resource carries and the mapping list the model bounds at nothing
/// (`smithy_query(query="shape",shape="VmwareToAwsTagMappings,Tags")`: neither list
/// declares a `@length`).
const PLACES: [(usize, usize); 8] = [
    (1, 1),
    (2, 1),
    (2, 2),
    (3, 2),
    (3, 3),
    (20, 1),
    (20, 10),
    (20, 20),
];

/// Every validation-path row: each member, each half of the pair the prose rules are about
/// that the member carries, at each place of [`PLACES`].
fn path_rows() -> Vec<PathRow> {
    let mut rows = Vec::new();
    for member in PathMember::EVERY {
        for half in member.halves() {
            for (len, position) in PLACES {
                // What the row refuses: the half of the pair for a member whose element is
                // a pair, the element itself for a member whose element is a tag key.
                let what = match member.half_path(*half) {
                    Some(inner) => format!("the {inner} of element {position}"),
                    None => format!("element {position}"),
                };
                rows.push(PathRow {
                    case: format!("{what} of a {len}-element {}", member.modelled()),
                    member,
                    len,
                    position,
                    half: *half,
                });
            }
        }
    }
    rows
}

/// A refused element of a member whose refusal carries a VALIDATION PATH is numbered by its
/// one-based place in the list the request sent — the same numbering for either member and
/// either half of the pair, never `0` and never past the list's length.
#[tokio::test]
async fn a_refused_element_of_a_validation_path_member_is_numbered_from_one() {
    let engine = build_engine();
    let router = build_router(&engine);
    let scene = scene(&router, "positions").await;

    for row in path_rows() {
        let PathRow {
            case,
            member,
            len,
            position,
            half,
        } = &row;
        let reply = refuse_element(&router, &scene, *member, *len, *position, *half).await;
        assert_eq!(
            (reply.status, reply.code.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: the element must be refused with 400 ValidationException, got \
             {} {:?}",
            reply.status,
            reply.body
        );

        let stated = message_of(&reply);
        let expected = member.expected_path(*position, *half);
        let path = named_member(&stated);
        assert_eq!(
            path, expected,
            "case {case:?}: the refusal must name the element at its one-based place in a \
             list of {len} elements, got {path:?} in {stated:?}"
        );
        let numbered = position_in_path(&stated);
        assert!(
            (1..=*len).contains(&numbered),
            "case {case:?}: the named position must be a place in a list of {len} elements, \
             counted from 1, got {numbered} in {stated:?}"
        );
    }
}

/// One numbering for the whole service: for the SAME ordinal element of a list member, the
/// number a prose refusal of `BandwidthRateLimitIntervals` states is the number the
/// validation path of every member that carries one ([`PathMember::EVERY`]) carries — and
/// all of them are the element's place counted from 1, whether the path names a member
/// inside the element or the element itself.
#[tokio::test]
async fn the_prose_refusal_and_every_validation_path_number_one_element_alike() {
    let engine = build_engine();
    let router = build_router(&engine);
    let scene = scene(&router, "onenumbering").await;

    for ordinal in [1usize, 2, 3] {
        let case = format!("element {ordinal} of {ordinal}");

        // The prose side: the offending interval LAST of a list of `ordinal`.
        let refused_schedule =
            put_schedule(&router, &scene.gateway, &inverted_at(ordinal, ordinal)).await;
        assert_eq!(
            (refused_schedule.status, refused_schedule.code.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: the schedule must be refused with 400 ValidationException, got \
             {} {:?}",
            refused_schedule.status,
            refused_schedule.body
        );
        let schedule_message = message_of(&refused_schedule);
        let prose = named_positions(&schedule_message);

        // The validation-path side, for each member that carries one: the offending
        // element LAST of a list of `ordinal`, breaking the last rule that member can break
        // — the value half carrying a space, which no tag value may, and for a list of tag
        // keys the reserved namespace, which is the only rule such an element has.
        for member in PathMember::EVERY {
            let case = format!("{case} of {}", member.modelled());
            let half = *member
                .halves()
                .last()
                .expect("every path member is refused for at least one rule");
            let refused =
                refuse_element(&router, &scene, member, ordinal, ordinal, half).await;
            assert_eq!(
                (refused.status, refused.code.as_deref()),
                (400, Some("ValidationException")),
                "case {case:?}: the element must be refused with 400 ValidationException, \
                 got {} {:?}",
                refused.status,
                refused.body
            );
            let path_position = position_in_path(&message_of(&refused));

            assert_eq!(
                prose,
                vec![path_position],
                "case {case:?}: the prose refusal must number the element the way the \
                 validation path does ({path_position}), got {prose:?} in \
                 {schedule_message:?}"
            );
            assert_eq!(
                prose,
                vec![ordinal],
                "case {case:?}: the last element of a list of {ordinal} must be numbered \
                 {ordinal}, got {prose:?} in {schedule_message:?}"
            );
        }
    }
}

/// How this crate DECLARES a helper that builds the validation path of a list ELEMENT: the
/// list member the path is built for is its first parameter and the element's position is
/// the next one. Recognising the helpers by their signature, rather than naming them one at
/// a time, is what keeps the derivation reading every one of them — this crate has two, one
/// that names a member inside the element and one that names the element itself.
const LIST_MEMBER_PARAMETER: &str = "list_member: &str";

/// The parameter an element-naming path helper numbers the element with.
const POSITION_PARAMETER: &str = "position: usize";

/// What a prose refusal of this crate states when it names an element: the numbering the
/// paths above use, written into a sentence.
const PROSE_POSITION: &str = "at position";

/// Every `const <NAME>: &str = "<value>";` of this crate's source, so a list member named
/// by the constant it is spelled in resolves to the member the model declares.
///
/// Read off the whole file rather than line by line, because a declaration — like a call —
/// is wrapped wherever it grows past the line width.
fn string_constants() -> BTreeMap<String, String> {
    let mut constants = BTreeMap::new();
    for file in source_files() {
        let text = source_text(&file);
        for (at, _) in text.match_indices("const ") {
            let rest = &text[at + "const ".len()..];
            // The declaration ends at its semicolon; the name, the type and the value sit
            // inside it however the declaration happens to wrap.
            let Some((declaration, _)) = rest.split_once(';') else {
                continue;
            };
            let Some((name, typed)) = declaration.split_once(':') else {
                continue;
            };
            if !typed.trim_start().starts_with("&str") {
                continue;
            }
            let Some((_, quoted)) = typed.split_once('"') else {
                continue;
            };
            let Some((value, _)) = quoted.split_once('"') else {
                continue;
            };
            constants.insert(name.trim().to_string(), value.to_string());
        }
    }
    constants
}

/// The text of one file of this crate's source.
fn source_text(file: &str) -> String {
    let path = src_dir().join(file);
    fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "the source file {} must be readable, got {error}",
            path.display()
        )
    })
}

/// Whether what precedes `at` in `text` is a COMMENT rather than code: a doc comment names
/// the helper and the numbering, and only code refuses a request with either.
fn commented_out(text: &str, at: usize) -> bool {
    let line_start = text[..at].rfind('\n').map_or(0, |newline| newline + 1);
    text[line_start..at].trim_start().starts_with("//")
}

/// The function the code at `at` is written in: the last function `text` declares before
/// it.
fn enclosing_function(text: &str, at: usize) -> String {
    text[..at]
        .match_indices("fn ")
        .filter(|(declared, _)| !commented_out(text, *declared))
        .last()
        .map(|(declared, _)| {
            text[declared + "fn ".len()..]
                .chars()
                .take_while(|character| character.is_alphanumeric() || *character == '_')
                .collect()
        })
        .unwrap_or_default()
}

/// Every helper this crate declares for building the validation path of a list ELEMENT,
/// read off the source by SIGNATURE: a function whose first parameter is the list member
/// the path is built for ([`LIST_MEMBER_PARAMETER`]) and which numbers the element
/// ([`POSITION_PARAMETER`]).
///
/// Derived rather than listed, because naming one helper is exactly how a census stops
/// seeing the call sites of the next one: this crate already has a second helper, for a list
/// whose elements are values rather than structures, and a third would be read here without
/// being added.
///
/// The parameter list is read with its whitespace collapsed, so a signature that wraps over
/// several lines is read like one that fits on a line.
fn path_helpers() -> BTreeSet<String> {
    let mut helpers = BTreeSet::new();
    for file in source_files() {
        let text = source_text(&file);
        for (at, _) in text.match_indices("fn ") {
            if commented_out(&text, at) {
                continue;
            }
            let declaration = &text[at + "fn ".len()..];
            let name: String = declaration
                .chars()
                .take_while(|character| character.is_alphanumeric() || *character == '_')
                .collect();
            let Some((parameters, _)) = declaration[name.len()..].split_once(')') else {
                continue;
            };
            let parameters: Vec<&str> = parameters.split_whitespace().collect();
            let parameters = parameters.join(" ");
            let first = parameters
                .trim_start_matches('(')
                .split(',')
                .next()
                .unwrap_or_default()
                .trim()
                .to_string();
            if first.starts_with(LIST_MEMBER_PARAMETER)
                && parameters.contains(POSITION_PARAMETER)
            {
                helpers.insert(name);
            }
        }
    }
    helpers
}

/// Every list member a validation path is built FOR in `text`: the first argument of each
/// call of a helper of [`path_helpers`], resolved through the constant it is named by.
///
/// Scanned over the whole file rather than line by line, so a call whose argument list is
/// wrapped — as the ones in this crate already are — is read exactly like one that fits on
/// a line. A member named by something this crate does not declare as a string constant is
/// a derivation this test cannot make, and says so rather than passing quietly.
fn path_members(
    text: &str,
    helpers: &BTreeSet<String>,
    constants: &BTreeMap<String, String>,
) -> BTreeSet<String> {
    let mut members = BTreeSet::new();
    for helper in helpers {
        let call = format!("{helper}(");
        for (at, _) in text.match_indices(&call) {
            // The declaration of the helper itself builds no path, and neither does a
            // helper whose name merely ends with this one's.
            if text[..at].ends_with("fn ")
                || commented_out(text, at)
                || text[..at].ends_with(|character: char| {
                    character.is_alphanumeric() || character == '_'
                })
            {
                continue;
            }
            let Some((argument, _)) = text[at + call.len()..].split_once(',') else {
                continue;
            };
            let argument = argument.trim();
            let member = match argument.strip_prefix('"').and_then(|rest| rest.split_once('"')) {
                Some((literal, _)) => literal.to_string(),
                None => constants.get(argument).cloned().unwrap_or_else(|| {
                    panic!(
                        "case the derivation: the list member {argument:?} a validation path \
                         is built for must be a string constant this crate declares, so the \
                         census can name the member the model declares"
                    )
                }),
            };
            members.insert(member);
        }
    }
    members
}

/// Every refusal site of this crate's own source that NAMES an element position, derived
/// from the source rather than listed: one label per list member a validation path is built
/// for, through ANY of the element-path helpers the source declares, and one per function a
/// prose sentence stating a position is written in.
fn position_naming_sites() -> BTreeSet<String> {
    let constants = string_constants();
    let helpers = path_helpers();
    let mut sites = BTreeSet::new();
    for file in source_files() {
        let text = source_text(&file);
        for member in path_members(&text, &helpers, &constants) {
            sites.insert(format!("the validation path of {member}"));
        }
        for (at, _) in text.match_indices(PROSE_POSITION) {
            if commented_out(&text, at) {
                continue;
            }
            sites.insert(format!(
                "the prose refusal of {}",
                enclosing_function(&text, at)
            ));
        }
    }
    sites
}

/// The function of this crate that words the prose refusals the first table drives.
const PROSE_REFUSAL: &str = "bandwidth_rate_limit_schedule_violation";

/// What the tables above really span, one label per refusal site, in the spelling
/// [`position_naming_sites`] derives from the source: every validation-path member
/// [`a_refused_element_of_a_validation_path_member_is_numbered_from_one`] drives elements
/// of, and the prose refusal
/// [`a_refused_schedule_names_the_interval_by_its_one_based_position`] drives.
fn sites_under_test() -> BTreeSet<String> {
    let mut sites = BTreeSet::from([format!("the prose refusal of {PROSE_REFUSAL}")]);
    for row in path_rows() {
        sites.insert(format!(
            "the validation path of {}",
            row.member.modelled()
        ));
    }
    sites
}

/// RULE: a census that claims to span how this service numbers a list element is COMPLETE
/// exactly when its tables drive every place the crate's own source names an element
/// position — so the claim is held against that one derivation instead of being maintained
/// by hand, and a position-naming member this service gains, or one a table drops, fails
/// here rather than leaving the sentence above overstating what was pinned.
#[test]
fn the_tables_span_every_position_naming_refusal_the_source_carries() {
    let derived = position_naming_sites();
    let paths = derived
        .iter()
        .filter(|site| site.starts_with("the validation path of"))
        .count();
    assert!(
        paths >= 2,
        "case the derivation: this crate builds a validation path for an element of more \
         than one list member, got {derived:?}"
    );
    // The derivation reads the source through the element-path helpers it finds, so a
    // derivation that found fewer than this crate declares would agree with the tables by
    // reading less of the source rather than by spanning it.
    let helpers = path_helpers();
    assert!(
        helpers.len() >= 2,
        "case the derivation: this crate declares more than one helper for the validation \
         path of a list element, so every one of them must be read, got {helpers:?}"
    );
    assert!(
        derived
            .iter()
            .any(|site| site.starts_with("the prose refusal of")),
        "case the derivation: this crate also states an element position in prose, got \
         {derived:?}"
    );
    let under_test = sites_under_test();
    assert_eq!(
        derived, under_test,
        "case the census: every site of this crate's source that names an element position \
         must be driven by a table above and every table must drive one, derived \
         {derived:?} against {under_test:?}"
    );
}
