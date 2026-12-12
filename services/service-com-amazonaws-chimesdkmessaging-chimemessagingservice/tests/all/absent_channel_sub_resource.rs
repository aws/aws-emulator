// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the answer the three sub-resource READS of a channel owe an app
//! instance user the channel does not hold in the role the read asks about.
//!
//! RULE under test: once the channel has been resolved for the bearer and the bearer may
//! read it, the access decision is already made — so an app instance user the channel does
//! not hold in the role the read addresses (`GET
//! /channels/{ChannelArn}/memberships/{MemberArn}`, `/bans/{MemberArn}`,
//! `/moderators/{ChannelModeratorArn}`) is reported ABSENT with the `NotFoundException`
//! each of those reads declares: HTTP 404, `Code` `NotFound`, `x-amzn-errortype`
//! `NotFoundException`, and the fixed sentence this service words for that role, which
//! carries no value from the request. The error list is what bounds the rule
//! (`smithy_query(query="operation", operation="DescribeChannelMembership,DescribeChannelBan,DescribeChannelModerator")`
//! is where it comes from: all three declare the 404, and those are the three reads below),
//! so the operations on the same sub-resources whose model declares NO `NotFoundException`
//! keep this service's one access refusal instead.
//!
//! Every case drives real HTTP through the production router — restJson1 both ways — and
//! the table spans what the rule generalises over: the sub-resource the read addresses
//! (membership, ban, moderator), the role the bearer holds on the channel (the
//! creator-moderator, a plain member, an outsider reading a PUBLIC channel), the channel's
//! privacy, and which app instance user the read asks about (an identity in no channel, a
//! bot, a numbered user, and one that IS a member but holds no other role).

use serde_json::json;

// ONE bearer-aware harness and ONE percent-encoder per test binary: this suite drives
// `channel_membership.rs`'s `Emulator` and `channel_messaging.rs`'s `@httpLabel` encoder
// rather than copying either.
use crate::channel_membership::{
    Emulator, APP_INSTANCE, BOT, CREATOR, INSUFFICIENT_ACCESS, MEMBER, OUTSIDER,
};
use crate::channel_messaging::encode;

/// The `Message` a read of a MEMBERSHIP the channel does not hold carries, stated here
/// independently of the service's own constant so a changed sentence cannot pass unnoticed.
const NOT_A_MEMBER: &str = "App instance user is not a member of the specified Channel.";
/// The same sentence for a BAN the channel does not hold.
const NOT_BANNED: &str = "App instance user is not banned from the specified Channel.";
/// The same sentence for a MODERATOR the channel does not hold.
const NOT_A_MODERATOR: &str = "App instance user is not a moderator of the specified Channel.";

/// One row: who asks, on which channel, for which sub-resource of which identity, and the
/// sentence the absence is reported with.
struct Absent {
    label: &'static str,
    bearer: &'static str,
    /// `memberships`, `bans` or `moderators` — the path segment the read addresses.
    sub_resource: &'static str,
    /// Which seeded channel the read is made on: `true` for the PRIVATE one.
    private_channel: bool,
    target: String,
    message: &'static str,
}

#[tokio::test]
async fn a_sub_resource_a_resolved_channel_does_not_hold_is_reported_absent() {
    let emulator = Emulator::new();
    // A numbered identity the shared harness registers, so a case can name a third
    // existing app instance user that belongs to nothing.
    let numbered = format!("{APP_INSTANCE}/user/member1");

    // A PUBLIC channel an outsider may read, and a PRIVATE one only its members may: both
    // hold the creator (its first member and moderator) and one plain member, so every
    // case below asks about a role the channel genuinely does not hold.
    let public = emulator
        .channel("absent-public", "absent-public-token", "RESTRICTED", "PUBLIC")
        .await;
    let private = emulator
        .channel(
            "absent-private",
            "absent-private-token",
            "UNRESTRICTED",
            "PRIVATE",
        )
        .await;
    for channel in [&public, &private] {
        let added = emulator.add_member(CREATOR, channel, MEMBER, "DEFAULT").await;
        assert_eq!(
            added.status, 201,
            "seeding the member of {channel:?} must answer 201, got {} {:?}",
            added.status, added.body
        );
    }

    let cases = vec![
        Absent {
            label: "membership of an identity in no channel, asked by the creator-moderator",
            bearer: CREATOR,
            sub_resource: "memberships",
            private_channel: false,
            target: OUTSIDER.to_string(),
            message: NOT_A_MEMBER,
        },
        Absent {
            label: "membership of a BOT, asked by a plain member",
            bearer: MEMBER,
            sub_resource: "memberships",
            private_channel: false,
            target: BOT.to_string(),
            message: NOT_A_MEMBER,
        },
        Absent {
            label: "membership of a numbered user, asked by an outsider on a PUBLIC channel",
            bearer: OUTSIDER,
            sub_resource: "memberships",
            private_channel: false,
            target: numbered.clone(),
            message: NOT_A_MEMBER,
        },
        Absent {
            label: "membership on a PRIVATE channel, asked by its plain member",
            bearer: MEMBER,
            sub_resource: "memberships",
            private_channel: true,
            target: OUTSIDER.to_string(),
            message: NOT_A_MEMBER,
        },
        Absent {
            label: "moderator that is a MEMBER but moderates nothing, asked by that member",
            bearer: MEMBER,
            sub_resource: "moderators",
            private_channel: false,
            target: MEMBER.to_string(),
            message: NOT_A_MODERATOR,
        },
        Absent {
            label: "moderator of an identity in no channel, asked by an outsider",
            bearer: OUTSIDER,
            sub_resource: "moderators",
            private_channel: false,
            target: OUTSIDER.to_string(),
            message: NOT_A_MODERATOR,
        },
        Absent {
            label: "ban of a MEMBER on a PRIVATE channel, asked by the creator-moderator",
            bearer: CREATOR,
            sub_resource: "bans",
            private_channel: true,
            target: MEMBER.to_string(),
            message: NOT_BANNED,
        },
        Absent {
            label: "ban of a BOT, asked by an outsider on a PUBLIC channel",
            bearer: OUTSIDER,
            sub_resource: "bans",
            private_channel: false,
            target: BOT.to_string(),
            message: NOT_BANNED,
        },
    ];

    for case in &cases {
        let channel = if case.private_channel {
            &private
        } else {
            &public
        };
        let reply = emulator
            .call(
                case.bearer,
                "GET",
                &format!(
                    "/channels/{}/{}/{}",
                    encode(channel),
                    case.sub_resource,
                    encode(&case.target)
                ),
                None,
            )
            .await;
        let label = case.label;
        assert_eq!(
            reply.status, 404,
            "case {label:?}: expected status 404, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_type, "NotFoundException",
            "case {label:?}: expected x-amzn-errortype \"NotFoundException\", got {:?}",
            reply.error_type
        );
        assert_eq!(
            reply.body["Code"].as_str(),
            Some("NotFound"),
            "case {label:?}: expected Code \"NotFound\", got {:?}",
            reply.body["Code"]
        );
        assert_eq!(
            reply.body["Message"].as_str(),
            Some(case.message),
            "case {label:?}: expected Message {:?}, got {:?}",
            case.message,
            reply.body["Message"]
        );
    }
}

/// The rule's other side: absence is reported only for a sub-resource the channel does NOT
/// hold, so each of the three reads still serves the one it does — the 404 above is a
/// decision computed from the store, not a blanket answer for the path.
#[tokio::test]
async fn a_sub_resource_the_resolved_channel_holds_is_still_served() {
    let emulator = Emulator::new();
    let channel = emulator
        .channel("held", "held-token", "RESTRICTED", "PUBLIC")
        .await;
    let added = emulator
        .add_member(CREATOR, &channel, MEMBER, "DEFAULT")
        .await;
    assert_eq!(
        added.status, 201,
        "seeding the member must answer 201, got {} {:?}",
        added.status, added.body
    );
    let banned = emulator
        .call(
            CREATOR,
            "POST",
            &format!("/channels/{}/bans", encode(&channel)),
            Some(&json!({ "MemberArn": OUTSIDER })),
        )
        .await;
    assert_eq!(
        banned.status, 201,
        "seeding the ban must answer 201, got {} {:?}",
        banned.status, banned.body
    );

    // Each read, asked for the sub-resource the channel holds, and the output member its
    // answer carries.
    for (label, uri, member) in [
        (
            "DescribeChannelMembership of the seeded member",
            format!(
                "/channels/{}/memberships/{}",
                encode(&channel),
                encode(MEMBER)
            ),
            "ChannelMembership",
        ),
        (
            "DescribeChannelModerator of the creator",
            format!(
                "/channels/{}/moderators/{}",
                encode(&channel),
                encode(CREATOR)
            ),
            "ChannelModerator",
        ),
        (
            "DescribeChannelBan of the banned outsider",
            format!("/channels/{}/bans/{}", encode(&channel), encode(OUTSIDER)),
            "ChannelBan",
        ),
    ] {
        let reply = emulator.call(CREATOR, "GET", &uri, None).await;
        assert_eq!(
            reply.status, 200,
            "case {label:?}: expected status 200, got {} {:?}",
            reply.status, reply.body
        );
        assert!(
            reply.body[member].is_object(),
            "case {label:?}: expected a {member} object, got {:?}",
            reply.body
        );
    }
}

/// What BOUNDS the rule: only a read whose own model declares `NotFoundException` reports
/// the absence. The operations that address the very same absent membership and declare no
/// 404 answer this service's one access refusal instead — HTTP 403, `Code` `Forbidden`.
#[tokio::test]
async fn an_operation_that_declares_no_not_found_keeps_the_access_refusal() {
    let emulator = Emulator::new();
    let channel = emulator
        .channel("bounded", "bounded-token", "RESTRICTED", "PUBLIC")
        .await;

    // Each row addresses the SAME membership the channel does not hold as the 404 cases do.
    let cases = vec![
        (
            "DeleteChannelMembership",
            CREATOR,
            "DELETE",
            format!(
                "/channels/{}/memberships/{}",
                encode(&channel),
                encode(OUTSIDER)
            ),
        ),
        (
            "GetChannelMembershipPreferences",
            OUTSIDER,
            "GET",
            format!(
                "/channels/{}/memberships/{}/preferences",
                encode(&channel),
                encode(OUTSIDER)
            ),
        ),
        (
            "DescribeChannelMembershipForAppInstanceUser",
            CREATOR,
            "GET",
            format!(
                "/channels/{}?scope=app-instance-user-membership&app-instance-user-arn={}",
                encode(&channel),
                encode(OUTSIDER)
            ),
        ),
    ];

    for (label, bearer, method, uri) in &cases {
        let reply = emulator.call(bearer, method, uri, None).await;
        assert_eq!(
            reply.status, 403,
            "case {label:?}: expected status 403, got {} {:?}",
            reply.status, reply.body
        );
        assert_eq!(
            reply.error_type, "ForbiddenException",
            "case {label:?}: expected x-amzn-errortype \"ForbiddenException\", got {:?}",
            reply.error_type
        );
        assert_eq!(
            reply.body["Code"].as_str(),
            Some("Forbidden"),
            "case {label:?}: expected Code \"Forbidden\", got {:?}",
            reply.body["Code"]
        );
        assert_eq!(
            reply.body["Message"].as_str(),
            Some(INSUFFICIENT_ACCESS),
            "case {label:?}: expected Message {INSUFFICIENT_ACCESS:?}, got {:?}",
            reply.body["Message"]
        );
    }
}
