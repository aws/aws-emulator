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

/// The stamp a `ListPlaybackRestrictionPolicies` page token carries, so a token issued for one
/// list cannot be replayed against another. See [`super::CHANNEL_PAGE`].
pub const PLAYBACK_RESTRICTION_POLICY_PAGE: &str = "playback-restriction-policy";

/// A `PlaybackRestrictionPolicyArn`:
/// `arn:aws:ivs:<region>:<account>:playback-restriction-policy/<id>`.
pub fn playback_restriction_policy_arn(region: &str, id: &str) -> String {
    resource_arn(PLAYBACK_RESTRICTION_POLICY_RESOURCE_TYPE, region, id)
}

/// The member an `allowedCountries` refusal names, spelled the way this service spells a
/// member in a refusal it words itself — snake_case, as the recorded multitrack and
/// rendition refusals beside it are spelled (see [`super::member_constraint_message`]).
pub const ALLOWED_COUNTRIES_MEMBER: &str = "allowed_countries";

/// What an `allowedCountries` entry failed to satisfy: the value set the member's
/// documentation states, named as the constraint this service could not express in the model.
pub const ALLOWED_COUNTRY_CONSTRAINT: &str = "invalid argument allowed country list member";

/// Every code ISO 3166-1 alpha-2 OFFICIALLY ASSIGNS, which is the value set
/// `PlaybackRestrictionPolicy$allowedCountries` admits: "A list of country codes that control
/// geoblocking restriction. Allowed values are the officially assigned ISO 3166-1 alpha-2
/// codes" (`smithy_query(query="doc", shape="CreatePlaybackRestrictionPolicyRequest",
/// member="allowedCountries")`, which links
/// <https://en.wikipedia.org/wiki/ISO_3166-1_alpha-2> for the set itself).
///
/// Source: the officially assigned entries of ISO 3166-1 alpha-2 — the 249 codes that have a
/// country, territory or area assigned to them, so the user-assigned ranges (`AA`, `QM`-`QZ`,
/// `XA`-`XZ`, `ZZ`), the exceptionally and transitionally reserved codes (`UK`, `EU`, `SU`,
/// `AN`, …) and every unassigned code are NOT here. The codes are what ISO publishes them as,
/// in upper case, and the array is kept SORTED so [`is_officially_assigned_country_code`] can
/// binary-search it.
pub const OFFICIALLY_ASSIGNED_COUNTRY_CODES: [&str; 249] = [
    "AD", "AE", "AF", "AG", "AI", "AL", "AM", "AO", "AQ", "AR", "AS", "AT", "AU", "AW", "AX",
    "AZ", "BA", "BB", "BD", "BE", "BF", "BG", "BH", "BI", "BJ", "BL", "BM", "BN", "BO", "BQ",
    "BR", "BS", "BT", "BV", "BW", "BY", "BZ", "CA", "CC", "CD", "CF", "CG", "CH", "CI", "CK",
    "CL", "CM", "CN", "CO", "CR", "CU", "CV", "CW", "CX", "CY", "CZ", "DE", "DJ", "DK", "DM",
    "DO", "DZ", "EC", "EE", "EG", "EH", "ER", "ES", "ET", "FI", "FJ", "FK", "FM", "FO", "FR",
    "GA", "GB", "GD", "GE", "GF", "GG", "GH", "GI", "GL", "GM", "GN", "GP", "GQ", "GR", "GS",
    "GT", "GU", "GW", "GY", "HK", "HM", "HN", "HR", "HT", "HU", "ID", "IE", "IL", "IM", "IN",
    "IO", "IQ", "IR", "IS", "IT", "JE", "JM", "JO", "JP", "KE", "KG", "KH", "KI", "KM", "KN",
    "KP", "KR", "KW", "KY", "KZ", "LA", "LB", "LC", "LI", "LK", "LR", "LS", "LT", "LU", "LV",
    "LY", "MA", "MC", "MD", "ME", "MF", "MG", "MH", "MK", "ML", "MM", "MN", "MO", "MP", "MQ",
    "MR", "MS", "MT", "MU", "MV", "MW", "MX", "MY", "MZ", "NA", "NC", "NE", "NF", "NG", "NI",
    "NL", "NO", "NP", "NR", "NU", "NZ", "OM", "PA", "PE", "PF", "PG", "PH", "PK", "PL", "PM",
    "PN", "PR", "PS", "PT", "PW", "PY", "QA", "RE", "RO", "RS", "RU", "RW", "SA", "SB", "SC",
    "SD", "SE", "SG", "SH", "SI", "SJ", "SK", "SL", "SM", "SN", "SO", "SR", "SS", "ST", "SV",
    "SX", "SY", "SZ", "TC", "TD", "TF", "TG", "TH", "TJ", "TK", "TL", "TM", "TN", "TO", "TR",
    "TT", "TV", "TW", "TZ", "UA", "UG", "UM", "US", "UY", "UZ", "VA", "VC", "VE", "VG", "VI",
    "VN", "VU", "WF", "WS", "YE", "YT", "ZA", "ZM", "ZW",
];

/// Whether `code` is one of [`OFFICIALLY_ASSIGNED_COUNTRY_CODES`]. The comparison is exact:
/// the set ISO publishes is the upper-case spellings, so nothing else is a member of it.
pub fn is_officially_assigned_country_code(code: &str) -> bool {
    OFFICIALLY_ASSIGNED_COUNTRY_CODES.binary_search(&code).is_ok()
}

/// Refuse an `allowedCountries` list carrying a code ISO 3166-1 does not officially assign,
/// returning the message to put on a `ValidationException`.
///
/// The member's two-character `@length` is all the model can state, so the VALUE set its
/// documentation states is checked here, by every operation that takes the member, before
/// anything is written — a geoblocking rule built on a code no viewer presents is exactly what
/// the service refuses at admission.
pub fn check_allowed_countries(allowed_countries: Option<&[String]>) -> Result<(), String> {
    let offending = allowed_countries
        .unwrap_or_default()
        .iter()
        .any(|code| !is_officially_assigned_country_code(code));
    match offending {
        true => Err(member_constraint_message(
            ALLOWED_COUNTRIES_MEMBER,
            ALLOWED_COUNTRY_CONSTRAINT,
        )),
        false => Ok(()),
    }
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

/// The `PlaybackRestrictionPolicySummary` projection of a persisted policy: every member that
/// shape declares, read off the stored resource. The summary and the detail shape declare the
/// same members
/// (`smithy_query(query="shape",shape="PlaybackRestrictionPolicy,PlaybackRestrictionPolicySummary")`),
/// so the projection is the whole resource rather than a subset of it.
pub fn playback_restriction_policy_summary(
    policy: &PlaybackRestrictionPolicy,
) -> PlaybackRestrictionPolicySummary {
    PlaybackRestrictionPolicySummary {
        arn: policy.arn.clone(),
        allowed_countries: policy.allowed_countries.clone(),
        allowed_origins: policy.allowed_origins.clone(),
        enable_strict_origin_enforcement: policy.enable_strict_origin_enforcement,
        name: policy.name.clone(),
        tags: policy.tags.clone(),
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

        /// Every policy the list reports, walked page by page with `max_results` per page.
        async fn list_all(&self, max_results: Option<u32>) -> Vec<Value> {
            let mut all = Vec::new();
            let mut next_token: Option<String> = None;
            loop {
                let mut request = json!({});
                if let Some(max_results) = max_results {
                    request["maxResults"] = json!(max_results);
                }
                if let Some(token) = next_token {
                    request["nextToken"] = json!(token);
                }
                let page = self.ok("ListPlaybackRestrictionPolicies", request).await;
                all.extend(
                    page["playbackRestrictionPolicies"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default(),
                );
                next_token = page
                    .get("nextToken")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                if next_token.is_none() {
                    return all;
                }
            }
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
        // The refusal's sentence: the action it refused and the ARN the request named, with
        // nothing spelled between them for this operation.
        assert_eq!(
            answered.get("message").and_then(Value::as_str),
            Some(
                format!(
                    "Unable to perform ivs:DeletePlaybackRestrictionPolicy while {arn} is \
                     still attached to a channel"
                )
                .as_str()
            ),
            "case \"a channel still names it\": the conflict sentence, got {answered}"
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

    /// The sentence a refused `allowedCountries` entry is stated in, for every operation that
    /// takes the member.
    const INVALID_COUNTRY_MESSAGE: &str = "Request member: allowed_countries failed to satisfy \
                                           the constraints: invalid argument allowed country \
                                           list member";

    /// Country codes ISO 3166-1 alpha-2 does NOT officially assign, as lists a request may
    /// send: user-assigned codes from each user-assignable range, reserved codes, a code that
    /// is not assigned at all, and a refused code sitting beside accepted ones. Every row is
    /// two characters, so the member's modelled `@length` cannot be what refuses it.
    fn refused_country_lists() -> Vec<(&'static str, Value)> {
        vec![
            ("the user-assigned code ZZ", json!(["ZZ"])),
            ("the user-assignable code AA", json!(["AA"])),
            ("a code from the user-assignable QM-QZ range", json!(["QZ"])),
            ("a code from the user-assignable XA-XZ range", json!(["XK"])),
            ("the exceptionally reserved UK", json!(["UK"])),
            ("the transitionally reserved SU", json!(["SU"])),
            ("a code ISO assigns to nothing", json!(["ZR"])),
            (
                "one refused code after accepted ones",
                json!(["US", "CA", "ZZ"]),
            ),
            ("one refused code before accepted ones", json!(["XX", "DE"])),
        ]
    }

    /// Country codes ISO 3166-1 alpha-2 DOES officially assign, as lists a request may send —
    /// including entries from the ends of the catalog and ones no failing check cited.
    fn accepted_country_lists() -> Vec<(&'static str, Value)> {
        vec![
            ("the empty list, which admits every country", json!([])),
            ("the first code of the catalog", json!(["AD"])),
            ("the last code of the catalog", json!(["ZW"])),
            ("a territory rather than a country", json!(["AQ"])),
            (
                "several, including codes assigned after the original set",
                json!(["BQ", "CW", "SS", "SX"]),
            ),
            ("the code the positive control uses", json!(["US"])),
        ]
    }

    /// RULE: an `allowedCountries` entry is admitted only if ISO 3166-1 alpha-2 officially
    /// assigns it — the member's two-character length is not the whole rule — so
    /// `CreatePlaybackRestrictionPolicy` refuses a list carrying anything else with the
    /// modelled `ValidationException` (400) and persists no policy.
    #[tokio::test]
    async fn a_create_refuses_a_country_code_iso_does_not_officially_assign() {
        let ivs = Ivs::new();
        for (case, allowed_countries) in refused_country_lists() {
            let body = json!({ "name": "rejected", "allowedCountries": allowed_countries });
            let (status, code, answered) = ivs.call("CreatePlaybackRestrictionPolicy", &body).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} {answered}"
            );
            assert!(
                code.ends_with("ValidationException"),
                "case {case:?}: expected ValidationException, got {code:?}"
            );
            assert_eq!(
                answered.get("message").and_then(Value::as_str),
                Some(INVALID_COUNTRY_MESSAGE),
                "case {case:?}: the validation sentence, got {answered}"
            );
            assert_eq!(
                ivs.list_all(None).await,
                Vec::<Value>::new(),
                "case {case:?}: a refused create must persist no policy"
            );
        }

        // The positive control: the same call with officially assigned codes creates the
        // policy and reads back exactly the list it sent.
        for (case, allowed_countries) in accepted_country_lists() {
            let created = ivs
                .ok(
                    "CreatePlaybackRestrictionPolicy",
                    json!({ "name": "accepted", "allowedCountries": allowed_countries }),
                )
                .await["playbackRestrictionPolicy"]
                .clone();
            let arn = created["arn"].as_str().unwrap_or_default().to_string();
            assert_eq!(
                ivs.get(&arn).await.get("allowedCountries"),
                Some(&allowed_countries),
                "case {case:?}: an accepted list is persisted as sent"
            );
        }
    }

    /// RULE, on the other operation that takes the member: `UpdatePlaybackRestrictionPolicy`
    /// refuses the same lists the create refuses, leaving the stored policy untouched, and
    /// applies the ones it admits.
    #[tokio::test]
    async fn an_update_refuses_a_country_code_iso_does_not_officially_assign() {
        let ivs = Ivs::new();
        let created = ivs
            .ok(
                "CreatePlaybackRestrictionPolicy",
                json!({ "name": "before", "allowedCountries": ["US"] }),
            )
            .await["playbackRestrictionPolicy"]
            .clone();
        let arn = created["arn"].as_str().unwrap_or_default().to_string();

        for (case, allowed_countries) in refused_country_lists() {
            let body = json!({ "arn": arn, "allowedCountries": allowed_countries });
            let (status, code, answered) = ivs.call("UpdatePlaybackRestrictionPolicy", &body).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} {answered}"
            );
            assert!(
                code.ends_with("ValidationException"),
                "case {case:?}: expected ValidationException, got {code:?}"
            );
            assert_eq!(
                answered.get("message").and_then(Value::as_str),
                Some(INVALID_COUNTRY_MESSAGE),
                "case {case:?}: the validation sentence, got {answered}"
            );
            assert_eq!(
                ivs.get(&arn).await,
                created,
                "case {case:?}: a refused update must change nothing"
            );
        }

        for (case, allowed_countries) in accepted_country_lists() {
            let answered = ivs
                .ok(
                    "UpdatePlaybackRestrictionPolicy",
                    json!({ "arn": arn, "allowedCountries": allowed_countries }),
                )
                .await["playbackRestrictionPolicy"]
                .clone();
            assert_eq!(
                answered.get("allowedCountries"),
                Some(&allowed_countries),
                "case {case:?}: an accepted list replaces the stored one"
            );
        }
    }

    /// RULE: `ListPlaybackRestrictionPolicies` reports the policies this store holds, every
    /// member of each read off the persisted resource, in one stable order — and it serves
    /// them a page at a time, so walking the pages yields the same set whatever the page size.
    ///
    /// The rows differ along the page size, from one policy per page up to more than the store
    /// holds.
    #[tokio::test]
    async fn the_list_reports_every_persisted_policy_page_by_page() {
        let ivs = Ivs::new();
        assert_eq!(
            ivs.list_all(None).await,
            Vec::<Value>::new(),
            "case \"an empty store\": the list reports nothing"
        );

        let mut created: Vec<Value> = Vec::new();
        for index in 0..5u32 {
            created.push(
                ivs.ok(
                    "CreatePlaybackRestrictionPolicy",
                    json!({ "name": format!("policy-{index}"),
                            "allowedCountries": ["US", "CA"],
                            "allowedOrigins": ["https://example.com"],
                            "tags": { "index": index.to_string() } }),
                )
                .await["playbackRestrictionPolicy"]
                .clone(),
            );
        }
        // The list's order is the ARN order the store keeps, which is what makes a page token
        // able to resume exactly where the previous page stopped.
        created.sort_by_key(|policy| policy["arn"].as_str().unwrap_or_default().to_string());

        for case in [None, Some(1), Some(2), Some(5), Some(100)] {
            assert_eq!(
                ivs.list_all(case).await,
                created,
                "case {case:?}: every page size reports the same policies, as persisted"
            );
        }

        // A token this service did not issue is a bad request, not an empty page.
        let (status, code, answered) = ivs
            .call(
                "ListPlaybackRestrictionPolicies",
                &json!({ "nextToken": "deadbeef" }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case \"a token this service never issued\": expected HTTP 400, got {status} \
             {answered}"
        );
        assert!(
            code.ends_with("ValidationException"),
            "case \"a token this service never issued\": expected ValidationException, got \
             {code:?}"
        );
    }

    /// The catalog is searched by bisection, which needs it sorted; and a duplicate would mean
    /// a code was entered twice rather than the one it should have been.
    #[test]
    fn the_country_catalog_is_sorted_and_free_of_duplicates() {
        let codes = super::OFFICIALLY_ASSIGNED_COUNTRY_CODES;
        for pair in codes.windows(2) {
            assert!(
                pair[0] < pair[1],
                "case {pair:?}: the catalog must be sorted and hold each code once"
            );
        }
        for code in codes {
            assert!(
                code.len() == 2 && code.bytes().all(|byte| byte.is_ascii_uppercase()),
                "case {code:?}: every entry is an upper-case alpha-2 code"
            );
            assert!(
                super::is_officially_assigned_country_code(code),
                "case {code:?}: every catalog entry is found by the lookup"
            );
        }
    }
}
