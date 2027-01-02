// SPDX-License-Identifier: CC0-1.0

//! The ADX datashare sequence across three services on one engine: Amazon Redshift
//! holds the cluster and the datashares of its databases, the Redshift Data API runs
//! the SQL that creates them, and AWS Data Exchange imports one into a revision.
//!
//! RULE: a datashare created on a producer's database under the AWS Data Exchange
//! managing entity (`CREATE DATASHARE … MANAGEDBY ADX`, reported as
//! `DataShare$ManagedBy`) is shared with that entity from the moment it is created —
//! the Redshift control plane reports an association with it pending the producer's
//! authorization, and `AuthorizeDataShare(ConsumerIdentifier='ADX')` moves that
//! association to `AUTHORIZED` — while a datashare the producer never shared with it is
//! no datashare AWS Data Exchange may read. An import job reads the source its details
//! name from the service that OWNS it, so an import of datashares completes exactly when
//! that control plane reports every datashare it names as shared with AWS Data Exchange
//! and authorized, landing one `REDSHIFT_DATA_SHARE` asset per datashare; otherwise it
//! settles in `ERROR` reporting a source that cannot be found, and the revision receives
//! nothing.
//!
//! Only a cross-service suite can pin this: the datashare is created by SQL the Data API
//! runs, it is authorized through the Redshift control plane, and the import job and its
//! assets are AWS Data Exchange's. Each service's own suite covers its own half.
//!
//! The rows vary what the rule generalises over: whether the datashare was created under
//! the managing entity, whether the producer authorized the sharing, whether it exists at
//! all, and how many sources one job names. Every wait is for a CONDITION the clock owes
//! — the cluster reported available, a statement reported finished, a job reported in a
//! terminal state — polled under a generous deadline, so no case depends on how fast the
//! host runs.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{authorization, element, elements, query};

/// The Region every request of this suite is signed for.
const REGION: &str = "us-west-2";

/// The producer cluster these cases share, the database its statements run in, and the
/// database user the Data API connects as — the admin user the cluster is created with.
const PRODUCER: &str = "adx-datashare-producer";
const DATABASE: &str = "dev";
const DB_USER: &str = "sharer";

/// The node type the cluster is created with, and the `ClusterStatus` a client polls
/// `DescribeClusters` for.
const NODE_TYPE: &str = "ra3.xlplus";
const AVAILABLE: &str = "available";

/// How Amazon Redshift names AWS Data Exchange as the entity managing a datashare and as
/// the consumer its association is with: "an Amazon Web Services account ID or a keyword,
/// such as ADX" (`smithy_query(query="doc", shape="AuthorizeDataShareMessage",
/// member="ConsumerIdentifier")`).
const DATA_EXCHANGE: &str = "ADX";

/// The `DataShareAssociation$Status` values this suite reads, from the model's own
/// `DataShareStatus` enum (`smithy_query(query="shape", shape="DataShareStatus")`).
const PENDING_AUTHORIZATION: &str = "PENDING_AUTHORIZATION";
const AUTHORIZED: &str = "AUTHORIZED";

/// The terminal `Status` values a Data API statement rests in
/// (`smithy_query(query="shape", shape="StatusString")`), and the one a statement that
/// ran rests in.
const STATEMENT_TERMINAL: &[&str] = &["FINISHED", "FAILED", "ABORTED"];
const FINISHED: &str = "FINISHED";

/// The job `Type` that imports datashares, the `Details` member the model pairs it with,
/// and the `AssetType` of a data set whose revisions hold them
/// (`smithy_query(query="shape", shape="Type,RequestDetails,AssetType")`).
const IMPORT_TYPE: &str = "IMPORT_ASSETS_FROM_REDSHIFT_DATA_SHARES";
const IMPORT_MEMBER: &str = "ImportAssetsFromRedshiftDataShares";
const DATA_SHARE_ASSET_TYPE: &str = "REDSHIFT_DATA_SHARE";

/// The terminal `State` values a job cannot leave on its own — what a client's
/// wait-for-the-job loop polls for — and the two this suite's rows rest in.
/// Source: `smithy_query(query="shape", shape="State")`.
const JOB_TERMINAL: &[&str] = &["ERROR", "COMPLETED", "CANCELLED", "TIMED_OUT"];
const COMPLETED: &str = "COMPLETED";
const ERROR: &str = "ERROR";

/// The modelled `Code` and the sentence a job error about a source that is not there
/// carries — this suite's own statement of both.
const RESOURCE_NOT_FOUND_EXCEPTION: &str = "RESOURCE_NOT_FOUND_EXCEPTION";
const SOURCE_NOT_FOUND_MESSAGE: &str =
    "Resource not found. Unable to find source Amazon Redshift datashare.";

/// How long a poll loop waits for a condition the clock owes, and the gap between two
/// looks. The deadline is far past every span this emulator owes, so a loaded host does
/// not fail a case the clock would have settled.
const POLL_BUDGET: Duration = Duration::from_secs(120);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The three services this rule spans, over ONE engine — what the assembled emulator
/// does.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_redshift_redshiftserviceversion20121201::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_redshiftdata_redshiftdata::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_dataexchange_dataexchange::EmulatedService::new(Arc::clone(&engine)),
    );
    router
}

/// One Amazon Redshift call over its awsQuery wire, answered with its status and body.
async fn redshift(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    query(router, "redshift", REGION, "2012-12-01", action, members).await
}

/// One JSON request of the service `signing_name`, answered with its status and parsed
/// body. `target` is the `x-amz-target` of an awsJson service; a restJson1 service is
/// addressed by `method` and `path` instead.
async fn json_dispatch(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    path: &str,
    target: Option<&str>,
    body: Option<&Value>,
) -> (u16, Value) {
    let credential = authorization(signing_name, REGION);
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let mut request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", &host)
        .header("authorization", credential);
    if let Some(target) = target {
        request = request
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", target);
    } else if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("a serializable request body"))
    });
    let response = router
        .dispatch(request.body(payload).expect("a well-formed request"))
        .await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// One Redshift Data API call that has to be accepted.
async fn data_api(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let (status, parsed) = json_dispatch(
        router,
        "redshift-data",
        "POST",
        "/",
        Some(&format!("RedshiftData.{operation}")),
        Some(body),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must be accepted, got {status} with {parsed}"
    );
    parsed
}

/// One AWS Data Exchange call, answered with its status and parsed body.
async fn dataexchange(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    json_dispatch(router, "dataexchange", method, path, None, body).await
}

/// One AWS Data Exchange call that has to be accepted.
async fn dataexchange_ok(
    router: &MultiServiceRouter,
    case: &str,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Value {
    let (status, parsed) = dataexchange(router, method, path, body).await;
    assert!(
        (200..300).contains(&status),
        "case {case:?}: {method} {path} must be accepted, got {status} with {parsed}"
    );
    parsed
}

/// The ARN of the datashare `name` produced by the namespace `namespace_arn`, built from
/// the namespace the control plane published exactly as a client builds it.
fn data_share_arn(namespace_arn: &str, name: &str) -> String {
    format!(
        "{}/{name}",
        namespace_arn.replace(":namespace:", ":datashare:")
    )
}

/// Create the producer cluster and poll `DescribeClusters` until it is available —
/// the documented way a client waits for a new cluster — answering its namespace ARN.
async fn producer_cluster(router: &MultiServiceRouter) -> String {
    let (status, body) = redshift(
        router,
        "CreateCluster",
        &[
            ("ClusterIdentifier", PRODUCER),
            ("NodeType", NODE_TYPE),
            ("MasterUsername", DB_USER),
            ("MasterUserPassword", "Probe-Passw0rd"),
            ("DBName", DATABASE),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case bring-up: CreateCluster must be accepted, got {status} with {body}"
    );

    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let (status, body) = redshift(
            router,
            "DescribeClusters",
            &[("ClusterIdentifier", PRODUCER)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case bring-up: DescribeClusters must be accepted, got {status} with {body}"
        );
        if element(&body, "ClusterStatus") == AVAILABLE {
            return element(&body, "ClusterNamespaceArn");
        }
        assert!(
            Instant::now() < deadline,
            "case bring-up: the cluster never reported {AVAILABLE} to a polling client; last \
             answer {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Run `sql` on the producer through the Data API and poll `DescribeStatement` until it
/// rests in a terminal status, which must be `FINISHED`.
async fn run_sql(router: &MultiServiceRouter, case: &str, sql: &str) {
    let submitted = data_api(
        router,
        case,
        "ExecuteStatement",
        &json!({
            "ClusterIdentifier": PRODUCER,
            "Database": DATABASE,
            "DbUser": DB_USER,
            "Sql": sql,
        }),
    )
    .await;
    let id = submitted["Id"].as_str().unwrap_or_default().to_string();
    assert!(
        !id.is_empty(),
        "case {case:?}: ExecuteStatement must answer the statement's Id, got {submitted}"
    );
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let described = data_api(router, case, "DescribeStatement", &json!({ "Id": id })).await;
        let status = described["Status"].as_str().unwrap_or_default().to_string();
        if STATEMENT_TERMINAL.contains(&status.as_str()) {
            assert_eq!(
                status, FINISHED,
                "case {case:?}: {sql:?} expected {FINISHED}, got {described}"
            );
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {sql:?} never reached a terminal status, last {status:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `(ConsumerIdentifier, Status)` pairs the datashare `data_share_arn` carries, as
/// `DescribeDataShares` reports them — beside the status that read was served, because a
/// datashare the producer has shared with nobody is no datashare of the account and its
/// ARN resolves to nothing.
async fn associations(
    router: &MultiServiceRouter,
    case: &str,
    data_share_arn: &str,
) -> (u16, Vec<(String, String)>) {
    let (status, body) = redshift(
        router,
        "DescribeDataShares",
        &[("DataShareArn", data_share_arn)],
    )
    .await;
    assert!(
        status == 200 || status == 400,
        "case {case:?}: DescribeDataShares must be answered, got {status} with {body}"
    );
    let reported = elements(&body, "ConsumerIdentifier")
        .into_iter()
        .zip(elements(&body, "Status"))
        .collect();
    (status, reported)
}

/// A data set holding datashares with one revision on it — a fresh pair per case, so one
/// case's assets are never another's.
async fn data_set_with_revision(router: &MultiServiceRouter, case: &str) -> (String, String) {
    let data_set = dataexchange_ok(
        router,
        case,
        "POST",
        "/v1/data-sets",
        Some(&json!({
            "AssetType": DATA_SHARE_ASSET_TYPE,
            "Description": "for a datashare import",
            "Name": format!("adx-datashare-import-{case}"),
        })),
    )
    .await;
    let data_set_id = id_of(case, &data_set, "CreateDataSet");
    let revision = dataexchange_ok(
        router,
        case,
        "POST",
        &format!("/v1/data-sets/{data_set_id}/revisions"),
        Some(&json!({ "Comment": "for a datashare import" })),
    )
    .await;
    (data_set_id, id_of(case, &revision, "CreateRevision"))
}

/// The `Id` one answer carries.
fn id_of(case: &str, answer: &Value, operation: &str) -> String {
    answer["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: {operation} must answer an Id, got {answer:?}"))
        .to_string()
}

/// Create the import job over `details`, start it, and poll `GetJob` until the clock has
/// settled it — answering the job as that read then reports it.
async fn settled_import(router: &MultiServiceRouter, case: &str, details: Value) -> Value {
    let created = dataexchange_ok(
        router,
        case,
        "POST",
        "/v1/jobs",
        Some(&json!({ "Type": IMPORT_TYPE, "Details": { IMPORT_MEMBER: details } })),
    )
    .await;
    let job_id = id_of(case, &created, "CreateJob");
    dataexchange_ok(router, case, "PATCH", &format!("/v1/jobs/{job_id}"), None).await;

    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let job = dataexchange_ok(router, case, "GET", &format!("/v1/jobs/{job_id}"), None).await;
        let state = job["State"].as_str().unwrap_or_default().to_string();
        if JOB_TERMINAL.contains(&state.as_str()) {
            return job;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the import job never reached a terminal State, last {state:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The assets of one revision, by their `Name`, as `ListRevisionAssets` reports them.
async fn listed_assets(
    router: &MultiServiceRouter,
    case: &str,
    data_set_id: &str,
    revision_id: &str,
) -> BTreeMap<String, Value> {
    let listed = dataexchange_ok(
        router,
        case,
        "GET",
        &format!("/v1/data-sets/{data_set_id}/revisions/{revision_id}/assets"),
        None,
    )
    .await;
    listed["Assets"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|asset| {
            (
                asset["Name"].as_str().unwrap_or_default().to_string(),
                asset,
            )
        })
        .collect()
}

/// One datashare a row has the producer create, and whether the producer authorizes the
/// sharing with AWS Data Exchange.
struct Prepared {
    /// The datashare's own name, which its ARN ends with.
    name: &'static str,
    /// The `CREATE DATASHARE` that creates it, as the producer writes it.
    create: &'static str,
    /// Whether that statement created it under the AWS Data Exchange managing entity,
    /// which is what makes it a datashare of the account shared with that entity.
    managed: bool,
    /// Whether the row calls `AuthorizeDataShare(ConsumerIdentifier='ADX')` for it, which
    /// it may only do for a share created under that managing entity.
    authorize: bool,
}

/// One row: the datashares the producer creates, the ones the job names, and whether the
/// import can be carried out.
struct Row {
    /// What this row varies, named in every assertion.
    case: &'static str,
    prepared: &'static [Prepared],
    /// The datashare names the job's `AssetSources` name, in that order.
    sources: &'static [&'static str],
    /// Whether the import completes, which it does exactly when every source is a
    /// datashare shared with AWS Data Exchange and authorized.
    completes: bool,
}

#[tokio::test]
async fn an_adx_datashare_is_authorized_and_imported_into_a_revision() {
    let rows: &[Row] = &[
        Row {
            case: "a share created MANAGEDBY ADX and authorized to it",
            prepared: &[Prepared {
                name: "importready",
                create: "CREATE DATASHARE importready MANAGEDBY ADX",
                managed: true,
                authorize: true,
            }],
            sources: &["importready"],
            completes: true,
        },
        Row {
            case: "two shares created MANAGEDBY ADX and both authorized",
            prepared: &[
                Prepared {
                    name: "firstready",
                    create: "CREATE DATASHARE firstready MANAGEDBY ADX",
                    managed: true,
                    authorize: true,
                },
                Prepared {
                    name: "secondready",
                    create: "CREATE DATASHARE secondready MANAGEDBY ADX",
                    managed: true,
                    authorize: true,
                },
            ],
            sources: &["firstready", "secondready"],
            completes: true,
        },
        Row {
            case: "a share created MANAGEDBY ADX the producer has not authorized",
            prepared: &[Prepared {
                name: "pendingshare",
                create: "CREATE DATASHARE pendingshare MANAGEDBY ADX",
                managed: true,
                authorize: false,
            }],
            sources: &["pendingshare"],
            completes: false,
        },
        Row {
            case: "a share created under no managing entity",
            prepared: &[Prepared {
                name: "plainshare",
                create: "CREATE DATASHARE plainshare",
                managed: false,
                authorize: false,
            }],
            sources: &["plainshare"],
            completes: false,
        },
        Row {
            case: "a datashare the producer never created",
            prepared: &[],
            sources: &["absentshare"],
            completes: false,
        },
        Row {
            case: "two sources of which only one is authorized",
            prepared: &[Prepared {
                name: "halfready",
                create: "CREATE DATASHARE halfready MANAGEDBY ADX",
                managed: true,
                authorize: true,
            }],
            sources: &["halfready", "otherabsentshare"],
            completes: false,
        },
    ];

    let router = emulator();
    let namespace = producer_cluster(&router).await;
    assert!(
        namespace.contains(":namespace:"),
        "case bring-up: expected the cluster's namespace ARN, got {namespace:?}"
    );

    for row in rows {
        let case = row.case;
        for share in row.prepared {
            run_sql(&router, case, share.create).await;
            let arn = data_share_arn(&namespace, share.name);
            let (status, created) = associations(&router, case, &arn).await;
            if !share.managed {
                // A share its producer has shared with nobody is no datashare of the
                // account: the control plane resolves its ARN to nothing.
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected {} to be no datashare of the account, got \
                     {created:?}",
                    share.name
                );
                continue;
            }
            // A share created under the managing entity is shared with it from the
            // moment it is created, waiting for the producer's authorization.
            assert_eq!(
                (status, created.clone()),
                (
                    200,
                    vec![(
                        DATA_EXCHANGE.to_string(),
                        PENDING_AUTHORIZATION.to_string()
                    )]
                ),
                "case {case:?}: expected {} to be shared with {DATA_EXCHANGE} pending \
                 authorization, got {created:?}",
                share.name
            );
            if !share.authorize {
                continue;
            }
            let (status, body) = redshift(
                &router,
                "AuthorizeDataShare",
                &[
                    ("DataShareArn", arn.as_str()),
                    ("ConsumerIdentifier", DATA_EXCHANGE),
                ],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: AuthorizeDataShare on {} must be accepted, got {status} \
                 with {body}",
                share.name
            );
            let (status, settled) = associations(&router, case, &arn).await;
            assert_eq!(
                (status, settled.clone()),
                (
                    200,
                    vec![(DATA_EXCHANGE.to_string(), AUTHORIZED.to_string())]
                ),
                "case {case:?}: expected {}'s sharing to read {AUTHORIZED}, got {settled:?}",
                share.name
            );
        }

        let (data_set_id, revision_id) = data_set_with_revision(&router, case).await;
        let sources: Vec<Value> = row
            .sources
            .iter()
            .map(|name| json!({ "DataShareArn": data_share_arn(&namespace, name) }))
            .collect();
        let settled = settled_import(
            &router,
            case,
            json!({
                "AssetSources": sources,
                "DataSetId": data_set_id,
                "RevisionId": revision_id,
            }),
        )
        .await;
        let assets = listed_assets(&router, case, &data_set_id, &revision_id).await;

        if !row.completes {
            assert_eq!(
                settled["State"].as_str(),
                Some(ERROR),
                "case {case:?}: expected an import whose source is not authorized to AWS Data \
                 Exchange to settle in {ERROR}, got {settled}"
            );
            let errors = settled["Errors"].as_array().cloned().unwrap_or_default();
            assert_eq!(
                errors.len(),
                1,
                "case {case:?}: expected one job error, got {settled}"
            );
            assert_eq!(
                errors[0]["Code"].as_str(),
                Some(RESOURCE_NOT_FOUND_EXCEPTION),
                "case {case:?}: expected the modelled not-found Code, got {}",
                errors[0]
            );
            assert_eq!(
                errors[0]["Message"].as_str(),
                Some(SOURCE_NOT_FOUND_MESSAGE),
                "case {case:?}: expected the sentence of a source that cannot be found, got {}",
                errors[0]
            );
            assert!(
                assets.is_empty(),
                "case {case:?}: expected a failed import to leave the revision empty, got \
                 {assets:?}"
            );
            continue;
        }

        assert_eq!(
            settled["State"].as_str(),
            Some(COMPLETED),
            "case {case:?}: expected an import of authorized datashares to reach {COMPLETED}, \
             got {settled}"
        );
        assert_eq!(
            assets.len(),
            row.sources.len(),
            "case {case:?}: expected one asset per datashare, got {assets:?}"
        );
        for name in row.sources {
            let asset = assets.get(*name).unwrap_or_else(|| {
                panic!("case {case:?}: expected an asset named by the datashare {name:?}, got {assets:?}")
            });
            assert_eq!(
                asset["AssetType"].as_str(),
                Some(DATA_SHARE_ASSET_TYPE),
                "case {case:?}: expected the asset to carry its data set's AssetType, got {asset}"
            );
            assert_eq!(
                asset["AssetDetails"]["RedshiftDataShareAsset"]["Arn"].as_str(),
                Some(data_share_arn(&namespace, name).as_str()),
                "case {case:?}: expected the asset to record the datashare it IS, got {asset}"
            );
        }
    }
}
