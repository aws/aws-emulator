// SPDX-License-Identifier: CC0-1.0

//! An Event API whose authorization providers include `AMAZON_COGNITO_USER_POOLS`, driven end
//! to end over the sockets it publishes, with tokens a user pool of this emulator really
//! minted.
//!
//! The rules these rows assert, one level above any single API, namespace or user:
//!
//! > A call on an Event API's data plane whose authorization modes include
//! > `AMAZON_COGNITO_USER_POOLS` is decided by the TOKEN it presents: it is served only where
//! > that value is a compact JWS issued by a user pool the API's own `authProviders` names and
//! > whose signature checks out against the key set that pool publishes. A token of any other
//! > pool — one this emulator holds and this API does not configure included — authorizes
//! > nobody: the call is refused `UnauthorizedException` (HTTP 401 on the publish route, the
//! > matching error frame on the real-time socket), nothing is published and no subscription is
//! > recorded.
//! > What an admitted token CLAIMS is who the call speaks for, and a channel namespace's
//! > handler reads it as `ctx.identity`: its whole claim set under `claims`, the subject it
//! > names as `sub`, the user's own name as `username` and the groups it claims as `groups`
//! > (`null` for a user in none). So an `onPublish` handler can stamp or gate each event by the
//! > publisher, and an `onSubscribe` handler can refuse a subscribe the caller's own identity
//! > does not entitle it to.
//! > An Event API resolves a call by the auth TYPE its modes name, so `authProviders` sets
//! > `AMAZON_COGNITO_USER_POOLS` up ONCE, for one pool: a configuration naming a second
//! > provider of that type is refused `BadRequestException` (400) and changes nothing, so the
//! > pool the API was created with keeps deciding its calls.
//!
//! The rows span what those rules generalise over: the token KIND (an identity token, whose
//! user name travels in the pool's namespaced claim, and an access token, whose travels in the
//! plain one), how many groups the user is in (two, one, none), which call presents the token
//! (a connection, a subscribe, a publish), how many pools the API configures (one, two) and
//! what makes a value no token this API accepts (a token of a second pool this emulator holds,
//! a token of this API's own pool whose claim set was rewritten after signing, a value that is
//! no token at all, and no material at all), and how many providers of the one type a
//! configuration names (one, two).
//!
//! Nothing asserted here is a value this emulator filled in for the assertion's sake: every
//! token is one `AdminInitiateAuth` minted for a user of a pool this suite created through
//! Amazon Cognito user pools' own operations, and every expected identity member is read off
//! that token's own claim set.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_api_data_plane::{
    auth_subprotocols, create_configured_event_api, create_namespace_body, delivered_to, exchange,
    handshake, post_with_fields, ClientSocket, EventApi,
};
use crate::graphql_api_user_pool_authorization::{
    claims_of, emulator, id_token, pool_with_client, sign_in, user_in_groups, with_rewritten_claims,
};

/// The Region the pools and the APIs of this suite are created in.
const REGION: &str = "us-west-2";

/// The channel namespace whose `onPublish` reports the publisher, and a channel of it.
const STAMPED: &str = "stamped";
const STAMPED_CHANNEL: &str = "/stamped/orders";

/// The channel namespace whose `onSubscribe` admits only the caller's OWN channel.
const INBOX: &str = "inbox";

/// The subscription id a subscriber makes its subscription under.
const SUBSCRIPTION_ID: &str = "sub-1";

/// The fixed sentence a configuration setting one authorization type up twice is refused with;
/// the service's own copy is `state::DUPLICATE_EVENT_AUTH_TYPE_MESSAGE`.
const DUPLICATE_AUTH_TYPE: &str = "Event API configuration contains a duplicate auth type.";

/// The refusal every unauthorized call on this plane earns: the status the publish route
/// answers and the class both endpoints name. The service's own copies are
/// `service::event_api::UNAUTHORIZED_ERROR_TYPE` and the `401` its model declares for
/// `UnauthorizedException`.
const UNAUTHORIZED_STATUS: u16 = 401;
const UNAUTHORIZED: &str = "UnauthorizedException";
const UNAUTHORIZED_MESSAGE: &str = "You are not authorized to make this call.";

/// The class and the sentence a call a namespace's HANDLER refused is denied with; the
/// service's own copies are `service::event_api::realtime`'s `HANDLER_DENIAL_ERROR_TYPE` and
/// `service::event_api::publish::not_authorized_message`.
const HANDLER_DENIAL: &str = "Unauthorized";
fn not_authorized_to(channel: &str) -> String {
    format!("Not authorized to access channel {channel}")
}

/// The groups the users of this suite are put in. Each user is put in groups of its own,
/// because a pool holds one group of a given name.
const ADMINS: &str = "Admins";
const EDITORS: &str = "Editors";
const READERS: &str = "Readers";

/// The namespace's `onPublish`, which publishes each event with what `ctx.identity` reports
/// about the publisher — so what reaches a subscriber SHOWS the identity the handler ran with.
const STAMPING_HANDLER: &str = "export function onPublish(ctx) {\n  \
     return ctx.events.map((e) => ({id: e.id, payload: {\n    \
     nonce: e.payload.nonce,\n    \
     sub: ctx.identity.sub,\n    \
     username: ctx.identity.username,\n    \
     groups: ctx.identity.groups,\n    \
     tokenUse: ctx.identity.claims.token_use,\n  \
     }}))\n}";

/// The namespace's `onSubscribe`, which admits a subscribe only to the channel named after the
/// caller's own user name — the per-user inbox an application writes with `ctx.identity`.
const INBOX_HANDLER: &str = "export function onSubscribe(ctx) {\n  \
     const segments = ctx.info.channel.segments\n  \
     if (segments[segments.length - 1] !== ctx.identity.username) {\n    \
     util.unauthorized()\n  }\n}\n\
     export function onPublish(ctx) {\n  return ctx.events\n}";

/// The `eventConfig` of an API every one of whose calls is decided by a token of
/// `user_pool_id`.
fn user_pool_event_config(user_pool_id: &str) -> Value {
    pools_event_config(&[user_pool_id])
}

/// One user pool with an app client that admits the administrative password flow.
struct Pool {
    user_pool_id: String,
    client_id: String,
}

/// What one case's setup hands it: the emulator, the API, the pool the API accepts tokens of,
/// and a SECOND pool this emulator holds that the API configures nothing for.
struct Arranged {
    router: MultiServiceRouter,
    api: EventApi,
    pool: Pool,
    foreign: Pool,
}

/// Create the two pools, an Event API bound to the first of them, and the two channel
/// namespaces every case of this suite addresses.
async fn arranged(name: &str) -> Arranged {
    let (router, _engine) = emulator();
    let pool = created_pool(&router, &format!("{name}-pool")).await;
    let foreign = created_pool(&router, &format!("{name}-other-pool")).await;
    let api =
        create_configured_event_api(&router, name, user_pool_event_config(&pool.user_pool_id)).await;
    for (namespace, handler) in [(STAMPED, STAMPING_HANDLER), (INBOX, INBOX_HANDLER)] {
        create_namespace_body(
            &router,
            &api.api_id,
            json!({"name": namespace, "codeHandlers": handler}),
        )
        .await;
    }
    Arranged {
        router,
        api,
        pool,
        foreign,
    }
}

/// The `eventConfig` of an API every one of whose calls is decided by a token of any of
/// `user_pool_ids` — one `AMAZON_COGNITO_USER_POOLS` provider per pool.
fn pools_event_config(user_pool_ids: &[&str]) -> Value {
    let modes = json!([{"authType": "AMAZON_COGNITO_USER_POOLS"}]);
    json!({
        "authProviders": user_pool_ids
            .iter()
            .map(|user_pool_id| json!({
                "authType": "AMAZON_COGNITO_USER_POOLS",
                "cognitoConfig": {"userPoolId": user_pool_id, "awsRegion": REGION},
            }))
            .collect::<Vec<Value>>(),
        "connectionAuthModes": modes,
        "defaultPublishAuthModes": modes,
        "defaultSubscribeAuthModes": modes,
    })
}

/// One pool with one app client.
async fn created_pool(router: &MultiServiceRouter, name: &str) -> Pool {
    let (user_pool_id, client_id) = pool_with_client(router, name).await;
    Pool {
        user_pool_id,
        client_id,
    }
}

/// Create `username` in `pool`, put it in `groups`, and sign it in: the tokens that sign-in
/// minted.
async fn signed_in(
    router: &MultiServiceRouter,
    pool: &Pool,
    username: &str,
    groups: &[&str],
) -> Value {
    user_in_groups(router, &pool.user_pool_id, username, groups).await;
    sign_in(router, &pool.user_pool_id, &pool.client_id, username).await
}

/// The access token of a sign-in — the other kind of token a pool mints, whose user name
/// travels in the plain `username` claim.
fn access_token(result: &Value) -> String {
    result["AccessToken"]
        .as_str()
        .unwrap_or_else(|| panic!("a sign-in must mint an AccessToken, got {result}"))
        .to_string()
}

/// What the stamping handler must report for the holder of `token`, read off that token's OWN
/// claim set: the subject it names, the user name the kind of token it is states, and the
/// groups it claims — `null` for a user in none, because such a token carries no group claim at
/// all.
fn expected_identity(token: &str, nonce: &str) -> Value {
    let claims = claims_of(token);
    json!({
        "nonce": nonce,
        "sub": claims["sub"],
        "username": claims
            .get("cognito:username")
            .or_else(|| claims.get("username"))
            .cloned()
            .unwrap_or(Value::Null),
        "groups": claims.get("cognito:groups").cloned().unwrap_or(Value::Null),
        "tokenUse": claims["token_use"],
    })
}

/// Open a real-time connection presenting `token` and answer the frame its `connection_init`
/// was answered with, with the socket it is on.
async fn connection_init(case: &str, api: &EventApi, token: &str) -> (ClientSocket, Value) {
    let mut socket = handshake(
        case,
        api,
        "/event/realtime",
        &auth_subprotocols(&json!({"host": api.http, "authorization": token})),
    )
    .await
    .unwrap_or_else(|status| {
        panic!("case {case:?}: the opening handshake must complete, got {status}")
    });
    let answered = exchange(case, &mut socket, &json!({"type": "connection_init"}))
        .await
        .unwrap_or_else(|| panic!("case {case:?}: a connection_init must be answered"));
    (socket, answered)
}

/// Open a connection presenting `token` and subscribe to `channel` over it: the socket, and the
/// frame the subscribe was answered with.
async fn subscribed(
    case: &str,
    api: &EventApi,
    token: &str,
    channel: &str,
) -> (ClientSocket, Value) {
    let (mut socket, acked) = connection_init(case, api, token).await;
    assert_eq!(
        acked["type"].as_str(),
        Some("connection_ack"),
        "case {case:?}: the connection must be acked, got {acked}"
    );
    let answered = exchange(
        case,
        &mut socket,
        &json!({"type": "subscribe", "id": SUBSCRIPTION_ID, "channel": channel}),
    )
    .await
    .unwrap_or_else(|| panic!("case {case:?}: a subscribe must be answered"));
    (socket, answered)
}

/// Publish one event to `channel`, presenting `token` where the case presents one at all.
async fn publish_with(
    case: &str,
    api: &EventApi,
    channel: &str,
    token: Option<&str>,
    nonce: &str,
) -> (u16, Value) {
    let fields: Vec<(&str, &str)> = token
        .map(|token| vec![("authorization", token)])
        .unwrap_or_default();
    post_with_fields(
        case,
        api,
        "/event",
        "POST",
        &json!({
            "channel": channel,
            "events": [json!({"nonce": nonce}).to_string()],
        }),
        &fields,
    )
    .await
}

/// The `(errorType, message)` pairs one refusal states, in the order it states them.
fn errors(document: &Value) -> Vec<(Option<String>, Option<String>)> {
    document["errors"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            (
                entry["errorType"].as_str().map(str::to_string),
                entry["message"].as_str().map(str::to_string),
            )
        })
        .collect()
}

/// The refusal a call nothing authorized carries on the publish route: the class alone.
fn unauthorized() -> Vec<(Option<String>, Option<String>)> {
    vec![(Some(UNAUTHORIZED.to_string()), None)]
}

/// The refusal it carries on a real-time CONNECTION, which states the sentence as well: a
/// connection this endpoint established and then refused is told why it is ending.
fn unauthorized_connection() -> Vec<(Option<String>, Option<String>)> {
    vec![(
        Some(UNAUTHORIZED.to_string()),
        Some(UNAUTHORIZED_MESSAGE.to_string()),
    )]
}

#[tokio::test]
async fn a_publish_runs_the_namespaces_handler_as_the_token_it_presented() {
    let Arranged {
        router, api, pool, ..
    } = arranged("Events_user_pool_identity").await;

    // The rows span the token KIND and the groups its holder is in: an identity token and an
    // access token of one user in two groups, and an identity token of a user in one group and
    // of a user in no group at all.
    let two_groups = signed_in(&router, &pool, "alice", &[ADMINS, EDITORS]).await;
    let one_group = signed_in(&router, &pool, "bob", &[READERS]).await;
    let no_groups = signed_in(&router, &pool, "carol", &[]).await;
    let rows: Vec<(&str, String)> = vec![
        (
            "an identity token of a user in two groups",
            id_token(&two_groups),
        ),
        (
            "an access token of the same user",
            access_token(&two_groups),
        ),
        (
            "an identity token of a user in one group",
            id_token(&one_group),
        ),
        (
            "an identity token of a user in no group at all",
            id_token(&no_groups),
        ),
    ];
    for (case, token) in rows {
        let (mut socket, answered) = subscribed(case, &api, &token, STAMPED_CHANNEL).await;
        assert_eq!(
            answered["type"].as_str(),
            Some("subscribe_success"),
            "case {case:?}: the subscribe must be recorded, got {answered}"
        );
        let nonce = "n1";
        let (status, published) =
            publish_with(case, &api, STAMPED_CHANNEL, Some(&token), nonce).await;
        assert_eq!(
            (status, published["successful"].as_array().map(Vec::len)),
            (200, Some(1)),
            "case {case:?}: the publish must be accepted, got {status} with {published}"
        );
        // What the handler read off `ctx.identity`, as the subscriber received it: every member
        // is the one the presented token itself claims.
        let delivered = delivered_to(case, &mut socket, SUBSCRIPTION_ID, 1).await;
        let expected = json!([expected_identity(&token, nonce)]);
        assert_eq!(
            json!(delivered),
            expected,
            "case {case:?}: expected the publisher's own identity delivered as {expected}, got \
             {delivered:?}"
        );
        let _ = socket.close(None).await;
    }
}

#[tokio::test]
async fn an_on_subscribe_handler_decides_each_subscribe_by_the_callers_own_identity() {
    let Arranged {
        router, api, pool, ..
    } = arranged("Events_user_pool_inbox").await;
    let alice = id_token(&signed_in(&router, &pool, "alice", &[ADMINS]).await);
    let bob = id_token(&signed_in(&router, &pool, "bob", &[]).await);

    // The rows span whose inbox a caller addresses: each user's own, and the other user's —
    // which is the same handler reaching the opposite decision from the same code.
    let rows: &[(&str, &String, &str, bool)] = &[
        ("alice's own inbox", &alice, "/inbox/alice", true),
        ("bob's own inbox", &bob, "/inbox/bob", true),
        ("alice reaching for bob's inbox", &alice, "/inbox/bob", false),
        ("bob reaching for alice's inbox", &bob, "/inbox/alice", false),
    ];
    for (case, token, channel, admitted) in rows {
        let (mut socket, answered) = subscribed(case, &api, token, channel).await;
        if *admitted {
            assert_eq!(
                answered["type"].as_str(),
                Some("subscribe_success"),
                "case {case:?}: the handler must admit the caller's own channel, got {answered}"
            );
        } else {
            assert_eq!(
                (answered["type"].as_str(), errors(&answered)),
                (
                    Some("subscribe_error"),
                    vec![(
                        Some(HANDLER_DENIAL.to_string()),
                        Some(not_authorized_to(channel))
                    )]
                ),
                "case {case:?}: the handler must refuse another caller's channel, got {answered}"
            );
        }
        let _ = socket.close(None).await;
    }
}

#[tokio::test]
async fn only_a_token_of_a_pool_the_api_configured_authorizes_a_call() {
    let Arranged {
        router,
        api,
        pool,
        foreign,
    } = arranged("Events_user_pool_binding").await;
    let own = signed_in(&router, &pool, "alice", &[ADMINS]).await;
    let outsider = signed_in(&router, &foreign, "alice", &[ADMINS]).await;
    // A token of THIS API's pool whose claim set was rewritten after it was signed — what a
    // holder of a token can do to one it holds, and what no pool's key set verifies.
    let rewritten = with_rewritten_claims(&id_token(&own), |claims| {
        claims["sub"] = json!("00000000-0000-4000-8000-000000000000");
    });

    // The rows span what makes a value a token this API accepts, or not: its own pool's two
    // kinds of token, a token of a second pool this emulator holds, a token of its own pool
    // with a rewritten claim set, a value that is no token at all, and no material at all.
    let rows: Vec<(&str, Option<String>, bool)> = vec![
        ("an identity token of the pool the API configured", Some(id_token(&own)), true),
        ("an access token of the same pool", Some(access_token(&own)), true),
        (
            "an identity token of a pool the API configured nothing for",
            Some(id_token(&outsider)),
            false,
        ),
        (
            "an access token of that same unconfigured pool",
            Some(access_token(&outsider)),
            false,
        ),
        (
            "a token of the configured pool with its claim set rewritten",
            Some(rewritten),
            false,
        ),
        ("a value that is no token at all", Some("not-a-token".to_string()), false),
        ("no material at all", None, false),
    ];
    for (case, token, admitted) in rows {
        // The PUBLISH route.
        let (status, published) =
            publish_with(case, &api, STAMPED_CHANNEL, token.as_deref(), "n").await;
        if admitted {
            assert_eq!(
                (status, published["successful"].as_array().map(Vec::len)),
                (200, Some(1)),
                "case {case:?}: the publish must be accepted, got {status} with {published}"
            );
            assert_eq!(
                published["failed"].as_array().map(Vec::len),
                Some(0),
                "case {case:?}: an accepted publish fails nothing, got {published}"
            );
        } else {
            assert_eq!(
                (status, errors(&published), published.get("successful")),
                (UNAUTHORIZED_STATUS, unauthorized(), None),
                "case {case:?}: the publish must be refused as unauthorized, got {status} with \
                 {published}"
            );
        }

        // And the real-time CONNECTION, which the same providers decide.
        let Some(token) = token else {
            continue;
        };
        let (mut socket, answered) = connection_init(case, &api, &token).await;
        let expected = match admitted {
            true => (Some("connection_ack"), Vec::new()),
            false => (Some("connection_error"), unauthorized_connection()),
        };
        assert_eq!(
            (answered["type"].as_str(), errors(&answered)),
            expected,
            "case {case:?}: expected the connection answered {expected:?}, got {answered}"
        );
        let _ = socket.close(None).await;
    }
}

#[tokio::test]
async fn an_api_sets_one_pool_up_and_a_refused_second_provider_changes_nothing() {
    let Arranged {
        router,
        api,
        pool,
        foreign,
    } = arranged("Events_user_pool_two_providers").await;
    let own = id_token(&signed_in(&router, &pool, "alice", &[ADMINS]).await);
    let second = id_token(&signed_in(&router, &foreign, "alice", &[ADMINS]).await);

    // An Event API resolves a call by the auth TYPE its modes name, so the type is set up once
    // however many pools the account holds: the update naming a second
    // `AMAZON_COGNITO_USER_POOLS` provider is refused, and the API keeps the one pool it was
    // created with.
    let (status, answered) = crate::event_api_data_plane::appsync(
        &router,
        "POST",
        &format!("/v2/apis/{}", api.api_id),
        Some(json!({
            "name": "Events_user_pool_two_providers",
            "eventConfig": pools_event_config(&[&pool.user_pool_id, &foreign.user_pool_id]),
        })),
    )
    .await;
    assert_eq!(
        (status, answered["message"].as_str()),
        (400, Some(DUPLICATE_AUTH_TYPE)),
        "one auth type is set up once: expected the duplicate refusal, got {status} with \
         {answered}"
    );
    let (_, read) = crate::event_api_data_plane::appsync(
        &router,
        "GET",
        &format!("/v2/apis/{}", api.api_id),
        None,
    )
    .await;
    assert_eq!(
        read["api"]["eventConfig"]["authProviders"],
        pools_event_config(&[&pool.user_pool_id])["authProviders"],
        "the refused update changes nothing: expected the one configured pool, got {read}"
    );

    // And the calls the stored configuration decides are decided by it still: a token of the
    // API's OWN pool publishes, and a token of the pool the refused update would have added
    // authorizes nothing.
    let rows: &[(&str, &String, bool)] = &[
        ("a token of the configured pool", &own, true),
        ("a token of the pool the refused update named", &second, false),
    ];
    for (case, token, admitted) in rows {
        let (status, published) =
            publish_with(case, &api, STAMPED_CHANNEL, Some(token), "n").await;
        if *admitted {
            assert_eq!(
                (status, published["successful"].as_array().map(Vec::len)),
                (200, Some(1)),
                "case {case:?}: the publish must be accepted, got {status} with {published}"
            );
        } else {
            assert_eq!(
                (status, errors(&published), published.get("successful")),
                (UNAUTHORIZED_STATUS, unauthorized(), None),
                "case {case:?}: the publish must be refused as unauthorized, got {status} with \
                 {published}"
            );
        }
    }
}
