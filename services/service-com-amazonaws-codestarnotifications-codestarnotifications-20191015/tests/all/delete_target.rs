// SPDX-License-Identifier: CC0-1.0

//! What `DeleteTarget` does to the account's target registry and to the rules subscribed
//! to an address, over the wire.
//!
//! Each suite asserts a RULE over a TABLE of inputs rather than one recorded request:
//!
//! * `ForceUnsubscribeAll` authorises dropping the associations, so a forced delete
//!   removes the address from EVERY rule of the ACCOUNT that carries it, leaves every
//!   other address of those rules standing, and drops the target from `ListTargets`;
//! * without that authorisation an address a rule still subscribes to is not deleted:
//!   the call is refused with the modelled `ValidationException` and nothing changes;
//! * an address no rule subscribes to is a success that deletes nothing, whatever
//!   `ForceUnsubscribeAll` says, so the delete is idempotent;
//! * a target is an account-wide resource, so the rules a delete resolves are those of
//!   the whole account, however many regions hold them;
//! * dropping a target MODIFIES the rule, so the delete moves the instant of every rule
//!   whose own target list it left holding something different — and of no other rule.
//!
//! The harness (`Emulator`, `error_code`, `string`, …) is the one
//! `notification_rule_lifecycle` already builds: one shared engine behind the same
//! `MultiServiceRouter` dispatch the emulator serves production requests with.

use serde_json::{json, Value};

use crate::notification_rule_lifecycle::{
    error_code, message, string, target_addresses_of, Emulator,
};

/// The target types these suites subscribe, which are `TargetSummary$TargetType`'s own
/// documented values ("Amazon Q Developer in chat applications topics are specified as
/// `SNS`", clients for Slack as `AWSChatbotSlack`, for Microsoft Teams as
/// `AWSChatbotMicrosoftTeams`).
const TARGET_TYPES: [&str; 3] = ["SNS", "AWSChatbotSlack", "AWSChatbotMicrosoftTeams"];

/// An address of the form the target type uses, carrying the region so no two regions of
/// one suite share an address by accident.
fn address_for(region: &str, label: &str, target_type: &str) -> String {
    match target_type {
        "SNS" => format!("arn:aws:sns:{region}:123456789012:{label}"),
        other => format!(
            "arn:aws:chatbot::123456789012:chat-configuration/{}/{label}-{region}",
            other.to_ascii_lowercase()
        ),
    }
}

/// Create a rule in `region` carrying `targets`, and return its ARN.
async fn create_rule(
    emulator: &Emulator,
    case: &str,
    region: &str,
    name: &str,
    targets: &[(&str, String)],
) -> String {
    let body = json!({
        "Name": name,
        "Resource": format!("arn:aws:codecommit:{region}:123456789012:{name}"),
        "DetailType": "BASIC",
        "EventTypeIds": ["codecommit-repository-pull-request-created"],
        "Targets": targets
            .iter()
            .map(|(target_type, address)| json!({
                "TargetType": target_type,
                "TargetAddress": address,
            }))
            .collect::<Vec<Value>>(),
    });
    let (status, created) = emulator
        .post_in(region, "/createNotificationRule", &body)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: seeding rule {name:?} must succeed, got {status} with {created}"
    );
    let arn = string(&created, "Arn");
    assert!(
        !arn.is_empty(),
        "case {case:?}: the seeded rule must report an ARN, got {created}"
    );
    arn
}

/// The addresses `DescribeNotificationRule` reports for one rule, in the order served.
async fn rule_addresses(emulator: &Emulator, case: &str, region: &str, arn: &str) -> Vec<String> {
    let (status, described) = emulator
        .post_in(region, "/describeNotificationRule", &json!({ "Arn": arn }))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from /describeNotificationRule, got {status} with {described}"
    );
    target_addresses_of(&described)
}

/// The addresses `ListTargets` reports in `region`, in the order served.
async fn listed_addresses(emulator: &Emulator, case: &str, region: &str) -> Vec<String> {
    let (status, listed) = emulator.post_in(region, "/listTargets", &json!({})).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from /listTargets, got {status} with {listed}"
    );
    target_addresses_of(&listed)
}

/// RULE: a delete that carries the authorisation to drop the associations removes the
/// address from every rule of the account that subscribes to it, leaves every other
/// address those rules carry standing, and drops the target from the registry.
///
/// The rows differ in how many rules share the address and in the type it was subscribed
/// with — the dimensions the rule generalises over.
#[tokio::test]
async fn a_forced_delete_removes_the_address_from_every_rule_that_carries_it() {
    for (case, sharing_rules, target_type) in [
        ("one rule, an SNS topic", 1usize, TARGET_TYPES[0]),
        ("two rules, a Slack client", 2, TARGET_TYPES[1]),
        ("four rules, a Microsoft Teams client", 4, TARGET_TYPES[2]),
    ] {
        let emulator = Emulator::new();
        let region = "us-east-1";
        let shared = address_for(region, "shared", target_type);

        // Every rule carries the shared address AND one address of its own, so the
        // assertion proves only the address named is removed.
        let mut rules: Vec<(String, String)> = Vec::new();
        for index in 0..sharing_rules {
            let private = address_for(region, &format!("private-{index}"), TARGET_TYPES[0]);
            let arn = create_rule(
                &emulator,
                case,
                region,
                &format!("sharer-{index}"),
                &[
                    (target_type, shared.clone()),
                    (TARGET_TYPES[0], private.clone()),
                ],
            )
            .await;
            rules.push((arn, private));
        }

        let (status, deleted) = emulator
            .post_in(
                region,
                "/deleteTarget",
                &json!({ "TargetAddress": shared, "ForceUnsubscribeAll": true }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a forced delete must succeed, got {status} with {deleted}"
        );
        assert_eq!(
            deleted.as_object().map_or(0, serde_json::Map::len),
            0,
            "case {case:?}: DeleteTarget models no output members, got {deleted}"
        );

        for (arn, private) in &rules {
            let remaining = rule_addresses(&emulator, case, region, arn).await;
            assert_eq!(
                remaining,
                vec![private.clone()],
                "case {case:?}: rule {arn} must keep only its own address, got {remaining:?}"
            );
        }

        let listed = listed_addresses(&emulator, case, region).await;
        let expected: Vec<String> = rules.iter().map(|(_, private)| private.clone()).collect();
        assert_eq!(
            listed, expected,
            "case {case:?}: the deleted target must leave the registry, got {listed:?}"
        );

        // And deleting it again is a success that changes nothing: the operation models
        // no not-found error.
        let (status, again) = emulator
            .post_in(
                region,
                "/deleteTarget",
                &json!({ "TargetAddress": shared, "ForceUnsubscribeAll": true }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: repeating the delete must succeed, got {status} with {again}"
        );
        let listed_again = listed_addresses(&emulator, case, region).await;
        assert_eq!(
            listed_again, expected,
            "case {case:?}: repeating the delete must change nothing, got {listed_again:?}"
        );
    }
}

/// RULE: without the authorisation to drop the associations, an address a rule still
/// subscribes to is not deleted — the call is refused with the one client error this
/// operation models, and every rule keeps its target list.
///
/// The rows differ in how many rules hold the address, and in whether the request leaves
/// `ForceUnsubscribeAll` to its documented default (FALSE) or states it.
#[tokio::test]
async fn an_address_in_use_is_not_deleted_without_the_force_member() {
    for (case, sharing_rules, force_member) in [
        ("one rule, the member omitted", 1usize, None),
        ("one rule, the member stated false", 1, Some(false)),
        ("three rules, the member omitted", 3, None),
        ("three rules, the member stated false", 3, Some(false)),
    ] {
        let emulator = Emulator::new();
        let region = "us-east-1";
        let shared = address_for(region, "in-use", TARGET_TYPES[0]);

        let mut rules: Vec<String> = Vec::new();
        for index in 0..sharing_rules {
            rules.push(
                create_rule(
                    &emulator,
                    case,
                    region,
                    &format!("holder-{index}"),
                    &[(TARGET_TYPES[0], shared.clone())],
                )
                .await,
            );
        }

        let mut request = json!({ "TargetAddress": shared });
        if let Some(force) = force_member {
            request["ForceUnsubscribeAll"] = json!(force);
        }
        let (status, refused) = emulator.post_in(region, "/deleteTarget", &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: an address still in use must be refused, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: got {refused}"
        );
        let message = message(&refused);
        assert!(
            message.contains("ForceUnsubscribeAll"),
            "case {case:?}: the refusal must name the member that authorises the \
             removal, got {refused}"
        );
        assert!(
            !message.contains(&shared),
            "case {case:?}: the refusal must not repeat the sensitive address, got {refused}"
        );

        // Nothing moved: every rule still carries the address, and so does the registry.
        for arn in &rules {
            let remaining = rule_addresses(&emulator, case, region, arn).await;
            assert_eq!(
                remaining,
                vec![shared.clone()],
                "case {case:?}: a refused delete must leave rule {arn} untouched, got {remaining:?}"
            );
        }
        let listed = listed_addresses(&emulator, case, region).await;
        assert_eq!(
            listed,
            vec![shared.clone()],
            "case {case:?}: a refused delete must leave the registry untouched, got {listed:?}"
        );
    }
}

/// RULE: an address no rule of the account subscribes to is a success that deletes
/// nothing, whatever `ForceUnsubscribeAll` says.
///
/// The rows differ in why the address is unsubscribed (never seen, released by an
/// `Unsubscribe`) and in the value of the force member.
#[tokio::test]
async fn deleting_an_unsubscribed_address_succeeds_and_deletes_nothing() {
    for force in [None, Some(false), Some(true)] {
        let emulator = Emulator::new();
        let region = "us-east-1";
        let kept = address_for(region, "kept", TARGET_TYPES[0]);
        let released = address_for(region, "released", TARGET_TYPES[1]);

        let case = format!("ForceUnsubscribeAll={force:?}");
        let arn = create_rule(
            &emulator,
            &case,
            region,
            "holder",
            &[
                (TARGET_TYPES[0], kept.clone()),
                (TARGET_TYPES[1], released.clone()),
            ],
        )
        .await;
        let (status, unsubscribed) = emulator
            .post_in(
                region,
                "/unsubscribe",
                &json!({ "Arn": arn, "TargetAddress": released }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: releasing an address must succeed, got {status} with {unsubscribed}"
        );

        let never_seen = address_for(region, "never-subscribed", TARGET_TYPES[2]);
        for address in [&never_seen, &released] {
            let mut request = json!({ "TargetAddress": address });
            if let Some(value) = force {
                request["ForceUnsubscribeAll"] = json!(value);
            }
            let (status, deleted) = emulator.post_in(region, "/deleteTarget", &request).await;
            assert_eq!(
                status, 200,
                "case {case:?}: deleting an unsubscribed address must succeed, got \
                 {status} with {deleted}"
            );
        }

        let remaining = rule_addresses(&emulator, &case, region, &arn).await;
        assert_eq!(
            remaining,
            vec![kept.clone()],
            "case {case:?}: the rule must keep the address nothing deleted, got {remaining:?}"
        );
        let listed = listed_addresses(&emulator, &case, region).await;
        assert_eq!(
            listed,
            vec![kept.clone()],
            "case {case:?}: the registry must keep that target, got {listed:?}"
        );
    }
}

/// The regions these cross-region suites subscribe one address in. Any region is a valid
/// credential scope for this service, so the set is arbitrary; what matters is that the
/// delete is signed for one of them while rules of the others hold the same address.
const REGIONS: [&str; 3] = ["us-east-1", "eu-west-1", "ap-south-1"];

/// Subscribe `shared` to one rule per region of `REGIONS` and return `(region, ARN)` for
/// each, so a suite can assert what every region reports after one delete.
async fn seed_one_rule_per_region(
    emulator: &Emulator,
    case: &str,
    shared: &str,
) -> Vec<(&'static str, String)> {
    let mut rules: Vec<(&'static str, String)> = Vec::new();
    for region in REGIONS {
        let arn = create_rule(
            emulator,
            case,
            region,
            // The name carries the region: a rule name is taken for the whole account, so
            // one name cannot be re-used by the next region's rule.
            &format!("cross-region-holder-{region}"),
            &[(TARGET_TYPES[0], shared.to_string())],
        )
        .await;
        rules.push((region, arn));
    }
    rules
}

/// RULE: a target is an account-wide resource, so a forced delete drops the address's
/// associations with every notification rule of the ACCOUNT — a rule of another region
/// subscribed to the SAME address loses it too, and the registry entry leaves with the
/// last subscription, so no region's `ListTargets` reports it any more.
///
/// The rows differ in the region the delete is signed for — including one that holds a
/// subscribing rule and, as the last row, one that holds no rule at all — the dimension
/// the account-wide scope generalises over.
#[tokio::test]
async fn a_forced_delete_drops_the_associations_of_every_region_of_the_account() {
    for signing_region in [REGIONS[0], REGIONS[1], REGIONS[2], "ca-central-1"] {
        let case = format!("delete signed for {signing_region}");
        let emulator = Emulator::new();
        let shared = "arn:aws:sns:us-east-1:123456789012:cross-region-topic".to_string();
        let rules = seed_one_rule_per_region(&emulator, &case, &shared).await;

        let (status, deleted) = emulator
            .post_in(
                signing_region,
                "/deleteTarget",
                &json!({ "TargetAddress": shared, "ForceUnsubscribeAll": true }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a forced delete must succeed, got {status} with {deleted}"
        );

        for (region, arn) in &rules {
            let remaining = rule_addresses(&emulator, &case, region, arn).await;
            assert_eq!(
                remaining,
                Vec::<String>::new(),
                "case {case:?}: rule {arn} of {region} must have lost the address, got \
                 {remaining:?}"
            );
            let listed = listed_addresses(&emulator, &case, region).await;
            assert_eq!(
                listed,
                Vec::<String>::new(),
                "case {case:?}: {region}'s registry must no longer report the target, got \
                 {listed:?}"
            );
        }
    }
}

/// RULE: the associations that refuse an unauthorised delete are the account's too, so an
/// address only rules of OTHER regions subscribe to is refused rather than answered with a
/// success that deletes nothing, and the refusal counts every subscribing rule of the
/// account.
///
/// The rows differ in the region the delete is signed for (one holding a subscriber, one
/// holding none) and in whether the request omits `ForceUnsubscribeAll` or states its
/// documented default.
#[tokio::test]
async fn an_address_in_use_in_another_region_is_refused_without_the_force_member() {
    for signing_region in [REGIONS[0], "ca-central-1"] {
        for force_member in [None, Some(false)] {
            let case = format!("delete signed for {signing_region}, force {force_member:?}");
            let emulator = Emulator::new();
            let shared = "arn:aws:sns:us-east-1:123456789012:cross-region-topic".to_string();
            let rules = seed_one_rule_per_region(&emulator, &case, &shared).await;

            let mut request = json!({ "TargetAddress": shared });
            if let Some(force) = force_member {
                request["ForceUnsubscribeAll"] = json!(force);
            }
            let (status, refused) = emulator
                .post_in(signing_region, "/deleteTarget", &request)
                .await;
            assert_eq!(
                status, 400,
                "case {case:?}: an address the account still uses must be refused, got \
                 {status} with {refused}"
            );
            assert_eq!(
                error_code(&refused),
                "ValidationException",
                "case {case:?}: got {refused}"
            );
            let message = message(&refused);
            assert!(
                message.contains(&format!("{} notification rules", rules.len())),
                "case {case:?}: the refusal must count every subscribing rule of the \
                 account, got {refused}"
            );

            // Nothing moved: every region's rule still carries the address.
            for (region, arn) in &rules {
                let remaining = rule_addresses(&emulator, &case, region, arn).await;
                assert_eq!(
                    remaining,
                    vec![shared.clone()],
                    "case {case:?}: a refused delete must leave rule {arn} of {region} \
                     untouched, got {remaining:?}"
                );
            }
        }
    }
}

/// The two instants one rule reports, as `DescribeNotificationRule` states them:
/// `(CreatedTimestamp, LastModifiedTimestamp)`. Both travel as epoch seconds, so one
/// call's instant compares with another's as a number.
async fn timestamps(emulator: &Emulator, case: &str, region: &str, arn: &str) -> (f64, f64) {
    let (status, described) = emulator
        .post_in(region, "/describeNotificationRule", &json!({ "Arn": arn }))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from /describeNotificationRule, got {status} with {described}"
    );
    let read = |member: &str| {
        described
            .get(member)
            .and_then(Value::as_f64)
            .unwrap_or_else(|| {
                panic!("case {case:?}: the describe must report {member}, got {described}")
            })
    };
    (read("CreatedTimestamp"), read("LastModifiedTimestamp"))
}

/// RULE: dropping a target MODIFIES the rule, so a delete moves the instant a rule
/// reports as the one it was most recently updated at for every rule whose own target
/// list it left holding something different — and for no other rule of the account.
/// `CreatedTimestamp` never moves.
///
/// The rows differ along what the rule generalises over: how many rules share the deleted
/// address, the type it was subscribed with, and the region each subscribing rule lives
/// in. Every row also holds a BYSTANDER rule — one the delete resolves nothing for — so
/// each row asserts both halves of the rule at once.
#[tokio::test]
async fn a_forced_delete_moves_the_instant_of_every_rule_whose_targets_it_changed() {
    // (case, the regions holding a rule subscribed to the shared address, the type it is
    // subscribed with)
    let rows: &[(&str, &[&str], &str)] = &[
        ("one rule, an SNS topic", &["us-east-1"], TARGET_TYPES[0]),
        (
            "two rules of one region, a Slack client",
            &["us-east-1", "us-east-1"],
            TARGET_TYPES[1],
        ),
        (
            "three rules across three regions, a Microsoft Teams client",
            &REGIONS,
            TARGET_TYPES[2],
        ),
    ];

    for (case, holding_regions, target_type) in rows {
        let emulator = Emulator::new();
        let shared = address_for("account", "shared-instant", target_type);

        let mut holders: Vec<(&str, String)> = Vec::new();
        for (index, region) in holding_regions.iter().enumerate() {
            let arn = create_rule(
                &emulator,
                case,
                region,
                &format!("instant-holder-{index}-{region}"),
                &[(target_type, shared.clone())],
            )
            .await;
            holders.push((region, arn));
        }

        // The bystander carries an address of its own, so the delete resolves nothing for
        // it and must leave its instant exactly where it was.
        let bystander_region = holding_regions[0];
        let bystander_address = address_for(bystander_region, "bystander", TARGET_TYPES[0]);
        let bystander = create_rule(
            &emulator,
            case,
            bystander_region,
            "instant-bystander",
            &[(TARGET_TYPES[0], bystander_address.clone())],
        )
        .await;

        let mut before: Vec<(f64, f64)> = Vec::new();
        for (region, arn) in &holders {
            before.push(timestamps(&emulator, case, region, arn).await);
        }
        let bystander_before = timestamps(&emulator, case, bystander_region, &bystander).await;

        let (status, deleted) = emulator
            .post_in(
                holding_regions[0],
                "/deleteTarget",
                &json!({ "TargetAddress": shared, "ForceUnsubscribeAll": true }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a forced delete must succeed, got {status} with {deleted}"
        );

        for ((region, arn), (created_before, modified_before)) in holders.iter().zip(&before) {
            let (created_after, modified_after) = timestamps(&emulator, case, region, arn).await;
            assert!(
                modified_after > *modified_before,
                "case {case:?}: rule {arn} of {region} lost the target, so its \
                 LastModifiedTimestamp must move forward, got {modified_before} then \
                 {modified_after}"
            );
            assert_eq!(
                created_after, *created_before,
                "case {case:?}: rule {arn} must keep its CreatedTimestamp, got \
                 {created_before} then {created_after}"
            );
        }

        let bystander_after = timestamps(&emulator, case, bystander_region, &bystander).await;
        assert_eq!(
            bystander_after, bystander_before,
            "case {case:?}: a rule the delete changed nothing on must keep both instants, \
             got {bystander_before:?} then {bystander_after:?}"
        );
    }
}

/// What a row of the no-change table deletes: an address no rule of the account ever
/// subscribed, one a rule released again, or one a rule still holds — which a request
/// without the authorisation to drop the associations is refused for.
#[derive(Clone, Copy, Debug)]
enum Deleted {
    NeverSubscribed,
    Released,
    StillHeld,
}

/// RULE: the other half — a delete that left no rule holding different targets modified
/// nothing, so every rule of the account keeps the instant it reports as the one it was
/// most recently updated at (and its `CreatedTimestamp`), whether the call succeeded
/// deleting nothing or was refused.
///
/// The rows differ along what the rule generalises over: why the delete changes no rule
/// (the address was never subscribed, was released by an `Unsubscribe`, or is still held
/// by a rule so the call is refused) and the value of `ForceUnsubscribeAll` (omitted,
/// false, true).
#[tokio::test]
async fn a_delete_that_changed_no_rules_targets_moves_no_instant() {
    for deleted in [
        Deleted::NeverSubscribed,
        Deleted::Released,
        Deleted::StillHeld,
    ] {
        for force in [None, Some(false), Some(true)] {
            // A still-held address is deleted only with the authorisation: with it the
            // call DOES change the rule, which the suite above asserts.
            if matches!(deleted, Deleted::StillHeld) && force == Some(true) {
                continue;
            }
            let case = format!("{deleted:?} with ForceUnsubscribeAll={force:?}");
            let emulator = Emulator::new();
            let region = "us-east-1";
            let kept = address_for(region, "kept", TARGET_TYPES[0]);
            let second = address_for(region, "second", TARGET_TYPES[1]);
            let arn = create_rule(
                &emulator,
                &case,
                region,
                "no-change-holder",
                &[
                    (TARGET_TYPES[0], kept.clone()),
                    (TARGET_TYPES[1], second.clone()),
                ],
            )
            .await;

            let address = match deleted {
                Deleted::NeverSubscribed => address_for(region, "never", TARGET_TYPES[2]),
                Deleted::Released => {
                    let (status, unsubscribed) = emulator
                        .post_in(
                            region,
                            "/unsubscribe",
                            &json!({ "Arn": arn, "TargetAddress": second }),
                        )
                        .await;
                    assert_eq!(
                        status, 200,
                        "case {case:?}: releasing an address must succeed, got {status} \
                         with {unsubscribed}"
                    );
                    second.clone()
                }
                Deleted::StillHeld => kept.clone(),
            };

            // The baseline is taken AFTER the seeding, so a step that legitimately moved
            // the instant (the `Unsubscribe` of the released row) is not what the
            // assertion reads.
            let (created_before, modified_before) =
                timestamps(&emulator, &case, region, &arn).await;

            let mut request = json!({ "TargetAddress": address });
            if let Some(value) = force {
                request["ForceUnsubscribeAll"] = json!(value);
            }
            let (status, answered) = emulator.post_in(region, "/deleteTarget", &request).await;
            let expected_status = if matches!(deleted, Deleted::StillHeld) {
                400
            } else {
                200
            };
            assert_eq!(
                status, expected_status,
                "case {case:?}: expected {expected_status} from /deleteTarget, got {status} \
                 with {answered}"
            );

            let (created_after, modified_after) = timestamps(&emulator, &case, region, &arn).await;
            assert_eq!(
                modified_after, modified_before,
                "case {case:?}: a delete that changed no rule's targets must leave \
                 LastModifiedTimestamp alone, got {modified_before} then {modified_after}"
            );
            assert_eq!(
                created_after, created_before,
                "case {case:?}: CreatedTimestamp never moves, got {created_before} then \
                 {created_after}"
            );
        }
    }
}
