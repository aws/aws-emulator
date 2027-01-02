// SPDX-License-Identifier: CC0-1.0

//! The PLAYBACK RESTRICTION POLICIES this service holds: the resource
//! `CreatePlaybackRestrictionPolicy` mints, `GetPlaybackRestrictionPolicy` reports,
//! `UpdatePlaybackRestrictionPolicy` changes and `DeletePlaybackRestrictionPolicy` removes, plus
//! the rules more than one of those four operations applies.
//!
//! RULE: a playback restriction policy is a plain configuration resource of this service —
//! minted under its own ARN, reported from what was persisted, and referenced by a channel
//! through `Channel$playbackRestrictionPolicyArn` — so everything here is the same shape as the
//! ad-, recording- and failover-slate-configuration rules beside it: one `BTreeMap` keyed by ARN
//! for one stable order, a cap on caller-driven growth, and the documented default of every
//! member a request may omit.
//!
//! Unlike a recording or failover slate configuration it carries NO state member at all
//! (`smithy_query(query="shape", shape="PlaybackRestrictionPolicy")` declares an `arn`, the two
//! allow-lists, the strict-origin flag, a `name` and `tags` and nothing else), so there is no
//! transition for a clock to owe one: a policy is ready the instant its create answers.

use super::*;

/// The resource segment a `PlaybackRestrictionPolicyArn` carries, from the modelled pattern
/// `^arn:aws:ivs:[a-z0-9-]+:[0-9]+:playback-restriction-policy/[a-zA-Z0-9-]+$`
/// (`smithy_query(query="shape",shape="PlaybackRestrictionPolicyArn")`). See
/// [`super::CHANNEL_RESOURCE_TYPE`].
pub const PLAYBACK_RESTRICTION_POLICY_RESOURCE_TYPE: &str = "playback-restriction-policy";

/// The ceiling on how many playback restriction policies this store holds. See
/// [`super::MAX_CHANNELS`] for why a cap exists at all: a create is the only thing that adds
/// one, it never expires, and past the cap the operation answers the
/// `ServiceQuotaExceededException` (HTTP 402) IVS models on it. The number is the emulator's own
/// bound, not a published AWS default.
pub const MAX_PLAYBACK_RESTRICTION_POLICIES: usize = 1_000;

/// The name the playback-restriction-policy quota's refusal states — the quota is on the
/// resource, so the message names the resource type rather than the operation. See
/// [`super::quota_exceeded_message`].
pub const PLAYBACK_RESTRICTION_POLICY_QUOTA_RESOURCE: &str = "playback-restriction-policy";

/// How the kind is SPELLED in the conflict a delete answers while a channel still names the
/// policy, the way the ad-configuration delete spells its own kind. See
/// [`super::resource_referenced_message`].
pub const PLAYBACK_RESTRICTION_POLICY_KIND: &str = "playback restriction policy";

/// The label the id of a playback restriction policy is minted under, and how many BYTES of it
/// are drawn — twelve hex characters, the width every other id of this service carries
/// ([`ComAmazonawsIvsAmazoninteractivevideoserviceState::mint_hex`] renders two characters per
/// byte).
pub const PLAYBACK_RESTRICTION_POLICY_ID_LABEL: &str = "playback-restriction-policy";
/// See [`PLAYBACK_RESTRICTION_POLICY_ID_LABEL`].
pub const PLAYBACK_RESTRICTION_POLICY_ID_BYTES: usize = 6;

/// The `enableStrictOriginEnforcement` a policy reports when the request named none: "Whether
/// channel playback is constrained by origin site. Default: `false`" (the model doc on
/// `PlaybackRestrictionPolicy$enableStrictOriginEnforcement`).
pub const STRICT_ORIGIN_ENFORCEMENT_DEFAULT: bool = false;

/// A `PlaybackRestrictionPolicyArn`:
/// `arn:aws:ivs:<region>:<account>:playback-restriction-policy/<id>`.
pub fn playback_restriction_policy_arn(region: &str, id: &str) -> String {
    resource_arn(PLAYBACK_RESTRICTION_POLICY_RESOURCE_TYPE, region, id)
}

/// The policy a create persists, from the members the request carried.
///
/// Both allow-lists are `@required` on the reported shape, and the model documents each absent
/// one as "all countries (an empty array)" and "all origins (an empty array)" — so a request
/// that named neither is persisted with the empty list rather than with no member, and every
/// read of the policy answers that one form.
pub fn playback_restriction_policy(
    arn: String,
    allowed_countries: Option<Vec<String>>,
    allowed_origins: Option<Vec<String>>,
    enable_strict_origin_enforcement: Option<bool>,
    name: Option<String>,
    tags: Option<HashMap<String, String>>,
) -> PlaybackRestrictionPolicy {
    PlaybackRestrictionPolicy {
        arn,
        allowed_countries: allowed_countries.unwrap_or_default(),
        allowed_origins: allowed_origins.unwrap_or_default(),
        enable_strict_origin_enforcement: Some(
            enable_strict_origin_enforcement.unwrap_or(STRICT_ORIGIN_ENFORCEMENT_DEFAULT),
        ),
        // "Playback-restriction-policy name. The value does not need to be unique", and the
        // model gives it no default, so a caller that sent none gets the empty string back —
        // the form every other named resource of this service reports.
        name: Some(name.unwrap_or_default()),
        tags: Some(tags.unwrap_or_default()),
    }
}

/// The playback-restriction-policy surface end to end, driven over the wire.
///
/// It lives beside the rules it exercises rather than under `tests/`, where this crate's suites
/// are declared by hand, so that the four operations this family publishes are covered by the
/// crate that owns them. Every case goes through the real front door —
/// `MultiServiceRouter::dispatch` with a restJson1 request, exactly as a signed `aws ivs` call
/// arrives — so what it asserts is the emulator's HTTP behaviour, not a handler called directly.
#[cfg(test)]
mod tests {
    use ::serde_json::{json, Value};
    use ::smithy_server_runtime::MultiServiceRouter;

    use super::STRICT_ORIGIN_ENFORCEMENT_DEFAULT;

    /// A SigV4 `Authorization` header is how a request names the service and the Region it is
    /// addressed to, so every call carries one. The signature itself is never checked here:
    /// request authentication is off unless a router turns it on.
    const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
         Credential=AKIDTESTIVS/20260101/us-east-1/ivs/aws4_request, \
         SignedHeaders=host;x-amz-date, \
         Signature=0000000000000000000000000000000000000000000000000000000000000000";

    /// The ARN prefix every playback restriction policy this emulator mints must carry, from the
    /// modelled `PlaybackRestrictionPolicyArn` pattern plus the canonical emulator account id.
    const ARN_PREFIX: &str =
        "arn:aws:ivs:us-east-1:000000000000:playback-restriction-policy/";

    /// A well-formed ARN of a policy that was never created, so the modelled pattern is satisfied
    /// and the request reaches the handler.
    const ABSENT_ARN: &str = "arn:aws:ivs:us-east-1:000000000000:playback-restriction-policy/ffffffffffff";

    /// One IVS emulator over one shared engine, reached the way the router reaches it.
    struct Ivs {
        router: MultiServiceRouter,
    }

    impl Ivs {
        fn new() -> Self {
            let engine: ::std::sync::Arc<::engine::InMemoryEngine> =
                ::std::sync::Arc::new(::engine::InMemoryEngine::new());
            let mut router = MultiServiceRouter::new();
            router.register_service(crate::EmulatedService::new(engine));
            Self { router }
        }

        /// Call one operation and answer the status, the wire error code (the restJson1 `__type`
        /// discriminator) and the parsed body.
        async fn call(&self, operation: &str, body: &Value) -> (u16, String, Value) {
            let request = ::http::Request::builder()
                .method("POST")
                .uri(format!("https://ivs.us-east-1.amazonaws.com/{operation}"))
                .header("content-type", "application/json")
                .header("authorization", AUTHORIZATION)
                .body(::bytes::Bytes::from(body.to_string()))
                .expect("the test request is well formed");
            let response = self.router.dispatch(request).await;
            let status = response.status().as_u16();
            let parsed: Value = if response.body().is_empty() {
                Value::Null
            } else {
                ::serde_json::from_slice(response.body()).unwrap_or(Value::Null)
            };
            let code = parsed
                .get("__type")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            (status, code, parsed)
        }

        /// Call one operation and require it to have succeeded, answering the body.
        async fn ok(&self, operation: &str, body: Value) -> Value {
            let (status, _, answered) = self.call(operation, &body).await;
            assert_eq!(
                status, 200,
                "case {operation} {body}: expected HTTP 200, got {status} {answered}"
            );
            answered
        }

        /// The policy one read answers.
        async fn get(&self, arn: &str) -> Value {
            self.ok("GetPlaybackRestrictionPolicy", json!({ "arn": arn })).await
                ["playbackRestrictionPolicy"]
                .clone()
        }
    }

    /// Whether `arn` satisfies the modelled `PlaybackRestrictionPolicyArn` pattern: the fixed
    /// prefix followed by a non-empty `[a-zA-Z0-9-]+` id, within the modelled 128-character bound.
    fn arn_is_well_formed(arn: &str) -> bool {
        let Some(id) = arn.strip_prefix(ARN_PREFIX) else {
            return false;
        };
        arn.len() <= 128
            && !id.is_empty()
            && id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    }

    /// RULE: what `CreatePlaybackRestrictionPolicy` persists is what every later read answers, and
    /// every member the request omitted carries the default the model documents for it.
    ///
    /// The rows differ along what the rule generalises over: which members are sent at all, how
    /// many entries each allow-list carries, the flag's value, and the size of `tags`.
    #[tokio::test]
    async fn a_created_policy_is_read_back_member_for_member() {
        let cases: Vec<(&str, Value)> = vec![
            ("no member at all", json!({})),
            (
                "named, with one allowed country",
                json!({ "name": "geo_blocked-1", "allowedCountries": ["US"] }),
            ),
            (
                "every member, with several entries in each list",
                json!({
                    "name": "everything",
                    "allowedCountries": ["US", "CA", "DE"],
                    "allowedOrigins": ["https://example.com", "https://live.example.com"],
                    "enableStrictOriginEnforcement": true,
                    "tags": { "team": "video", "env": "test" },
                }),
            ),
            (
                "both lists sent empty, which is what admits everything",
                json!({ "allowedCountries": [], "allowedOrigins": [] }),
            ),
            (
                "strict origin enforcement off, stated",
                json!({ "allowedOrigins": ["https://example.com"],
                        "enableStrictOriginEnforcement": false }),
            ),
        ];

        let ivs = Ivs::new();
        for (case, request) in cases {
            let created = ivs
                .ok("CreatePlaybackRestrictionPolicy", request.clone())
                .await["playbackRestrictionPolicy"]
                .clone();

            let arn = created["arn"].as_str().unwrap_or_default().to_string();
            assert!(
                arn_is_well_formed(&arn),
                "case {case:?}: arn must satisfy the modelled PlaybackRestrictionPolicyArn \
                 pattern, got {arn:?}"
            );
            assert_eq!(
                created.get("name").and_then(Value::as_str),
                Some(request.get("name").and_then(Value::as_str).unwrap_or("")),
                "case {case:?}: name, got {created}"
            );
            for (member, sent) in [
                ("allowedCountries", request.get("allowedCountries")),
                ("allowedOrigins", request.get("allowedOrigins")),
            ] {
                assert_eq!(
                    created.get(member),
                    Some(&sent.cloned().unwrap_or_else(|| json!([]))),
                    "case {case:?}: {member} (the model's documented default is the empty \
                     array), got {created}"
                );
            }
            assert_eq!(
                created
                    .get("enableStrictOriginEnforcement")
                    .and_then(Value::as_bool),
                Some(
                    request
                        .get("enableStrictOriginEnforcement")
                        .and_then(Value::as_bool)
                        .unwrap_or(STRICT_ORIGIN_ENFORCEMENT_DEFAULT)
                ),
                "case {case:?}: enableStrictOriginEnforcement, got {created}"
            );
            assert_eq!(
                created.get("tags").cloned().unwrap_or_else(|| json!({})),
                request.get("tags").cloned().unwrap_or_else(|| json!({})),
                "case {case:?}: tags, got {created}"
            );

            // The read answers from state, identically.
            assert_eq!(
                ivs.get(&arn).await,
                created,
                "case {case:?}: GetPlaybackRestrictionPolicy must answer the resource the create \
                 persisted"
            );
        }
    }

    /// RULE: `UpdatePlaybackRestrictionPolicy` replaces the members the request carries and leaves
    /// the ones it omits alone, on the policy the ARN names — so the resource is changed in place
    /// and every later read answers the change.
    #[tokio::test]
    async fn an_update_replaces_the_members_it_carries_and_keeps_the_rest() {
        let ivs = Ivs::new();
        let created = ivs
            .ok(
                "CreatePlaybackRestrictionPolicy",
                json!({ "name": "before", "allowedCountries": ["US"],
                        "allowedOrigins": ["https://example.com"],
                        "tags": { "team": "video" } }),
            )
            .await["playbackRestrictionPolicy"]
            .clone();
        let arn = created["arn"].as_str().unwrap_or_default().to_string();

        // The rows differ along WHICH member the update carries, one at a time and then several
        // together: every one of them replaces, and everything else is kept.
        let cases: Vec<(&str, Value)> = vec![
            ("the name alone", json!({ "name": "renamed" })),
            (
                "the countries alone",
                json!({ "allowedCountries": ["CA", "MX"] }),
            ),
            ("the origins alone", json!({ "allowedOrigins": [] })),
            (
                "the strict-origin flag alone",
                json!({ "enableStrictOriginEnforcement": true }),
            ),
            (
                "every member at once",
                json!({ "name": "final", "allowedCountries": [],
                        "allowedOrigins": ["https://other.example.com"],
                        "enableStrictOriginEnforcement": false }),
            ),
        ];

        let mut expected = created.clone();
        for (case, change) in cases {
            let mut request = change.clone();
            request["arn"] = json!(arn);
            let answered = ivs
                .ok("UpdatePlaybackRestrictionPolicy", request)
                .await["playbackRestrictionPolicy"]
                .clone();

            for (member, value) in change.as_object().expect("an object was sent") {
                expected[member] = value.clone();
            }
            assert_eq!(
                answered, expected,
                "case {case:?}: an update replaces what it carries and keeps the rest"
            );
            assert_eq!(
                ivs.get(&arn).await,
                expected,
                "case {case:?}: the change reached the stored policy, not only the answer"
            );
        }
        // The policy kept the identity it was created under and the tags the create gave it: this
        // call takes none, so it cannot have dropped them.
        assert_eq!(
            expected["arn"].as_str(),
            Some(arn.as_str()),
            "an update keeps the ARN the create minted, got {expected}"
        );
        assert_eq!(
            expected.get("tags").cloned(),
            created.get("tags").cloned(),
            "an update that takes no tags leaves the resource's tags alone, got {expected}"
        );
    }

    /// RULE: a read, an update or a delete naming a policy this store does not hold is the
    /// modelled `ResourceNotFoundException` (404), before and after one that exists.
    #[tokio::test]
    async fn a_policy_that_was_never_created_is_not_found() {
        let ivs = Ivs::new();
        for stage in ["empty store", "beside an existing policy"] {
            for (operation, body) in [
                ("GetPlaybackRestrictionPolicy", json!({ "arn": ABSENT_ARN })),
                (
                    "UpdatePlaybackRestrictionPolicy",
                    json!({ "arn": ABSENT_ARN, "name": "renamed" }),
                ),
                ("DeletePlaybackRestrictionPolicy", json!({ "arn": ABSENT_ARN })),
            ] {
                let (status, code, answered) = ivs.call(operation, &body).await;
                assert_eq!(
                    status, 404,
                    "case {stage:?} {operation}: expected HTTP 404, got {status} {answered}"
                );
                assert!(
                    code.ends_with("ResourceNotFoundException"),
                    "case {stage:?} {operation}: expected ResourceNotFoundException, got {code:?}"
                );
            }
            ivs.ok("CreatePlaybackRestrictionPolicy", json!({ "name": "present" }))
                .await;
        }
    }

    /// RULE: a delete removes the policy, so every later read of it is a not-found — and a policy
    /// a channel still names is refused with the modelled `ConflictException` (409) instead,
    /// leaving it in place.
    #[tokio::test]
    async fn a_policy_a_channel_names_cannot_be_deleted_until_nothing_names_it() {
        let ivs = Ivs::new();
        let arn = ivs
            .ok(
                "CreatePlaybackRestrictionPolicy",
                json!({ "name": "attached" }),
            )
            .await["playbackRestrictionPolicy"]["arn"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let channel = ivs
            .ok(
                "CreateChannel",
                json!({ "name": "restricted", "playbackRestrictionPolicyArn": arn }),
            )
            .await["channel"]["arn"]
            .as_str()
            .unwrap_or_default()
            .to_string();

        let (status, code, answered) = ivs
            .call("DeletePlaybackRestrictionPolicy", &json!({ "arn": arn }))
            .await;
        assert_eq!(
            status, 409,
            "case \"a channel still names it\": expected HTTP 409, got {status} {answered}"
        );
        assert!(
            code.ends_with("ConflictException"),
            "case \"a channel still names it\": expected ConflictException, got {code:?}"
        );
        assert_eq!(
            ivs.get(&arn).await["arn"].as_str(),
            Some(arn.as_str()),
            "case \"a channel still names it\": a refused delete leaves the policy in place"
        );

        // With the channel gone nothing names it, and the delete goes through.
        let (status, _, answered) = ivs.call("DeleteChannel", &json!({ "arn": channel })).await;
        assert_eq!(
            status, 204,
            "case \"the channel deleted first\": expected HTTP 204, got {status} {answered}"
        );
        let (status, _, answered) = ivs
            .call("DeletePlaybackRestrictionPolicy", &json!({ "arn": arn }))
            .await;
        assert_eq!(
            status, 204,
            "case \"nothing names it\": expected HTTP 204, got {status} {answered}"
        );
        let (status, code, answered) = ivs
            .call("GetPlaybackRestrictionPolicy", &json!({ "arn": arn }))
            .await;
        assert_eq!(
            status, 404,
            "case \"deleted\": expected the removed policy to be gone, got {status} {answered}"
        );
        assert!(
            code.ends_with("ResourceNotFoundException"),
            "case \"deleted\": expected ResourceNotFoundException, got {code:?}"
        );
    }
}
