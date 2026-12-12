// SPDX-License-Identifier: CC0-1.0

//! Three things decided without a destination to deliver to: WHEN a buffer is flushed
//! ([`delivery_window`] and [`flush_turn_at_or_after`]), and the text accounting a
//! client-supplied `MetadataExtractionQuery` has to pass before any engine sees it — what
//! [`admissible_program`] admits, and what it refuses so that the memory and step bound
//! that function documents actually holds.

use std::time::Duration;

use super::{
    admissible_program, delivery_window, flush_turn_at_or_after, hadoop_snappy, snappy,
    transformed_delivery_window, BufferingHints, BYTES_PER_MIB, DEFAULT_BUFFER_INTERVAL,
    DEFAULT_BUFFER_SIZE_IN_MIB, FULL_BUFFER_DELIVERY_SPAN, MAX_PROGRAM_CONSTRUCTIONS,
    MAX_PROGRAM_ITERATIONS, SNAPPY_STREAM_BLOCK_BYTES, SNAPPY_STREAM_MAGIC,
    TRANSFORMED_BUFFER_DELIVERY_SPAN,
};

/// RULE: the window a buffer is held for is the `IntervalInSeconds` its hints ask for, to
/// the second and anywhere across that member's published range — the documented default
/// where the configuration names no interval — down to the span a buffer that has reached
/// its size is delivered in, which is also the floor the shortest interval the member
/// admits gets. A buffer holding at least `SizeInMBs` is due in the delivery span whatever
/// interval was asked for, because the first of the two conditions satisfied is what
/// flushes a buffer.
#[test]
fn the_window_is_the_interval_the_hints_ask_for() {
    // (case, the interval the hints ask for in seconds, the bytes the buffer holds, the
    // window the rule gives it). The rows span what the rule generalises over: no hints
    // at all, an interval at each end of the modelled `@range` 0..900 and values across
    // it — seconds, tens of seconds and minutes — and a buffer at and past the size
    // threshold.
    let full = DEFAULT_BUFFER_SIZE_IN_MIB * BYTES_PER_MIB;
    let rows: Vec<(&str, Option<i32>, usize, Duration)> = vec![
        (
            "no hints at all: the documented default interval",
            None,
            1,
            DEFAULT_BUFFER_INTERVAL,
        ),
        (
            "the shortest interval the member admits, floored at the delivery span",
            Some(0),
            1,
            FULL_BUFFER_DELIVERY_SPAN,
        ),
        ("one second", Some(1), 1, Duration::from_secs(1)),
        ("three seconds", Some(3), 1, Duration::from_secs(3)),
        ("ten seconds", Some(10), 1, Duration::from_secs(10)),
        ("half a minute", Some(30), 1, Duration::from_secs(30)),
        ("a minute", Some(60), 1, Duration::from_secs(60)),
        (
            "the documented default interval stated explicitly",
            Some(300),
            1,
            DEFAULT_BUFFER_INTERVAL,
        ),
        (
            "the longest interval the member admits",
            Some(900),
            1,
            Duration::from_secs(900),
        ),
        (
            "a buffer at the size threshold, inside the longest interval",
            Some(900),
            full,
            FULL_BUFFER_DELIVERY_SPAN,
        ),
        (
            "a buffer past the size threshold, inside a minute",
            Some(60),
            full + 1,
            FULL_BUFFER_DELIVERY_SPAN,
        ),
    ];

    for (case, interval, buffered, expected) in rows {
        let hints = interval.map(|interval_in_seconds| BufferingHints {
            size_in_m_bs: None,
            interval_in_seconds: Some(interval_in_seconds),
        });
        let window = delivery_window(hints.as_ref(), buffered);
        assert_eq!(
            window, expected,
            "case {case:?}: expected the window {expected:?}, got {window:?}"
        );
        assert!(
            window >= FULL_BUFFER_DELIVERY_SPAN,
            "case {case:?}: no window is shorter than the delivery span, got {window:?}"
        );
    }
}

/// RULE: a buffer the destination's data processing is going to hand to a Lambda function
/// has the TRANSFORMATION's buffering conditions in force beside the destination's own, and
/// the first condition satisfied is what flushes it — so its window is the shortest of the
/// interval the destination asked for, the interval the processor asked for and the span
/// this emulator chooses for a buffer it is going to transform, floored at the delivery
/// span.
#[test]
fn a_transformed_buffer_is_held_for_the_shortest_condition_in_force() {
    // (case, the destination's interval in seconds, the processor's
    // `BufferIntervalInSeconds` value, the window the rule gives it). The rows span what
    // the rule generalises over: a destination interval at each end of the modelled
    // `@range` 0..900 and values across it, a processor naming no interval (its documented
    // default of 60) and ones naming intervals above and below the chosen span, and the
    // case where the destination's own interval is the shortest condition of the three.
    let rows: Vec<(&str, Option<i32>, Option<&str>, Duration)> = vec![
        (
            "no hints and no processor interval: the chosen span",
            None,
            None,
            TRANSFORMED_BUFFER_DELIVERY_SPAN,
        ),
        (
            "the shortest interval the member admits, floored at the delivery span",
            Some(0),
            None,
            FULL_BUFFER_DELIVERY_SPAN,
        ),
        (
            "a destination interval of one second, which is shorter than the span",
            Some(1),
            None,
            Duration::from_secs(1),
        ),
        (
            "a destination interval of a minute",
            Some(60),
            Some("60"),
            TRANSFORMED_BUFFER_DELIVERY_SPAN,
        ),
        (
            "the documented default interval stated explicitly",
            Some(300),
            Some("300"),
            TRANSFORMED_BUFFER_DELIVERY_SPAN,
        ),
        (
            "the longest interval either side admits",
            Some(900),
            Some("900"),
            TRANSFORMED_BUFFER_DELIVERY_SPAN,
        ),
        (
            "a processor interval shorter than the chosen span",
            Some(900),
            Some("1"),
            Duration::from_secs(1),
        ),
        (
            "a processor interval of zero, floored at the delivery span",
            Some(60),
            Some("0"),
            FULL_BUFFER_DELIVERY_SPAN,
        ),
        (
            "a processor parameter that is no number at all: its documented default",
            Some(900),
            Some("soon"),
            TRANSFORMED_BUFFER_DELIVERY_SPAN,
        ),
    ];

    for (case, interval, processor_interval, expected) in rows {
        let hints = interval.map(|interval_in_seconds| BufferingHints {
            size_in_m_bs: None,
            interval_in_seconds: Some(interval_in_seconds),
        });
        let transform = super::lambda_processor::LambdaTransform::of(Some(
            &processing_configuration(processor_interval),
        ))
        .expect("the configuration names a function");
        let window = transformed_delivery_window(hints.as_ref(), 1, &transform);
        assert_eq!(
            window, expected,
            "case {case:?}: expected the window {expected:?}, got {window:?}"
        );
        assert!(
            window >= FULL_BUFFER_DELIVERY_SPAN,
            "case {case:?}: no window is shorter than the delivery span, got {window:?}"
        );
        // The transformation never LENGTHENS the wait its destination asked for.
        assert!(
            window <= delivery_window(hints.as_ref(), 1),
            "case {case:?}: a transformed buffer is never held longer than its \
                 destination's own window, got {window:?}"
        );
    }
}

/// An enabled `ProcessingConfiguration` naming a Lambda function, carrying
/// `BufferIntervalInSeconds` where `processor_interval` states one.
fn processing_configuration(
    processor_interval: Option<&str>,
) -> crate::ops::types::ProcessingConfiguration {
    let mut parameters = vec![crate::ops::types::ProcessorParameter {
        parameter_name: crate::state::LAMBDA_ARN_PARAMETER.to_string(),
        parameter_value: "arn:aws:lambda:us-east-1:000000000000:function:transform"
            .to_string(),
    }];
    if let Some(interval) = processor_interval {
        parameters.push(crate::ops::types::ProcessorParameter {
            parameter_name: crate::state::BUFFER_INTERVAL_PARAMETER.to_string(),
            parameter_value: interval.to_string(),
        });
    }
    crate::ops::types::ProcessingConfiguration {
        enabled: Some(true),
        processors: Some(vec![crate::ops::types::Processor {
            r#type: crate::state::LAMBDA_PROCESSOR_TYPE.to_string(),
            parameters: Some(parameters),
        }]),
    }
}

/// RULE: a destination's flush cadence TURNS on its stream's own clock, every window from
/// the anchor, so the turn a buffer is flushed on is the first one at or after the instant
/// that buffer may be delivered — an instant already ON a turn being that turn itself,
/// which is what makes the cadence independent of where in it a record arrived, and an
/// instant the cadence has not begun by being answered with its first turn.
#[test]
fn a_flush_turn_is_the_first_one_at_or_after_the_instant_it_is_wanted() {
    let anchor = ::std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let period = Duration::from_secs(60);
    // (case, how far past the anchor the buffer may be delivered, the turn the rule gives
    // it as a span past the anchor). The rows span what the rule generalises over: the
    // anchor itself, a fraction of one period, each side of a turn, a turn exactly, and
    // several periods out — beside an instant BEFORE the anchor, which no turn precedes.
    let rows: Vec<(&str, Duration, Duration)> = vec![
        ("the anchor itself", Duration::ZERO, Duration::ZERO),
        (
            "a moment into the first period",
            Duration::from_millis(1),
            period,
        ),
        ("halfway through a period", Duration::from_secs(30), period),
        (
            "just short of a turn",
            Duration::from_millis(59_999),
            period,
        ),
        ("a turn exactly", period, period),
        (
            "just past a turn",
            period + Duration::from_millis(1),
            period * 2,
        ),
        (
            "several periods and a bit out",
            period * 7 + Duration::from_secs(5),
            period * 8,
        ),
    ];

    for (case, past_the_anchor, expected) in rows {
        let turn = flush_turn_at_or_after(anchor, period, anchor + past_the_anchor);
        assert_eq!(
            turn,
            anchor + expected,
            "case {case:?}: expected the turn {expected:?} past the anchor, got \
                 {:?} past it",
            turn.duration_since(anchor)
        );
    }
    // An instant the cadence has not begun by is answered with its first turn, the anchor
    // itself: no turn precedes a cadence.
    let before = anchor - Duration::from_secs(1);
    let turn = flush_turn_at_or_after(anchor, period, before);
    assert_eq!(
        turn, anchor,
        "case \"an instant before the anchor\": expected the anchor itself, got {turn:?}"
    );
}

#[test]
fn a_program_that_reads_a_partition_key_out_of_a_record_is_admitted() {
    // The forms a metadata-extraction query needs: an object construction over a path,
    // a nested path, the alternative operator, and each comparison — none of
    // which can hand the engine more than the record it was given.
    for program in [
        "{dept:.dept}",
        "{dept:.dept,region:.region}",
        "{customer:.customer.id}",
        "{dept:(.dept // \"unknown\")}",
        "{dept:(.a[0] // .b[\"k\"] // .c[1:2])}",
        "{dept:(if .a == .b then .a else .b end)}",
        "{dept:(if .a != .b then .a else .b end)}",
        "{dept:(if .a <= .b then .a else .b end)}",
        "{dept:(if .a >= .b then .a else .b end)}",
        "{dept:(try .dept catch .other)}",
        "# a comment\n{dept:.dept}",
    ] {
        assert_eq!(
            admissible_program(program),
            Ok(()),
            "case {program:?}: a program that only reads the record must be admitted"
        );
    }
}

#[test]
fn a_program_that_can_grow_a_value_past_the_documented_bound_is_refused() {
    // (the program, the refusal it must earn). Every row is a way of handing the engine
    // a value, or a walk, larger than the accounting charges for: the four growing
    // operators, every assignment form (which embeds a value into a field of itself and
    // chains), a construction hidden behind a keyword where an index-or-construction
    // heuristic would miss it, and punctuation this accounting was never taught.
    for (program, refusal) in [
        ("{dept:(.a + .b)}", "it carries an operator that grows a value"),
        ("{dept:(.a * 2)}", "it carries an operator that grows a value"),
        ("{dept:(.a - .b)}", "it carries an operator that grows a value"),
        (
            "{dept:(.a / \",\")}",
            "it carries an operator that grows a value",
        ),
        ("{dept:.a} | .b /", "it carries an operator that grows a value"),
        ("{dept:.a} | .b = .", "it assigns into a value"),
        ("{dept:.a} | .b |= .", "it assigns into a value"),
        ("{dept:.a} | .b //= .", "it assigns into a value"),
        ("{dept:.a} | .b =", "it assigns into a value"),
        (
            "[if . then [.,.] else . end,.]",
            "it constructs more containers than this emulator runs",
        ),
        (
            "{dept:(.a @base64)}",
            "it carries a construct this emulator does not run",
        ),
        (
            "{dept:(.a; .b)}",
            "it carries a construct this emulator does not run",
        ),
        ("{dept:(.a % 2)}", "it carries a construct this emulator does not run"),
        ("def f: f; f", "it defines a function"),
        (
            "{dept:(reduce .items[] as $i ([]; $i))}",
            "it loops over a value",
        ),
        // A BINDING re-applies what follows it once per output of what precedes it, so
        // over an iterated path it is a loop under another spelling — and nesting two
        // of them multiplies that per level, which is how a handful of tokens builds a
        // value the straight-line accounting never charged for.
        (". as $record | {dept:$record.dept}", "it loops over a value"),
        (".items[] as $i | {dept:$i}", "it loops over a value"),
        (
            "[.items[] as $i | .items[] as $j | [$i,$j]]",
            "it loops over a value",
        ),
    ] {
        assert_eq!(
            admissible_program(program),
            Err(refusal),
            "case {program:?}: expected the program to be refused as {refusal:?}"
        );
    }
}

#[test]
fn one_construction_is_admitted_whatever_precedes_it() {
    // The construction CAP is what bounds the value a run can build, so the count has
    // to be the one the engine reads: a single array construction is admitted whether
    // it opens the program, follows a keyword, or follows a pipe — and a second one is
    // refused in each of those positions.
    assert_eq!(
        MAX_PROGRAM_CONSTRUCTIONS, 1,
        "these rows are written for a cap of one construction"
    );
    for one in ["[.,.]", "if . then [.,.] else . end", ". | [.,.]"] {
        assert_eq!(
            admissible_program(one),
            Ok(()),
            "case {one:?}: one construction is inside the cap"
        );
    }
    for two in [
        "[[.,.],.]",
        "[if . then [.,.] else . end,.]",
        ". | [.,.] | [.,.]",
        "{a:[.,.]}",
        // A keyword a STRING LITERAL ends is still a keyword, so the construction
        // after it is still a construction: the word is flushed before the literal is
        // entered, and `then"x"else` is two keywords rather than one identifier.
        "[if .a then\"x\"else[.,.,.,.] end,.]",
        // The same where a COMMENT ends the word, which runs to the end of its line.
        "[if .a then # chosen\n[.,.,.,.] else . end,.]",
        "[try\"a\"catch[.,.],.]",
    ] {
        assert_eq!(
            admissible_program(two),
            Err("it constructs more containers than this emulator runs"),
            "case {two:?}: a second construction is past the cap"
        );
    }
}

/// RULE: a word is read as the word it is whatever ENDS it — an operator, a string
/// literal or a comment — so neither can hide a refused word by merging it with the
/// characters that follow.
#[test]
fn a_word_a_string_or_a_comment_ends_is_still_that_word() {
    // (the program, the refusal the word in it earns)
    for (program, refusal) in [
        ("def\"x\"f: .; f", "it defines a function"),
        ("def# a comment\nf: .; f", "it defines a function"),
        ("reduce\"x\" .items[] as $i (.; $i)", "it loops over a value"),
        ("foreach# a comment\n.items[] as $i (.; $i)", "it loops over a value"),
    ] {
        assert_eq!(
            admissible_program(program),
            Err(refusal),
            "case {program:?}: expected the program to be refused as {refusal:?}"
        );
    }
}

/// RULE: a GENERATOR hands the engine many outputs and a pipe re-applies everything
/// after it once per output, so ONE is admitted and a second — or jq's recursive
/// descent, whose outputs are the record's own sub-values at every depth — is refused.
#[test]
fn more_than_one_generator_is_refused() {
    assert_eq!(
        MAX_PROGRAM_ITERATIONS, 1,
        "these rows are written for a cap of one iteration"
    );
    // One iteration, in each position a query needs it, with the index and the slice
    // beside it: only the EMPTY bracket pair is a generator.
    for one in [
        "{dept:.items[]}",
        "[.items[]]",
        ".items[] | {dept:.dept}",
        "{dept:(.a[0] // .b[\"k\"] // .c[1:2])}",
        // Whitespace inside the brackets reads nothing, so this is the same iteration
        // and is admitted as the one this program is allowed.
        "{dept:.items[ ]}",
        // And so does a COMMENT, which jq runs to the end of its line: the brackets
        // hold nothing either way.
        "{dept:.items[ # which\n ]}",
        // A `,` SEPARATING the elements of a construction is not a generator: it is
        // what an object of several partition keys, and an array of several elements,
        // are written with.
        "{dept:.dept,region:.region,year:.year}",
        "[.a,.b,.c]",
    ] {
        assert_eq!(
            admissible_program(one),
            Ok(()),
            "case {one:?}: one generator is inside the cap"
        );
    }
    // (the program, the refusal it must earn). Two iterations MULTIPLY: the engine
    // evaluates what follows once per output of what precedes, so the value built is the
    // product of the two lists' lengths whatever the token count says.
    for (program, refusal) in [
        (
            ".a[] | .b[]",
            "it iterates over a value more than this emulator runs",
        ),
        (
            "[.a[] | .b[]]",
            "it iterates over a value more than this emulator runs",
        ),
        (
            "{dept:(.a[].b[])}",
            "it iterates over a value more than this emulator runs",
        ),
        (
            "{dept:(.a[ ] | .b[\t])}",
            "it iterates over a value more than this emulator runs",
        ),
        // A COMMENT inside the brackets is whitespace to the engine too, so a program
        // hiding its second iteration behind one is still two generators.
        (
            ".a[] | .b[ # c\n ]",
            "it iterates over a value more than this emulator runs",
        ),
        (
            "[.a[] | .b[ # c\n ]]",
            "it iterates over a value more than this emulator runs",
        ),
        // jq's own two-value generator: a `,` outside a container construction. A chain
        // of such groups multiplies per link, which is how a handful of tokens makes the
        // engine materialise far more than the record it started from.
        ("(.,.)|(.,.)|(.,.)", "it generates more than one value"),
        ("[(.,.)|(.,.)]", "it generates more than one value"),
        (".a,.b", "it generates more than one value"),
        ("{dept:(.a,.b)}", "it generates more than one value"),
        // Including one hidden in an INDEX bracket, where two keys yield two values.
        ("{dept:.a[0,1]}", "it generates more than one value"),
        ("[..]", "it descends recursively through a value"),
        (
            "{dept:(.. | .id)}",
            "it descends recursively through a value",
        ),
    ] {
        assert_eq!(
            admissible_program(program),
            Err(refusal),
            "case {program:?}: expected the program to be refused as {refusal:?}"
        );
    }
}

/// RULE: the two `CompressionFormat` values that compress with Snappy write the same
/// codec's blocks in different CONTAINERS — the framed stream for `Snappy`, Hadoop's
/// block framing for `HADOOP_SNAPPY` — so a reader of either container gets the bytes
/// back exactly, whatever the body's size relative to the container's block.
#[test]
fn a_snappy_object_carries_its_bodys_bytes_in_the_container_the_format_names() {
    // (case, the body's length in bytes): empty, a body well inside one block, one
    // exactly at the block boundary, and bodies that need a second and a third block.
    for (case, length) in [
        ("an empty body", 0usize),
        ("a body inside one block", 17),
        ("a body of exactly one block", SNAPPY_STREAM_BLOCK_BYTES),
        (
            "a body one byte past the block",
            SNAPPY_STREAM_BLOCK_BYTES + 1,
        ),
        (
            "a body of three blocks",
            SNAPPY_STREAM_BLOCK_BYTES * 2 + 100,
        ),
    ] {
        // Bytes that do not all compress to one run, so a block's compressed length is a
        // value the container really has to carry.
        let body: Vec<u8> = (0..length)
            .map(|at| u8::try_from(at % 251).unwrap_or_default())
            .collect();

        let framed = snappy(&body).unwrap_or_else(|| panic!("case {case:?}: Snappy encodes"));
        assert!(
            framed.starts_with(SNAPPY_STREAM_MAGIC),
            "case {case:?}: a Snappy stream opens with the container's magic, got {:?}",
            &framed[..framed.len().min(SNAPPY_STREAM_MAGIC.len())]
        );
        assert_eq!(
            read_snappy_stream(&framed),
            body,
            "case {case:?}: the framed container holds the body's own bytes"
        );

        let hadoop = hadoop_snappy(&body)
            .unwrap_or_else(|| panic!("case {case:?}: HADOOP_SNAPPY encodes"));
        assert_ne!(
            hadoop.get(..SNAPPY_STREAM_MAGIC.len()),
            Some(SNAPPY_STREAM_MAGIC),
            "case {case:?}: the Hadoop container is not the framed one"
        );
        let read = ::snap::raw::Decoder::new()
            .decompress_vec(&hadoop[8..])
            .unwrap_or_else(|error| panic!("case {case:?}: the Hadoop block decodes: {error}"));
        assert_eq!(
            read, body,
            "case {case:?}: the Hadoop container holds the body's own bytes"
        );
    }
}

/// The bytes a framed Snappy stream carries: past the magic and the two version counts,
/// each block is its compressed length as a 32-bit big-endian count followed by raw
/// Snappy, decoded with the maintained decoder.
fn read_snappy_stream(framed: &[u8]) -> Vec<u8> {
    let mut rest = &framed[SNAPPY_STREAM_MAGIC.len() + 8..];
    let mut read = Vec::new();
    while !rest.is_empty() {
        let (length, blocks) = rest.split_at(4);
        let length = usize::try_from(u32::from_be_bytes(
            length.try_into().expect("a length field is four bytes"),
        ))
        .expect("a block length fits this platform's addresses");
        let (block, after) = blocks.split_at(length);
        read.extend_from_slice(
            &::snap::raw::Decoder::new()
                .decompress_vec(block)
                .expect("a block of the stream decodes"),
        );
        rest = after;
    }
    read
}
