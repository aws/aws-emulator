// SPDX-License-Identifier: CC0-1.0

//! What an Amazon ECR-access walk RESOLVES out of `Repository$repositoryUri`: the registry that
//! holds the repository behind a Fargate service's image, and the address the walk would dial.
//!
//! RULE: `Repository$repositoryUri` ("The URI for the repository. You can use this URI for
//! container image `push` and `pull` operations") is read by splitting it on the first `/`: ahead
//! of that `/` is the AUTHORITY a client resolves and DIALS — an address this emulator answers
//! that registry at, the host the core bound the socket serving it on and that socket's port —
//! and behind it the registry's OWN NAME, the owning account's registry id followed by the fixed
//! `dkr` and `ecr` labels and the Region, which no address this emulator answers on can carry,
//! and then exactly the repository's own `repositoryName`. WHICH registry holds the repository is
//! reported
//! BESIDE the value as well, by `Repository$registryId` (the owning account, `^[0-9]{12}$`) and
//! the Region `Repository$repositoryArn` names, both properties of the repository's own record —
//! so the ENDPOINT the read arrived on moves none of it, and the authority handed back is that
//! registry's own rather than the socket the read was made on.
//!
//! That is what makes the value actionable: the account id and the Region are what an `ecr:`
//! resource ARN, a `docker login` target and a cross-account check are composed from, and the
//! authority is what a pull opens a connection to. It is never published in a zone AWS serves its
//! own endpoints in — such a name resolves at genuine Amazon ECR rather than at this process, so a
//! client handed one would leave the emulated environment carrying the credential its
//! `docker login` was issued with.
//!
//! Three services have to agree before a walk reaches that conclusion, which is why this suite
//! lives beside the router: Amazon ECS holds the cluster, the service and the revision whose
//! container image is the only reference the walk starts from, IAM holds the execution role the
//! pull is made as and whatever is in force on it, and Amazon ECR holds the repository and reports
//! its URI. The trajectory driven below is the frozen one an operator (or an agent following AWS's
//! own ECR-access runbook) takes — `ecs:ListServices`, `ecs:DescribeServices`,
//! `ecs:DescribeTaskDefinition`, `iam:ListAttachedRolePolicies`, `iam:ListRolePolicies`,
//! `ecr:DescribeRepositories` — and every fact is created through the owning service's own API, so
//! what is asserted is what each service persisted.
//!
//! The rows differ along what the rule generalises over: the ADDRESS every call of the walk
//! reaches this emulator at ([`ARRIVALS`]: the socket the emulator is served at, by its default
//! data port, another port and an IPv6 socket, and the AWS-shaped endpoint host of each service
//! against an emulator served at no address at all — the one dimension under which an
//! implementation reporting "wherever this process answers" instead of "the registry that holds
//! it" would look right), the Region — and so the partition — whose registry holds the repository,
//! the form of the repository's name (namespaced, twice-namespaced, flat, the shortest
//! `RepositoryName`'s pattern allows and one carrying the punctuation it allows), how the
//! revision's image addresses it (by tag, by digest and with no tag at all), what is in force on
//! the role the pull is made as (the published managed policy and an inline policy beside it, and
//! nothing at all — what the URI resolves to is a property of the repository's own record, not of
//! the roles that reference it), and whether the final read asks for the repository BY NAME or is
//! handed every repository of the registry at once.
//!
//! Nothing here composes the expected authority from a constant: every row READS the account, the
//! Region and the repository back out of the value the way a consumer does, holds them against the
//! identity the same response reports beside the URI and against the account the Amazon ECS record
//! the walk started from is in, and requires the authority to be neither the socket the call
//! arrived on nor a name in a zone AWS publishes its own endpoints in. The last assertion holds
//! the identity resolved at one arrival against the identity resolved at the others, so no row can
//! be satisfied by an authority the reader's own endpoint moved.

use std::collections::BTreeMap;
use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::{EndpointUrl, MultiServiceRouter};

// The ONE percent-encoder and element readers this test crate keeps for awsQuery suites
// (`all/query_wire.rs`: "Nothing new should write another one — call this module").
use crate::query_wire::{element, elements, form_encode};

/// The Region the cluster, the services and the revisions live in, and the one every Amazon ECS
/// and IAM request below is signed for. Each repository lives in the Region its row names, so a
/// URI that took its Region from the caller rather than from the record fails every other row.
const HOME_REGION: &str = "us-west-2";

/// The API version an IAM awsQuery request carries.
const IAM_VERSION: &str = "2010-05-08";

/// The cluster every row's service runs in, and the container name every revision declares.
const CLUSTER: &str = "ecraccesswalk";
const CONTAINER: &str = "app";

/// The network the Fargate services are placed in. The ids are named literally by the requests
/// below, so they are held in the account's Amazon EC2 store before the first call.
const VPC: &str = "vpc-00000000000000b01";
const SUBNETS: [&str; 2] = ["subnet-00000000000000b01", "subnet-00000000000000b02"];

/// The security group the placements name. No task is placed, so nothing here reads a rule of it.
const SECURITY_GROUP: &str = "sg-00000000000000b01";

/// The task execution role the revisions pull as, the managed policy AWS publishes for one
/// ("AmazonECSTaskExecutionRolePolicy", the task execution role of the Amazon ECS Developer
/// Guide) and an inline policy beside it — so both IAM reads of the walk report something of
/// their own where the estate has anything in force.
const EXECUTION_ROLE: &str = "ecraccesswalkexecution";
const EXECUTION_ROLE_POLICY: &str =
    "arn:aws:iam::aws:policy/service-role/AmazonECSTaskExecutionRolePolicy";
const INLINE_POLICY: &str = "ecraccesswalkinline";

/// The tag the images below are pushed under.
const TAG: &str = "release";

/// A Docker image manifest V2 schema 2 referencing no blob: what is under test is the URI the
/// registry reports for the repository, not which blobs an image is built from, so the layer
/// array its media type requires is present and empty.
const MANIFEST: &str = concat!(
    r#"{"schemaVersion":2,"#,
    r#""mediaType":"application/vnd.docker.distribution.manifest.v2+json","#,
    r#""layers":[]}"#
);

/// The two fixed labels every Amazon ECR registry authority carries between the owning account's
/// registry id and the Region, as the registry URL format `AuthorizationData$proxyEndpoint`
/// documents it (`https://aws_account_id.dkr.ecr.region.amazonaws.com`). Spelled out here rather
/// than imported, so an authority that drops them fails these rows.
const REGISTRY_HOST_LABELS: [&str; 2] = ["dkr", "ecr"];

/// The DNS zone a resolver answers with the LOOPBACK interface — the interface the core binds
/// its listeners on — which RFC 6761 reserves `localhost` and every name under it for. Spelled
/// out here rather than imported, so an authority published in another zone fails these rows.
const LOOPBACK_ZONE: &str = "localhost";

/// The DNS suffixes AWS publishes its OWN endpoints under, spelled out here rather than imported
/// so that an authority this emulator announces slipping into one of them fails this suite.
///
/// Source: `service_common::data_plane_addressing::AWS_ENDPOINT_DNS_SUFFIXES`, the tree's one list
/// of them.
const AWS_ENDPOINT_DNS_SUFFIXES: [&str; 4] =
    [".amazonaws.com", ".amazonaws.com.cn", ".api.aws", ".on.aws"];

/// How many digits an account id carries, as `Repository$registryId`'s own pattern `^[0-9]{12}$`
/// bounds it.
const ACCOUNT_ID_DIGITS: usize = 12;

/// The Region a repository ARN names: its fourth colon-separated field,
/// `arn:<partition>:ecr:<region>:<account>:repository/<name>` — which is where a consumer reads
/// the Region of the registry holding the repository, beside the address the URI carries.
fn arn_region(case: &str, arn: &str) -> String {
    arn.split(':')
        .nth(3)
        .filter(|region| !region.is_empty())
        .unwrap_or_else(|| panic!("case {case:?}: {arn:?} names no Region"))
        .to_string()
}

/// Where every call of one walk reaches this emulator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Arrival {
    /// The emulator is SERVED at this base and every request is addressed to that socket — the
    /// way a client pointed at `--endpoint-url https://<host>:<port>` addresses it.
    Socket(&'static str),
    /// The emulator is served at no address at all and every request is addressed to the
    /// AWS-shaped endpoint host of the service it calls — the way an SDK with no endpoint
    /// override addresses it.
    AwsEndpointHost,
}

/// The arrivals the rows span: three sockets of the interface the core binds on, and the
/// AWS-shaped endpoint host of each service.
const ARRIVALS: [Arrival; 4] = [
    Arrival::Socket("https://127.0.0.1:9297"),
    Arrival::Socket("https://127.0.0.1:41181"),
    Arrival::Socket("https://[::1]:9443"),
    Arrival::AwsEndpointHost,
];

/// How a row's revision addresses the image in the repository behind it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Addressed {
    /// `<repositoryUri>:<tag>`.
    Tag,
    /// `<repositoryUri>@<digest>`.
    Digest,
    /// `<repositoryUri>` on its own, which a container client reads as the default tag.
    Untagged,
}

/// One row: a repository in one Region's registry, and the revision and service naming it.
struct Row {
    case: &'static str,
    /// The Region whose registry holds the repository — the one the authority and the ARN the
    /// read reports must both name.
    region: &'static str,
    repository: &'static str,
    family: &'static str,
    service: &'static str,
    addressed: Addressed,
}

const ROWS: [Row; 5] = [
    Row {
        case: "a repository in the service's own Region, addressed by tag",
        region: HOME_REGION,
        repository: "ecrwalk/app",
        family: "ecrwalkhome",
        service: "home",
        addressed: Addressed::Tag,
    },
    Row {
        case: "the shortest name the pattern allows, in another Region of the same partition, \
               pinned by digest",
        region: "eu-central-1",
        repository: "ab",
        family: "ecrwalkfar",
        service: "far",
        addressed: Addressed::Digest,
    },
    Row {
        case: "a repository in another partition, named with the punctuation the pattern allows",
        region: "cn-north-1",
        repository: "a.b_c--d",
        family: "ecrwalkpartition",
        service: "partition",
        addressed: Addressed::Untagged,
    },
    Row {
        case: "a twice-namespaced name in a GovCloud Region, addressed by tag",
        region: "us-gov-east-1",
        repository: "team/group/app",
        family: "ecrwalkgov",
        service: "gov",
        addressed: Addressed::Tag,
    },
    Row {
        case: "a flat name in a third commercial Region, pinned by digest",
        region: "us-east-2",
        repository: "walked",
        family: "ecrwalkflat",
        service: "flat",
        addressed: Addressed::Digest,
    },
];

/// What is in force on the execution role the revisions pull as, for one run of the walk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InForce {
    /// The published managed policy and an inline policy beside it, which both IAM reads report.
    Policies,
    /// Nothing at all, so both IAM reads answer empty — the estate a diagnosis is pointed at
    /// when it finds nothing in force, where the registry the URI names is recovered all the same.
    Nothing,
}

/// The `host[:port]` a base URL is served at, which is what a client pointed at that base sends
/// as its `Host` header.
fn socket_of(base: &str) -> String {
    base.split_once("://")
        .map_or(base, |(_scheme, authority)| authority)
        .trim_end_matches('/')
        .to_string()
}

/// Amazon ECS, Amazon ECR and IAM over ONE shared engine, as `router/src/lib.rs` mounts them,
/// SERVED at `served_base` where the arrival names one — the address `OperationContext::endpoint`
/// reports — with the network the placements name held in the account's own Amazon EC2 store,
/// which Amazon ECS resolves a subnet against.
fn emulator(arrival: Arrival) -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    crate::ec2_network::register_network(&engine, VPC, &SUBNETS, &format!("{HOME_REGION}a"));
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    if let Arrival::Socket(served_base) = arrival {
        router.set_url_base(
            EndpointUrl::parse(served_base)
                .unwrap_or_else(|| panic!("the base URL {served_base} must parse")),
        );
    }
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

/// The emulator a walk is driven against: the router, and the arrival that says what every
/// request of the walk is addressed to.
struct Reached {
    router: MultiServiceRouter,
    arrival: Arrival,
}

impl Reached {
    fn at(arrival: Arrival) -> Self {
        Self {
            router: emulator(arrival),
            arrival,
        }
    }

    /// How this arrival is written in a case name.
    fn label(&self) -> String {
        match self.arrival {
            Arrival::Socket(base) => format!("served at {base}"),
            Arrival::AwsEndpointHost => "addressed to each service's endpoint host".to_string(),
        }
    }

    /// The `Host` a request to `signing_name` in `region` carries at this arrival.
    fn host(&self, signing_name: &str, region: &str) -> String {
        match self.arrival {
            Arrival::Socket(base) => socket_of(base),
            // IAM is a global endpoint, which is why its host carries no Region.
            Arrival::AwsEndpointHost if signing_name == "iam" => "iam.amazonaws.com".to_string(),
            Arrival::AwsEndpointHost => format!("{signing_name}.{region}.amazonaws.com"),
        }
    }

    /// The address a reported authority may never be: the socket this walk dialled, where the
    /// arrival names one.
    fn dialled_socket(&self) -> Option<String> {
        match self.arrival {
            Arrival::Socket(base) => Some(socket_of(base)),
            Arrival::AwsEndpointHost => None,
        }
    }

    /// One awsJson1_1 call signed for `region`, addressed the way this arrival addresses it, that
    /// must succeed — answered with its parsed body.
    async fn json_call(
        &self,
        signing_name: &str,
        target_prefix: &str,
        region: &str,
        operation: &str,
        body: Value,
        case: &str,
    ) -> Value {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", self.host(signing_name, region))
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("{target_prefix}.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/{signing_name}\
                     /aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
                ),
            )
            .body(Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let payload = response.into_body();
        let parsed: Value = if payload.is_empty() {
            json!({})
        } else {
            serde_json::from_slice(&payload)
                .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
        };
        assert_eq!(
            status, 200,
            "case {case:?}: expected {operation} in {region} to answer 200, got {status} with \
             {parsed}"
        );
        parsed
    }

    /// One Amazon ECS call, made in the Region the cluster lives in.
    async fn ecs(&self, operation: &str, body: Value, case: &str) -> Value {
        self.json_call(
            "ecs",
            "AmazonEC2ContainerServiceV20141113",
            HOME_REGION,
            operation,
            body,
            case,
        )
        .await
    }

    /// One Amazon ECR call made in `region`: a repository lives in the registry of ONE Region, so
    /// every call about it is made there.
    async fn ecr(&self, region: &str, operation: &str, body: Value, case: &str) -> Value {
        self.json_call(
            "ecr",
            "AmazonEC2ContainerRegistry_V20150921",
            region,
            operation,
            body,
            case,
        )
        .await
    }

    /// One IAM awsQuery action that must succeed, answered with its XML body.
    async fn iam(&self, action: &str, params: &[(&str, &str)], case: &str) -> String {
        let mut body = format!("Action={action}&Version={IAM_VERSION}");
        for (name, value) in params {
            body.push('&');
            body.push_str(&form_encode(name));
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", self.host("iam", HOME_REGION))
            .header("content-type", "application/x-www-form-urlencoded")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{HOME_REGION}/iam\
                     /aws4_request, SignedHeaders=host, Signature=00"
                ),
            )
            .body(Bytes::from(body))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let text = String::from_utf8_lossy(response.body()).to_string();
        assert_eq!(
            status, 200,
            "case {case:?}: expected IAM {action} to answer 200, got {status} with {text}"
        );
        text
    }
}

/// A required string at `pointer` of a response body, or a panic naming the case.
fn string(case: &str, body: &Value, pointer: &str) -> String {
    body.pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a string at {pointer}, got {body}"))
        .to_string()
}

/// What a reader of a reported URI recovers about the repository behind it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Resolved {
    /// The account whose registry holds the repository, as `Repository$registryId` reports it.
    account: String,
    /// The Region that registry serves, as the repository's ARN names it.
    region: String,
    /// The repository the URI addresses: the path behind the first `/`.
    repository: String,
    /// The authority ahead of that `/`: the registry the client resolves and dials.
    authority: String,
}

/// Read `uri` the way a consumer of `Repository$repositoryUri` does — split it on the first `/`,
/// take the authority ahead of that `/` as the registry to resolve and dial, the first segment
/// behind it as the registry it NAMES and the rest as the repository — beside the identity
/// `account` and `region` the same response reported, and
/// answer what that recovers, panicking with the case when the value is no such authority.
///
/// Every structural requirement of the value is asserted here: an authority that is an ADDRESS
/// of the interface this emulator binds its listeners on, with the port that address answers on,
/// and never a name in a zone AWS publishes its own endpoints in; then the repository's own
/// name as the WHOLE of the path, which is AWS's own layout, with the account and the Region
/// read off the members the response reports beside the value.
fn resolved(case: &str, uri: &str, account: &str, region: &str) -> Resolved {
    let (authority, path) = uri
        .split_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: expected <authority>/<name>, got {uri:?}"));
    assert!(
        !path.is_empty(),
        "case {case:?}: expected a repository name behind the first '/' of {uri:?}"
    );
    let lowered = authority.to_ascii_lowercase();
    assert!(
        !AWS_ENDPOINT_DNS_SUFFIXES
            .iter()
            .any(|suffix| lowered.ends_with(suffix)),
        "case {case:?}: expected an address this emulator answers on, got {authority:?}, \
         which is in a zone AWS publishes its own endpoints in"
    );
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, port.parse::<u16>().ok()),
        None => (authority, None),
    };
    let named = host.trim_start_matches('[').trim_end_matches(']');
    let loopback = named == LOOPBACK_ZONE
        || named.ends_with(&format!(".{LOOPBACK_ZONE}"))
        || named
            .parse::<std::net::IpAddr>()
            .is_ok_and(|address| address.is_loopback());
    assert!(
        loopback && port.is_some_and(|port| port > 0),
        "case {case:?}: expected an address of the interface this emulator binds its listeners \
         on, with the port it answers on, got {authority:?} in {uri:?}"
    );
    // The path is EXACTLY the repository's own name — AWS's own `<registry>/<repositoryName>`
    // layout — so a consumer reads the repository there and resolves WHICH registry holds it
    // from the address ahead of it, which serves that one registry; the account and the Region
    // are reported beside the value, and are what this holds the walk against.
    let repository = path;
    assert!(
        registry_qualified(path).is_none(),
        "case {case:?}: expected nothing between the authority and the repository name in \
         {uri:?}, got {path:?}"
    );
    assert!(
        account.len() == ACCOUNT_ID_DIGITS && account.chars().all(|digit| digit.is_ascii_digit()),
        "case {case:?}: expected a {ACCOUNT_ID_DIGITS}-digit account id beside {uri:?}, got \
         {account:?}"
    );
    assert!(
        !region.is_empty(),
        "case {case:?}: expected the Region holding the repository beside {uri:?}"
    );
    Resolved {
        account: account.to_string(),
        region: region.to_string(),
        repository: repository.to_string(),
        authority: authority.to_string(),
    }
}

/// The registry a published repository PATH names and the repository inside it, or `None` for a
/// path naming no registry at all.
///
/// A published `Repository$repositoryUri` carries the registry's own documented labels as the
/// FIRST path segment, because no address this emulator answers on can carry them, so a
/// consumer reads which registry holds the repository there and takes the rest as the
/// repository's own name — which may itself carry `/` as a namespace path.
fn registry_qualified(path: &str) -> Option<(&str, &str)> {
    let (segment, repository) = path.split_once('/')?;
    let labels: Vec<&str> = segment.split('.').collect();
    let names_a_registry = labels.len() >= 4
        && labels[0].len() == ACCOUNT_ID_DIGITS
        && labels[0].chars().all(|digit| digit.is_ascii_digit())
        && [labels[1], labels[2]] == REGISTRY_HOST_LABELS;
    (names_a_registry && !repository.is_empty()).then_some((segment, repository))
}

/// The repository name a container reference addresses: the path behind the first `/` — with the
/// registry's own labels taken off it where the reference carries them
/// ([`registry_qualified`]) — and any tag or digest removed, the way a reader of
/// `ContainerDefinition$image` takes it.
fn referenced_repository(case: &str, reference: &str) -> String {
    let (_authority, path) = reference.split_once('/').unwrap_or_else(|| {
        panic!("case {case:?}: expected a registry host in the reference {reference:?}")
    });
    let path = registry_qualified(path).map_or(path, |(_named, repository)| repository);
    // A digest is appended with `@`, a tag with `:` after the last path segment; a repository
    // name carries neither character.
    let without_digest = path.split('@').next().unwrap_or(path);
    match without_digest.rsplit_once(':') {
        Some((head, _tag)) => head.to_string(),
        None => without_digest.to_string(),
    }
}

/// Create the task execution role the revisions pull as — trusted by the Amazon ECS tasks
/// principal, carrying what `in_force` says is in force on it — and answer its ARN.
async fn seed_execution_role(reached: &Reached, case: &str, in_force: InForce) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "ecs-tasks.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let created = reached
        .iam(
            "CreateRole",
            &[
                ("RoleName", EXECUTION_ROLE),
                ("AssumeRolePolicyDocument", trust.as_str()),
            ],
            case,
        )
        .await;
    if in_force == InForce::Policies {
        reached
            .iam(
                "AttachRolePolicy",
                &[
                    ("RoleName", EXECUTION_ROLE),
                    ("PolicyArn", EXECUTION_ROLE_POLICY),
                ],
                case,
            )
            .await;
        let inline = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Action": [
                    "ecr:GetAuthorizationToken",
                    "ecr:BatchGetImage",
                    "ecr:DescribeRepositories",
                ],
                "Resource": "*",
            }],
        })
        .to_string();
        reached
            .iam(
                "PutRolePolicy",
                &[
                    ("RoleName", EXECUTION_ROLE),
                    ("PolicyName", INLINE_POLICY),
                    ("PolicyDocument", inline.as_str()),
                ],
                case,
            )
            .await;
    }
    element(&created, "Arn")
}

/// One row, deployed: the URI Amazon ECR announced for its repository at create time, and the
/// reference the revision carries, composed on that very URI the way a client composes one.
struct Deployed {
    announced_uri: String,
    image: String,
}

/// Create the row's repository in its own Region, push one image into it, and answer what the
/// registry announced beside the reference the revision will carry.
async fn seed_repository(reached: &Reached, row: &Row) -> Deployed {
    let created = reached
        .ecr(
            row.region,
            "CreateRepository",
            json!({ "repositoryName": row.repository }),
            row.case,
        )
        .await;
    let announced_uri = string(row.case, &created, "/repository/repositoryUri");
    let pushed = reached
        .ecr(
            row.region,
            "PutImage",
            json!({
                "repositoryName": row.repository,
                "imageManifest": MANIFEST,
                "imageTag": TAG,
            }),
            row.case,
        )
        .await;
    let digest = string(row.case, &pushed, "/image/imageId/imageDigest");
    let image = match row.addressed {
        Addressed::Tag => format!("{announced_uri}:{TAG}"),
        Addressed::Digest => format!("{announced_uri}@{digest}"),
        Addressed::Untagged => announced_uri.clone(),
    };
    Deployed {
        announced_uri,
        image,
    }
}

/// Register the row's revision and create its service: a Fargate service wanting no task, because
/// what the walk does is READ what these three services hold.
async fn deploy_service(reached: &Reached, row: &Row, image: &str, role_arn: &str) {
    reached
        .ecs(
            "RegisterTaskDefinition",
            json!({
                "family": row.family,
                "networkMode": "awsvpc",
                "requiresCompatibilities": ["FARGATE"],
                "cpu": "256",
                "memory": "512",
                "executionRoleArn": role_arn,
                "containerDefinitions": [{
                    "name": CONTAINER,
                    "image": image,
                    "essential": true,
                }],
            }),
            row.case,
        )
        .await;
    reached
        .ecs(
            "CreateService",
            json!({
                "cluster": CLUSTER,
                "serviceName": row.service,
                "taskDefinition": row.family,
                "desiredCount": 0,
                "launchType": "FARGATE",
                "networkConfiguration": {
                    "awsvpcConfiguration": {
                        "subnets": SUBNETS,
                        "securityGroups": [SECURITY_GROUP],
                    }
                },
            }),
            row.case,
        )
        .await;
}

/// The role, the cluster and every row's estate, created through the owning services' own APIs.
async fn deployed_estate(reached: &Reached, in_force: InForce) -> Vec<Deployed> {
    let setup = "the account's own records";
    let role_arn = seed_execution_role(reached, setup, in_force).await;
    reached
        .ecs("CreateCluster", json!({ "clusterName": CLUSTER }), setup)
        .await;
    let mut deployed = Vec::new();
    for row in &ROWS {
        let seeded = seed_repository(reached, row).await;
        deploy_service(reached, row, &seeded.image, &role_arn).await;
        deployed.push(seeded);
    }
    deployed
}

/// Walk one row's estate at the arrival `reached` was built for, and answer what the walk resolved
/// out of the URI the final read reported.
async fn walk(
    reached: &Reached,
    row: &Row,
    seeded: &Deployed,
    in_force: InForce,
) -> Resolved {
    let case = format!("{} {}", row.case, reached.label());
    let case = case.as_str();

    // Step one: the services the cluster holds, which is where a walk given nothing but the
    // cluster starts.
    let listed = reached
        .ecs("ListServices", json!({ "cluster": CLUSTER }), case)
        .await;
    let service_arns: Vec<String> = listed["serviceArns"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(ToString::to_string)
        .collect();
    let arn = service_arns
        .iter()
        .find(|arn| arn.ends_with(&format!("/{}", row.service)))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected ListServices to hold the service {:?}, got \
                 {service_arns:?}",
                row.service
            )
        });

    // Step two: the service record, which names the revision its tasks run and the account the
    // walked estate is in.
    let described = reached
        .ecs(
            "DescribeServices",
            json!({ "cluster": CLUSTER, "services": [arn] }),
            case,
        )
        .await;
    let service_arn = string(case, &described, "/services/0/serviceArn");
    let revision = string(case, &described, "/services/0/taskDefinition");
    let caller_account = service_arn
        .split(':')
        .nth(4)
        .unwrap_or_else(|| panic!("case {case:?}: expected an ARN, got {service_arn:?}"))
        .to_string();

    // Step three: the revision, whose container image is the only reference the walk has to the
    // repository behind the service.
    let revision_body = reached
        .ecs(
            "DescribeTaskDefinition",
            json!({ "taskDefinition": revision }),
            case,
        )
        .await;
    let image = string(
        case,
        &revision_body,
        "/taskDefinition/containerDefinitions/0/image",
    );
    assert_eq!(
        image, seeded.image,
        "case {case:?}: expected the revision to hold the reference it was registered with, got \
         {image:?}"
    );
    let execution_role = string(case, &revision_body, "/taskDefinition/executionRoleArn");
    let role_name = execution_role
        .rsplit('/')
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected a role ARN, got {execution_role:?}"))
        .to_string();

    // Steps four and five: what is in force on the role the pull is made as — which the walk
    // reports and the URI does not depend on.
    let attached = reached
        .iam(
            "ListAttachedRolePolicies",
            &[("RoleName", role_name.as_str())],
            case,
        )
        .await;
    let attached_arns = elements(&attached, "PolicyArn");
    let inline = reached
        .iam("ListRolePolicies", &[("RoleName", role_name.as_str())], case)
        .await;
    let inline_names = elements(&inline, "member");
    match in_force {
        InForce::Policies => {
            assert!(
                attached_arns.iter().any(|arn| arn == EXECUTION_ROLE_POLICY),
                "case {case:?}: expected the attached policy {EXECUTION_ROLE_POLICY:?} on \
                 {role_name:?}, got {attached_arns:?}"
            );
            assert!(
                inline_names.iter().any(|name| name == INLINE_POLICY),
                "case {case:?}: expected the inline policy {INLINE_POLICY:?} on {role_name:?}, \
                 got {inline_names:?}"
            );
        }
        InForce::Nothing => {
            assert!(
                attached_arns.is_empty() && inline_names.is_empty(),
                "case {case:?}: expected nothing in force on {role_name:?}, got \
                 {attached_arns:?} and {inline_names:?}"
            );
        }
    }

    // Step six: the repository behind the image, read in the Region whose registry holds it and
    // named by the path the walk split out of the reference.
    let referenced = referenced_repository(case, &image);
    assert_eq!(
        referenced, row.repository,
        "case {case:?}: expected the reference {image:?} to name the repository {:?}, got \
         {referenced:?}",
        row.repository
    );
    let answered = reached
        .ecr(
            row.region,
            "DescribeRepositories",
            json!({ "repositoryNames": [referenced] }),
            case,
        )
        .await;
    let reported_name = string(case, &answered, "/repositories/0/repositoryName");
    let reported_registry = string(case, &answered, "/repositories/0/registryId");
    let reported_arn = string(case, &answered, "/repositories/0/repositoryArn");
    let reported_uri = string(case, &answered, "/repositories/0/repositoryUri");
    assert_eq!(
        reported_name, row.repository,
        "case {case:?}: expected the read to report the repository it was asked for, got \
         {answered}"
    );

    // What the walk has to resolve out of the value: the repository it addresses, and the account
    // and the Region of the registry holding it, which its own labels name and the response
    // reports beside it.
    let read = resolved(
        case,
        &reported_uri,
        &reported_registry,
        &arn_region(case, &reported_arn),
    );
    assert_eq!(
        read.repository, row.repository,
        "case {case:?}: expected {reported_uri:?} to address the repository {:?}, got {:?}",
        row.repository, read.repository
    );
    assert_eq!(
        read.account, caller_account,
        "case {case:?}: expected the registry behind {reported_uri:?} to be the walked account's \
         {caller_account:?}, got {:?}",
        read.account
    );
    assert_eq!(
        read.region, row.region,
        "case {case:?}: expected the registry behind {reported_uri:?} to be the one in {:?}, got \
         {:?}",
        row.region, read.region
    );

    // The identity the authority yields is the identity reported BESIDE it, so a consumer
    // composing an `ecr:` resource ARN or a cross-account check on either reaches one registry.
    assert_eq!(
        read.account, reported_registry,
        "case {case:?}: expected the account of {reported_uri:?} to be the reported registryId \
         {reported_registry:?}, got {:?}",
        read.account
    );
    let names = format!(
        "arn:aws:ecr:{}:{}:repository/{}",
        read.region, read.account, read.repository
    );
    assert!(
        reported_arn.ends_with(&format!(
            "{}:{}:repository/{}",
            read.region, read.account, read.repository
        )),
        "case {case:?}: expected the reported ARN {reported_arn:?} to name the registry and \
         repository {names:?} the URI resolves to"
    );

    // And the endpoint the read arrived on moves none of it: the authority names the registry
    // itself, never the socket this emulator's API was dialled at, and it is the same value the
    // create announced and the revision's reference was composed on.
    if let Some(socket) = reached.dialled_socket() {
        assert_ne!(
            read.authority, socket,
            "case {case:?}: expected the registry's own address in {reported_uri:?}, got the \
             socket the read arrived on"
        );
    }
    assert_eq!(
        reported_uri, seeded.announced_uri,
        "case {case:?}: expected the read to report the URI the create announced ({:?}), got \
         {reported_uri:?}",
        seeded.announced_uri
    );
    assert!(
        image.starts_with(&reported_uri),
        "case {case:?}: expected the revision's reference {image:?} to be composed on the \
         reported URI {reported_uri:?}"
    );
    read
}

/// RULE: a walk recovers the registry holding the repository — the owning account and the Region —
/// from the authority of the `repositoryUri` the final read reports, and that authority is the
/// registry's own name rather than the address the walk dialled, at every address the walk reaches
/// this emulator at.
#[tokio::test]
async fn the_ecr_access_walk_resolves_the_registry_at_every_address_it_is_reached_on() {
    // What each row resolved, per row, at each arrival: the account, the Region and the repository
    // belong to the repository's record, so no arrival may change them.
    let mut resolved_per_row: BTreeMap<&str, Vec<(String, Resolved)>> = BTreeMap::new();

    for arrival in ARRIVALS {
        let reached = Reached::at(arrival);
        let deployed = deployed_estate(&reached, InForce::Policies).await;
        for (row, seeded) in ROWS.iter().zip(&deployed) {
            let read = walk(&reached, row, seeded, InForce::Policies).await;
            resolved_per_row
                .entry(row.case)
                .or_default()
                .push((reached.label(), read));
        }
    }

    for (case, reads) in &resolved_per_row {
        let (first_arrival, first) = reads
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: expected the row to have been walked"));
        for (arrival, read) in reads {
            assert_eq!(
                (
                    read.account.as_str(),
                    read.region.as_str(),
                    read.repository.as_str()
                ),
                (
                    first.account.as_str(),
                    first.region.as_str(),
                    first.repository.as_str()
                ),
                "case {case:?}: expected the registry and repository resolved at {arrival:?} to \
                 be the ones resolved at {first_arrival:?} ({first:?}), got {read:?}"
            );
        }
    }
}

/// RULE: what the URI resolves to is a property of the repository's own record, not of the roles
/// that reference it — a walk over an estate with NOTHING in force on the execution role recovers
/// the same registry, which is the position a diagnosis is in when it finds no policy at all.
#[tokio::test]
async fn the_walk_resolves_the_registry_with_nothing_in_force_on_the_role() {
    let reached = Reached::at(Arrival::AwsEndpointHost);
    let deployed = deployed_estate(&reached, InForce::Nothing).await;
    for (row, seeded) in ROWS.iter().zip(&deployed) {
        let read = walk(&reached, row, seeded, InForce::Nothing).await;
        assert_eq!(
            read.region, row.region,
            "case {:?}: expected the registry of {:?} with nothing in force, got {read:?}",
            row.case, row.region
        );
    }
}

/// RULE: the whole-registry form of the read — where the walk is handed every repository of the
/// registry at once rather than the one it asked for by name — reports the same authority for each
/// of them, so a walk that enumerates a registry resolves every repository it lists.
#[tokio::test]
async fn the_whole_registry_read_reports_the_same_authority_for_every_repository() {
    let reached = Reached::at(Arrival::Socket("https://127.0.0.1:9297"));
    let deployed = deployed_estate(&reached, InForce::Policies).await;

    for (row, seeded) in ROWS.iter().zip(&deployed) {
        let case = format!("{} (the whole registry of {})", row.case, row.region);
        let answered = reached
            .ecr(row.region, "DescribeRepositories", json!({}), &case)
            .await;
        let repositories = answered["repositories"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a repository list, got {answered}"))
            .clone();
        let listed = repositories
            .iter()
            .find(|repository| {
                repository["repositoryName"].as_str() == Some(row.repository)
            })
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected the registry of {:?} to list {:?}, got {answered}",
                    row.region, row.repository
                )
            });
        let reported_uri = string(&case, listed, "/repositoryUri");
        let reported_registry = string(&case, listed, "/registryId");
        let reported_arn = string(&case, listed, "/repositoryArn");
        let read = resolved(
            &case,
            &reported_uri,
            &reported_registry,
            &arn_region(&case, &reported_arn),
        );
        assert_eq!(
            (read.repository.as_str(), read.region.as_str()),
            (row.repository, row.region),
            "case {case:?}: expected the listed URI {reported_uri:?} to address {:?} in the \
             registry of {:?}, got {read:?}",
            row.repository, row.region
        );
        assert_eq!(
            reported_uri, seeded.announced_uri,
            "case {case:?}: expected the whole-registry read to report the URI the create \
             announced ({:?}), got {reported_uri:?}",
            seeded.announced_uri
        );
    }
}
