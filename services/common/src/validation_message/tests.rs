// SPDX-License-Identifier: CC0-1.0

//! The cases pinning what [`super`] states for a refusal: the envelope, the clause of each
//! constraint class, the orders an enumerated set is stated in and the grouped clause a
//! collection's elements earn.
//!
//! Moved out of the module body so the renderer and its cases each sit in a file of their
//! own; every case is the one it was, and `use super::…` reaches the same items.

use super::{
    api_parameter_path, array_too_short, aws_validation_refusal,
    aws_validation_refusal_over_collections_quoting_withholding_violations,
    aws_validation_refusal_over_elements,
    aws_validation_refusal_over_elements_stating_withholding, aws_validation_refusal_with,
    aws_validation_refusal_withholding, aws_validation_refusal_withholding_violations,
    aws_validation_refusal_restating_with, aws_validation_refusal_withholding_with,
    element_set_requirement, enum_membership_clause,
    enum_validity_clause,
    enum_value_bucket,
    enum_value_not_found,
    envelope_over, float_value_text, handed_enum_table_buckets, hashed_enum_order,
    in_declared_bound_rendering, in_float_value_rendering,
    in_hashed_enum_order, in_hashed_member_order, in_length_bounds_first_order,
    in_length_ceiling_first_order,
    in_member_path_order, reported_input_member,
    in_pattern_first_order, in_stated_enum_order,
    in_tabled_enum_order, in_tabled_enum_order_by_value, instance_type_mismatch,
    invalid_parameter_value, map_key_refusal,
    map_key_refusal_quoting, map_key_requirements_refusal, map_value_set_clause,
    member_named_clause,
    must_be_at_least, must_be_at_most,
    must_be_one_of,
    must_match_pattern, parameter_pattern_mismatch, parameter_pattern_refusal,
    parameter_value_mismatch, parameters_value_mismatch,
    pattern_constraint_report,
    pattern_mismatch, pattern_requirement_unstated, property_count_refusal,
    quoting_the_submitted_collection, quoting_the_whole_submitted_value, requirement,
    stated_enum_value_set, stated_length, string_too_long, string_too_short, tabled_enum_order,
    tabled_enum_order_by_value, tabled_order_by_key,
    StatedEnumValueSets,
};
use super::{blob_byte_count, stated_blob_byte_count};
use crate::submitted_collections::{map_entry_bucket, MAP_ENTRY_TABLE_MIN_BUCKETS};
use crate::validation::{rendered_blob, rendered_list, unanchored_grouping_alternation,
    SubmittedEcho};
use aws_smithy_schema::{Schema, ShapeId, ShapeType, TraitMap};
use aws_smithy_schema_server::constraints::{
    ElementConstraintsTrait, LengthTrait, PatternTrait,
};
use aws_smithy_schema_server::{envelope, Violation, ViolationKind};
use smithy_server_runtime::Refusal;
use std::sync::LazyLock;

/// One violation of `kind` at `path`, for the value a request sent.
fn violation(path: &str, kind: ViolationKind, value: &str) -> Violation {
    Violation {
        path: path.to_owned(),
        kind,
        value: Some(value.to_owned()),
        sensitive: false,
    }
}

/// RULE: the length a `@length` clause states is the size the check counted — a
/// string's characters, a collection's elements, a blob's bytes — read off the walk's
/// own rendering of the value or off the value re-read from the request; no other
/// constraint class states one, and neither does a value nothing at hand measures.
///
/// The rows span what that generalises over: the kind of shape the length was counted
/// on, which bound was broken, where the number is read from, and the values no length
/// can be stated for.
#[test]
fn a_length_clause_states_the_size_the_check_counted() {
    /// One row: the case it names, the constraint it broke, the value the walk holds,
    /// how a clause can state that value, and the length stated for it.
    type LengthRow = (
        &'static str,
        ViolationKind,
        Option<String>,
        SubmittedEcho,
        Option<usize>,
    );

    // (case, kind, the value the walk holds, the echo, the length stated)
    let rows: Vec<LengthRow> = vec![
        (
            "a string over its maximum, re-read from the request",
            ViolationKind::MaxLength(64),
            Some("n".repeat(65)),
            SubmittedEcho::Rendered("n".repeat(65)),
            Some(65),
        ),
        (
            "a string under its minimum",
            ViolationKind::MinLength(1),
            Some(String::new()),
            SubmittedEcho::Rendered(String::new()),
            Some(0),
        ),
        (
            "a string of multi-byte characters, counted in characters",
            ViolationKind::MaxLength(3),
            Some("\u{e9}\u{e9}\u{e9}\u{e9}".to_owned()),
            SubmittedEcho::Rendered("\u{e9}\u{e9}\u{e9}\u{e9}".to_owned()),
            Some(4),
        ),
        (
            "a sensitive string, whose summary the walk withheld",
            ViolationKind::MaxLength(128),
            None,
            SubmittedEcho::Rendered("t".repeat(129)),
            Some(129),
        ),
        (
            "a list over its element maximum",
            ViolationKind::MaxLength(10),
            Some("11 items".to_owned()),
            SubmittedEcho::Rendered(rendered_list(&["a", "b"])),
            Some(11),
        ),
        (
            "an empty list under its minimum",
            ViolationKind::MinLength(1),
            Some("0 items".to_owned()),
            SubmittedEcho::Rendered("[]".to_owned()),
            Some(0),
        ),
        (
            "a map over its entry maximum",
            ViolationKind::MaxLength(50),
            Some("51 entries".to_owned()),
            SubmittedEcho::Unrendered,
            Some(51),
        ),
        (
            "a blob rendering: its own byte count, not the width of the summary",
            ViolationKind::MinLength(1),
            None,
            SubmittedEcho::Rendered(rendered_blob(0)),
            Some(0),
        ),
        (
            "a large blob, whose summary the walk kept",
            ViolationKind::MaxLength(1024),
            Some("1048576 bytes".to_owned()),
            SubmittedEcho::Unrendered,
            Some(1_048_576),
        ),
        (
            "a value elided past the ceiling the collecting walk states",
            ViolationKind::MaxLength(64),
            Some("nnn... [20000 bytes]".to_owned()),
            SubmittedEcho::Unrendered,
            None,
        ),
        (
            "a collection reached with no size beside it",
            ViolationKind::MaxLength(10),
            None,
            SubmittedEcho::Rendered(rendered_list(&["a", "b"])),
            None,
        ),
        (
            "a member that was absent altogether",
            ViolationKind::MinLength(1),
            None,
            SubmittedEcho::Absent,
            None,
        ),
    ];

    for (case, kind, stored, echo, expected) in rows {
        let held = Violation {
            path: "member".to_owned(),
            kind,
            value: stored,
            sensitive: false,
        };
        let actual = stated_length(&held, &echo);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }

    // Every OTHER constraint class states no length, whatever value is at hand.
    for kind in [
        ViolationKind::MissingRequiredMember,
        ViolationKind::MaxValue("100".to_owned()),
        ViolationKind::MinValue("1".to_owned()),
        ViolationKind::Pattern("^[a-z]+$".to_owned()),
        ViolationKind::EnumValue(vec!["NUMERIC".to_owned()]),
        ViolationKind::UniqueItems,
    ] {
        let held = violation("member", kind.clone(), "abcdef");
        let actual = stated_length(&held, &SubmittedEcho::Rendered("abcdef".to_owned()));
        assert_eq!(
            actual, None,
            "case {kind:?}: only a length clause states a length, got {actual:?}"
        );
    }
}

/// RULE: the clauses come out with the members in the order the walk found them, and
/// within one member its `@pattern` requirement before that member's others.
///
/// The rows span what the order generalises over: a member whose pattern was reported
/// after another of its requirements and one where it came first, a member with no
/// pattern at all, several members interleaved, and the empty refusal.
#[test]
fn a_members_pattern_requirement_is_stated_before_its_others() {
    /// The `(path, is a pattern)` pairs one ordering produced, as a reader sees them.
    fn stated(violations: &[Violation]) -> Vec<(&str, bool)> {
        in_pattern_first_order(violations)
            .into_iter()
            .map(|violation| {
                (
                    violation.path.as_str(),
                    matches!(violation.kind, ViolationKind::Pattern(_)),
                )
            })
            .collect()
    }

    let pattern = |path: &str| {
        violation(
            path,
            ViolationKind::Pattern("^[a-z]+$".to_owned()),
            "NOPE",
        )
    };
    let length = |path: &str| violation(path, ViolationKind::MinLength(1), "");
    let range = |path: &str| violation(path, ViolationKind::MaxValue("1".to_owned()), "2.5");

    /// One row: the case, the violations the walk collected, and the order they come
    /// out in.
    type Row = (&'static str, Vec<Violation>, Vec<(&'static str, bool)>);

    let cases: [Row; 5] = [
        (
            "a member whose length was reported before its pattern",
            vec![length("name"), pattern("name")],
            vec![("name", true), ("name", false)],
        ),
        (
            "a member whose pattern was reported first already",
            vec![pattern("name"), length("name")],
            vec![("name", true), ("name", false)],
        ),
        (
            "a member with no pattern at all",
            vec![range("threshold")],
            vec![("threshold", false)],
        ),
        (
            "two members, each with two requirements",
            vec![
                length("first"),
                range("second"),
                pattern("second"),
                pattern("first"),
            ],
            vec![
                ("first", true),
                ("first", false),
                ("second", true),
                ("second", false),
            ],
        ),
        ("no violation at all", Vec::new(), Vec::new()),
    ];

    for (case, violations, expected) in cases {
        let actual = stated(&violations);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the order {expected:?}, got {actual:?}"
        );
    }
}

/// RULE: with the bounds-first order, one member's clauses come out floor, ceiling,
/// expression, then everything else, and the members themselves stay where the walk found
/// them.
///
/// The rows span what the order generalises over: which bound the value broke (a floor, a
/// ceiling, both), whether the walk reported the expression first already, a member with no
/// bound at all, several members interleaved, and the empty refusal.
#[test]
fn a_members_length_bounds_are_stated_before_its_pattern() {
    /// The `(path, the requirement class)` pairs one ordering produced, as a reader sees
    /// them.
    fn stated(violations: &[Violation]) -> Vec<(&str, &'static str)> {
        in_length_bounds_first_order(violations)
            .into_iter()
            .map(|violation| {
                (
                    violation.path.as_str(),
                    match violation.kind {
                        ViolationKind::MinLength(_) => "floor",
                        ViolationKind::MaxLength(_) => "ceiling",
                        ViolationKind::Pattern(_) => "pattern",
                        _ => "other",
                    },
                )
            })
            .collect()
    }

    let pattern = |path: &str| violation(path, ViolationKind::Pattern("^[a-z]+$".to_owned()), "NOPE");
    let floor = |path: &str| violation(path, ViolationKind::MinLength(1), "");
    let ceiling = |path: &str| violation(path, ViolationKind::MaxLength(8), "overlong value");
    let range = |path: &str| violation(path, ViolationKind::MaxValue("1".to_owned()), "2.5");

    /// One row: the case, the violations the walk collected, and the order they come out in.
    type Row = (
        &'static str,
        Vec<Violation>,
        Vec<(&'static str, &'static str)>,
    );

    let cases: [Row; 6] = [
        (
            "a value past its ceiling and outside its expression",
            vec![pattern("name"), ceiling("name")],
            vec![("name", "ceiling"), ("name", "pattern")],
        ),
        (
            "a value under its floor and outside its expression",
            vec![pattern("name"), floor("name")],
            vec![("name", "floor"), ("name", "pattern")],
        ),
        (
            "the bounds already reported ahead of the expression",
            vec![floor("name"), pattern("name")],
            vec![("name", "floor"), ("name", "pattern")],
        ),
        (
            "a member with no bound at all keeps its clauses where they were",
            vec![pattern("name"), range("name")],
            vec![("name", "pattern"), ("name", "other")],
        ),
        (
            "two members, the second with a ceiling and an expression",
            vec![
                pattern("first"),
                pattern("second"),
                ceiling("second"),
                range("first"),
            ],
            vec![
                ("first", "pattern"),
                ("first", "other"),
                ("second", "ceiling"),
                ("second", "pattern"),
            ],
        ),
        ("no violation at all", Vec::new(), Vec::new()),
    ];

    for (case, violations, expected) in cases {
        let actual = stated(&violations);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the order {expected:?}, got {actual:?}"
        );
    }
}

/// RULE: with the ceiling-first order, one member's clauses come out ceiling, expression,
/// then everything else — its `@length` floor included — and the members themselves stay
/// where the walk found them.
///
/// The rows span what the order generalises over: which bound the value broke (a ceiling, a
/// floor, both), whether the walk reported the expression first already, a member with no
/// bound at all, several members interleaved, and the empty refusal.
#[test]
fn a_members_length_ceiling_is_stated_before_its_pattern_and_its_floor_behind_it() {
    /// The `(path, the requirement class)` pairs one ordering produced, as a reader sees
    /// them.
    fn stated(violations: &[Violation]) -> Vec<(&str, &'static str)> {
        in_length_ceiling_first_order(violations)
            .into_iter()
            .map(|violation| {
                (
                    violation.path.as_str(),
                    match violation.kind {
                        ViolationKind::MinLength(_) => "floor",
                        ViolationKind::MaxLength(_) => "ceiling",
                        ViolationKind::Pattern(_) => "pattern",
                        _ => "other",
                    },
                )
            })
            .collect()
    }

    let pattern =
        |path: &str| violation(path, ViolationKind::Pattern("^[a-z]+$".to_owned()), "NOPE");
    let floor = |path: &str| violation(path, ViolationKind::MinLength(2), "q");
    let ceiling = |path: &str| violation(path, ViolationKind::MaxLength(8), "overlong value");
    let range = |path: &str| violation(path, ViolationKind::MaxValue("1".to_owned()), "2.5");

    /// One row: the case, the violations the walk collected, and the order they come out in.
    type Row = (
        &'static str,
        Vec<Violation>,
        Vec<(&'static str, &'static str)>,
    );

    let cases: [Row; 7] = [
        (
            "a value past its ceiling and outside its expression",
            vec![pattern("name"), ceiling("name")],
            vec![("name", "ceiling"), ("name", "pattern")],
        ),
        (
            "a value under its floor and outside its expression",
            vec![floor("name"), pattern("name")],
            vec![("name", "pattern"), ("name", "floor")],
        ),
        (
            "the ceiling already reported ahead of the expression",
            vec![ceiling("name"), pattern("name")],
            vec![("name", "ceiling"), ("name", "pattern")],
        ),
        (
            "a value outside both bounds and its expression",
            vec![floor("name"), pattern("name"), ceiling("name")],
            vec![("name", "ceiling"), ("name", "pattern"), ("name", "floor")],
        ),
        (
            "a member with no bound at all keeps its clauses where they were",
            vec![pattern("name"), range("name")],
            vec![("name", "pattern"), ("name", "other")],
        ),
        (
            "two members, the second with a ceiling and an expression",
            vec![
                pattern("first"),
                pattern("second"),
                ceiling("second"),
                range("first"),
            ],
            vec![
                ("first", "pattern"),
                ("first", "other"),
                ("second", "ceiling"),
                ("second", "pattern"),
            ],
        ),
        ("no violation at all", Vec::new(), Vec::new()),
    ];

    for (case, violations, expected) in cases {
        let actual = stated(&violations);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the order {expected:?}, got {actual:?}"
        );
    }
}

/// RULE: the clauses come out ordered by the member path each is stated at, with two
/// requirements of one member in the order the walk collected them.
///
/// The rows span what the order generalises over: two members the walk reported in the
/// wrong order and in the right one, a nested path against a top-level one, a member with
/// two requirements, and the empty refusal.
#[test]
fn the_clauses_come_out_ordered_by_member_path() {
    /// The `(path, is a pattern)` pairs one ordering produced, as a reader sees them.
    fn stated(violations: &[Violation]) -> Vec<(&str, bool)> {
        in_member_path_order(violations)
            .into_iter()
            .map(|violation| {
                (
                    violation.path.as_str(),
                    matches!(violation.kind, ViolationKind::Pattern(_)),
                )
            })
            .collect()
    }

    let pattern = |path: &str| violation(path, ViolationKind::Pattern("^[a-z]+$".to_owned()), "NOPE");
    let length = |path: &str| violation(path, ViolationKind::MinLength(1), "");

    /// One row: the case, the violations the walk collected, and the order they come out
    /// in.
    type Row = (&'static str, Vec<Violation>, Vec<(&'static str, bool)>);

    let cases: [Row; 5] = [
        (
            "two members the walk reported in the other order",
            vec![length("name"), pattern("accountId")],
            vec![("accountId", true), ("name", false)],
        ),
        (
            "the same two in the order the paths already sort",
            vec![pattern("accountId"), length("name")],
            vec![("accountId", true), ("name", false)],
        ),
        (
            "a nested member beside a top-level one",
            vec![length("resourceId"), pattern("filterCriteria.comparison")],
            vec![("filterCriteria.comparison", true), ("resourceId", false)],
        ),
        (
            "two requirements of one member, which keep the walk's order",
            vec![length("name"), pattern("name")],
            vec![("name", false), ("name", true)],
        ),
        ("no violation at all", Vec::new(), Vec::new()),
    ];

    for (case, violations, expected) in cases {
        let actual = stated(&violations);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the order {expected:?}, got {actual:?}"
        );
    }
}

/// RULE: the clauses of a front door that holds its findings per MEMBER OF THE INPUT come
/// out in that table's order, and every finding about one member travels with it — however
/// deep the offending value sat — keeping the order the walk collected those findings in.
///
/// The rows span what the order generalises over: two members the walk reported in either
/// order, a finding nested under a member, several elements of ONE list at fault, a member
/// with two requirements, and the empty refusal.
#[test]
fn the_clauses_come_out_in_the_order_of_a_table_keyed_on_the_input_member() {
    /// The paths one ordering produced, as a reader sees them.
    fn stated(violations: &[Violation]) -> Vec<&str> {
        in_hashed_member_order(violations)
            .into_iter()
            .map(|violation| violation.path.as_str())
            .collect()
    }

    let ceiling = |path: &str| violation(path, ViolationKind::MaxLength(256), "TOO LONG");
    let floor = |path: &str| violation(path, ViolationKind::MinLength(1), "");

    /// One row: the case, the violations the walk collected, and the order they come out in.
    type Row = (&'static str, Vec<Violation>, Vec<&'static str>);

    let cases: [Row; 5] = [
        (
            "four elements of one list at fault, which keep the order the request carried them",
            vec![
                ceiling("optionSettings.1.member.resourceName"),
                ceiling("optionSettings.2.member.resourceName"),
                ceiling("optionSettings.3.member.resourceName"),
                ceiling("optionSettings.4.member.resourceName"),
            ],
            vec![
                "optionSettings.1.member.resourceName",
                "optionSettings.2.member.resourceName",
                "optionSettings.3.member.resourceName",
                "optionSettings.4.member.resourceName",
            ],
        ),
        (
            "two elements of one list at fault beside a top-level member",
            vec![
                ceiling("tagsToAdd.1.member.key"),
                ceiling("tagsToAdd.2.member.key"),
                floor("resourceArn"),
            ],
            vec![
                "resourceArn",
                "tagsToAdd.1.member.key",
                "tagsToAdd.2.member.key",
            ],
        ),
        (
            "the same members reported the other way round, which the order does not read",
            vec![
                floor("resourceArn"),
                ceiling("tagsToAdd.1.member.key"),
                ceiling("tagsToAdd.2.member.key"),
            ],
            vec![
                "resourceArn",
                "tagsToAdd.1.member.key",
                "tagsToAdd.2.member.key",
            ],
        ),
        (
            "two requirements of one member, which keep the walk's order",
            vec![ceiling("name"), floor("name")],
            vec!["name", "name"],
        ),
        ("no violation at all", Vec::new(), Vec::new()),
    ];

    for (case, violations, expected) in cases {
        let actual = stated(&violations);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the order {expected:?}, got {actual:?}"
        );
    }
}

/// RULE: the member of the input a finding is about is the first segment of the path the
/// walk reported it at, whatever depth the value itself sat at.
#[test]
fn the_member_a_finding_is_about_is_the_paths_first_segment() {
    // (case, the path the walk reported, the member it is about)
    let rows: [(&str, &str, &str); 5] = [
        ("a top-level member", "resourceArn", "resourceArn"),
        (
            "a member of a nested structure",
            "filterCriteria.comparison",
            "filterCriteria",
        ),
        (
            "an element of a list",
            "versionLabels.1.member",
            "versionLabels",
        ),
        (
            "a member of a structure held in a list element",
            "optionSettings.12.member.resourceName",
            "optionSettings",
        ),
        ("a path with no segment at all", "", ""),
    ];

    for (case, path, expected) in rows {
        let actual = reported_input_member(path);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

/// RULE: a floating-point value is quoted back with a fractional part or an exponent,
/// in scientific notation outside the plain-decimal band.
///
/// The rows differ along what the rule generalises over: the magnitude (far below the
/// band, just below it, inside it, at and past its upper end), the sign, whether the
/// value is whole or fractional, how many digits it carries, and zero.
#[test]
fn a_floating_point_value_is_quoted_the_way_a_service_writes_one() {
    let rows: [(f64, &str); 14] = [
        (0.0, "0.0"),
        (1.0, "1.0"),
        (-5.0, "-5.0"),
        (0.5, "0.5"),
        (1.000001, "1.000001"),
        (-0.000001, "-1.0E-6"),
        (-1.5e-7, "-1.5E-7"),
        (0.001, "0.001"),
        (-0.0009, "-9.0E-4"),
        (9999999.0, "9999999.0"),
        (1e7, "1.0E7"),
        (12345678.0, "1.2345678E7"),
        (-1e30, "-1.0E30"),
        (2.5e-12, "2.5E-12"),
    ];
    for (value, expected) in rows {
        let rendered = float_value_text(value);
        assert_eq!(
            rendered, expected,
            "case {value}: expected {expected:?}, got {rendered:?}"
        );
    }
}

/// RULE: the value half of a clause about a COLLECTION is replaced by the collection
/// the caller submitted, and only there: a clause whose stored value is already the
/// caller's own bytes, and a collection the walk could not render, keep what they had.
///
/// The rows span both collection summaries the walk writes, both `@length` bounds, a
/// value that is not a summary at all, a violation of another class, and an echo the
/// walk could not produce.
#[test]
fn a_clause_about_a_collection_quotes_the_collection_that_was_submitted() {
    use crate::validation::SubmittedEcho;

    // (case, the violation's kind, its stored value, the echo, the value stated)
    let rows: [(&str, ViolationKind, &str, SubmittedEcho, &str); 6] = [
        (
            "a list over its maximum",
            ViolationKind::MaxLength(1),
            "2 items",
            SubmittedEcho::Rendered("[a, b]".to_string()),
            "[a, b]",
        ),
        (
            "an empty list under its minimum",
            ViolationKind::MinLength(1),
            "0 items",
            SubmittedEcho::Rendered("[]".to_string()),
            "[]",
        ),
        (
            "a map over its maximum",
            ViolationKind::MaxLength(1),
            "2 entries",
            SubmittedEcho::Rendered("{a=1, b=2}".to_string()),
            "{a=1, b=2}",
        ),
        (
            "a value that is the caller's own bytes",
            ViolationKind::MaxLength(1),
            "a-name",
            SubmittedEcho::Rendered("a-name".to_string()),
            "a-name",
        ),
        (
            "a violation of another class",
            ViolationKind::Pattern("[a-z]+".to_string()),
            "2 items",
            SubmittedEcho::Rendered("[a, b]".to_string()),
            "2 items",
        ),
        (
            "a collection the walk could not render",
            ViolationKind::MaxLength(1),
            "2 items",
            SubmittedEcho::Unrendered,
            "2 items",
        ),
    ];

    for (case, kind, stored, echo, expected) in rows {
        let stated = quoting_the_submitted_collection(violation("tags", kind, stored), echo);
        assert_eq!(
            stated.value.as_deref(),
            Some(expected),
            "case {case:?}: expected {expected:?}, got {:?}",
            stated.value
        );
    }
}

/// RULE: a clause whose value half the framework ELIDED states the whole value the
/// caller submitted, and only there: a clause the framework wrote from something else
/// keeps what it had.
///
/// The rows span the forms the framework's rendering takes — the value itself, a prefix
/// plus the marker naming its byte count — beside the ones that are not that rendering
/// at all: a collection's size summary, an echo the walk could not produce, and a stored
/// value that is a prefix of the submitted one WITHOUT the marker.
#[test]
fn a_clause_the_framework_elided_quotes_the_whole_submitted_value() {
    use crate::validation::SubmittedEcho;

    let long = "x".repeat(300);
    let elided = format!("{}... [{} bytes]", &long[..256], long.len());
    // (case, the violation's stored value, the echo, the value stated)
    let rows: [(&str, &str, SubmittedEcho, &str); 5] = [
        (
            "a value the framework elided",
            elided.as_str(),
            SubmittedEcho::Rendered(long.clone()),
            long.as_str(),
        ),
        (
            "a value short enough to be stored whole",
            "a-name",
            SubmittedEcho::Rendered("a-name".to_string()),
            "a-name",
        ),
        (
            "a collection's size summary, which is no elision of a value",
            "2 items",
            SubmittedEcho::Rendered("[a, b]".to_string()),
            "2 items",
        ),
        (
            "an echo the walk could not produce",
            elided.as_str(),
            SubmittedEcho::Unrendered,
            elided.as_str(),
        ),
        (
            "a prefix carrying no byte-count marker",
            "xxx",
            SubmittedEcho::Rendered(long.clone()),
            "xxx",
        ),
    ];

    for (case, stored, echo, expected) in rows {
        let stated = quoting_the_whole_submitted_value(
            violation("description", ViolationKind::MaxLength(8), stored),
            &echo,
        );
        assert_eq!(
            stated.value.as_deref(),
            Some(expected),
            "case {case:?}: expected a value of {} bytes, got {:?} bytes",
            expected.len(),
            stated.value.as_deref().map(str::len)
        );
    }
}

/// RULE: the rendering reaches a clause only for a member the CALLER says is floating
/// point, and only the value half of that clause changes.
#[test]
fn only_a_floating_point_members_clause_is_requoted() {
    let float = violation(
        "inferenceConfig.topP",
        ViolationKind::MinValue("0".to_owned()),
        "-0.000001",
    );
    let integral = violation("maxResults", ViolationKind::MinValue("1".to_owned()), "0");
    let is_float = |path: &str| path == "inferenceConfig.topP";
    let requoted = in_float_value_rendering(&float, is_float);
    assert_eq!(
        requoted.message(),
        "Value '-1.0E-6' at 'inferenceConfig.topP' failed to satisfy constraint: Member \
             must have value greater than or equal to 0",
        "expected the float member's value requoted, got {:?}",
        requoted.message()
    );
    let untouched = in_float_value_rendering(&integral, is_float);
    assert_eq!(
        untouched.message(),
        integral.message(),
        "expected an integral member's clause untouched, got {:?}",
        untouched.message()
    );
}

/// A model whose one operation bounds a `double` with a whole-numbered minimum, an
/// `integer` with whole-numbered ends, and a `double` nested in a list of structures — the
/// three cases the rendering has to tell apart, and the shapes of them a rule keyed to the
/// member's TYPE or to the bound's magnitude would get wrong.
const BOUNDED_MODEL: &str = r#"{
    "smithy": "2.0",
    "shapes": {
        "example#Price": {
            "type": "operation",
            "input": { "target": "example#PriceRequest" }
        },
        "example#PriceRequest": {
            "type": "structure",
            "members": {
                "amount": { "target": "example#Amount" },
                "maxResults": { "target": "example#MaxResults" },
                "share": { "target": "example#Share" },
                "name": { "target": "smithy.api#String" },
                "usage": { "target": "example#Lines" }
            }
        },
        "example#Lines": { "type": "list", "member": { "target": "example#Line" } },
        "example#Line": {
            "type": "structure",
            "members": { "amount": { "target": "example#Amount" } }
        },
        "example#Amount": {
            "type": "double",
            "traits": { "smithy.api#range": { "min": 0.0 } }
        },
        "example#Share": {
            "type": "double",
            "traits": { "smithy.api#range": { "min": 0.01, "max": 100.0 } }
        },
        "example#MaxResults": {
            "type": "integer",
            "traits": { "smithy.api#range": { "min": 1, "max": 25 } }
        },
        "example#Store": {
            "type": "operation",
            "input": { "target": "example#StoreRequest" }
        },
        "example#StoreRequest": {
            "type": "structure",
            "members": { "amount": { "target": "smithy.api#Double" } }
        }
    }
}"#;

/// RULE: a `@range` bound is stated as the MODEL declares it — the decimal written at the
/// member, at whatever depth the member sits — and every other violation is untouched.
///
/// The rows span what the rule generalises over: which end of the range was missed, a
/// fractional and a whole-numbered declaration, an integral member, a member nested under a
/// list of structures, a member the model places no range at, a path the model does not
/// place at all, and a bound that is not the member's.
#[test]
fn a_range_bound_is_stated_as_the_model_declares_it() {
    let modelled = crate::member_path::ModelledPaths::from_model(BOUNDED_MODEL);
    // (case, the path the walk reports, the violation's kind, the bound a clause states)
    let rows: [(&str, &str, ViolationKind, &str); 8] = [
        (
            "a double's whole-numbered minimum",
            "amount",
            ViolationKind::MinValue("0".to_owned()),
            "0.0",
        ),
        (
            "the same member under a list of structures",
            "usage.1.member.amount",
            ViolationKind::MinValue("0".to_owned()),
            "0.0",
        ),
        (
            "a double's fractional minimum, already spelled as declared",
            "share",
            ViolationKind::MinValue("0.01".to_owned()),
            "0.01",
        ),
        (
            "a double's whole-numbered maximum",
            "share",
            ViolationKind::MaxValue("100".to_owned()),
            "100.0",
        ),
        (
            "an integral member's minimum",
            "maxResults",
            ViolationKind::MinValue("1".to_owned()),
            "1",
        ),
        (
            "an integral member's maximum",
            "maxResults",
            ViolationKind::MaxValue("25".to_owned()),
            "25",
        ),
        (
            "a bound that is not the member's",
            "amount",
            ViolationKind::MinValue("7".to_owned()),
            "7",
        ),
        (
            "a path the model places no bounded member at",
            "name",
            ViolationKind::MinValue("3".to_owned()),
            "3",
        ),
    ];
    for (case, path, kind, expected) in rows {
        let stated =
            in_declared_bound_rendering(&violation(path, kind, "-1"), &modelled, Some("Price"));
        let actual = match stated.kind {
            ViolationKind::MinValue(bound) | ViolationKind::MaxValue(bound) => bound,
            other => panic!("case {case:?}: expected a range violation, got {other:?}"),
        };
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the clause to state {expected:?}, got {actual:?}"
        );
    }
}

/// RULE: a path two operations name at members the model bounds differently is read under
/// the operation that was refused; with no operation at hand the whole model is read, which
/// decides a path one shape places.
#[test]
fn a_bound_is_read_under_the_operation_that_was_refused() {
    let modelled = crate::member_path::ModelledPaths::from_model(BOUNDED_MODEL);
    // (case, the operation the refusal names, the path, the kind, the bound a clause states)
    let rows: [(&str, Option<&str>, &str, ViolationKind, &str); 3] = [
        (
            "the operation whose member is bounded",
            Some("Price"),
            "amount",
            ViolationKind::MinValue("0".to_owned()),
            "0.0",
        ),
        (
            "the operation whose member of that name is unbounded",
            Some("Store"),
            "amount",
            ViolationKind::MinValue("0".to_owned()),
            "0",
        ),
        (
            "no operation at hand, at a path one shape places",
            None,
            "share",
            ViolationKind::MaxValue("100".to_owned()),
            "100.0",
        ),
    ];
    for (case, operation, path, kind, expected) in rows {
        let stated = violation(path, kind, "-1");
        let actual = match in_declared_bound_rendering(&stated, &modelled, operation).kind {
            ViolationKind::MinValue(bound) | ViolationKind::MaxValue(bound) => bound,
            other => panic!("case {case:?}: expected a range violation, got {other:?}"),
        };
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the clause to state {expected:?}, got {actual:?}"
        );
    }
}

/// RULE: a violation of another class carries no bound, so nothing about it moves.
#[test]
fn a_violation_carrying_no_bound_is_untouched_by_the_bound_rendering() {
    let modelled = crate::member_path::ModelledPaths::from_model(BOUNDED_MODEL);
    for kind in [
        ViolationKind::MissingRequiredMember,
        ViolationKind::MinLength(1),
        ViolationKind::Pattern("^[a-z]+$".to_owned()),
    ] {
        let stated = violation("amount", kind, "-1");
        let actual = in_declared_bound_rendering(&stated, &modelled, Some("Price"));
        assert_eq!(
            actual.message(),
            stated.message(),
            "case {:?}: expected the clause unchanged, got {:?}",
            stated.kind,
            actual.message()
        );
    }
}

/// RULE: a refusal about a map's KEY is the framework's envelope over a clause that
/// names the map MEMBER, states no value (a map has no scalar rendering) and lists
/// what a key has to satisfy, in the framework's own requirement sentences.
///
/// The rows differ along the member path and along the bounds and pattern the key
/// shape declares, so nothing of one caller's shape is baked into the rendering.
#[test]
fn a_map_key_refusal_states_what_a_key_must_satisfy() {
    // (case, member path, minimum, maximum, pattern, the message stated)
    let rows: [(&str, &str, i64, i64, &str, &str); 2] = [
        (
            "a top-level map member",
            "parameters",
            1,
            192,
            "^[.$a-zA-Z0-9_-]+$",
            "1 validation error detected: Value at 'parameters' failed to satisfy \
                 constraint: Map keys must satisfy constraint: [Member must have length less \
                 than or equal to 192, Member must have length greater than or equal to 1, \
                 Member must satisfy regular expression pattern: ^[.$a-zA-Z0-9_-]+$]",
        ),
        (
            "a map nested under a list element",
            "entries.2.member.tags",
            0,
            128,
            "[a-z]+",
            "1 validation error detected: Value at 'entries.2.member.tags' failed to \
                 satisfy constraint: Map keys must satisfy constraint: [Member must have \
                 length less than or equal to 128, Member must have length greater than or \
                 equal to 0, Member must satisfy regular expression pattern: [a-z]+]",
        ),
    ];

    for (case, member_path, min, max, pattern, expected) in rows {
        let stated = map_key_refusal(member_path, min, max, pattern);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

/// RULE: the same refusal QUOTES the map the key was held in for the service whose
/// recordings show that half, and lists the `@pattern` only where the key shape
/// declares one — everything else (the envelope, the member path, the requirement
/// sentences) is the same rendering.
///
/// The rows differ along whether the map is quoted, how many entries it holds and
/// whether the key shape carries a pattern, so neither half is baked into the other.
#[test]
fn a_quoted_map_key_refusal_states_the_map_it_refused() {
    /// One row: the member path, the map as quoted (`None` for the valueless clause),
    /// the key shape's `@length` bounds and its `@pattern`, and the message stated.
    struct Row {
        case: &'static str,
        member_path: &'static str,
        value: Option<&'static str>,
        min: i64,
        max: i64,
        pattern: Option<&'static str>,
        expected: &'static str,
    }

    let rows = [
        Row {
            case: "a key shape with a pattern, quoting the map",
            member_path: "roles",
            value: Some("{nonsense=arn:aws:iam::000000000000:role/R}"),
            min: 1,
            max: 128,
            pattern: Some("(un)?authenticated"),
            expected: "1 validation error detected: Value \
                           '{nonsense=arn:aws:iam::000000000000:role/R}' at 'roles' failed to \
                           satisfy constraint: Map keys must satisfy constraint: [Member must \
                           have length less than or equal to 128, Member must have length \
                           greater than or equal to 1, Member must satisfy regular expression \
                           pattern: (un)?authenticated]",
        },
        Row {
            case: "a key shape with no pattern, quoting a two-entry map",
            member_path: "principalTags",
            value: Some("{a=sub, b=aud}"),
            min: 1,
            max: 128,
            pattern: None,
            expected: "1 validation error detected: Value '{a=sub, b=aud}' at \
                           'principalTags' failed to satisfy constraint: Map keys must satisfy \
                           constraint: [Member must have length less than or equal to 128, \
                           Member must have length greater than or equal to 1]",
        },
        Row {
            case: "no map quoted at all",
            member_path: "principalTags",
            value: None,
            min: 1,
            max: 128,
            pattern: None,
            expected: "1 validation error detected: Value at 'principalTags' failed to \
                           satisfy constraint: Map keys must satisfy constraint: [Member must \
                           have length less than or equal to 128, Member must have length \
                           greater than or equal to 1]",
        },
    ];

    for row in rows {
        let stated = map_key_refusal_quoting(
            row.member_path,
            row.value,
            row.min,
            row.max,
            row.pattern,
        );
        assert_eq!(
            stated, row.expected,
            "case {:?}: expected {:?}, got {stated:?}",
            row.case, row.expected
        );
    }
}

/// RULE: the requirements a key clause lists are the CALLER's where the key shape's
/// constraint is one the bounds-and-pattern parameters cannot express — an enumerated
/// value set — and everything else about the message is the same body
/// [`map_key_refusal_quoting`] runs.
///
/// The rows differ along the constraint class the key shape declares, how many
/// requirements it states and whether the map is quoted.
#[test]
fn a_map_key_refusal_states_the_requirements_it_was_given() {
    /// One row: the member path, the map as quoted (`None` for the valueless clause),
    /// the requirements the key shape declares, and the message stated.
    struct Row {
        case: &'static str,
        member_path: &'static str,
        value: Option<&'static str>,
        requirements: Vec<String>,
        expected: &'static str,
    }

    let enum_set = requirement(ViolationKind::EnumValue(vec![
        "INDEX_SLOW_LOGS".to_owned(),
        "AUDIT_LOGS".to_owned(),
    ]));
    let length = requirement(ViolationKind::MaxLength(128));
    let rows = [
        Row {
            case: "an enumerated key set, quoting the map",
            member_path: "logPublishingOptions",
            value: Some("{ACCESS_LOGS=Option(enabled=true)}"),
            requirements: vec![enum_set.clone()],
            expected: "1 validation error detected: Value \
                           '{ACCESS_LOGS=Option(enabled=true)}' at 'logPublishingOptions' \
                           failed to satisfy constraint: Map keys must satisfy constraint: \
                           [Member must satisfy enum value set: [INDEX_SLOW_LOGS, AUDIT_LOGS]]",
        },
        Row {
            case: "the same set with no map quoted",
            member_path: "logPublishingOptions",
            value: None,
            requirements: vec![enum_set.clone()],
            expected: "1 validation error detected: Value at 'logPublishingOptions' failed \
                           to satisfy constraint: Map keys must satisfy constraint: [Member \
                           must satisfy enum value set: [INDEX_SLOW_LOGS, AUDIT_LOGS]]",
        },
        Row {
            case: "two requirements, in the order they were given",
            member_path: "tags",
            value: Some("{k=v}"),
            requirements: vec![length.clone(), enum_set.clone()],
            expected: "1 validation error detected: Value '{k=v}' at 'tags' failed to \
                           satisfy constraint: Map keys must satisfy constraint: [Member must \
                           have length less than or equal to 128, Member must satisfy enum \
                           value set: [INDEX_SLOW_LOGS, AUDIT_LOGS]]",
        },
    ];

    for row in rows {
        let stated =
            map_key_requirements_refusal(row.member_path, row.value, &row.requirements);
        assert_eq!(
            stated, row.expected,
            "case {:?}: expected {:?}, got {stated:?}",
            row.case, row.expected
        );
    }
}

#[test]
fn a_constraint_refusal_is_stated_as_aws_states_it() {
    let refusal = Refusal::Invalid(vec![violation(
        "identifiers.1.member.featureGroupName",
        ViolationKind::Pattern(r"^([a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63})$".to_owned()),
        "not a valid name!!",
    )]);
    let stated = aws_validation_refusal(&refusal).expect("a constraint refusal is stated");
    assert_eq!(
        stated.code, "ValidationException",
        "expected the JSON protocols' own refusal code, got {:?}",
        stated.code
    );
    assert_eq!(
        stated.message,
        "1 validation error detected: Value 'not a valid name!!' at \
             'identifiers.1.member.featureGroupName' failed to satisfy constraint: Member must \
             satisfy regular expression pattern: ([a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63})",
        "expected the AWS envelope with the pattern quoted unanchored, got {:?}",
        stated.message
    );
}

/// RULE: a COLLECTION member that broke its `@length` is stated with NO value —
/// `Value at '<path>' failed to satisfy constraint: <requirement>` — while a SCALAR
/// member keeps the value it submitted.
#[test]
fn a_collection_length_clause_states_no_value_and_a_scalar_one_does() {
    // (case, path, the broken bound, the echo the validating walk rendered, the clause
    // the refusal must state). The echoes are the framework's own: `<n> items` for a
    // list, `<n> entries` for a map, and the caller's own bytes for a string.
    let rows: [(&str, &str, ViolationKind, &str, &str); 8] = [
        (
            "a list one element over its maximum",
            "queries",
            ViolationKind::MaxLength(1),
            "2 items",
            "Value at 'queries' failed to satisfy constraint: Member must have length less \
                 than or equal to 1",
        ),
        (
            "a list far over a much larger maximum",
            "sources",
            ViolationKind::MaxLength(1000),
            "4096 items",
            "Value at 'sources' failed to satisfy constraint: Member must have length less \
                 than or equal to 1000",
        ),
        (
            "an empty list under its minimum",
            "sources",
            ViolationKind::MinLength(1),
            "0 items",
            "Value at 'sources' failed to satisfy constraint: Member must have length \
                 greater than or equal to 1",
        ),
        (
            "a nested list, reported under its element path",
            "entries.1.member.values",
            ViolationKind::MaxLength(5),
            "6 items",
            "Value at 'entries.1.member.values' failed to satisfy constraint: Member must \
                 have length less than or equal to 5",
        ),
        (
            "a map over its maximum",
            "tags",
            ViolationKind::MaxLength(200),
            "201 entries",
            "Value at 'tags' failed to satisfy constraint: Member must have length less than \
                 or equal to 200",
        ),
        (
            "an empty map under its minimum",
            "tags",
            ViolationKind::MinLength(1),
            "0 entries",
            "Value at 'tags' failed to satisfy constraint: Member must have length greater \
                 than or equal to 1",
        ),
        (
            "a string over its maximum keeps the value it submitted",
            "name",
            ViolationKind::MaxLength(3),
            "abcd",
            "Value 'abcd' at 'name' failed to satisfy constraint: Member must have length \
                 less than or equal to 3",
        ),
        (
            "an empty string under its minimum keeps the value it submitted",
            "nextToken",
            ViolationKind::MinLength(1),
            "",
            "Value '' at 'nextToken' failed to satisfy constraint: Member must have length \
                 greater than or equal to 1",
        ),
    ];

    for (case, path, kind, stored, clause) in rows {
        let refusal = Refusal::Invalid(vec![violation(path, kind, stored)]);
        for (entry_point, stated) in [
            ("the default rendering", aws_validation_refusal(&refusal)),
            (
                "the grouping rendering",
                aws_validation_refusal_with(&refusal, unanchored_grouping_alternation),
            ),
        ] {
            let stated = stated.expect("a constraint refusal is stated");
            assert_eq!(
                stated.code, "ValidationException",
                "case {case:?} under {entry_point}: expected the JSON protocols' refusal \
                     code, got {:?}",
                stated.code
            );
            let expected = format!("1 validation error detected: {clause}");
            assert_eq!(
                stated.message, expected,
                "case {case:?} under {entry_point}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }
}

/// RULE, over a refusal carrying SEVERAL clauses: each clause is stated by its own
/// shape's rule — the collection's without a value, the scalars' with one — inside the
/// framework's counting envelope.
#[test]
fn an_envelope_states_each_clause_by_its_own_shapes_rule() {
    let refusal = Refusal::Invalid(vec![
        violation("queries", ViolationKind::MaxLength(1), "2 items"),
        violation("tags", ViolationKind::MinLength(1), "0 entries"),
        violation("maxResults", ViolationKind::MinValue("1".to_owned()), "0"),
    ]);
    let stated = aws_validation_refusal(&refusal).expect("a constraint refusal is stated");
    let expected = "3 validation errors detected: Value at 'queries' failed to satisfy \
                        constraint: Member must have length less than or equal to 1; Value at \
                        'tags' failed to satisfy constraint: Member must have length greater \
                        than or equal to 1; Value '0' at 'maxResults' failed to satisfy \
                        constraint: Member must have value greater than or equal to 1";
    assert_eq!(
        stated.message, expected,
        "expected {expected:?}, got {:?}",
        stated.message
    );
}

/// RULE: only a `@length` violation of a collection loses its value — a collection's
/// OTHER constraint classes, and a member whose value the walk could not render,
/// keep the framework's clause.
#[test]
fn nothing_but_a_collection_length_clause_loses_its_value() {
    // (case, the violation, the clause the refusal must state)
    let rows: [(&str, Violation, &str); 3] = [
        (
            "a list with a repeated element",
            violation("values", ViolationKind::UniqueItems, "duplicate"),
            "Value 'duplicate' at 'values' failed to satisfy constraint: Member must have \
                 unique values",
        ),
        (
            "an absent required member",
            Violation {
                path: "queries".to_owned(),
                kind: ViolationKind::MissingRequiredMember,
                value: None,
                sensitive: false,
            },
            "Value null at 'queries' failed to satisfy constraint: Member must not be null",
        ),
        (
            "an absent member carrying a length bound",
            Violation {
                path: "sources".to_owned(),
                kind: ViolationKind::MinLength(1),
                value: None,
                sensitive: false,
            },
            "Value null at 'sources' failed to satisfy constraint: Member must have length \
                 greater than or equal to 1",
        ),
    ];

    for (case, violation, clause) in rows {
        let stated = aws_validation_refusal(&Refusal::Invalid(vec![violation]))
            .expect("a constraint refusal is stated");
        let expected = format!("1 validation error detected: {clause}");
        assert_eq!(
            stated.message, expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            stated.message
        );
    }
}

/// RULE: a member the caller WITHHOLDS the value of is stated with no value half at
/// all, whichever half the framework wrote and whatever the constraint was — and the
/// members it does not withhold keep theirs, in the same envelope.
#[test]
fn a_withheld_members_clause_states_no_value() {
    // (case, the violation, the clause the refusal must state for the withheld member)
    let rows: [(&str, Violation, &str); 4] = [
        (
            "a withheld member that was absent",
            Violation {
                path: "secret".to_owned(),
                kind: ViolationKind::MissingRequiredMember,
                value: None,
                sensitive: false,
            },
            "Value at 'secret' failed to satisfy constraint: Member must not be null",
        ),
        (
            "a withheld member shorter than its minimum",
            violation("secret", ViolationKind::MinLength(4), "ab"),
            "Value at 'secret' failed to satisfy constraint: Member must have length \
                 greater than or equal to 4",
        ),
        (
            "a withheld member longer than its maximum",
            violation("secret", ViolationKind::MaxLength(8), "abcdefghij"),
            "Value at 'secret' failed to satisfy constraint: Member must have length less \
                 than or equal to 8",
        ),
        (
            "a withheld member outside its pattern",
            violation(
                "secret",
                ViolationKind::Pattern("^[a-z]+$".to_owned()),
                "A B",
            ),
            "Value at 'secret' failed to satisfy constraint: Member must satisfy regular \
                 expression pattern: [a-z]+",
        ),
    ];

    for (case, offending, clause) in rows {
        let refusal = Refusal::Invalid(vec![offending]);
        let stated = aws_validation_refusal_withholding(&refusal, |path| path == "secret")
            .expect("a constraint refusal is stated");
        let expected = format!("1 validation error detected: {clause}");
        assert_eq!(
            stated.message, expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            stated.message
        );
        // The same refusal, with nothing withheld, keeps the framework's value half:
        // the suppression is the caller's decision and nothing else about the clause.
        let kept = aws_validation_refusal(&refusal).expect("a constraint refusal is stated");
        assert_ne!(
            kept.message, expected,
            "case {case:?}: withholding nothing must keep the value half, got {:?}",
            kept.message
        );
    }

    // One envelope over both kinds of member: only the withheld one loses its value.
    let refusal = Refusal::Invalid(vec![
        violation("secret", ViolationKind::MinLength(4), "ab"),
        violation("name", ViolationKind::MinLength(2), "a"),
    ]);
    let stated = aws_validation_refusal_withholding(&refusal, |path| path == "secret")
        .expect("a constraint refusal is stated");
    let expected = "2 validation errors detected: Value at 'secret' failed to satisfy \
                        constraint: Member must have length greater than or equal to 4; Value \
                        'a' at 'name' failed to satisfy constraint: Member must have length \
                        greater than or equal to 2";
    assert_eq!(
        stated.message, expected,
        "expected {expected:?}, got {:?}",
        stated.message
    );
}

/// RULE: the value half is dropped for a whole CONSTRAINT CLASS when the caller decides
/// withholding from the violation — here the `@pattern` class — and every other class of
/// the same refusal, and the same member, keeps the framework's value half.
#[test]
fn a_withheld_class_states_no_value_for_that_class_alone() {
    // The decision a service whose recordings state a pattern requirement over the
    // expression alone passes: the CLASS, not the member.
    let withholds = |violation: &Violation| matches!(violation.kind, ViolationKind::Pattern(_));
    // (case, the violations, the message stated)
    let rows: [(&str, Vec<Violation>, &str); 3] = [
        (
            "one member outside its pattern",
            vec![violation(
                "name",
                ViolationKind::Pattern("^[a-z]+$".to_owned()),
                "A B",
            )],
            "1 validation error detected: Value at 'name' failed to satisfy constraint: \
                 Member must satisfy regular expression pattern: [a-z]+",
        ),
        (
            "another class keeps its value half",
            vec![violation("name", ViolationKind::MinLength(4), "ab")],
            "1 validation error detected: Value 'ab' at 'name' failed to satisfy \
                 constraint: Member must have length greater than or equal to 4",
        ),
        (
            "one member breaking both classes",
            vec![
                violation("name", ViolationKind::MinLength(4), "A B"),
                violation("name", ViolationKind::Pattern("^[a-z]+$".to_owned()), "A B"),
            ],
            "2 validation errors detected: Value 'A B' at 'name' failed to satisfy \
                 constraint: Member must have length greater than or equal to 4; Value at \
                 'name' failed to satisfy constraint: Member must satisfy regular expression \
                 pattern: [a-z]+",
        ),
    ];

    for (case, violations, expected) in rows {
        let refusal = Refusal::Invalid(violations);
        let stated = aws_validation_refusal_withholding_violations(&refusal, withholds)
            .expect("a constraint refusal is stated");
        assert_eq!(
            stated.code, "ValidationException",
            "case {case:?}: unexpected code, got {:?}",
            stated.code
        );
        assert_eq!(
            stated.message, expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            stated.message
        );
    }

    for (case, refusal) in [
        ("an unauthenticated caller", Refusal::Unauthenticated),
        ("no violation at all", Refusal::Invalid(Vec::new())),
    ] {
        assert!(
            aws_validation_refusal_withholding_violations(&refusal, withholds).is_none(),
            "case {case:?}: expected the framework's own wording"
        );
    }
}

/// RULE: the entry point that takes BOTH choices applies both — the caller's
/// `@pattern` rendering and its withholding — over the one envelope every other entry
/// point here renders.
///
/// The rows differ in which of the two choices each clause exercises: a withheld
/// member outside its pattern loses its value half AND keeps the expression as the
/// caller quotes it, while a member neither choice touches keeps both halves.
#[test]
fn both_choices_apply_over_the_one_envelope() {
    // The rendering a service whose recordings quote the model's expression verbatim
    // passes, anchors included.
    let as_written = |pattern: &str| pattern.to_owned();
    // (case, the violations, the message stated)
    let rows: [(&str, Vec<Violation>, &str); 3] = [
        (
            "a withheld member outside its pattern",
            vec![violation(
                "secret",
                ViolationKind::Pattern("^[a-z]+$".to_owned()),
                "A B",
            )],
            "1 validation error detected: Value at 'secret' failed to satisfy constraint: \
                 Member must satisfy regular expression pattern: ^[a-z]+$",
        ),
        (
            "a member neither choice touches",
            vec![violation(
                "name",
                ViolationKind::Pattern("^[a-z]+$".to_owned()),
                "A B",
            )],
            "1 validation error detected: Value 'A B' at 'name' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: ^[a-z]+$",
        ),
        (
            "both in one envelope",
            vec![
                violation("secret", ViolationKind::MinLength(4), "ab"),
                violation(
                    "name",
                    ViolationKind::Pattern("^[a-z]+$".to_owned()),
                    "A B",
                ),
            ],
            "2 validation errors detected: Value at 'secret' failed to satisfy constraint: \
                 Member must have length greater than or equal to 4; Value 'A B' at 'name' \
                 failed to satisfy constraint: Member must satisfy regular expression pattern: \
                 ^[a-z]+$",
        ),
    ];

    for (case, violations, expected) in rows {
        let stated = aws_validation_refusal_withholding_with(
            &Refusal::Invalid(violations),
            as_written,
            |path| path == "secret",
        )
        .expect("a constraint refusal is stated");
        assert_eq!(
            stated.code, "ValidationException",
            "case {case:?}: expected the JSON protocols' own refusal code, got {:?}",
            stated.code
        );
        assert_eq!(
            stated.message, expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            stated.message
        );
    }
}

#[test]
fn a_pattern_requirement_is_quoted_by_the_one_renderer_this_crate_owns() {
    // Each row is (case, the model's pattern, the expression the clause must state) —
    // exactly what `crate::validation::unanchored` renders, which is the single
    // implementation of that rule and is table-tested in its own module. These rows
    // only pin that this restatement goes THROUGH it: an outer pair is dropped, and
    // anything else (a lone anchor, an alternation's own interior anchors) stays
    // verbatim.
    let rows: [(&str, &str, &str); 5] = [
        (
            "a wrapping pair",
            r"^[a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63}$",
            r"[a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63}",
        ),
        ("a leading anchor only", r"^arn:aws.*", r"^arn:aws.*"),
        ("a trailing anchor only", r"[0-9]{12}$", r"[0-9]{12}$"),
        (
            "an alternation whose branches carry the anchors",
            r"(^a$)|(^b$)",
            r"(^a$)|(^b$)",
        ),
        // The row this one previously stated as unchanged: without the parentheses the
        // branches SHARE the outer pair, which the rule drops positionally.
        (
            "an alternation sharing the outer pair",
            r"^a$|^b$",
            r"a$|^b",
        ),
    ];
    for (case, pattern, expected) in rows {
        let refusal = Refusal::Invalid(vec![violation(
            "name",
            ViolationKind::Pattern(pattern.to_owned()),
            "x",
        )]);
        let stated = aws_validation_refusal(&refusal).expect("a constraint refusal is stated");
        let reported = stated
            .message
            .rsplit("regular expression pattern: ")
            .next()
            .unwrap_or_default();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected {pattern:?} to be stated as {expected:?}, got \
                 {reported:?}"
        );
    }
}

#[test]
fn a_requirement_that_is_not_a_pattern_keeps_the_frameworks_wording() {
    let refusal = Refusal::Invalid(vec![violation(
        "maxResults",
        ViolationKind::MaxValue("100".to_owned()),
        "1000",
    )]);
    let stated = aws_validation_refusal(&refusal).expect("a constraint refusal is stated");
    assert!(
        stated.message.contains("at 'maxResults'")
            && stated
                .message
                .contains("Member must have value less than or equal to 100")
            && !stated.message.contains("regular expression pattern"),
        "expected the framework's own numeric-bound requirement, got {:?}",
        stated.message
    );
}

/// RULE: the chosen rendering is the ONLY thing that differs between the two entry
/// points — same code, same envelope, same clause around a differently quoted
/// expression — and a caller that passes the grouping rendering gets it.
#[test]
fn the_chosen_pattern_rendering_is_the_only_difference_between_the_two_entry_points() {
    // (case, the model's pattern, what the default states, what the grouping rendering
    // states). The expressions are `crate::validation`'s own table rows: a wrapping
    // pair, and a pair the branches of a top-level alternation share.
    let rows: [(&str, &str, &str, &str); 3] = [
        (
            "a wrapping pair, where the two renderings agree",
            r"^[0-9]{12}$",
            r"[0-9]{12}",
            r"[0-9]{12}",
        ),
        (
            "a top-level alternation of two groups",
            r"^(arn:[^:]+:x)|([a-f0-9]{8})$",
            r"(arn:[^:]+:x)|([a-f0-9]{8})",
            r"((arn:[^:]+:x)|([a-f0-9]{8}))",
        ),
        (
            "a bare top-level alternation",
            r"^a|b$",
            r"a|b",
            r"(a|b)",
        ),
    ];
    for (case, pattern, plain, grouped) in rows {
        let refusal = Refusal::Invalid(vec![violation(
            "name",
            ViolationKind::Pattern(pattern.to_owned()),
            "x",
        )]);
        for (rendering, expected, stated) in [
            ("the default", plain, aws_validation_refusal(&refusal)),
            (
                "the grouping rendering",
                grouped,
                aws_validation_refusal_with(&refusal, unanchored_grouping_alternation),
            ),
        ] {
            let stated = stated.expect("a constraint refusal is stated");
            assert_eq!(
                stated.code, "ValidationException",
                "case {case:?} under {rendering}: expected the JSON protocols' refusal \
                     code, got {:?}",
                stated.code
            );
            let one = format!(
                "1 validation error detected: Value 'x' at 'name' failed to satisfy \
                     constraint: Member must satisfy regular expression pattern: {expected}"
            );
            assert_eq!(
                stated.message, one,
                "case {case:?} under {rendering}: expected {one:?}, got {:?}",
                stated.message
            );
        }
    }
}

#[test]
fn a_refusal_that_is_not_a_constraint_keeps_the_frameworks_wording() {
    assert!(
        aws_validation_refusal(&Refusal::Unauthenticated).is_none(),
        "expected an unauthenticated caller to keep the framework's 403 wording"
    );
    assert!(
        aws_validation_refusal(&Refusal::Invalid(Vec::new())).is_none(),
        "expected no violations to state nothing"
    );
    assert!(
        aws_validation_refusal_with(&Refusal::Unauthenticated, unanchored_grouping_alternation)
            .is_none(),
        "expected the chosen rendering not to change which refusals are stated"
    );
}

/// RULE: the two string findings state the value the caller submitted as it was
/// submitted — the expression and the string for a pattern, the string and both
/// lengths for a maximum — with nothing of the member or the envelope around them.
///
/// The rows differ along what the sentences generalise over: the form of the
/// expression, and the value's length, charset and content (including one carrying the
/// quotes and braces the sentence itself uses).
#[test]
fn the_string_findings_state_the_submitted_value_and_the_schemas_own_bound() {
    // (case, the expression, the value, the finding expected)
    let patterns: [(&str, &str, &str, &str); 3] = [
        (
            "an anchored expression",
            r"^[\.\-_A-Za-z0-9]+$",
            "bad@name",
            r#"ECMA 262 regex "^[\.\-_A-Za-z0-9]+$" does not match input string "bad@name""#,
        ),
        (
            "an alternation",
            r"^smk://host:[0-9]{1,5}|arn:.+$",
            "https://host/queue",
            r#"ECMA 262 regex "^smk://host:[0-9]{1,5}|arn:.+$" does not match input string "https://host/queue""#,
        ),
        (
            "a value carrying the sentence's own punctuation",
            r"^[a-z]+$",
            r#"{"a": "b"}"#,
            r#"ECMA 262 regex "^[a-z]+$" does not match input string "{"a": "b"}""#,
        ),
    ];
    for (case, pattern, value, expected) in patterns {
        let actual = pattern_mismatch(pattern, value);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }

    // (case, the value, the length the constraint counted, the maximum)
    let lengths: [(&str, &str, usize, i64); 3] = [
        ("one character past the maximum", "xxx", 3, 2),
        // `@length` counts CHARACTERS, so the length is the one that was checked and
        // not the byte count of the value.
        ("a unicode value", "ééé", 3, 2),
        ("a maximum of zero", "x", 1, 0),
    ];
    for (case, value, length, max) in lengths {
        let expected =
            format!(r#"string "{value}" is too long (length: {length}, maximum allowed: {max})"#);
        let actual = string_too_long(value, length, max);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }

    // The same rows against the MINIMUM bound: (case, the value, the length the
    // constraint counted, the minimum).
    let minimums: [(&str, &str, usize, i64); 3] = [
        ("one character short of the minimum", "x", 1, 2),
        ("the empty string", "", 0, 1),
        ("a unicode value", "é", 1, 2),
    ];
    for (case, value, length, min) in minimums {
        let expected = format!(
            r#"string "{value}" is too short (length: {length}, required minimum: {min})"#
        );
        let actual = string_too_short(value, length, min);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }

    // (case, the type the instance has, the types the schema admits, the finding)
    let types: [(&str, &str, &[&str], &str); 3] = [
        (
            "an array where an object is admitted",
            "array",
            &["object"],
            "instance type (array) does not match any allowed primitive type (allowed: \
                 [\"object\"])",
        ),
        (
            "a number where a string is admitted",
            "integer",
            &["string"],
            "instance type (integer) does not match any allowed primitive type (allowed: \
                 [\"string\"])",
        ),
        (
            "two admitted types",
            "null",
            &["string", "array"],
            "instance type (null) does not match any allowed primitive type (allowed: \
                 [\"string\",\"array\"])",
        ),
    ];
    for (case, found, allowed, expected) in types {
        let actual = instance_type_mismatch(found, allowed);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }

    // (case, the elements the instance carries, the minimum the schema declares)
    let arrays: [(&str, usize, i64); 2] = [
        ("an empty array where one element is required", 0, 1),
        ("one element short of the minimum", 2, 3),
    ];
    for (case, found, min) in arrays {
        let expected = format!(
            "array is too short: must have at least {min} elements but instance has {found} \
                 elements"
        );
        let actual = array_too_short(found, min);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

/// RULE: the pattern report lists one finding per member outside its `@pattern`,
/// inside ONE pair of brackets and in the order the walk found them, and declines a
/// refusal holding any other constraint class.
///
/// The rows span what the report generalises over: how many members broke a pattern,
/// the expressions and values they carried, a withheld (`@sensitive`) value, the other
/// constraint classes, a mixed refusal, and the empty one.
#[test]
fn the_pattern_report_brackets_one_finding_per_member_outside_its_pattern() {
    let one = violation(
        "name",
        ViolationKind::Pattern(r"^[A-Za-z0-9]+$".to_owned()),
        "bad name",
    );
    let another = violation(
        "clientToken",
        ViolationKind::Pattern(r"^[A-Za-z0-9_.-]{0,63}$".to_owned()),
        "bad token",
    );
    let withheld = Violation {
        value: None,
        sensitive: true,
        ..one.clone()
    };

    // (case, the violations, the report expected — `None` keeps the framework's)
    let rows: [(&str, Vec<Violation>, Option<String>); 7] = [
        (
            "one member outside its pattern",
            vec![one.clone()],
            Some(
                r#"[ECMA 262 regex "^[A-Za-z0-9]+$" does not match input string "bad name"]"#
                    .to_owned(),
            ),
        ),
        (
            "two members, in the order the walk found them",
            vec![one.clone(), another.clone()],
            Some(
                r#"[ECMA 262 regex "^[A-Za-z0-9]+$" does not match input string "bad name", ECMA 262 regex "^[A-Za-z0-9_.-]{0,63}$" does not match input string "bad token"]"#
                    .to_owned(),
            ),
        ),
        (
            "the same two the other way round",
            vec![another.clone(), one.clone()],
            Some(
                r#"[ECMA 262 regex "^[A-Za-z0-9_.-]{0,63}$" does not match input string "bad token", ECMA 262 regex "^[A-Za-z0-9]+$" does not match input string "bad name"]"#
                    .to_owned(),
            ),
        ),
        (
            "a withheld value states the expression alone",
            vec![withheld],
            Some(
                r#"[ECMA 262 regex "^[A-Za-z0-9]+$" does not match input string ""]"#
                    .to_owned(),
            ),
        ),
        (
            "another constraint class on its own",
            vec![violation("name", ViolationKind::MinLength(2), "a")],
            None,
        ),
        (
            "a pattern mixed with another class",
            vec![violation("name", ViolationKind::MinLength(2), "a"), one],
            None,
        ),
        ("no violation at all", Vec::new(), None),
    ];
    for (case, violations, expected) in rows {
        let actual = pattern_constraint_report(&violations);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

/// RULE: the enumerated-set finding states the value the caller submitted and every
/// value the schema admits, in the order they were declared, with nothing of the member
/// or the envelope around them.
///
/// The rows differ along what the sentence generalises over: how many values the set
/// holds, their order, and the form of the value that missed it (another spelling, a
/// different case, the empty string).
#[test]
fn the_enumerated_set_finding_states_the_submitted_value_and_every_admitted_one() {
    // (case, the value, the values the schema admits, the finding expected)
    let rows: [(&str, &str, &[&str], &str); 5] = [
        (
            "a value of no admitted spelling",
            "NOTAVALIDTYPE",
            &["IPV4", "DUALSTACK"],
            r#"instance value ("NOTAVALIDTYPE") not found in enum (possible values: ["IPV4","DUALSTACK"])"#,
        ),
        (
            "an admitted value in another case",
            "ipv4",
            &["IPV4", "DUALSTACK"],
            r#"instance value ("ipv4") not found in enum (possible values: ["IPV4","DUALSTACK"])"#,
        ),
        (
            "a set of three, in its declared order",
            "MAYBE",
            &["ATLEAST", "AND", "OR"],
            r#"instance value ("MAYBE") not found in enum (possible values: ["ATLEAST","AND","OR"])"#,
        ),
        (
            "a set of one",
            "ARCHIVE",
            &["EXPIRE"],
            r#"instance value ("ARCHIVE") not found in enum (possible values: ["EXPIRE"])"#,
        ),
        (
            "the empty string",
            "",
            &["IPV4", "DUALSTACK"],
            r#"instance value ("") not found in enum (possible values: ["IPV4","DUALSTACK"])"#,
        ),
    ];
    for (case, value, permitted, expected) in rows {
        let actual = enum_value_not_found(value, permitted);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

/// RULE: a value set a service publishes an order of its own for is stated in that
/// order wherever it is reported — restated on the violation and restated inside an
/// already-worded sentence alike — while every other set keeps the order it arrived in.
///
/// The rows differ along what the statement generalises over: the order the declared
/// set is presented in, whether the service's half lists every declared value, which
/// of several published enums the set belongs to, and a set with no row at all.
#[test]
fn a_published_value_set_is_stated_in_the_services_own_order() {
    // Two published sets: one listing the declared values in the service's own order,
    // one listing FEWER values than the model declares.
    const REORDERED_DECLARED: [&str; 3] = ["custom", "managed", "shared"];
    const REORDERED_STATED: [&str; 3] = ["managed", "shared", "custom"];
    const LAGGING_DECLARED: [&str; 3] = ["ssml", "text", "markdown"];
    const LAGGING_STATED: [&str; 2] = ["text", "ssml"];
    const PUBLISHED: &StatedEnumValueSets<'static> = &[
        (&REORDERED_DECLARED, &REORDERED_STATED),
        (&LAGGING_DECLARED, &LAGGING_STATED),
    ];

    /// One row: the case, the set as it was presented, and the values stated for it.
    type Row = (&'static str, &'static [&'static str], Option<&'static [&'static str]>);

    let rows: [Row; 6] = [
        (
            "a published set, in declared order",
            &REORDERED_DECLARED,
            Some(&REORDERED_STATED),
        ),
        (
            "the same set, presented in another order",
            &["shared", "custom", "managed"],
            Some(&REORDERED_STATED),
        ),
        (
            "a published set the service lists fewer values of",
            &LAGGING_DECLARED,
            Some(&LAGGING_STATED),
        ),
        ("a set with no row", &["IPV4", "DUALSTACK"], None),
        (
            "a published set missing one value is another set",
            &["custom", "managed"],
            None,
        ),
        ("no values at all", &[], None),
    ];
    for (case, presented, stated) in rows {
        let declared: Vec<String> = presented.iter().map(|v| (*v).to_owned()).collect();
        let found = stated_enum_value_set(&declared, PUBLISHED);
        assert_eq!(
            found, stated,
            "case {case:?}: expected {stated:?}, got {found:?}"
        );

        // On the violation: only the values move, and the clause is the framework's.
        let reported = violation("policyType", ViolationKind::EnumValue(declared), "nope");
        let restated = in_stated_enum_order(&reported, PUBLISHED);
        let expected = match stated {
            Some(stated) => ViolationKind::EnumValue(
                stated.iter().map(|v| (*v).to_owned()).collect(),
            ),
            None => reported.kind.clone(),
        };
        assert_eq!(
            restated.kind, expected,
            "case {case:?}: wrong value set on the violation, got {:?}",
            restated.kind
        );
        assert_eq!(
            (restated.path.as_str(), restated.value.as_deref()),
            ("policyType", Some("nope")),
            "case {case:?}: nothing but the value set may move"
        );
    }

    // Two sets in one refusal, each stated on its own terms, and every other
    // violation kind left alone.
    let reported = [
        violation(
            "policyType",
            ViolationKind::EnumValue(
                REORDERED_DECLARED.iter().map(|v| (*v).to_owned()).collect(),
            ),
            "nope",
        ),
        violation(
            "addressType",
            ViolationKind::EnumValue(vec!["IPV4".to_owned(), "DUALSTACK".to_owned()]),
            "other",
        ),
        violation("name", ViolationKind::MinLength(1), ""),
    ];
    let stated: Vec<String> = reported
        .iter()
        .map(|reported| in_stated_enum_order(reported, PUBLISHED).message())
        .collect();
    let expected: Vec<String> = [
        violation(
            "policyType",
            ViolationKind::EnumValue(
                REORDERED_STATED.iter().map(|v| (*v).to_owned()).collect(),
            ),
            "nope",
        ),
        violation(
            "addressType",
            ViolationKind::EnumValue(vec!["IPV4".to_owned(), "DUALSTACK".to_owned()]),
            "other",
        ),
        violation("name", ViolationKind::MinLength(1), ""),
    ]
    .iter()
    .map(Violation::message)
    .collect();
    assert_eq!(
        stated, expected,
        "each clause must state its own enum's set, got {stated:?}"
    );
}

/// RULE: a front door that holds an enumerated type's admissible values in a hash
/// table keyed on each value's own text states them in the order that table is walked
/// — ascending bucket, a shared bucket read from the head each value was pushed onto —
/// which belongs to the TYPE and so does not depend on the order the values reached
/// the clause in, nor on the member, operation or depth that carried the bad value.
#[test]
fn a_hashed_value_set_is_stated_in_the_order_its_table_is_walked() {
    // (case, the values as declared, the order the table is walked in). The first row
    // is a set a refusal is known to state: `ProcessorType` of
    // `com.amazonaws.firehose` (`smithy_query(query="shape", shape="ProcessorType")`),
    // whose six values fall in six distinct buckets.
    let rows: &[(&str, &[&str], &[&str])] = &[
        (
            "six values in six buckets",
            &[
                "RecordDeAggregation",
                "Decompression",
                "CloudWatchLogProcessing",
                "Lambda",
                "MetadataExtraction",
                "AppendDelimiterToRecord",
            ],
            &[
                "Decompression",
                "Lambda",
                "RecordDeAggregation",
                "MetadataExtraction",
                "AppendDelimiterToRecord",
                "CloudWatchLogProcessing",
            ],
        ),
        // Two values of ONE bucket: the chain is read from its head, so the later of
        // the two is stated first. This row is a set a recorded refusal shows a
        // collision in: `com.amazonaws.acm-pca#ValidityPeriodType`, where `ABSOLUTE`
        // and `DAYS` share a bucket and the later-declared `DAYS` is stated first.
        (
            "a declared set with a collision",
            &["END_DATE", "ABSOLUTE", "DAYS", "MONTHS", "YEARS"],
            &["END_DATE", "MONTHS", "YEARS", "DAYS", "ABSOLUTE"],
        ),
        // Two values of ONE bucket: the chain is read from its head, so the later of
        // the two is stated first. `RoleArn` and `Delimiter` are both values of
        // `com.amazonaws.firehose#ProcessorParameterName` and their hashes agree in
        // the low bits.
        (
            "two values sharing a bucket",
            &["RoleArn", "Delimiter"],
            &["Delimiter", "RoleArn"],
        ),
        (
            "the same two, declared the other way round",
            &["Delimiter", "RoleArn"],
            &["RoleArn", "Delimiter"],
        ),
        ("one value", &["GZIP"], &["GZIP"]),
        ("no values at all", &[], &[]),
    ];

    assert_eq!(
        enum_value_bucket("RoleArn"),
        enum_value_bucket("Delimiter"),
        "the collision rows need two values of ONE bucket, got {} and {}",
        enum_value_bucket("RoleArn"),
        enum_value_bucket("Delimiter")
    );

    for (case, declared, expected) in rows {
        let actual = hashed_enum_order(declared);
        assert_eq!(
            actual,
            expected.to_vec(),
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );

        // A set is RE-ORDERED, never changed.
        let mut sorted_actual = actual.clone();
        sorted_actual.sort_unstable();
        let mut sorted_declared = declared.to_vec();
        sorted_declared.sort_unstable();
        assert_eq!(
            sorted_actual, sorted_declared,
            "case {case:?}: the stated set is the declared one re-ordered, got {actual:?}"
        );

        // On the violation: only the values move, and the clause is the framework's.
        let values: Vec<String> = declared.iter().map(|v| (*v).to_owned()).collect();
        let reported = violation("processorType", ViolationKind::EnumValue(values), "nope");
        let restated = in_hashed_enum_order(&reported);
        assert_eq!(
            restated.kind,
            ViolationKind::EnumValue(
                expected.iter().map(|v| (*v).to_owned()).collect()
            ),
            "case {case:?}: wrong value set on the violation, got {:?}",
            restated.kind
        );
        assert_eq!(
            (restated.path.as_str(), restated.value.as_deref()),
            ("processorType", Some("nope")),
            "case {case:?}: nothing but the value set may move"
        );
    }

    // Every other violation kind is returned unchanged.
    let other = violation("name", ViolationKind::MinLength(1), "");
    assert_eq!(
        in_hashed_enum_order(&other).message(),
        other.message(),
        "a violation that is not an enum value set must be left alone"
    );
}

/// RULE: the OTHER table an enum value set is seen listed from is walked forwards — by
/// ascending bucket of the sixteen-bucket folded table a submitted map's entries are
/// stated from, two values of one bucket in the order they were declared — and listing a
/// set re-orders it and changes nothing else.
#[test]
fn a_tabled_value_set_is_stated_in_the_order_that_table_is_walked() {
    // (case, the values as declared, the order that table is walked in). The first row is
    // a set a refusal is recorded stating: `com.amazonaws.odb#AutonomousDatabaseBackupStatus`
    // (`smithy_query(query="shape", shape="AutonomousDatabaseBackupStatus")` declares
    // `ACTIVE, CREATING, UPDATING, DELETING, FAILED`), where `ACTIVE` and `FAILED` share a
    // bucket and are read declaration-first.
    let rows: &[(&str, &[&str], &[&str])] = &[
        (
            "a five-value status set with a collision",
            &["ACTIVE", "CREATING", "UPDATING", "DELETING", "FAILED"],
            &["ACTIVE", "FAILED", "DELETING", "UPDATING", "CREATING"],
        ),
        (
            "the same five, the colliding pair declared the other way round",
            &["FAILED", "CREATING", "UPDATING", "DELETING", "ACTIVE"],
            &["FAILED", "ACTIVE", "DELETING", "UPDATING", "CREATING"],
        ),
        ("one value", &["KmsTde"], &["KmsTde"]),
        ("no values at all", &[], &[]),
    ];

    assert_eq!(
        map_entry_bucket("ACTIVE", MAP_ENTRY_TABLE_MIN_BUCKETS),
        map_entry_bucket("FAILED", MAP_ENTRY_TABLE_MIN_BUCKETS),
        "the collision rows need two values of ONE bucket, got {} and {}",
        map_entry_bucket("ACTIVE", MAP_ENTRY_TABLE_MIN_BUCKETS),
        map_entry_bucket("FAILED", MAP_ENTRY_TABLE_MIN_BUCKETS)
    );

    for (case, declared, expected) in rows {
        let actual = tabled_enum_order(declared);
        assert_eq!(
            actual,
            expected.to_vec(),
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );

        // A set is RE-ORDERED, never changed, and listing a listed set moves nothing.
        let mut sorted_actual = actual.clone();
        sorted_actual.sort_unstable();
        let mut sorted_declared = declared.to_vec();
        sorted_declared.sort_unstable();
        assert_eq!(
            sorted_actual, sorted_declared,
            "case {case:?}: the stated set is the declared one re-ordered, got {actual:?}"
        );
        let again = tabled_enum_order(&actual);
        assert_eq!(
            again, actual,
            "case {case:?}: expected a listed set to be listed the same way again, got \
             {again:?}"
        );

        // On the violation: only the values move, and the clause is the framework's.
        let values: Vec<String> = declared.iter().map(|v| (*v).to_owned()).collect();
        let reported = violation("status", ViolationKind::EnumValue(values), "AVAILABLE");
        let restated = in_tabled_enum_order(&reported);
        assert_eq!(
            restated.kind,
            ViolationKind::EnumValue(expected.iter().map(|v| (*v).to_owned()).collect()),
            "case {case:?}: wrong value set on the violation, got {:?}",
            restated.kind
        );
        assert_eq!(
            (restated.path.as_str(), restated.value.as_deref()),
            ("status", Some("AVAILABLE")),
            "case {case:?}: nothing but the value set may move"
        );
    }

    // Every other violation kind is returned unchanged, and the two tables are not one
    // order: this set is listed differently by each.
    let other = violation("name", ViolationKind::MinLength(1), "");
    assert_eq!(
        in_tabled_enum_order(&other).message(),
        other.message(),
        "a violation that is not an enum value set must be left alone"
    );
    let declared = ["ACTIVE", "CREATING", "UPDATING", "DELETING", "FAILED"];
    assert_ne!(
        tabled_enum_order(&declared),
        hashed_enum_order(&declared),
        "the two recorded tables are different orders, not one"
    );
}

/// RULE: the SAME table read with a chain filled from the values themselves — two values of
/// one bucket in VALUE order rather than declaration order — re-orders a set and changes
/// nothing else, and reaches the same order whatever order the values arrived in.
#[test]
fn a_value_filled_table_states_two_colliding_values_in_value_order() {
    // The set a refusal is recorded stating this way:
    // `com.amazonaws.applicationautoscaling#ServiceNamespace`
    // (`smithy_query(query="shape", shape="ServiceNamespace")`), whose `comprehend`, `rds`
    // and `sagemaker` share one bucket and whose `cassandra` and `ec2` share another.
    let declared = [
        "ecs",
        "elasticmapreduce",
        "ec2",
        "appstream",
        "dynamodb",
        "rds",
        "sagemaker",
        "custom-resource",
        "comprehend",
        "lambda",
        "cassandra",
        "kafka",
        "elasticache",
        "neptune",
        "workspaces",
    ];
    let expected = [
        "comprehend",
        "rds",
        "sagemaker",
        "appstream",
        "elasticmapreduce",
        "dynamodb",
        "lambda",
        "ecs",
        "cassandra",
        "ec2",
        "neptune",
        "kafka",
        "workspaces",
        "custom-resource",
        "elasticache",
    ];

    // Whatever order the values arrive in: as declared, sorted, and reversed.
    let mut sorted = declared;
    sorted.sort_unstable();
    let mut reversed = declared;
    reversed.reverse();
    for (case, values) in [
        ("as the model declares them", &declared[..]),
        ("sorted", &sorted[..]),
        ("reversed", &reversed[..]),
    ] {
        let actual = tabled_enum_order_by_value(values);
        assert_eq!(
            actual,
            expected.to_vec(),
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }

    // The declaration-first chain of the other reading of this table is NOT this order, so
    // the two are not one function.
    assert_ne!(
        tabled_enum_order(&declared),
        tabled_enum_order_by_value(&declared),
        "a value-filled chain and a declaration-filled chain are different orders"
    );

    // On the violation: only the values move, and every other kind is left alone.
    let values: Vec<String> = declared.iter().map(|value| (*value).to_owned()).collect();
    let reported = violation("serviceNamespace", ViolationKind::EnumValue(values), "dynamo");
    let restated = in_tabled_enum_order_by_value(&reported);
    assert_eq!(
        restated.kind,
        ViolationKind::EnumValue(expected.iter().map(|value| (*value).to_owned()).collect()),
        "case \"the reported violation\": wrong value set, got {:?}",
        restated.kind
    );
    assert_eq!(
        (restated.path.as_str(), restated.value.as_deref()),
        ("serviceNamespace", Some("dynamo")),
        "case \"the reported violation\": nothing but the value set may move"
    );
    let other = violation("name", ViolationKind::MinLength(1), "");
    assert_eq!(
        in_tabled_enum_order_by_value(&other).message(),
        other.message(),
        "a violation that is not an enum value set must be left alone"
    );
}

/// RULE: the width of the table an enumerated type's values are HANDED IN is the power of two
/// at or above one more than four thirds of the count, and never below the minimum — so the
/// count fits under three quarters of it with nothing to grow, where the width of the table the
/// clause is LISTED from is grown to the count by doubling past three quarters full.
///
/// A table spanning the two: counts below the minimum's reach, counts where the two widths
/// agree, every count at which one of them doubles, and one past each.
#[test]
fn a_handed_table_is_sized_for_the_count_and_a_listed_one_grown_to_it() {
    // (the count, the handed width, the listed width)
    for (values, handed, listed) in [
        (0_usize, 16_usize, 16_usize),
        (1, 16, 16),
        (11, 16, 16),
        (12, 32, 16),
        (13, 32, 32),
        (15, 32, 32),
        (23, 32, 32),
        (24, 64, 32),
        (25, 64, 64),
        (48, 128, 64),
        (49, 128, 128),
    ] {
        let actual = (
            handed_enum_table_buckets(values),
            crate::submitted_collections::map_entry_table_buckets(values),
        );
        assert_eq!(
            actual,
            (handed, listed),
            "case {values:?} values: expected a handed width of {handed} and a listed width of \
             {listed}, got {actual:?}"
        );
    }
}

/// RULE, at a count where the two widths PART: a listed bucket's chain carries two colliding
/// values in the HANDED table's order of them — its buckets first and the values' own text only
/// inside one of those — rather than in value order, which is what the two agreeing widths
/// reduce to.
#[test]
fn a_set_at_a_doubling_boundary_is_chained_in_the_handed_tables_order() {
    // The set a refusal is recorded stating this way:
    // `com.amazonaws.applicationautoscaling#ScalableDimension`
    // (`smithy_query(query="shape", shape="ScalableDimension")`), twenty-four values — a count
    // whose listed table is thirty-two buckets wide and whose handed table is sixty-four.
    let declared = [
        "ecs:service:DesiredCount",
        "ec2:spot-fleet-request:TargetCapacity",
        "elasticmapreduce:instancegroup:InstanceCount",
        "appstream:fleet:DesiredCapacity",
        "dynamodb:table:ReadCapacityUnits",
        "dynamodb:table:WriteCapacityUnits",
        "dynamodb:index:ReadCapacityUnits",
        "dynamodb:index:WriteCapacityUnits",
        "rds:cluster:ReadReplicaCount",
        "sagemaker:variant:DesiredInstanceCount",
        "custom-resource:ResourceType:Property",
        "comprehend:document-classifier-endpoint:DesiredInferenceUnits",
        "comprehend:entity-recognizer-endpoint:DesiredInferenceUnits",
        "lambda:function:ProvisionedConcurrency",
        "cassandra:table:ReadCapacityUnits",
        "cassandra:table:WriteCapacityUnits",
        "kafka:broker-storage:VolumeSize",
        "elasticache:cache-cluster:Nodes",
        "elasticache:replication-group:NodeGroups",
        "elasticache:replication-group:Replicas",
        "neptune:cluster:ReadReplicaCount",
        "sagemaker:variant:DesiredProvisionedConcurrency",
        "sagemaker:inference-component:DesiredCopyCount",
        "workspaces:workspacespool:DesiredUserSessions",
    ];
    let expected = [
        "cassandra:table:WriteCapacityUnits",
        "dynamodb:index:ReadCapacityUnits",
        "cassandra:table:ReadCapacityUnits",
        "dynamodb:index:WriteCapacityUnits",
        "appstream:fleet:DesiredCapacity",
        "sagemaker:inference-component:DesiredCopyCount",
        "comprehend:document-classifier-endpoint:DesiredInferenceUnits",
        "ec2:spot-fleet-request:TargetCapacity",
        "rds:cluster:ReadReplicaCount",
        "elasticache:cache-cluster:Nodes",
        "elasticache:replication-group:Replicas",
        "workspaces:workspacespool:DesiredUserSessions",
        "sagemaker:variant:DesiredProvisionedConcurrency",
        "dynamodb:table:WriteCapacityUnits",
        "kafka:broker-storage:VolumeSize",
        "ecs:service:DesiredCount",
        "sagemaker:variant:DesiredInstanceCount",
        "comprehend:entity-recognizer-endpoint:DesiredInferenceUnits",
        "dynamodb:table:ReadCapacityUnits",
        "lambda:function:ProvisionedConcurrency",
        "custom-resource:ResourceType:Property",
        "neptune:cluster:ReadReplicaCount",
        "elasticache:replication-group:NodeGroups",
        "elasticmapreduce:instancegroup:InstanceCount",
    ];

    // Whatever order the values arrive in: as declared, sorted, and reversed.
    let mut sorted = declared;
    sorted.sort_unstable();
    let mut reversed = declared;
    reversed.reverse();
    for (case, values) in [
        ("as the model declares them", &declared[..]),
        ("sorted", &sorted[..]),
        ("reversed", &reversed[..]),
    ] {
        let actual = tabled_enum_order_by_value(values);
        assert_eq!(
            actual,
            expected.to_vec(),
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }

    // Sorting the values into the listed table alone — the reading a count whose widths agree
    // reduces to — is NOT this order, so the handed table is what decides the leading chain.
    let mut by_value_only = declared;
    by_value_only.sort_unstable();
    assert_ne!(
        tabled_order_by_key(&by_value_only, |value| value.to_owned()),
        expected.to_vec(),
        "a chain filled from the values themselves is not a chain filled from the handed table"
    );
}

/// RULE: the member-named clause states the member where the framework's requirement
/// sentence names none, carries neither the constraint marker nor a value, and keeps the
/// framework's own requirement wording for every class.
#[test]
fn a_member_named_clause_names_the_member_and_keeps_the_frameworks_requirement() {
    // (case, the violation kind, the clause)
    let rows: Vec<(&str, ViolationKind, &str)> = vec![
        (
            "a value outside an enumerated set",
            ViolationKind::EnumValue(vec!["KmsTde".to_owned()]),
            "Member awsIntegration must satisfy enum value set: [KmsTde]",
        ),
        (
            "a length ceiling, whose sentence opens the same way",
            ViolationKind::MaxLength(64),
            "Member awsIntegration must satisfy Member must have length less than or equal to \
             64",
        ),
    ];

    for (case, kind, expected) in rows {
        let stated = member_named_clause("awsIntegration", &requirement(kind));
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
        assert!(
            !stated.contains("failed to satisfy constraint"),
            "case {case:?}: a member-named clause carries no constraint marker, got {stated:?}"
        );
    }

    // The framework's sentence for an enumerated set opens with the text the member is
    // stated in place of, so a drift in that opening would show as a doubled sentence.
    assert!(
        requirement(ViolationKind::EnumValue(vec!["KmsTde".to_owned()]))
            .starts_with("Member must satisfy "),
        "the framework's requirement sentence must open by naming no member, got {:?}",
        requirement(ViolationKind::EnumValue(vec!["KmsTde".to_owned()]))
    );

    // A sentence that does NOT open that way is stated whole after the member.
    assert_eq!(
        member_named_clause("status", "its own sentence"),
        "Member status must satisfy its own sentence",
        "an unrecognised requirement is stated whole"
    );
}

/// RULE: where a service reports an enumerated type's violation as MEMBERSHIP alone, the
/// clause keeps the framework's member path, value half and constraint marker and states
/// only that the value is not one of the type's entries — never the entries themselves —
/// and no other constraint class is restated.
///
/// The rows span what that generalises over: how many values the type declares, where the
/// member sits, a value the walk WITHHELD, an ABSENT member, and the other classes the
/// rendering must leave alone.
#[test]
fn an_enum_membership_clause_states_the_set_was_missed_and_not_the_set() {
    // (case, the violation, the clause expected)
    let rows: Vec<(&str, Violation, Option<&str>)> = vec![
        (
            "a single-value type, at a top-level member",
            violation(
                "status",
                ViolationKind::EnumValue(vec!["PENDING".to_owned()]),
                "FINISHED",
            ),
            Some(
                "Value 'FINISHED' at 'status' failed to satisfy constraint: Member is not a \
                 valid entry in the enum value set",
            ),
        ),
        (
            "a many-value type, nested in a structure",
            violation(
                "configuration.worker.type",
                ViolationKind::EnumValue(
                    ["CR.1X", "CR.4X", "CR.16X"]
                        .iter()
                        .map(|value| (*value).to_owned())
                        .collect(),
                ),
                "CR.64X",
            ),
            Some(
                "Value 'CR.64X' at 'configuration.worker.type' failed to satisfy constraint: \
                 Member is not a valid entry in the enum value set",
            ),
        ),
        (
            "a value the walk withheld",
            Violation {
                sensitive: true,
                value: None,
                ..violation(
                    "secretKind",
                    ViolationKind::EnumValue(vec!["PLAIN".to_owned()]),
                    "",
                )
            },
            Some(
                "Value at 'secretKind' failed to satisfy constraint: Member is not a valid \
                 entry in the enum value set",
            ),
        ),
        (
            "an absent member",
            Violation {
                value: None,
                ..violation(
                    "type",
                    ViolationKind::EnumValue(vec!["LIST".to_owned()]),
                    "",
                )
            },
            Some(
                "Value null at 'type' failed to satisfy constraint: Member is not a valid \
                 entry in the enum value set",
            ),
        ),
        (
            "a length floor, which is another class",
            violation("names", ViolationKind::MinLength(1), "[]"),
            None,
        ),
        (
            "a pattern, which is another class",
            violation("id", ViolationKind::Pattern("^[0-9a-f]+$".to_owned()), "zz"),
            None,
        ),
        (
            "an absent required member, which is another class",
            Violation {
                value: None,
                ..violation("names", ViolationKind::MissingRequiredMember, "")
            },
            None,
        ),
    ];

    for (case, reported, expected) in rows {
        let stated = enum_membership_clause(&reported);
        assert_eq!(
            stated.as_deref(),
            expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
        if let Some(stated) = stated {
            let ViolationKind::EnumValue(declared) = &reported.kind else {
                unreachable!("only an enumerated type's violation is restated")
            };
            for value in declared {
                assert!(
                    !stated.contains(value.as_str()),
                    "case {case:?}: the clause must not publish the admissible value \
                     {value:?}, got {stated:?}"
                );
            }
        }
    }
}

/// RULE: where a service reports an enumerated type's violation as VALIDITY alone, the
/// clause keeps the framework's member path, value half and constraint marker and states
/// only that the member has to hold a valid value of its type — never the values the type
/// admits — and no other constraint class is restated.
///
/// The rows span what that generalises over: how many values the type declares, where the
/// member sits (a top-level member, one nested in a structure, one inside a list element), a
/// value the walk WITHHELD, an ABSENT member, and the other classes the rendering must leave
/// alone.
#[test]
fn an_enum_validity_clause_states_the_requirement_and_not_the_set() {
    // (case, the violation, the clause expected)
    let rows: Vec<(&str, Violation, Option<&str>)> = vec![
        (
            "a single-value type, at a top-level member",
            violation(
                "status",
                ViolationKind::EnumValue(vec!["PENDING".to_owned()]),
                "FINISHED",
            ),
            Some(
                "Value 'FINISHED' at 'status' failed to satisfy constraint: Member must be a \
                 valid enum value",
            ),
        ),
        (
            "a many-value type, nested in a structure",
            violation(
                "backupPolicy.status",
                ViolationKind::EnumValue(
                    ["ENABLED", "ENABLING", "DISABLED", "DISABLING"]
                        .iter()
                        .map(|value| (*value).to_owned())
                        .collect(),
                ),
                "PAUSED",
            ),
            Some(
                "Value 'PAUSED' at 'backupPolicy.status' failed to satisfy constraint: Member \
                 must be a valid enum value",
            ),
        ),
        (
            "a member of a structure inside a list element, which keeps its position",
            violation(
                "lifecyclePolicies.2.member.transitionToArchive",
                ViolationKind::EnumValue(
                    ["AFTER_1_DAY", "AFTER_7_DAYS"]
                        .iter()
                        .map(|value| (*value).to_owned())
                        .collect(),
                ),
                "AFTER_45_DAYS",
            ),
            Some(
                "Value 'AFTER_45_DAYS' at 'lifecyclePolicies.2.member.transitionToArchive' \
                 failed to satisfy constraint: Member must be a valid enum value",
            ),
        ),
        (
            "a value the walk withheld",
            Violation {
                sensitive: true,
                value: None,
                ..violation(
                    "secretKind",
                    ViolationKind::EnumValue(vec!["PLAIN".to_owned()]),
                    "",
                )
            },
            Some(
                "Value at 'secretKind' failed to satisfy constraint: Member must be a valid \
                 enum value",
            ),
        ),
        (
            "an absent member",
            Violation {
                value: None,
                ..violation(
                    "type",
                    ViolationKind::EnumValue(vec!["LIST".to_owned()]),
                    "",
                )
            },
            Some(
                "Value null at 'type' failed to satisfy constraint: Member must be a valid \
                 enum value",
            ),
        ),
        (
            "a length floor, which is another class",
            violation("names", ViolationKind::MinLength(1), "[]"),
            None,
        ),
        (
            "a pattern, which is another class",
            violation("id", ViolationKind::Pattern("^[0-9a-f]+$".to_owned()), "zz"),
            None,
        ),
        (
            "an absent required member, which is another class",
            Violation {
                value: None,
                ..violation("names", ViolationKind::MissingRequiredMember, "")
            },
            None,
        ),
    ];

    for (case, reported, expected) in rows {
        let stated = enum_validity_clause(&reported);
        assert_eq!(
            stated.as_deref(),
            expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
        if let Some(stated) = stated {
            let ViolationKind::EnumValue(declared) = &reported.kind else {
                unreachable!("only an enumerated type's violation is restated")
            };
            for value in declared {
                assert!(
                    !stated.contains(value.as_str()),
                    "case {case:?}: the clause must not publish the admissible value \
                     {value:?}, got {stated:?}"
                );
            }
        }
    }
}

/// RULE: the whole-refusal envelope a service states with a restated class keeps every other
/// clause, the member path, the value half and the `N validation error(s) detected: `
/// envelope exactly as the framework renders them — only the class the caller restates is
/// reworded, whatever else one request broke.
#[test]
fn a_restated_class_leaves_every_other_clause_as_the_framework_states_it() {
    let refusal = Refusal::Invalid(vec![
        violation(
            "throughputMode",
            ViolationKind::EnumValue(
                ["bursting", "provisioned", "elastic"]
                    .iter()
                    .map(|value| (*value).to_owned())
                    .collect(),
            ),
            "unlimited",
        ),
        violation("tags.1.member.key", ViolationKind::MinLength(1), ""),
    ]);

    let stated = aws_validation_refusal_restating_with(
        &refusal,
        |pattern: &str| pattern.to_owned(),
        enum_validity_clause,
    )
    .expect("a constraint refusal is restated");
    assert_eq!(
        stated.message,
        "2 validation errors detected: Value 'unlimited' at 'throughputMode' failed to satisfy \
         constraint: Member must be a valid enum value; Value '' at 'tags.1.member.key' failed \
         to satisfy constraint: Member must have length greater than or equal to 1",
        "the enum class is restated and the length class is the framework's, got {:?}",
        stated.message
    );

    // A caller that restates nothing gets the framework's own sentence for the same refusal.
    let framework = aws_validation_refusal_restating_with(
        &refusal,
        |pattern: &str| pattern.to_owned(),
        |_| None,
    )
    .expect("a constraint refusal is restated");
    assert_eq!(
        framework.message,
        aws_validation_refusal_with(&refusal, |pattern: &str| pattern.to_owned())
            .expect("a constraint refusal is restated")
            .message,
        "restating nothing must state what every other entry point states, got {:?}",
        framework.message
    );
}

/// RULE: a MAP member over its `@length` maximum is stated as the schema layer's
/// property-count finding, built from the entry count the request carried and the
/// maximum the model declares — and nothing else is read as one.
#[test]
fn a_map_over_its_length_maximum_is_stated_as_a_property_count_finding() {
    // (case, the stored echo the walk rendered, the `@length` maximum, the whole
    // message expected, or `None` to keep the per-member envelope). The echoes are
    // the framework's own renderings: `<n> entries` for a map, `<n> items` for a
    // list, and the caller's own bytes for a string.
    let rows: [(&str, &str, i64, Option<&str>); 7] = [
        (
            "one entry past the maximum",
            "201 entries",
            200,
            Some("[object has too many properties (found 201 but schema requires at most 200)]"),
        ),
        (
            "far past a much smaller maximum",
            "4096 entries",
            50,
            Some("[object has too many properties (found 4096 but schema requires at most 50)]"),
        ),
        (
            "one entry past a maximum of zero",
            "1 entries",
            0,
            Some("[object has too many properties (found 1 but schema requires at most 0)]"),
        ),
        ("a list, not an object", "7 items", 5, None),
        ("a string the caller sent", "entries", 3, None),
        ("a string that only looks like a count", "lots entries", 3, None),
        // The accepted collision `map_entry_count` documents: a string whose value
        // IS the map rendering cannot be told apart from a map here, so it is stated
        // as a property-count finding. No emulated member's `@length` maximum is low
        // enough for a request to reach it.
        (
            "a string whose own value is the map rendering",
            "7 entries",
            3,
            Some("[object has too many properties (found 7 but schema requires at most 3)]"),
        ),
    ];

    for (case, stored, max, expected) in rows {
        let refusal = Refusal::Invalid(vec![violation(
            "tags",
            ViolationKind::MaxLength(max),
            stored,
        )]);
        let stated = property_count_refusal(&refusal);
        match expected {
            Some(message) => {
                let stated = stated
                    .unwrap_or_else(|| panic!("case {case:?}: expected {message:?}, got none"));
                assert_eq!(
                    stated.code, "ValidationException",
                    "case {case:?}: expected the JSON protocols' refusal code, got {:?}",
                    stated.code
                );
                assert_eq!(
                    stated.message, message,
                    "case {case:?}: expected {message:?}, got {:?}",
                    stated.message
                );
            }
            None => assert!(
                stated.is_none(),
                "case {case:?}: expected the per-member envelope to stand, got {stated:?}"
            ),
        }
    }
}

/// RULE: only a length MAXIMUM on a map is that finding — a map under a `@length`
/// MINIMUM, and a refusal that is no constraint failure at all, are not.
#[test]
fn nothing_but_a_map_over_its_maximum_is_a_property_count_finding() {
    assert!(
        property_count_refusal(&Refusal::Invalid(vec![violation(
            "tags",
            ViolationKind::MinLength(1),
            "0 entries",
        )]))
        .is_none(),
        "expected a map UNDER its minimum to keep the per-member envelope"
    );
    assert!(
        property_count_refusal(&Refusal::Unauthenticated).is_none(),
        "expected an unauthenticated caller to keep the framework's 403 wording"
    );
    assert!(
        property_count_refusal(&Refusal::Invalid(Vec::new())).is_none(),
        "expected no violations to state nothing"
    );
}

// A collection member carrying its element shape's own constraints, written the way
// codegen writes one: the element's `@length`/`@pattern` live in an
// `ElementConstraintsTrait` wrapper on the COLLECTION member's schema, which also
// carries the collection's own `@length` over the element count.
static ELEMENT_TRAITS: LazyLock<TraitMap> = LazyLock::new(|| {
    let mut traits = TraitMap::new();
    traits.insert(Box::new(LengthTrait::new(Some(1), Some(128))));
    traits.insert(Box::new(PatternTrait::new(r"^[0-9]+$")));
    traits
});
static MEMBER_TRAITS: LazyLock<TraitMap> = LazyLock::new(|| {
    let mut traits = TraitMap::new();
    traits.insert(Box::new(LengthTrait::new(Some(1), Some(1000))));
    traits.insert(Box::new(ElementConstraintsTrait::new(&ELEMENT_TRAITS)));
    traits
});
static COLLECTION_MEMBER: Schema = Schema::new_member(
    ShapeId::from_static("test#Input$Numbers", "test", "Numbers"),
    ShapeType::List,
    "Numbers",
    0,
)
.with_traits(&MEMBER_TRAITS);
static SCALAR_MEMBER: Schema = Schema::new_member(
    ShapeId::from_static("test#Input$Name", "test", "Name"),
    ShapeType::String,
    "Name",
    1,
);
static INPUT: Schema = Schema::new_struct(
    ShapeId::from_static("test#Input", "test", "Input"),
    ShapeType::Structure,
    &[&COLLECTION_MEMBER, &SCALAR_MEMBER],
);

/// The element shape's whole set, as the clause nests it.
const ELEMENT_SET: &str = "Member must satisfy constraint: [Member must have length less \
                               than or equal to 128, Member must have length greater than or \
                               equal to 1, Member must satisfy regular expression pattern: \
                               ^[0-9]+$]";

/// RULE: a constraint broken by a collection's ELEMENTS is stated once at the
/// collection member — no element position, no `member` step and no value — with the
/// element shape's whole declared set nested inside `Member must satisfy constraint:
/// [ … ]`, whichever of those constraints the request actually broke and however many
/// elements broke them.
#[test]
fn an_element_constraint_is_stated_at_the_collection_member() {
    // (case, the violations one request produced, the message expected)
    let rows: Vec<(&str, Vec<Violation>, String)> = vec![
        (
            "one element outside the element shape's pattern",
            vec![violation(
                "numbers.1.member",
                ViolationKind::Pattern(r"^[0-9]+$".to_owned()),
                "not-a-number",
            )],
            format!(
                "1 validation error detected: Value at 'numbers' failed to satisfy \
                     constraint: {ELEMENT_SET}"
            ),
        ),
        (
            "one element breaking a bound the set also declares",
            vec![violation(
                "numbers.3.member",
                ViolationKind::MinLength(1),
                "",
            )],
            format!(
                "1 validation error detected: Value at 'numbers' failed to satisfy \
                     constraint: {ELEMENT_SET}"
            ),
        ),
        (
            "two elements, each breaking a different one",
            vec![
                violation(
                    "numbers.1.member",
                    ViolationKind::Pattern(r"^[0-9]+$".to_owned()),
                    "x",
                ),
                violation("numbers.2.member", ViolationKind::MaxLength(128), "9999"),
            ],
            format!(
                "1 validation error detected: Value at 'numbers' failed to satisfy \
                     constraint: {ELEMENT_SET}"
            ),
        ),
        (
            // The collection's OWN `@length` is not an element constraint: it keeps
            // its own clause, with the value half a collection has no rendering for
            // dropped.
            "the collection's own length, beside an element's",
            vec![
                violation("numbers", ViolationKind::MaxLength(1000), "1001 items"),
                violation(
                    "numbers.9.member",
                    ViolationKind::Pattern(r"^[0-9]+$".to_owned()),
                    "x",
                ),
            ],
            format!(
                "2 validation errors detected: Value at 'numbers' failed to satisfy \
                     constraint: Member must have length less than or equal to 1000; Value at \
                     'numbers' failed to satisfy constraint: {ELEMENT_SET}"
            ),
        ),
        (
            // A member the schemas declare no element constraints for keeps the
            // framework's own clause, path and echo.
            "a scalar member of the same request",
            vec![violation(
                "name",
                ViolationKind::Pattern(r"^[a-z]+$".to_owned()),
                "NOPE",
            )],
            "1 validation error detected: Value 'NOPE' at 'name' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: ^[a-z]+$"
                .to_owned(),
        ),
    ];

    for (case, violations, expected) in rows {
        let stated = aws_validation_refusal_over_elements(
            &Refusal::Invalid(violations),
            &[&INPUT],
            str::to_string,
        )
        .unwrap_or_else(|| panic!("case {case:?}: expected {expected:?}, got none"));
        assert_eq!(
            stated.code, "ValidationException",
            "case {case:?}: expected the JSON protocols' refusal code, got {:?}",
            stated.code
        );
        assert_eq!(
            stated.message, expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            stated.message
        );
    }
}

/// A MAP member carrying its VALUE shape's constraints, written the way codegen writes
/// one: the value shape's `@length` lives in an `ElementConstraintsTrait` wrapper on the
/// MAP member's schema, which is where a map member's element constraints are hung (a
/// map's KEY constraints are not captured there at all).
static MAP_VALUE_TRAITS: LazyLock<TraitMap> = LazyLock::new(|| {
    let mut traits = TraitMap::new();
    traits.insert(Box::new(LengthTrait::new(Some(0), Some(256))));
    traits
});
static MAP_MEMBER_TRAITS: LazyLock<TraitMap> = LazyLock::new(|| {
    let mut traits = TraitMap::new();
    traits.insert(Box::new(ElementConstraintsTrait::new(&MAP_VALUE_TRAITS)));
    traits
});
static MAP_MEMBER: Schema = Schema::new_member(
    ShapeId::from_static("test#MapInput$Tags", "test", "Tags"),
    ShapeType::Map,
    "Tags",
    0,
)
.with_traits(&MAP_MEMBER_TRAITS);
static MAP_INPUT: Schema = Schema::new_struct(
    ShapeId::from_static("test#MapInput", "test", "MapInput"),
    ShapeType::Structure,
    &[&MAP_MEMBER, &COLLECTION_MEMBER, &SCALAR_MEMBER],
);

/// RULE: which clause a violation at `<member>.<segment>.member` earns follows what the
/// MODEL declares that member to be — a LIST's element groups at the member with the
/// element shape's set, a MAP's entry keeps its own clause — and never the text of the
/// middle segment, which for a map is the key the caller chose and may be spelled like a
/// position.
///
/// The rows differ along what the rule generalises over: the kind of member (map, list,
/// one no shape in hand declares), and how the middle segment is spelled (digits only,
/// letters, both mixed, one far longer than any position fits in).
#[test]
fn a_map_entrys_clause_does_not_follow_the_spelling_of_its_key() {
    // (case, the member path a violation names, the clause expected for it)
    let rows: Vec<(&str, String, String)> = vec![
        (
            "a map key written in digits",
            "tags.1234567890123456789012345678901234567890.member".to_owned(),
            "Value '1234567890123456789012345678901234567890' at \
             'tags.1234567890123456789012345678901234567890.member' failed to satisfy \
             constraint: Member must have length less than or equal to 128"
                .to_owned(),
        ),
        (
            "a map key written in letters",
            "tags.abcdef.member".to_owned(),
            "Value 'abcdef' at 'tags.abcdef.member' failed to satisfy constraint: Member \
             must have length less than or equal to 128"
                .to_owned(),
        ),
        (
            "a map key mixing digits and letters",
            "tags.12ab34.member".to_owned(),
            "Value '12ab34' at 'tags.12ab34.member' failed to satisfy constraint: Member \
             must have length less than or equal to 128"
                .to_owned(),
        ),
        (
            // Longer than any `usize` holds: a position this long names no element, and
            // the clause is the entry's own either way.
            "a map key of more digits than a position fits in",
            format!("tags.{}.member", "9".repeat(64)),
            format!(
                "Value '{digits}' at 'tags.{digits}.member' failed to satisfy constraint: \
                 Member must have length less than or equal to 128",
                digits = "9".repeat(64)
            ),
        ),
        (
            // The LIST member of the same request: its element's position IS a position,
            // and the clause is the grouped one at the member.
            "a list element's position",
            "numbers.2.member".to_owned(),
            format!("Value at 'numbers' failed to satisfy constraint: {ELEMENT_SET}"),
        ),
        (
            // A member none of the shapes in hand declares keeps the positional reading:
            // there is no set to state at it, so the framework's own clause stands.
            "a member no shape in hand declares",
            "elsewhere.2.member".to_owned(),
            "Value '2' at 'elsewhere.2.member' failed to satisfy constraint: Member \
             must have length less than or equal to 128"
                .to_owned(),
        ),
    ];

    for (case, path, expected) in rows {
        // The value a clause echoes is the segment itself for a map entry, which is what
        // makes the two spellings tell apart in the message as well as in the path.
        let echoed = path
            .strip_suffix(".member")
            .and_then(|head| head.rsplit_once('.'))
            .map(|(_member, segment)| segment.to_owned())
            .unwrap_or_default();
        let stated = aws_validation_refusal_over_elements(
            &Refusal::Invalid(vec![violation(
                &path,
                ViolationKind::MaxLength(128),
                &echoed,
            )]),
            &[&MAP_INPUT],
            str::to_string,
        )
        .unwrap_or_else(|| panic!("case {case:?}: expected {expected:?}, got none"));
        let expected = format!("1 validation error detected: {expected}");
        assert_eq!(
            stated.message, expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            stated.message
        );
    }
}

/// The value shape's whole set, as a clause stated at the MAP member nests it.
const MAP_VALUE_SET: &str = "Map value must satisfy constraint: [Member must have length less \
                             than or equal to 256, Member must have length greater than or \
                             equal to 0]";

/// RULE: a constraint broken by one of a MAP's VALUES is stated ONCE at the map member, with
/// the value shape's whole declared set and no value at all — whichever entry broke it,
/// however many entries did, and however the caller's key is spelled — while a violation that
/// is not a map value's earns no such clause.
///
/// The rows differ along what the rule generalises over: how the key is spelled (letters,
/// digits, a key carrying the path separator), whether the walk suffixed the entry's path,
/// the kind of member (map, list, one no shape in hand declares) and the number of offending
/// entries.
#[test]
fn a_map_values_constraint_is_stated_at_the_map_member() {
    // (case, the violation paths one request produced, the message expected)
    let rows: Vec<(&str, Vec<String>, String)> = vec![
        (
            "one entry under a key of letters",
            vec!["tags.owner".to_owned()],
            format!("1 validation error detected: Value at 'tags' failed to satisfy constraint: {MAP_VALUE_SET}"),
        ),
        (
            "one entry under a key of digits",
            vec!["tags.42".to_owned()],
            format!("1 validation error detected: Value at 'tags' failed to satisfy constraint: {MAP_VALUE_SET}"),
        ),
        (
            "one entry under a key carrying the path separator",
            vec!["tags.cost.centre".to_owned()],
            format!("1 validation error detected: Value at 'tags' failed to satisfy constraint: {MAP_VALUE_SET}"),
        ),
        (
            "an entry whose path the walk suffixed",
            vec!["tags.owner.member".to_owned()],
            format!("1 validation error detected: Value at 'tags' failed to satisfy constraint: {MAP_VALUE_SET}"),
        ),
        (
            "three offending entries of one map",
            vec![
                "tags.owner".to_owned(),
                "tags.team".to_owned(),
                "tags.42".to_owned(),
            ],
            format!("1 validation error detected: Value at 'tags' failed to satisfy constraint: {MAP_VALUE_SET}"),
        ),
        (
            // The LIST member of the same request is the OTHER grouping: it states the
            // element set this module reads off the same schemas.
            "a list element of the same request",
            vec!["numbers.2.member".to_owned()],
            format!(
                "1 validation error detected: Value at 'numbers' failed to satisfy constraint: \
                 {ELEMENT_SET}"
            ),
        ),
        (
            // A member none of the shapes in hand declares is no map's: the clause stays the
            // framework's, with the value half this service withholds dropped.
            "a member no shape in hand declares",
            vec!["elsewhere.owner".to_owned()],
            "1 validation error detected: Value at 'elsewhere.owner' failed to satisfy \
             constraint: Member must have length less than or equal to 256"
                .to_owned(),
        ),
    ];

    for (case, paths, expected) in rows {
        let violations: Vec<Violation> = paths
            .iter()
            .map(|path| violation(path, ViolationKind::MaxLength(256), "a value"))
            .collect();
        let stated = aws_validation_refusal_over_collections_quoting_withholding_violations(
            &Refusal::Invalid(violations),
            &[&MAP_INPUT],
            str::to_string,
            |_| None,
            |violation| violation.value.is_some(),
            |path| map_value_set_clause(path, &[&MAP_INPUT], str::to_string),
        )
        .unwrap_or_else(|| panic!("case {case:?}: expected {expected:?}, got none"));
        assert_eq!(
            stated.code, "ValidationException",
            "case {case:?}: expected the JSON protocols' refusal code, got {:?}",
            stated.code
        );
        assert_eq!(
            stated.message, expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            stated.message
        );
    }
}

/// RULE: a path that names no map entry earns no map-value clause at all, so a service
/// stating them keeps the framework's own clause everywhere else.
#[test]
fn a_path_naming_no_map_entry_earns_no_map_value_clause() {
    for (case, path) in [
        ("the map member itself", "tags"),
        ("a scalar member", "name"),
        ("a list element", "numbers.2.member"),
        ("an entry of a member no shape declares", "elsewhere.owner"),
        ("an empty path", ""),
    ] {
        let stated = map_value_set_clause(path, &[&MAP_INPUT], str::to_string);
        assert!(
            stated.is_none(),
            "case {case:?}: expected no map-value clause, got {stated:?}"
        );
    }
}

/// RULE: the two choices the caller-stating entry point takes COMPOSE — a violation at
/// a collection ELEMENT is stated at the member the caller's set names, and the value
/// half of every OTHER clause is dropped where the caller withholds it, including the
/// `null` an absent member is otherwise stated with.
///
/// The rows span what the composition generalises over: an element of a NESTED
/// collection (the member path a caller-stated set is asked for), a scalar in another
/// class, an absent required member, and the same refusal with nothing withheld.
#[test]
fn a_stated_element_set_and_a_withheld_value_compose() {
    let nested_set = element_set_requirement(&[
        requirement(ViolationKind::MaxLength(2048)),
        requirement(ViolationKind::Pattern("[a-z]+".to_owned())),
    ]);
    let refusal = Refusal::Invalid(vec![
        violation(
            "entries.1.member.recordIds.2.member",
            ViolationKind::Pattern("^[a-z]+$".to_owned()),
            "NOPE",
        ),
        violation("maxResults", ViolationKind::MaxValue("20".to_owned()), "21"),
        Violation {
            path: "entries".to_owned(),
            kind: ViolationKind::MissingRequiredMember,
            value: None,
            sensitive: false,
        },
    ]);
    // The set is asked for by the member path the clause is stated at, which is the
    // nested one a caller looks its own shapes up by.
    let element_set = |collection: &str| {
        (collection == "entries.1.member.recordIds").then(|| nested_set.clone())
    };

    let withheld = aws_validation_refusal_over_elements_stating_withholding(
        &refusal,
        crate::validation::unanchored,
        |_| true,
        element_set,
    )
    .expect("a constraint refusal is stated");
    assert_eq!(
        withheld.message,
        format!(
            "3 validation errors detected: Value at 'entries.1.member.recordIds' failed \
                 to satisfy constraint: {nested_set}; Value at 'maxResults' failed to satisfy \
                 constraint: Member must have value less than or equal to 20; Value at \
                 'entries' failed to satisfy constraint: Member must not be null"
        ),
        "expected every clause to name its member and its requirement alone, got {:?}",
        withheld.message
    );

    let quoted = aws_validation_refusal_over_elements_stating_withholding(
        &refusal,
        crate::validation::unanchored,
        |_| false,
        element_set,
    )
    .expect("a constraint refusal is stated");
    assert_eq!(
        quoted.message,
        format!(
            "3 validation errors detected: Value at 'entries.1.member.recordIds' failed \
                 to satisfy constraint: {nested_set}; Value '21' at 'maxResults' failed to \
                 satisfy constraint: Member must have value less than or equal to 20; Value \
                 null at 'entries' failed to satisfy constraint: Member must not be null"
        ),
        "expected a grouped clause to state no value while the others keep theirs, got {:?}",
        quoted.message
    );
    assert!(
        aws_validation_refusal_over_elements_stating_withholding(
            &Refusal::Unauthenticated,
            crate::validation::unanchored,
            |_| true,
            element_set,
        )
        .is_none(),
        "expected an unauthenticated caller to keep the framework's 403 wording"
    );
}

/// RULE: with no element set to read, nothing is grouped — the refusal is the one
/// [`aws_validation_refusal_with`] states, clause for clause.
#[test]
fn an_element_whose_set_is_unknown_keeps_the_ungrouped_refusal() {
    let refusal = Refusal::Invalid(vec![
        violation(
            "numbers.1.member",
            ViolationKind::Pattern(r"^[0-9]+$".to_owned()),
            "x",
        ),
        violation("name", ViolationKind::MinLength(3), "ab"),
    ]);
    let grouped = aws_validation_refusal_over_elements(&refusal, &[], str::to_string)
        .expect("a constraint refusal is stated");
    let ungrouped = aws_validation_refusal_with(&refusal, str::to_string)
        .expect("a constraint refusal is stated");
    assert_eq!(
        grouped, ungrouped,
        "expected the ungrouped refusal, got {grouped:?}"
    );
    assert!(
        aws_validation_refusal_over_elements(&Refusal::Unauthenticated, &[], str::to_string)
            .is_none(),
        "expected an unauthenticated caller to keep the framework's 403 wording"
    );
    assert!(
        aws_validation_refusal_over_elements(
            &Refusal::Invalid(Vec::new()),
            &[&INPUT],
            str::to_string
        )
        .is_none(),
        "expected no violations to state nothing"
    );
}

/// RULE: the envelope a grouped refusal is stated in is the framework's own — the same
/// count word and the same separator it renders over the same number of violations.
#[test]
fn the_envelope_is_the_frameworks_own() {
    for count in 1..=4usize {
        let clauses: Vec<String> = (0..count)
            .map(|index| format!("Value at 'member{index}' failed to satisfy constraint: X"))
            .collect();
        let violations: Vec<Violation> = clauses
            .iter()
            .enumerate()
            .map(|(index, _)| Violation {
                path: format!("member{index}"),
                kind: ViolationKind::MissingRequiredMember,
                value: None,
                sensitive: false,
            })
            .collect();
        // The framework's envelope over the same number of clauses, with its own
        // clause text swapped for the stated one so only the envelope is compared.
        let mut expected = envelope(&violations).expect("a violation renders");
        for (index, clause) in clauses.iter().enumerate() {
            expected = expected.replace(&violations[index].message(), clause);
        }
        let actual = envelope_over(&clauses).expect("a clause renders");
        assert_eq!(
            actual, expected,
            "case {count} clauses: expected {expected:?}, got {actual:?}"
        );
    }
    assert!(
        envelope_over(&[]).is_none(),
        "expected no clause to state nothing"
    );
}

/// RULE: a service that answers an error OF ITS OWN for a value one of its patterns
/// does not admit states the parameter and the pattern that value had to match, in its
/// own code; a refusal that is even partly about another constraint keeps the
/// framework's envelope.
///
/// The rows span what that generalises over: which pattern a violation carries (claimed
/// or not), which constraint class the violation is, how many violations the refusal
/// holds, and whether the rendering restates the expression or passes it through.
#[test]
fn a_claimed_patterns_refusal_names_the_parameter_and_its_pattern() {
    /// The rendering one service chooses: the expression with its one bounded field
    /// restated, which is what a service passes in.
    fn stated(pattern: &str) -> String {
        pattern.replace("[^:]+", "[a-z]+")
    }

    let rows: Vec<(&str, Refusal, Option<&str>)> = vec![
        (
            "a claimed pattern, restated",
            Refusal::Invalid(vec![violation(
                "resourceArn",
                ViolationKind::Pattern("^arn:aws:thing:[^:]+:x$".to_owned()),
                "not-an-arn",
            )]),
            Some(
                "The value supplied for parameter 'resourceArn' is not valid. resourceArn \
                     must match pattern ^arn:aws:thing:[a-z]+:x$",
            ),
        ),
        (
            "a claimed pattern the rendering leaves alone",
            Refusal::Invalid(vec![violation(
                "otherArn",
                ViolationKind::Pattern("^arn:aws:thing:x$".to_owned()),
                "x",
            )]),
            Some(
                "The value supplied for parameter 'otherArn' is not valid. otherArn must \
                     match pattern ^arn:aws:thing:x$",
            ),
        ),
        (
            "two claimed patterns: the first parameter is named",
            Refusal::Invalid(vec![
                violation(
                    "firstArn",
                    ViolationKind::Pattern("^arn:aws:thing:x$".to_owned()),
                    "x",
                ),
                violation(
                    "secondArn",
                    ViolationKind::Pattern("^arn:aws:thing:y$".to_owned()),
                    "y",
                ),
            ]),
            Some(
                "The value supplied for parameter 'firstArn' is not valid. firstArn must \
                     match pattern ^arn:aws:thing:x$",
            ),
        ),
        (
            "a pattern the service does not claim",
            Refusal::Invalid(vec![violation(
                "version",
                ViolationKind::Pattern(r"^[0-9]+$".to_owned()),
                "x",
            )]),
            None,
        ),
        (
            "a constraint that is not a pattern",
            Refusal::Invalid(vec![violation("name", ViolationKind::MinLength(3), "ab")]),
            None,
        ),
        (
            "one claimed pattern beside another constraint",
            Refusal::Invalid(vec![
                violation(
                    "resourceArn",
                    ViolationKind::Pattern("^arn:aws:thing:x$".to_owned()),
                    "x",
                ),
                violation("name", ViolationKind::MinLength(3), "ab"),
            ]),
            None,
        ),
        ("no violations at all", Refusal::Invalid(Vec::new()), None),
        ("an unauthenticated caller", Refusal::Unauthenticated, None),
    ];

    for (case, refusal, expected) in &rows {
        let answered = parameter_pattern_refusal(
            refusal,
            "InvalidParameterValueException",
            |pattern| pattern.starts_with("^arn:aws:thing:"),
            stated,
        );
        match expected {
            Some(message) => {
                let stated = answered
                    .unwrap_or_else(|| panic!("case {case:?}: expected a stated refusal"));
                assert_eq!(
                    stated.code, "InvalidParameterValueException",
                    "case {case:?}: expected the service's own code, got {:?}",
                    stated.code
                );
                assert_eq!(
                    stated.message, *message,
                    "case {case:?}: expected {message:?}, got {:?}",
                    stated.message
                );
            }
            None => assert!(
                answered.is_none(),
                "case {case:?}: expected the framework's own wording, got {answered:?}"
            ),
        }
    }
}

/// RULE: a member path is spelled the way the API addresses the parameter — a
/// collection element as a zero-based bracket index on the member that holds it, every
/// other segment as the walk spelled it.
///
/// The rows span what the spelling generalises over: depth, how many collections one
/// path steps through, where in the path the element sits, and a position that is not an
/// element step at all.
#[test]
fn a_member_path_is_spelled_the_way_the_api_addresses_it() {
    // (case, the walk's path, the parameter the API names)
    let rows = [
        ("a top-level member", "semanticVersion", "semanticVersion"),
        (
            "a member of a structure member",
            "imageTestsConfiguration.timeoutMinutes",
            "imageTestsConfiguration.timeoutMinutes",
        ),
        (
            "a member inside a list element",
            "distributions.1.member.amiDistributionConfiguration.name",
            "distributions[0].amiDistributionConfiguration.name",
        ),
        (
            "a later element of a list",
            "blockDeviceMappings.4.member.ebs.volumeSize",
            "blockDeviceMappings[3].ebs.volumeSize",
        ),
        (
            "a scalar element of a list",
            "supportedOsVersions.2.member",
            "supportedOsVersions[1]",
        ),
        (
            "an element inside an element",
            "distributions.1.member.launchTemplateConfigurations.2.member.accountId",
            "distributions[0].launchTemplateConfigurations[1].accountId",
        ),
        ("a map entry's value", "amiTags.owner.member", "amiTags.owner"),
        (
            "a member whose name is a number but no element step",
            "filters.1",
            "filters.1",
        ),
    ];

    for (case, path, expected) in rows {
        let actual = api_parameter_path(path);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the parameter {expected:?}, got {actual:?}"
        );
    }
}

/// RULE: one sentence states every parameter refusal — the parameter (or the
/// combination), then the requirement its value had to satisfy — and the requirement
/// clause names the member and what the model admits.
///
/// The rows span the constraint classes a requirement is stated for and the two forms of
/// the sentence.
#[test]
fn a_parameter_refusal_states_the_parameter_and_its_requirement() {
    // (case, the sentence, what it must read)
    let enum_values = [
        "Self".to_owned(),
        "Shared".to_owned(),
        "Amazon".to_owned(),
    ];
    let rows = [
        (
            "a pattern",
            parameter_value_mismatch(
                "semanticVersion",
                &must_match_pattern("semanticVersion", r"^[0-9]+\.[0-9]+\.[0-9]+$"),
            ),
            "The value supplied for parameter 'semanticVersion' is not valid. \
                 semanticVersion must match pattern ^[0-9]+\\.[0-9]+\\.[0-9]+$",
        ),
        (
            "a pattern whose expression is not stated",
            parameter_value_mismatch(
                "distributionConfigurationArn",
                &pattern_requirement_unstated("distributionConfigurationArn"),
            ),
            "The value supplied for parameter 'distributionConfigurationArn' is not \
                 valid. distributionConfigurationArn does not match the required pattern",
        ),
        (
            "an upper bound",
            parameter_value_mismatch(
                "imageTestsConfiguration.timeoutMinutes",
                &must_be_at_most("imageTestsConfiguration.timeoutMinutes", "1440"),
            ),
            "The value supplied for parameter 'imageTestsConfiguration.timeoutMinutes' \
                 is not valid. imageTestsConfiguration.timeoutMinutes must be smaller than \
                 or equal to 1440",
        ),
        (
            "a lower bound",
            parameter_value_mismatch("maxResults", &must_be_at_least("maxResults", "1")),
            "The value supplied for parameter 'maxResults' is not valid. maxResults \
                 must be greater than or equal to 1",
        ),
        (
            "an enumerated value set",
            parameter_value_mismatch("owner", &must_be_one_of("owner", &enum_values)),
            "The value supplied for parameter 'owner' is not valid. owner must be one \
                 of ['Self', 'Shared', 'Amazon']",
        ),
        (
            "a requirement over two members together",
            parameters_value_mismatch(
                &["data", "uri"],
                "You must specify either data or a uri.",
            ),
            "The value supplied for parameter 'data' and 'uri' is not valid. You must \
                 specify either data or a uri.",
        ),
        (
            "a requirement over three members together",
            parameters_value_mismatch(&["a", "b", "c"], "Pick one."),
            "The value supplied for parameter 'a', 'b' and 'c' is not valid. Pick one.",
        ),
    ];

    for (case, stated, expected) in &rows {
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }

    // The other rendering: a value no constraint of the request placed, refused because a
    // lookup of the resource it names answered that the account holds none, names the
    // parameter BARE and introduces the requirement with a colon. The member is still the
    // only variable part, and the value is still withheld.
    let lookup_rows = [
        (
            "a resource a lookup placed",
            invalid_parameter_value(
                "instanceProfileName",
                "The provided instance profile does not exist.",
            ),
            "Invalid parameter value for instanceProfileName: The provided instance \
             profile does not exist.",
        ),
        (
            "the same rendering in another member",
            invalid_parameter_value("roleName", "The provided role does not exist."),
            "Invalid parameter value for roleName: The provided role does not exist.",
        ),
    ];
    for (case, stated, expected) in &lookup_rows {
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }

    // The pattern sentence a service states through the whole-refusal entry point and
    // the one built from the clauses are the SAME sentence.
    let composed = parameter_value_mismatch("arn", &must_match_pattern("arn", "^arn:"));
    let stated = parameter_pattern_mismatch("arn", "^arn:");
    assert_eq!(
        stated, composed,
        "case \"one sentence for one requirement\": expected {composed:?}, got {stated:?}"
    );
}

/// RULE: the walk's own summary of a BLOB it length-checked (`<n> bytes`) is read as that
/// summary whatever count it names, and a caller's own string that merely READS like one is
/// not — told apart by the clause: `@length` is the only constraint a blob can break, and the
/// value a clause is about is a value that broke the bound the clause states, so text
/// satisfying that bound is the walk's summary and not the value.
///
/// The rows span what that generalises over: the size summarised (zero, one short of a floor,
/// one past a ceiling, far past it), which bound was broken, and the strings of the same shape
/// that a caller really could have sent — at a bound their own width breaks, and at a
/// constraint class no blob can break.
#[test]
fn a_blobs_summary_is_read_as_one_whatever_count_it_names() {
    // (case, the constraint the clause states, the text the walk stored, the count read)
    let rows: [(&str, ViolationKind, &str, Option<usize>); 10] = [
        (
            "an empty blob below its floor",
            ViolationKind::MinLength(1),
            "0 bytes",
            Some(0),
        ),
        (
            "a blob below a floor its summary's own width satisfies",
            ViolationKind::MinLength(7),
            "6 bytes",
            Some(6),
        ),
        (
            "a blob below a floor wider than its summary",
            ViolationKind::MinLength(16),
            "15 bytes",
            Some(15),
        ),
        (
            "a blob one byte past its ceiling",
            ViolationKind::MaxLength(6144),
            "6145 bytes",
            Some(6145),
        ),
        (
            "a blob far past its ceiling",
            ViolationKind::MaxLength(1024),
            "1048576 bytes",
            Some(1_048_576),
        ),
        (
            // The caller's own text: seven characters, which is what broke a ceiling of
            // four, and it names a count no larger than that width.
            "a string past a ceiling below its own width",
            ViolationKind::MaxLength(4),
            "0 bytes",
            None,
        ),
        (
            "another string past a ceiling below its own width",
            ViolationKind::MaxLength(6),
            "5 bytes",
            None,
        ),
        (
            "a string below a floor above its own width",
            ViolationKind::MinLength(19),
            "0 bytes",
            None,
        ),
        (
            // No blob reaches an expression at all, so this is a caller's string.
            "a string outside the expression its shape declares",
            ViolationKind::Pattern(r"[\w]+".to_owned()),
            "6145 bytes",
            None,
        ),
        (
            "a collection's summary, which is not a blob's",
            ViolationKind::MaxLength(10),
            "11 items",
            None,
        ),
    ];

    for (case, kind, stored, expected) in rows {
        let held = violation("member", kind, stored);
        let actual = stated_blob_byte_count(&held);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }

    // A member that was ABSENT carries no text at all, so no summary is read for it.
    let absent = Violation {
        path: "member".to_owned(),
        kind: ViolationKind::MissingRequiredMember,
        value: None,
        sensitive: false,
    };
    assert_eq!(
        stated_blob_byte_count(&absent),
        None,
        "case \"an absent member\": expected no summary, got {:?}",
        stated_blob_byte_count(&absent)
    );

    // The reading that holds the TEXT alone keeps its own discipline: it can only take a
    // count exceeding the text stating it, which is why a clause is read with the bound
    // beside it.
    assert_eq!(
        (blob_byte_count("0 bytes"), blob_byte_count("6145 bytes")),
        (None, Some(6145)),
        "case \"the text-only reading\": expected the count exceeding its own text alone"
    );
}
