// SPDX-License-Identifier: CC0-1.0

//! `CreateInstance` end to end over the `awsJson1_1` wire.
//!
//! The rules under test, both from the operation's own documentation ("You can create
//! only one instance per account and across all Amazon Web Services Regions", and the
//! request "is rejected if … An instance already exists in the same account"):
//!
//! 1. an account holds AT MOST ONE instance, so a create made while it already holds one
//!    is refused with the modelled `ServiceQuotaExceededException` — at the HTTP 400 this
//!    awsJson1_1 service answers every refusal of a request with
//!    (`crate::scaffolded::modeled_error_status`) — and the instance it holds is left
//!    untouched, whatever the request carries;
//! 2. a create on an account that holds none stores the instance and every later read
//!    answers from that record: it is `ACTIVE` as of the create's own response, with
//!    nothing owed on it, it is an ACCOUNT instance (so it serves no permission sets), and
//!    it echoes the `Name` and `Tags` the request set;
//! 3. `ClientToken` is `@idempotencyToken`: the same token with the same parameters
//!    answers with the instance that token created, and with different parameters is the
//!    modelled `ConflictException`.
//!
//! The rows differ along what the rules generalise over: which optional members the
//! request carries, `Name` at its published upper bound (`length 0..255`), tag order, and
//! whether a token was seen before. Every call goes through
//! `MultiServiceRouter::dispatch`; the harness is the one `ssoadmin_permission_sets.rs`
//! owns.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_ssoadmin_swbexternalservice::state;
use smithy_server_runtime::MultiServiceRouter;

use crate::ssoadmin_permission_sets::{
    call, error_code, is_instance_arn, router, router_over, with_store, UNKNOWN_INSTANCE_ARN,
};

/// A router over an account that holds NO instance — the account state `CreateInstance`
/// is documented for.
///
/// That is the state a completed `DeleteInstance` leaves behind: the account's ambient
/// instance has been enabled once and is now gone, so no later request enables another
/// one. The delete path itself is driven over the wire in `instance_delete.rs`; this
/// helper sets the same two fields directly so a create can be tested without waiting out
/// a deletion, and everything it then asserts goes over the wire.
pub(crate) fn empty_account_router() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    with_store(&engine, |store| {
        store.instances.clear();
        store.ambient_instance_enabled = true;
    });
    (router_over(Arc::clone(&engine)), engine)
}

/// Put every instance the account holds into the modelled `CREATE_IN_PROGRESS` window
/// with its activation owed at `due_at`, so the status the clock owes can be observed on
/// both sides of that instant without the test sleeping.
///
/// `CreateInstance` mints no such window — the instance it creates is `ACTIVE` as of its
/// response (`instance_active_on_first_read.rs`) — so a suite whose subject IS that window
/// seeds it here, through the state's own constructor for a creation in flight
/// (`state::Instance::creating`), and everything it then asserts goes over the wire. With
/// `due_at` in the past the activation is already owed, so the next call applies it: the
/// transition itself is still the service's own `materialize_due`, exactly as in
/// production.
///
/// An instance a `DeleteInstance` has started removing is left alone: it is on its way out,
/// and no creation is owed on it.
pub(crate) fn hold_activation(engine: &Arc<engine::InMemoryEngine>, due_at: SystemTime) {
    with_store(engine, |store| {
        for instance in store.instances.values_mut() {
            if instance.deleted_due.is_some() {
                continue;
            }
            instance.status = state::STATUS_CREATE_IN_PROGRESS.to_string();
            instance.active_due = Some(due_at);
            // The instance-level status is `CREATE_IN_PROGRESS`; each Region whose own
            // enablement is part of that creation carries the `RegionStatus` value for an
            // extension workflow in flight. A Region a `RemoveRegion` is removing keeps its
            // own status: nothing about the instance's creation says anything about it.
            for region in &mut instance.regions {
                if region.removed_due.is_none() {
                    region.start_addition();
                }
            }
        }
    });
}

/// `DescribeInstance` for `instance_arn`, as a 200 body.
async fn describe(router: &MultiServiceRouter, instance_arn: &str) -> Value {
    let (status, body) =
        call(router, "DescribeInstance", &json!({"InstanceArn": instance_arn})).await;
    assert_eq!(
        status, 200,
        "DescribeInstance expected 200 for {instance_arn}, got {status} {body}"
    );
    body
}

/// The `InstanceArn`s `ListInstances` reports.
async fn listed_arns(router: &MultiServiceRouter) -> Vec<String> {
    let (status, body) = call(router, "ListInstances", &json!({})).await;
    assert_eq!(status, 200, "ListInstances expected 200, got {status} {body}");
    body["Instances"]
        .as_array()
        .unwrap_or_else(|| panic!("no Instances in {body}"))
        .iter()
        .map(|instance| {
            instance["InstanceArn"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// RULE 1 — with an instance already held, every shape of `CreateInstance` request is
/// refused 400 `ServiceQuotaExceededException`, and the held instance does not move.
#[tokio::test]
async fn a_second_instance_is_refused_and_the_held_one_is_untouched() {
    let router = router();
    let (status, before) = call(&router, "ListInstances", &json!({})).await;
    assert_eq!(status, 200, "ListInstances expected 200, got {status} {before}");
    let held = listed_arns(&router).await;
    assert_eq!(held.len(), 1, "expected the account's one instance, got {held:?}");

    // The rows differ along which optional members the request carries, `Name` at its
    // modelled upper bound (`length 0..255`), and a `ClientToken` no earlier call used.
    let rows: Vec<(&str, Value)> = vec![
        ("no members at all", json!({})),
        ("a Name", json!({"Name": "dup-attempt"})),
        (
            "a Name at its 255-character upper bound",
            json!({"Name": "n".repeat(255)}),
        ),
        (
            "Tags only",
            json!({"Tags": [{"Key": "Owner", "Value": "platform"}]}),
        ),
        (
            "an unseen ClientToken",
            json!({"ClientToken": "0f2b1c9a-token", "Name": "dup-attempt"}),
        ),
        (
            "every member",
            json!({
                "Name": "dup-attempt",
                "ClientToken": "another-token",
                "Tags": [{"Key": "Owner", "Value": "platform"}, {"Key": "Tier", "Value": "test"}],
            }),
        ),
    ];
    for (label, body) in rows {
        let (status, answer) = call(&router, "CreateInstance", &body).await;
        assert_eq!(
            status, 400,
            "case {label:?}: expected the modelled quota refusal, got {status} {answer}"
        );
        assert!(
            answer["Message"]
                .as_str()
                .is_some_and(|message| message.contains(engine::EMULATOR_ACCOUNT_ID)),
            "case {label:?}: the quota refusal names the account it was crossed in, got \
             {answer}"
        );
        assert_eq!(
            error_code(&answer),
            "ServiceQuotaExceededException",
            "case {label:?}: expected ServiceQuotaExceededException, got {answer}"
        );
    }

    let (status, after) = call(&router, "ListInstances", &json!({})).await;
    assert_eq!(status, 200, "ListInstances expected 200, got {status} {after}");
    assert_eq!(
        before, after,
        "a refused create must leave the held instance exactly as it was, got {before} \
         then {after}"
    );
    let described = describe(&router, &held[0]).await;
    assert_eq!(
        described["Status"].as_str(),
        Some("ACTIVE"),
        "the held instance stays ACTIVE, got {:?}",
        described["Status"]
    );
}

/// RULE 2 — on an account that holds none, the create stores the instance and every
/// later read answers from that record.
#[tokio::test]
async fn the_created_instance_is_stored_and_read_back() {
    // (label, Name, Tags)
    let rows: Vec<(&str, Option<String>, Option<Value>)> = vec![
        ("no optional members", None, None),
        ("a Name", Some("MyInstance".to_string()), None),
        (
            "a Name at its 255-character upper bound and two tags",
            Some("n".repeat(255)),
            Some(json!([{"Key": "Owner", "Value": "platform"}, {"Key": "Tier", "Value": "test"}])),
        ),
        (
            "the full NameType charset",
            Some("name+=,.@-_1".to_string()),
            Some(json!([{"Key": "Owner", "Value": "platform"}])),
        ),
    ];

    for (label, name, tags) in rows {
        let (router, engine) = empty_account_router();
        assert!(
            listed_arns(&router).await.is_empty(),
            "case {label:?}: the account must start with no instance"
        );

        let mut request = json!({});
        if let Some(name) = &name {
            request["Name"] = json!(name);
        }
        if let Some(tags) = &tags {
            request["Tags"] = tags.clone();
        }
        let (status, created) = call(&router, "CreateInstance", &request).await;
        let closed_at = SystemTime::now();
        assert_eq!(
            status, 200,
            "case {label:?}: CreateInstance expected 200, got {status} {created}"
        );
        let instance_arn = created["InstanceArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {label:?}: no InstanceArn in {created}"))
            .to_string();
        assert!(
            is_instance_arn(&instance_arn),
            "case {label:?}: expected a modelled InstanceArn, got {instance_arn:?}"
        );

        // It is the account's one instance, and it is the one the readers answer from.
        assert_eq!(
            listed_arns(&router).await,
            vec![instance_arn.clone()],
            "case {label:?}: ListInstances must report exactly the created instance"
        );

        // The create owes the instance NOTHING: it is usable as of the response this call
        // answered with, so no stored instant can move its status out from under the first
        // read. `instance_active_on_first_read.rs` is the suite that owns that rule.
        let owed = with_store(&engine, |store| {
            store
                .instance(&instance_arn)
                .unwrap_or_else(|| panic!("case {label:?}: the instance was not stored"))
                .active_due
        });
        assert_eq!(
            owed, None,
            "case {label:?}: the created instance must have no activation owed, got {owed:?}"
        );

        // And the FIRST read reports the terminal status, in the instance and in the
        // Region it was enabled in.
        let pending = describe(&router, &instance_arn).await;
        assert_eq!(
            pending["Status"].as_str(),
            Some("ACTIVE"),
            "case {label:?}: a just-created instance is ACTIVE, got {:?}",
            pending["Status"]
        );
        assert_eq!(
            pending["Regions"][0]["Status"].as_str(),
            Some("ACTIVE"),
            "case {label:?}: its Region is enabled with it, got {:?}",
            pending["Regions"]
        );
        // What the request set is echoed from the STORED record, and an absent `Name`
        // stays absent rather than being invented.
        assert_eq!(
            pending["Name"].as_str(),
            name.as_deref(),
            "case {label:?}: expected Name {name:?}, got {:?}",
            pending["Name"]
        );
        assert_eq!(
            pending["PermissionSetsEnabled"],
            Value::Bool(false),
            "case {label:?}: CreateInstance creates an ACCOUNT instance, which serves no \
             permission sets, got {:?}",
            pending["PermissionSetsEnabled"]
        );
        assert_eq!(
            pending["OwnerAccountId"].as_str(),
            Some(engine::EMULATOR_ACCOUNT_ID),
            "case {label:?}: expected the emulator's account id, got {:?}",
            pending["OwnerAccountId"]
        );
        assert!(
            pending["IdentityStoreId"]
                .as_str()
                .is_some_and(|id| id.starts_with("d-")),
            "case {label:?}: expected a minted IdentityStoreId, got {:?}",
            pending["IdentityStoreId"]
        );
        assert!(
            pending["CreatedDate"].is_number(),
            "case {label:?}: expected a server-set CreatedDate, got {:?}",
            pending["CreatedDate"]
        );
        // `Tags` are stored with the instance; `ListTagsForResource` is still a scaffold,
        // so the store is where this round trip can be read.
        let stored_tags: Vec<(String, String)> = with_store(&engine, |store| {
            store
                .instance(&instance_arn)
                .map(|instance| {
                    instance
                        .tags
                        .iter()
                        .map(|tag| (tag.key.clone(), tag.value.clone()))
                        .collect()
                })
                .unwrap_or_default()
        });
        let expected_tags: Vec<(String, String)> = tags
            .as_ref()
            .and_then(Value::as_array)
            .map(|tags| {
                tags.iter()
                    .map(|tag| {
                        (
                            tag["Key"].as_str().unwrap_or_default().to_string(),
                            tag["Value"].as_str().unwrap_or_default().to_string(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            stored_tags, expected_tags,
            "case {label:?}: expected the request's tags to be stored, got {stored_tags:?}"
        );

        // And it STAYS ACTIVE, with no further transition owed: a record whose activation
        // is already due is ACTIVE on every read that follows.
        hold_activation(&engine, closed_at - Duration::from_secs(1));
        for read in 0..2 {
            let active = describe(&router, &instance_arn).await;
            assert_eq!(
                active["Status"].as_str(),
                Some("ACTIVE"),
                "case {label:?}, read {read}: the activation was due, got {:?}",
                active["Status"]
            );
            assert_eq!(
                active["Regions"][0]["Status"].as_str(),
                Some("ACTIVE"),
                "case {label:?}, read {read}: its Region is ACTIVE too, got {:?}",
                active["Regions"]
            );
            assert_eq!(
                active["StatusReason"],
                Value::Null,
                "case {label:?}: an ACTIVE instance reports no StatusReason, got {:?}",
                active["StatusReason"]
            );
        }

        // And the account now holds one, so the next create is refused.
        let (status, second) = call(&router, "CreateInstance", &request).await;
        assert_eq!(
            status, 400,
            "case {label:?}: a second create expected 400, got {status} {second}"
        );
        assert_eq!(
            listed_arns(&router).await,
            vec![instance_arn],
            "case {label:?}: the refused create must not have added an instance"
        );
    }
}

/// RULE 3 — the `@idempotencyToken` `ClientToken`: the same token with the same
/// parameters answers with the instance it created, with different parameters conflicts,
/// and a token the account never saw is just another duplicate create.
#[tokio::test]
async fn the_client_token_makes_a_retry_idempotent() {
    let (router, _engine) = empty_account_router();
    let request = json!({
        "ClientToken": "a1b2c3d4-e5f6-4071-8899-aabbccddeeff",
        "Name": "Idempotent",
        "Tags": [{"Key": "Owner", "Value": "platform"}, {"Key": "Tier", "Value": "test"}],
    });

    let (status, created) = call(&router, "CreateInstance", &request).await;
    assert_eq!(status, 200, "CreateInstance expected 200, got {status} {created}");
    let instance_arn = created["InstanceArn"]
        .as_str()
        .unwrap_or_else(|| panic!("no InstanceArn in {created}"))
        .to_string();

    // The rows differ along what a retry can look like: the request verbatim, the same
    // request with its tags in another order (a tag set is unordered), the same token
    // with a different `Name`, the same token with different tags, and a token the
    // account never saw.
    let reordered_tags = json!({
        "ClientToken": "a1b2c3d4-e5f6-4071-8899-aabbccddeeff",
        "Name": "Idempotent",
        "Tags": [{"Key": "Tier", "Value": "test"}, {"Key": "Owner", "Value": "platform"}],
    });
    let other_name = json!({
        "ClientToken": "a1b2c3d4-e5f6-4071-8899-aabbccddeeff",
        "Name": "Different",
        "Tags": [{"Key": "Owner", "Value": "platform"}, {"Key": "Tier", "Value": "test"}],
    });
    let other_tags = json!({
        "ClientToken": "a1b2c3d4-e5f6-4071-8899-aabbccddeeff",
        "Name": "Idempotent",
        "Tags": [{"Key": "Owner", "Value": "platform"}],
    });
    let other_token = json!({
        "ClientToken": "ffffffff-eeee-4ddd-8ccc-bbbbaaaa9999",
        "Name": "Idempotent",
    });

    // (label, request, expected error code — empty for the idempotent 200)
    let rows: Vec<(&str, Value, &str)> = vec![
        ("the request verbatim", request.clone(), ""),
        ("the same tags in another order", reordered_tags, ""),
        ("the same token, another Name", other_name, "ConflictException"),
        ("the same token, fewer tags", other_tags, "ConflictException"),
        (
            "a token the account never saw",
            other_token,
            "ServiceQuotaExceededException",
        ),
    ];
    for (label, body, expected) in rows {
        let (status, answer) = call(&router, "CreateInstance", &body).await;
        // Every refusal of a request on this awsJson1_1 surface is HTTP 400; what tells
        // them apart is the error code.
        let expected_status = if expected.is_empty() { 200 } else { 400 };
        assert_eq!(
            status, expected_status,
            "case {label:?}: expected HTTP {expected_status}, got {status} {answer}"
        );
        if expected.is_empty() {
            assert_eq!(
                answer["InstanceArn"].as_str(),
                Some(instance_arn.as_str()),
                "case {label:?}: a retry must answer with the instance the token created, \
                 got {answer}"
            );
        } else {
            assert_eq!(
                error_code(&answer),
                expected,
                "case {label:?}: expected {expected}, got {answer}"
            );
        }
        assert_eq!(
            listed_arns(&router).await,
            vec![instance_arn.clone()],
            "case {label:?}: the account must still hold exactly the one instance"
        );
    }
}

/// RULE 2, at the other end: WHICH instance the account holds is decided by the FIRST
/// request that needs one, and the account never holds two.
///
/// A `CreateInstance` that comes first enables the instance the caller asked for — the
/// account's enablement is the caller's — while any other first request finds the
/// account's ambient instance, after which the create is refused on the one-instance
/// quota. The rows differ along which operation touches the account first, over the
/// read-, write- and refusal-shaped ones.
#[tokio::test]
async fn the_first_request_decides_which_instance_the_account_holds() {
    // A create that comes first IS the account's enablement.
    let own = router();
    let (status, created) = call(&own, "CreateInstance", &json!({"Name": "Mine"})).await;
    assert_eq!(
        status, 200,
        "a create on an untouched account expected 200, got {status} {created}"
    );
    let created_arn = created["InstanceArn"]
        .as_str()
        .unwrap_or_else(|| panic!("no InstanceArn in {created}"))
        .to_string();
    assert_eq!(
        listed_arns(&own).await,
        vec![created_arn.clone()],
        "the account holds exactly the instance the create minted — no ambient instance \
         beside it"
    );
    let described = describe(&own, &created_arn).await;
    assert_eq!(
        described["Name"].as_str(),
        Some("Mine"),
        "the account's instance is the created one, got {described}"
    );

    // Any other first request finds the account's ambient instance, and then the create
    // is refused: the account holds one, so there is no second to create.
    let rows: Vec<(&str, &str, Value)> = vec![
        ("ListInstances", "ListInstances", json!({})),
        (
            "DescribeInstance of an ARN the account does not hold",
            "DescribeInstance",
            json!({"InstanceArn": UNKNOWN_INSTANCE_ARN}),
        ),
        (
            "ListPermissionSets of an ARN the account does not hold",
            "ListPermissionSets",
            json!({"InstanceArn": UNKNOWN_INSTANCE_ARN}),
        ),
    ];
    for (label, operation, body) in rows {
        let ambient = router();
        let (status, first) = call(&ambient, operation, &body).await;
        assert!(
            (200..600).contains(&status),
            "case {label:?}: {operation} answered {status} {first}"
        );
        let held = listed_arns(&ambient).await;
        assert_eq!(
            held.len(),
            1,
            "case {label:?}: the account's ambient instance must be the one it holds, got \
             {held:?}"
        );
        let (status, refused) = call(&ambient, "CreateInstance", &json!({})).await;
        assert_eq!(
            status, 400,
            "case {label:?}: with an instance held the create is refused, got {status} \
             {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ServiceQuotaExceededException",
            "case {label:?}: expected the quota refusal, got {refused}"
        );
        assert_eq!(
            listed_arns(&ambient).await,
            held,
            "case {label:?}: the refused create must not have added an instance"
        );
    }
}
