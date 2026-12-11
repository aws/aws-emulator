// SPDX-License-Identifier: CC0-1.0

//! `DeleteGroup`, driven end to end over HTTP.
//!
//! Every case goes through the same front door a client uses (`POST /` with
//! `X-Amz-Target: AWSIdentityStore.DeleteGroup`), dispatched by the production router,
//! and every post-condition is read back through an implemented operation —
//! `DescribeGroup`, `ListGroupMemberships`, `CreateGroup`, `DeleteGroupMembership` —
//! so a delete that answered 200 without touching state cannot pass.
//!
//! The rules under test:
//!
//! * a delete removes exactly the group the request names from exactly the identity
//!   store it names, together with the memberships that pointed at that group, and
//!   releases the `DisplayName` uniqueness claim the group held;
//! * the operation is `@idempotent`
//!   (`smithy_query(query="operation",operation="DeleteGroup")`), so a call that finds
//!   no such group left — one already deleted, one never created, one in a store
//!   nothing created — still answers an empty 200 and removes nothing else;
//! * `Revision`, when sent, is the caller's expected current revision: the delete
//!   happens only on a match, and a mismatch is refused with `ConflictException`
//!   (HTTP 409) leaving the group exactly as it was;
//! * the rule is the SAME for every `@idempotent` delete this crate serves — a delete
//!   of a resource id its store does not hold is that empty 200 whichever resource
//!   kind it names, and the modelled `ResourceNotFoundException` is reserved for an
//!   identity store this account does not have;
//! * a delete RELEASES the per-store capacity the resource it removed occupied, so a
//!   store that was at its bound takes one more create afterwards.
//!
//! The suites are TABLES: rows differ along the axis each rule generalises over
//! (how many memberships the group holds, the form of the id — bare, ARN, prefixed,
//! upper-case —, how often the delete is repeated, and the revision sent, including
//! both ends of the modelled `Revision` length).

use serde_json::{json, Value};

use crate::harness::{call, emulator, ok, refused, string, MISSING_STORE, NOT_FOUND, STORE};
use crate::identity_store_lifecycle::{
    assert_resource_arn, create_group, create_user, user_name, walk_memberships, MAX_RESULTS_MIN,
};
/// The crate under test, aliased so a capacity bound can be named rather than restated.
use service_com_amazonaws_identitystore_awsidentitystore as identitystore;
use smithy_server_runtime::MultiServiceRouter;

/// A well-formed `ResourceId` nothing in any store was ever minted with: the modelled
/// pattern admits it (`smithy_query(query="shape",shape="ResourceId")`), so a refusal
/// or a success here comes from state rather than from the boundary validator.
const UNMINTED_ID: &str = "0123abcd-4567-89ab-cdef-0123456789ab";

/// The bounds of the modelled `Revision` length (`ResourceRevision`, len 1..64,
/// pattern `^[0-9]+$`, from `smithy_query(query="shape",shape="ResourceRevision")`).
const REVISION_MAX_LEN: usize = 64;

/// The revision `CreateGroup` mints for a fresh group: a create is revision 1 and no
/// implemented operation bumps it.
const CREATED_REVISION: &str = "1";

/// Create a group and return its `GroupId` and `GroupArn`, asserting the ARN is the
/// one the modelled `ResourceArn` pattern demands for that id.
async fn create_group_with_arn(
    router: &MultiServiceRouter,
    store: &str,
    display_name: &str,
    case: &str,
) -> (String, String) {
    let created = ok(
        router,
        "CreateGroup",
        json!({ "IdentityStoreId": store, "DisplayName": display_name }),
        case,
    )
    .await;
    let group_id = string(&created, "GroupId", case);
    let group_arn = string(&created, "GroupArn", case);
    assert_resource_arn(&group_arn, "group", &group_id, case);
    (group_id, group_arn)
}

/// Make `user` a member of `group` and return the `MembershipId`.
async fn add_member(
    router: &MultiServiceRouter,
    store: &str,
    group: &str,
    user: &str,
    case: &str,
) -> String {
    let created = ok(
        router,
        "CreateGroupMembership",
        json!({
            "IdentityStoreId": store,
            "GroupId": group,
            "MemberId": { "UserId": user },
        }),
        case,
    )
    .await;
    string(&created, "MembershipId", case)
}

/// Assert `DescribeGroup` reports `group` with `display_name` and `revision`.
async fn assert_described(
    router: &MultiServiceRouter,
    store: &str,
    group: &str,
    display_name: &str,
    revision: &str,
    case: &str,
) {
    let described = ok(
        router,
        "DescribeGroup",
        json!({ "IdentityStoreId": store, "GroupId": group }),
        case,
    )
    .await;
    assert_eq!(
        string(&described, "DisplayName", case),
        display_name,
        "case {case:?}: expected the stored DisplayName, got {described}"
    );
    assert_eq!(
        string(&described, "Revision", case),
        revision,
        "case {case:?}: expected revision {revision}, got {described}"
    );
}

/// Assert `group` is gone from `store`: neither describable nor listable.
async fn assert_gone(router: &MultiServiceRouter, store: &str, group: &str, case: &str) {
    refused(
        router,
        "DescribeGroup",
        json!({ "IdentityStoreId": store, "GroupId": group }),
        NOT_FOUND,
        "ResourceNotFoundException",
        case,
    )
    .await;
    refused(
        router,
        "ListGroupMemberships",
        json!({ "IdentityStoreId": store, "GroupId": group }),
        NOT_FOUND,
        "ResourceNotFoundException",
        case,
    )
    .await;
}

/// One `DeleteGroup` that must answer an empty 200.
async fn delete_group(router: &MultiServiceRouter, request: Value, case: &str) {
    let deleted = ok(router, "DeleteGroup", request, case).await;
    assert_eq!(
        deleted,
        json!({}),
        "case {case:?}: expected DeleteGroup to answer an empty body, got {deleted}"
    );
}

#[tokio::test]
async fn deleting_a_group_removes_it_with_its_memberships_and_frees_its_display_name() {
    // Rows differ along how many memberships the deleted group holds and the form of
    // the id the delete names it by.
    let rows: [(&str, usize, bool); 5] = [
        ("a group with no members, by id", 0, false),
        ("a group with one member, by id", 1, false),
        ("a group with three members, by id", 3, false),
        ("a group with two members, by ARN", 2, true),
        ("a group with five members, by ARN", 5, true),
    ];

    for (case, members, by_arn) in rows {
        let router = emulator();
        let display_name = format!("group-{}", case.replace(' ', "-"));
        let (group, group_arn) = create_group_with_arn(&router, STORE, &display_name, case).await;
        // A second group in the same store: not this delete's to touch.
        let bystander = create_group(&router, STORE, "bystanders", case).await;

        let mut victim_memberships: Vec<String> = Vec::new();
        let mut bystander_memberships: Vec<String> = Vec::new();
        for index in 0..members {
            let user = create_user(&router, STORE, &user_name(case, index), case).await;
            victim_memberships.push(add_member(&router, STORE, &group, &user, case).await);
            // The same user also belongs to the bystander group, so a cascade that
            // removed too much would show up as a missing bystander membership.
            bystander_memberships.push(add_member(&router, STORE, &bystander, &user, case).await);
        }
        let listed = walk_memberships(&router, STORE, &group, Some(MAX_RESULTS_MIN), case).await;
        assert_eq!(
            listed, victim_memberships,
            "case {case:?}: expected the created memberships before the delete, got {listed:?}"
        );

        let named_by = if by_arn { &group_arn } else { &group };
        delete_group(
            &router,
            json!({ "IdentityStoreId": STORE, "GroupId": named_by }),
            case,
        )
        .await;

        // The group itself is gone.
        assert_gone(&router, STORE, &group, case).await;
        // So is every membership that pointed at it: the record is no longer in the
        // store, so a `DescribeGroupMembership` naming its id finds nothing — while the
        // `@idempotent` delete of that same id removes nothing and succeeds.
        for membership in &victim_memberships {
            refused(
                &router,
                "DescribeGroupMembership",
                json!({ "IdentityStoreId": STORE, "MembershipId": membership }),
                NOT_FOUND,
                "ResourceNotFoundException",
                case,
            )
            .await;
            ok(
                &router,
                "DeleteGroupMembership",
                json!({ "IdentityStoreId": STORE, "MembershipId": membership }),
                case,
            )
            .await;
        }
        // And nothing else moved: the bystander group keeps every membership.
        let surviving =
            walk_memberships(&router, STORE, &bystander, Some(MAX_RESULTS_MIN), case).await;
        assert_eq!(
            surviving, bystander_memberships,
            "case {case:?}: expected the bystander group's memberships to survive, \
             got {surviving:?}"
        );

        // The `DisplayName` claim the group held is released, so the name is free: the
        // recreated group is a NEW group, with its own id and no memberships.
        let (recreated, _) = create_group_with_arn(&router, STORE, &display_name, case).await;
        assert_ne!(
            recreated, group,
            "case {case:?}: expected a fresh GroupId for the recreated group"
        );
        assert_described(
            &router,
            STORE,
            &recreated,
            &display_name,
            CREATED_REVISION,
            case,
        )
        .await;
        let fresh = walk_memberships(&router, STORE, &recreated, Some(MAX_RESULTS_MIN), case).await;
        assert!(
            fresh.is_empty(),
            "case {case:?}: expected the recreated group to hold no memberships, got {fresh:?}"
        );
    }
}

#[tokio::test]
async fn deleting_a_group_is_idempotent() {
    // Rows differ along how many times the delete is repeated and whether the repeats
    // name the group by id or by ARN.
    let rows: [(&str, usize, bool); 4] = [
        ("deleted twice by id", 2, false),
        ("deleted three times by id", 3, false),
        ("deleted twice, the repeat by ARN", 2, true),
        ("deleted four times, the repeats by ARN", 4, true),
    ];

    for (case, attempts, repeat_by_arn) in rows {
        let router = emulator();
        let (group, group_arn) = create_group_with_arn(&router, STORE, "engineering", case).await;
        let user = create_user(&router, STORE, &user_name(case, 0), case).await;
        add_member(&router, STORE, &group, &user, case).await;

        for attempt in 0..attempts {
            let named_by = if attempt > 0 && repeat_by_arn {
                &group_arn
            } else {
                &group
            };
            delete_group(
                &router,
                json!({ "IdentityStoreId": STORE, "GroupId": named_by }),
                case,
            )
            .await;
            assert_gone(&router, STORE, &group, case).await;
        }
    }
}

#[tokio::test]
async fn deleting_a_group_that_was_never_created_is_a_success_that_removes_nothing() {
    // Rows differ along the store named and the FORM of the unminted id: the modelled
    // `ResourceId` pattern admits the bare UUID, the resource ARN, an optional
    // ten-hex-digit prefix and either letter case, and none of them names a group this
    // emulator minted.
    let rows: [(&str, &str, String); 4] = [
        ("a store that holds another group", STORE, UNMINTED_ID.to_string()),
        (
            "the ARN of a group nothing created",
            STORE,
            format!("arn:aws:identitystore:::group/{UNMINTED_ID}"),
        ),
        (
            "an id carrying the optional store prefix",
            STORE,
            format!("0123456789-{UNMINTED_ID}"),
        ),
        (
            "an upper-case id",
            STORE,
            UNMINTED_ID.to_ascii_uppercase(),
        ),
    ];

    for (case, store, group_id) in rows {
        let router = emulator();
        // The one group that DOES exist: it must still be there afterwards.
        let kept = create_group(&router, STORE, "engineering", case).await;

        delete_group(
            &router,
            json!({ "IdentityStoreId": store, "GroupId": group_id }),
            case,
        )
        .await;

        assert_described(&router, STORE, &kept, "engineering", CREATED_REVISION, case).await;
    }
}

/// Idempotence covers the GROUP, not the identifier the call is addressed to: a delete
/// addressed to a store of ANOTHER account is refused with the modelled not-found — the
/// same refusal every other operation of this service answers one with — while a store of
/// this account that holds no such group is the empty success idempotence promises.
#[tokio::test]
async fn deleting_a_group_in_a_store_this_emulator_does_not_serve_is_refused() {
    // Rows differ along the form the other account's store id takes and whether the group
    // id it names was ever minted, so the refusal is the STORE's and not the group's.
    let router = emulator();
    let kept = create_group(&router, STORE, "engineering", "seed").await;
    let rows: [(&str, String, String); 3] = [
        (
            "another account's store and a group nothing created",
            MISSING_STORE.to_string(),
            UNMINTED_ID.to_string(),
        ),
        (
            "another account's store and a group that exists in ours",
            MISSING_STORE.to_string(),
            kept.clone(),
        ),
        (
            "another account's store in UUID form",
            "arn:aws:identitystore::210987654321:identitystore/\
             a1b2c3d4-5678-90ab-cdef-111122223333"
                .to_string(),
            kept.clone(),
        ),
    ];

    for (case, store, group_id) in rows {
        let body = refused(
            &router,
            "DeleteGroup",
            json!({ "IdentityStoreId": store, "GroupId": group_id }),
            NOT_FOUND,
            "ResourceNotFoundException",
            case,
        )
        .await;
        assert_eq!(
            body["ResourceType"].as_str().unwrap_or_default(),
            "IDENTITY_STORE",
            "case {case:?}: expected the identity store to be the missing resource, got {body}"
        );
        // The refused delete removed nothing and created no store.
        assert_described(&router, STORE, &kept, "engineering", CREATED_REVISION, case).await;
        refused(
            &router,
            "DescribeGroup",
            json!({ "IdentityStoreId": MISSING_STORE, "GroupId": kept.clone() }),
            NOT_FOUND,
            "ResourceNotFoundException",
            case,
        )
        .await;
    }

    // A store of THIS account that holds no such group is served, and `@idempotent`
    // makes that delete the empty success: the post-condition already holds. It writes no
    // group either — the store still lists none.
    for (case, store) in [
        ("a store nothing has written to", "d-0e0f000102".to_string()),
        (
            "that store by ARN",
            format!(
                "arn:aws:identitystore::{}:identitystore/d-0e0f000102",
                engine::emulator_account_id()
            ),
        ),
    ] {
        delete_group(
            &router,
            json!({ "IdentityStoreId": store.clone(), "GroupId": kept.clone() }),
            case,
        )
        .await;
        let listed = ok(
            &router,
            "ListGroups",
            json!({ "IdentityStoreId": store }),
            case,
        )
        .await;
        assert_eq!(
            listed["Groups"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: expected the delete to leave that store empty, got {listed}"
        );
        // And the group it named is still in the store that does hold it.
        assert_described(&router, STORE, &kept, "engineering", CREATED_REVISION, case).await;
    }
}

#[tokio::test]
async fn a_revision_is_an_expected_current_revision() {
    // Rows differ along the `Revision` sent: the group's current one (and the same
    // value written with a leading zero — the member is a decimal string, so it
    // denotes a number), values on either side of it, the longest the modelled length
    // admits, and one character past that bound (refused by the modelled constraint,
    // not by state).
    let rows: [(&str, String, u16, &str); 7] = [
        (
            "the group's current revision",
            CREATED_REVISION.to_string(),
            200,
            "",
        ),
        (
            "the current revision with a leading zero",
            format!("0{CREATED_REVISION}"),
            200,
            "",
        ),
        ("one revision ahead", "2".to_string(), 409, "ConflictException"),
        (
            "a revision before any create",
            "0".to_string(),
            409,
            "ConflictException",
        ),
        (
            "a far later revision",
            "99".to_string(),
            409,
            "ConflictException",
        ),
        (
            "the longest revision the model admits",
            "9".repeat(REVISION_MAX_LEN),
            409,
            "ConflictException",
        ),
        (
            "one character past the modelled length",
            "9".repeat(REVISION_MAX_LEN + 1),
            400,
            "ValidationException",
        ),
    ];

    for (case, revision, status, error) in rows {
        let router = emulator();
        let (group, _) = create_group_with_arn(&router, STORE, "engineering", case).await;
        let user = create_user(&router, STORE, &user_name(case, 0), case).await;
        let membership = add_member(&router, STORE, &group, &user, case).await;
        let request = json!({
            "IdentityStoreId": STORE,
            "GroupId": group.clone(),
            "Revision": revision,
        });

        if error.is_empty() {
            delete_group(&router, request, case).await;
            assert_gone(&router, STORE, &group, case).await;
        } else {
            refused(&router, "DeleteGroup", request, status, error, case).await;
            // The refusal changed nothing: the group and its membership are both still
            // there, at the revision they were at.
            assert_described(&router, STORE, &group, "engineering", CREATED_REVISION, case).await;
            let remaining =
                walk_memberships(&router, STORE, &group, Some(MAX_RESULTS_MIN), case).await;
            assert_eq!(
                remaining,
                vec![membership],
                "case {case:?}: expected the group's membership to survive a refused delete, \
                 got {remaining:?}"
            );
        }
    }
}

/// One resource kind this service deletes: the `@idempotent` delete, the create and the
/// read that go with it, and the members each names the resource by.
///
/// `DeleteGroup` is not special. Both deletes are `@idempotent`
/// (`smithy_query(query="operation",operation="DeleteGroup,DeleteUser")`), so the rows
/// of a table built from this share ONE rule: a delete of a resource id the store does
/// not hold removes nothing and answers the same empty 200, and a delete releases the
/// per-store capacity the removed resource occupied.
#[derive(Debug, Clone, Copy)]
struct Deletable {
    /// The `@idempotent` delete.
    delete: &'static str,
    /// The create that mints a resource of this kind.
    create: &'static str,
    /// The read that reports whether the store still holds one.
    read: &'static str,
    /// The input (and created-response) member carrying the resource id.
    id_member: &'static str,
    /// The create's unique-name member.
    name_member: &'static str,
    /// This kind's segment in the optional ARN form the modelled `ResourceId` admits
    /// (`arn:aws:identitystore:::(user|group|membership)/<id>`).
    arn_segment: &'static str,
    /// How many resources of this kind one identity store holds, which is what a delete
    /// of one releases capacity under.
    capacity: usize,
}

/// The two resource kinds whose deletes this table holds to one rule. The memberships'
/// own delete has the same rule and its own suite.
fn deletables() -> [Deletable; 2] {
    [
        Deletable {
            delete: "DeleteGroup",
            create: "CreateGroup",
            read: "DescribeGroup",
            id_member: "GroupId",
            name_member: "DisplayName",
            arn_segment: "group",
            capacity: identitystore::state::MAX_GROUPS_PER_STORE,
        },
        Deletable {
            delete: "DeleteUser",
            create: "CreateUser",
            read: "DescribeUser",
            id_member: "UserId",
            name_member: "UserName",
            arn_segment: "user",
            capacity: identitystore::state::MAX_USERS_PER_STORE,
        },
    ]
}

/// A request naming one resource of `kind` in `store`.
fn addressed(kind: Deletable, store: &str, id: &str) -> Value {
    let mut request = json!({ "IdentityStoreId": store });
    request[kind.id_member] = json!(id);
    request
}

/// Create one resource of `kind` under `name` and return its id.
async fn create_of_kind(
    router: &MultiServiceRouter,
    kind: Deletable,
    name: &str,
    case: &str,
) -> String {
    let mut request = json!({ "IdentityStoreId": STORE });
    request[kind.name_member] = json!(name);
    let created = ok(router, kind.create, request, case).await;
    string(&created, kind.id_member, case)
}

/// One delete that must answer an empty 200.
async fn delete_of_kind(router: &MultiServiceRouter, kind: Deletable, request: Value, case: &str) {
    let deleted = ok(router, kind.delete, request, case).await;
    assert_eq!(
        deleted,
        json!({}),
        "case {case:?}: expected {} to answer an empty body, got {deleted}",
        kind.delete
    );
}

/// Whether `store` still holds the resource of `kind` that `id` names, read back through
/// that kind's own reader.
async fn holds(
    router: &MultiServiceRouter,
    kind: Deletable,
    store: &str,
    id: &str,
    case: &str,
) -> bool {
    let (status, code, body) = call(router, kind.read, addressed(kind, store, id)).await;
    if status == 200 {
        return true;
    }
    assert_eq!(
        status, NOT_FOUND,
        "case {case:?}: expected {} to answer 200 or {NOT_FOUND}, got {status} {code} with {body}",
        kind.read
    );
    assert!(
        code.ends_with("ResourceNotFoundException"),
        "case {case:?}: expected {} to refuse with ResourceNotFoundException, \
         got {code:?} with {body}",
        kind.read
    );
    false
}

/// Every `@idempotent` delete of this crate answers a resource id its store does not
/// hold the same way: the empty 200, with the modelled not-found reserved for an
/// identity store this account does not have. `DeleteGroup` and `DeleteUser` are rows of
/// one table here, so neither can drift from the rule the other follows.
#[tokio::test]
async fn every_idempotent_delete_answers_an_absent_resource_with_the_empty_success() {
    /// A well-formed `IdentityStoreId` of THIS account that nothing has written to, so it
    /// holds no resource of either kind.
    const UNWRITTEN_STORE: &str = "d-0e0f000102";

    let kinds = deletables();
    for (index, kind) in kinds.iter().copied().enumerate() {
        // Both resource kinds exist in the live store, so a delete that reached past the
        // kind it owns would show up as the other kind going missing.
        let other = kinds[1 - index];
        let router = emulator();
        let own = create_of_kind(&router, kind, &own_name(kind, "absent-rule"), kind.delete).await;
        let foreign =
            create_of_kind(&router, other, &own_name(other, "absent-rule"), kind.delete).await;

        // The one call that does remove something: after it, every row below names an id
        // this store does not hold.
        delete_of_kind(
            &router,
            kind,
            addressed(kind, STORE, &own),
            &format!("{}: the resource it holds", kind.delete),
        )
        .await;

        // Rows differ along WHY the id names no resource of this kind: never minted, the
        // same in its ARN form, minted and already deleted, and minted for the OTHER
        // resource kind.
        let absent: [(&str, String); 4] = [
            ("an id nothing minted", UNMINTED_ID.to_string()),
            (
                "the ARN of an id nothing minted",
                format!("arn:aws:identitystore:::{}/{UNMINTED_ID}", kind.arn_segment),
            ),
            ("the id this delete just removed", own.clone()),
            (
                "an id minted for the other resource kind",
                foreign.clone(),
            ),
        ];
        for (row, id) in absent {
            // And along the store addressed: one this account has and holds records in,
            // and one this account has that nothing ever wrote to.
            for (store_row, store) in [
                ("the store that holds the other kind", STORE),
                ("a store of this account nothing wrote to", UNWRITTEN_STORE),
            ] {
                let case = format!("{}: {row}, addressed to {store_row}", kind.delete);
                delete_of_kind(&router, kind, addressed(kind, store, &id), &case).await;
                // Nothing moved: the id stays absent as this kind, the other kind's
                // resource is untouched, and the store nothing wrote to was not vivified
                // with one.
                assert!(
                    !holds(&router, kind, STORE, &id, &case).await,
                    "case {case:?}: expected {id} to stay absent as a {} resource",
                    kind.arn_segment
                );
                assert!(
                    holds(&router, other, STORE, &foreign, &case).await,
                    "case {case:?}: expected the other kind's resource {foreign} to survive"
                );
                assert!(
                    !holds(&router, other, UNWRITTEN_STORE, &foreign, &case).await,
                    "case {case:?}: expected the untouched store to hold no resource"
                );
            }

            // The SAME id, addressed to a store this account does not have, is the one
            // thing a delete reports as not found — and the missing resource it names is
            // the identity store, not the user or the group.
            let case = format!("{}: {row}, addressed to another account's store", kind.delete);
            let body = refused(
                &router,
                kind.delete,
                addressed(kind, MISSING_STORE, &id),
                NOT_FOUND,
                "ResourceNotFoundException",
                &case,
            )
            .await;
            assert_eq!(
                body["ResourceType"].as_str().unwrap_or_default(),
                "IDENTITY_STORE",
                "case {case:?}: expected the identity store to be the missing resource, got {body}"
            );
        }
    }
}

/// A delete RELEASES the per-store capacity the resource it removed occupied: a store at
/// its bound for a resource kind takes exactly one more create of that kind per delete.
#[tokio::test]
async fn a_delete_releases_the_per_store_capacity_the_resource_held() {
    // Rows are the resource kinds a store bounds, each tracking the crate's own constant
    // rather than restating a number.
    for kind in deletables() {
        let case = format!("{}: capacity released", kind.delete);
        let router = emulator();
        let mut first = String::new();
        for index in 0..kind.capacity {
            let id = create_of_kind(&router, kind, &own_name(kind, &format!("cap-{index}")), &case)
                .await;
            if index == 0 {
                first = id;
            }
        }
        // The store is full: one more create is refused with the modelled quota error.
        let mut one_too_many = json!({ "IdentityStoreId": STORE });
        one_too_many[kind.name_member] = json!(own_name(kind, "one-too-many"));
        refused(
            &router,
            kind.create,
            one_too_many.clone(),
            402,
            "ServiceQuotaExceededException",
            &case,
        )
        .await;

        // The delete gives one slot back.
        delete_of_kind(&router, kind, addressed(kind, STORE, &first), &case).await;
        let fresh = ok(&router, kind.create, one_too_many.clone(), &case).await;
        let fresh = string(&fresh, kind.id_member, &case);
        assert_ne!(
            fresh, first,
            "case {case:?}: expected the create after the delete to mint a new id"
        );
        assert!(
            holds(&router, kind, STORE, &fresh, &case).await,
            "case {case:?}: expected the store to hold the resource created in the freed slot"
        );
        assert!(
            !holds(&router, kind, STORE, &first, &case).await,
            "case {case:?}: expected the deleted resource {first} to be gone"
        );

        // And exactly one slot: the store is at its bound again.
        let mut past_the_bound = json!({ "IdentityStoreId": STORE });
        past_the_bound[kind.name_member] = json!(own_name(kind, "past-the-bound"));
        refused(
            &router,
            kind.create,
            past_the_bound,
            402,
            "ServiceQuotaExceededException",
            &case,
        )
        .await;
    }
}

/// A unique name for a resource of `kind`: the modelled `UserName` pattern
/// (`^[\p{L}\p{M}\p{S}\p{N}\p{P}]+$`) admits no whitespace, so a row's spaces become
/// hyphens, and the kind is part of the name so two kinds in one store never collide.
fn own_name(kind: Deletable, row: &str) -> String {
    format!("{}-{}", kind.arn_segment, row.replace(' ', "-"))
}
