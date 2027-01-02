// SPDX-License-Identifier: CC0-1.0

//! A flag read the cached configuration cannot answer, and WHICH of the two failures it is.
//!
//! RULE: a flag read is refused for the reason it failed for, and the cached configuration's
//! own TYPE decides which: a configuration that is not a feature flag profile cannot be read
//! as flags under ANY key, whatever content it happens to hold, so such a read is the
//! `FLAG_UNREADABLE` refusal naming the repair (`unable to read flag '<flag>' from
//! configuration '<configuration>'; use a configuration type that supports flags (e.g.
//! AWS.AppConfig.FeatureFlags)`), while a flag profile that simply configures no flag under
//! the key asked for is the `FLAG_NOT_FOUND` refusal (`flag '<flag>' not found in
//! configuration '<configuration>'`). Both are the modelled `ValidationException` (HTTP 400,
//! `__type` `ValidationException`) with `reason` `FIELD_VALIDATION_FAILED` and ONE `errors`
//! entry whose `semanticError` carries the `flag` item and the flag key the request sent; both
//! messages are fixed text whose two variable parts are the request's own `flag` and
//! `configuration` members; and neither carries an `enabled`.
//!
//! What grounds it: `GetFlag` "Returns one flag of a feature flag configuration profile from
//! the Extension's local cache" (`smithy_query(query="doc",shape="GetFlag")`) — a
//! configuration that is not such a profile is one no flag can be read from, which is a
//! different failure from a flag profile without the key — and `SemanticError$problem` is "An
//! UPPER_SNAKE code for what was wrong" (`smithy_query(query="shape",shape="SemanticError")`),
//! an open code rather than an enum, which is the member the shape tells a client to act on
//! ("read reason and errors to act on them").
//!
//! The rows walk what the rule generalises over: what the cached configuration IS (a freeform
//! profile or a flag profile), what content a freeform profile holds (a flag-shaped JSON
//! object, an object carrying the flag's own key, a JSON string, plain text, no content at
//! all), whether a flag profile configures the key asked for, which flag key is asked for, and
//! whether a request context was sent.
//!
//! Every case drives the real awsJson1_1 request path through the harness the cache suite
//! uses ([`super::extension_cache::Emulator`]).

use serde_json::json;

use service_com_amazonaws_appconfigcloudextension_appconfig::ops::types::{
    FlagAttributeValue, VALIDATION_EXCEPTION_REASON_VALUES,
};
use service_com_amazonaws_appconfigcloudextension_appconfig::state::{
    CacheKey, CachedConfiguration, CachedFlag,
};

use super::extension_cache::{triple, Emulator};

/// The flag key most rows ask for.
const FLAG: &str = "rollout";

/// A SECOND flag key, so the message's variable parts are read off the request rather than
/// fixed by this suite: another spelling the member's own pattern admits
/// (`^[a-z][a-zA-Z\d_-]{0,63}$`, `smithy_query(query="shape",shape="FlagKey")`).
const OTHER_FLAG: &str = "banner_ab-1";

/// What one cached profile answers a flag read with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// The flag is served.
    Served,
    /// The configuration is not one flags can be read from at all.
    Unreadable,
    /// The flag profile configures no flag under the key asked for.
    NotFound,
}

/// One cached configuration, the flag asked of it, and what that read owes.
struct Row {
    case: &'static str,
    configuration: CachedConfiguration,
    flag: &'static str,
    answer: Answer,
}

/// The flags document a feature flag profile holds, which one freeform row holds the bytes
/// of: the same content, read two ways.
fn flags_json() -> Vec<u8> {
    json!({"rollout": {"enabled": true, "share": 10.0}})
        .to_string()
        .into_bytes()
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "freeform-holding-a-flags-document",
            configuration: CachedConfiguration::freeform("application/json", flags_json()),
            flag: FLAG,
            answer: Answer::Unreadable,
        },
        Row {
            case: "freeform-holding-an-object-with-the-flags-key",
            configuration: CachedConfiguration::freeform(
                "application/json",
                json!({ FLAG: "yes" }).to_string().into_bytes(),
            ),
            flag: FLAG,
            answer: Answer::Unreadable,
        },
        Row {
            case: "freeform-holding-a-json-string",
            configuration: CachedConfiguration::freeform(
                "application/json",
                br#""rollout""#.to_vec(),
            ),
            flag: FLAG,
            answer: Answer::Unreadable,
        },
        Row {
            case: "freeform-holding-plain-text",
            configuration: CachedConfiguration::freeform("text/plain", b"rollout=on".to_vec()),
            flag: FLAG,
            answer: Answer::Unreadable,
        },
        Row {
            case: "freeform-holding-no-content",
            configuration: CachedConfiguration::freeform("text/plain", Vec::new()),
            flag: FLAG,
            answer: Answer::Unreadable,
        },
        Row {
            case: "freeform-asked-for-another-flag-key",
            configuration: CachedConfiguration::freeform("application/json", flags_json()),
            flag: OTHER_FLAG,
            answer: Answer::Unreadable,
        },
        Row {
            case: "flag-document-configuring-the-flag",
            configuration: CachedConfiguration::feature_flags([CachedFlag::new(FLAG)
                .enabled(true)
                .with_attribute("share", FlagAttributeValue::Number(10.0))]),
            flag: FLAG,
            answer: Answer::Served,
        },
        Row {
            case: "flag-document-configuring-another-flag",
            configuration: CachedConfiguration::feature_flags([
                CachedFlag::new("banner").enabled(true)
            ]),
            flag: FLAG,
            answer: Answer::NotFound,
        },
        Row {
            case: "flag-document-configuring-no-flag",
            configuration: CachedConfiguration::feature_flags([]),
            flag: OTHER_FLAG,
            answer: Answer::NotFound,
        },
    ]
}

/// The message a flag read of a flag profile that does not configure the key carries: fixed
/// text with the flag key and the configuration profile taken from the request.
fn not_found_message(flag: &str, configuration: &str) -> String {
    format!("flag '{flag}' not found in configuration '{configuration}'")
}

/// The message a flag read of a configuration that is not a flag profile carries: fixed text
/// naming the same two request members and the repair.
fn unreadable_message(flag: &str, configuration: &str) -> String {
    format!(
        "unable to read flag '{flag}' from configuration '{configuration}'; use a \
         configuration type that supports flags (e.g. AWS.AppConfig.FeatureFlags)"
    )
}

/// RULE: a flag read that cannot be answered is refused for the reason it failed for — a
/// configuration no flag can be read from is `FLAG_UNREADABLE`, a flag profile without the key
/// is `FLAG_NOT_FOUND` — and each is worded the one way.
#[tokio::test]
async fn a_flag_read_is_refused_for_the_reason_it_failed_for() {
    for row in rows() {
        // Each row gets its own triple, so the profile identifier the message carries is the
        // one that row's request sent.
        let emulator = Emulator::new();
        let key = CacheKey::new("my-app", "prod", row.case);
        emulator.cache(key.clone(), row.configuration.clone());

        for context in [None, Some(json!({"tier": "gold"}))] {
            let mut body = triple(&key);
            body["flag"] = json!(row.flag);
            if let Some(context) = context.clone() {
                body["context"] = context;
            }
            let reply = emulator.call("GetFlag", &body).await;
            let case = row.case;
            if row.answer == Answer::Served {
                assert_eq!(
                    reply.status, 200,
                    "case {case}: expected the flag to be served, got {} body {}",
                    reply.status, reply.body
                );
                assert_eq!(
                    reply.body["enabled"],
                    json!(true),
                    "case {case}: expected the configured switch, got {}",
                    reply.body
                );
                continue;
            }
            let (problem, expected) = match row.answer {
                Answer::Unreadable => (
                    "FLAG_UNREADABLE",
                    unreadable_message(row.flag, key.configuration.as_str()),
                ),
                _ => (
                    "FLAG_NOT_FOUND",
                    not_found_message(row.flag, key.configuration.as_str()),
                ),
            };
            assert_eq!(
                reply.status, 400,
                "case {case}: expected 400, got {} body {}",
                reply.status, reply.body
            );
            assert_eq!(
                reply.error_code(),
                "ValidationException",
                "case {case}: expected ValidationException, got {}",
                reply.body
            );
            assert_eq!(
                reply.text("reason"),
                "FIELD_VALIDATION_FAILED",
                "case {case}: expected the field-validation reason, got {}",
                reply.body
            );
            assert!(
                VALIDATION_EXCEPTION_REASON_VALUES.contains(&reply.text("reason").as_str()),
                "case {case}: the reason must be one the model declares \
                 ({VALIDATION_EXCEPTION_REASON_VALUES:?}), got {}",
                reply.body
            );
            let errors = reply.body["errors"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case}: expected an errors list, got {}", reply.body));
            assert_eq!(
                errors.len(),
                1,
                "case {case}: expected exactly one failure, got {}",
                reply.body
            );
            let semantic = &errors[0]["semanticError"];
            assert_eq!(
                semantic["problem"],
                json!(problem),
                "case {case}: expected the {problem} semantic error, got {}",
                reply.body
            );
            assert_eq!(
                semantic["item"],
                json!("flag"),
                "case {case}: the problem is about the flag member, got {}",
                reply.body
            );
            assert_eq!(
                semantic["value"],
                json!(row.flag),
                "case {case}: expected the flag key sent, got {}",
                reply.body
            );
            assert_eq!(
                reply.text("message"),
                expected,
                "case {case}: expected {expected:?}, got {}",
                reply.body
            );
            assert!(
                reply.body.get("enabled").is_none(),
                "case {case}: a refusal reports no switch, got {}",
                reply.body
            );
        }
    }
}
