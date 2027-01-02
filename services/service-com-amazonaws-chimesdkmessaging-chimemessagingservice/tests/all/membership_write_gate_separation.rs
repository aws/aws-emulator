// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH callers each of this service's three channel-write gates
//! admits, driven side by side so the differences between them are pinned rather than
//! assumed.
//!
//! RULE under test: which callers a channel write admits follows from WHAT the write changes,
//! and the three answers are three DIFFERENT sets of callers.
//!
//! * Adding a member is the rule the model states on `CreateChannelRequest`'s `Mode`
//!   (`smithy_query(query="doc",shape="CreateChannelRequest",member="Mode")`: "Administrators,
//!   moderators, and channel members can add themselves and other members to unrestricted
//!   channels. Only administrators and moderators can add members to restricted channels.") —
//!   THREE roles, so the set admitted to an add of an unrestricted channel is strictly wider
//!   than the set admitted to a moderator action.
//! * Writing the caller's OWN membership — giving it up by leaving the channel — admits
//!   exactly the identity the channel holds that membership for, which no role the channel
//!   confers widens and a ban empties: a different set again, neither a subset nor a superset
//!   of the other two.
//! * Every action this service RESERVES to the moderator role — renaming the channel, banning
//!   a member, removing ANOTHER identity's membership, and adding a member with the HIDDEN
//!   `Type` the model documents as the moderators' own tool
//!   (`smithy_query(query="doc",shape="ChannelMembershipType")`) — admits the channel's
//!   moderators and the administrators of its app instance, and nobody else.
//!
//! Each refusal is the modelled `ForbiddenException` (HTTP 403) worded for WHY the caller
//! holds nothing: the ban's sentence where a ban took the caller out of the channel, this
//! service's insufficient-access sentence otherwise.
//!
//! The sibling suites take ONE of those gates each over its own dimensions
//! (`membership_add_roles.rs` the add, `own_membership_write_refusal.rs` the own-membership
//! writes, `channel_moderation_authority.rs` and `membership_removal_roles.rs` the moderator
//! actions); this suite crosses them in ONE table, so a service that answered every gate from
//! a single role rule — or that decided a write from the OPERATION rather than from what it
//! changes — could not pass. Its harness, its promoted administrator and its ban reader are
//! `channel_moderation_authority.rs`'s rather than a second copy of them.
//!
//! The table spans what the rule generalises over: which gate decides the action (all three,
//! with two actions behind the moderator gate and the HIDDEN add behind two gates at once),
//! both `ChannelMode` values, and every standing a caller can have on the channel (its
//! moderator, an administrator of its app instance, a plain member, an identity with no role
//! on it, and an identity a ban took out of it).
//!
//! Every case drives real HTTP through the production router — restJson1 request on the wire
//! in, restJson1 response out — so nothing here can pass by reading a handler's Rust types,
//! and every verdict is read back from the one persisted channel store.

use serde_json::json;

// ONE bearer-aware harness and ONE percent-encoder per test binary.
use crate::channel_membership::{
    listed_members, Emulator, Reply, APP_INSTANCE, BANNED, CREATOR, INSUFFICIENT_ACCESS, MEMBER,
    OUTSIDER,
};
use crate::channel_messaging::encode;
use crate::channel_moderation_authority::{harness, listed_bans, ADMIN};

/// The `Name` a rename asks for, which only an admitted rename may leave on the channel.
const RENAMED: &str = "renamed-by-the-gate-case";

/// A numbered identity of [`APP_INSTANCE`] the shared harness registers, which every row's
/// channel holds a membership for until a ban takes it out — so one row's bearer holds
/// neither of the roles the channel confers and carries the channel's ban.
const BANNED_CALLER: &str =
    "arn:aws:chime:us-east-1:111122223333:app-instance/ai1/user/member44";

/// The identity a DEFAULT add puts in the channel.
fn plain_add_target() -> String {
    format!("{APP_INSTANCE}/user/member40")
}
/// The identity a HIDDEN add puts in the channel.
fn hidden_add_target() -> String {
    format!("{APP_INSTANCE}/user/member41")
}
/// A plain member whose membership the removal rows remove — never a row's own bearer, so a
/// removal row is the removal of ANOTHER identity's membership.
fn removal_target() -> String {
    format!("{APP_INSTANCE}/user/member42")
}
/// A plain member a ban row bans.
fn ban_target() -> String {
    format!("{APP_INSTANCE}/user/member43")
}
/// The identities a batch add puts in the channel — more than one, so the batch answers for a
/// LIST rather than for one member dressed as a list.
fn batch_targets() -> Vec<String> {
    vec![
        format!("{APP_INSTANCE}/user/batch10"),
        format!("{APP_INSTANCE}/user/batch11"),
    ]
}

/// One write of a channel, each decided by one of the three gates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    /// `CreateChannelMembership` with the DEFAULT type: the membership-add gate alone.
    AddMember,
    /// `CreateChannelMembership` with the HIDDEN type: the add gate and then the moderator
    /// gate the type is reserved to.
    AddHiddenMember,
    /// `DeleteChannelMembership` of the caller's OWN membership: the own-membership gate.
    LeaveChannel,
    /// `DeleteChannelMembership` of another identity's membership: the moderator gate.
    RemoveAnothersMembership,
    /// `UpdateChannel`: the moderator gate.
    RenameChannel,
    /// `CreateChannelBan`: the moderator gate.
    BanMember,
}

/// Every action the table drives, one per gate plus the two the moderator gate shares.
const ACTIONS: [Action; 6] = [
    Action::AddMember,
    Action::AddHiddenMember,
    Action::LeaveChannel,
    Action::RemoveAnothersMembership,
    Action::RenameChannel,
    Action::BanMember,
];

impl Action {
    /// The operation the row calls, as the assertion messages name it.
    fn label(self) -> &'static str {
        match self {
            Action::AddMember => "CreateChannelMembership of a DEFAULT member",
            Action::AddHiddenMember => "CreateChannelMembership of a HIDDEN member",
            Action::LeaveChannel => "DeleteChannelMembership of the caller's own membership",
            Action::RemoveAnothersMembership => {
                "DeleteChannelMembership of another identity's membership"
            }
            Action::RenameChannel => "UpdateChannel",
            Action::BanMember => "CreateChannelBan",
        }
    }

    /// The HTTP status an ACCEPTED call answers with, as the model binds it.
    fn accepted_status(self) -> u16 {
        match self {
            Action::AddMember | Action::AddHiddenMember | Action::BanMember => 201,
            Action::LeaveChannel | Action::RemoveAnothersMembership => 204,
            Action::RenameChannel => 200,
        }
    }
}

/// One caller row: the bearer, and the standing the channel (and the family's shared
/// `AppInstanceAdmin` directory) holds for it when the call is made.
struct Caller {
    case: &'static str,
    bearer: &'static str,
    /// Recorded as an administrator of the channel's OWN app instance.
    administers: bool,
    /// Holds a moderator record of the channel.
    moderates: bool,
    /// Holds a membership of the channel.
    member: bool,
    /// The channel BANS it, which took both roles above off it.
    banned: bool,
}

/// Every standing a caller can have on the channel.
const CALLERS: [Caller; 5] = [
    Caller {
        case: "the channel's creator, its first member and first moderator",
        bearer: CREATOR,
        administers: false,
        moderates: true,
        member: true,
        banned: false,
    },
    Caller {
        case: "an administrator of the channel's app instance, with no role on the channel",
        bearer: ADMIN,
        administers: true,
        moderates: false,
        member: false,
        banned: false,
    },
    Caller {
        case: "a plain member of the channel",
        bearer: MEMBER,
        administers: false,
        moderates: false,
        member: true,
        banned: false,
    },
    Caller {
        case: "an identity of the app instance with no role on the channel",
        bearer: OUTSIDER,
        administers: false,
        moderates: false,
        member: false,
        banned: false,
    },
    Caller {
        case: "an identity a ban took out of the channel",
        bearer: BANNED_CALLER,
        administers: false,
        moderates: false,
        member: false,
        banned: true,
    },
];

/// The `Message` this service owes `caller` for `action` on a channel of `mode`, or `None`
/// when the action is the caller's to take.
///
/// Computed from the documented rule of the gate that decides each action — never from a
/// per-row literal — so the table states the three rules and the cases measure them.
fn expected_refusal(action: Action, caller: &Caller, mode: &str) -> Option<&'static str> {
    // The add gate: the THREE roles the model's `Mode` rule names, the third of them only
    // where the mode is not RESTRICTED.
    let add_admitted =
        caller.administers || caller.moderates || (mode != "RESTRICTED" && caller.member);
    // The moderator gate: the channel's moderators and the administrators of its app
    // instance, and nobody else.
    let moderation_admitted = caller.administers || caller.moderates;
    // The own-membership gate: whether the channel holds the caller's own membership, worded
    // for a ban where a ban is what emptied it.
    let own_membership_refusal = if caller.banned {
        Some(BANNED)
    } else if caller.member {
        None
    } else {
        Some(INSUFFICIENT_ACCESS)
    };
    match action {
        Action::AddMember => (!add_admitted).then_some(INSUFFICIENT_ACCESS),
        Action::AddHiddenMember => {
            (!(add_admitted && moderation_admitted)).then_some(INSUFFICIENT_ACCESS)
        }
        Action::LeaveChannel => own_membership_refusal,
        Action::RemoveAnothersMembership | Action::RenameChannel | Action::BanMember => {
            (!moderation_admitted).then_some(INSUFFICIENT_ACCESS)
        }
    }
}

/// Add `who` to `channel` as a DEFAULT member, asserting the seeding was served.
async fn seed_member(emulator: &Emulator, case: &str, channel: &str, who: &str) {
    let added = emulator.add_member(CREATOR, channel, who, "DEFAULT").await;
    assert_eq!(
        added.status, 201,
        "case {case:?}: seeding the membership of {who} must answer 201, got {} {:?}",
        added.status, added.body
    );
}

/// Build the channel a row is driven on: every identity the row acts on is a member of it,
/// and the banned row's bearer is a member the channel then banned.
///
/// Each row gets its own channel, so no row depends on what another left behind.
async fn seeded(emulator: &Emulator, case: &str, token: &str, mode: &str) -> String {
    let channel = emulator.channel(case, token, mode, "PUBLIC").await;
    for who in [MEMBER.to_string(), removal_target(), ban_target()] {
        seed_member(emulator, case, &channel, &who).await;
    }
    // The banned caller is a member the channel BANS, so its row's bearer is an identity a
    // ban took out of the channel rather than one that never joined it.
    seed_member(emulator, case, &channel, BANNED_CALLER).await;
    let banned = emulator.ban(CREATOR, &channel, BANNED_CALLER).await;
    assert_eq!(
        banned.status, 201,
        "case {case:?}: banning the banned row's bearer must answer 201, got {} {:?}",
        banned.status, banned.body
    );
    channel
}

/// Drive `action` on `channel` as `bearer`.
async fn drive(emulator: &Emulator, bearer: &str, channel: &str, action: Action) -> Reply {
    match action {
        Action::AddMember => {
            emulator
                .add_member(bearer, channel, &plain_add_target(), "DEFAULT")
                .await
        }
        Action::AddHiddenMember => {
            emulator
                .add_member(bearer, channel, &hidden_add_target(), "HIDDEN")
                .await
        }
        Action::LeaveChannel => emulator.remove_member(bearer, channel, bearer).await,
        Action::RemoveAnothersMembership => {
            emulator
                .remove_member(bearer, channel, &removal_target())
                .await
        }
        Action::RenameChannel => {
            emulator
                .call(
                    bearer,
                    "PUT",
                    &format!("/channels/{}", encode(channel)),
                    Some(&json!({ "Name": RENAMED })),
                )
                .await
        }
        Action::BanMember => emulator.ban(bearer, channel, &ban_target()).await,
    }
}

/// The member ARNs the channel's roster holds, read as the channel's moderator.
async fn roster(emulator: &Emulator, channel: &str, kind: Option<&str>) -> Vec<String> {
    listed_members(&emulator.list_memberships(CREATOR, channel, kind).await)
}

/// The `Name` `DescribeChannel` reports for `channel`, read as the channel's moderator.
async fn channel_name(emulator: &Emulator, case: &str, channel: &str) -> String {
    let reply = emulator
        .call(
            CREATOR,
            "GET",
            &format!("/channels/{}", encode(channel)),
            None,
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: DescribeChannel must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["Channel"]["Name"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Whether the channel's own readers report what `action` asked for.
async fn holds(
    emulator: &Emulator,
    case: &str,
    channel: &str,
    action: Action,
    bearer: &str,
) -> bool {
    match action {
        Action::AddMember => roster(emulator, channel, None)
            .await
            .contains(&plain_add_target()),
        Action::AddHiddenMember => roster(emulator, channel, Some("HIDDEN"))
            .await
            .contains(&hidden_add_target()),
        Action::LeaveChannel => !roster(emulator, channel, None)
            .await
            .contains(&bearer.to_string()),
        Action::RemoveAnothersMembership => !roster(emulator, channel, None)
            .await
            .contains(&removal_target()),
        Action::RenameChannel => channel_name(emulator, case, channel).await == RENAMED,
        Action::BanMember => listed_bans(emulator, case, channel)
            .await
            .contains(&ban_target()),
    }
}

/// What [`holds`] reports for a call that was REFUSED — which for every action but the leave
/// is "not done", and for the leave is whether the caller held a membership to give up at
/// all: a refused call leaves the channel exactly as the row's standing had it.
fn holds_without_the_call(action: Action, caller: &Caller) -> bool {
    action == Action::LeaveChannel && !caller.member
}

/// Assert `reply` is this service's channel-write refusal, whole: status, the restJson1
/// `__type` discriminator, `Code` and the sentence the gate owes.
fn assert_refused(case: &str, reply: &Reply, message: &str) {
    assert_eq!(
        (
            reply.status,
            reply.error_code(),
            reply.body["Code"].as_str().unwrap_or("<no Code>"),
            reply.error_message(),
        ),
        (403, "ForbiddenException", "Forbidden", message),
        "case {case:?}: expected HTTP 403 ForbiddenException Forbidden {message:?}, got {} {:?}",
        reply.status,
        reply.body
    );
}

/// RULE: the gate a channel write passes follows from what the write changes, so the three
/// gates admit three different caller sets — a plain member of an UNRESTRICTED channel adds a
/// member and gives up its own membership while every moderator action refuses it, an
/// administrator of the channel's app instance holds every moderator action and the add in
/// either mode yet holds no membership of its own to give up, and an identity a ban took out
/// of the channel is refused each of the three, carrying the ban's sentence for the write of
/// its own membership and the insufficient-access sentence for the other two.
#[tokio::test]
async fn the_three_channel_write_gates_admit_three_different_caller_sets() {
    let emulator = harness();

    for (action_index, action) in ACTIONS.into_iter().enumerate() {
        for mode in ["UNRESTRICTED", "RESTRICTED"] {
            for (caller_index, caller) in CALLERS.iter().enumerate() {
                let case = format!("{} on a {mode} channel by {}", action.label(), caller.case);
                let token = format!("gate-{action_index}-{mode}-{caller_index}");
                let channel = seeded(&emulator, &case, &token, mode).await;

                let reply = drive(&emulator, caller.bearer, &channel, action).await;
                let held = holds(&emulator, &case, &channel, action, caller.bearer).await;
                match expected_refusal(action, caller, mode) {
                    None => {
                        assert_eq!(
                            reply.status,
                            action.accepted_status(),
                            "case {case:?}: expected HTTP {}, got {} {:?}",
                            action.accepted_status(),
                            reply.status,
                            reply.body
                        );
                        assert!(
                            held,
                            "case {case:?}: expected the channel's readers to report the \
                             admitted write afterwards, got that it did not happen"
                        );
                    }
                    Some(message) => {
                        assert_refused(&case, &reply, message);
                        assert_eq!(
                            held,
                            holds_without_the_call(action, caller),
                            "case {case:?}: expected the refused write to leave the channel as \
                             it was (readers reporting {}), got {held:?}",
                            holds_without_the_call(action, caller)
                        );
                    }
                }
            }
        }
    }
}

/// `BatchCreateChannelMembership` on `channel` as `bearer`, with the `Type` the row names.
async fn batch_add(
    emulator: &Emulator,
    bearer: &str,
    channel: &str,
    members: &[String],
    kind: &str,
) -> Reply {
    emulator
        .call(
            bearer,
            "POST",
            &format!(
                "/channels/{}/memberships?operation=batch-create",
                encode(channel)
            ),
            Some(&json!({ "MemberArns": members, "Type": kind })),
        )
        .await
}

/// RULE, over the other wire shape that writes memberships: a batch add passes the SAME two
/// gates the single add does, in the same order — the `Mode` rule over three roles for the add
/// itself, and the moderator gate on top of it for the HIDDEN type — so the caller set it
/// admits is the single add's, and is wider than the moderator gate's wherever the mode lets a
/// plain member add.
#[tokio::test]
async fn the_batch_add_passes_the_same_two_gates_as_the_single_add() {
    let emulator = harness();
    let targets = batch_targets();

    for (index, (mode, kind, caller, admitted)) in [
        ("UNRESTRICTED", "DEFAULT", MEMBER, true),
        ("UNRESTRICTED", "HIDDEN", MEMBER, false),
        ("RESTRICTED", "DEFAULT", MEMBER, false),
        ("RESTRICTED", "HIDDEN", MEMBER, false),
        ("UNRESTRICTED", "DEFAULT", CREATOR, true),
        ("UNRESTRICTED", "HIDDEN", CREATOR, true),
        ("RESTRICTED", "DEFAULT", CREATOR, true),
        ("RESTRICTED", "HIDDEN", CREATOR, true),
    ]
    .into_iter()
    .enumerate()
    {
        let case = format!("a batch add of {kind} members to a {mode} channel by {caller}");
        let channel = emulator
            .channel(&case, &format!("gate-batch-{index}"), mode, "PUBLIC")
            .await;
        seed_member(&emulator, &case, &channel, MEMBER).await;

        let reply = batch_add(&emulator, caller, &channel, &targets, kind).await;
        let listed = roster(&emulator, &channel, Some(kind)).await;
        if admitted {
            assert_eq!(
                reply.status, 200,
                "case {case:?}: expected HTTP 200, got {} {:?}",
                reply.status, reply.body
            );
            for target in &targets {
                assert!(
                    listed.contains(target),
                    "case {case:?}: expected the roster to hold {target} as a {kind} member, \
                     got {listed:?}"
                );
            }
        } else {
            assert_refused(&case, &reply, INSUFFICIENT_ACCESS);
            for target in &targets {
                assert!(
                    !listed.contains(target),
                    "case {case:?}: expected the refused batch to write nothing, got a roster \
                     holding {target}: {listed:?}"
                );
            }
        }
    }
}
