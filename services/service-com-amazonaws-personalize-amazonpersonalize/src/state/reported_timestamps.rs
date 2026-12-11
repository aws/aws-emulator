// SPDX-License-Identifier: CC0-1.0

//! The resolution this service reports a modelled timestamp at.
//!
//! RULE: every `Date` member of this service's outputs is an epoch-seconds timestamp with
//! no format override, and such a value is reported at no finer than millisecond
//! resolution — so the sub-millisecond remainder of whatever instant the host clock handed
//! out is not part of the value.
//!
//! These are the rows of the helper every output builder funnels through
//! ([`super::timestamp_of`]); the same rule over the wire, through each `Describe*` and
//! `List*` that reports a timestamp, is `tests/all/list_schemas.rs`.

use std::time::{Duration, SystemTime};

use super::timestamp_of;

/// The most fractional digits an epoch-seconds timestamp of this service may carry: the
/// three of a millisecond.
const MAX_FRACTIONAL_DIGITS: usize = 3;

/// The number of fractional digits `rendered` spells, trailing zeros ignored.
fn fractional_digits(rendered: &str, case: &str) -> usize {
    assert!(
        !rendered.contains(['e', 'E']),
        "case {case:?}: expected a plain decimal epoch-seconds number, got {rendered:?}"
    );
    rendered
        .split_once('.')
        .map_or(0, |(_, fraction)| fraction.trim_end_matches('0').len())
}

/// `timestamp_of` floors the instant to the millisecond, whatever remainder the clock
/// handed out, and the value it builds renders as epoch seconds with at most the three
/// fractional digits of a millisecond.
#[test]
fn a_reported_timestamp_drops_the_sub_millisecond_remainder_of_its_instant() {
    // The remainders span the class: none at all, a single nanosecond, either side of one
    // millisecond, a microsecond-resolution remainder (what the host clock actually hands
    // out), and the largest remainder a second can hold.
    let remainders: &[(&str, u32)] = &[
        ("a whole second", 0),
        ("one nanosecond", 1),
        ("just under a millisecond", 999_999),
        ("exactly one millisecond", 1_000_000),
        ("just over a millisecond", 1_000_001),
        ("a microsecond-resolution remainder", 457_174_800),
        ("the largest sub-second remainder", 999_999_999),
    ];
    // The whole seconds span the epoch itself, a recent instant and a far future one, so
    // the flooring cannot depend on the magnitude of the value.
    for whole_seconds in [0_u64, 1_700_000_000, 1_796_923_903, 4_102_444_800] {
        for (case, nanos) in remainders {
            let case = format!("{case} at {whole_seconds}s");
            let reported =
                timestamp_of(SystemTime::UNIX_EPOCH + Duration::new(whole_seconds, *nanos));
            let expected_nanos = nanos / 1_000_000 * 1_000_000;
            assert_eq!(
                (reported.secs(), reported.subsec_nanos()),
                (
                    i64::try_from(whole_seconds).expect("the case's instant fits an i64"),
                    expected_nanos
                ),
                "case {case:?}: expected the instant floored to the millisecond, got {reported:?}"
            );
            let rendered = reported
                .fmt(::aws_smithy_types::date_time::Format::EpochSeconds)
                .expect("an epoch-seconds timestamp renders");
            let digits = fractional_digits(&rendered, &case);
            assert!(
                digits <= MAX_FRACTIONAL_DIGITS,
                "case {case:?}: expected at most {MAX_FRACTIONAL_DIGITS} fractional digits, got \
                 {digits} in {rendered:?}"
            );
        }
    }
}

/// An instant whose remainder is below a millisecond is reported as the whole second it
/// falls in, never rounded up into the next one.
#[test]
fn a_timestamp_before_the_epochs_first_millisecond_reports_the_whole_second() {
    let within_the_first_millisecond =
        timestamp_of(SystemTime::UNIX_EPOCH + Duration::new(1_234, 999_999));
    assert_eq!(
        (
            within_the_first_millisecond.secs(),
            within_the_first_millisecond.subsec_nanos()
        ),
        (1_234, 0),
        "case \"a remainder under one millisecond\": expected the whole second, got \
         {within_the_first_millisecond:?}"
    );
}
