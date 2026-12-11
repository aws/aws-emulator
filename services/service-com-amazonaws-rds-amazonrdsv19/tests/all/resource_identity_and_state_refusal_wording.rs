// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SENTENCES and CODES this front door answers a refused resource
//! identity or an invalid resource state with, over the operations whose refusal Amazon RDS
//! words with a statement of its own.
//!
//! The rules under test, each one level above the call that exposed it:
//!
//! 1. Where the service publishes its OWN sentence for the domain of a member, a value
//!    outside that domain carries that sentence and the error code the service answers it
//!    under, not the clause a modelled constraint is reported in: `AuditPolicyState` admits
//!    `locked` and `unlocked`, and any other value is `InvalidParameterCombination` at HTTP
//!    400 with the fixed sentence that names the pair.
//! 2. A `ResourceArn` that names no resource whose database activity stream audit policy
//!    `ModifyActivityStream` can write is refused as the RESOURCE not being one the operation
//!    serves — the fixed sentence Amazon RDS answers that with, which quotes nothing of the
//!    request — rather than as a reference whose form could not be read.
//! 3. A DB cluster identifier outside the identifier rule is refused in the wording that
//!    member carries for the CLAUSE the value broke: its subject for a value that is no
//!    identifier TOKEN of the member at all, and the sentence that names the member and
//!    states the whole rule for a token of that shape breaking one of the two hyphen rules —
//!    the same split the DB instance identifier answers, at every member that names a DB
//!    cluster, whether the request OFFERS the value or NAMES an existing cluster with it.
//! 4. The invalid-state refusal of a cluster start lists every status a start IS accepted
//!    from, so a caller reading the acceptable set out of the message reads the whole of it.
//! 5. A member that names ANOTHER resource is resolved as its own value: `ModifyDBInstance`
//!    answers the DB capacity reservation fault for a `DBCapacityReservationIdentifier` that
//!    resolves to nothing, whether or not the DB instance the request addresses exists, and a
//!    reservation it does resolve is written onto the instance.
//!
//! Each table spans what its rule generalises over — the values outside the published pair,
//! the forms a `ResourceArn` takes that name no DB instance (including a resource that EXISTS
//! and cannot carry the policy), the clauses of the identifier rule across an offered value
//! and a reference, the statuses a cluster is in while it cannot take a start, and the shapes
//! of an unresolvable reservation reference crossed with a present and an absent instance.
//! The recorded request is ONE row of each, and every rule has its positive control: the value
//! the rule admits is still served.
//!
//! Every call goes over the wire through the harness in `db_instances.rs`, so each assertion
//! reads the XML the emulator itself answered with, and every wait is the poll loop a client
//! writes (`lifecycle_poll_loops::poll_until`) rather than a sleep.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    AUDIT_POLICY_STATE_UNSUPPORTED_MESSAGE, DB_CLUSTER_STATUS_AVAILABLE, DB_CLUSTER_STATUS_STOPPED,
    DB_INSTANCE_STATUS_AVAILABLE, MODIFY_ACTIVITY_STREAM_UNSUPPORTED_RESOURCE_MESSAGE,
    STARTABLE_DB_CLUSTER_STATUSES,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::db_capacity_reservations::create_in;
use crate::db_instances::{call, emulator, expect_error, expect_ok, optional_text, text, REGION};
use crate::lifecycle_poll_loops::poll_until;

/// The canonical account id every generated emulator presents.
const ACCOUNT: &str = "000000000000";

/// The Query API code a value its own parameter does not accept carries.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The Query API code the parameters of a request that cannot hold together carry — and the
/// one `AuditPolicyState` answers a value outside its pair with.
const INVALID_PARAMETER_COMBINATION: &str = "InvalidParameterCombination";

/// `DBCapacityReservationNotFoundFault`'s `awsQueryError` code
/// (`smithy_query(query="shape", shape="DBCapacityReservationNotFoundFault")`).
const DB_CAPACITY_RESERVATION_NOT_FOUND: &str = "DBCapacityReservationNotFound";

/// The identifier-rule sentence, written out here rather than read from the crate so a drift
/// in it fails this test: it names the member at fault and states the whole rule.
fn states_the_rule(member: &str) -> String {
    format!(
        "The parameter {member} is not a valid identifier. Identifiers must begin with a \
         letter; must contain only ASCII letters, digits, and hyphens; and must not end with \
         a hyphen or contain two consecutive hyphens."
    )
}

/// The subject wording: the subject the member is named by, then the rejected value as the
/// request spelled it. The two spaces after the colon are part of it.
fn names_the_subject(subject: &str, value: &str) -> String {
    format!("Invalid {subject}:  {value}")
}

/// The sentence a reservation reference that resolves to nothing is refused with: fixed text
/// around the value the request carried, single-quoted as Amazon RDS quotes it.
fn reservation_not_found(named: &str) -> String {
    format!("The specified DBCapacityReservation '{named}' does not exist.")
}

/// The `arn:<partition>:rds:<region>:<account>:<type>:<name>` form Amazon RDS gives its
/// resources, written out here rather than taken from the code under test.
fn rds_arn(resource_type: &str, name: &str) -> String {
    format!("arn:aws:rds:{REGION}:{ACCOUNT}:{resource_type}:{name}")
}

/// `CreateDBInstance` for an instance of `engine`, with the members every row here carries.
async fn create_instance(
    router: &MultiServiceRouter,
    identifier: &str,
    engine: &str,
) -> (u16, String) {
    call(
        router,
        "CreateDBInstance",
        &[
            ("DBInstanceIdentifier", identifier),
            ("Engine", engine),
            ("DBInstanceClass", CLASS),
            ("AllocatedStorage", "20"),
            ("MasterUsername", "emuadmin"),
        ],
    )
    .await
}

/// The DB instance class every instance and reservation below uses; no row varies it.
const CLASS: &str = "db.m5.large";

/// Create an instance of `engine` and poll its own report until it is `available`, the state
/// a modification of it is taken in.
async fn an_available_instance(router: &MultiServiceRouter, identifier: &str, engine: &str) {
    expect_ok(identifier, create_instance(router, identifier, engine).await);
    poll_until(
        identifier,
        &format!("{identifier} reaching {DB_INSTANCE_STATUS_AVAILABLE}"),
        || async {
            call(
                router,
                "DescribeDBInstances",
                &[("DBInstanceIdentifier", identifier)],
            )
            .await
        },
        |status, body| {
            status == 200 && text(body, "DBInstanceStatus") == DB_INSTANCE_STATUS_AVAILABLE
        },
    )
    .await;
}

/// `ModifyActivityStream` for `arn`, asking for `state` where the row names one.
async fn modify_activity_stream(
    router: &MultiServiceRouter,
    arn: &str,
    state: Option<&str>,
) -> (u16, String) {
    let mut params: Vec<(&str, &str)> = vec![("ResourceArn", arn)];
    if let Some(state) = state {
        params.push(("AuditPolicyState", state));
    }
    call(router, "ModifyActivityStream", &params).await
}

/// RULE 1: a value outside the pair `AuditPolicyState` publishes carries the service's own
/// code and sentence, and the two values it publishes are still served.
#[tokio::test]
async fn an_audit_policy_state_outside_the_published_pair_carries_the_services_own_sentence() {
    let router = emulator();
    // An instance the call would otherwise be served for, so the refusals below are the
    // VALUE's doing rather than the resource's: the engine is one the operation serves and
    // the instance is available by the time the calls arrive.
    an_available_instance(&router, "emu-rids-oracle", "oracle-se2").await;
    let arn = rds_arn("db", "emu-rids-oracle");

    // Values spanning the ways a value sits outside the pair: another word, a published value
    // in a case the enum does not publish, a value that merely contains one, a value naming
    // both, and a value from the SIBLING enum of the same slice
    // (`ActivityStreamPolicyStatus`'s transitional members, which the member does not take).
    let outside = [
        ("a word of its own", "frozen"),
        ("a published value upper-cased", "LOCKED"),
        ("a published value capitalised", "Unlocked"),
        ("a value that merely contains one", "unlocked-policy"),
        ("both published values at once", "locked,unlocked"),
        ("a transitional policy status", "locking-policy"),
    ];
    for (case, value) in outside {
        let refused = expect_error(
            case,
            modify_activity_stream(&router, &arn, Some(value)).await,
            400,
            INVALID_PARAMETER_COMBINATION,
        );
        let message = text(&refused, "Message");
        assert_eq!(
            message, AUDIT_POLICY_STATE_UNSUPPORTED_MESSAGE,
            "case {case:?}: expected the sentence {AUDIT_POLICY_STATE_UNSUPPORTED_MESSAGE:?}, \
             got {message:?}"
        );
        assert!(
            !message.contains(value),
            "case {case:?}: the sentence quotes nothing the request carried, got {message:?}"
        );
    }

    // None of them wrote anything: the instance still reports no audit policy at all.
    let described = expect_ok(
        "the named instance",
        call(
            &router,
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", "emu-rids-oracle")],
        )
        .await,
    );
    let reported = optional_text(&described, "ActivityStreamPolicyStatus");
    assert!(
        reported.is_none(),
        "expected the refused calls to leave the instance without a policy status, got \
         {reported:?}"
    );

    // The positive control: each value the member DOES publish is served, and the instance
    // reads the policy back.
    for value in ["locked", "unlocked"] {
        let accepted = expect_ok(value, modify_activity_stream(&router, &arn, Some(value)).await);
        let status = text(&accepted, "PolicyStatus");
        assert!(
            !status.is_empty(),
            "case {value:?}: an accepted modification reports the policy's status, got \
             {accepted}"
        );
    }
}

/// RULE 2: a `ResourceArn` naming no resource whose activity stream audit policy this
/// operation writes is refused about the RESOURCE, in one fixed sentence.
#[tokio::test]
async fn a_resource_that_carries_no_audit_policy_is_refused_about_the_resource() {
    let router = emulator();
    an_available_instance(&router, "emu-rids-served", "sqlserver-ex").await;
    // A DB CLUSTER that really exists: a resource this account holds, of a kind whose audit
    // policy this operation does not write, so the refusal cannot be read as "not found".
    expect_ok(
        "a cluster of this account",
        call(
            &router,
            "CreateDBCluster",
            &[
                ("DBClusterIdentifier", "emu-rids-cluster"),
                ("Engine", "aurora-mysql"),
            ],
        )
        .await,
    );

    // The forms a `ResourceArn` takes that name no DB instance of this service: a resource of
    // this account that exists and is of another kind, an ARN of a kind nothing was created
    // for, an ARN of another service, a bare identifier and a value that is no ARN at all.
    let unusable = [
        ("an existing DB cluster of this account", rds_arn("cluster", "emu-rids-cluster")),
        ("a DB snapshot ARN", rds_arn("snapshot", "emu-rids-served")),
        ("a DB proxy ARN", rds_arn("db-proxy", "emu-rids-proxy")),
        (
            "an ARN of another service",
            format!("arn:aws:ec2:{REGION}:{ACCOUNT}:instance:i-0123456789abcdef0"),
        ),
        ("the bare identifier of a served instance", "emu-rids-served".to_string()),
        ("a value that is no ARN at all", "not-an-arn-at-all".to_string()),
    ];
    for (case, value) in &unusable {
        for asked_for in [None, Some("locked"), Some("unlocked")] {
            let refused = expect_error(
                case,
                modify_activity_stream(&router, value, asked_for).await,
                400,
                INVALID_PARAMETER_VALUE,
            );
            let message = text(&refused, "Message");
            assert_eq!(
                message, MODIFY_ACTIVITY_STREAM_UNSUPPORTED_RESOURCE_MESSAGE,
                "case {case:?} asking for {asked_for:?}: expected the sentence \
                 {MODIFY_ACTIVITY_STREAM_UNSUPPORTED_RESOURCE_MESSAGE:?}, got {message:?}"
            );
            assert!(
                !message.contains(value.as_str()),
                "case {case:?}: the sentence quotes nothing the request carried, got {message:?}"
            );
        }
    }

    // The positive control: the instance the operation DOES serve is still served through its
    // own ARN, so the refusals above are the resource's doing.
    expect_ok(
        "the served instance",
        modify_activity_stream(&router, &rds_arn("db", "emu-rids-served"), Some("unlocked")).await,
    );
}

/// One member that carries a DB cluster identifier: the operation, the member, and whether
/// the request OFFERS the value for a cluster to be created under it or NAMES an existing
/// cluster with it.
struct ClusterIdentifierMember {
    case: &'static str,
    action: &'static str,
    member: &'static str,
    /// The other members the call needs, all of them well-formed.
    rest: &'static [(&'static str, &'static str)],
}

/// The members this rule is asserted over: the create's offered value, and the reference two
/// other operations resolve a cluster by.
const CLUSTER_IDENTIFIER_MEMBERS: &[ClusterIdentifierMember] = &[
    ClusterIdentifierMember {
        case: "the value a create offers",
        action: "CreateDBCluster",
        member: "DBClusterIdentifier",
        rest: &[("Engine", "aurora-mysql")],
    },
    ClusterIdentifierMember {
        case: "the reference a report resolves",
        action: "DescribeDBClusters",
        member: "DBClusterIdentifier",
        rest: &[],
    },
    ClusterIdentifierMember {
        case: "the reference a delete resolves",
        action: "DeleteDBCluster",
        member: "DBClusterIdentifier",
        rest: &[("SkipFinalSnapshot", "true")],
    },
];

/// RULE 3: the clause the value broke decides the wording, at every member that carries a DB
/// cluster identifier.
#[tokio::test]
async fn a_cluster_identifier_refusal_is_worded_by_the_clause_the_value_broke() {
    let router = emulator();

    // Values spanning the clauses of the rule, each with whether it is an identifier TOKEN of
    // the member that breaks one of the two HYPHEN rules — the clause this member states the
    // rule for. 64 characters is one past the widest bound the member publishes ("1 to 63").
    let too_long = format!("e{}", "a".repeat(63));
    let values: [(&str, &str, bool); 8] = [
        ("a leading digit", "9emu-rids-cl", false),
        ("a leading hyphen", "-emu-rids-cl", false),
        ("an underscore", "emu_rids_cl", false),
        ("a space", "emu rids cl", false),
        ("a non-ASCII letter", "emu-rids-clé", false),
        ("one character past the published bound", too_long.as_str(), false),
        ("a trailing hyphen", "emu-rids-cl-", true),
        ("two consecutive hyphens", "emu--rids-cl", true),
    ];

    for row in CLUSTER_IDENTIFIER_MEMBERS {
        for (value_case, value, breaks_a_hyphen_rule) in values {
            let case = format!("{}, {value_case}", row.case);
            let mut params: Vec<(&str, &str)> = vec![(row.member, value)];
            params.extend(row.rest.iter().copied());
            let refused = expect_error(
                &case,
                call(&router, row.action, &params).await,
                400,
                INVALID_PARAMETER_VALUE,
            );
            let message = text(&refused, "Message");
            let expected = if breaks_a_hyphen_rule {
                states_the_rule(row.member)
            } else {
                names_the_subject("database cluster identifier", value)
            };
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    // The same split at the sibling identifier of this front door, so the wording follows the
    // clause rather than the operation: a DB instance identifier breaking a hyphen rule states
    // the rule too, and one that is no token at all answers its own subject.
    for (value_case, value, breaks_a_hyphen_rule) in [
        ("a leading digit", "9emu-rids-db", false),
        ("two consecutive hyphens", "emu--rids-db", true),
    ] {
        let refused = expect_error(
            value_case,
            create_instance(&router, value, "postgres").await,
            400,
            INVALID_PARAMETER_VALUE,
        );
        let message = text(&refused, "Message");
        let expected = if breaks_a_hyphen_rule {
            states_the_rule("DBInstanceIdentifier")
        } else {
            names_the_subject("database identifier", value)
        };
        assert_eq!(
            message, expected,
            "case {value_case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // The positive control: an identifier INSIDE the rule is created and reported back, so the
    // refusals above are each value's doing.
    expect_ok(
        "an identifier inside the rule",
        call(
            &router,
            "CreateDBCluster",
            &[
                ("DBClusterIdentifier", "emu-rids-cl-ok"),
                ("Engine", "aurora-mysql"),
            ],
        )
        .await,
    );
    let described = expect_ok(
        "an identifier inside the rule",
        call(
            &router,
            "DescribeDBClusters",
            &[("DBClusterIdentifier", "emu-rids-cl-ok")],
        )
        .await,
    );
    assert_eq!(
        text(&described, "DBClusterIdentifier"),
        "emu-rids-cl-ok",
        "the created cluster must be reported back, got {described}"
    );
}

/// RULE 4: the start's invalid-state refusal names the status the cluster is in and the whole
/// set a start is accepted from.
#[tokio::test]
async fn a_start_refusal_lists_every_status_a_start_is_accepted_from() {
    let router = emulator();
    let identifier = "emu-rids-start";
    expect_ok(
        "a cluster to start",
        call(
            &router,
            "CreateDBCluster",
            &[
                ("DBClusterIdentifier", identifier),
                ("Engine", "aurora-postgresql"),
            ],
        )
        .await,
    );

    /// The statuses this suite drives the refusal from, in the order it reaches them: the
    /// cluster is coming up when the create answers, is running once the clock settles it,
    /// and is shutting down the moment a stop is accepted. Each is a status a start is NOT
    /// accepted from, and none of them is in the set the sentence lists.
    const REFUSING_STATUSES: &[&str] = &["creating", DB_CLUSTER_STATUS_AVAILABLE, "stopping"];

    // The one tail of the sentence: the fixed text and the comma-separated set, which is what
    // a caller reads the acceptable statuses out of.
    let tail = format!(" state but expected it to be one of {STARTABLE_DB_CLUSTER_STATUSES}.");

    for case in REFUSING_STATUSES {
        let refused = expect_error(
            case,
            call(
                &router,
                "StartDBCluster",
                &[("DBClusterIdentifier", identifier)],
            )
            .await,
            400,
            "InvalidDBClusterStateFault",
        );
        let message = text(&refused, "Message");
        let head = format!("DbCluster {identifier} is in ");
        assert!(
            message.starts_with(&head) && message.ends_with(&tail),
            "case {case:?}: expected a message of the form {head:?}<status>{tail:?}, got \
             {message:?}"
        );
        // The status between the two is the one the cluster really is in, which only this
        // service's clock moves.
        let reported = message
            .trim_start_matches(head.as_str())
            .trim_end_matches(tail.as_str())
            .to_string();
        assert!(
            REFUSING_STATUSES.contains(&reported.as_str()),
            "case {case:?}: expected the status the cluster is in, got {reported:?} in \
             {message:?}"
        );
        // The set is the whole published one: a caller reading it finds the recoverable state
        // beside the stopped one.
        for listed in STARTABLE_DB_CLUSTER_STATUSES.split(',') {
            assert!(
                message.contains(listed),
                "case {case:?}: the acceptable set must list {listed:?}, got {message:?}"
            );
        }

        // Move the cluster to the next status this table drives: settle the create, then stop
        // it, which is what leaves it `stopping`.
        if *case == "creating" {
            poll_until(
                case,
                &format!("{identifier} reaching {DB_CLUSTER_STATUS_AVAILABLE}"),
                || async {
                    call(
                        &router,
                        "DescribeDBClusters",
                        &[("DBClusterIdentifier", identifier)],
                    )
                    .await
                },
                |status, body| status == 200 && text(body, "Status") == DB_CLUSTER_STATUS_AVAILABLE,
            )
            .await;
        }
        if *case == DB_CLUSTER_STATUS_AVAILABLE {
            expect_ok(
                case,
                call(
                    &router,
                    "StopDBCluster",
                    &[("DBClusterIdentifier", identifier)],
                )
                .await,
            );
        }
    }

    // The positive control: once the stop has settled, the same start is served — so the
    // refusals above are the STATUS's doing and the set the sentence lists is reachable.
    poll_until(
        "the stopped cluster",
        &format!("{identifier} reaching {DB_CLUSTER_STATUS_STOPPED}"),
        || async {
            call(
                &router,
                "DescribeDBClusters",
                &[("DBClusterIdentifier", identifier)],
            )
            .await
        },
        |status, body| status == 200 && text(body, "Status") == DB_CLUSTER_STATUS_STOPPED,
    )
    .await;
    expect_ok(
        "the stopped cluster",
        call(
            &router,
            "StartDBCluster",
            &[("DBClusterIdentifier", identifier)],
        )
        .await,
    );
}

/// RULE 5: the reservation reference is resolved as its own value, before and independently of
/// the instance the request addresses.
#[tokio::test]
async fn a_modification_reports_the_capacity_reservation_it_cannot_resolve() {
    let router = emulator();
    an_available_instance(&router, "emu-rids-mod", "mysql").await;

    // The shapes an unresolvable reference takes: a value in the minted-identifier form, a
    // reservation name, a single letter (the shortest the member admits) and a value at the
    // published length bound of 63 — the edge the recorded request sat at.
    let longest = format!("emu-rids-cr-{}", "a".repeat(63 - "emu-rids-cr-".len()));
    let absent_reservations = [
        ("a value in the minted-identifier form", "dbcr-absentreservation".to_string()),
        ("a reservation name", "emu-rids-cr-absent".to_string()),
        ("the shortest value the member admits", "c".to_string()),
        ("a value at the published length bound", longest.clone()),
    ];
    // Crossed with whether the DB instance the request addresses exists: the answer is the
    // same either way, which is what makes the reservation reference its own value.
    let instances = [
        ("an instance this account holds", "emu-rids-mod"),
        ("an instance that does not exist", "emu-rids-mod-absent"),
    ];

    for (instance_case, instance) in instances {
        for (case, reservation) in &absent_reservations {
            let case = format!("{instance_case}, {case}");
            let refused = expect_error(
                &case,
                call(
                    &router,
                    "ModifyDBInstance",
                    &[
                        ("DBInstanceIdentifier", instance),
                        ("DBCapacityReservationIdentifier", reservation.as_str()),
                    ],
                )
                .await,
                404,
                DB_CAPACITY_RESERVATION_NOT_FOUND,
            );
            let message = text(&refused, "Message");
            let expected = reservation_not_found(reservation);
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
            // The sentence is about the reservation the request named, so it says nothing of
            // the instance it addressed.
            assert!(
                !message.contains(instance),
                "case {case:?}: the sentence names the reservation, not the instance, got \
                 {message:?}"
            );
        }
    }

    // The positive control: a reservation this account DOES hold is resolved, the modification
    // is served, and the instance reports the reservation it now uses — by the identifier the
    // create minted, whichever of its two names the request used.
    let created = expect_ok(
        "a reservation of this account",
        create_in(
            &router,
            REGION,
            &[
                (
                    "DBCapacityReservationName".to_string(),
                    "emu-rids-cr-held".to_string(),
                ),
                ("Engine".to_string(), "mysql".to_string()),
                ("DBInstanceClass".to_string(), CLASS.to_string()),
                ("CapacityPerAvailabilityZone".to_string(), "1".to_string()),
                (
                    "AvailabilityZones.AvailabilityZone.1".to_string(),
                    format!("{REGION}a"),
                ),
            ],
        )
        .await,
    );
    let minted = text(&created, "DBCapacityReservationIdentifier");
    for (case, named) in [
        ("named by its reservation name", "emu-rids-cr-held".to_string()),
        ("named by its minted identifier", minted.clone()),
    ] {
        expect_ok(
            case,
            call(
                &router,
                "ModifyDBInstance",
                &[
                    ("DBInstanceIdentifier", "emu-rids-mod"),
                    ("DBCapacityReservationIdentifier", named.as_str()),
                ],
            )
            .await,
        );
        let described = expect_ok(
            case,
            call(
                &router,
                "DescribeDBInstances",
                &[("DBInstanceIdentifier", "emu-rids-mod")],
            )
            .await,
        );
        let reported = optional_text(&described, "DBCapacityReservationIdentifier");
        assert_eq!(
            reported.as_deref(),
            Some(minted.as_str()),
            "case {case:?}: expected the instance to report the reservation it uses \
             ({minted:?}), got {reported:?} in {described}"
        );
    }
}
