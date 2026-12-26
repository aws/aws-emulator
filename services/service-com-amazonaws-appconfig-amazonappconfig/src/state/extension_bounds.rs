// SPDX-License-Identifier: CC0-1.0

//! What a caller-supplied extension member has to be for AppConfig to use it at all, where
//! no walk ahead of a handler decides it, and the refusals a value that is not it earns.
//!
//! One concern, in one file: both questions below are about the VALUE the request carried
//! and about nothing this service holds, so both are asked on the INPUT — before the
//! extension the request names is resolved — and a malformed value is never reported as a
//! missing resource.
//!
//! * `ExtensionIdentifier` is "the name, the ID, or the Amazon Resource Name (ARN) of the
//!   extension"
//!   (`smithy_query(query="doc",shape="GetExtensionRequest",member="ExtensionIdentifier")`)
//!   and targets `Identifier`, `length 1..2048` — the bound of the WIDEST of those three
//!   forms, an ARN. A value that is no ARN addresses the extension by its name or by its
//!   id, and both of those are narrower shapes: a name is `Extension$Name`,
//!   `length 1..64`, and an id is minted inside `^[a-z0-9]{4,7}$`. So an identifier that is
//!   not an ARN and is longer than a name may be names nothing that could exist, and the
//!   bound it broke is the NAME's.
//! * `Action$Uri` is "the extension URI associated to the action point … an ARN for one of
//!   the following: an Lambda function, an Amazon Simple Queue Service queue, an Amazon
//!   Simple Notification Service topic, or the Amazon EventBridge default event bus"
//!   (`smithy_query(query="doc",shape="Action",member="Uri")`). A resource of any of those
//!   four services is addressed by the Region it lives in and the account that owns it, both
//!   carried by its ARN, so a URI naming one of those services without them addresses
//!   nothing there — the action could never be dispatched, and the request is refused rather
//!   than stored. The URI's own `length 1..2048` is a modelled constraint and is refused by
//!   the walk ahead of the handler, so nothing restates it here.

use super::*;

/// The most characters the NAME form of an `ExtensionIdentifier` may carry: an extension's
/// `Name` is `length 1..64` (`smithy_query(query="shape",shape="Extension")`).
pub const MAX_EXTENSION_NAME_LENGTH: usize = 64;

/// Why `identifier` is no `ExtensionIdentifier` this service will look an extension up by,
/// or `None` when it is one.
///
/// Only the NAME form carries the narrower bound, so an ARN — which is longer than 64
/// characters for all but the shortest resources — is left to the lookup, and so is every
/// value short enough to be a name. The length counts CHARACTERS, as a modelled `@length`
/// does.
///
/// Every operation that takes an `ExtensionIdentifier` asks through this one function, so
/// the read side, the write side and the listing cannot drift apart.
#[must_use]
pub fn extension_identifier_rejection(identifier: &str) -> Option<String> {
    (!is_resource_arn(identifier) && identifier.chars().count() > MAX_EXTENSION_NAME_LENGTH)
        .then(extension_name_too_long)
}

/// `Message` for an `ExtensionIdentifier` whose name form is longer than an extension name
/// may be.
///
/// FIXED text with one derived part, the bound itself: the sentence names the SUBJECT the
/// identifier was read as — an extension name — and the requirement that subject broke, and
/// echoes neither the value nor anything about this service's state, because no extension
/// was looked up.
#[must_use]
pub fn extension_name_too_long() -> String {
    format!(
        "Extension name failed to satisfy constraint: Member must have length less than or \
         equal to {MAX_EXTENSION_NAME_LENGTH}"
    )
}

/// Why `actions` carries an action `Uri` AppConfig could never dispatch to, or `None` when
/// every URI in it can be dispatched to.
///
/// The action points are walked in sorted order, so a request carrying two such URIs is
/// refused with the same wording whichever order the map happened to iterate in. Every
/// operation that writes an `ActionsMap` refuses through this one function, so the create
/// side and the update side cannot drift apart.
#[must_use]
pub fn first_action_uri_rejection(actions: &HashMap<String, Vec<Action>>) -> Option<String> {
    let mut points: Vec<&String> = actions.keys().collect();
    points.sort();
    points
        .into_iter()
        .filter_map(|point| actions.get(point))
        .flatten()
        .filter_map(|action| action.uri.as_deref())
        .find_map(action_uri_rejection)
}

/// Why `uri` is no extension action URI, or `None` when it is one AppConfig can use.
///
/// The question is asked only of a URI that NAMES one of the four services an action's
/// target lives in ([`extension_actions::names_a_target_service`]): those are the ARNs the
/// member documents, and each of those services addresses its resource by the Region it
/// lives in and the account that owns it. A URI naming one of them with either field empty
/// addresses no resource there at all.
///
/// Every other URI is left as the caller wrote it — the member says what a URI CAN be, not
/// what it must be, and AppConfig's own AWS-authored extensions publish actions with no URI
/// whatsoever — so a URI that names none of those four services is stored and simply names
/// no target when the action point comes round, which is the same reading the dispatch takes
/// of it.
#[must_use]
pub fn action_uri_rejection(uri: &str) -> Option<String> {
    let parsed = ::service_common::arn::parse(uri)?;
    (extension_actions::names_a_target_service(uri)
        && (parsed.region.is_empty() || parsed.account.is_empty()))
    .then(|| action_uri_addresses_nothing(uri))
}

/// `Message` for an action `Uri` that names one of the services an action's target lives in
/// and addresses no resource there.
///
/// The sentence opens as the recorded refusal does — the member AppConfig names it by, then
/// the URI the request supplied — and states what is wrong with it in the words this service
/// already states a member that should carry an ARN and does not in
/// ([`not_a_valid_arn`]): the URI travelled in the request and nothing was looked up, so the
/// value a caller has to correct is the whole of what the refusal adds.
#[must_use]
pub fn action_uri_addresses_nothing(uri: &str) -> String {
    format!("Extension URI {uri} is not a valid ARN.")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an `ExtensionIdentifier` that is not an ARN is read as a name, and a name is
    /// bounded at [`MAX_EXTENSION_NAME_LENGTH`] characters — so the refusal follows from the
    /// FORM of the identifier and its length, not from any extension this service holds.
    ///
    /// The rows span what the rule generalises over: the three forms the member accepts, the
    /// length either side of the bound, and a multi-byte name at the bound (the count is
    /// characters, not bytes).
    #[test]
    fn only_a_non_arn_identifier_longer_than_a_name_is_refused() {
        let at_bound = "n".repeat(MAX_EXTENSION_NAME_LENGTH);
        let past_bound = "n".repeat(MAX_EXTENSION_NAME_LENGTH + 1);
        let multibyte_at_bound = "é".repeat(MAX_EXTENSION_NAME_LENGTH);
        let multibyte_past_bound = "é".repeat(MAX_EXTENSION_NAME_LENGTH + 1);
        // An extension version's own ARN, which is far longer than a name may be and is
        // still an identifier this service resolves.
        let arn = format!(
            "arn:aws:appconfig:us-east-1:000000000000:extension/abc1234/1/{}",
            "p".repeat(MAX_EXTENSION_NAME_LENGTH)
        );
        let rows: &[(&str, &str, bool)] = &[
            ("the id form", "abc1234", false),
            ("a short name", "notifier", false),
            ("a name at the inclusive bound", &at_bound, false),
            ("a name one character past the bound", &past_bound, true),
            ("a multi-byte name at the bound", &multibyte_at_bound, false),
            (
                "a multi-byte name one character past the bound",
                &multibyte_past_bound,
                true,
            ),
            ("an ARN far longer than a name", &arn, false),
            ("the empty identifier", "", false),
        ];
        for (case, identifier, refused) in rows {
            let actual = extension_identifier_rejection(identifier);
            assert_eq!(
                actual.is_some(),
                *refused,
                "case {case:?}: expected refused={refused}, got {actual:?}"
            );
            if *refused {
                assert_eq!(
                    actual.as_deref(),
                    Some(extension_name_too_long().as_str()),
                    "case {case:?}: expected the name-length sentence, got {actual:?}"
                );
            }
        }
    }

    /// RULE: an action `Uri` naming one of the four services an action's target lives in has
    /// to address a resource there — its ARN carries the Region and the account — while a
    /// URI naming none of them is not this rule's subject.
    ///
    /// The rows span the four services the member documents, each with its address complete
    /// and with each half of it missing, plus URIs that name no such service at all.
    #[test]
    fn a_target_uri_missing_its_region_or_its_account_addresses_nothing() {
        let rows: &[(&str, &str, bool)] = &[
            (
                "a function",
                "arn:aws:lambda:us-east-1:000000000000:function:gate",
                false,
            ),
            (
                "a function with no Region",
                "arn:aws:lambda::000000000000:function:gate",
                true,
            ),
            (
                "a function with no account",
                "arn:aws:lambda:us-east-1::function:gate",
                true,
            ),
            (
                "a queue",
                "arn:aws:sqs:us-east-1:000000000000:observations",
                false,
            ),
            (
                "a queue with neither Region nor account",
                "arn:aws:sqs:::observations",
                true,
            ),
            (
                "a topic",
                "arn:aws:sns:us-east-1:000000000000:releases",
                false,
            ),
            ("a topic with no account", "arn:aws:sns:us-east-1::releases", true),
            (
                "an event bus",
                "arn:aws:events:us-east-1:000000000000:event-bus/default",
                false,
            ),
            (
                "an event bus with no Region",
                "arn:aws:events::000000000000:event-bus/default",
                true,
            ),
            // Not this rule's subject: these name no service an action's target lives in.
            (
                "a lambda layer with no address",
                "arn:aws:lambda:::layer:shared",
                false,
            ),
            (
                "an AppConfig ARN with no address",
                "arn:aws:appconfig:::function:gate",
                false,
            ),
            ("a URL", "https://example.test/hook", false),
            ("the empty URI", "", false),
        ];
        for (case, uri, refused) in rows {
            let actual = action_uri_rejection(uri);
            assert_eq!(
                actual.is_some(),
                *refused,
                "case {case:?}: expected refused={refused}, got {actual:?}"
            );
            if *refused {
                assert_eq!(
                    actual.as_deref(),
                    Some(action_uri_addresses_nothing(uri).as_str()),
                    "case {case:?}: expected the URI sentence, got {actual:?}"
                );
            }
        }
    }

    /// One row of the whole-map table: the case, the action points it binds with the `Uri`
    /// each carries, and whether the map is refused.
    struct MapRow {
        case: &'static str,
        points: &'static [(&'static str, Option<&'static str>)],
        refused: bool,
    }

    /// The same rule read over a whole `ActionsMap`: whichever action point carries the URI,
    /// and whatever else the map holds, the map is refused — and an action carrying NO `Uri`
    /// at all, the form AppConfig's own authored extensions are published in, is not.
    #[test]
    fn the_whole_actions_map_is_read_for_an_unaddressable_uri() {
        let unaddressable = "arn:aws:sqs:::observations";
        let action = |uri: Option<&str>| {
            vec![Action {
                name: Some("act".to_string()),
                description: None,
                uri: uri.map(str::to_string),
                role_arn: None,
            }]
        };
        let rows: &[MapRow] = &[
            MapRow {
                case: "no uri at all",
                points: &[("ON_DEPLOYMENT_COMPLETE", None)],
                refused: false,
            },
            MapRow {
                case: "one addressable uri",
                points: &[("ON_DEPLOYMENT_START", Some(
                    "arn:aws:sqs:us-east-1:000000000000:observations",
                ))],
                refused: false,
            },
            MapRow {
                case: "the unaddressable uri at the only point",
                points: &[("PRE_START_DEPLOYMENT", Some("arn:aws:sqs:::observations"))],
                refused: true,
            },
            MapRow {
                case: "the unaddressable uri at the last of three points",
                points: &[
                    (
                        "AT_DEPLOYMENT_TICK",
                        Some("arn:aws:sqs:us-east-1:000000000000:observations"),
                    ),
                    ("ON_DEPLOYMENT_START", None),
                    ("ON_DEPLOYMENT_STEP", Some("arn:aws:sqs:::observations")),
                ],
                refused: true,
            },
        ];
        for MapRow {
            case,
            points,
            refused,
        } in rows
        {
            let actions: HashMap<String, Vec<Action>> = points
                .iter()
                .map(|(point, uri)| ((*point).to_string(), action(*uri)))
                .collect();
            let actual = first_action_uri_rejection(&actions);
            assert_eq!(
                actual.is_some(),
                *refused,
                "case {case:?}: expected refused={refused}, got {actual:?}"
            );
            if *refused {
                assert_eq!(
                    actual.as_deref(),
                    Some(action_uri_addresses_nothing(unaddressable).as_str()),
                    "case {case:?}: expected the URI sentence, got {actual:?}"
                );
            }
        }
    }
}
