// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the answer `GetChannelMessage` owes a `MessageId` that a channel
//! the caller MAY READ holds no message for.
//!
//! RULE under test: a MESSAGE addressed by a `MessageId` a channel the caller may read
//! holds nothing for is refused with the service's one access refusal — the modelled
//! `ForbiddenException`, HTTP 403, `Code` `Forbidden`, `x-amzn-errortype`
//! `ForbiddenException`, carrying the sentence every refusal of this service carries — on
//! every operation that addresses a message, whatever its own error list declares, so a
//! caller learns nothing about a message it was not shown; and resolving
//! the CHANNEL stays an access decision too, so a channel the service will not resolve for
//! this caller is refused the same way whether or not the message it names exists.
//! `smithy_query(query="operation", operation="GetChannelMessage")` is where that error
//! list comes from: `GetChannelMessage` is the one message operation that declares
//! `NotFoundException` (HTTP 404) at all, and this service keeps that error for the
//! sub-resources whose absence it DOES report (`DescribeChannelMembership`,
//! `DescribeChannelBan`, `DescribeChannelModerator`).
//!
//! Every case drives real HTTP through the production router — restJson1 both ways — and
//! the tables span what the rule generalises over: the `MessageId` form (every shape the
//! modelled `^[-_a-zA-Z0-9]*$` pattern and its 1..128 length admit, including both length
//! bounds), the reason the channel holds no such message (an id nothing ever sent, an id
//! this service itself minted for a send the model does not persist, an id another channel's
//! message holds), the caller's role (the creator-moderator, a plain member, an outsider
//! reading a PUBLIC channel), the channel's privacy, and the operation that addresses the
//! message.

use serde_json::{json, Value};

// ONE bearer-aware harness and ONE percent-encoder per test binary: this suite drives
// `channel_membership.rs`'s `Emulator`/`Reply` and `channel_messaging.rs`'s `@httpLabel`
// encoder rather than copying either.
use crate::channel_membership::{
    Emulator, Reply, APP_INSTANCE, BANNED, CREATOR, INSUFFICIENT_ACCESS, MEMBER, OUTSIDER,
};
use crate::channel_messaging::encode;

/// The `Message` a read of a message the resolved channel does not hold carries, stated
/// ONCE for this test binary (the sibling suites read it from here) and independently of
/// the service's own constant, so a changed sentence cannot pass unnoticed.
pub(crate) const MESSAGE_NOT_FOUND: &str = INSUFFICIENT_ACCESS;

/// `GET /channels/{ChannelArn}/messages/{MessageId}` as `bearer`.
async fn get_message(emulator: &Emulator, bearer: &str, channel: &str, message_id: &str) -> Reply {
    emulator
        .call(
            bearer,
            "GET",
            &format!(
                "/channels/{}/messages/{}",
                encode(channel),
                encode(message_id)
            ),
            None,
        )
        .await
}

/// Send one message as [`CREATOR`] with the `Persistence` given and return the
/// `MessageId` the send answered with.
async fn send_message(
    emulator: &Emulator,
    channel: &str,
    token: &str,
    persistence: &str,
) -> String {
    let sent = emulator
        .call(
            CREATOR,
            "POST",
            &format!("/channels/{}/messages", encode(channel)),
            Some(&json!({
                "Content": format!("content of {token}"),
                "Type": "STANDARD",
                "Persistence": persistence,
                "ClientRequestToken": token,
            })),
        )
        .await;
    assert_eq!(
        sent.status, 201,
        "case {token:?}: SendChannelMessage must answer 201, got {} {:?}",
        sent.status, sent.body
    );
    sent.body["MessageId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {token:?}: SendChannelMessage must return a MessageId"))
        .to_string()
}

/// Send one PERSISTENT message as [`CREATOR`] and return the `MessageId` it was stored
/// under.
async fn seed_message(emulator: &Emulator, channel: &str, token: &str) -> String {
    send_message(emulator, channel, token, "PERSISTENT").await
}

/// Assert `reply` is the access refusal an absent message owes.
fn assert_absent(label: &str, reply: &Reply) {
    assert_eq!(
        (
            reply.status,
            reply.error_code(),
            reply.error_type.as_str(),
            reply.body["Code"].as_str().unwrap_or("<no Code>"),
            reply.error_message(),
        ),
        (
            403,
            "ForbiddenException",
            "ForbiddenException",
            "Forbidden",
            MESSAGE_NOT_FOUND
        ),
        "case {label:?}: expected HTTP 403 ForbiddenException / Forbidden / \
         {MESSAGE_NOT_FOUND:?}, got {} {:?}",
        reply.status,
        reply.body
    );
}

/// Assert `reply` is the modelled 403 with the sentence `message`.
fn assert_refused(label: &str, reply: &Reply, message: &str) {
    assert_eq!(
        (
            reply.status,
            reply.error_code(),
            reply.error_type.as_str(),
            reply.body["Code"].as_str().unwrap_or("<no Code>"),
            reply.error_message(),
        ),
        (403, "ForbiddenException", "ForbiddenException", "Forbidden", message),
        "case {label:?}: expected HTTP 403 ForbiddenException / Forbidden / {message:?}, got \
         {} {:?}",
        reply.status,
        reply.body
    );
}

#[tokio::test]
async fn a_message_a_readable_channel_does_not_hold_is_reported_absent() {
    let emulator = Emulator::new();

    // Two channels whose reader sets differ: a PUBLIC one every identity of the app
    // instance may read, and a PRIVATE one only its members may.
    let public = emulator
        .channel("public", "absent-public", "UNRESTRICTED", "PUBLIC")
        .await;
    let private = emulator
        .channel("private", "absent-private", "UNRESTRICTED", "PRIVATE")
        .await;
    for channel in [&public, &private] {
        let seeded = emulator.add_member(CREATOR, channel, MEMBER, "DEFAULT").await;
        assert_eq!(
            seeded.status, 201,
            "seeding the member of {channel:?} must answer 201, got {} {:?}",
            seeded.status, seeded.body
        );
    }

    // A message each channel KEEPS, so every case below reads a channel that does hold
    // messages, and one id the service itself minted for a NON_PERSISTENT send, which the
    // model says is not persisted on the back end — so the channel holds no message for
    // it either.
    let kept_public = seed_message(&emulator, &public, "absent-keep-public").await;
    let kept_private = seed_message(&emulator, &private, "absent-keep-private").await;
    let unpersisted = send_message(
        &emulator,
        &public,
        "absent-unpersisted",
        "NON_PERSISTENT",
    )
    .await;

    // The `MessageId` forms below are every shape the modelled member admits
    // (`smithy_query(query="operation", operation="GetChannelMessage")`: `MessageId`,
    // `^[-_a-zA-Z0-9]*$`, length 1..128) — the separators, the digits, both case classes,
    // and both published length bounds.
    let longest = "m".repeat(128);
    let absent: Vec<(&str, &str, &str, &str)> = vec![
        (
            "the creator-moderator, an id nothing ever sent",
            &public,
            CREATOR,
            "no-such-message",
        ),
        (
            "a plain member, the shortest id the model admits",
            &public,
            MEMBER,
            "0",
        ),
        (
            "an outsider reading a PUBLIC channel, an id of mixed classes",
            &public,
            OUTSIDER,
            "A-_9z",
        ),
        (
            "the creator-moderator, the longest id the model admits",
            &public,
            CREATOR,
            longest.as_str(),
        ),
        (
            "an id the service minted for a NON_PERSISTENT send",
            &public,
            CREATOR,
            unpersisted.as_str(),
        ),
        (
            "a member of a PRIVATE channel, an id nothing ever sent",
            &private,
            MEMBER,
            "no-such-message",
        ),
        (
            "the creator of a PRIVATE channel, a one-letter id",
            &private,
            CREATOR,
            "Z",
        ),
        (
            "a message of ANOTHER channel, asked for on this one",
            &private,
            CREATOR,
            kept_public.as_str(),
        ),
    ];

    for (label, channel, bearer, message_id) in absent {
        let reply = get_message(&emulator, bearer, channel, message_id).await;
        assert_absent(label, &reply);
    }

    // The counterpart that keeps the refusal honest: a message each channel DOES hold is
    // served to the same readers, so the 403 above reports state rather than a constant.
    for (label, channel, bearer, message_id) in [
        ("the kept message, its sender", &public, CREATOR, &kept_public),
        ("the kept message, a member", &public, MEMBER, &kept_public),
        (
            "the kept message, an outsider on a PUBLIC channel",
            &public,
            OUTSIDER,
            &kept_public,
        ),
        (
            "the kept PRIVATE message, a member",
            &private,
            MEMBER,
            &kept_private,
        ),
    ] {
        let reply = get_message(&emulator, bearer, channel, message_id).await;
        assert_eq!(
            reply.status, 200,
            "case {label:?}: a message the channel holds must answer 200, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.body["ChannelMessage"]["MessageId"].as_str(),
            Some(message_id.as_str()),
            "case {label:?}: the answer must carry the id asked for, body {:?}",
            reply.body
        );
    }

    // Reading an absent message changes nothing a later caller sees: the kept message is
    // still served and the absent id is still absent.
    let repeated = get_message(&emulator, CREATOR, &public, "no-such-message").await;
    assert_absent("the same absent id, read twice", &repeated);
    let still_there = get_message(&emulator, CREATOR, &public, &kept_public).await;
    assert_eq!(
        still_there.status, 200,
        "case the kept message after an absent read: must still answer 200, got {} {:?}",
        still_there.status, still_there.body
    );
}

#[tokio::test]
async fn the_absence_of_a_message_is_reported_only_where_the_model_declares_it() {    let emulator = Emulator::new();
    let channel = emulator
        .channel("declares", "absent-declares", "UNRESTRICTED", "PUBLIC")
        .await;
    let banning = emulator
        .channel("banning", "absent-banning", "UNRESTRICTED", "PUBLIC")
        .await;
    let private = emulator
        .channel("closed", "absent-closed", "UNRESTRICTED", "PRIVATE")
        .await;
    let never = format!("{APP_INSTANCE}/channel/absent-never-created");

    let kept = seed_message(&emulator, &channel, "absent-declares-msg").await;
    let joined = emulator.add_member(CREATOR, &banning, MEMBER, "DEFAULT").await;
    assert_eq!(
        joined.status, 201,
        "seeding the member to ban must answer 201, got {} {:?}",
        joined.status, joined.body
    );
    let banned = emulator.ban(CREATOR, &banning, MEMBER).await;
    assert_eq!(
        banned.status, 201,
        "CreateChannelBan must answer 201, got {} {:?}",
        banned.status, banned.body
    );
    // A message the BANNING channel does hold, so the ban's refusal can be read against an
    // id that exists as well as one that does not.
    let banning_kept = seed_message(&emulator, &banning, "absent-banning-msg").await;

    // The sibling operations that address a message by the SAME `MessageId`: whichever gate
    // of theirs is reached first, an absent message is the service's one access refusal
    // there too — the same verdict `GetChannelMessage` gives for it.
    let absent_id = "no-such-message";
    let no_404: Vec<(&str, &str, String, Option<Value>)> = vec![
        (
            "GetChannelMessageStatus",
            "GET",
            format!(
                "/channels/{}/messages/{}?scope=message-status",
                encode(&channel),
                encode(absent_id)
            ),
            None,
        ),
        (
            "UpdateChannelMessage",
            "PUT",
            format!(
                "/channels/{}/messages/{}",
                encode(&channel),
                encode(absent_id)
            ),
            Some(json!({ "Content": "rewritten" })),
        ),
        (
            "RedactChannelMessage",
            "POST",
            format!(
                "/channels/{}/messages/{}?operation=redact",
                encode(&channel),
                encode(absent_id)
            ),
            None,
        ),
        (
            "DeleteChannelMessage",
            "DELETE",
            format!(
                "/channels/{}/messages/{}",
                encode(&channel),
                encode(absent_id)
            ),
            None,
        ),
    ];
    for (label, method, uri, body) in no_404 {
        let reply = emulator.call(CREATOR, method, &uri, body.as_ref()).await;
        assert_refused(label, &reply, INSUFFICIENT_ACCESS);
    }

    // `GetChannelMessage`'s own channel-level refusals are unchanged: whether the message
    // exists is decided only after the channel has been resolved FOR THIS CALLER, so a
    // channel the service will not resolve is the 403 even when the id names nothing.
    for (label, bearer, channel_arn, message_id, message) in [
        (
            "a channel ARN nothing ever created, an absent message",
            CREATOR,
            never.as_str(),
            absent_id,
            INSUFFICIENT_ACCESS,
        ),
        (
            "a PRIVATE channel the caller is not in, an absent message",
            OUTSIDER,
            private.as_str(),
            absent_id,
            INSUFFICIENT_ACCESS,
        ),
        (
            "a caller BANNED from the channel, an absent message",
            MEMBER,
            banning.as_str(),
            absent_id,
            BANNED,
        ),
        (
            "a caller BANNED from the channel, a message it does hold",
            MEMBER,
            banning.as_str(),
            banning_kept.as_str(),
            BANNED,
        ),
    ] {
        let reply = get_message(&emulator, bearer, channel_arn, message_id).await;
        assert_refused(label, &reply, message);
    }

    // The refusals above are decisions, not a blanket answer: the readable channel still
    // serves the message it does hold, after every one of them.
    let served = get_message(&emulator, CREATOR, &channel, &kept).await;
    assert_eq!(
        served.status, 200,
        "case the message the channel holds: must answer 200, got {} {:?}",
        served.status, served.body
    );
}
