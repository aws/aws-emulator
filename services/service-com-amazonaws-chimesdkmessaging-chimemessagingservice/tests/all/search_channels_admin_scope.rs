// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SCOPE `SearchChannels` searches in.
//!
//! RULE under test: the channels a `SearchChannels` request searches are the ones within the
//! bearer's scope — the channels it holds a membership of, plus, when the family's shared
//! `AppInstanceAdmin` directory records the bearer as an administrator of a channel's app
//! instance, every channel of that app instance
//! (`smithy_query(query="doc",shape="SearchChannels")`: "Users or bots can search across the
//! channels that they belong to. Users in the `AppInstanceAdmin` role can search across all
//! channels."). The requested `Fields` then select within that scope, unchanged.
//!
//! Every case drives real HTTP through the production router — restJson1 both ways — so
//! nothing here can pass by reading a handler's Rust types, and every answer is computed
//! from the persisted channel store plus the shared admin directory. The tables span what
//! the rule generalises over: the roles a bearer can hold (a channel's creator, a member
//! added to it, an identity with no membership at all, an identity of another app instance),
//! whether the directory records a promotion and over WHICH app instance (none, another
//! instance, the channel's own), both `SearchFieldOperator` values, membership sets of one
//! and two identities, and the promotion being WITHDRAWN again.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_chimesdkmessaging_chimemessagingservice::EmulatedService;
use service_common::chime_app_instance_admins::AppInstanceAdminDirectory;
use smithy_server_runtime::MultiServiceRouter;

// ONE percent-encoder and ONE identity registration per test binary: the sibling suites own
// them and this one shares them rather than copying.
use crate::channel_membership::publish_identities;
use crate::channel_messaging::encode;

/// The app instance whose channels the cases search.
const APP_INSTANCE: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1";
/// A second app instance, so a row can ask what a promotion over ANOTHER instance reaches.
const OTHER_APP_INSTANCE: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai2";

/// An identity of [`APP_INSTANCE`] that creates two of its channels.
const CREATOR: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/alice";
/// An identity of [`APP_INSTANCE`] added to one of the creator's channels, and the creator
/// of a channel of its own that the creator does not belong to.
const MEMBER: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/bob";
/// An identity of [`APP_INSTANCE`] that belongs to no channel at all — the one the cases
/// promote.
const ADMIN: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/grace";
/// An identity of [`APP_INSTANCE`] that belongs to no channel and is never promoted.
const OUTSIDER: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/dave";
/// An identity of [`OTHER_APP_INSTANCE`], which creates that instance's one channel.
const STRANGER: &str = "arn:aws:chime:us-east-1:111122223333:app-instance/ai2/user/heidi";

/// A fixed instant the recorded promotions carry, so nothing here reads the wall clock:
/// what the cases are about is whether the promotion EXISTS, never when it was made.
const PROMOTION_MILLIS: i64 = 1_700_000_000_000;

/// One response, reduced to the status and the JSON body.
#[derive(Debug)]
struct Reply {
    status: u16,
    body: Value,
}

/// The emulator under test: this one service mounted in the production router. Every call
/// names the bearer the case is made as, because the rule under test is about WHOSE scope
/// the search runs in.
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
        // these cases are about the scope this service searches for the bearer.
        router
            .set_request_authentication(false)
            .register_service(EmulatedService::new(Arc::clone(&engine)));
        publish_identities(&engine, &[CREATOR, MEMBER, ADMIN, OUTSIDER, STRANGER]);
        Self { router, engine }
    }

    /// Record that `identity` administers `app_instance` — what Chime SDK Identity writes
    /// into the family's shared directory on `CreateAppInstanceAdmin`. This crate's own
    /// suite can only reach its half of that hand-off, exactly as it registers an identity's
    /// existence through [`publish_identities`].
    fn record_administrator(&self, app_instance: &str, identity: &str) {
        self.engine
            .state::<AppInstanceAdminDirectory>()
            .lock()
            .promote(app_instance, identity, PROMOTION_MILLIS);
    }

    /// Withdraw that record — what the same service writes on `DeleteAppInstanceAdmin`.
    fn withdraw_administrator(&self, app_instance: &str, identity: &str) {
        let withdrawn = self
            .engine
            .state::<AppInstanceAdminDirectory>()
            .lock()
            .demote(app_instance, identity);
        assert!(
            withdrawn,
            "seeding the withdrawal: {identity} must have administered {app_instance}"
        );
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

    /// Create a channel under `app_instance` as `creator` — its first member — and answer
    /// its ARN.
    async fn channel(&self, creator: &str, app_instance: &str, name: &str) -> String {
        let reply = self
            .call(
                creator,
                "POST",
                "/channels",
                Some(&json!({
                    "AppInstanceArn": app_instance,
                    "Name": name,
                    "ClientRequestToken": name,
                })),
            )
            .await;
        assert_eq!(
            reply.status, 201,
            "seeding {name:?}: CreateChannel must answer 201, got {} {:?}",
            reply.status, reply.body
        );
        reply.body["ChannelArn"]
            .as_str()
            .unwrap_or_else(|| panic!("seeding {name:?}: expected a ChannelArn, got {:?}", reply.body))
            .to_string()
    }

    /// Add `member` to `channel` as `bearer`.
    async fn add_member(&self, bearer: &str, channel: &str, member: &str) {
        let reply = self
            .call(
                bearer,
                "POST",
                &format!("/channels/{}/memberships", encode(channel)),
                Some(&json!({ "MemberArn": member, "Type": "DEFAULT" })),
            )
            .await;
        assert_eq!(
            reply.status, 201,
            "seeding the membership of {member}: CreateChannelMembership must answer 201, got \
             {} {:?}",
            reply.status, reply.body
        );
    }

    /// Search as `bearer` on the one `SearchFieldKey` the model declares.
    async fn search(&self, bearer: &str, operator: &str, values: &[&str]) -> Reply {
        self.call(
            bearer,
            "POST",
            "/channels?operation=search",
            Some(&json!({
                "Fields": [{ "Key": "MEMBERS", "Values": values, "Operator": operator }]
            })),
        )
        .await
    }
}

/// The channel ARNs a search answer reports, sorted — the order of a page is the service's
/// own and is pinned by the pagination suites.
fn found(reply: &Reply) -> Vec<String> {
    let mut arns: Vec<String> = reply.body["Channels"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|entry| entry["ChannelArn"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    arns.sort();
    arns
}

/// Sorted, so a row's expectation is compared against [`found`]'s order.
fn sorted(arns: &[&String]) -> Vec<String> {
    let mut sorted: Vec<String> = arns.iter().map(|arn| (*arn).clone()).collect();
    sorted.sort();
    sorted
}

/// The channels every case searches over: two of [`APP_INSTANCE`]'s created by [`CREATOR`],
/// one of it created by [`MEMBER`] that the creator does not belong to, and one of
/// [`OTHER_APP_INSTANCE`].
struct Seeded {
    /// `CREATOR` and `MEMBER`.
    shared: String,
    /// `CREATOR` alone.
    creator_only: String,
    /// `MEMBER` alone.
    member_only: String,
    /// `STRANGER` alone, under [`OTHER_APP_INSTANCE`].
    other_instance: String,
}

async fn seeded(emulator: &Emulator) -> Seeded {
    let shared = emulator.channel(CREATOR, APP_INSTANCE, "scope-shared").await;
    emulator.add_member(CREATOR, &shared, MEMBER).await;
    Seeded {
        shared,
        creator_only: emulator
            .channel(CREATOR, APP_INSTANCE, "scope-creator-only")
            .await,
        member_only: emulator
            .channel(MEMBER, APP_INSTANCE, "scope-member-only")
            .await,
        other_instance: emulator
            .channel(STRANGER, OTHER_APP_INSTANCE, "scope-other-instance")
            .await,
    }
}

/// Run one row: search as `bearer` and assert the channels reported are exactly `expected`.
async fn expect_search(
    emulator: &Emulator,
    case: &str,
    bearer: &str,
    operator: &str,
    values: &[&str],
    expected: &[String],
) {
    let reply = emulator.search(bearer, operator, values).await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: SearchChannels must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    let mut want = expected.to_vec();
    want.sort();
    let got = found(&reply);
    assert_eq!(
        got, want,
        "case {case:?}: expected the channels {want:?} in the bearer's scope, got {got:?}"
    );
}

/// A bearer the admin directory holds no promotion for searches the channels it BELONGS to,
/// whatever the `Fields` name.
#[tokio::test]
async fn an_unpromoted_bearer_searches_only_the_channels_it_belongs_to() {
    let emulator = Emulator::new();
    let channels = seeded(&emulator).await;

    for (case, bearer, operator, values, expected) in [
        (
            "the creator, INCLUDES itself",
            CREATOR,
            "INCLUDES",
            vec![CREATOR],
            sorted(&[&channels.shared, &channels.creator_only]),
        ),
        (
            "the creator, INCLUDES the other member",
            CREATOR,
            "INCLUDES",
            vec![MEMBER],
            sorted(&[&channels.shared]),
        ),
        (
            "the added member, INCLUDES itself",
            MEMBER,
            "INCLUDES",
            vec![MEMBER],
            sorted(&[&channels.shared, &channels.member_only]),
        ),
        (
            "the added member, EQUALS the set of both",
            MEMBER,
            "EQUALS",
            vec![CREATOR, MEMBER],
            sorted(&[&channels.shared]),
        ),
        (
            "an identity with no membership, INCLUDES a member of two channels",
            ADMIN,
            "INCLUDES",
            vec![MEMBER],
            Vec::new(),
        ),
        (
            "an identity with no membership, EQUALS a channel's exact member set",
            ADMIN,
            "EQUALS",
            vec![CREATOR, MEMBER],
            Vec::new(),
        ),
        (
            "an identity of the other app instance, INCLUDES itself",
            STRANGER,
            "INCLUDES",
            vec![STRANGER],
            sorted(&[&channels.other_instance]),
        ),
        (
            "an identity of the other app instance, INCLUDES this one's member",
            STRANGER,
            "INCLUDES",
            vec![MEMBER],
            Vec::new(),
        ),
    ] {
        expect_search(&emulator, case, bearer, operator, &values, &expected).await;
    }
}

/// A bearer the directory records as an administrator of an app instance searches across
/// every channel of THAT app instance, and of no other; withdrawing the promotion puts it
/// back in its membership scope, and no other caller's scope moves.
#[tokio::test]
async fn an_administrator_searches_across_the_channels_of_the_app_instance_it_administers() {
    let emulator = Emulator::new();
    let channels = seeded(&emulator).await;

    // A promotion over ANOTHER app instance reaches that instance's channels and leaves
    // this one's outside the bearer's scope.
    emulator.record_administrator(OTHER_APP_INSTANCE, ADMIN);
    for (case, operator, values, expected) in [
        (
            "promoted over the other app instance, INCLUDES its member",
            "INCLUDES",
            vec![STRANGER],
            sorted(&[&channels.other_instance]),
        ),
        (
            "promoted over the other app instance, INCLUDES this one's member",
            "INCLUDES",
            vec![MEMBER],
            Vec::new(),
        ),
        (
            "promoted over the other app instance, EQUALS this one's member set",
            "EQUALS",
            vec![CREATOR, MEMBER],
            Vec::new(),
        ),
    ] {
        expect_search(&emulator, case, ADMIN, operator, &values, &expected).await;
    }

    // Promoted over THIS app instance, the same searches report its channels — including
    // the ones the administrator holds no membership of.
    emulator.record_administrator(APP_INSTANCE, ADMIN);
    for (case, operator, values, expected) in [
        (
            "an administrator, INCLUDES a member of two channels",
            "INCLUDES",
            vec![MEMBER],
            sorted(&[&channels.shared, &channels.member_only]),
        ),
        (
            "an administrator, EQUALS a two-identity member set",
            "EQUALS",
            vec![CREATOR, MEMBER],
            sorted(&[&channels.shared]),
        ),
        (
            "an administrator, EQUALS a one-identity member set",
            "EQUALS",
            vec![MEMBER],
            sorted(&[&channels.member_only]),
        ),
        (
            "an administrator, INCLUDES the creator",
            "INCLUDES",
            vec![CREATOR],
            sorted(&[&channels.shared, &channels.creator_only]),
        ),
        (
            "an administrator, INCLUDES an identity in no channel",
            "INCLUDES",
            vec![OUTSIDER],
            Vec::new(),
        ),
        (
            "an administrator of both app instances, INCLUDES the other one's member",
            "INCLUDES",
            vec![STRANGER],
            sorted(&[&channels.other_instance]),
        ),
    ] {
        expect_search(&emulator, case, ADMIN, operator, &values, &expected).await;
    }

    // Another caller's scope is its own memberships, promotion or no promotion.
    for (case, bearer, values, expected) in [
        (
            "the creator while another identity administers the app instance",
            CREATOR,
            vec![MEMBER],
            sorted(&[&channels.shared]),
        ),
        (
            "an unpromoted identity while another one administers the app instance",
            OUTSIDER,
            vec![MEMBER],
            Vec::new(),
        ),
    ] {
        expect_search(&emulator, case, bearer, "INCLUDES", &values, &expected).await;
    }

    // The scope follows the DIRECTORY: withdrawing the promotion over this app instance
    // leaves the bearer with its memberships, which are none, while the promotion over the
    // other instance still reaches that instance's channels.
    emulator.withdraw_administrator(APP_INSTANCE, ADMIN);
    for (case, values, expected) in [
        (
            "the withdrawn administrator, INCLUDES a member of two channels",
            vec![MEMBER],
            Vec::new(),
        ),
        (
            "the withdrawn administrator, INCLUDES the other app instance's member",
            vec![STRANGER],
            sorted(&[&channels.other_instance]),
        ),
    ] {
        expect_search(&emulator, case, ADMIN, "INCLUDES", &values, &expected).await;
    }
}
