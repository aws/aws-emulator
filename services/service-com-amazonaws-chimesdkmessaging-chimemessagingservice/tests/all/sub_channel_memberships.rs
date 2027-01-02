// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the MEMBERSHIPS one SUB-CHANNEL of an ELASTIC channel holds.
//!
//! RULE under test: an elastic channel's memberships belong to its SUB-CHANNELS — each
//! membership records the single sub-channel the channel placed it in — so a membership
//! request that NAMES a `SubChannelId` addresses exactly the memberships placed in that
//! sub-channel and no membership of any other: the listing reports them, the single
//! membership read resolves only within them, the removal reaches only them, and a paged walk
//! resumes inside that one sub-channel's view. The set is the very one a sub-channel's
//! `MembershipCount` is counted from, so the two readers of the stored placement can never
//! disagree about which members belong to a sub-channel.
//!
//! Every case drives real HTTP through the production router — restJson1 on the wire both
//! ways — and nothing here is written down as an expected value: the placement each case
//! compares against is the one `DescribeChannelMembership` reports for that member, and the
//! count is the one `ListSubChannels` reports, so a handler that ignored the member could not
//! pass. The tables span several `ElasticChannelConfiguration` shapes (differing in
//! `MaximumSubChannels` and `TargetMembershipsPerSubChannel`), membership rosters from one
//! sub-channel's worth to the channel's whole capacity, both `ChannelMembershipType` values,
//! every page size that divides a sub-channel's view differently, and a `SubChannelId` the
//! channel does not have.
//!
//! The refusal a `SubChannelId` earns on a channel that is NOT elastic is pinned in
//! `channel_resource_refusals.rs`; where the channel's own configuration PLACES each member
//! is pinned in `sub_channels.rs`.

use std::collections::BTreeMap;

use serde_json::{json, Value};

// ONE bearer-aware harness, ONE percent-encoder and ONE statement of the sentence this
// service refuses an access it will not grant with, shared with the suites beside this one.
use crate::channel_membership::{Emulator, Reply, CREATOR, INSUFFICIENT_ACCESS};
use crate::channel_messaging::{encode, query};
// The elastic-channel builders the sub-channel suite states once.
use crate::sub_channels::{add_member, channel as create_channel, configuration, list_sub_channels, member};

/// A `SubChannelId` no elastic channel below has: well inside the modelled shape
/// (`smithy_query(query="shape", shape="SubChannelId")`: `len 1..128`, pattern
/// `^[-_a-zA-Z0-9]*$`), so what answers for it is the absence of memberships placed there
/// rather than an input refusal.
const ABSENT_SUB_CHANNEL: &str = "no-such-sub-channel_1";

/// The sentence a `NextToken` presented to a view other than the one it was issued for is
/// refused with, as AWS words it, for the operation it was presented to. Stated the way
/// `paged_listings.rs` states it for every listing of this service.
fn filters_changed(operation: &str) -> String {
    format!(
        "Pagination token exception in operation '{operation}': filter parameters changed in \
         the request"
    )
}

/// The `message` a refusal carries under either spelling: a modelled error shape of this
/// service names the member `Message`, the framework-level pagination refusal names it
/// `message`.
fn refusal_message(reply: &Reply) -> &str {
    reply
        .body
        .get("Message")
        .or_else(|| reply.body.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// `ListChannelMemberships` on `channel_arn` as `CREATOR`, with the query parameters the case
/// names (`sub-channel-id`, `type`, `max-results`, `next-token`).
async fn list_memberships(
    emulator: &Emulator,
    channel_arn: &str,
    params: &[(&str, String)],
) -> Reply {
    emulator
        .call(
            CREATOR,
            "GET",
            &format!(
                "/channels/{}/memberships{}",
                encode(channel_arn),
                query(params)
            ),
            None,
        )
        .await
}

/// The member ARNs a successful listing reported, sorted so a case compares SETS.
fn listed_members(reply: &Reply, case: &str) -> Vec<String> {
    assert_eq!(
        reply.status, 200,
        "case {case}: ListChannelMemberships must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    let mut members: Vec<String> = reply.body["ChannelMemberships"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case}: the answer must carry ChannelMemberships, got {:?}",
                reply.body
            )
        })
        .iter()
        .map(|row| {
            row["Member"]["Arn"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: a row must carry Member.Arn, got {row:?}"))
                .to_string()
        })
        .collect();
    members.sort_unstable();
    members
}

/// Add `who` to `channel_arn` as a member of `membership_type`, called by `CREATOR`.
async fn add_typed_member(
    emulator: &Emulator,
    channel_arn: &str,
    who: &str,
    membership_type: &str,
    case: &str,
) {
    let reply = emulator
        .call(
            CREATOR,
            "POST",
            &format!("/channels/{}/memberships", encode(channel_arn)),
            Some(&json!({ "MemberArn": who, "Type": membership_type })),
        )
        .await;
    assert_eq!(
        reply.status, 201,
        "case {case}: adding {who} as a {membership_type} member must answer 201, got {} {:?}",
        reply.status, reply.body
    );
}

/// The sub-channel `DescribeChannelMembership` reports `who` was placed in — the stored
/// placement every reader of the membership reports — read WITHOUT naming a sub-channel, so
/// the narrowing under test cannot decide what a case expects.
async fn placement(
    emulator: &Emulator,
    channel_arn: &str,
    who: &str,
    case: &str,
) -> Option<String> {
    let reply = emulator
        .call(
            CREATOR,
            "GET",
            &format!(
                "/channels/{}/memberships/{}",
                encode(channel_arn),
                encode(who)
            ),
            None,
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case}: DescribeChannelMembership for {who} must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["ChannelMembership"]["SubChannelId"]
        .as_str()
        .map(str::to_string)
}

/// The `MembershipCount` `ListSubChannels` reports for each sub-channel of `channel_arn`.
async fn sub_channel_counts(
    emulator: &Emulator,
    channel_arn: &str,
    case: &str,
) -> BTreeMap<String, i64> {
    let reply = list_sub_channels(emulator, CREATOR, channel_arn, "").await;
    assert_eq!(
        reply.status, 200,
        "case {case}: ListSubChannels must answer 200, got {} {:?}",
        reply.status, reply.body
    );
    reply.body["SubChannels"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "case {case}: the answer must carry SubChannels, got {:?}",
                reply.body
            )
        })
        .iter()
        .map(|row| {
            let id = row["SubChannelId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case}: a row must carry a SubChannelId, got {row:?}")
                })
                .to_string();
            let count = row["MembershipCount"].as_i64().unwrap_or_else(|| {
                panic!("case {case}: a row must carry a MembershipCount, got {row:?}")
            });
            (id, count)
        })
        .collect()
}

/// The members of `roster` the channel placed in each sub-channel, keyed by sub-channel id —
/// read back from the stored placements rather than from the creates that made them.
async fn placements(
    emulator: &Emulator,
    channel_arn: &str,
    roster: &[String],
    case: &str,
) -> BTreeMap<String, Vec<String>> {
    let mut placed: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for who in roster {
        if let Some(sub) = placement(emulator, channel_arn, who, case).await {
            placed.entry(sub).or_default().push(who.clone());
        }
    }
    for members in placed.values_mut() {
        members.sort_unstable();
    }
    placed
}

/// RULE: `ListChannelMemberships` with a `SubChannelId` reports exactly the memberships the
/// channel placed in that sub-channel — the same set `ListSubChannels` counts as its
/// `MembershipCount` — narrowed further by the `Type` filter, and reports nothing for a
/// sub-channel the channel does not have. A request that names no sub-channel keeps reporting
/// the channel's memberships whichever sub-channel holds them, including the moderators the
/// service places in none.
///
/// The rows span four `ElasticChannelConfiguration` shapes (differing in both
/// `MaximumSubChannels` and `TargetMembershipsPerSubChannel`), rosters from one sub-channel's
/// worth to the channel's whole capacity, and both `ChannelMembershipType` values — and every
/// expected set is read back from the stored placement, so no recorded sub-channel id or
/// count appears here.
#[tokio::test]
async fn a_sub_channel_listing_reports_exactly_the_memberships_placed_in_it() {
    struct Case {
        label: &'static str,
        maximum_sub_channels: usize,
        target: usize,
        members: usize,
        /// Whether the case also adds a HIDDEN member, which is placed like any other.
        hidden: bool,
    }
    let cases = [
        Case {
            label: "two sub-channels of two, filled to capacity",
            maximum_sub_channels: 2,
            target: 2,
            members: 4,
            hidden: false,
        },
        Case {
            label: "three sub-channels of two, with a hidden member",
            maximum_sub_channels: 3,
            target: 2,
            members: 5,
            hidden: true,
        },
        Case {
            label: "two sub-channels of five",
            maximum_sub_channels: 2,
            target: 5,
            members: 7,
            hidden: false,
        },
        Case {
            label: "one sub-channel's worth of members, with a hidden member",
            maximum_sub_channels: 4,
            target: 3,
            members: 2,
            hidden: true,
        },
    ];

    let emulator = Emulator::new();
    for (index, case) in cases.iter().enumerate() {
        let label = case.label;
        let channel_arn = create_channel(
            &emulator,
            label,
            &format!("sub-channel-memberships-{index}"),
            "RESTRICTED",
            "PUBLIC",
            Some(configuration(case.maximum_sub_channels, case.target)),
        )
        .await;

        let mut default_roster: Vec<String> = Vec::new();
        for joined in 1..=case.members {
            let who = member(joined);
            let added = add_member(&emulator, CREATOR, &channel_arn, &who).await;
            assert_eq!(
                added.status, 201,
                "case {label}: adding member {joined} must answer 201, got {} {:?}",
                added.status, added.body
            );
            default_roster.push(who);
        }
        let mut hidden_roster: Vec<String> = Vec::new();
        if case.hidden {
            let who = member(40 + index);
            add_typed_member(&emulator, &channel_arn, &who, "HIDDEN", label).await;
            hidden_roster.push(who);
        }

        // What the STORE says: the sub-channel each membership was placed in, per type.
        let placed_default = placements(&emulator, &channel_arn, &default_roster, label).await;
        let placed_hidden = placements(&emulator, &channel_arn, &hidden_roster, label).await;
        let counts = sub_channel_counts(&emulator, &channel_arn, label).await;

        // Reader one and reader two of that same placement agree: a sub-channel's
        // `MembershipCount` is the number of memberships the narrowed listings report for it.
        for (sub, count) in &counts {
            let defaults = placed_default.get(sub).cloned().unwrap_or_default();
            let hiddens = placed_hidden.get(sub).cloned().unwrap_or_default();
            let expected = i64::try_from(defaults.len() + hiddens.len())
                .expect("the membership count fits an i64");
            assert_eq!(
                *count, expected,
                "case {label}: sub-channel {sub} holds the memberships {defaults:?} and \
                 {hiddens:?}, so its MembershipCount must be {expected}, got {count}"
            );

            let narrowed = list_memberships(
                &emulator,
                &channel_arn,
                &[("sub-channel-id", sub.clone())],
            )
            .await;
            assert_eq!(
                listed_members(&narrowed, label),
                defaults,
                "case {label}: listing sub-channel {sub} must report exactly the DEFAULT \
                 members placed in it, got {:?}",
                narrowed.body
            );

            let hidden_view = list_memberships(
                &emulator,
                &channel_arn,
                &[
                    ("sub-channel-id", sub.clone()),
                    ("type", "HIDDEN".to_string()),
                ],
            )
            .await;
            assert_eq!(
                listed_members(&hidden_view, label),
                hiddens,
                "case {label}: listing sub-channel {sub} for HIDDEN members must report \
                 exactly the hidden memberships placed in it, got {:?}",
                hidden_view.body
            );
        }

        // The narrowed views PARTITION the channel's own listing: every DEFAULT member the
        // unnarrowed listing reports is reported by exactly one sub-channel's listing, and
        // the creator — which moderates the channel, so the service places it in no
        // sub-channel — is reported by none of them.
        let whole = listed_members(
            &list_memberships(&emulator, &channel_arn, &[]).await,
            label,
        );
        let mut union: Vec<String> = placed_default
            .values()
            .flat_map(|members| members.iter().cloned())
            .collect();
        union.sort_unstable();
        let mut expected_whole = union.clone();
        expected_whole.push(CREATOR.to_string());
        expected_whole.sort_unstable();
        assert_eq!(
            whole, expected_whole,
            "case {label}: the unnarrowed listing must report the channel's DEFAULT members \
             whichever sub-channel holds them, beside the moderator placed in none, got \
             {whole:?}"
        );
        for (sub, members) in &placed_default {
            assert!(
                !members.contains(&CREATOR.to_string()),
                "case {label}: the moderator is placed in no sub-channel, so {sub} must not \
                 hold it, got {members:?}"
            );
        }

        // A sub-channel the channel does not have holds no membership at all, which is an
        // empty page rather than a refusal.
        let absent = list_memberships(
            &emulator,
            &channel_arn,
            &[("sub-channel-id", ABSENT_SUB_CHANNEL.to_string())],
        )
        .await;
        assert_eq!(
            (listed_members(&absent, label), absent.body["NextToken"].as_str()),
            (Vec::<String>::new(), None),
            "case {label}: a sub-channel the channel does not have holds no membership, got \
             {:?}",
            absent.body
        );

        // Listing changed nothing a later caller sees: the placements and the counts are
        // exactly the ones the reads above were compared with.
        assert_eq!(
            sub_channel_counts(&emulator, &channel_arn, label).await,
            counts,
            "case {label}: listing memberships must leave every MembershipCount as it was"
        );
    }
}

/// RULE: a page of one sub-channel's memberships resumes inside THAT sub-channel's view, so a
/// walk under `MaxResults` reports each of its memberships once and no membership of another
/// sub-channel, and a `NextToken` issued for one sub-channel's view is refused by every other
/// view of the same listing — the sub-channel is a dimension of the view the token is issued
/// for.
///
/// The rows span every page size that divides a sub-channel's view differently, each
/// sub-channel of the channel, and the two other views a token can be presented to: another
/// sub-channel's, and the channel's unnarrowed listing.
#[tokio::test]
async fn paging_a_sub_channels_memberships_stays_inside_that_sub_channel() {
    let emulator = Emulator::new();
    let channel_arn = create_channel(
        &emulator,
        "paged sub-channels",
        "sub-channel-paging-token",
        "RESTRICTED",
        "PUBLIC",
        Some(configuration(3, 2)),
    )
    .await;
    let mut roster: Vec<String> = Vec::new();
    for joined in 1..=6 {
        let who = member(joined);
        let added = add_member(&emulator, CREATOR, &channel_arn, &who).await;
        assert_eq!(
            added.status, 201,
            "seeding member {joined}: CreateChannelMembership must answer 201, got {} {:?}",
            added.status, added.body
        );
        roster.push(who);
    }
    let placed = placements(&emulator, &channel_arn, &roster, "paged sub-channels").await;
    assert!(
        placed.len() >= 2,
        "the roster must fill at least two sub-channels for this rule to have two views, got \
         {placed:?}"
    );

    for (sub, members) in &placed {
        for page_size in 1..=members.len() {
            let case = format!("sub-channel {sub} at max-results={page_size}");
            let mut walked: Vec<String> = Vec::new();
            let mut token: Option<String> = None;
            let mut reached_the_end = false;
            // A page carries at least one row, so the walk can never need more requests than
            // the view has rows: one more would mean a token resumed where it should not.
            for _ in 0..=members.len() {
                let mut params: Vec<(&str, String)> = vec![
                    ("sub-channel-id", sub.clone()),
                    ("max-results", page_size.to_string()),
                ];
                if let Some(token) = &token {
                    params.push(("next-token", token.clone()));
                }
                let reply = list_memberships(&emulator, &channel_arn, &params).await;
                let page = listed_members(&reply, &case);
                assert!(
                    page.len() <= page_size,
                    "case {case}: a page must hold at most {page_size} rows, got {page:?}"
                );
                walked.extend(page);
                match reply.body["NextToken"].as_str() {
                    Some(next) => token = Some(next.to_string()),
                    None => {
                        reached_the_end = true;
                        break;
                    }
                }
            }
            assert!(
                reached_the_end,
                "case {case}: the walk must end without a NextToken, got {walked:?}"
            );
            walked.sort_unstable();
            assert_eq!(
                &walked, members,
                "case {case}: the walk must report exactly this sub-channel's memberships, got \
                 {walked:?}"
            );
        }
    }

    // A token issued for ONE sub-channel's view resumes that view and no other.
    let subs: Vec<&String> = placed.keys().collect();
    let issuing = subs[0];
    let other = subs[1];
    let first = list_memberships(
        &emulator,
        &channel_arn,
        &[
            ("sub-channel-id", issuing.to_string()),
            ("max-results", "1".to_string()),
        ],
    )
    .await;
    let token = first.body["NextToken"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "a partial view of sub-channel {issuing} must hand out a NextToken, got {:?}",
                first.body
            )
        })
        .to_string();
    for (label, presented) in [
        (
            format!("another sub-channel ({other})"),
            vec![
                ("sub-channel-id", other.to_string()),
                ("max-results", "1".to_string()),
                ("next-token", token.clone()),
            ],
        ),
        (
            "the channel's unnarrowed listing".to_string(),
            vec![
                ("max-results", "1".to_string()),
                ("next-token", token.clone()),
            ],
        ),
    ] {
        let refused = list_memberships(&emulator, &channel_arn, &presented).await;
        let expected = filters_changed("ListChannelMemberships");
        assert_eq!(
            (
                refused.status,
                refused.error_code(),
                refusal_message(&refused)
            ),
            (400, "ValidationException", expected.as_str()),
            "case a token issued for sub-channel {issuing} presented to {label}: expected HTTP \
             400 ValidationException {expected:?}, got {} {:?}",
            refused.status,
            refused.body
        );
    }

    // The token still resumes the view it WAS issued for: the refusals above are about the
    // request's own view, and nothing about the token was consumed by them.
    let resumed = list_memberships(
        &emulator,
        &channel_arn,
        &[
            ("sub-channel-id", issuing.to_string()),
            ("max-results", "1".to_string()),
            ("next-token", token),
        ],
    )
    .await;
    let rows = listed_members(&resumed, "resuming the issuing view");
    let expected_first = listed_members(&first, "the first page of the issuing view");
    assert!(
        rows.len() == 1 && rows[0] != expected_first[0],
        "case resuming sub-channel {issuing}: the token must resume after {:?}, got {rows:?}",
        expected_first[0]
    );
}

/// RULE: a single-membership read and a membership REMOVAL that name a `SubChannelId`
/// address only the membership placed in that sub-channel: the membership of any other
/// sub-channel is withheld and left in place, answered exactly as a membership the channel
/// does not hold is — HTTP 403 `ForbiddenException` with this service's access sentence —
/// while the membership of the named sub-channel is reported, and removed, with the placement
/// the store holds for it.
///
/// The rows span every member of a channel whose roster fills more than one sub-channel, read
/// and removed under its OWN sub-channel and under another's, so neither verdict can come
/// from anything but the stored placement.
#[tokio::test]
async fn a_membership_read_and_removal_address_only_the_named_sub_channel() {
    let emulator = Emulator::new();
    let channel_arn = create_channel(
        &emulator,
        "narrowed membership reads",
        "sub-channel-membership-reads-token",
        "UNRESTRICTED",
        "PRIVATE",
        Some(configuration(2, 2)),
    )
    .await;
    let mut roster: Vec<String> = Vec::new();
    for joined in 1..=4 {
        let who = member(joined);
        let added = add_member(&emulator, CREATOR, &channel_arn, &who).await;
        assert_eq!(
            added.status, 201,
            "seeding member {joined}: CreateChannelMembership must answer 201, got {} {:?}",
            added.status, added.body
        );
        roster.push(who);
    }
    let placed = placements(&emulator, &channel_arn, &roster, "narrowed membership reads").await;
    assert!(
        placed.len() >= 2,
        "the roster must fill at least two sub-channels, got {placed:?}"
    );

    /// One membership, beside the sub-channel it sits in and one it does not.
    struct Row {
        who: String,
        own: String,
        other: String,
    }
    let rows: Vec<Row> = placed
        .iter()
        .flat_map(|(own, members)| {
            let other = placed
                .keys()
                .find(|candidate| *candidate != own)
                .expect("the channel holds a second sub-channel")
                .clone();
            members.iter().map(move |who| Row {
                who: who.clone(),
                own: own.clone(),
                other: other.clone(),
            })
        })
        .collect();

    for row in &rows {
        let case = format!("{} placed in {}", row.who, row.own);
        let read = emulator
            .call(
                CREATOR,
                "GET",
                &format!(
                    "/channels/{}/memberships/{}{}",
                    encode(&channel_arn),
                    encode(&row.who),
                    query(&[("sub-channel-id", row.own.clone())])
                ),
                None,
            )
            .await;
        assert_eq!(
            (
                read.status,
                read.body["ChannelMembership"]["Member"]["Arn"].as_str(),
                read.body["ChannelMembership"]["SubChannelId"].as_str(),
            ),
            (200, Some(row.who.as_str()), Some(row.own.as_str())),
            "case {case}: reading it under its own sub-channel must report it with that \
             placement, got {} {:?}",
            read.status,
            read.body
        );

        let withheld = emulator
            .call(
                CREATOR,
                "GET",
                &format!(
                    "/channels/{}/memberships/{}{}",
                    encode(&channel_arn),
                    encode(&row.who),
                    query(&[("sub-channel-id", row.other.clone())])
                ),
                None,
            )
            .await;
        assert_eq!(
            (
                withheld.status,
                withheld.error_code(),
                refusal_message(&withheld)
            ),
            (403, "ForbiddenException", INSUFFICIENT_ACCESS),
            "case {case}: reading it under sub-channel {} must be withheld as an access \
             refusal, got {} {:?}",
            row.other,
            withheld.status,
            withheld.body
        );

        let unremoved = emulator
            .call(
                CREATOR,
                "DELETE",
                &format!(
                    "/channels/{}/memberships/{}{}",
                    encode(&channel_arn),
                    encode(&row.who),
                    query(&[("sub-channel-id", row.other.clone())])
                ),
                None,
            )
            .await;
        assert_eq!(
            (
                unremoved.status,
                unremoved.error_code(),
                refusal_message(&unremoved)
            ),
            (403, "ForbiddenException", INSUFFICIENT_ACCESS),
            "case {case}: removing it under sub-channel {} must be refused, got {} {:?}",
            row.other,
            unremoved.status,
            unremoved.body
        );
        let survived = list_memberships(
            &emulator,
            &channel_arn,
            &[("sub-channel-id", row.own.clone())],
        )
        .await;
        assert!(
            listed_members(&survived, &case).contains(&row.who),
            "case {case}: a removal addressed to another sub-channel must leave the \
             membership in place, got {:?}",
            survived.body
        );
    }

    // Removing each membership under its OWN sub-channel takes it out of that sub-channel's
    // listing and off that sub-channel's count, whichever reader looks.
    for row in &rows {
        let case = format!("{} removed from {}", row.who, row.own);
        let before = sub_channel_counts(&emulator, &channel_arn, &case).await;
        let removed = emulator
            .call(
                CREATOR,
                "DELETE",
                &format!(
                    "/channels/{}/memberships/{}{}",
                    encode(&channel_arn),
                    encode(&row.who),
                    query(&[("sub-channel-id", row.own.clone())])
                ),
                None,
            )
            .await;
        assert_eq!(
            removed.status, 204,
            "case {case}: removing it under its own sub-channel must answer 204, got {} {:?}",
            removed.status, removed.body
        );
        let after = sub_channel_counts(&emulator, &channel_arn, &case).await;
        let expected = before[&row.own] - 1;
        assert_eq!(
            after.get(&row.own).copied(),
            Some(expected),
            "case {case}: the sub-channel's MembershipCount must fall to {expected}, got {after:?}"
        );
        let listing = list_memberships(
            &emulator,
            &channel_arn,
            &[("sub-channel-id", row.own.clone())],
        )
        .await;
        assert!(
            !listed_members(&listing, &case).contains(&row.who),
            "case {case}: the removed membership must be gone from the sub-channel's listing, \
             got {:?}",
            listing.body
        );
    }
}
