// SPDX-License-Identifier: CC0-1.0

//! The STAGE RESPONSE CACHE where the backend the held answer came from, and the front stage the
//! client calls, are addressed the way a client ON THE MACHINE THIS EMULATOR RUNS ON addresses
//! them: the emulator's own endpoint, with the api named in the PATH.
//!
//! RULE: a method whose stage settings enable caching, on a cluster that is up, is answered from
//! the entry the cluster holds rather than by performing its integration again ("Specifies whether
//! responses should be cached and returned for requests. A cache cluster must be enabled on the
//! stage for responses to be cached", `MethodSetting$cachingEnabled`) for as long as that entry is
//! held ("Specifies the time to live (TTL), in seconds, for cached responses",
//! `MethodSetting$cacheTtlInSeconds`), and `FlushStageCache` drops it — whichever ADDRESS names the
//! stage that filled the entry and the stage that serves it, since an address is how a request
//! reaches a stage and not part of what the stage caches.
//!
//! The sibling `proxy_fronted_stage_cache` and `created_stage_response_cache` suites read that rule
//! with both apis addressed on the `{rest-api-id}.execute-api.{region}.amazonaws.com` host AWS
//! documents. This one reads it on the addresses a client that resolves that host NOWHERE holds
//! instead: the reserved `/_aws/execute-api/{api-id}/{stage}/{path}` prefix this data plane
//! announces, the api id as the first path segment, and the stage segment alone — the four
//! addressings `src/service/invoke.rs`'s `resolve` reads. Those are the addresses such a client
//! passes to `PutIntegration` as an `HTTP_PROXY` `uri` and calls the front stage at, so they are the
//! ones a cache entry has to survive.
//!
//! What makes the hold OBSERVABLE is a backend that answers a FRESH value per request: the backend
//! api's integration response renders `$context.requestId`, the id API Gateway names each request it
//! answers by, so two reads of the backend never carry one value. A run of front-stage responses
//! carrying the SAME value therefore did not reach that backend.
//!
//! The rows differ along what the rule generalises over: the addressing the integration's `uri`
//! names the backend stage in, the addressing the client FILLS the entry through, the addressing a
//! second client then READS that entry through, the endpoint configuration the apis are created
//! with, the time to live the settings name, and how many consecutive requests one run is. Filling
//! an entry on one addressing and reading it on another is what shows an address to be no part of
//! what the cluster holds a response under.
//!
//! Every case drives the real wire path — requests through the multi-service router into the
//! mounted service — and nothing waits a span out: every wait looks again for the CONDITION until a
//! generous deadline.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::execute_api_data_plane::{
    integration_response, invoke_on_host, json_template, method_response, put_integration,
    put_method, Invoked,
};
use crate::flush_stage_cache::flush_cache;
use crate::rest_api_lifecycle::{create_api, resource_under, string_member, Gateway};
use crate::stage_response_cache::settled_cluster;

/// How long a look-again wait keeps looking, and how long between two looks. Generous: nothing here
/// is timed, and the deadline is only what stops a test whose condition will never hold. It is far
/// below the time to live every row names, so a held answer is never one that aged out.
const WAIT: Duration = Duration::from_secs(30);
const LOOK_AGAIN: Duration = Duration::from_millis(10);

/// The region the api-host addressing names; any region is served.
const REGION: &str = "us-east-1";

/// The emulator's OWN endpoint, as a client on this machine dials it: a name that belongs to no
/// service, so what the path carries is what names the api.
const EMULATOR_ENDPOINT: &str = "localhost:9297";

/// The reserved path prefix this data plane announces an api's invoke address behind.
const DATA_PLANE_PREFIX: &str = "/_aws/execute-api";

/// The stage and the resource of the BACKEND api, and of the FRONT api.
const BACKEND_STAGE: &str = "b";
const BACKEND_PART: &str = "count";
const FRONT_STAGE: &str = "prod";
const FRONT_PART: &str = "items";

/// The member the backend renders the id of the request it answered into.
const ID_MEMBER: &str = "reqId";

/// The backend's response template: the id API Gateway named the request it answered by, which is a
/// fresh value per request.
const BACKEND_TEMPLATE: &str = r#"{"reqId":"$context.requestId"}"#;

/// One of the four addressings this data plane reads, as the URL a client holds for a stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Addressing {
    /// The api's own `{rest-api-id}.execute-api.{region}.amazonaws.com` host, whose whole path space
    /// is that one api's invoke path.
    ApiHost,
    /// The emulator's own endpoint, with the api behind the reserved prefix:
    /// `/_aws/execute-api/{api-id}/{stage}/{path}`.
    Prefixed,
    /// The emulator's own endpoint, with the api id as the FIRST path segment.
    PathStyle,
    /// The emulator's own endpoint, with the STAGE segment alone naming the api that holds it.
    StageOnly,
}

impl Addressing {
    /// The host a client dials for `api` under this addressing.
    fn host(self, api: &str) -> String {
        match self {
            Self::ApiHost => format!("{api}.execute-api.{REGION}.amazonaws.com"),
            _ => EMULATOR_ENDPOINT.to_string(),
        }
    }

    /// The path that reaches `stage`'s `part` of `api` under this addressing.
    fn path(self, api: &str, stage: &str, part: &str) -> String {
        match self {
            Self::ApiHost | Self::StageOnly => format!("/{stage}/{part}"),
            Self::Prefixed => format!("{DATA_PLANE_PREFIX}/{api}/{stage}/{part}"),
            Self::PathStyle => format!("/{api}/{stage}/{part}"),
        }
    }

    /// The whole URL, which is what an integration's `uri` carries.
    fn url(self, api: &str, stage: &str, part: &str) -> String {
        format!(
            "https://{host}{path}",
            host = self.host(api),
            path = self.path(api, stage, part)
        )
    }
}

/// The id an answered invoke carries, or `None` for an answer that carries none — a refusal, or a
/// body that is not the object the backend renders.
fn answered_id(answered: &Invoked) -> Option<String> {
    if answered.status != 200 {
        return None;
    }
    serde_json::from_str::<Value>(&answered.body)
        .ok()?
        .get(ID_MEMBER)?
        .as_str()
        .map(str::to_string)
}

/// `CreateRestApi` for `name` whose `endpoint_types` is the `endpointConfiguration` it asks for —
/// `None` for an api that names none and takes the default. The api id and its root resource id, as
/// [`create_api`] answers them.
///
/// A REGIONAL api is the one a client of an emulator stands up, and the endpoint configuration is no
/// part of what a stage caches, which is what a row naming one and a row naming none read together.
async fn api_of(gateway: &Gateway, name: &str, endpoint_types: Option<&str>) -> (String, String) {
    let Some(types) = endpoint_types else {
        return create_api(gateway, name).await;
    };
    let created = gateway
        .call(
            "POST",
            "/restapis",
            Some(json!({ "name": name, "endpointConfiguration": { "types": [types] } })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "case CreateRestApi({name:?}, {types}): expected 201, got {} with {:?}",
        created.status, created.body
    );
    let case = format!("CreateRestApi({name:?})");
    (
        string_member(&created.body, "id", &case),
        string_member(&created.body, "rootResourceId", &case),
    )
}

/// The BACKEND api: `GET /count` on a `MOCK` integration — "for testing without actually invoking
/// the backend" (`IntegrationType`) — whose integration response renders the id of the request it
/// answered, deployed to [`BACKEND_STAGE`]. As the api id.
async fn backend(gateway: &Gateway, name: &str, endpoint_types: Option<&str>) -> String {
    let (api, root) = api_of(gateway, name, endpoint_types).await;
    let resource = resource_under(gateway, &api, &root, BACKEND_PART).await;
    put_method(
        gateway,
        &api,
        &resource,
        "GET",
        json!({ "authorizationType": "NONE" }),
    )
    .await;
    put_integration(
        gateway,
        &api,
        &resource,
        "GET",
        json!({
            "type": "MOCK",
            "requestTemplates": { "application/json": "{\"statusCode\":200}" },
        }),
    )
    .await;
    method_response(gateway, &api, &resource, "GET", "200", json!({})).await;
    integration_response(
        gateway,
        &api,
        &resource,
        "GET",
        "200",
        json!({
            "selectionPattern": "",
            "responseTemplates": json_template(BACKEND_TEMPLATE),
        }),
    )
    .await;
    deployment_of(gateway, &api, &json!({ "stageName": BACKEND_STAGE })).await;
    api
}

/// `CreateDeployment` of `api` carrying `request`, asserting the modelled 201 and answering the
/// deployment id.
async fn deployment_of(gateway: &Gateway, api: &str, request: &Value) -> String {
    let created = gateway
        .call(
            "POST",
            &format!("/restapis/{api}/deployments"),
            Some(request.clone()),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "case CreateDeployment({api}): expected 201, got {} with {:?}",
        created.status, created.body
    );
    string_member(&created.body, "id", "CreateDeployment")
}

/// The FRONT api: `GET /items` on an `HTTP_PROXY` integration addressing `backend_uri`, deployed to
/// a [`FRONT_STAGE`] `CreateStage` stood up with a cache cluster, whose settings then cache that
/// method for `ttl_seconds`. As the api id.
async fn front(
    gateway: &Gateway,
    case: &str,
    name: &str,
    endpoint_types: Option<&str>,
    backend_uri: &str,
    ttl_seconds: i64,
) -> String {
    let (api, root) = api_of(gateway, name, endpoint_types).await;
    let resource = resource_under(gateway, &api, &root, FRONT_PART).await;
    put_method(
        gateway,
        &api,
        &resource,
        "GET",
        json!({ "authorizationType": "NONE" }),
    )
    .await;
    // `integrationHttpMethod` travels on the wire under the integration record's own member name
    // (`PutIntegration$integrationHttpMethod` carries `jsonName: httpMethod`), which is the verb the
    // backend is called with.
    put_integration(
        gateway,
        &api,
        &resource,
        "GET",
        json!({ "type": "HTTP_PROXY", "httpMethod": "GET", "uri": backend_uri }),
    )
    .await;
    // The deployment the stage is to serve exists first; `CreateStage` names it and asks for the
    // cluster, which is the order a client that deploys and then stands a cached stage up walks.
    let deployment = deployment_of(gateway, &api, &json!({})).await;
    let created = gateway
        .call(
            "POST",
            &format!("/restapis/{api}/stages"),
            Some(json!({
                "stageName": FRONT_STAGE,
                "deploymentId": deployment,
                "cacheClusterEnabled": true,
                "cacheClusterSize": "0.5",
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "case {case:?}: expected 201 from CreateStage, got {} with {:?}",
        created.status, created.body
    );
    let method_path = format!("/~1{FRONT_PART}/GET");
    let patched = gateway
        .call(
            "PATCH",
            &format!("/restapis/{api}/stages/{FRONT_STAGE}"),
            Some(json!({ "patchOperations": [
                {
                    "op": "replace",
                    "path": format!("{method_path}/caching/enabled"),
                    "value": "true",
                },
                {
                    "op": "replace",
                    "path": format!("{method_path}/caching/ttlInSeconds"),
                    "value": ttl_seconds.to_string(),
                },
            ]})),
        )
        .await;
    assert_eq!(
        patched.status, 200,
        "case {case:?}: expected 200 from UpdateStage, got {} with {:?}",
        patched.status, patched.body
    );
    let setting = &patched.body["methodSettings"][format!("~1{FRONT_PART}/GET")];
    assert_eq!(
        setting["cachingEnabled"],
        json!(true),
        "case {case:?}: expected the stage to report caching enabled for the method, got {setting:?}"
    );
    assert_eq!(
        setting["cacheTtlInSeconds"],
        json!(ttl_seconds),
        "case {case:?}: expected the stage to report the time to live the patch set, got {setting:?}"
    );
    settled_cluster(gateway, &api, FRONT_STAGE, case).await;
    api
}

/// Invoke the front stage at `addressing` until `run` consecutive requests all carry ONE id, and
/// answer that id.
///
/// This is what a client priming a cache observes: the first request fills the entry and the ones
/// after it are answered from it, so the run settles. A run that never settles is a stage performing
/// its integration for every request, which is what the deadline reports.
async fn settled_run(
    gateway: &Gateway,
    case: &str,
    what: &str,
    api: &str,
    addressing: Addressing,
    run: usize,
) -> String {
    let host = addressing.host(api);
    let path = addressing.path(api, FRONT_STAGE, FRONT_PART);
    let deadline = Instant::now() + WAIT;
    let mut seen: Vec<String> = Vec::new();
    loop {
        let answered = invoke_on_host(gateway, &host, "GET", &path, &[]).await;
        match answered_id(&answered) {
            Some(id) => seen.push(id),
            None => seen.clear(),
        }
        if let Some(tail) = seen.len().checked_sub(run) {
            let recent = &seen[tail..];
            if recent.iter().all(|id| id == &recent[0]) {
                return recent[0].clone();
            }
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {what} to settle on one answer for {run} consecutive requests \
             at {host}{path}, last saw {} {:?} after {} request(s)",
            answered.status,
            answered.body,
            seen.len()
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// One row: the addressing the integration's `uri` names the backend stage in, the addressing the
/// client FILLS the entry through, the addressing a second client then reads that entry through,
/// the `endpointConfiguration` both apis are created with, the time to live the settings name, and
/// how many consecutive requests one run is.
type Row = (
    &'static str,
    Addressing,
    Addressing,
    Addressing,
    Option<&'static str>,
    i64,
    usize,
);

#[tokio::test]
async fn a_cached_stage_holds_its_backends_answer_however_either_stage_is_addressed() {
    let rows: &[Row] = &[
        (
            "the backend behind the reserved prefix, the entry filled on the api's own host and \
             read behind that prefix",
            Addressing::Prefixed,
            Addressing::ApiHost,
            Addressing::Prefixed,
            Some("REGIONAL"),
            300,
            5,
        ),
        (
            "both behind the reserved prefix, as a client of this emulator holds them, read \
             path-style",
            Addressing::Prefixed,
            Addressing::Prefixed,
            Addressing::PathStyle,
            Some("REGIONAL"),
            300,
            5,
        ),
        (
            "the backend path-style by its api id, the entry filled path-style and read by the \
             stage segment alone",
            Addressing::PathStyle,
            Addressing::PathStyle,
            Addressing::StageOnly,
            Some("EDGE"),
            3_600,
            3,
        ),
        (
            "the backend by its stage segment alone, the entry filled and read on the api's own \
             host",
            Addressing::StageOnly,
            Addressing::ApiHost,
            Addressing::ApiHost,
            None,
            900,
            4,
        ),
    ];

    for (index, (case, backend_at, client_at, read_at, endpoint_types, ttl_seconds, run)) in
        rows.iter().enumerate()
    {
        // One emulator per row: the apis, the cluster and what it holds are that row's own, and the
        // stage-only addressing names one api only while one api holds that stage name.
        let gateway = Gateway::new();
        let back = backend(&gateway, &format!("backend-local-{index}"), *endpoint_types).await;

        // The control: reading the backend twice never carries one id, so an identical run at the
        // front cannot be the backend answering twice. Read on the SAME addressing the front's
        // integration names it by, so the control and the integration address one endpoint.
        let control_host = backend_at.host(&back);
        let control_path = backend_at.path(&back, BACKEND_STAGE, BACKEND_PART);
        let mut control: Vec<String> = Vec::new();
        for round in 0..2 {
            let answered =
                invoke_on_host(&gateway, &control_host, "GET", &control_path, &[]).await;
            let id = answered_id(&answered).unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected the backend stage at {control_host}{control_path} to \
                     answer an id (round {round}), got {} with {:?}",
                    answered.status, answered.body
                )
            });
            control.push(id);
        }
        assert_ne!(
            control[0], control[1],
            "case {case:?}: expected the backend stage to answer a fresh id per request, got \
             {control:?}"
        );

        let front_api = front(
            &gateway,
            case,
            &format!("front-local-{index}"),
            *endpoint_types,
            &backend_at.url(&back, BACKEND_STAGE, BACKEND_PART),
            *ttl_seconds,
        )
        .await;

        // The run of requests the cluster answers: one id, for as many consecutive requests as the
        // row asks.
        let held = settled_run(
            &gateway,
            case,
            "the front stage's cache cluster",
            &front_api,
            *client_at,
            *run,
        )
        .await;
        assert!(
            !control.contains(&held),
            "case {case:?}: expected the entry to hold an answer of its own, got the control id \
             {held:?}"
        );

        // And the entry is the STAGE's, not the address's: a request that reaches the same stage
        // through ANOTHER of this plane's addressings is answered from the entry the run filled,
        // since nothing of the address is part of what the cluster holds a response under.
        let read_host = read_at.host(&front_api);
        let read_path = read_at.path(&front_api, FRONT_STAGE, FRONT_PART);
        let read_again = invoke_on_host(&gateway, &read_host, "GET", &read_path, &[]).await;
        assert_eq!(
            answered_id(&read_again).as_deref(),
            Some(held.as_str()),
            "case {case:?}: expected the entry filled at {client_at:?} to answer a request at \
             {read_host}{read_path}, got {} with {:?}",
            read_again.status,
            read_again.body
        );

        // `FlushStageCache` "flushes a stage's cache": the entry it dropped is not served again, so
        // the stage settles on ANOTHER answer — with the entry's own time to live nowhere near
        // passing, since every row's TTL is far longer than this suite's whole deadline.
        let flushed = flush_cache(&gateway, &front_api, FRONT_STAGE).await;
        assert_eq!(
            flushed.status, 202,
            "case {case:?}: expected 202 from FlushStageCache, got {} with {:?}",
            flushed.status, flushed.body
        );
        let refreshed = settled_run(
            &gateway,
            case,
            "the front stage after the flush",
            &front_api,
            *read_at,
            *run,
        )
        .await;
        assert_ne!(
            refreshed, held,
            "case {case:?}: expected the flushed cluster to send the next request to the \
             integration, so an answer other than {held:?}"
        );
    }
}
