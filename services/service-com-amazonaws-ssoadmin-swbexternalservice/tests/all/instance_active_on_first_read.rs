// SPDX-License-Identifier: CC0-1.0

//! What a client that creates an instance and IMMEDIATELY uses it sees, end to end over
//! the `awsJson1_1` wire.
//!
//! The rule under test: the instance `CreateInstance` mints is usable as of the response
//! to that create — the FIRST `DescribeInstance` after it reports `InstanceStatus`
//! `ACTIVE` with its `IdentityStoreId`/`IdentityStoreArn` and its primary Region settled,
//! and the instance's whole surface is served straight away rather than withheld. So the
//! emulator parks the instance in no creation window of its own: a create-then-use flow
//! needs no poll and no retry, and nothing the clock owes can move the status out from
//! under the first read. `instance_create.rs` owns the create's own rules (the
//! one-instance quota, the `@idempotencyToken`, what the record stores);
//! `instance_create_in_progress_reads.rs` and `instance_create_in_progress_writes.rs` own
//! what the service reports and withholds for a record that IS in the modelled
//! `CREATE_IN_PROGRESS` status.
//!
//! The rows differ along what the rule generalises over: which optional members the
//! request carries (`Name` at its published `length 0..255` upper bound, its full
//! charset, tags, a `ClientToken`), and the Region the call is signed for — the Region the
//! instance is enabled in, which `PrimaryRegion` then reports. Every call goes through
//! `MultiServiceRouter::dispatch`; the harness is the one `ssoadmin_permission_sets.rs`
//! owns. Nothing here sleeps, polls or moves a stored instant: the FIRST read is the
//! assertion.

use serde_json::{json, Value};
use service_com_amazonaws_ssoadmin_swbexternalservice::state;

use crate::ssoadmin_permission_sets::{
    call_in_region, empty_account, error_code, is_instance_arn, served_in_region, with_store,
    TEST_REGION,
};

/// One row: a `CreateInstance` request, and the Region the call is signed for.
struct Row {
    label: &'static str,
    /// The Region segment of the request's credential scope, in the form `RegionName`'s
    /// pattern `^([a-z]+-){2,3}\d$` admits.
    region: &'static str,
    /// The request body.
    body: fn() -> Value,
}

/// The rows the rule is asserted over.
const ROWS: &[Row] = &[
    Row {
        label: "no optional members",
        region: TEST_REGION,
        body: || json!({}),
    },
    Row {
        label: "a Name, in another Region",
        region: "eu-west-1",
        body: || json!({"Name": "FirstRead"}),
    },
    Row {
        label: "a Name at its 255-character upper bound and two tags",
        region: "ap-southeast-2",
        body: || {
            json!({
                "Name": "n".repeat(255),
                "Tags": [{"Key": "Owner", "Value": "platform"}, {"Key": "Tier", "Value": "test"}],
            })
        },
    },
    Row {
        label: "the full NameType charset and a ClientToken",
        region: "us-west-2",
        body: || {
            json!({
                "Name": "name+=,.@-_1",
                "ClientToken": "7c9a0f2b-1d3e-4a5b-8c6d-9e0f1a2b3c4d",
                "Tags": [{"Key": "Owner", "Value": "platform"}],
            })
        },
    },
    Row {
        label: "tags only, in a three-segment Region",
        region: "ap-northeast-1",
        body: || json!({"Tags": [{"Key": "sim2real", "Value": "first-read"}]}),
    },
];

/// Whether `id` has the `IdentityStoreId` form this service mints — `d-` and 10 hex digits
/// (`state::mint_identity_store_id`), one of the two forms the model's
/// `InstanceIdentityStoreArn` pattern admits for the id segment.
fn is_identity_store_id(id: &str) -> bool {
    id.strip_prefix("d-")
        .is_some_and(|rest| rest.len() == 10 && rest.chars().all(|c| c.is_ascii_hexdigit()))
}

/// THE RULE: the first read after a create reports an `ACTIVE` instance with its identity
/// store settled, and nothing is owed on the stored record.
#[tokio::test]
async fn the_first_read_after_a_create_reports_an_active_instance() {
    for row in ROWS {
        let case = row.label;
        // Each row gets its own account: an account holds ONE instance.
        let (router, engine) = empty_account();
        let created = served_in_region(case, &router, row.region, "CreateInstance", &(row.body)())
            .await;
        let instance_arn = created["InstanceArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: CreateInstance minted no InstanceArn: {created}"))
            .to_string();
        assert!(
            is_instance_arn(&instance_arn),
            "case {case:?}: expected a modelled InstanceArn, got {instance_arn:?}"
        );

        // The FIRST read, with no sleep, no poll and no stored instant moved.
        let described = served_in_region(
            case,
            &router,
            row.region,
            "DescribeInstance",
            &json!({"InstanceArn": instance_arn}),
        )
        .await;
        assert_eq!(
            described["Status"].as_str(),
            Some(state::STATUS_ACTIVE),
            "case {case:?}: the first read after the create must report an ACTIVE instance, \
             got {:?}",
            described["Status"]
        );
        assert!(
            described["IdentityStoreId"]
                .as_str()
                .is_some_and(is_identity_store_id),
            "case {case:?}: expected a settled IdentityStoreId, got {:?}",
            described["IdentityStoreId"]
        );
        let identity_store_id = described["IdentityStoreId"].as_str().unwrap_or_default();
        assert!(
            described["IdentityStoreArn"]
                .as_str()
                .is_some_and(|arn| arn.ends_with(&format!(":identitystore/{identity_store_id}"))),
            "case {case:?}: the IdentityStoreArn must name that identity store, got {:?}",
            described["IdentityStoreArn"]
        );
        assert_eq!(
            described["PrimaryRegion"].as_str(),
            Some(row.region),
            "case {case:?}: expected the Region the create was made in, got {:?}",
            described["PrimaryRegion"]
        );
        let regions = described["Regions"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no Regions in {described}"));
        assert_eq!(
            regions.len(),
            1,
            "case {case:?}: an instance is enabled in the one Region it was created in, got \
             {regions:?}"
        );
        assert_eq!(
            (
                regions[0]["RegionName"].as_str(),
                regions[0]["Status"].as_str(),
                regions[0]["IsPrimaryRegion"].as_bool(),
            ),
            (Some(row.region), Some(state::STATUS_ACTIVE), Some(true)),
            "case {case:?}: the instance's primary Region must be settled too, got {:?}",
            described["Regions"]
        );
        assert_eq!(
            described["StatusReason"],
            Value::Null,
            "case {case:?}: an ACTIVE instance reports no StatusReason, got {:?}",
            described["StatusReason"]
        );

        // Nothing the clock owes: no later instant can move this instance's status, so a
        // second read answers exactly what the first one did.
        let owed = with_store(&engine, |store| {
            let instance = store
                .instance(&instance_arn)
                .unwrap_or_else(|| panic!("case {case:?}: the instance was not stored"));
            (instance.active_due, instance.deleted_due)
        });
        assert_eq!(
            owed,
            (None, None),
            "case {case:?}: the created instance must have no transition owed, got {owed:?}"
        );
        let again = served_in_region(
            case,
            &router,
            row.region,
            "DescribeInstance",
            &json!({"InstanceArn": instance_arn}),
        )
        .await;
        assert_eq!(
            again, described,
            "case {case:?}: a repeated describe must answer identically, got {again} vs \
             {described}"
        );
    }
}

/// The same rule on the ENUMERATION a client discovers its instance through: the first
/// `ListInstances` after the create reports the instance `ACTIVE`, in the `State` view the
/// entry carries as well as in `Status`.
#[tokio::test]
async fn the_first_listing_after_a_create_reports_an_active_instance() {
    for row in ROWS {
        let case = row.label;
        let (router, _engine) = empty_account();
        let created = served_in_region(case, &router, row.region, "CreateInstance", &(row.body)())
            .await;
        let instance_arn = created["InstanceArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: CreateInstance minted no InstanceArn: {created}"))
            .to_string();

        let listed = served_in_region(case, &router, row.region, "ListInstances", &json!({})).await;
        let entry = listed["Instances"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no Instances in {listed}"))
            .iter()
            .find(|instance| instance["InstanceArn"].as_str() == Some(instance_arn.as_str()))
            .unwrap_or_else(|| panic!("case {case:?}: {instance_arn} is not listed in {listed}"))
            .clone();
        assert_eq!(
            entry["Status"].as_str(),
            Some(state::STATUS_ACTIVE),
            "case {case:?}: the listed instance must be ACTIVE on the first listing, got {entry}"
        );
        assert_eq!(
            entry["State"]["Name"].as_str(),
            Some(state::STATUS_ACTIVE),
            "case {case:?}: the entry's State view mirrors that status, got {entry}"
        );
    }
}

/// One call made against the instance immediately after it was created: what the window
/// this service no longer opens would have withheld.
struct Served {
    what: &'static str,
    operation: &'static str,
    /// The request body, built from the instance's ARN and the Region it is enabled in.
    body: fn(&str, &str) -> Value,
}

/// The calls the surface rule is asserted over: the instance's own write, a tagging write,
/// the tag report, the Region reports and the enumeration of what is held under the
/// instance.
const SERVED: &[Served] = &[
    Served {
        what: "the tag report",
        operation: "ListTagsForResource",
        body: |arn, _region| json!({"ResourceArn": arn}),
    },
    Served {
        what: "the Region enumeration",
        operation: "ListRegions",
        body: |arn, _region| json!({"InstanceArn": arn}),
    },
    Served {
        what: "the Region report",
        operation: "DescribeRegion",
        body: |arn, region| json!({"InstanceArn": arn, "RegionName": region}),
    },
    Served {
        what: "the application enumeration",
        operation: "ListApplications",
        body: |arn, _region| json!({"InstanceArn": arn}),
    },
    Served {
        what: "a tagging write",
        operation: "TagResource",
        body: |arn, _region| {
            json!({"ResourceArn": arn, "Tags": [{"Key": "Stage", "Value": "live"}]})
        },
    },
    Served {
        what: "the instance's own write",
        operation: "UpdateInstance",
        body: |arn, _region| json!({"InstanceArn": arn, "Name": "RenamedRightAfterCreate"}),
    },
];

/// The other half of the rule: because the instance is not parked in the creation window,
/// the rest of its surface is SERVED as of the create rather than withheld — no call that
/// follows a create earns the window's `ConflictException` or `AccessDeniedException`.
#[tokio::test]
async fn the_whole_instance_surface_is_served_as_of_the_create() {
    for row in ROWS {
        let (router, _engine) = empty_account();
        let created = served_in_region(
            row.label,
            &router,
            row.region,
            "CreateInstance",
            &(row.body)(),
        )
        .await;
        let instance_arn = created["InstanceArn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: CreateInstance minted no InstanceArn: {created}",
                    row.label
                )
            })
            .to_string();

        for served in SERVED {
            let case = format!("{} / {}", row.label, served.what);
            let (status, answer) = call_in_region(
                &router,
                row.region,
                served.operation,
                &(served.body)(&instance_arn, row.region),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: {} must be served as of the create, got {status} {answer}",
                served.operation
            );
            assert!(
                error_code(&answer).is_empty(),
                "case {case:?}: {} answered the error {answer}",
                served.operation
            );
        }
    }
}
