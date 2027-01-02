// SPDX-License-Identifier: CC0-1.0

//! The `availabilityZoneRebalancing` a DRAWN run of writes leaves a service reporting.
//!
//! RULE: `Service$availabilityZoneRebalancing` is a stored per-service property, settled by
//! the write that resolved it and reported VERBATIM by every view of the record — the write's
//! own answer and every later read of it — so no call reports the other member of the enum.
//! The member's own doc states both halves (`smithy_query(query="doc", shape="Service",
//! member="availabilityZoneRebalancing")`):
//!
//! > "For create service requests, when no value is specified for AvailabilityZoneRebalancing,
//! > Amazon ECS defaults the value to ENABLED. For update service requests, when no value is
//! > specified for AvailabilityZoneRebalancing, Amazon ECS defaults to the existing service's
//! > AvailabilityZoneRebalancing value. If the service never had an AvailabilityZoneRebalancing
//! > value set, Amazon ECS treats this as DISABLED."
//!
//! So a request that NAMES a value settles that value, a create that names none takes the
//! default its own task placement earns it (the documented create default where it states no
//! placement, the rebalancing off where it states where its tasks go — the rule the sibling
//! suites tabulate), and an update that names none leaves the value the record already carries,
//! whatever else that update changes.
//!
//! This suite is the INVARIANT behind those tables: over a run of writes, the value every view
//! reports is the one the writes settled, folded by the rule here rather than read back out of
//! the service — so a store or a serialiser that negated the enum, that re-defaulted it on a
//! later write, or that ignored the value a request named could not pass any drawn case.
//! The cases are DRAWN rather than written out: `proptest` draws whether the create names a
//! value and which of the two the enum declares (`smithy_query(query="shape",
//! shape="AvailabilityZoneRebalancing")` = [ENABLED, DISABLED]), what placement the create
//! states, how many updates follow, which of them name a value, and what each of those updates
//! changes beside it. The generator is seeded from a constant every assertion names, so a
//! failing case is reproducible; the case count is bounded and nothing is persisted.
//!
//! Every case goes through the shared wire harness in [`crate::ecs_wire`], the same front door
//! a client uses, so a value not computed from the stored record cannot pass.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{create_cluster, ok, register_definition, service, string, with_members};

/// The two values `AvailabilityZoneRebalancing` declares
/// (`smithy_query(query="shape", shape="AvailabilityZoneRebalancing")`).
const ENABLED: &str = "ENABLED";
/// See [`ENABLED`].
const DISABLED: &str = "DISABLED";

/// Both members of the enum, as a request may name either.
const REBALANCING_VALUES: &[&str] = &[ENABLED, DISABLED];

/// The generator's seed, 32 bytes, named by every assertion so a failing case can be drawn
/// again.
const SEED: &str = "ecs-az-rebalancing-write-seq-01";

/// How many write runs are drawn — bounded, so the suite stays fast.
const CASES: usize = 12;

/// The longest run of updates a drawn case performs.
const MAX_UPDATES: usize = 4;

/// The cluster every drawn case's service is created on.
const CLUSTER: &str = "rebalancedrawn";

/// The task definition family every drawn case's service is created from.
const FAMILY: &str = "rebalancedrawnfamily";

/// What a create states about where its own tasks go, which is what earns a create that names
/// no value its default.
#[derive(Clone, Copy, Debug)]
enum Placement {
    /// Neither a placement constraint nor a placement strategy.
    Unstated,
    /// A `placementStrategy` that packs the tasks onto the fullest candidate.
    Binpack,
    /// A `placementConstraint` that narrows the candidates to one instance type.
    MemberOf,
}

impl Placement {
    /// The members this placement adds to a create request.
    fn members(self) -> Value {
        match self {
            Placement::Unstated => json!({}),
            Placement::Binpack => {
                json!({ "placementStrategy": [{ "type": "binpack", "field": "memory" }] })
            }
            Placement::MemberOf => json!({
                "placementConstraints": [
                    { "type": "memberOf", "expression": "attribute:ecs.instance-type =~ t2.*" },
                ],
            }),
        }
    }

    /// Whether the create has task placement of its own.
    fn states_placement(self) -> bool {
        !matches!(self, Placement::Unstated)
    }
}

/// The placements a create is drawn from.
const PLACEMENTS: &[Placement] = &[Placement::Unstated, Placement::Binpack, Placement::MemberOf];

/// What an update changes BESIDE the member under test — the rule holds whatever else the
/// update asks for.
#[derive(Clone, Copy, Debug)]
enum Beside {
    /// Nothing: the patch carries only the service it addresses.
    Nothing,
    /// The count the scheduler works to.
    DesiredCount,
    /// The deployment parameters.
    DeploymentConfiguration,
    /// A placement the service did not state at create time.
    PlacementStrategy,
}

impl Beside {
    /// The members this change adds to an update request.
    fn members(self) -> Value {
        match self {
            Beside::Nothing => json!({}),
            Beside::DesiredCount => json!({ "desiredCount": 0 }),
            Beside::DeploymentConfiguration => json!({
                "deploymentConfiguration": { "maximumPercent": 150, "minimumHealthyPercent": 50 },
            }),
            Beside::PlacementStrategy => json!({
                "placementStrategy": [
                    { "type": "spread", "field": "attribute:ecs.availability-zone" },
                ],
            }),
        }
    }
}

/// What an update is drawn to change beside the member under test.
const BESIDES: &[Beside] = &[
    Beside::Nothing,
    Beside::DesiredCount,
    Beside::DeploymentConfiguration,
    Beside::PlacementStrategy,
];

/// One drawn update: the value it names, if any, and what else it changes.
#[derive(Clone, Copy, Debug)]
struct Update {
    named: Option<&'static str>,
    beside: Beside,
}

/// One drawn case: a create and the run of updates that follows it.
#[derive(Clone, Debug)]
struct Draw {
    /// The `availabilityZoneRebalancing` the CREATE names, or `None` when it names none.
    created_with: Option<&'static str>,
    /// What the create states about its own task placement.
    placement: Placement,
    /// The updates that follow, in order.
    updates: Vec<Update>,
}

impl Draw {
    /// The value the CREATE settles, folded from the rule: the value its request named, else
    /// the default its own task placement earns it.
    fn settled_by_create(&self) -> &'static str {
        self.created_with.unwrap_or(if self.placement.states_placement() {
            DISABLED
        } else {
            ENABLED
        })
    }
}

/// The value the service carries after an update, folded from the rule: the value the update
/// named, else the value the record already carried.
fn after_update(carried: &'static str, update: &Update) -> &'static str {
    update.named.unwrap_or(carried)
}

/// Cases of a create drawn with or without a value and a placement, followed by one to
/// [`MAX_UPDATES`] updates each drawn with or without a value and with what else it changes.
fn draw_strategy() -> impl proptest::strategy::Strategy<Value = Draw> {
    use proptest::strategy::Strategy;

    let named = || proptest::option::of(proptest::sample::select(REBALANCING_VALUES.to_vec()));
    let update = (named(), proptest::sample::select(BESIDES.to_vec()))
        .prop_map(|(named, beside)| Update { named, beside });
    (
        named(),
        proptest::sample::select(PLACEMENTS.to_vec()),
        proptest::collection::vec(update, 1..=MAX_UPDATES),
    )
        .prop_map(|(created_with, placement, updates)| Draw {
            created_with,
            placement,
            updates,
        })
}

/// [`CASES`] cases from [`draw_strategy`], drawn with [`SEED`]. Nothing is written to disk:
/// failure persistence is off and the drawn cases are values.
fn drawn_cases() -> Vec<Draw> {
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};

    let mut seed = [0u8; 32];
    let bytes = SEED.as_bytes();
    assert!(
        bytes.len() <= seed.len(),
        "seed {SEED:?}: the generator takes at most {} bytes, got {}",
        seed.len(),
        bytes.len()
    );
    seed[..bytes.len()].copy_from_slice(bytes);
    let mut runner = TestRunner::new_with_rng(
        Config {
            cases: CASES as u32,
            failure_persistence: None,
            ..Config::default()
        },
        TestRng::from_seed(RngAlgorithm::ChaCha, &seed),
    );
    let strategy = draw_strategy();
    (0..CASES)
        .map(|case| {
            strategy
                .new_tree(&mut runner)
                .unwrap_or_else(|error| {
                    panic!("seed {SEED:?}: case {case} could not be drawn: {error}")
                })
                .current()
        })
        .collect()
}

/// The `availabilityZoneRebalancing` one reported service record carries.
fn reported(record: &Value, case: &str) -> String {
    string(record, "availabilityZoneRebalancing", case)
}

/// The service record `DescribeServices` answers with.
async fn describe(router: &MultiServiceRouter, service_name: &str, case: &str) -> Value {
    let read = ok(
        router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [service_name] }),
        case,
    )
    .await;
    read["services"][0].clone()
}

/// RULE: over a drawn run of writes, the `availabilityZoneRebalancing` every call that reports
/// the service renders is the value the writes settled — the one a request named, else the
/// create's own default or the value the record already carried — never the other member of the
/// enum.
#[tokio::test]
async fn drawn_write_runs_leave_every_view_reporting_the_value_the_writes_settled() {
    let router = service();
    let setup = "setup";
    create_cluster(&router, CLUSTER, setup).await;
    register_definition(&router, FAMILY, setup).await;

    for (index, draw) in drawn_cases().into_iter().enumerate() {
        let case = format!("seed {SEED:?}, case {index}: {draw:?}");
        let case = case.as_str();
        let service_name = format!("rebalancedrawn{index}");

        let mut request = json!({
            "cluster": CLUSTER,
            "serviceName": service_name,
            "taskDefinition": FAMILY,
            // These cases are about the stored record, so no case asks for a task.
            "desiredCount": 0,
            "launchType": "EC2",
        });
        with_members(&mut request, draw.placement.members());
        if let Some(requested) = draw.created_with {
            request["availabilityZoneRebalancing"] = json!(requested);
        }
        let mut carried = draw.settled_by_create();
        let created = ok(&router, "CreateService", request, case).await;
        let on_create = reported(&created["service"], case);
        assert_eq!(
            on_create, carried,
            "case {case:?}: expected the create to report availabilityZoneRebalancing \
             {carried:?}, got {on_create:?} in {created}"
        );
        let read = reported(&describe(&router, &service_name, case).await, case);
        assert_eq!(
            read, carried,
            "case {case:?}: expected the read after the create to report {carried:?}, got \
             {read:?}"
        );

        for (pass, update) in draw.updates.iter().enumerate() {
            let mut patch = json!({ "cluster": CLUSTER, "service": service_name });
            with_members(&mut patch, update.beside.members());
            if let Some(requested) = update.named {
                patch["availabilityZoneRebalancing"] = json!(requested);
            }
            carried = after_update(carried, update);
            let updated = ok(&router, "UpdateService", patch, case).await;
            let on_update = reported(&updated["service"], case);
            assert_eq!(
                on_update, carried,
                "case {case:?}: update {pass} ({update:?}) must leave availabilityZoneRebalancing \
                 {carried:?}, got {on_update:?} in {updated}"
            );
            let read = reported(&describe(&router, &service_name, case).await, case);
            assert_eq!(
                read, carried,
                "case {case:?}: the read after update {pass} must report {carried:?}, got \
                 {read:?}"
            );
        }

        // The last copy of the record a client is given reports the same value: deleting a
        // service changes none of its configuration, and the record a read of the deleted
        // service answers with still carries it.
        let deleted = ok(
            &router,
            "DeleteService",
            json!({ "cluster": CLUSTER, "service": service_name }),
            case,
        )
        .await;
        let on_delete = reported(&deleted["service"], case);
        assert_eq!(
            on_delete, carried,
            "case {case:?}: expected the delete to report availabilityZoneRebalancing \
             {carried:?}, got {on_delete:?} in {deleted}"
        );
        let tombstoned = reported(&describe(&router, &service_name, case).await, case);
        assert_eq!(
            tombstoned, carried,
            "case {case:?}: expected the deleted service to still report {carried:?}, got \
             {tombstoned:?}"
        );
    }
}
