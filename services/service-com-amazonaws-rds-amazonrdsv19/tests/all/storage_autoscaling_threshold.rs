// SPDX-License-Identifier: CC0-1.0

//! The AUTOSCALING THRESHOLD a DB instance may be given: where `MaxAllocatedStorage` has to sit
//! relative to the storage the instance ends up with, and what setting it to that storage does.
//!
//! THE RULE: `MaxAllocatedStorage` is "the upper limit in gibibytes (GiB) to which Amazon RDS can
//! automatically scale the storage of the DB instance", so a threshold BELOW the allocation is no
//! upper limit of it at all and is refused with `InvalidParameterCombination` (HTTP 400) and the
//! fixed sentence Amazon RDS answers for that — which names neither the threshold nor the
//! allocation — with the refused call storing nothing. A threshold that asks Amazon RDS to SCALE
//! has to leave it the published headroom to scale into: "the maximum storage threshold must be at
//! least 10 percent greater than the currently allocated storage" (Amazon RDS User Guide,
//! "Managing capacity automatically with Amazon RDS storage autoscaling", the page the member
//! points at), so one that clears the allocation by less than a tenth of it is refused too, under
//! the same code and in its own fixed sentence. A threshold EQUAL to the allocation asks for no
//! scaling at all and is accepted: a create keeps it and `DescribeDBInstances` reports it, while a
//! MODIFICATION that sets the threshold to the storage the instance has turns autoscaling off,
//! which the instance carries by holding no threshold at all ("To turn off autoscaling, set the
//! maximum storage threshold to the currently allocated storage", the same page) — and it does so
//! at once, even where the request asks for no immediate application.
//!
//! One rule, held wherever the pair is carried: the create that provisions the instance and the
//! modification that re-aims it are both tables below. The rows span what the rule generalises
//! over: the size of the allocation (a small volume and three larger ones, including one whose
//! tenth is not a whole gibibyte), and where the threshold sits relative to it — far below, one
//! GiB below, exactly at it, inside the headroom band, on the headroom floor, and well above —
//! plus a create that asks for no autoscaling at all.
//!
//! Every call goes over the wire through the harness `db_instances.rs` keeps, and every accepted
//! threshold is read back through `DescribeDBInstances`, so a row that passes passes because the
//! instance really carries it.

use crate::db_instances::{call, emulator, expect_error, expect_ok, optional_text, text};
use crate::lifecycle_poll_loops::poll_until;

/// The code a threshold below the allocation is refused with: the pair of members cannot hold
/// together, which is this Query API's `InvalidParameterCombination`.
const INVALID_PARAMETER_COMBINATION: &str = "InvalidParameterCombination";

/// The whole sentence a threshold BELOW the allocation is refused with, written out here rather
/// than read off the crate under test: the wording is part of what this suite pins, so a drift
/// away from it must fail. It has no variable part at all.
const BELOW_ALLOCATION_MESSAGE: &str = "Max storage size must be greater than storage size";

/// The whole sentence a threshold that asks for scaling but clears the allocation by less than
/// the published tenth is refused with, written out here for the same reason. It too has no
/// variable part: neither the threshold nor the allocation appears in it.
const HEADROOM_MESSAGE: &str = "The maximum allocated storage must be increased by at least 10 \
                                percent.";

/// One row of the create table: the storage the instance asks for, the threshold it asks for,
/// and the sentence the pair is refused with where Amazon RDS does not accept it.
struct ThresholdRow {
    case: &'static str,
    identifier: &'static str,
    /// `AllocatedStorage`, in GiB.
    allocated: i32,
    /// `MaxAllocatedStorage`, in GiB, or `None` for a create that asks for no autoscaling.
    threshold: Option<i32>,
    /// The whole sentence the create is refused with, or `None` where it is accepted.
    refusal: Option<&'static str>,
}

/// The rows span the classes the rule generalises over: where the threshold sits relative to the
/// allocation (far below, one GiB below, exactly at it, inside the published headroom, on the
/// headroom floor, far above), the size of the allocation — including one whose tenth is not a
/// whole gibibyte — and a create that names no threshold at all.
const CREATE_ROWS: &[ThresholdRow] = &[
    ThresholdRow {
        case: "a threshold one GiB below the allocation",
        identifier: "emu-maxstore-below",
        allocated: 20,
        threshold: Some(19),
        refusal: Some(BELOW_ALLOCATION_MESSAGE),
    },
    ThresholdRow {
        case: "a threshold far below the allocation",
        identifier: "emu-maxstore-far-below",
        allocated: 100,
        threshold: Some(21),
        refusal: Some(BELOW_ALLOCATION_MESSAGE),
    },
    ThresholdRow {
        case: "a threshold equal to the allocation, which a create keeps",
        identifier: "emu-maxstore-equal",
        allocated: 20,
        threshold: Some(20),
        refusal: None,
    },
    ThresholdRow {
        case: "a threshold one GiB above the allocation, inside the headroom",
        identifier: "emu-maxstore-one-above",
        allocated: 20,
        threshold: Some(21),
        refusal: Some(HEADROOM_MESSAGE),
    },
    ThresholdRow {
        case: "a threshold exactly the headroom above the allocation",
        identifier: "emu-maxstore-headroom",
        allocated: 20,
        threshold: Some(22),
        refusal: None,
    },
    ThresholdRow {
        case: "a threshold far above the allocation",
        identifier: "emu-maxstore-far",
        allocated: 20,
        threshold: Some(1000),
        refusal: None,
    },
    ThresholdRow {
        case: "a larger allocation one GiB short of itself",
        identifier: "emu-maxstore-large-short",
        allocated: 100,
        threshold: Some(99),
        refusal: Some(BELOW_ALLOCATION_MESSAGE),
    },
    ThresholdRow {
        case: "a larger allocation whose threshold is one GiB above it",
        identifier: "emu-maxstore-large-above",
        allocated: 100,
        threshold: Some(101),
        refusal: Some(HEADROOM_MESSAGE),
    },
    ThresholdRow {
        case: "a larger allocation one GiB short of the headroom",
        identifier: "emu-maxstore-large-short-headroom",
        allocated: 100,
        threshold: Some(109),
        refusal: Some(HEADROOM_MESSAGE),
    },
    ThresholdRow {
        case: "a larger allocation on the headroom floor",
        identifier: "emu-maxstore-large-headroom",
        allocated: 100,
        threshold: Some(110),
        refusal: None,
    },
    ThresholdRow {
        // A tenth of 21 GiB is not a whole gibibyte, so the floor is the next one up: 24.
        case: "an allocation whose tenth is not a whole gibibyte, one GiB short of the floor",
        identifier: "emu-maxstore-three-above",
        allocated: 21,
        threshold: Some(23),
        refusal: Some(HEADROOM_MESSAGE),
    },
    ThresholdRow {
        case: "an allocation whose tenth is not a whole gibibyte, on its floor",
        identifier: "emu-maxstore-four-above",
        allocated: 21,
        threshold: Some(24),
        refusal: None,
    },
    ThresholdRow {
        case: "a four-hundred gibibyte allocation one GiB short of itself",
        identifier: "emu-maxstore-400-short",
        allocated: 400,
        threshold: Some(399),
        refusal: Some(BELOW_ALLOCATION_MESSAGE),
    },
    ThresholdRow {
        case: "a four-hundred gibibyte allocation at its own size",
        identifier: "emu-maxstore-400-equal",
        allocated: 400,
        threshold: Some(400),
        refusal: None,
    },
    ThresholdRow {
        case: "a four-hundred gibibyte allocation inside its headroom",
        identifier: "emu-maxstore-400-inside",
        allocated: 400,
        threshold: Some(439),
        refusal: Some(HEADROOM_MESSAGE),
    },
    ThresholdRow {
        case: "a four-hundred gibibyte allocation on its headroom floor",
        identifier: "emu-maxstore-400-headroom",
        allocated: 400,
        threshold: Some(440),
        refusal: None,
    },
    ThresholdRow {
        case: "no threshold at all, which asks for no autoscaling",
        identifier: "emu-maxstore-none",
        allocated: 20,
        threshold: None,
        refusal: None,
    },
];

/// `CreateDBInstance` for one row, on a storage type Amazon RDS scales.
async fn create(
    router: &smithy_server_runtime::MultiServiceRouter,
    row: &ThresholdRow,
) -> (u16, String) {
    let mut params: Vec<(&str, String)> = vec![
        ("DBInstanceIdentifier", row.identifier.to_string()),
        ("Engine", "postgres".to_string()),
        ("DBInstanceClass", "db.t3.micro".to_string()),
        ("StorageType", "gp2".to_string()),
        ("AllocatedStorage", row.allocated.to_string()),
    ];
    if let Some(threshold) = row.threshold {
        params.push(("MaxAllocatedStorage", threshold.to_string()));
    }
    call(router, "CreateDBInstance", &params).await
}

#[tokio::test]
async fn a_create_refuses_a_threshold_that_leaves_no_room_and_keeps_every_other() {
    let router = emulator();

    for row in CREATE_ROWS {
        let case = row.case;
        let answer = create(&router, row).await;
        if let Some(refusal) = row.refusal {
            let body = expect_error(case, answer, 400, INVALID_PARAMETER_COMBINATION);
            let message = text(&body, "Message");
            assert_eq!(
                message, refusal,
                "case {case:?}: expected the published refusal, got {message:?}"
            );
            // The refusal is a refusal: nothing it named came into existence, so the
            // identifier still resolves to no DB instance.
            expect_error(
                case,
                call(
                    &router,
                    "DescribeDBInstances",
                    &[("DBInstanceIdentifier", row.identifier)],
                )
                .await,
                404,
                "DBInstanceNotFound",
            );
            continue;
        }
        expect_ok(case, answer);
        // An accepted threshold is the one the instance really carries — the create keeps what
        // it was given, a threshold equal to the allocation included.
        let body = expect_ok(
            case,
            call(
                &router,
                "DescribeDBInstances",
                &[("DBInstanceIdentifier", row.identifier)],
            )
            .await,
        );
        let reported = optional_text(&body, "MaxAllocatedStorage");
        let expected = row.threshold.map(|threshold| threshold.to_string());
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the instance to report the threshold {expected:?}, got \
             {reported:?} in {body}"
        );
        let allocated = text(&body, "AllocatedStorage");
        assert_eq!(
            allocated,
            row.allocated.to_string(),
            "case {case:?}: expected the allocation the create asked for, got {allocated:?}"
        );
    }
}

/// One row of the modification table: the threshold a modification of the SAME instance asks
/// for, and the sentence it is refused with where Amazon RDS does not accept it.
struct ModifyRow {
    case: &'static str,
    /// `MaxAllocatedStorage`, in GiB.
    threshold: i32,
    /// The whole sentence the modification is refused with, or `None` where it is accepted.
    refusal: Option<&'static str>,
}

/// The storage the instance the modifications run against carries, in GiB.
const MODIFIED_ALLOCATION: i32 = 20;

/// The same classes as the create table, against the allocation the instance already has: the
/// rule is the instance's, not the call's. The accepted rows walk the threshold up, back down to
/// the allocation — which turns autoscaling off — and up again, so the clearing is observed in
/// the middle of a sequence rather than only at its end.
const MODIFY_ROWS: &[ModifyRow] = &[
    ModifyRow {
        case: "a modification to a threshold one GiB above the allocation",
        threshold: MODIFIED_ALLOCATION + 1,
        refusal: Some(HEADROOM_MESSAGE),
    },
    ModifyRow {
        case: "a modification to a threshold exactly the headroom above the allocation",
        threshold: MODIFIED_ALLOCATION + 2,
        refusal: None,
    },
    ModifyRow {
        case: "a modification to a threshold one GiB below the allocation",
        threshold: MODIFIED_ALLOCATION - 1,
        refusal: Some(BELOW_ALLOCATION_MESSAGE),
    },
    ModifyRow {
        case: "a modification to a threshold far below the allocation",
        threshold: 1,
        refusal: Some(BELOW_ALLOCATION_MESSAGE),
    },
    ModifyRow {
        case: "a modification to a threshold far above the allocation",
        threshold: 500,
        refusal: None,
    },
    ModifyRow {
        case: "a modification to the allocation itself, which turns autoscaling off",
        threshold: MODIFIED_ALLOCATION,
        refusal: None,
    },
    ModifyRow {
        case: "a modification that asks for autoscaling again",
        threshold: MODIFIED_ALLOCATION * 2,
        refusal: None,
    },
];

/// The threshold an instance whose storage is `MODIFIED_ALLOCATION` carries after an accepted
/// modification to `threshold`: the threshold itself, or none at all where it names no room
/// above the allocation and so turns autoscaling off.
fn carried_after(threshold: i32) -> Option<i32> {
    (threshold > MODIFIED_ALLOCATION).then_some(threshold)
}

#[tokio::test]
async fn a_modification_refuses_a_threshold_that_leaves_no_room_and_clears_one_equal_to_it() {
    let router = emulator();
    let identifier = "emu-maxstore-modified";
    expect_ok(
        "the instance the modifications run against",
        create(
            &router,
            &ThresholdRow {
                case: "the instance the modifications run against",
                identifier,
                allocated: MODIFIED_ALLOCATION,
                threshold: None,
                refusal: None,
            },
        )
        .await,
    );
    // A modification is refused on an instance that is still coming up, whatever it asks for,
    // so the table waits for the CONDITION it needs: the instance reporting `available`.
    let read = [("DBInstanceIdentifier", identifier)];
    poll_until(
        "the instance the modifications run against",
        "the instance",
        || call(&router, "DescribeDBInstances", &read),
        |status, body| status == 200 && text(body, "DBInstanceStatus") == "available",
    )
    .await;

    let mut carried: Option<i32> = None;
    for row in MODIFY_ROWS {
        let case = row.case;
        let answer = call(
            &router,
            "ModifyDBInstance",
            &[
                ("DBInstanceIdentifier", identifier.to_string()),
                ("MaxAllocatedStorage", row.threshold.to_string()),
                ("ApplyImmediately", "true".to_string()),
            ],
        )
        .await;
        if let Some(refusal) = row.refusal {
            let body = expect_error(case, answer, 400, INVALID_PARAMETER_COMBINATION);
            let message = text(&body, "Message");
            assert_eq!(
                message, refusal,
                "case {case:?}: expected the published refusal, got {message:?}"
            );
        } else {
            expect_ok(case, answer);
            carried = carried_after(row.threshold);
        }
        // Whatever the answer, the instance carries what the last accepted modification left it
        // with — a refused modification stores nothing, and one that named the allocation
        // itself left it with no threshold.
        let body = expect_ok(
            case,
            call(
                &router,
                "DescribeDBInstances",
                &[("DBInstanceIdentifier", identifier)],
            )
            .await,
        );
        let reported = optional_text(&body, "MaxAllocatedStorage");
        let expected = carried.map(|threshold| threshold.to_string());
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the stored threshold {expected:?}, got {reported:?} in \
             {body}"
        );
    }
}

/// RULE (the other half of the clearing): turning autoscaling off applies AT ONCE, even where
/// the request asks for no immediate application — the threshold bounds what Amazon RDS may grow
/// the storage to rather than changing the volume the instance runs on, so there is nothing for
/// a maintenance window to apply.
#[tokio::test]
async fn setting_the_threshold_to_the_allocation_clears_it_without_apply_immediately() {
    let router = emulator();
    let identifier = "emu-maxstore-off-deferred";
    expect_ok(
        "the instance autoscaling is turned off on",
        create(
            &router,
            &ThresholdRow {
                case: "the instance autoscaling is turned off on",
                identifier,
                allocated: MODIFIED_ALLOCATION,
                threshold: Some(MODIFIED_ALLOCATION * 5),
                refusal: None,
            },
        )
        .await,
    );
    let read = [("DBInstanceIdentifier", identifier)];
    poll_until(
        "the instance autoscaling is turned off on",
        "the instance",
        || call(&router, "DescribeDBInstances", &read),
        |status, body| status == 200 && text(body, "DBInstanceStatus") == "available",
    )
    .await;
    let body = expect_ok(
        "the instance autoscaling is turned off on",
        call(&router, "DescribeDBInstances", &read).await,
    );
    assert_eq!(
        optional_text(&body, "MaxAllocatedStorage"),
        Some((MODIFIED_ALLOCATION * 5).to_string()),
        "case the instance autoscaling is turned off on: it must carry the threshold it was \
         created with, got {body}"
    );

    expect_ok(
        "turning autoscaling off without ApplyImmediately",
        call(
            &router,
            "ModifyDBInstance",
            &[
                ("DBInstanceIdentifier", identifier.to_string()),
                ("MaxAllocatedStorage", MODIFIED_ALLOCATION.to_string()),
                ("ApplyImmediately", "false".to_string()),
            ],
        )
        .await,
    );
    let body = expect_ok(
        "turning autoscaling off without ApplyImmediately",
        call(&router, "DescribeDBInstances", &read).await,
    );
    assert_eq!(
        optional_text(&body, "MaxAllocatedStorage"),
        None,
        "case turning autoscaling off without ApplyImmediately: the instance must report no \
         threshold from this answer on, got {body}"
    );
}
