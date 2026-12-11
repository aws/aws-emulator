// SPDX-License-Identifier: CC0-1.0

//! RULE: an `@idempotencyToken` a create of this service carries is remembered for
//! the REGION the create request was made in — the Region whose segment the ARN the
//! create mints carries, and, for a scope, the Region whose per-account/Region quota
//! slot the create claims. So the token answers with the resource it minted only for
//! a request made in that same Region (and a token reused there with different
//! parameters is the modelled conflict), while the same token carried by a request
//! made in ANOTHER Region names nothing there: that request is a create, and it mints
//! the resource the Region it addressed was asked for.
//!
//! The suite drives the rule over a TABLE of Region pairings that differ along what
//! the rule generalises over (which Region minted first, how many other Regions reuse
//! the token, whether the reusing request asks for the same parameters, and whether
//! the body carries tags), and over each of the three creates that carry a
//! `clientToken` (`CreateScope`, `CreateMonitor`, `CreatePerformanceMonitor`). Every
//! scope a reusing Region mints is read back through `GetScope` and shown to hold that
//! Region's quota slot.
//!
//! Every call goes over the service's own `restJson1` wire protocol through the one
//! harness this crate shares.

use serde_json::{json, Value};

use crate::harness::{
    client_token, extra_region, targets, Answer, Emulator, ACCOUNT_ID, REGION, SIGNING_NAME,
};

/// The ARN a resource of `resource_type` named `id` carries when its create was made
/// in `region` (`state::resource_arn`).
fn arn(region: &str, resource_type: &str, id: &str) -> String {
    format!("arn:aws:{SIGNING_NAME}:{region}:{ACCOUNT_ID}:{resource_type}/{id}")
}

/// Assert `answer` is the quota refusal `CreateScope` answers with once a Region's
/// slot is taken — what proves a create really claimed that Region's slot rather than
/// having been answered as a replay of another Region's. The wording itself is pinned
/// by `scope_quota.rs`.
fn assert_slot_taken(case: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 402,
        "case {case:?}: expected 402, got {} with body {}",
        answer.status, answer.body
    );
    assert!(
        answer.is_error("ServiceQuotaExceededException"),
        "case {case:?}: expected ServiceQuotaExceededException, got {:?} / body {}",
        answer.error_type,
        answer.body
    );
}

/// One row of the cross-Region scope table: the Region the token minted its scope in,
/// the Regions that then reuse the SAME token, and the bodies both carry.
struct ScopeRow {
    case: &'static str,
    minting_region: &'static str,
    reusing_regions: Vec<&'static str>,
    /// The body the minting create carries, without its `clientToken`.
    minted_body: Value,
    /// The body each reusing create carries, without its `clientToken`: the same ask
    /// as the minting one in most rows, a DIFFERENT one in the row that shows a token
    /// reused in another Region is not even a conflict there.
    reused_body: Value,
}

fn scope_rows() -> Vec<ScopeRow> {
    let one_target = json!({ "targets": targets(&[(ACCOUNT_ID, "us-east-1")]) });
    let other_target = json!({ "targets": targets(&[("111111111111", "us-east-1")]) });
    let tagged = json!({
        "targets": targets(&[(ACCOUNT_ID, "us-east-1")]),
        "tags": { "env": "prod" },
    });

    vec![
        ScopeRow {
            case: "the harness Region mints, one other Region reuses the token",
            minting_region: REGION,
            reusing_regions: vec![extra_region(0)],
            minted_body: one_target.clone(),
            reused_body: one_target.clone(),
        },
        ScopeRow {
            case: "another Region mints, three more reuse the token",
            minting_region: extra_region(1),
            reusing_regions: vec![extra_region(2), extra_region(3), extra_region(4)],
            minted_body: one_target.clone(),
            reused_body: one_target.clone(),
        },
        ScopeRow {
            case: "the reusing request asks for DIFFERENT targets",
            minting_region: REGION,
            reusing_regions: vec![extra_region(5)],
            minted_body: one_target.clone(),
            reused_body: other_target,
        },
        ScopeRow {
            case: "the body carries tags",
            minting_region: extra_region(6),
            reusing_regions: vec![REGION, extra_region(7)],
            minted_body: tagged.clone(),
            reused_body: tagged,
        },
    ]
}

/// The body `base` with `clientToken` set to `token`.
fn with_token(base: &Value, token: &str) -> Value {
    let mut body = base.clone();
    body["clientToken"] = json!(token);
    body
}

#[tokio::test]
async fn a_create_token_names_a_scope_only_in_the_region_that_minted_it() {
    for (index, row) in scope_rows().into_iter().enumerate() {
        let emulator = Emulator::new();
        let token = client_token(960 + index as u32);

        let minted = emulator
            .create_scope_in(row.minting_region, with_token(&row.minted_body, &token))
            .await;
        assert_eq!(
            minted.status, 200,
            "case {:?}: the minting create must be accepted, got {} with body {}",
            row.case, minted.status, minted.body
        );
        let minted_id = minted.text("scopeId");
        assert_eq!(
            minted.text("scopeArn"),
            arn(row.minting_region, "scope", &minted_id),
            "case {:?}: expected the ARN of the minting Region, got {:?}",
            row.case,
            minted.text("scopeArn")
        );

        // The token REPLAYED where it minted still answers with that very scope.
        let replay = emulator
            .create_scope_in(row.minting_region, with_token(&row.minted_body, &token))
            .await;
        assert_eq!(
            replay.status, 200,
            "case {:?}: the replay in the minting Region must be accepted, got {} with body {}",
            row.case, replay.status, replay.body
        );
        assert_eq!(
            replay.text("scopeId"),
            minted_id,
            "case {:?}: expected the scope the token minted, got {:?}",
            row.case,
            replay.text("scopeId")
        );

        let mut seen = vec![minted_id.clone()];
        for region in &row.reusing_regions {
            let created = emulator
                .create_scope_in(region, with_token(&row.reused_body, &token))
                .await;
            assert_eq!(
                created.status, 200,
                "case {:?} / {region}: the same token in another Region must mint that \
                 Region's scope, got {} with body {}",
                row.case, created.status, created.body
            );
            let scope_id = created.text("scopeId");
            assert!(
                !seen.contains(&scope_id),
                "case {:?} / {region}: expected a scope of its own, got {scope_id:?} which \
                 another Region already holds",
                row.case
            );
            assert_eq!(
                created.text("scopeArn"),
                arn(region, "scope", &scope_id),
                "case {:?} / {region}: expected the ARN of the Region the request was made \
                 in, got {:?}",
                row.case,
                created.text("scopeArn")
            );

            // It is really in the store, and it really claimed that Region's slot:
            // the Region's next create is the quota refusal.
            let read = emulator.get_scope(&scope_id).await;
            assert_eq!(
                read.status, 200,
                "case {:?} / {region}: the minted scope must read back, got {} with body {}",
                row.case, read.status, read.body
            );
            assert_eq!(
                read.text("scopeArn"),
                arn(region, "scope", &scope_id),
                "case {:?} / {region}: expected the stored ARN of that Region, got {:?}",
                row.case,
                read.text("scopeArn")
            );
            assert_slot_taken(
                &format!("{} / {region}: a tokenless create after the mint", row.case),
                &emulator
                    .create_scope_in(region, row.reused_body.clone())
                    .await,
            );
            seen.push(scope_id);
        }

        // The scope the token minted first is untouched by any of it.
        let first = emulator.get_scope(&minted_id).await;
        assert_eq!(
            first.text("scopeArn"),
            arn(row.minting_region, "scope", &minted_id),
            "case {:?}: the first scope must still be the minting Region's, got {:?}",
            row.case,
            first.text("scopeArn")
        );
    }
}

/// The same rule, from the other side: in the Region that minted the scope the token
/// reused for a DIFFERENT ask is the modelled conflict, while in another Region that
/// very request is a create. One request, two Regions, two answers — which is what
/// makes the Region the discriminator rather than the comparison.
#[tokio::test]
async fn a_token_reused_for_another_ask_conflicts_only_where_it_minted() {
    let emulator = Emulator::new();
    let token = client_token(970);
    let minted_body = json!({ "targets": targets(&[(ACCOUNT_ID, "us-east-1")]) });
    let other_body = json!({ "targets": targets(&[("222222222222", "us-east-1")]) });

    let minted = emulator
        .create_scope_in(REGION, with_token(&minted_body, &token))
        .await;
    assert_eq!(
        minted.status, 200,
        "the minting create must be accepted, got {} with body {}",
        minted.status, minted.body
    );

    let conflict = emulator
        .create_scope_in(REGION, with_token(&other_body, &token))
        .await;
    assert_eq!(
        conflict.status, 409,
        "case {:?}: expected 409, got {} with body {}",
        "the token reused for another ask in its own Region",
        conflict.status,
        conflict.body
    );
    assert!(
        conflict.is_error("ConflictException"),
        "case {:?}: expected ConflictException, got {:?} / body {}",
        "the token reused for another ask in its own Region",
        conflict.error_type,
        conflict.body
    );

    let elsewhere = extra_region(8);
    let created = emulator
        .create_scope_in(elsewhere, with_token(&other_body, &token))
        .await;
    assert_eq!(
        created.status, 200,
        "case {:?}: expected 200, got {} with body {}",
        "the same request in another Region",
        created.status,
        created.body
    );
    assert_ne!(
        created.text("scopeId"),
        minted.text("scopeId"),
        "case {:?}: expected a scope of its own, got the first Region's {:?}",
        "the same request in another Region",
        created.text("scopeId")
    );
}

/// A monitor's `clientToken` follows the same rule: it is remembered for the Region
/// the create was made in, the Region whose segment its ARN carries.
#[tokio::test]
async fn a_monitor_token_names_a_monitor_only_in_the_region_that_minted_it() {
    let emulator = Emulator::new();
    let scope_arn = emulator.scope_for_monitors().await;
    let token = client_token(980);
    let elsewhere = extra_region(9);
    let body = |name: &str| {
        json!({
            "monitorName": name,
            "scopeArn": scope_arn,
            "localResources": [{ "type": "AWS::EC2::VPC", "identifier": "vpc-1" }],
            "clientToken": token,
        })
    };

    let minted = emulator.create_monitor(body("home-monitor")).await;
    assert_eq!(
        minted.status, 200,
        "the minting create must be accepted, got {} with body {}",
        minted.status, minted.body
    );
    assert_eq!(
        minted.text("monitorArn"),
        arn(REGION, "monitor", "home-monitor"),
        "expected the ARN of the minting Region, got {:?}",
        minted.text("monitorArn")
    );

    // Replayed where it minted, the token answers with that monitor...
    let replay = emulator.create_monitor(body("home-monitor")).await;
    assert_eq!(
        replay.text("monitorArn"),
        minted.text("monitorArn"),
        "case {:?}: expected the monitor the token minted, got {:?}",
        "the replay in the minting Region",
        replay.text("monitorArn")
    );
    // ...and reused there for another monitor it is the modelled conflict.
    let conflict = emulator.create_monitor(body("other-monitor")).await;
    assert_eq!(
        conflict.status, 409,
        "case {:?}: expected 409, got {} with body {}",
        "the token reused for another monitor in its own Region",
        conflict.status,
        conflict.body
    );

    // In another Region the token names nothing, so that very request is a create.
    let created = emulator
        .create_monitor_in(elsewhere, body("other-monitor"))
        .await;
    assert_eq!(
        created.status, 200,
        "case {:?}: expected 200, got {} with body {}",
        "the same request in another Region",
        created.status,
        created.body
    );
    assert_eq!(
        created.text("monitorArn"),
        arn(elsewhere, "monitor", "other-monitor"),
        "case {:?}: expected the ARN of the Region the request was made in, got {:?}",
        "the same request in another Region",
        created.text("monitorArn")
    );
    let read = emulator.get_monitor("other-monitor").await;
    assert_eq!(
        read.status, 200,
        "case {:?}: the minted monitor must read back, got {} with body {}",
        "the same request in another Region", read.status, read.body
    );
    assert_eq!(
        read.text("monitorArn"),
        arn(elsewhere, "monitor", "other-monitor"),
        "case {:?}: expected the stored ARN of that Region, got {:?}",
        "the same request in another Region",
        read.text("monitorArn")
    );
}

/// And a performance monitor's, the third create that carries one.
#[tokio::test]
async fn a_performance_monitor_token_names_one_only_in_the_region_that_minted_it() {
    let emulator = Emulator::new();
    let token = client_token(990);
    let elsewhere = extra_region(10);
    let body = |name: &str| {
        json!({
            "monitorName": name,
            // `PerformanceMonitorTarget.identifier` is an ARN of 20..128 characters
            // and `type` the one target type the model declares
            // (`smithy_query(query="shape",shape="PerformanceMonitorTarget")`).
            "targets": [{
                "type": "AWS::EC2::VPC",
                "identifier": "arn:aws:ec2:us-west-2:123456789012:vpc/vpc-0123456789abcdef0",
            }],
            "clientToken": token,
        })
    };

    let minted = emulator.create_performance_monitor(body("home-perf")).await;
    // `@http` names 201 for this create.
    assert_eq!(
        minted.status, 201,
        "the minting create must be accepted, got {} with body {}",
        minted.status, minted.body
    );
    assert_eq!(
        minted.text("monitorArn"),
        arn(REGION, "performance-monitor", "home-perf"),
        "expected the ARN of the minting Region, got {:?}",
        minted.text("monitorArn")
    );

    let replay = emulator.create_performance_monitor(body("home-perf")).await;
    assert_eq!(
        replay.text("monitorArn"),
        minted.text("monitorArn"),
        "case {:?}: expected the monitor the token minted, got {:?}",
        "the replay in the minting Region",
        replay.text("monitorArn")
    );

    let created = emulator
        .create_performance_monitor_in(elsewhere, body("other-perf"))
        .await;
    assert_eq!(
        created.status, 201,
        "case {:?}: expected 201, got {} with body {}",
        "the same token in another Region",
        created.status,
        created.body
    );
    assert_eq!(
        created.text("monitorArn"),
        arn(elsewhere, "performance-monitor", "other-perf"),
        "case {:?}: expected the ARN of the Region the request was made in, got {:?}",
        "the same token in another Region",
        created.text("monitorArn")
    );
    let read = emulator.get_performance_monitor("other-perf").await;
    assert_eq!(
        read.status, 200,
        "case {:?}: the minted monitor must read back, got {} with body {}",
        "the same token in another Region", read.status, read.body
    );
    assert_eq!(
        read.text("monitorArn"),
        arn(elsewhere, "performance-monitor", "other-perf"),
        "case {:?}: expected the stored ARN of that Region, got {:?}",
        "the same token in another Region",
        read.text("monitorArn")
    );
}
