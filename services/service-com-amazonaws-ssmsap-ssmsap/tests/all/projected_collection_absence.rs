// SPDX-License-Identifier: CC0-1.0

//! What a projected record reports for a collection member it holds NOTHING for.
//!
//! RULE under test: every collection member of a record this service projects is optional
//! in the model (`smithy_query(query="shape", shape="Application")` — no member of
//! `Application` is `@required` and none carries a default), so a record that holds nothing
//! for such a member reports it ABSENT rather than as an empty list or map, and reports
//! exactly the entries it holds when it holds any. That is what lets a client tell "nothing
//! is recorded for this" from "recorded as empty", and it holds for every projected
//! collection alike: `Application$Components` and `Application$AssociatedApplicationArns`,
//! `Component$Databases`, `Database$Credentials`, `Database$ConnectedComponentArns` and
//! `Operation$Properties`.
//!
//! Every case goes through the real router (the harness
//! `tests/all/application_lifecycle.rs` owns, with the owner of the Amazon EC2 instances
//! mounted beside this service for the row whose discovery has to fail —
//! `tests/all/ec2_instance_shutdown.rs` owns that one), so the restJson1 routing, the
//! boundary constraint walk, the handler and the response serialization all run exactly as
//! they do in the emulator binary. Nothing reaches into `crate::state`: what a record holds
//! is only believed when a later read reports it back.
//!
//! The rows span what the rule generalises over: which projected member is read, how many
//! entries the record holds for it (none, one, several), the entry's own shape (a list of
//! ids, a list of structures, a map), the application type, and the reason a record holds
//! nothing — a discovery still running, a discovery that FAILED, and a discovery that
//! completed and produced nothing.

use std::time::Instant;

use serde_json::{json, Map, Value};

use crate::application_lifecycle::{settle, valid_registration, Emulator, Reply, REGION};
use crate::ec2_instance_shutdown::{
    registration, Emulator as WithEc2, POLL_INTERVAL, SETTLE_BUDGET, UNHELD_INSTANCE,
};
use crate::list_databases::{expected_arn, read_database};

/// The Amazon EC2 instance a registration of this suite names, in the 17-character form
/// the modelled `InstanceId` admits — the same instance the shared registration builder
/// names.
const INSTANCE: &str = "i-0123456789abcdef0";

/// The `ComponentType` `ComponentInfo$ComponentType` accepts for a declared component, so
/// the declarations of one registration are told apart by the SAP system they belong to.
const DECLARED_TYPE: &str = "WD";

/// The ARN the component `component_id` of `application_id` carries: a sub-resource ARN
/// naming both ids, as a database's does.
fn component_arn(application_id: &str, component_id: &str) -> String {
    format!(
        "arn:aws:ssm-sap:{REGION}:{}:component/{application_id}/{component_id}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// One registration, and the components its discovery must produce for it.
struct Row {
    /// How an assertion names the row.
    name: &'static str,
    application_id: &'static str,
    /// An `ApplicationType` value the registration carries.
    application_type: &'static str,
    /// Whether the registration names the System ID of an SAP system of its own, which is
    /// what gives the application its SAP HANA component.
    names_a_system: bool,
    /// The `Sid` of each declared `ComponentsInfo` entry.
    declared: &'static [&'static str],
    /// The `ComponentId`s the discovery must produce, sorted; empty for a registration
    /// whose completed discovery produces none at all.
    discovered: &'static [&'static str],
}

/// The rows: 0, 1, 2 and 4 components held, over both application types, including one
/// application whose discovery completes holding no component whatsoever.
const ROWS: &[Row] = &[
    Row {
        name: "a HANA registration declaring nothing, whose own SAP system is discovered",
        application_id: "absent-collections-one",
        application_type: "HANA",
        names_a_system: true,
        declared: &[],
        discovered: &["HDB-HANA"],
    },
    Row {
        name: "a HANA registration declaring one component beside its own SAP system",
        application_id: "absent-collections-two",
        application_type: "HANA",
        names_a_system: true,
        declared: &["WD1"],
        discovered: &["HDB-HANA", "WD1-WD"],
    },
    Row {
        name: "a HANA registration declaring three components beside its own SAP system",
        application_id: "absent-collections-four",
        application_type: "HANA",
        names_a_system: true,
        declared: &["AB1", "AS1", "DI1"],
        discovered: &["AB1-WD", "AS1-WD", "DI1-WD", "HDB-HANA"],
    },
    Row {
        name: "an ABAP registration naming no SAP system of its own, so discovery produces \
               no component at all",
        application_id: "absent-collections-none",
        application_type: "SAP_ABAP",
        names_a_system: false,
        declared: &[],
        discovered: &[],
    },
];

impl Row {
    /// The `RegisterApplication` body this row sends.
    fn request(&self) -> Value {
        let mut body: Map<String, Value> =
            valid_registration(self.application_id, self.application_type)
                .as_object()
                .cloned()
                .expect("a registration body is a JSON object");
        if !self.names_a_system {
            body.remove("Sid");
            // An application that runs on the SAP HANA database of another registration
            // names that database instead of carrying an SAP system of its own.
            body.insert(
                "DatabaseArn".into(),
                json!(expected_arn(self.application_id, "HDB")),
            );
        }
        if !self.declared.is_empty() {
            body.insert(
                "ComponentsInfo".into(),
                Value::Array(
                    self.declared
                        .iter()
                        .map(|sid| {
                            json!({
                                "ComponentType": DECLARED_TYPE,
                                "Sid": sid,
                                "Ec2InstanceId": INSTANCE,
                            })
                        })
                        .collect(),
                ),
            );
        }
        Value::Object(body)
    }
}

/// One projected collection member, as a reply reported it, beside what the record holds
/// for it.
struct Projection<'a> {
    /// How an assertion names the row: the member and the record it was read out of.
    case: String,
    /// The member as the body carried it, with JSON `null` read as absent the way an
    /// omitted optional member is.
    reported: Option<&'a Value>,
    /// The entries the record holds for it, sorted; empty when it holds nothing.
    held: Vec<String>,
}

/// The entries a reported collection carries, sorted: the ids of a list of ids, the
/// `DatabaseName` of a list of credentials, or the keys of a map.
fn entries(reported: Option<&Value>) -> Vec<String> {
    let mut rendered: Vec<String> = match reported {
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| match item {
                Value::String(text) => text.clone(),
                other => other
                    .get("DatabaseName")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            })
            .collect(),
        Some(Value::Object(map)) => map.keys().cloned().collect(),
        _ => Vec::new(),
    };
    rendered.sort();
    rendered
}

/// Assert the rule on `projection`: a member the record holds nothing for is absent, and
/// one it holds entries for carries exactly those entries.
fn assert_rule(projection: &Projection<'_>) {
    let Projection {
        case,
        reported,
        held,
    } = projection;
    if held.is_empty() {
        assert!(
            reported.is_none(),
            "case {case:?}: a record that holds nothing for a projected collection must \
             report the member absent, got {reported:?}"
        );
        return;
    }
    let rendered = entries(*reported);
    assert_eq!(
        &rendered, held,
        "case {case:?}: expected the entries the record holds, got {reported:?}"
    );
    assert!(
        reported.is_some_and(|value| match value {
            Value::Array(items) => !items.is_empty(),
            Value::Object(map) => !map.is_empty(),
            _ => false,
        }),
        "case {case:?}: a record that holds entries must report them, got {reported:?}"
    );
}

/// `GetApplication` for `application_id`, required to be served.
async fn get_application(emulator: &Emulator, case: &str, application_id: &str) -> Reply {
    let reply = emulator
        .send("/get-application", json!({"ApplicationId": application_id}))
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from GetApplication, got {reply:?}"
    );
    reply
}

/// A member of the response body's `Component`, treating JSON `null` as absent the way an
/// omitted optional member is.
fn component<'a>(reply: &'a Reply, name: &str) -> Option<&'a Value> {
    reply
        .member("Component")
        .and_then(|value| value.get(name))
        .filter(|value| !value.is_null())
}

/// The same for the response body's `Database`.
fn database<'a>(reply: &'a Reply, name: &str) -> Option<&'a Value> {
    reply
        .member("Database")
        .and_then(|value| value.get(name))
        .filter(|value| !value.is_null())
}

/// `GetComponent` for one component of `application_id`, required to be served.
async fn get_component(
    emulator: &Emulator,
    case: &str,
    application_id: &str,
    component_id: &str,
) -> Reply {
    let reply = emulator
        .send(
            "/get-component",
            json!({"ApplicationId": application_id, "ComponentId": component_id}),
        )
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from GetComponent, got {reply:?}"
    );
    reply
}

/// `GetOperation` for `operation_id`, required to be served.
async fn get_operation(emulator: &Emulator, case: &str, operation_id: &str) -> Reply {
    let reply = emulator
        .send("/get-operation", json!({"OperationId": operation_id}))
        .await;
    assert_eq!(
        reply.status, 200,
        "case {case:?}: expected 200 from GetOperation, got {reply:?}"
    );
    reply
}

/// RULE: `Application$Components` reports the components the application HOLDS, so it is
/// absent for every application the service has discovered none for — one whose
/// registration is still running as much as one whose completed discovery produced none —
/// and carries exactly the discovered ids once there are any. The sibling collection of the
/// same projection, `AssociatedApplicationArns`, is absent on the same terms.
#[tokio::test]
async fn an_applications_projected_collections_are_absent_while_it_holds_nothing_for_them() {
    for row in ROWS {
        let emulator = Emulator::new();
        let registered = emulator
            .send("/register-application", row.request())
            .await;
        assert_eq!(
            registered.status, 200,
            "case {:?}: expected 200 from RegisterApplication, got {registered:?}",
            row.name
        );
        assert_eq!(
            registered.app_str("DiscoveryStatus"),
            "REGISTERING",
            "case {:?}: discovery runs while the registration does, got {registered:?}",
            row.name
        );

        // While the registration runs, the application holds no component at all — and it
        // is associated with no other application in this Region either.
        for (member, record) in [
            ("Components", "the RegisterApplication reply"),
            ("AssociatedApplicationArns", "the RegisterApplication reply"),
        ] {
            assert_rule(&Projection {
                case: format!("{}: {member} of {record}", row.name),
                reported: registered.app(member),
                held: Vec::new(),
            });
        }
        // Polling during the discovery window is what a client waiting for it does, and it
        // must not change the answer.
        for poll in 0..2 {
            let during = get_application(&emulator, row.name, row.application_id).await;
            assert_rule(&Projection {
                case: format!("{}: Components during the discovery window, poll {poll}", row.name),
                reported: during.app("Components"),
                held: Vec::new(),
            });
        }

        // The discovery the clock owes the registration completes.
        settle().await;

        let after = get_application(&emulator, row.name, row.application_id).await;
        assert_rule(&Projection {
            case: format!("{}: Components once discovery completed", row.name),
            reported: after.app("Components"),
            held: row.discovered.iter().map(|id| (*id).to_string()).collect(),
        });
        assert_rule(&Projection {
            case: format!("{}: AssociatedApplicationArns once discovery completed", row.name),
            reported: after.app("AssociatedApplicationArns"),
            held: Vec::new(),
        });
    }
}

/// RULE: the rule is about what the record HOLDS, not about how it came to hold nothing —
/// so an application whose discovery FAILED, which has no component at all, reports
/// `Components` absent exactly as one still discovering does.
#[tokio::test]
async fn a_failed_registration_reports_no_components_member() {
    let case = "a registration whose discovery the owner of the instance refused";
    let emulator = WithEc2::new();
    let application_id = "absent-collections-failed";

    let registered = emulator
        .reply(
            "/register-application",
            registration(application_id, UNHELD_INSTANCE, &[]),
        )
        .await;
    assert_eq!(
        registered.status, 200,
        "case {case:?}: expected 200 from RegisterApplication, got {registered:?}"
    );
    assert_rule(&Projection {
        case: format!("{case}: Components of the RegisterApplication reply"),
        reported: registered.app("Components"),
        held: Vec::new(),
    });

    // Wait for the outcome the clock owes the registration, polling for the CONDITION.
    let deadline = Instant::now() + SETTLE_BUDGET;
    let failed = loop {
        let reply = emulator
            .reply("/get-application", json!({"ApplicationId": application_id}))
            .await;
        assert_eq!(
            reply.status, 200,
            "case {case:?}: expected 200 from GetApplication, got {reply:?}"
        );
        if reply.app_str("DiscoveryStatus") == "REGISTRATION_FAILED" {
            break reply;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the registration never settled as failed, last read {reply:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };
    assert_eq!(
        failed.app_str("Status"),
        "FAILED",
        "case {case:?}: a registration whose discovery failed settles FAILED, got {failed:?}"
    );
    assert_rule(&Projection {
        case: format!("{case}: Components of a failed registration"),
        reported: failed.app("Components"),
        held: Vec::new(),
    });

    // And it stays absent: a second read of the same record reports the same thing.
    let again = emulator
        .reply("/get-application", json!({"ApplicationId": application_id}))
        .await;
    assert_rule(&Projection {
        case: format!("{case}: Components read a second time"),
        reported: again.app("Components"),
        held: Vec::new(),
    });
}

/// RULE: the same rule governs every OTHER collection this crate projects, whatever the
/// shape of its entries: a component's databases, a database's credentials and connected
/// components, and an operation record's properties are absent for a record that holds
/// none and carry exactly what the record holds otherwise.
#[tokio::test]
async fn every_projected_collection_member_follows_the_same_rule() {
    let emulator = Emulator::new();

    // An application with an SAP HANA database of its own, one declared component that has
    // no database, and the operation record its registration filed.
    let hana = &ROWS[1];
    let registered = emulator.send("/register-application", hana.request()).await;
    assert_eq!(
        registered.status, 200,
        "case {:?}: expected 200 from RegisterApplication, got {registered:?}",
        hana.name
    );
    let registration_operation = registered
        .member("OperationId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    // An application that names another registration's HANA database instead of carrying
    // an SAP system of its own: its database has no credential and no component.
    let abap = &ROWS[3];
    let registered_abap = emulator.send("/register-application", abap.request()).await;
    assert_eq!(
        registered_abap.status, 200,
        "case {:?}: expected 200 from RegisterApplication, got {registered_abap:?}",
        abap.name
    );
    settle().await;

    // An operation record that carries no parameter beyond the resource it names: a start
    // is asked for by `ApplicationId` alone.
    let started = emulator
        .send(
            "/start-application",
            json!({"ApplicationId": hana.application_id}),
        )
        .await;
    assert_eq!(
        started.status, 200,
        "case {:?}: expected 200 from StartApplication, got {started:?}",
        hana.name
    );
    let start_operation = started
        .member("OperationId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    let hana_component =
        get_component(&emulator, hana.name, hana.application_id, "HDB-HANA").await;
    let declared_component =
        get_component(&emulator, hana.name, hana.application_id, "WD1-WD").await;
    let hana_database = read_database(&emulator, hana.application_id, "HDB").await;
    assert_eq!(
        hana_database.status, 200,
        "case {:?}: expected 200 from GetDatabase, got {hana_database:?}",
        hana.name
    );
    let abap_database = read_database(&emulator, abap.application_id, "HDB").await;
    assert_eq!(
        abap_database.status, 200,
        "case {:?}: expected 200 from GetDatabase, got {abap_database:?}",
        abap.name
    );
    let registration_record =
        get_operation(&emulator, hana.name, &registration_operation).await;
    let start_record = get_operation(&emulator, hana.name, &start_operation).await;

    // The rows: one projected collection each, every entry shape the crate projects (a
    // list of ids, a list of structures, a map), held and unheld.
    let rows = [
        Projection {
            case: "Component$Databases of the component the HANA database belongs to".into(),
            reported: component(&hana_component, "Databases"),
            held: ::std::vec!["HDB".to_string()],
        },
        Projection {
            case: "Component$Databases of a declared component with no database".into(),
            reported: component(&declared_component, "Databases"),
            held: Vec::new(),
        },
        Projection {
            case: "Database$Credentials of a database a credential names".into(),
            reported: database(&hana_database, "Credentials"),
            held: ::std::vec!["HDB".to_string()],
        },
        Projection {
            case: "Database$Credentials of a database no credential names".into(),
            reported: database(&abap_database, "Credentials"),
            held: Vec::new(),
        },
        Projection {
            case: "Database$ConnectedComponentArns of a database that belongs to a component"
                .into(),
            reported: database(&hana_database, "ConnectedComponentArns"),
            held: ::std::vec![component_arn(hana.application_id, "HDB-HANA")],
        },
        Projection {
            case: "Database$ConnectedComponentArns of a database that belongs to none".into(),
            reported: database(&abap_database, "ConnectedComponentArns"),
            held: Vec::new(),
        },
        Projection {
            case: "Operation$Properties of a record whose call carried parameters".into(),
            reported: registration_record.op("Properties"),
            held: ::std::vec![
                "ApplicationType".to_string(),
                "ComponentsInfo".to_string(),
                "Credentials".to_string(),
                "Instances".to_string(),
                "SapInstanceNumber".to_string(),
                "Sid".to_string(),
            ],
        },
        Projection {
            case: "Operation$Properties of a record whose call carried none".into(),
            reported: start_record.op("Properties"),
            held: Vec::new(),
        },
    ];
    for row in &rows {
        assert_rule(row);
    }

    // A read reports what the record holds without changing it: the same reads answer the
    // same way a moment later, with no collection having appeared as empty in between.
    let again = read_database(&emulator, abap.application_id, "HDB").await;
    assert_rule(&Projection {
        case: "Database$Credentials read a second time".into(),
        reported: database(&again, "Credentials"),
        held: Vec::new(),
    });

    // The application whose completed discovery produced no component at all reports its
    // own projected collection absent, read through the same body.
    let abap_read = get_application(&emulator, abap.name, abap.application_id).await;
    assert_rule(&Projection {
        case: "Application$Components of an application whose discovery produced none".into(),
        reported: abap_read.app("Components"),
        held: Vec::new(),
    });
}
