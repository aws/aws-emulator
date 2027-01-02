// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SCOPE every message operation of an ELASTIC channel acts in.
//!
//! RULE under test: an elastic channel keeps its messages in its SUB-CHANNELS, so a message
//! operation on one is about a single sub-channel of it — the one the service placed the
//! caller's own membership in when the request names none — and it reads and writes exactly
//! that sub-channel's messages: a message of ANOTHER sub-channel is withheld from every
//! reader and left untouched by every write, exactly as a message the channel does not hold
//! is. The rule holds whatever role the caller carries: an administrator of the channel's
//! app instance, which holds the moderation and the deletion the channel's own roles do not,
//! reaches no further into another sub-channel than a plain member does.
//!
//! The complementary half — that a MESSAGE request which NAMES a `SubChannelId` is the one
//! this emulator leaves unserved, answered HTTP 501 — is pinned in
//! `channel_resource_refusals.rs`;
//! every case here therefore names none and is served from the caller's own placement.
//! `elastic_channel_messages.rs` pins WHERE a send puts its message and what the readers of a
//! channel's messages report; this suite spans the single-message readers and the WRITES —
//! the edit, the redaction and the deletion — over the same per-sub-channel scope.
//!
//! Every case drives real HTTP through the production router and every answer is computed
//! from the one persisted channel store: the sub-channel a send reports is the placement
//! `DescribeChannelMembership` reports for that member, and every refusal and survival below
//! is read back through the operations that report the stored messages.

// ONE bearer-aware harness and ONE percent-encoder per test binary, and ONE statement of the
// sentence this service refuses an access it will not grant with: the suites in this test
// target share them rather than copying any of them.
use crate::channel_membership::{Emulator, Reply, APP_INSTANCE, CREATOR, INSUFFICIENT_ACCESS};
use crate::channel_messaging::encode;
use crate::sub_channels::{add_member, channel, configuration, member};

/// `GetChannelMessageStatus`: `GET /channels/{ChannelArn}/messages/{MessageId}` with the
/// literal `scope=message-status` the model pins on it.
async fn message_status(
    emulator: &Emulator,
    bearer: &str,
    channel: &str,
    message_id: &str,
) -> Reply {
    emulator
        .call(
            bearer,
            "GET",
            &format!(
                "/channels/{}/messages/{}?scope=message-status",
                encode(channel),
                encode(message_id)
            ),
            None,
        )
        .await
}

/// The `SubChannelId` `DescribeChannelMembership` reports for `who` — the placement the
/// channel made when the member was added, read back as [`CREATOR`], which moderates it.
async fn placement(emulator: &Emulator, channel: &str, who: &str) -> Option<String> {
    let reply = emulator.describe_membership(CREATOR, channel, who).await;
    assert_eq!(
        reply.status, 200,
        "DescribeChannelMembership for {who} must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["ChannelMembership"]["SubChannelId"]
        .as_str()
        .map(str::to_string)
}

/// One message of an elastic channel, as the table below follows it: who sent it, the
/// sub-channel the send reported it against, its id and the content it was sent with.
#[derive(Debug, Clone)]
struct SentMessage {
    sender: String,
    sub_channel: String,
    message_id: String,
    content: String,
}

/// The `Content` of every message a listing paged, sorted so a case compares sets rather
/// than the order a listing happens to page them in.
fn listed_contents(reply: &Reply, case: &str) -> Vec<String> {
    assert_eq!(
        reply.status, 200,
        "case {case}: ListChannelMessages must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    let mut contents: Vec<String> = reply.body["ChannelMessages"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case}: a listing must carry ChannelMessages, got {:?}",
                reply.body
            )
        })
        .iter()
        .map(|row| {
            row["Content"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: a row must carry Content, got {row:?}"))
                .to_string()
        })
        .collect();
    contents.sort_unstable();
    contents
}

/// The `(MaximumSubChannels, TargetMembershipsPerSubChannel, members)` rows the table spans,
/// each configuration inside the model's own bounds (`smithy_query(query="shape",
/// shape="ElasticChannelConfiguration")`: `MaximumSubChannels` min 2,
/// `TargetMembershipsPerSubChannel` min 2, `MinimumMembershipPercentage` range 1..40), with a
/// roster past the first sub-channel's target so every row really fills more than one
/// sub-channel and no case can pass by holding every member in one.
fn elastic_rows() -> Vec<(usize, usize, usize)> {
    vec![(2, 2, 3), (3, 2, 5), (2, 3, 4)]
}

/// RULE: a message operation on an ELASTIC channel that names no `SubChannelId` is about the
/// sub-channel the caller's own membership was placed in, and reads and writes exactly that
/// sub-channel's messages: every reader withholds a message of another sub-channel with the
/// modelled `ForbiddenException` the way it withholds one the channel does not hold, the edit
/// and the redaction refuse it, and the deletion — the one action reserved to an
/// administrator of the channel's app instance, so the caller below holds it — takes no
/// message out of a sub-channel it is not about. The caller is that administrator throughout,
/// so nothing but the SUB-CHANNEL stands between it and the messages it cannot reach.
///
/// The rows span [`elastic_rows`] — three `ElasticChannelConfiguration` shapes, each filling
/// a different number of sub-channels — and, inside each, every message of every member as
/// seen from one caller: the ones of its own sub-channel and the ones of every other.
#[tokio::test]
async fn a_message_operation_reaches_the_messages_of_one_sub_channel_and_of_no_other() {
    let emulator = Emulator::new();

    for (index, (maximum, target, members)) in elastic_rows().into_iter().enumerate() {
        let label = format!("{maximum} sub-channels of {target}, {members} members");
        let elastic = channel(
            &emulator,
            &format!("elastic-scope-{index}"),
            &format!("elastic-scope-{index}"),
            "UNRESTRICTED",
            "PUBLIC",
            Some(configuration(maximum, target)),
        )
        .await;

        // The roster, each member placed by the channel's own configuration. The placements
        // are read once the WHOLE roster is in: adding a member can balance earlier members
        // into a sub-channel the channel creates for it, so the placement that holds is the
        // one each membership reports with the roster complete.
        for position in 0..members {
            let who = member(position);
            let added = add_member(&emulator, CREATOR, &elastic, &who).await;
            assert_eq!(
                added.status, 201,
                "case {label}: adding {who} must answer 201, got {} {:?}",
                added.status, added.body
            );
        }
        let mut placements: Vec<(String, String)> = Vec::new();
        for position in 0..members {
            let who = member(position);
            let placed = placement(&emulator, &elastic, &who)
                .await
                .unwrap_or_else(|| panic!("case {label}: {who} must be placed in a sub-channel"));
            placements.push((who, placed));
        }
        let distinct: std::collections::BTreeSet<&String> =
            placements.iter().map(|(_, placed)| placed).collect();
        assert!(
            distinct.len() > 1,
            "case {label}: the roster must fill more than one sub-channel, got {placements:?}"
        );

        // One message per member, each reported against that member's own sub-channel: the
        // messages the operations below are addressed to.
        let mut sent: Vec<SentMessage> = Vec::new();
        for (position, (who, placed)) in placements.iter().enumerate() {
            let content = format!("message from {position}");
            let reply = emulator
                .send(who, &elastic, &content, &format!("scope-{index}-{position}"))
                .await;
            assert_eq!(
                (reply.status, reply.body["SubChannelId"].as_str()),
                (201, Some(placed.as_str())),
                "case {label} / sender {position}: the send must answer 201 reporting the \
                 sender's own SubChannelId {placed:?}, got {} {:?}",
                reply.status,
                reply.body
            );
            sent.push(SentMessage {
                sender: who.clone(),
                sub_channel: placed.clone(),
                message_id: reply.body["MessageId"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {label} / sender {position}: the send must return a MessageId")
                    })
                    .to_string(),
                content,
            });
        }

        // THE CALLER: a placed member of the channel, promoted to administrator of the
        // channel's app instance so that it holds the moderation a redaction of another
        // member's message takes and the deletion the channel's own roles never carry. With
        // those in hand the only thing that can keep it from a message is the SUB-CHANNEL its
        // request is about.
        let (caller, own) = placements[0].clone();
        emulator.record_administrator(APP_INSTANCE, &caller);

        // THE READERS, one message at a time.
        for message in &sent {
            let case = format!("{label} / reading {}", message.message_id);
            let read = emulator
                .get_message(&caller, &elastic, &message.message_id)
                .await;
            let status = message_status(&emulator, &caller, &elastic, &message.message_id).await;
            if message.sub_channel == own {
                assert_eq!(
                    (
                        read.status,
                        read.body["ChannelMessage"]["Content"].as_str(),
                        read.body["ChannelMessage"]["SubChannelId"].as_str(),
                    ),
                    (200, Some(message.content.as_str()), Some(own.as_str())),
                    "case {case}: a message of the caller's own sub-channel must read back \
                     with that SubChannelId, got {} {:?}",
                    read.status,
                    read.body
                );
                // "Only the message sender can invoke this API" — the model's own sentence on
                // `GetChannelMessageStatus`, which administering the app instance does not
                // carry: inside its own sub-channel the caller reads the status of its own
                // message and of no other member's.
                let expected = if message.sender == caller {
                    (200, Some("SENT"), "")
                } else {
                    (403, None, INSUFFICIENT_ACCESS)
                };
                assert_eq!(
                    (
                        status.status,
                        status.body["Status"]["Value"].as_str(),
                        if status.status == 200 {
                            ""
                        } else {
                            status.error_message()
                        },
                    ),
                    expected,
                    "case {case}: GetChannelMessageStatus over the caller's own sub-channel \
                     must answer {expected:?}, got {} {:?}",
                    status.status,
                    status.body
                );
            } else {
                assert_eq!(
                    (read.status, read.error_message()),
                    (403, INSUFFICIENT_ACCESS),
                    "case {case}: a message of sub-channel {:?} must be withheld from a \
                     request about {own:?}, got {} {:?}",
                    message.sub_channel,
                    read.status,
                    read.body
                );
                assert_eq!(
                    (status.status, status.error_message()),
                    (403, INSUFFICIENT_ACCESS),
                    "case {case}: the status of a message of sub-channel {:?} must be withheld \
                     from a request about {own:?}, got {} {:?}",
                    message.sub_channel,
                    status.status,
                    status.body
                );
            }
        }

        // THE LISTING: exactly the messages of the sub-channel the request is about.
        let listed = emulator.list_messages(&caller, &elastic).await;
        let mut expected: Vec<String> = sent
            .iter()
            .filter(|message| message.sub_channel == own)
            .map(|message| message.content.clone())
            .collect();
        expected.sort_unstable();
        assert_eq!(
            (
                listed.body["SubChannelId"].as_str(),
                listed_contents(&listed, &label),
            ),
            (Some(own.as_str()), expected),
            "case {label}: the listing must page its own sub-channel's messages and no other, \
             got {:?}",
            listed.body
        );

        // THE EDIT: the sender's own capability, so the caller edits its own message of its
        // own sub-channel and nothing else — the same refusal for another member's message
        // and for a message of another sub-channel.
        for message in &sent {
            let case = format!("{label} / editing {}", message.message_id);
            let edited = format!("edited {}", message.content);
            let updated = emulator
                .update_message(&caller, &elastic, &message.message_id, &edited)
                .await;
            if message.sub_channel == own && message.sender == caller {
                assert_eq!(
                    updated.status, 200,
                    "case {case}: the sender's edit inside its own sub-channel must answer \
                     200, got {} {:?}",
                    updated.status, updated.body
                );
                let read = emulator
                    .get_message(&caller, &elastic, &message.message_id)
                    .await;
                assert_eq!(
                    (read.status, read.body["ChannelMessage"]["Content"].as_str()),
                    (200, Some(edited.as_str())),
                    "case {case}: the edit must be stored on the sub-channel's own message, \
                     got {} {:?}",
                    read.status,
                    read.body
                );
            } else {
                assert_eq!(
                    (updated.status, updated.error_message()),
                    (403, INSUFFICIENT_ACCESS),
                    "case {case}: an edit the caller does not hold over this message must be \
                     refused, got {} {:?}",
                    updated.status,
                    updated.body
                );
            }
        }

        // THE REDACTION: the caller moderates every message it can see, so the sub-channel
        // alone decides which ones it reaches.
        for message in &sent {
            let case = format!("{label} / redacting {}", message.message_id);
            let redacted = emulator
                .redact(&caller, &elastic, &message.message_id)
                .await;
            if message.sub_channel == own {
                assert_eq!(
                    (redacted.status, redacted.body["SubChannelId"].as_str()),
                    (200, Some(own.as_str())),
                    "case {case}: a moderator's redaction inside its own sub-channel must \
                     answer 200 reporting that sub-channel, got {} {:?}",
                    redacted.status,
                    redacted.body
                );
                let read = emulator
                    .get_message(&caller, &elastic, &message.message_id)
                    .await;
                assert_eq!(
                    (
                        read.status,
                        read.body["ChannelMessage"]["Redacted"].as_bool(),
                    ),
                    (200, Some(true)),
                    "case {case}: the redaction must be stored on the sub-channel's own \
                     message, got {} {:?}",
                    read.status,
                    read.body
                );
            } else {
                assert_eq!(
                    (redacted.status, redacted.error_message()),
                    (403, INSUFFICIENT_ACCESS),
                    "case {case}: a message of sub-channel {:?} is not this request's to \
                     redact, got {} {:?}",
                    message.sub_channel,
                    redacted.status,
                    redacted.body
                );
            }
        }

        // THE DELETION: the caller administers the app instance, so the deletion is served
        // for every message it names — and takes a message out of the sub-channel the request
        // is about, never out of another. The operation declares no error for a `MessageId`
        // the scope holds nothing under, so a delete that reaches nothing is answered the way
        // a served one is.
        for message in &sent {
            let deleted = emulator
                .delete_message(&caller, &elastic, &message.message_id)
                .await;
            assert_eq!(
                deleted.status,
                204,
                "case {label} / deleting {}: an administrator's delete must answer 204, got {} \
                 {:?}",
                message.message_id,
                deleted.status,
                deleted.body
            );
        }

        // WHAT THE WRITES LEFT: every message of the caller's own sub-channel is gone, and
        // every message of every other sub-channel is still there — unredacted, with the
        // content it was sent with, read back through its own sender.
        for message in &sent {
            let case = format!("{label} / surviving {}", message.message_id);
            let read = emulator
                .get_message(&message.sender, &elastic, &message.message_id)
                .await;
            if message.sub_channel == own {
                assert_eq!(
                    (read.status, read.error_message()),
                    (403, INSUFFICIENT_ACCESS),
                    "case {case}: a message of the sub-channel the writes were about must be \
                     gone, got {} {:?}",
                    read.status,
                    read.body
                );
            } else {
                assert_eq!(
                    (
                        read.status,
                        read.body["ChannelMessage"]["Content"].as_str(),
                        read.body["ChannelMessage"]["Redacted"].as_bool(),
                        read.body["ChannelMessage"]["SubChannelId"].as_str(),
                    ),
                    (
                        200,
                        Some(message.content.as_str()),
                        Some(false),
                        Some(message.sub_channel.as_str()),
                    ),
                    "case {case}: the writes addressed to {own:?} must leave a message of \
                     {:?} exactly as it was, got {} {:?}",
                    message.sub_channel,
                    read.status,
                    read.body
                );
                let status =
                    message_status(&emulator, &message.sender, &elastic, &message.message_id).await;
                assert_eq!(
                    (status.status, status.body["Status"]["Value"].as_str()),
                    (200, Some("SENT")),
                    "case {case}: the surviving message keeps the status its send recorded, \
                     got {} {:?}",
                    status.status,
                    status.body
                );
            }
        }
    }

    // RULE's other side: a channel created with NO `ElasticChannelConfiguration` has no
    // sub-channels, so its messages belong to the channel itself and one member's message is
    // another member's to read — the scope above is the elastic channel's, not a rule about
    // every channel.
    let standard = channel(
        &emulator,
        "standard-scope",
        "standard-scope",
        "UNRESTRICTED",
        "PUBLIC",
        None,
    )
    .await;
    let sender = member(0);
    let reader = member(1);
    for who in [&sender, &reader] {
        let added = add_member(&emulator, CREATOR, &standard, who).await;
        assert_eq!(
            added.status, 201,
            "case a non-elastic channel: adding {who} must answer 201, got {} {:?}",
            added.status, added.body
        );
    }
    let seeded = emulator
        .send(&sender, &standard, "channel level", "standard-scope-seed")
        .await;
    assert_eq!(
        (seeded.status, seeded.body["SubChannelId"].as_str()),
        (201, None),
        "case a non-elastic channel: the send must answer 201 and report no SubChannelId, got \
         {} {:?}",
        seeded.status,
        seeded.body
    );
    let message_id = seeded.body["MessageId"]
        .as_str()
        .expect("the send must return a MessageId")
        .to_string();
    let read = emulator.get_message(&reader, &standard, &message_id).await;
    assert_eq!(
        (
            read.status,
            read.body["ChannelMessage"]["Content"].as_str(),
            read.body["ChannelMessage"]["SubChannelId"].as_str(),
        ),
        (200, Some("channel level"), None),
        "case a non-elastic channel: another member reads the channel's own message, got {} \
         {:?}",
        read.status,
        read.body
    );
    let listed = emulator.list_messages(&reader, &standard).await;
    assert_eq!(
        (
            listed.body["SubChannelId"].as_str(),
            listed_contents(&listed, "a non-elastic channel"),
        ),
        (None, vec!["channel level".to_string()]),
        "case a non-elastic channel: the listing is over the channel itself, got {:?}",
        listed.body
    );
}
