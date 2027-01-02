// SPDX-License-Identifier: CC0-1.0

//! The CONDITION KEYS a publication onto an event bus carries, and the value each
//! of them reads off the event being published.
//!
//! Publishing an event is an action of the `events` namespace on an event bus, and
//! the keys an IAM statement about such an action can scope itself by are
//! properties of the EVENT rather than of the bus: its `Source`, its `DetailType`
//! and three members of its payload. That vocabulary belongs to the namespace, not
//! to one API of it, so every service whose API publishes onto an event bus reads
//! it here ONCE — two services handed the same policy document and the same event
//! cannot disagree about which keys the publication carries or what each one
//! equals.
//!
//! Only the READING lives here. WHICH action a publish performs, which resource it
//! is taken on and what the documents in force then decide are each the calling
//! service's own ([`crate::iam_authorization`] holds the evaluation), so nothing
//! here names an operation, reaches a store or takes a decision.

use serde_json::Value;

/// `events:source`: the condition key carrying the `Source` of the event being
/// published.
pub const SOURCE_CONDITION_KEY: &str = "events:source";

/// `events:detail-type`: the condition key carrying the `DetailType` of the event
/// being published.
pub const DETAIL_TYPE_CONDITION_KEY: &str = "events:detail-type";

/// `events:detail.service`.
pub const DETAIL_SERVICE_CONDITION_KEY: &str = "events:detail.service";

/// `events:detail.eventTypeCode`.
pub const DETAIL_EVENT_TYPE_CODE_CONDITION_KEY: &str = "events:detail.eventTypeCode";

/// `events:detail.userIdentity.principalId`.
pub const DETAIL_PRINCIPAL_ID_CONDITION_KEY: &str = "events:detail.userIdentity.principalId";

/// The condition keys read out of the published event's payload, each with the
/// member path inside that document whose value it carries.
///
/// The key names the path: `events:detail.service` is the payload's `service`
/// member and `events:detail.userIdentity.principalId` the `principalId` member of
/// its `userIdentity` object, so the table says in one place what each key reads.
pub const DETAIL_CONDITION_KEYS: [(&str, &[&str]); 3] = [
    (DETAIL_SERVICE_CONDITION_KEY, &["service"]),
    (DETAIL_EVENT_TYPE_CODE_CONDITION_KEY, &["eventTypeCode"]),
    (
        DETAIL_PRINCIPAL_ID_CONDITION_KEY,
        &["userIdentity", "principalId"],
    ),
];

/// Every condition key ONE publication onto an event bus carries a value for — the
/// event-content keys the `events` namespace publishes for a publish action, which
/// is what a statement about one can be scoped by.
///
/// Each reads one member of the event being published: its `Source`
/// ([`SOURCE_CONDITION_KEY`]) and `DetailType` ([`DETAIL_TYPE_CONDITION_KEY`]),
/// and the three members of its payload [`DETAIL_CONDITION_KEYS`] names. A caller
/// DECLARES them on the request
/// ([`crate::iam_authorization::Request::with_published_keys`]), so a key this list
/// carries and the event provides no value for is a key the publication really has
/// no value for rather than one the emulator cannot decide — which is what lets a
/// clause written with IAM's `IfExists` suffix, or a `Null` clause, be answered for
/// it.
pub const PUBLICATION_CONDITION_KEYS: [&str; 5] = [
    SOURCE_CONDITION_KEY,
    DETAIL_TYPE_CONDITION_KEY,
    DETAIL_SERVICE_CONDITION_KEY,
    DETAIL_EVENT_TYPE_CODE_CONDITION_KEY,
    DETAIL_PRINCIPAL_ID_CONDITION_KEY,
];

/// The condition context ONE publication carries: a `(key, value)` pair for every
/// key of [`PUBLICATION_CONDITION_KEYS`] the event provides a value for.
///
/// `detail` is the event's payload as a parse tree, because the keys under it are
/// members of that document rather than text of the request. Only a STRING member
/// contributes a value: a member of any other JSON type names no text a string
/// comparison could read.
///
/// A publication whose event provides none of these members — one carrying opaque
/// bytes rather than a source, a detail type and a JSON payload — carries no value
/// for any of them, which is the empty context.
#[must_use]
pub fn publication_condition_context(
    source: Option<&str>,
    detail_type: Option<&str>,
    detail: Option<&Value>,
) -> Vec<(String, String)> {
    let mut context: Vec<(String, String)> = [
        (SOURCE_CONDITION_KEY, source),
        (DETAIL_TYPE_CONDITION_KEY, detail_type),
    ]
    .into_iter()
    .filter_map(|(key, value)| value.map(|value| (key.to_string(), value.to_string())))
    .collect();
    for (key, path) in DETAIL_CONDITION_KEYS {
        let member = path
            .iter()
            .fold(detail, |at, step| at.and_then(|value| value.get(step)));
        if let Some(text) = member.and_then(Value::as_str) {
            context.push((key.to_string(), text.to_string()));
        }
    }
    context
}

#[cfg(test)]
mod tests {
    use super::{
        publication_condition_context, DETAIL_EVENT_TYPE_CODE_CONDITION_KEY,
        DETAIL_PRINCIPAL_ID_CONDITION_KEY, DETAIL_SERVICE_CONDITION_KEY,
        DETAIL_TYPE_CONDITION_KEY, PUBLICATION_CONDITION_KEYS, SOURCE_CONDITION_KEY,
    };

    /// One row of the table below: what the event provides, whether it carries a
    /// payload at all, and the context that reading comes to.
    type Row = (
        &'static str,
        Option<&'static str>,
        Option<&'static str>,
        bool,
        Vec<(&'static str, &'static str)>,
    );

    /// RULE: a publication's condition context carries a value for exactly the keys
    /// the event provides one for, read off the member each key names — the event's
    /// `Source` and `DetailType`, and the members of its payload, where only a
    /// STRING member names text a comparison could read.
    #[test]
    fn the_context_carries_the_value_of_every_key_the_event_provides() {
        let detail = ::serde_json::json!({
            "service": "ORDERS",
            "eventTypeCode": 17,
            "userIdentity": { "principalId": "AIDAEXAMPLE" },
        });
        let rows: [Row; 5] = [
            (
                "an event carrying every member these keys read",
                Some("com.acme.orders"),
                Some("OrderPlaced"),
                true,
                vec![
                    (SOURCE_CONDITION_KEY, "com.acme.orders"),
                    (DETAIL_TYPE_CONDITION_KEY, "OrderPlaced"),
                    // `eventTypeCode` is a NUMBER here, so it names no text and
                    // contributes no value.
                    (DETAIL_SERVICE_CONDITION_KEY, "ORDERS"),
                    (DETAIL_PRINCIPAL_ID_CONDITION_KEY, "AIDAEXAMPLE"),
                ],
            ),
            (
                "an event carrying no payload at all",
                Some("com.acme.orders"),
                Some("OrderPlaced"),
                false,
                vec![
                    (SOURCE_CONDITION_KEY, "com.acme.orders"),
                    (DETAIL_TYPE_CONDITION_KEY, "OrderPlaced"),
                ],
            ),
            (
                "an event carrying a payload alone",
                None,
                None,
                true,
                vec![
                    (DETAIL_SERVICE_CONDITION_KEY, "ORDERS"),
                    (DETAIL_PRINCIPAL_ID_CONDITION_KEY, "AIDAEXAMPLE"),
                ],
            ),
            (
                "an event whose source is the empty string",
                Some(""),
                None,
                false,
                vec![(SOURCE_CONDITION_KEY, "")],
            ),
            (
                "a publication providing no member any key reads",
                None,
                None,
                false,
                vec![],
            ),
        ];
        for (case, source, detail_type, with_detail, expected) in rows {
            let context =
                publication_condition_context(source, detail_type, with_detail.then_some(&detail));
            let expected: Vec<(String, String)> = expected
                .into_iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect();
            assert_eq!(
                context, expected,
                "case {case:?}: expected the context {expected:?}, got {context:?}"
            );
            assert!(
                context
                    .iter()
                    .all(|(key, _)| PUBLICATION_CONDITION_KEYS.contains(&key.as_str())),
                "case {case:?}: every key of a context must be one this namespace publishes \
                 {PUBLICATION_CONDITION_KEYS:?}, got {context:?}"
            );
            assert!(
                !context
                    .iter()
                    .any(|(key, _)| key == DETAIL_EVENT_TYPE_CODE_CONDITION_KEY),
                "case {case:?}: a payload member that is not a string names no text, got \
                 {context:?}"
            );
        }
    }
}
