// SPDX-License-Identifier: CC0-1.0

//! The address Amazon ECR hands a client for a repository it holds is a REGISTRY address, and a
//! container reference composed on it is one an Amazon ECS task really pulls.
//!
//! The RULE under test: **`Repository$repositoryUri` is "the URI for the repository. You can use
//! this URI for container image `push` and `pull` operations", so every repository of a private
//! registry is reported at an authority a client can open a connection to — the `host:port` of
//! the socket this emulator serves that registry on — followed by `/` and the repository's whole
//! name as the path.
//! Two readings follow from one value: WHICH account's and WHICH Region's registry holds the
//! repository, reported beside it and distinct per registry, so two same-named repositories of
//! two Regions are two addresses, and an address a
//! client reaches, so `<repositoryUri>:<tag>` handed to Amazon ECS as a container image is a
//! reference the task's pull resolves against that registry. Neither reading depends on HOW the
//! repository came to exist: a repository created under the `ecrRepositoryPrefix` of a pull
//! through cache rule ("a way to cache images from an upstream registry source in your Amazon ECR
//! private registry", `CreatePullThroughCacheRule`) is published exactly as any other, and the
//! pull of a reference composed on it caches the upstream image into it.**
//!
//! Member and doc sources:
//! `smithy_query(query="doc",shape="Repository",member="repositoryUri")`,
//! `smithy_query(query="doc",shape="AuthorizationData",member="proxyEndpoint")` and
//! `smithy_query(query="operation",operation="CreatePullThroughCacheRule")` of
//! `services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json`.
//!
//! Three crates have to agree for that to hold, which is why the suite lives here: IAM holds the
//! execution role Amazon ECS pulls as, Amazon ECR assigns and publishes the address and performs
//! the upstream import, and Amazon ECS writes the reference a container definition carries into a
//! pull. The crate-local suites read one side each — the layout of the published value
//! (`service-com-amazonaws-ecr-amazonec2containerregistry-v20150921`:
//! `tests/all/repository_registry_uri.rs`) and what a task of a cached image reports
//! (`service-com-amazonaws-ecs-amazonec2containerservicev20141113`:
//! `tests/all/cached_image_task_runs_while_its_program_waits.rs`) — and this one reads the whole
//! walk a client makes: create, read the address back, compose a reference on it, and let the
//! pull of that reference decide.
//!
//! The rows differ along what the rule generalises over: the Region the repository is created in
//! (and so its partition and the Region label of its address), how many segments the rule's
//! `ecrRepositoryPrefix` and the path under it carry, whether the covering rule prepends an
//! `upstreamRepositoryPrefix` of its own, and which tag the reference asks for. Beside the table,
//! the first row's repository NAME is created in one more Region, which is the pair the identity
//! half of the rule is read off. The control at the end spells the same repository the way the
//! Amazon ECR User Guide spells a pull — `<account>.dkr.ecr.<region>.amazonaws.com/<name>` — and
//! must reach the same image, so the published address and the documented one name one registry.
//!
//! Every wait is for a CONDITION, looked at again until it holds or a generous deadline passes;
//! nothing here measures how fast the host runs.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

use crate::query_wire::form_encode;

/// The account this emulator mints its identities under, which is the registry id a repository of
/// its private registry is reported beside and the first label of the address it is published at.
const ACCOUNT: &str = ::engine::EMULATOR_ACCOUNT_ID;

/// The address this emulator's own API is served at for this suite. No repository is published at
/// it: a repository is published at the address of the registry that HOLDS it, which is what
/// [`assert_published_registry_uri`] holds the reported authority against.
const SERVED_BASE: &str = "https://127.0.0.1:38211";

/// The DNS zone a resolver answers with the LOOPBACK interface — the interface the core binds its
/// listeners on — which RFC 6761 reserves `localhost` and every name under it for. Spelled out
/// here rather than imported, so an address announced in another zone fails these rows.
const LOOPBACK_ZONE: &str = "localhost";

/// The upstream registry every rule below caches from: Amazon ECR Public, which that service
/// documents as reached at this URL and which serves anonymously, so no rule carries a credential.
const UPSTREAM_REGISTRY_URL: &str = "public.ecr.aws";

/// The cluster each Region's task is placed into, and the instance id of the one container
/// instance registered into it: "the EC2 launch type runs your tasks on Amazon EC2 instances
/// registered to your cluster", so a cluster with none has nowhere to place a task.
const CLUSTER: &str = "cacheduri";
const CAPACITY_INSTANCE_ID: &str = "i-0b9c8d7e6f5a40312";

/// The one container every revision below declares, and the program it is given: a task is
/// stopped as one whose essential container exited only once that container really exits, and what
/// the program does is beside the point — every row is about the reference the pull resolved.
const CONTAINER: &str = "app";
const PROGRAM: [&str; 3] = ["sh", "-c", "exit 0"];

/// `Task$lastStatus` of a task that has stopped and the `TaskStopCode` of one whose essential
/// container ran and exited. Spelled out here rather than imported from a service crate, so a
/// wrong constant in an implementation cannot make this suite pass.
const STOPPED: &str = "STOPPED";
const ESSENTIAL_CONTAINER_EXITED: &str = "EssentialContainerExited";

/// How long this suite waits for a task to reach its terminal status, and how often it looks
/// again: far above every span the emulator owes a launch, and the wait is for the CONDITION
/// rather than a fixed stretch, so a loaded machine delays a row instead of breaking it.
const DEADLINE: Duration = Duration::from_secs(120);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Amazon ECS, Amazon ECR and IAM over ONE shared engine, the way `core/router/src/lib.rs` mounts
/// every service, SERVED at [`SERVED_BASE`] — the address a caller reaches this process at, and so
/// the address every value these services announce is held against. Request authentication is off,
/// as in every other suite here; the credential scope is what routes a call and names its Region.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.set_url_base(
        EndpointUrl::parse(SERVED_BASE)
            .unwrap_or_else(|| panic!("the base URL {SERVED_BASE} must parse")),
    );
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_ecr_amazonec2containerregistry_v20150921::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 credential scope naming `service` in `region`, which is what routes the request and
/// which Region it is made in. Nothing is verified: the router above runs with request
/// authentication off, so this carries no credential.
fn authorization(service: &str, region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000"
    )
}

/// One `X-Amz-Target` RPC call in `region` against the service `signing_name` routes to, which
/// must answer HTTP 200.
async fn rpc(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    signing_name: &str,
    target_prefix: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{region}.amazonaws.com"))
        .header("authorization", authorization(signing_name, region))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed: Value = serde_json::from_slice(&payload)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&payload).into_owned()));
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {signing_name} {operation} in {region}, got \
         {status} with {parsed}"
    );
    parsed
}

/// One Amazon ECR call (`awsJson1_1`, `AmazonEC2ContainerRegistry_V20150921.<Operation>`).
async fn ecr(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    operation: &str,
    body: &Value,
) -> Value {
    rpc(
        router,
        case,
        region,
        "ecr",
        "AmazonEC2ContainerRegistry_V20150921",
        operation,
        body,
    )
    .await
}

/// One Amazon ECS call (`awsJson1_1`, `AmazonEC2ContainerServiceV20141113.<Operation>`).
async fn ecs(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    operation: &str,
    body: &Value,
) -> Value {
    rpc(
        router,
        case,
        region,
        "ecs",
        "AmazonEC2ContainerServiceV20141113",
        operation,
        body,
    )
    .await
}

/// One IAM call: a query-protocol service, so `POST /` with its parameters form-encoded.
async fn iam(router: &MultiServiceRouter, case: &str, action: &str, parameters: &[(&str, &str)]) {
    let mut body = format!("Action={action}&Version=2010-05-08");
    for (name, value) in parameters {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "iam.amazonaws.com")
        .header("authorization", authorization("iam", "us-east-1"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(Bytes::from(body))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let rendered = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from IAM {action}, got {status} with {rendered}"
    );
}

/// A string at `pointer` in `body`, or a panic naming the case and what came back.
fn text(case: &str, body: &Value, pointer: &str) -> String {
    body.pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// The execution role Amazon ECS pulls as, created through IAM's own API: trusted by this
/// service's task principal and granted the calls a pull from the private registry makes. Answers
/// the role's ARN, which is what a revision carries as `executionRoleArn`.
async fn execution_role(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": "ecs-tasks.amazonaws.com"},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    iam(
        router,
        case,
        "CreateRole",
        &[("RoleName", name), ("AssumeRolePolicyDocument", &trust)],
    )
    .await;
    // The AWS managed policy AWS publishes for a task execution role, attached rather than
    // hand-written, so each pull is decided over the document IAM really holds for the role.
    iam(
        router,
        case,
        "AttachRolePolicy",
        &[
            ("RoleName", name),
            (
                "PolicyArn",
                "arn:aws:iam::aws:policy/service-role/AmazonECSTaskExecutionRolePolicy",
            ),
        ],
    )
    .await;
    format!("arn:aws:iam::{ACCOUNT}:role/{name}")
}

/// A cluster in `region` with one container instance registered into it, so a task placed there
/// has a host. The identity document is what the agent reads from the instance metadata service;
/// nothing here signs anything, because what a signature is OF cannot be checked without the key
/// that produced it.
async fn cluster_with_capacity(router: &MultiServiceRouter, case: &str, region: &str) {
    ecs(
        router,
        case,
        region,
        "CreateCluster",
        &json!({"clusterName": CLUSTER}),
    )
    .await;
    let document = json!({
        "accountId": ACCOUNT,
        "instanceId": CAPACITY_INSTANCE_ID,
        "region": region,
        "instanceType": "m5.large",
        "availabilityZone": format!("{region}a"),
    })
    .to_string();
    ecs(
        router,
        case,
        region,
        "RegisterContainerInstance",
        &json!({
            "cluster": CLUSTER,
            "instanceIdentityDocument": document,
            "instanceIdentityDocumentSignature": "ZXhhbXBsZQ".repeat(35),
        }),
    )
    .await;
}

/// Register one revision of `family` in `region` running `image` as `execution_role`, place one
/// task of it, and answer that task's ARN.
async fn run(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    family: &str,
    image: &str,
    execution_role: &str,
) -> String {
    ecs(
        router,
        case,
        region,
        "RegisterTaskDefinition",
        &json!({
            "family": family,
            "executionRoleArn": execution_role,
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": image,
                "memory": 128,
                "command": PROGRAM,
            }],
        }),
    )
    .await;
    let placed = ecs(
        router,
        case,
        region,
        "RunTask",
        &json!({"cluster": CLUSTER, "taskDefinition": family}),
    )
    .await;
    text(case, &placed, "/tasks/0/taskArn")
}

/// Look at one task until it reaches the terminal `STOPPED` status, and answer the record it
/// stopped as — the stored one, read back through `DescribeTasks` rather than the answer of the
/// call that placed it.
async fn stopped(router: &MultiServiceRouter, case: &str, region: &str, task_arn: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = ecs(
            router,
            case,
            region,
            "DescribeTasks",
            &json!({"cluster": CLUSTER, "tasks": [task_arn]}),
        )
        .await;
        let task = described
            .pointer("/tasks/0")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: expected one task back, got {described}"));
        if task["lastStatus"].as_str() == Some(STOPPED) {
            return task;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the task to reach {STOPPED}, it was still {:?}: {task}",
            task["lastStatus"].as_str()
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `host[:port]` and the path of `uri`, split on the FIRST `/`: a container client splits a
/// repository URI exactly so, dialling what is ahead of that `/` and asking it for the repository
/// the remainder names — which may itself carry `/` as a namespace path.
fn authority_and_path<'uri>(case: &str, uri: &'uri str) -> (&'uri str, &'uri str) {
    uri.split_once('/').unwrap_or_else(|| {
        panic!("case {case:?}: expected a repositoryUri of the form <authority>/<name>, got {uri:?}")
    })
}

/// The authority this emulator's own API is served at: [`SERVED_BASE`] without its scheme.
fn served_authority() -> &'static str {
    SERVED_BASE
        .split_once("://")
        .map_or(SERVED_BASE, |(_scheme, authority)| authority)
}

/// Assert that `uri` is the address a private Amazon ECR registry publishes for
/// `repository`, as the rule this suite states reads it, and answer that address's authority.
fn assert_published_registry_uri(case: &str, uri: &str, repository: &str) -> String {
    let (authority, path) = authority_and_path(case, uri);
    assert_eq!(
        path, repository,
        "case {case:?}: expected the repository's whole name as the path of {uri:?}, \
         got {path:?}"
    );
    assert!(
        !uri.contains("://") && !uri.ends_with('/'),
        "case {case:?}: a container reference carries no scheme and ends at the repository name, \
         got {uri:?}"
    );
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, port.parse::<u16>().ok()),
        None => (authority, None),
    };
    let named = host
        .to_ascii_lowercase()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    // WHICH registry holds the repository is reported beside the value, and the address serves
    // that one registry: an address a client on this machine resolves and opens a connection to,
    // as it stands — the interface the core binds its listeners on, and the port serving that
    // registry.
    let loopback = named == LOOPBACK_ZONE
        || named.ends_with(&format!(".{LOOPBACK_ZONE}"))
        || named
            .parse::<std::net::IpAddr>()
            .is_ok_and(|address| address.is_loopback());
    assert!(
        loopback && port.is_some_and(|port| port > 0),
        "case {case:?}: expected an address of the interface this emulator binds its listeners \
         on, with the port that socket answers on, got {authority:?} in {uri:?}"
    );
    assert!(
        !named.ends_with(".amazonaws.com") && !named.ends_with(".amazonaws.com.cn"),
        "case {case:?}: expected a name this emulator answers in, got {authority:?}, which \
         resolves at genuine AWS infrastructure"
    );
    assert_ne!(
        authority,
        served_authority(),
        "case {case:?}: expected the holding registry's own authority rather than the address \
         this emulator's API is reached at, got {authority:?}"
    );
    authority.to_string()
}

/// A `sha256:<64 lower-case hex>` manifest digest, which is the form a registry resolves a
/// reference to.
fn is_manifest_digest(value: &str) -> bool {
    value.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64
            && hex
                .chars()
                .all(|digit| digit.is_ascii_hexdigit() && !digit.is_ascii_uppercase())
    })
}

/// What one row's repository was published at, as its own registry reported it.
struct Published {
    case: &'static str,
    region: &'static str,
    repository: String,
    /// `Repository$repositoryUri`, as reported.
    uri: String,
    /// The authority of that URI: everything ahead of its first `/`.
    authority: String,
}

/// One repository a mirroring client creates: the Region it is created in, the covering rule's
/// `ecrRepositoryPrefix` and the `upstreamRepositoryPrefix` that rule prepends, the path under the
/// prefix, and the tag the reference asks for.
struct Row {
    case: &'static str,
    region: &'static str,
    prefix: &'static str,
    /// `upstreamRepositoryPrefix`, left out of the request where there is none.
    upstream_prefix: Option<&'static str>,
    path: &'static str,
    tag: &'static str,
    /// The `family` of the revision whose container pulls the reference.
    family: &'static str,
}

impl Row {
    /// The repository the rule's prefix and the path under it name.
    fn repository(&self) -> String {
        format!("{}/{}", self.prefix, self.path)
    }
}

/// The table. The tags are releases the upstream repository publishes; the upstream repository is
/// the BusyBox Docker Official Image, which the upstream registry serves under the `docker` alias
/// with the `library/` path those images carry.
const ROWS: &[Row] = &[
    Row {
        // The reported shape: a three-level path under a one-segment prefix, the moving tag.
        case: "a three-level path under a plain prefix, in a commercial Region",
        region: "us-east-1",
        prefix: "ptcmirror",
        upstream_prefix: None,
        path: "docker/library/busybox",
        tag: "latest",
        family: "cacheduriplain",
    },
    Row {
        // A nested prefix, a one-level path, and a rule that prepends the upstream namespace
        // itself — so the name on this side is shorter than the upstream one.
        case: "a one-level path under a nested prefix whose rule prepends an upstream prefix, in \
               another commercial Region",
        region: "ap-southeast-2",
        prefix: "team/mirror",
        upstream_prefix: Some("docker/library"),
        path: "busybox",
        tag: "1.36",
        family: "cacheduriprefixed",
    },
    Row {
        // Another partition's Region, under a prefix of its own: a rule's `ecrRepositoryPrefix` is
        // unique in the registry it is registered in, so each row registers its own.
        case: "a three-level path under a plain prefix, in a Region of another partition",
        region: "cn-north-1",
        prefix: "ptcother",
        upstream_prefix: None,
        path: "docker/library/busybox",
        tag: "musl",
        family: "cacheduriotherpartition",
    },
];

/// A Region no row above creates in, where the identity half of the rule is read: the FIRST row's
/// repository name is created there too, so one name is held by two registries.
const ELSEWHERE: &str = "eu-west-1";

/// RULE: a repository of a private Amazon ECR registry — including one created under a pull
/// through cache rule's prefix — is published at that registry's own labelled address followed by
/// the repository's whole name, so a client that composes `<repositoryUri>:<tag>` and hands it to
/// Amazon ECS gets a reference the task's pull resolves against that registry, which caches the
/// upstream image into the repository the address names.
#[tokio::test]
async fn a_cached_repositorys_published_uri_is_a_reference_an_ecs_task_pulls() {
    // The registry id reported beside the address is an account id: "the 12-digit ID of the Amazon
    // Web Services account" (`Repository$registryId`).
    assert!(
        ACCOUNT.len() == 12 && ACCOUNT.chars().all(|digit| digit.is_ascii_digit()),
        "expected this emulator's account id to be 12 digits, got {ACCOUNT:?}"
    );
    let router = router();
    let role = execution_role(&router, "the estate", "cacheduriexecution").await;

    let mut published = Vec::new();
    for row in ROWS {
        let case = row.case;
        let region = row.region;
        let repository = row.repository();

        // THE REGISTRY'S OWN RECORD: the covering rule, then the repository under its prefix —
        // the sequence a mirroring client performs before any image exists.
        let mut rule = json!({
            "ecrRepositoryPrefix": row.prefix,
            "upstreamRegistryUrl": UPSTREAM_REGISTRY_URL,
        });
        if let Some(prefix) = row.upstream_prefix {
            rule["upstreamRepositoryPrefix"] = json!(prefix);
        }
        ecr(&router, case, region, "CreatePullThroughCacheRule", &rule).await;
        let created = ecr(
            &router,
            case,
            region,
            "CreateRepository",
            &json!({"repositoryName": repository}),
        )
        .await;
        let created_uri = text(case, &created, "/repository/repositoryUri");
        let authority = assert_published_registry_uri(case, &created_uri, &repository);
        assert_eq!(
            text(case, &created, "/repository/registryId"),
            ACCOUNT,
            "case {case:?}: expected the holding registry's id beside its address, got {created}"
        );

        // The same address on the registry's own read of what it holds: the value a client that
        // did not make the create reads off `DescribeRepositories`.
        let described = ecr(
            &router,
            case,
            region,
            "DescribeRepositories",
            &json!({"repositoryNames": [&repository]}),
        )
        .await;
        assert_eq!(
            text(case, &described, "/repositories/0/repositoryUri"),
            created_uri,
            "case {case:?}: expected the create and the read to report one address for \
             {repository:?}, got {described}"
        );

        // And the host a task of that Region is placed on, so each row's pull has somewhere to run.
        cluster_with_capacity(&router, case, region).await;

        published.push(Published {
            case,
            region,
            repository,
            uri: created_uri,
            authority,
        });
    }

    // One name, two registries, two addresses: every row is published at an address of its own,
    // and the first row's repository NAME, created in another Region's registry too, is published
    // at that registry's address instead — which is the identity half of the rule.
    for (index, left) in published.iter().enumerate() {
        for right in &published[index + 1..] {
            assert_ne!(
                left.uri, right.uri,
                "case {:?} and {:?}: expected one address per repository, got {:?} for both",
                left.case, right.case, left.uri
            );
        }
    }
    let case = "the same repository name in another Region's registry";
    let shared_name = ROWS[0].repository();
    let created = ecr(
        &router,
        case,
        ELSEWHERE,
        "CreateRepository",
        &json!({"repositoryName": shared_name}),
    )
    .await;
    let elsewhere_uri = text(case, &created, "/repository/repositoryUri");
    let elsewhere_authority =
        assert_published_registry_uri(case, &elsewhere_uri, &shared_name);
    assert_ne!(
        (elsewhere_uri.as_str(), elsewhere_authority.as_str()),
        (published[0].uri.as_str(), published[0].authority.as_str()),
        "case {case:?}: expected {shared_name:?} in {ELSEWHERE:?} and in {:?} to be two \
         registries' repositories at two addresses, got one",
        published[0].region
    );

    // THE PULL: each row's task is placed with the reference its client composed on the address it
    // was handed, and read back afterwards — each settles on its own clock, so the table costs one
    // wait rather than one per row.
    let mut placed = Vec::new();
    for (row, report) in ROWS.iter().zip(&published) {
        let image = format!("{}:{}", report.uri, row.tag);
        let task_arn = run(
            &router,
            report.case,
            report.region,
            row.family,
            &image,
            &role,
        )
        .await;
        placed.push((report, row.tag, image, task_arn));
    }

    let mut first_row_digest = None;
    for (report, tag, image, task_arn) in &placed {
        let Published {
            case,
            region,
            repository,
            ..
        } = report;
        let task = stopped(&router, case, region, task_arn).await;
        assert_eq!(
            task["stopCode"].as_str(),
            Some(ESSENTIAL_CONTAINER_EXITED),
            "case {case:?}: expected the task that pulled {image:?} to run its container and end \
             with {ESSENTIAL_CONTAINER_EXITED}, got {task}"
        );
        assert!(
            !task["startedAt"].is_null(),
            "case {case:?}: expected a startedAt on a task whose pull succeeded, got {task}"
        );

        // THE IMPORT HAPPENED, and the registry the address names is the one holding it: the
        // repository the reference's path named now holds the upstream image under the tag the
        // reference asked for, read back through that registry's own report.
        let images = ecr(
            &router,
            case,
            region,
            "DescribeImages",
            &json!({"repositoryName": repository, "imageIds": [{"imageTag": tag}]}),
        )
        .await;
        let held_digest = text(case, &images, "/imageDetails/0/imageDigest");
        assert!(
            is_manifest_digest(&held_digest),
            "case {case:?}: expected a sha256 manifest digest for {repository:?} at {tag:?}, got \
             {held_digest:?}"
        );
        let tags: Vec<String> = images
            .pointer("/imageDetails/0/imageTags")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|value| value.as_str().map(str::to_string))
            .collect();
        assert!(
            tags.contains(&(*tag).to_string()),
            "case {case:?}: expected the cached image of {repository:?} to carry {tag:?}, got \
             {tags:?}"
        );

        // And what the CONTAINER reports for the image it ran is that very digest, so the pull
        // resolved the reference against the registry the published address names.
        assert_eq!(
            task.pointer("/containers/0/imageDigest")
                .and_then(Value::as_str),
            Some(held_digest.as_str()),
            "case {case:?}: expected the container of {image:?} to report the digest the registry \
             resolved, got {task}"
        );
        if first_row_digest.is_none() {
            first_row_digest = Some(held_digest);
        }
    }

    // THE CONTROL: the same repository spelled the way the Amazon ECR User Guide spells a pull —
    // `<account>.dkr.ecr.<region>.amazonaws.com/<name>` — reaches the same image, so the address
    // published here and the documented one name ONE registry rather than two.
    let row = &ROWS[0];
    let case = "the documented registry host for the same repository";
    let documented = format!(
        "{ACCOUNT}.dkr.ecr.{}.amazonaws.com/{}:{}",
        row.region,
        row.repository(),
        row.tag
    );
    let task_arn = run(
        &router,
        case,
        row.region,
        "cacheduridocumented",
        &documented,
        &role,
    )
    .await;
    let task = stopped(&router, case, row.region, &task_arn).await;
    assert_eq!(
        task.pointer("/containers/0/imageDigest")
            .and_then(Value::as_str),
        first_row_digest.as_deref(),
        "case {case:?}: expected {documented:?} to reach the image the published address reached, \
         got {task}"
    );
}
