// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHO may destroy a Chime SDK Messaging channel: `DeleteChannel`.
//!
//! Every case drives real HTTP through the production router — restJson1 request on the
//! wire in, restJson1 response out — so nothing here can pass by reading a handler's Rust
//! types directly, and every verdict is computed from the one persisted channel store plus
//! the family's shared app-instance ADMIN directory.
//!
//! The rule under test: destroying the channel is a write to the channel's own
//! configuration taken to its end, so the caller named by `x-amz-chime-bearer` must
//! MODERATE the channel or ADMINISTER the channel's app instance; every other bearer is
//! refused the modelled `ForbiddenException` and the channel, its messages and its
//! memberships are still exactly where they were for every later reader.
//!
//! The tables span what that rule generalises over: every role a caller can hold on a
//! channel (its creator — its first moderator —, a member promoted to moderator, an
//! identity recorded as an administrator of the app instance, a plain member, a banned
//! member, an identity of the app instance with no role at all, an `AppInstanceBot` with no
//! role, and an identity of a DIFFERENT app instance), both `ChannelPrivacy` values and
//! both `ChannelMode` values — and, in the second test, the ROLE CHANGING under a caller
//! that was refused a moment earlier.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmessaging_chimemessagingservice::EmulatedService;
use service_common::chime_app_instance_admins::AppInstanceAdminDirectory;
use smithy_server_runtime::MultiServiceRouter;

// ONE percent-encoder per test binary: the `@httpLabel` encoding rule lives in
// `channel_messaging.rs`, which this suite shares rather than copying. The identity
// registration is the messaging suites' one way of recording that an identity EXISTS.
use crate::channel_membership::{publish_identities, APP_INSTANCE, BOT, CREATOR, MEMBER, OUTSIDER};
use crate::channel_messaging::encode;

/// A second app instance, so a row can ask what an identity of ANOTHER app instance may do
/// to this one's channel.
const OTHER_APP_INSTANCE: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai2";
/// An identity of [`APP_INSTANCE`] the creator adds and then promotes to moderator.
const PROMOTED: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/erin";
/// An identity of [`APP_INSTANCE`] the creator bans from the channel.
const BANNED: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/frank";
/// An identity of [`APP_INSTANCE`] recorded as an administrator of it.
const ADMIN: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/grace";
/// An identity of [`OTHER_APP_INSTANCE`], which holds nothing over this one's channels.
const STRANGER: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai2/user/heidi";

/// The `Message` this service words every authorization refusal with, whatever the
/// caller's role.
const INSUFFICIENT_ACCESS: &str = "You do not have sufficient access to perform this action.";

/// A fixed instant the recorded promotions carry, so nothing here reads the wall clock:
/// what the cases are about is whether the promotion EXISTS, never when it was made.
const PROMOTION_MILLIS: i64 = 1_700_000_000_000;

/// One response, reduced to the three things the wire contract pins: the HTTP status, the
/// restJson1 `__type` discriminator and the `Message`.
#[derive(Debug)]
struct Reply {
    status: u16,
    body: Value,
}

impl Reply {
    fn error_code(&self) -> &str {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or("<no __type>")
    }

    fn error_message(&self) -> &str {
        self.body
            .get("Message")
            .and_then(Value::as_str)
            .unwrap_or("<no Message>")
    }
}

/// The emulator under test: this one service mounted in the production router. Every call
/// names the bearer the case is made as, because the rule under test is about WHO is
/// calling.
struct Emulator {
    router: MultiServiceRouter,
    /// The engine the service was mounted on, kept so a case can record the app-instance
    /// ADMIN role the way Chime SDK Identity records it.
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        // ONE shared engine, exactly as `router/src/lib.rs` builds it, so every request in
        // a case observes the same store.
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signature verification is the emulator's own concern and is exercised elsewhere;
        // these cases are about the service's authorization of the bearer.
        router
            .set_request_authentication(false)
            .register_service(EmulatedService::new(Arc::clone(&engine)));
        publish_identities(
            &engine,
            &[
                CREATOR, MEMBER, OUTSIDER, BOT, PROMOTED, BANNED, ADMIN, STRANGER,
            ],
        );
        Self { router, engine }
    }

    /// Record that `identity` administers `app_instance` — what Chime SDK Identity writes
    /// into the family's shared directory on `CreateAppInstanceAdmin`. This crate's own
    /// suite can only reach its half of that hand-off (the cross-service suites under
    /// `core/router/tests/all/` drive the other half, where the promotion travels from a
    /// real `CreateAppInstanceAdmin`), exactly as it registers an identity's existence
    /// through [`publish_identities`].
    fn record_administrator(&self, app_instance: &str, identity: &str) {
        self.engine
            .state::<AppInstanceAdminDirectory>()
            .lock()
            .promote(app_instance, identity, PROMOTION_MILLIS);
    }

    async fn call(&self, bearer: &str, method: &str, uri: &str, body: Option<&Value>) -> Reply {
        let bytes = match body {
            Some(value) => Bytes::from(serde_json::to_vec(value).expect("serialize the request")),
            None => Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(uri)
            .header("host", "messaging-chime.us-east-1.amazonaws.com")
            // The SigV4 credential scope is what routes a request to its service.
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 Credential=AKIDTEST/20260101/us-east-1/chime/aws4_request, \
                 SignedHeaders=host, Signature=0000",
            )
            .header("content-type", "application/json")
            .header("x-amz-chime-bearer", bearer)
            .body(bytes)
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let body = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        Reply { status, body }
    }

    /// Create a channel as [`CREATOR`] — its first member and first moderator — and return
    /// its ARN.
    async fn channel(&self, case: &str, token: &str, privacy: &str, mode: &str) -> String {
        let reply = self
            .call(
                CREATOR,
                "POST",
                "/channels",
                Some(&json!({
                    "AppInstanceArn": APP_INSTANCE,
                    "Name": token,
                    "Privacy": privacy,
                    "Mode": mode,
                    "ClientRequestToken": token,
                })),
            )
            .await;
        assert_eq!(
            reply.status, 201,
            "case {case:?}: CreateChannel must answer 201, got {} {:?}",
            reply.status, reply.body
        );
        reply.body["ChannelArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: CreateChannel must return a ChannelArn"))
            .to_string()
    }

    /// Add `member` to `channel` as [`CREATOR`].
    async fn add_member(&self, case: &str, channel: &str, member: &str) {
        let reply = self
            .call(
                CREATOR,
                "POST",
                &format!("/channels/{}/memberships", encode(channel)),
                Some(&json!({ "MemberArn": member, "Type": "DEFAULT" })),
            )
            .await;
        assert_eq!(
            reply.status, 201,
            "case {case:?}: seeding the membership of {member} must answer 201, got {} {:?}",
            reply.status, reply.body
        );
    }

    /// Promote `moderator` on `channel` as [`CREATOR`].
    async fn add_moderator(&self, case: &str, channel: &str, moderator: &str) {
        let reply = self
            .call(
                CREATOR,
                "POST",
                &format!("/channels/{}/moderators", encode(channel)),
                Some(&json!({ "ChannelModeratorArn": moderator })),
            )
            .await;
        assert_eq!(
            reply.status, 201,
            "case {case:?}: promoting {moderator} must answer 201, got {} {:?}",
            reply.status, reply.body
        );
    }

    /// Ban `member` from `channel` as [`CREATOR`].
    async fn ban(&self, case: &str, channel: &str, member: &str) {
        let reply = self
            .call(
                CREATOR,
                "POST",
                &format!("/channels/{}/bans", encode(channel)),
                Some(&json!({ "MemberArn": member })),
            )
            .await;
        assert_eq!(
            reply.status, 201,
            "case {case:?}: banning {member} must answer 201, got {} {:?}",
            reply.status, reply.body
        );
    }

    /// Send one message to `channel` as [`CREATOR`], so a destroyed channel is observably
    /// a destroyed message history too.
    async fn send(&self, case: &str, channel: &str, token: &str, content: &str) {
        let reply = self
            .call(
                CREATOR,
                "POST",
                &format!("/channels/{}/messages", encode(channel)),
                Some(&json!({
                    "Content": content,
                    "Type": "STANDARD",
                    "Persistence": "PERSISTENT",
                    "ClientRequestToken": token,
                })),
            )
            .await;
        assert_eq!(
            reply.status, 201,
            "case {case:?}: SendChannelMessage must answer 201, got {} {:?}",
            reply.status, reply.body
        );
    }

    async fn delete(&self, bearer: &str, channel: &str) -> Reply {
        self.call(bearer, "DELETE", &format!("/channels/{}", encode(channel)), None)
            .await
    }

    async fn describe(&self, bearer: &str, channel: &str) -> Reply {
        self.call(bearer, "GET", &format!("/channels/{}", encode(channel)), None)
            .await
    }

    async fn list_messages(&self, bearer: &str, channel: &str) -> Reply {
        self.call(
            bearer,
            "GET",
            &format!("/channels/{}/messages", encode(channel)),
            None,
        )
        .await
    }
}

/// Assert that `channel` is still there with the messages it was given: the two readers a
/// refused deletion must leave untouched.
async fn still_holds(emulator: &Emulator, case: &str, channel: &str, messages: usize) {
    let described = emulator.describe(CREATOR, channel).await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: a refused DeleteChannel must leave the channel readable, got {} {:?}",
        described.status, described.body
    );
    assert_eq!(
        described.body["Channel"]["ChannelArn"].as_str(),
        Some(channel),
        "case {case:?}: DescribeChannel must still report the channel, got {:?}",
        described.body
    );
    let listed = emulator.list_messages(CREATOR, channel).await;
    assert_eq!(
        listed.status, 200,
        "case {case:?}: a refused DeleteChannel must leave the messages readable, got {} {:?}",
        listed.status, listed.body
    );
    let held = listed.body["ChannelMessages"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default();
    assert_eq!(
        held, messages,
        "case {case:?}: expected the channel to still hold {messages} message(s), got {held} \
         ({:?})",
        listed.body
    );
}

/// Assert that `channel` is gone for every later reader, messages and all.
async fn is_gone(emulator: &Emulator, case: &str, channel: &str) {
    for (reader, reply) in [
        ("DescribeChannel", emulator.describe(CREATOR, channel).await),
        (
            "ListChannelMessages",
            emulator.list_messages(CREATOR, channel).await,
        ),
    ] {
        assert_eq!(
            (reply.status, reply.error_code()),
            (403, "ForbiddenException"),
            "case {case:?}: {reader} on a deleted channel must answer 403 ForbiddenException, \
             got {} {:?}",
            reply.status,
            reply.body
        );
    }
}

/// RULE: `DeleteChannel` destroys the channel only for a bearer that MODERATES it or
/// ADMINISTERS the channel's app instance; every other bearer — a plain member, a banned
/// member, an identity of the app instance with no role on the channel, an identity of
/// another app instance — is refused the modelled 403 `ForbiddenException` carrying this
/// service's insufficient-access sentence, and the refused request destroys nothing: the
/// channel and its messages are still reported by every later read.
#[tokio::test]
async fn deleting_a_channel_takes_a_moderator_or_an_app_instance_administrator() {
    let emulator = Emulator::new();
    emulator.record_administrator(APP_INSTANCE, ADMIN);

    // (case, the bearer the deletion is made as, whether the action is theirs)
    let callers: [(&str, &str, bool); 8] = [
        ("the channel's creator, its first moderator", CREATOR, true),
        ("a member the creator promoted to moderator", PROMOTED, true),
        (
            "an identity recorded as an administrator of the channel's app instance",
            ADMIN,
            true,
        ),
        ("a plain member of the channel", MEMBER, false),
        ("a member banned from the channel", BANNED, false),
        (
            "an identity of the app instance with no role on the channel",
            OUTSIDER,
            false,
        ),
        ("an AppInstanceBot with no role on the channel", BOT, false),
        ("an identity of a different app instance", STRANGER, false),
    ];
    // (case, Privacy, Mode) — the channel the deletion is attempted on, spanning both
    // modelled `ChannelPrivacy` values and both `ChannelMode` values.
    let shapes: [(&str, &str, &str); 2] = [
        ("a public unrestricted channel", "PUBLIC", "UNRESTRICTED"),
        ("a private restricted channel", "PRIVATE", "RESTRICTED"),
    ];
    /// How many messages each channel is seeded with, so "the history went with the
    /// channel" is observable in both directions.
    const SEEDED_MESSAGES: usize = 2;

    for (caller_index, (caller_case, bearer, allowed)) in callers.into_iter().enumerate() {
        for (shape_index, (shape_case, privacy, mode)) in shapes.into_iter().enumerate() {
            let case = format!("{caller_case}, on {shape_case}");
            let token = format!("del-{caller_index}-{shape_index}");
            // Each row gets its own channel, so no row depends on what another left
            // behind, and every row's channel carries the same roles.
            let channel = emulator.channel(&case, &token, privacy, mode).await;
            emulator.add_member(&case, &channel, MEMBER).await;
            emulator.add_member(&case, &channel, PROMOTED).await;
            emulator.add_moderator(&case, &channel, PROMOTED).await;
            // A ban takes the identity out of the channel, which is the role this row is
            // about.
            emulator.ban(&case, &channel, BANNED).await;
            for index in 0..SEEDED_MESSAGES {
                emulator
                    .send(&case, &channel, &format!("{token}-m{index}"), "last words")
                    .await;
            }

            let reply = emulator.delete(bearer, &channel).await;
            if allowed {
                assert_eq!(
                    reply.status, 204,
                    "case {case:?}: expected HTTP 204 from DeleteChannel, got {} {:?}",
                    reply.status, reply.body
                );
                is_gone(&emulator, &case, &channel).await;
            } else {
                // The refusal is worded the way every channel-configuration write words
                // it: what decides the verdict is the role the caller holds, so a banned
                // caller is told no more than a caller with no role at all.
                assert_eq!(
                    (reply.status, reply.error_code(), reply.error_message()),
                    (403, "ForbiddenException", INSUFFICIENT_ACCESS),
                    "case {case:?}: expected HTTP 403 ForbiddenException \
                     {INSUFFICIENT_ACCESS:?} from DeleteChannel, got {} {:?}",
                    reply.status,
                    reply.body
                );
                still_holds(&emulator, &case, &channel, SEEDED_MESSAGES).await;
            }
        }
    }
}

/// RULE: the verdict follows the roles the store RECORDS, not the caller's identity — a
/// plain member refused the deletion gains it the moment it is promoted to moderator, and
/// an identity refused it gains it the moment it is recorded as an administrator OF THAT
/// channel's app instance, while a promotion over another app instance leaves it refused.
#[tokio::test]
async fn the_deletion_follows_the_roles_the_store_records() {
    let emulator = Emulator::new();

    // A member is refused, and the same call succeeds once it moderates the channel.
    let by_promotion = emulator
        .channel("the promoted member", "roles-moderator", "PUBLIC", "UNRESTRICTED")
        .await;
    emulator
        .add_member("the promoted member", &by_promotion, MEMBER)
        .await;
    let as_member = emulator.delete(MEMBER, &by_promotion).await;
    assert_eq!(
        (as_member.status, as_member.error_code()),
        (403, "ForbiddenException"),
        "case {:?}: a plain member must be refused, got {} {:?}",
        "the promoted member",
        as_member.status,
        as_member.body
    );
    emulator
        .add_moderator("the promoted member", &by_promotion, MEMBER)
        .await;
    let as_moderator = emulator.delete(MEMBER, &by_promotion).await;
    assert_eq!(
        as_moderator.status, 204,
        "case {:?}: the promoted moderator must be served the deletion, got {} {:?}",
        "the promoted member",
        as_moderator.status,
        as_moderator.body
    );
    is_gone(&emulator, "the promoted member", &by_promotion).await;

    // An identity with no role is refused; a promotion over ANOTHER app instance leaves it
    // refused; the promotion over this channel's app instance serves it.
    let by_administration = emulator
        .channel("the recorded administrator", "roles-admin", "PRIVATE", "RESTRICTED")
        .await;
    emulator
        .send("the recorded administrator", &by_administration, "roles-admin-m0", "kept")
        .await;
    for (case, recorded) in [
        ("before any promotion", None),
        (
            "promoted over another app instance",
            Some(OTHER_APP_INSTANCE),
        ),
    ] {
        if let Some(app_instance) = recorded {
            emulator.record_administrator(app_instance, ADMIN);
        }
        let refused = emulator.delete(ADMIN, &by_administration).await;
        assert_eq!(
            (refused.status, refused.error_code(), refused.error_message()),
            (403, "ForbiddenException", INSUFFICIENT_ACCESS),
            "case {case:?}: expected HTTP 403 ForbiddenException {INSUFFICIENT_ACCESS:?}, got \
             {} {:?}",
            refused.status,
            refused.body
        );
        still_holds(&emulator, case, &by_administration, 1).await;
    }

    emulator.record_administrator(APP_INSTANCE, ADMIN);
    let as_admin = emulator.delete(ADMIN, &by_administration).await;
    assert_eq!(
        as_admin.status, 204,
        "case {:?}: the recorded administrator must be served the deletion, got {} {:?}",
        "promoted over the channel's app instance",
        as_admin.status,
        as_admin.body
    );
    is_gone(
        &emulator,
        "promoted over the channel's app instance",
        &by_administration,
    )
    .await;
}
