// SPDX-License-Identifier: CC0-1.0

//! The rules this module derives rather than stores, each over a SET of inputs: which
//! of a queue's records each receive path serves, where in the stream delivery begins, and which
//! receipt handles a queue can act on — a value it holds no record under resolves on NO path,
//! whatever it is written like, and the entry carrying it is reported in the sentence the FORM of
//! the value selects ([`unresolvable_receipt_handle_message`]), whichever batch of the surface
//! reports it, while a handle this queue
//! DID issue whose record has left flight earns the other sentence a visibility update states
//! ([`RECORD_NOT_AVAILABLE_FOR_VISIBILITY_MESSAGE`]). The same
//! wording is pinned on the wire — through real requests, over every batch operation and every
//! shape of value — in the queue suites.

use super::*;

/// An instant to anchor the cases on, far enough from the epoch that subtracting a window
/// from it is representable.
fn anchor() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_700_000_000)
}

/// One stored queue with no record drawn yet, configured as `position` says.
fn queue(position: &str, at: Option<SystemTime>, max_receive_count: Option<i32>) -> Queue {
    Queue {
        name: "q".to_string(),
        region: DEFAULT_REGION.to_string(),
        arn: queue_arn(DEFAULT_REGION, "q", anchor()),
        created_at: anchor(),
        active_at: anchor(),
        updating_until: None,
        deleted_at: None,
        stream_arn: stream_arn(DEFAULT_REGION, "s"),
        stream_created_at: anchor(),
        starting_position_type: position.to_string(),
        starting_position_at: at,
        visibility_timeout_seconds: DEFAULT_VISIBILITY_TIMEOUT_SECONDS,
        max_receive_count,
        tags: HashMap::new(),
        cursor: ::std::collections::BTreeMap::new(),
        tracked: Vec::new(),
        issued_handles: ::std::collections::VecDeque::new(),
    }
}

/// One drawn record of that queue, received `receive_count` times and visible again at
/// `visible_at`.
fn delivery(receive_count: i32, visible_at: SystemTime) -> QueueDelivery {
    QueueDelivery {
        record_id: "r".to_string(),
        shard_id: "shardId-000000000000".to_string(),
        sequence_number: "1".to_string(),
        partition_key: Some("pk".to_string()),
        data: b"payload".to_vec(),
        arrived_at: anchor(),
        first_received_at: Some(anchor()),
        receive_count,
        receipt_handle: Some("handle".to_string()),
        visible_at,
        delivered_at: Some(anchor()),
        issued_on: Some(QueueRecordPath::Queue),
        deliveries: 1,
    }
}

/// One row of the table below: the case, the queue's `MaxReceiveCount`, the record's receive
/// count, the receive that issued the handle (`None` for a record no delivery is outstanding
/// for), the instant the record becomes visible again, and the path the handle addresses.
type HandlePathRow = (
    &'static str,
    Option<i32>,
    i32,
    Option<QueueRecordPath>,
    SystemTime,
    QueueRecordPath,
);

/// RULE: the path a receipt handle addresses its record through is the path of the RECEIVE that
/// issued it while the delivery it was issued for is in flight — its consumer holds that handle
/// and has until the visibility timeout to act on the record through that path's operations —
/// and, once that delivery is over, the dead-letter path when the record has reached the queue's
/// receive ceiling and the receive path otherwise. A value the queue holds no record under
/// addresses neither.
///
/// The rows differ along what the rule generalises over: which receive issued the handle, whether
/// its delivery is still in flight, where the receive count sits relative to the ceiling, and
/// whether the queue has a ceiling at all.
#[test]
fn a_handle_addresses_its_record_through_the_path_that_record_is_on() {
    let now = anchor() + Duration::from_secs(10);
    let in_flight = now + Duration::from_secs(5);
    let lapsed = now - Duration::from_secs(1);
    let rows: [HandlePathRow; 8] = [
        (
            "a live delivery under the ceiling",
            Some(2),
            1,
            Some(QueueRecordPath::Queue),
            in_flight,
            QueueRecordPath::Queue,
        ),
        (
            "a live delivery AT the ceiling",
            Some(1),
            1,
            Some(QueueRecordPath::Queue),
            in_flight,
            QueueRecordPath::Queue,
        ),
        (
            "a dead-letter delivery still in flight",
            Some(1),
            2,
            Some(QueueRecordPath::DeadLetter),
            in_flight,
            QueueRecordPath::DeadLetter,
        ),
        (
            "a live delivery that lapsed at the ceiling",
            Some(1),
            1,
            Some(QueueRecordPath::Queue),
            lapsed,
            QueueRecordPath::DeadLetter,
        ),
        (
            "a live delivery that lapsed under the ceiling",
            Some(3),
            1,
            Some(QueueRecordPath::Queue),
            lapsed,
            QueueRecordPath::Queue,
        ),
        (
            "a dead-letter delivery that lapsed",
            Some(1),
            2,
            Some(QueueRecordPath::DeadLetter),
            lapsed,
            QueueRecordPath::DeadLetter,
        ),
        (
            "no ceiling at all, delivery over",
            None,
            9,
            Some(QueueRecordPath::Queue),
            lapsed,
            QueueRecordPath::Queue,
        ),
        (
            "a record no delivery is outstanding for",
            Some(1),
            1,
            None,
            lapsed,
            QueueRecordPath::DeadLetter,
        ),
    ];
    for (case, ceiling, receive_count, issued_on, visible_at, expected) in rows {
        let mut held = queue(QUEUE_STARTING_POSITION_LATEST, None, ceiling);
        let mut tracked = delivery(receive_count, visible_at);
        tracked.issued_on = issued_on;
        held.tracked.push(tracked);

        let actual = held.path_of_handle("handle", now);
        assert_eq!(
            actual,
            Some(expected),
            "case {case:?}: expected the handle to address {expected:?}, got {actual:?}"
        );
        // The operation of the OTHER path reports the entry and consumes nothing.
        let other = expected.other();
        let refused = held.acknowledge_on(other, "handle", now);
        assert_eq!(
            refused,
            RecordEntry::OnTheOtherPath(expected),
            "case {case:?}: expected the other path to report the entry, got {refused:?}"
        );
        assert_eq!(
            record_entry_failure_message(refused, "handle"),
            format!(
                "The receipt handle was returned by {}.",
                expected.receive_operation()
            ),
            "case {case:?}: expected the sentence to name the receive of the record's own path"
        );
        // Every batch of the surface words that same fact identically, the acknowledgements
        // included: the other-path sentence belongs to the entry and not to the operation, and
        // neither the value's form nor the path the operation addresses reaches it.
        assert_eq!(
            record_entry_failure_message(refused, "another-handle"),
            format!(
                "The receipt handle was returned by {}.",
                expected.receive_operation()
            ),
            "case {case:?}: expected the acknowledgement to name the receive of the record's \
             own path"
        );
        // And the operation of its own path acts on it, which is what was not consumed.
        let acted = held.acknowledge_on(expected, "handle", now);
        assert_eq!(
            acted,
            RecordEntry::Done,
            "case {case:?}: expected the record still to be there for its own path, got {acted:?}"
        );
    }
}

/// RULE: the in-flight span a receive OBSERVES is the shorter of the span the record's current
/// delivery granted and the span that request names, counted from that delivery — so a record
/// taken for a long span and never acknowledged is visible again to a consumer that asks for a
/// short one, and a record no delivery is outstanding for is visible exactly when its stored
/// instant says.
///
/// The rows differ along what the rule generalises over: the span the delivery granted, the span
/// the looking request names, and how long ago the delivery began.
#[test]
fn the_in_flight_span_a_receive_observes_is_the_shorter_of_the_two() {
    let delivered_at = anchor();
    // (case, when the delivery granted visibility again, how long ago the delivery was, the span
    // the looking request names, whether that request sees the record in flight)
    let rows: [(&str, u64, u64, u64, bool); 7] = [
        ("a long grant, a short look, early", 600, 1, 5, true),
        ("a long grant, a short look, past it", 600, 6, 5, false),
        ("a long grant, a long look", 600, 6, 600, true),
        ("a short grant, a long look, past it", 5, 6, 600, false),
        ("a short grant, a long look, inside it", 5, 1, 600, true),
        ("the span just elapsed", 30, 30, 30, false),
        ("one second left of both", 30, 29, 30, true),
    ];
    for (case, granted, ago, asked, expected) in rows {
        let now = delivered_at + Duration::from_secs(ago);
        let mut tracked = delivery(1, delivered_at + Duration::from_secs(granted));
        tracked.delivered_at = Some(delivered_at);
        let actual = tracked.is_in_flight_for(now, Duration::from_secs(asked));
        assert_eq!(
            actual, expected,
            "case {case:?}: expected in flight = {expected}, got {actual}"
        );
        // A record no delivery is outstanding for is read off its stored instant alone.
        tracked.delivered_at = None;
        let stored = tracked.is_in_flight_for(now, Duration::from_secs(asked));
        assert_eq!(
            stored,
            ago < granted,
            "case {case:?}: expected the stored instant to decide with no delivery outstanding, \
             got {stored}"
        );
    }
}

/// RULE: the limit bounds the WHOLE invisibility of one flight rather than one request's
/// extension, so a visibility change is refused for the ENTRY when the span it asks for, added to
/// what the record's current flight has already spent of that budget, is past the limit — and what
/// it has spent is the span from the instant the flight began to the later of now and the instant
/// the record is due to become visible, so a receive that took the record for a long span has that
/// span spent from the moment it was granted. A record no delivery is outstanding for has its
/// whole budget.
///
/// The rows differ along what the rule generalises over: the span the delivery granted, how long
/// ago it began, and how much the entry asks for, at each side of the limit.
#[test]
fn a_visibility_change_past_the_total_time_in_flight_is_refused_for_the_entry() {
    let delivered_at = anchor();
    let limit = u64::try_from(MAX_VISIBILITY_TIMEOUT_SECONDS).expect("the limit");
    // (case, the span the delivery granted, how long ago the delivery began, the span the entry
    // asks for, whether it is beyond the limit)
    let rows: [(&str, u64, u64, u64, bool); 12] = [
        ("the whole limit at the delivery", 0, 0, limit, false),
        ("the whole limit a second later", 1, 1, limit, true),
        ("a second under the limit, a second later", 1, 1, limit - 1, false),
        ("a second under the limit, two seconds later", 2, 2, limit - 1, true),
        ("nothing asked for, long in flight", limit, limit, 0, false),
        ("one second asked for, at the limit", limit, limit, 1, true),
        // The span a receive granted is spent against the budget before it elapses: a record
        // taken for a long span cannot then be hidden for the whole limit on top of it.
        ("the whole limit under a granted span", 900, 0, limit, true),
        ("what is left of a granted span", 900, 0, limit - 900, false),
        (
            "a second past what is left of a granted span",
            900,
            0,
            limit - 899,
            true,
        ),
        ("nothing asked for under a granted span", limit, 0, 0, false),
        ("the whole limit under the shortest grant", 1, 0, limit, true),
        // A grant that has run out counts the time it actually held the record.
        ("a grant that ran out long ago", 1, limit, 1, true),
    ];
    for (case, granted, ago, asked, expected) in rows {
        let now = delivered_at + Duration::from_secs(ago);
        let mut tracked = delivery(1, delivered_at + Duration::from_secs(granted));
        tracked.delivered_at = Some(delivered_at);
        let actual = tracked.in_flight_total_beyond_the_limit(now, Duration::from_secs(asked));
        assert_eq!(
            actual, expected,
            "case {case:?}: expected beyond the limit = {expected}, got {actual}"
        );
        tracked.delivered_at = None;
        assert!(
            !tracked.in_flight_total_beyond_the_limit(now, Duration::from_secs(asked)),
            "case {case:?}: a record no delivery is outstanding for has its whole budget"
        );
    }
}

/// RULE: a record is a dead-letter record exactly when the queue's dead-letter handling is
/// on, the record has been received at least `MaxReceiveCount` times, and the delivery it
/// was last handed out under is over; it is on the receive path exactly when it is visible
/// and not a dead-letter record. The two sets never overlap at one instant.
#[test]
fn the_two_receive_paths_are_decided_by_the_receive_count_and_the_visibility() {
    let now = anchor() + Duration::from_secs(10);
    let in_flight = now + Duration::from_secs(5);
    let lapsed = now - Duration::from_secs(1);
    // (case, MaxReceiveCount, receive count, when the record becomes visible, on the
    // receive path, on the dead-letter path).
    struct Row {
        case: &'static str,
        ceiling: Option<i32>,
        receive_count: i32,
        visible_at: SystemTime,
        visible: bool,
        dead_letter: bool,
    }
    let rows = [
        Row { case: "never received", ceiling: Some(2), receive_count: 0, visible_at: lapsed, visible: true, dead_letter: false },
        Row { case: "received once, in flight", ceiling: Some(2), receive_count: 1, visible_at: in_flight, visible: false, dead_letter: false },
        Row { case: "received once, visible again", ceiling: Some(2), receive_count: 1, visible_at: lapsed, visible: true, dead_letter: false },
        Row { case: "at the ceiling, in flight", ceiling: Some(2), receive_count: 2, visible_at: in_flight, visible: false, dead_letter: false },
        Row { case: "at the ceiling, visibility lapsed", ceiling: Some(2), receive_count: 2, visible_at: lapsed, visible: false, dead_letter: true },
        Row { case: "past the ceiling", ceiling: Some(2), receive_count: 7, visible_at: lapsed, visible: false, dead_letter: true },
        // A queue whose dead-letter handling is off has no ceiling to reach, so an
        // unacknowledged record stays on the receive path however often it is received.
        Row { case: "dead-letter handling off", ceiling: None, receive_count: 7, visible_at: lapsed, visible: true, dead_letter: false },
        Row { case: "a ceiling of one, lapsed", ceiling: Some(1), receive_count: 1, visible_at: lapsed, visible: false, dead_letter: true },
    ];
    for row in rows {
        let Row {
            case,
            ceiling,
            receive_count,
            visible_at,
            visible,
            dead_letter,
        } = row;
        let queue = queue(QUEUE_STARTING_POSITION_LATEST, None, ceiling);
        let delivery = delivery(receive_count, visible_at);
        assert_eq!(
            delivery.is_visible(&queue, now),
            visible,
            "case {case:?}: expected on the receive path = {visible}, got {}",
            delivery.is_visible(&queue, now)
        );
        assert_eq!(
            delivery.is_dead_letter(&queue, now),
            dead_letter,
            "case {case:?}: expected on the dead-letter path = {dead_letter}, got {}",
            delivery.is_dead_letter(&queue, now)
        );
        assert!(
            !(delivery.is_visible(&queue, now) && delivery.is_dead_letter(&queue, now)),
            "case {case:?}: a record is never on both paths at one instant"
        );
    }
}

/// RULE: delivery begins at the queue's configured position raised to the earliest instant
/// the stream can be read from — `LATEST` at the instant the queue was created,
/// `TRIM_HORIZON` at that earliest instant, and `AT_TIMESTAMP` at "the timestamp you
/// provided or the earliest time the stream can be read from, whichever is later"
/// (`QueueStartingPosition$Timestamp`).
#[test]
fn delivery_begins_at_the_configured_position_raised_to_the_trim_horizon() {
    let created_at = anchor();
    let before = created_at - Duration::from_secs(3_600);
    let after = created_at + Duration::from_secs(3_600);
    // (case, position, the instant it configures, the trim horizon, the effective start).
    let rows: [(&str, &str, Option<SystemTime>, SystemTime, SystemTime); 6] = [
        (
            "LATEST, horizon behind the create",
            QUEUE_STARTING_POSITION_LATEST,
            None,
            before,
            created_at,
        ),
        (
            "LATEST, horizon past the create",
            QUEUE_STARTING_POSITION_LATEST,
            None,
            after,
            after,
        ),
        (
            "TRIM_HORIZON",
            QUEUE_STARTING_POSITION_TRIM_HORIZON,
            None,
            before,
            before,
        ),
        (
            "AT_TIMESTAMP before the horizon",
            QUEUE_STARTING_POSITION_AT_TIMESTAMP,
            Some(before),
            created_at,
            created_at,
        ),
        (
            "AT_TIMESTAMP after the horizon",
            QUEUE_STARTING_POSITION_AT_TIMESTAMP,
            Some(after),
            before,
            after,
        ),
        (
            "AT_TIMESTAMP at the horizon",
            QUEUE_STARTING_POSITION_AT_TIMESTAMP,
            Some(created_at),
            created_at,
            created_at,
        ),
    ];
    for (case, position, at, trim_horizon, expected) in rows {
        let queue = queue(position, at, Some(DEFAULT_MAX_RECEIVE_COUNT));
        let actual = queue.effective_start(trim_horizon);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected delivery to begin at {expected:?}, got {actual:?}"
        );
    }
}

/// RULE: a receipt handle a queue holds no record under resolves on NEITHER record path, however
/// the value is written — so the entry carrying it fails — and the sentence it is reported in is the
/// one its operation's own family words that fault in: the visibility updates and the restore select
/// on the FORM of the value alone, whichever record path they address (a value written as one of the
/// tokens a receive hands a handle out as is quoted back, and any other value earns the fixed
/// invalid-input sentence), while the dead-letter acknowledgement states ONE fixed sentence for the
/// whole class.
#[test]
fn a_handle_the_queue_holds_no_record_under_resolves_on_no_path_and_earns_its_sentence() {
    // The two sentences, spelled out rather than borrowed: the text is what a client matches on.
    // The quoted one is fixed text around the one value the entry carried.
    let quoted =
        |value: &str| format!("The input receipt handle \"{value}\" is not a valid receipt handle.");
    let not_a_token = "The input receipt handle is invalid.".to_string();

    let now = anchor() + Duration::from_secs(10);
    let lapsed = now - Duration::from_secs(1);
    // The handle the queue's one tracked delivery was issued under ([`delivery`]), so every value
    // below is a genuine resolution MISS rather than an empty queue answering.
    let held = "handle";

    // (case, the value the entry carried, whether it is written as one of those tokens). The rows
    // span how a value can be written: a word, values carrying each character no encoded token
    // does, a digest, a complete encoded token, an unterminated group of the same alphabet, a token
    // of the very form a receive mints ([`receipt_handle`]), one character of either form, a value
    // at the longest its own member admits ([`MAX_RECEIPT_HANDLE_LENGTH`]) and one past it.
    let minted = receipt_handle(&queue_arn(DEFAULT_REGION, "q", anchor()), "r", 1);
    let rows: Vec<(&str, String, bool)> = vec![
        ("a word", "not-a-handle".to_string(), false),
        (
            "a value carrying an underscore",
            "unissued_receipt_handle".to_string(),
            false,
        ),
        ("a value carrying a space", "two words".to_string(), false),
        (
            "a value carrying a character outside ASCII",
            "handle\u{00e9}".to_string(),
            false,
        ),
        ("a hex digest", "0".repeat(64), true),
        (
            "a complete encoded token",
            "bm90LWEtcmVjZWlwdC1oYW5kbGU=".to_string(),
            true,
        ),
        (
            "an unterminated group of the same alphabet",
            "bm90LWlzc3VlZC1oZXJl".to_string(),
            true,
        ),
        ("a handle a receive would hand out", minted.clone(), true),
        ("one character of the alphabet", "a".to_string(), true),
        ("one character outside it", "~".to_string(), false),
        (
            "a value at the longest the member admits",
            "A".repeat(MAX_RECEIPT_HANDLE_LENGTH),
            true,
        ),
        (
            "a value one character past that length",
            "A".repeat(MAX_RECEIPT_HANDLE_LENGTH + 1),
            true,
        ),
    ];
    for (case, value, written_as_a_token) in rows {
        for path in [QueueRecordPath::Queue, QueueRecordPath::DeadLetter] {
            let case = format!("{case} on {path:?}");
            // One queue per case, since each resolver acts on what it resolves: a receive count
            // under the ceiling keeps the tracked record on the live path, one AT the ceiling
            // with its delivery over puts it on the dead-letter path.
            let ceiling = match path {
                QueueRecordPath::Queue => Some(2),
                QueueRecordPath::DeadLetter => Some(1),
            };
            let mut held_queue = queue(QUEUE_STARTING_POSITION_LATEST, None, ceiling);
            held_queue.tracked.push(delivery(1, lapsed));

            let changed = held_queue.change_visibility_on(
                path,
                &value,
                DEFAULT_VISIBILITY_TIMEOUT_SECONDS,
                now,
            );
            assert_eq!(
                changed,
                VisibilityChange::HandleNotValid,
                "case {case:?}: expected the handle to resolve to no record, got {changed:?}"
            );
            assert_eq!(
                held_queue.acknowledge_on(path, &value, now),
                RecordEntry::HandleNotValid,
                "case {case:?}: expected nothing to acknowledge, got a record acknowledged"
            );
            if path == QueueRecordPath::DeadLetter {
                assert_eq!(
                    held_queue.restore(&value, now),
                    RecordEntry::HandleNotValid,
                    "case {case:?}: expected nothing to restore, got a record restored"
                );
            }
            // ...and the sentence that miss is reported in, spelled out here rather than borrowed
            // from the producer. Every batch of the surface reads the value's form alone,
            // whichever path the operation addresses.
            let expected = if written_as_a_token {
                quoted(&value)
            } else {
                not_a_token.clone()
            };
            let stated = record_entry_failure_message(RecordEntry::HandleNotValid, &value);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected the entry to state {expected:?}, got {stated:?}"
            );
            // The DEAD-LETTER acknowledgement words that same miss as a CLASS instead: ONE fixed
            // sentence, whatever the value the entry carried is written like, since the entry
            // reports that value in its own `ReceiptHandle` member.
            let acknowledged =
                dead_letter_acknowledgement_entry_message(RecordEntry::HandleNotValid);
            assert_eq!(
                acknowledged, "The receipt handle is not valid.",
                "case {case:?}: expected the dead-letter acknowledgement to state the one fixed \
                 sentence, got {acknowledged:?}"
            );
            // The contrast on the same queue: the handle it DID issue names its record on that
            // path, so the misses above are misses of the VALUE and not of the path.
            assert_eq!(
                held_queue.acknowledge_on(path, held, now),
                RecordEntry::Done,
                "case {case:?}: expected the handle the queue issued to name its record, got \
                 nothing acknowledged"
            );
        }
    }
}
