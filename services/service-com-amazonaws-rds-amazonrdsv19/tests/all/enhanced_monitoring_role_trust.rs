// SPDX-License-Identifier: CC0-1.0

//! The Enhanced Monitoring ROLE a request names, end to end over the wire this service speaks
//! (`awsQuery`), with the IAM role and its trust policy held by the IAM service mounted on the
//! SAME engine — so the document under test is the one that service wrote.
//!
//! THE RULE UNDER TEST: `MonitoringRoleArn` is "the ARN for the IAM role that permits RDS to
//! send enhanced monitoring metrics to Amazon CloudWatch Logs", so the role it names has to be
//! one the Enhanced Monitoring principal (`monitoring.rds.amazonaws.com`) can assume. A role
//! this account's IAM HOLDS whose trust policy withholds that principal — one trusting only
//! `rds.amazonaws.com`, one naming another service, one that denies it, one granting it some
//! other action — is refused with HTTP 400 `InvalidParameterValue` and the one sentence Amazon
//! RDS reports an unusable Enhanced Monitoring configuration with, leaving no resource created
//! and no monitoring configuration changed; a role IAM holds no record of is no evidence about
//! the role, since a monitoring role is routinely provisioned out of band.
//!
//! The rows span what the rule generalises over: WHICH principals a trust names (Enhanced
//! Monitoring's own, Amazon RDS's alone — the recorded instance — the pair, another service
//! entirely), the FORM each element takes (one string or a list, the exact action or a
//! wildcard, the casing IAM compares case-insensitively), the EFFECT (an allow, and a deny
//! beside an allow), whether the document is about the assume at all, and whether IAM holds the
//! role at all. The collection being OFF (`MonitoringInterval` 0, "to disable collection of
//! Enhanced Monitoring metrics, specify 0") is the other dimension: nothing is asked of a role
//! named beside it. The rule is driven through an operation of each surface that carries the
//! pair: the cluster create and the cluster modification the recorded instances were made
//! against, and the DB instance create and modification.

use std::sync::Arc;

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, expect_error, expect_ok, optional_text, text};
use crate::identity_based_authorization::{account, iam_call};
use crate::lifecycle_poll_loops::poll_until;

/// The service principal an Enhanced Monitoring role's trust policy has to admit, spelled out
/// here rather than imported from the implementation, so a wrong constant there cannot make
/// this pass.
const MONITORING_PRINCIPAL: &str = "monitoring.rds.amazonaws.com";

/// The principal Amazon RDS itself acts under, which is NOT what Enhanced Monitoring publishes
/// as: the recorded instances of this defect name a role trusting only this one.
const RDS_PRINCIPAL: &str = "rds.amazonaws.com";

/// The Query API code and status an unusable monitoring role is refused with, written out here
/// for the same reason the principal above is.
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";
const REFUSED_STATUS: u16 = 400;
/// The status a read of a resource that was never created answers with.
const NOT_FOUND_STATUS: u16 = 404;

/// An interval the member publishes, which turns the collection ON.
const COLLECTING_INTERVAL: &str = "60";
/// The value that turns the collection OFF ("To disable collection of Enhanced Monitoring
/// metrics, specify 0").
const DISABLED_INTERVAL: &str = "0";

/// The sentence a request naming a role Enhanced Monitoring cannot assume is refused with: one
/// fixed text with no variable part, written out here rather than imported from the
/// implementation, so a wrong constant there cannot make this pass.
const MONITORING_ROLE_REFUSAL: &str = "IAM role ARN value is invalid or does not include the \
                                      required permissions for: ENHANCED_MONITORING";

/// The ARN of a role of this account, as a caller names one in `MonitoringRoleArn`.
fn role_arn(role: &str) -> String {
    format!("arn:aws:iam::{}:role/{role}", account())
}

/// A trust policy with one statement, as a client sends one.
fn trust(effect: &str, action: &str, service: &str) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"{effect}","Principal":{{"Service":{service}}},"Action":{action}}}]}}"#
    )
}

/// A trust policy with TWO statements, so an explicit deny can sit beside an allow of the same
/// principal.
fn trust_pair(first: &str, second: &str, service: &str) -> String {
    format!(
        r#"{{"Version":"2012-10-17","Statement":[{{"Effect":"{first}","Principal":{{"Service":"{service}"}},"Action":"sts:AssumeRole"}},{{"Effect":"{second}","Principal":{{"Service":"{service}"}},"Action":"sts:AssumeRole"}}]}}"#
    )
}

/// This service beside the holder of IAM roles over ONE shared engine — the same engine the
/// assembled router builds, which is what gives a monitoring role an owner to be resolved
/// against.
fn emulator_with_iam() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Verifying signatures is the emulator's concern, not this service's; these tests sign
    // nothing, so the scope header is read for the key id and the Region alone.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_rds_amazonrdsv19::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router
}

/// What a row expects of the call that names its role.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expect {
    /// The role carries the trust the collection needs — or IAM says nothing about it — so the
    /// request is served and the monitoring configuration it asks for is recorded.
    Served,
    /// IAM answered that it holds the role and its trust withholds Enhanced Monitoring, so the
    /// request is refused and nothing is written.
    Refused,
}

/// One row: the role a request names, the trust policy IAM holds for it (none at all for a role
/// this account's IAM was never asked to create), and what the call must answer.
struct Row {
    case: &'static str,
    role: &'static str,
    /// The `AssumeRolePolicyDocument` the role is created with, or `None` to create no role.
    document: Option<String>,
    expect: Expect,
}

/// The table, built once: each document is a form of the one rule's input.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the trust the collection needs, as plain strings",
            role: "emu-em-trusted",
            document: Some(trust(
                "Allow",
                "\"sts:AssumeRole\"",
                &format!("\"{MONITORING_PRINCIPAL}\""),
            )),
            expect: Expect::Served,
        },
        Row {
            // The recorded instance of this defect.
            case: "a trust naming only the Amazon RDS principal",
            role: "emu-em-rds-only",
            document: Some(trust(
                "Allow",
                "\"sts:AssumeRole\"",
                &format!("\"{RDS_PRINCIPAL}\""),
            )),
            expect: Expect::Refused,
        },
        Row {
            case: "both principals, as a list of services",
            role: "emu-em-both",
            document: Some(trust(
                "Allow",
                "\"sts:AssumeRole\"",
                &format!("[\"{RDS_PRINCIPAL}\",\"{MONITORING_PRINCIPAL}\"]"),
            )),
            expect: Expect::Served,
        },
        Row {
            case: "a wildcard action and a principal in another case",
            role: "emu-em-wildcard",
            document: Some(trust(
                "Allow",
                "\"sts:*\"",
                "\"Monitoring.RDS.AmazonAWS.com\"",
            )),
            expect: Expect::Served,
        },
        Row {
            case: "an explicit deny of the collection beside an allow of it",
            role: "emu-em-denied",
            document: Some(trust_pair("Allow", "Deny", MONITORING_PRINCIPAL)),
            expect: Expect::Refused,
        },
        Row {
            case: "a trust naming another service entirely",
            role: "emu-em-other-service",
            document: Some(trust(
                "Allow",
                "\"sts:AssumeRole\"",
                "\"ec2.amazonaws.com\"",
            )),
            expect: Expect::Refused,
        },
        Row {
            case: "the collection named, but only for tagging a session",
            role: "emu-em-other-action",
            document: Some(trust(
                "Allow",
                "\"sts:TagSession\"",
                &format!("\"{MONITORING_PRINCIPAL}\""),
            )),
            expect: Expect::Refused,
        },
        Row {
            // A monitoring role is routinely provisioned out of band, so a name this emulator's
            // IAM holds nothing under is no evidence about the role.
            case: "a role this account's IAM holds nothing under",
            role: "emu-em-unheld",
            document: None,
            expect: Expect::Served,
        },
    ]
}

/// Create the roles the rows name, each with the trust policy its row states.
async fn provision_roles(router: &MultiServiceRouter, rows: &[Row]) {
    for row in rows {
        let Some(document) = &row.document else {
            continue;
        };
        let (status, created) = iam_call(
            router,
            "CreateRole",
            &[
                ("RoleName", row.role),
                ("AssumeRolePolicyDocument", document.as_str()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: the role must be created, got {status} {created}",
            row.case
        );
    }
}

/// The `(MonitoringInterval, MonitoringRoleArn)` a cluster reports for its Enhanced Monitoring,
/// each member absent where the cluster declares none.
async fn cluster_monitoring(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
) -> (Option<String>, Option<String>) {
    let described = expect_ok(
        case,
        call(
            router,
            "DescribeDBClusters",
            &[("DBClusterIdentifier", identifier)],
        )
        .await,
    );
    (
        optional_text(&described, "MonitoringInterval"),
        optional_text(&described, "MonitoringRoleArn"),
    )
}

/// Create an Aurora DB cluster and poll it to `available`, the state a modification is served
/// in.
async fn available_cluster(router: &MultiServiceRouter, case: &str, identifier: &str) {
    expect_ok(
        case,
        call(
            router,
            "CreateDBCluster",
            &[
                ("DBClusterIdentifier", identifier),
                ("Engine", "aurora-postgresql"),
            ],
        )
        .await,
    );
    poll_cluster_available(router, case, identifier).await;
}

/// Poll a DB cluster until it reports `available`, which is what a modification needs it to be.
async fn poll_cluster_available(router: &MultiServiceRouter, case: &str, identifier: &str) {
    let query = [("DBClusterIdentifier", identifier)];
    poll_until(
        case,
        &format!("{identifier} reaching available"),
        || call(router, "DescribeDBClusters", &query),
        |status, body| status == 200 && text(body, "Status") == "available",
    )
    .await;
}

/// Poll a DB instance until it reports `available`.
async fn poll_instance_available(router: &MultiServiceRouter, case: &str, identifier: &str) {
    let query = [("DBInstanceIdentifier", identifier)];
    poll_until(
        case,
        &format!("{identifier} reaching available"),
        || call(router, "DescribeDBInstances", &query),
        |status, body| status == 200 && text(body, "DBInstanceStatus") == "available",
    )
    .await;
}

/// RULE, on the create the recorded instance was made against: a `CreateDBCluster` whose
/// `MonitoringRoleArn` names a role whose stored trust withholds Enhanced Monitoring is refused
/// with HTTP 400 `InvalidParameterValue` naming that role, and creates NO cluster; one naming a
/// role the collection can assume creates a cluster reporting that configuration.
#[tokio::test]
async fn a_create_naming_an_untrusted_monitoring_role_creates_nothing() {
    let router = emulator_with_iam();
    let table = rows();
    provision_roles(&router, &table).await;

    for row in &table {
        let identifier = format!("emu-em-create-{}", row.role);
        let arn = role_arn(row.role);
        let answered = call(
            &router,
            "CreateDBCluster",
            &[
                ("DBClusterIdentifier", identifier.as_str()),
                ("Engine", "aurora-postgresql"),
                ("MonitoringInterval", COLLECTING_INTERVAL),
                ("MonitoringRoleArn", arn.as_str()),
            ],
        )
        .await;
        match row.expect {
            Expect::Served => {
                let body = expect_ok(row.case, answered);
                assert_eq!(
                    text(&body, "MonitoringRoleArn"),
                    arn,
                    "case {:?}: the created cluster must report the monitoring role it was \
                     given, got {body}",
                    row.case
                );
                let monitoring = cluster_monitoring(&router, row.case, &identifier).await;
                assert_eq!(
                    monitoring,
                    (
                        Some(COLLECTING_INTERVAL.to_string()),
                        Some(arn.clone())
                    ),
                    "case {:?}: the created cluster must read back monitored, got \
                     {monitoring:?}",
                    row.case
                );
            }
            Expect::Refused => {
                let body = expect_error(
                    row.case,
                    answered,
                    REFUSED_STATUS,
                    INVALID_PARAMETER_VALUE,
                );
                assert_eq!(
                    text(&body, "Message"),
                    MONITORING_ROLE_REFUSAL,
                    "case {:?}: expected the sentence an unusable Enhanced Monitoring \
                     configuration carries, got {body}",
                    row.case
                );
                let (status, described) = call(
                    &router,
                    "DescribeDBClusters",
                    &[("DBClusterIdentifier", identifier.as_str())],
                )
                .await;
                assert_eq!(
                    status, NOT_FOUND_STATUS,
                    "case {:?}: a refused create must leave no cluster behind, got {status} \
                     {described}",
                    row.case
                );
            }
        }
    }
}

/// RULE, on the modification the second recorded instance was made against: a `ModifyDBCluster`
/// naming a role whose stored trust withholds Enhanced Monitoring is refused the same way and
/// leaves the cluster's monitoring configuration exactly as it was.
#[tokio::test]
async fn the_monitoring_role_trust_decides_every_cluster_modification() {
    let router = emulator_with_iam();
    let table = rows();
    provision_roles(&router, &table).await;
    let cluster = "emu-em-modify";
    available_cluster(&router, "the cluster under test", cluster).await;

    // What the cluster reports before any modification, which is what a refused row has to
    // leave behind: no monitoring ROLE, whatever this envelope reports for the interval of a
    // cluster that never enabled the collection.
    let mut expected = cluster_monitoring(&router, "before any modification", cluster).await;
    assert_eq!(
        expected.1, None,
        "the cluster must report no Enhanced Monitoring role before any modification"
    );

    for row in &table {
        poll_cluster_available(&router, row.case, cluster).await;
        let arn = role_arn(row.role);
        let answered = call(
            &router,
            "ModifyDBCluster",
            &[
                ("DBClusterIdentifier", cluster),
                ("MonitoringInterval", COLLECTING_INTERVAL),
                ("MonitoringRoleArn", arn.as_str()),
                ("ApplyImmediately", "true"),
            ],
        )
        .await;
        match row.expect {
            Expect::Served => {
                let body = expect_ok(row.case, answered);
                assert_eq!(
                    text(&body, "MonitoringRoleArn"),
                    arn,
                    "case {:?}: the accepted modification must report the role it monitors \
                     under, got {body}",
                    row.case
                );
                expected = (Some(COLLECTING_INTERVAL.to_string()), Some(arn.clone()));
            }
            Expect::Refused => {
                let body = expect_error(
                    row.case,
                    answered,
                    REFUSED_STATUS,
                    INVALID_PARAMETER_VALUE,
                );
                assert_eq!(
                    text(&body, "Message"),
                    MONITORING_ROLE_REFUSAL,
                    "case {:?}: expected the sentence an unusable Enhanced Monitoring \
                     configuration carries, got {body}",
                    row.case
                );
            }
        }
        let monitoring = cluster_monitoring(&router, row.case, cluster).await;
        assert_eq!(
            monitoring, expected,
            "case {:?}: expected the cluster to report the monitoring {expected:?}, got \
             {monitoring:?}",
            row.case
        );
    }
}

/// RULE, on the DB INSTANCE surface and with the collection turned OFF: the same role question
/// is asked wherever the pair is carried, so a `CreateDBInstance` and a `ModifyDBInstance`
/// naming a role whose stored trust withholds Enhanced Monitoring are refused the same way and
/// leave the instance as it was — while a `MonitoringInterval` of 0 collects nothing, so the
/// role named beside it is not resolved at all.
#[tokio::test]
async fn the_instance_surface_is_held_to_the_same_role_rule() {
    let router = emulator_with_iam();
    let table = rows();
    provision_roles(&router, &table).await;

    let refused = table
        .iter()
        .find(|row| row.expect == Expect::Refused)
        .expect("the table states a refused row");
    let served = table
        .iter()
        .find(|row| row.expect == Expect::Served && row.document.is_some())
        .expect("the table states a served row with a trust document");
    let refused_arn = role_arn(refused.role);
    let served_arn = role_arn(served.role);

    // The create: an untrusted role with the collection ON is refused and leaves no instance.
    let identifier = "emu-em-instance-refused";
    let body = expect_error(
        refused.case,
        call(
            &router,
            "CreateDBInstance",
            &[
                ("DBInstanceIdentifier", identifier),
                ("Engine", "postgres"),
                ("DBInstanceClass", "db.t3.micro"),
                ("AllocatedStorage", "20"),
                ("MonitoringInterval", COLLECTING_INTERVAL),
                ("MonitoringRoleArn", refused_arn.as_str()),
            ],
        )
        .await,
        REFUSED_STATUS,
        INVALID_PARAMETER_VALUE,
    );
    assert_eq!(
        text(&body, "Message"),
        MONITORING_ROLE_REFUSAL,
        "case {:?}: expected the sentence an unusable Enhanced Monitoring configuration \
         carries, got {body}",
        refused.case
    );
    let (status, described) = call(
        &router,
        "DescribeDBInstances",
        &[("DBInstanceIdentifier", identifier)],
    )
    .await;
    assert_eq!(
        status, NOT_FOUND_STATUS,
        "case {:?}: a refused create must leave no instance behind, got {status} {described}",
        refused.case
    );

    // The same role with the collection turned OFF collects nothing, so it is not resolved.
    let disabled = "emu-em-instance-disabled";
    let body = expect_ok(
        "an untrusted role with the collection turned off",
        call(
            &router,
            "CreateDBInstance",
            &[
                ("DBInstanceIdentifier", disabled),
                ("Engine", "postgres"),
                ("DBInstanceClass", "db.t3.micro"),
                ("AllocatedStorage", "20"),
                ("MonitoringInterval", DISABLED_INTERVAL),
                ("MonitoringRoleArn", refused_arn.as_str()),
            ],
        )
        .await,
    );
    assert_eq!(
        text(&body, "MonitoringInterval"),
        DISABLED_INTERVAL,
        "case \"an untrusted role with the collection turned off\": the instance must report \
         the interval it was created with, got {body}"
    );

    // And a role the collection can assume is served and reads back.
    let monitored = "emu-em-instance-monitored";
    expect_ok(
        served.case,
        call(
            &router,
            "CreateDBInstance",
            &[
                ("DBInstanceIdentifier", monitored),
                ("Engine", "postgres"),
                ("DBInstanceClass", "db.t3.micro"),
                ("AllocatedStorage", "20"),
                ("MonitoringInterval", COLLECTING_INTERVAL),
                ("MonitoringRoleArn", served_arn.as_str()),
            ],
        )
        .await,
    );
    poll_instance_available(&router, served.case, monitored).await;

    // The modification: the untrusted role is refused there too, and the instance keeps the
    // role it was monitored under.
    let body = expect_error(
        refused.case,
        call(
            &router,
            "ModifyDBInstance",
            &[
                ("DBInstanceIdentifier", monitored),
                ("MonitoringRoleArn", refused_arn.as_str()),
                ("ApplyImmediately", "true"),
            ],
        )
        .await,
        REFUSED_STATUS,
        INVALID_PARAMETER_VALUE,
    );
    assert_eq!(
        text(&body, "Message"),
        MONITORING_ROLE_REFUSAL,
        "case {:?}: expected the sentence an unusable Enhanced Monitoring configuration \
         carries, got {body}",
        refused.case
    );
    let described = expect_ok(
        "the instance after the refused modification",
        call(
            &router,
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", monitored)],
        )
        .await,
    );
    assert_eq!(
        text(&described, "MonitoringRoleArn"),
        served_arn,
        "case {:?}: a refused modification must leave the instance's monitoring role as it \
         was, got {described}",
        refused.case
    );
}
