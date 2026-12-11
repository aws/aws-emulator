// SPDX-License-Identifier: CC0-1.0

//! A SPOT LAUNCH made through `RunInstances` — the purchase option, the Spot Instance request
//! it was placed by, and what the guest of that instance reads about itself — on the whole
//! assembled emulator a client talks to.
//!
//! RULE under test: "describes the market (purchasing) option for the instances"
//! (`RunInstancesRequest$InstanceMarketOptions`) — a launch that names the `spot` market is
//! placed as a Spot Instance, so Amazon EC2 mints the Spot Instance request that placed it and
//! the instance reports the `spot` member of `InstanceLifecycleType` beside that request's id.
//! The request is a Spot Instance request of the account like any other: describable, and
//! cancellable while the instance it launched keeps running — "canceling a Spot Instance
//! request does not terminate running Spot Instances associated with the request"
//! (`CancelSpotInstanceRequests`), which the cancelled request says in so many words
//! (`request-canceled-and-instance-running`). Inside the machine the same purchase option is
//! published by its own metadata service at `/latest/meta-data/instance-life-cycle`, while the
//! interruption-notice categories under `/latest/meta-data/spot/` stay absent on a machine
//! nothing has interrupted — before the cancellation and after it.
//!
//! This suite drives the ASSEMBLED router — every service on one engine, as
//! `core/router/src/lib.rs` assembles it — because the behaviour spans three services: the
//! machine, its purchase option and its metadata service are Amazon EC2's, the role the node
//! runs as is IAM's, and the program that reads the metadata inside the guest is delivered by
//! Systems Manager's Run Command. Assembling the whole router costs stack (see
//! `boot_serve.rs`), so it is built — and the requests driven — on a sized thread.
//!
//! Nothing here waits a fixed time: Amazon EC2's move to `running`, the node's registration and
//! the invocation's move off `Pending` are each a stored due instant, so the suite LOOKS AGAIN
//! until the condition holds or [`DEADLINE`] passes, and no assertion is made about elapsed
//! time.

use std::sync::Arc;
use std::time::{Duration, Instant};

use aws_emulator_router::{build_router, InMemoryEngine};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{block_of, element, elements, form_encode, opt_element};

/// Keep this at or above `boot_serve.rs`'s stack: the same assembly runs here.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The Region every request below is signed for.
const REGION: &str = "us-east-1";

/// The EC2 API version a client sends in an ec2Query body.
const EC2_API_VERSION: &str = "2016-11-15";

/// The IAM API version a client sends in an awsQuery body.
const IAM_API_VERSION: &str = "2010-05-08";

/// The public Systems Manager parameter a client resolves the Amazon Linux 2023 image id
/// through, which is the image this instance is launched from.
const AL2023_PARAMETER: &str =
    "/aws/service/ami-amazon-linux-latest/al2023-ami-kernel-default-x86_64";

/// The AWS-managed policy a client attaches to an instance profile's role so the agent in the
/// guest registers the node and takes the commands sent to it.
const SSM_CORE_POLICY: &str = "arn:aws:iam::aws:policy/AmazonSSMManagedInstanceCore";

/// The service principal a role has to admit for Amazon EC2 to act as it on an instance's
/// behalf.
const EC2_PRINCIPAL: &str = "ec2.amazonaws.com";

/// The instance profile and the role this suite's node runs as.
const PROFILE: &str = "spot-market-launch-guest";
const ROLE: &str = "spot-market-launch-guest-role";

/// The network this suite's instance is launched into, which a client creates for itself.
const VPC_CIDR: &str = "10.181.0.0/16";
const SUBNET_CIDR: &str = "10.181.1.0/24";
const GROUP_NAME: &str = "spot-market-launch-group";

/// The instance type the launch names.
const INSTANCE_TYPE: &str = "t3.micro";

/// The document Run Command runs a shell script on a Linux node with.
const SHELL_DOCUMENT: &str = "AWS-RunShellScript";

/// The instance state a client's `instance_running` waiter waits for.
const RUNNING: &str = "running";

/// The `PingStatus` of a node whose agent is responding.
const ONLINE: &str = "Online";

/// The invocation status a served script ends in.
const SUCCESS_STATUS: &str = "Success";

/// The statuses an invocation has reached its end in
/// (`smithy_query(query="shape",shape="CommandInvocationStatus")`).
const TERMINAL_STATUSES: &[&str] = &["Success", "Cancelled", "TimedOut", "Failed"];

/// The link-local address an instance's metadata service answers its own guest at, and the
/// categories this suite reads there.
const METADATA_ADDRESS: &str = "http://169.254.169.254";
const INSTANCE_ID_PATH: &str = "/latest/meta-data/instance-id";
const LIFECYCLE_PATH: &str = "/latest/meta-data/instance-life-cycle";
const INSTANCE_ACTION_PATH: &str = "/latest/meta-data/spot/instance-action";
const TERMINATION_TIME_PATH: &str = "/latest/meta-data/spot/termination-time";

/// The purchase option a Spot Instance publishes, and the statuses the probe reads.
const LIFECYCLE_SPOT: &str = "spot";
const HTTP_OK: &str = "200";
const HTTP_NOT_FOUND: &str = "404";

/// How long a case is given for a condition another component's clock owes. Generous on
/// purpose: nothing sleeps for a span, and nothing asserts on elapsed time.
const DEADLINE: Duration = Duration::from_secs(120);

/// How long one look-again cycle pauses before polling again. Not a bound on anything.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// A SigV4 `Authorization` header whose credential scope names `signing_name`, which is what
/// routes the request and where its Region comes from; the signature is never checked.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=deadbeef"
    )
}

/// One answer, reduced to what a client branches on.
#[derive(Debug)]
struct Answer {
    status: u16,
    /// The body as the service wrote it, which is what an XML wire is read from.
    text: String,
    /// The same body parsed, for a JSON wire.
    body: Value,
}

/// One request this suite sends: where it goes, and what it carries.
struct Call<'a> {
    /// The signing name whose endpoint it is sent to, which is what routes it.
    signing_name: &'a str,
    content_type: &'a str,
    /// `x-amz-target`, for the RPC wires that carry the operation in a header.
    target: Option<String>,
    body: String,
}

/// One `POST /` at `call.signing_name`'s endpoint in [`REGION`].
fn send(router: &MultiServiceRouter, runtime: &tokio::runtime::Runtime, call: Call<'_>) -> Answer {
    let Call {
        signing_name,
        content_type,
        target,
        body,
    } = call;
    let mut builder = http::Request::builder()
        .method("POST")
        .uri(format!("https://{signing_name}.{REGION}.amazonaws.com/"))
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("authorization", authorization(signing_name))
        .header("content-type", content_type);
    if let Some(target) = target {
        builder = builder.header("x-amz-target", target);
    }
    let request = builder
        .body(bytes::Bytes::from(body))
        .expect("a well-formed request");
    let response = runtime.block_on(router.dispatch(request));
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    let body = serde_json::from_str(&text).unwrap_or(Value::Null);
    Answer { status, text, body }
}

/// One form-encoded action at `signing_name`'s endpoint — the ec2Query and awsQuery wires.
fn form_call<'a>(
    signing_name: &'a str,
    version: &str,
    action: &str,
    parameters: &[(&str, &str)],
) -> Call<'a> {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in parameters {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    Call {
        signing_name,
        content_type: "application/x-www-form-urlencoded",
        target: None,
        body,
    }
}

/// One ec2Query action of Amazon EC2, as its status and its XML body.
fn ec2(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    action: &str,
    parameters: &[(&str, &str)],
) -> (u16, String) {
    let answer = send(
        router,
        runtime,
        form_call("ec2", EC2_API_VERSION, action, parameters),
    );
    (answer.status, answer.text)
}

/// One ec2Query action of Amazon EC2 that must be served, as its XML body.
fn ec2_ok(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    action: &str,
    parameters: &[(&str, &str)],
) -> String {
    let (status, text) = ec2(router, runtime, action, parameters);
    assert_eq!(
        status, 200,
        "case {case:?}: Amazon EC2 {action} must be served, got {status} with body {text}"
    );
    text
}

/// One awsQuery action of IAM that must be served.
fn iam_ok(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    action: &str,
    parameters: &[(&str, &str)],
) {
    let answer = send(
        router,
        runtime,
        form_call("iam", IAM_API_VERSION, action, parameters),
    );
    assert_eq!(
        answer.status, 200,
        "case {case:?}: IAM {action} must be served, got {answer:?}"
    );
}

/// One Systems Manager operation over its awsJson1_1 wire that must be served.
fn ssm_ok(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let answer = send(
        router,
        runtime,
        Call {
            signing_name: "ssm",
            content_type: "application/x-amz-json-1.1",
            target: Some(format!("AmazonSSM.{operation}")),
            body: body.to_string(),
        },
    );
    assert_eq!(
        answer.status, 200,
        "case {case:?}: Systems Manager {operation} must be served, got {answer:?}"
    );
    answer.body
}

/// A trust policy admitting `principal` and nothing else, written with none of `&`, `=`, `+`
/// or `%` in it.
fn trust_policy(principal: &str) -> String {
    format!(
        "{{\"Version\":\"2012-10-17\",\"Statement\":[{{\"Effect\":\"Allow\",\
         \"Principal\":{{\"Service\":\"{principal}\"}},\"Action\":\"sts:AssumeRole\"}}]}}"
    )
}

/// Build the instance profile the node runs as, the way a client builds one, so the agent in
/// its guest registers the node and takes the commands sent to it.
fn create_profile(router: &MultiServiceRouter, runtime: &tokio::runtime::Runtime) {
    let trust = trust_policy(EC2_PRINCIPAL);
    iam_ok(
        router,
        runtime,
        PROFILE,
        "CreateRole",
        &[("RoleName", ROLE), ("AssumeRolePolicyDocument", &trust)],
    );
    iam_ok(
        router,
        runtime,
        PROFILE,
        "AttachRolePolicy",
        &[("RoleName", ROLE), ("PolicyArn", SSM_CORE_POLICY)],
    );
    iam_ok(
        router,
        runtime,
        PROFILE,
        "CreateInstanceProfile",
        &[("InstanceProfileName", PROFILE)],
    );
    iam_ok(
        router,
        runtime,
        PROFILE,
        "AddRoleToInstanceProfile",
        &[("InstanceProfileName", PROFILE), ("RoleName", ROLE)],
    );
}

/// The image id the public Systems Manager parameter resolves to.
fn image_id(router: &MultiServiceRouter, runtime: &tokio::runtime::Runtime) -> String {
    let answered = ssm_ok(
        router,
        runtime,
        "the image",
        "GetParameter",
        &json!({ "Name": AL2023_PARAMETER }),
    );
    answered["Parameter"]["Value"]
        .as_str()
        .unwrap_or_else(|| panic!("GetParameter must report an image id, got {answered}"))
        .to_string()
}

/// The network a client creates for itself, as `(the subnet, the security group)`.
fn create_network(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
) -> (String, String) {
    let created = ec2_ok(
        router,
        runtime,
        "the network",
        "CreateVpc",
        &[("CidrBlock", VPC_CIDR)],
    );
    let vpc_id = element(&created, "vpcId");
    let created = ec2_ok(
        router,
        runtime,
        "the network",
        "CreateSubnet",
        &[("VpcId", &vpc_id), ("CidrBlock", SUBNET_CIDR)],
    );
    let subnet_id = element(&created, "subnetId");
    let created = ec2_ok(
        router,
        runtime,
        "the network",
        "CreateSecurityGroup",
        &[
            ("VpcId", &vpc_id),
            ("GroupName", GROUP_NAME),
            ("GroupDescription", "the spot market launch suite group"),
        ],
    );
    (subnet_id, element(&created, "groupId"))
}

/// Look again until Amazon EC2 reports `instance_id` running, and then until Systems Manager
/// reports it as a managed node whose agent is responding.
fn when_managed(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    instance_id: &str,
) {
    let until = Instant::now() + DEADLINE;
    loop {
        let described = ec2_ok(
            router,
            runtime,
            case,
            "DescribeInstances",
            &[("InstanceId.1", instance_id)],
        );
        let state = block_of(&described, "instanceState").unwrap_or_default();
        if elements(state, "name").iter().any(|name| name == RUNNING) {
            break;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected Amazon EC2 to report {instance_id} {RUNNING}, got {described}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
    loop {
        let reported = ssm_ok(
            router,
            runtime,
            case,
            "DescribeInstanceInformation",
            &json!({ "Filters": [{ "Key": "InstanceIds", "Values": [instance_id] }] }),
        );
        let online = reported["InstanceInformationList"]
            .as_array()
            .is_some_and(|listed| {
                listed
                    .iter()
                    .any(|node| node["PingStatus"].as_str() == Some(ONLINE))
            });
        if online {
            break;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected {instance_id} to become a managed node reporting {ONLINE}, \
             got {reported}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Send `commands` to the guest of `instance_id` as one shell script and look again until the
/// invocation has reached a terminal status — answering what that invocation reports.
fn ran_in_guest(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    instance_id: &str,
    commands: &[String],
) -> Value {
    let sent = ssm_ok(
        router,
        runtime,
        case,
        "SendCommand",
        &json!({
            "DocumentName": SHELL_DOCUMENT,
            "InstanceIds": [instance_id],
            "Parameters": { "commands": commands },
        }),
    );
    let command_id = sent["Command"]["CommandId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: SendCommand must mint a command id, got {sent}"))
        .to_string();
    let until = Instant::now() + DEADLINE;
    loop {
        let reported = ssm_ok(
            router,
            runtime,
            case,
            "GetCommandInvocation",
            &json!({ "CommandId": command_id, "InstanceId": instance_id }),
        );
        if reported["Status"]
            .as_str()
            .is_some_and(|status| TERMINAL_STATUSES.contains(&status))
        {
            return reported;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected the invocation of {command_id} to reach a terminal status, \
             last read {reported}"
        );
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// The probe script: an IMDSv2 session token, then one read per category with the response code
/// asked for beside the value, each written on its own marked line — the reads a spot-aware
/// program inside the guest makes.
fn probe_script() -> Vec<String> {
    let mut lines = vec![format!(
        "TOKEN=$(curl -s -X PUT {METADATA_ADDRESS}/latest/api/token \
         -H 'X-aws-ec2-metadata-token-ttl-seconds: 21600')"
    )];
    for (marker, path) in [
        ("IID", INSTANCE_ID_PATH),
        ("LIFECYCLE", LIFECYCLE_PATH),
        ("ACTION", INSTANCE_ACTION_PATH),
        ("TERMTIME", TERMINATION_TIME_PATH),
    ] {
        lines.push(format!(
            "ANSWERED=$(curl -s -w '__http%{{http_code}}' \
             -H \"X-aws-ec2-metadata-token: $TOKEN\" {METADATA_ADDRESS}{path})"
        ));
        lines.push(format!("echo \"{marker}-BODY ${{ANSWERED%__http*}}\""));
        lines.push(format!("echo \"{marker}-STATUS ${{ANSWERED##*__http}}\""));
    }
    lines
}

/// What the marker named `marker` carries in what the script wrote on standard output.
fn marked(case: &str, report: &Value, marker: &str) -> String {
    let written = report["StandardOutputContent"].as_str().unwrap_or_default();
    written
        .lines()
        .find_map(|line| line.strip_prefix(&format!("{marker} ")))
        .map(str::trim)
        .map(str::to_string)
        .unwrap_or_else(|| {
            panic!("case {case:?}: the probe wrote no {marker} line, only {written:?}")
        })
}

/// Read the four categories in the guest of `instance_id` and assert what a machine whose
/// purchase option is `spot`, and which nothing has interrupted, publishes.
fn assert_the_guest_reads_its_purchase_option(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    instance_id: &str,
) {
    let probed = ran_in_guest(router, runtime, case, instance_id, &probe_script());
    assert_eq!(
        probed["Status"].as_str(),
        Some(SUCCESS_STATUS),
        "case {case:?}: the probe script must be served, got {probed}"
    );
    assert_eq!(
        (
            marked(case, &probed, "IID-STATUS"),
            marked(case, &probed, "IID-BODY")
        ),
        (HTTP_OK.to_string(), instance_id.to_string()),
        "case {case:?}: the guest must read its own id served, got {probed}"
    );
    assert_eq!(
        (
            marked(case, &probed, "LIFECYCLE-STATUS"),
            marked(case, &probed, "LIFECYCLE-BODY")
        ),
        (HTTP_OK.to_string(), LIFECYCLE_SPOT.to_string()),
        "case {case:?}: the guest of a Spot Instance must read {LIFECYCLE_SPOT:?} served, got \
         {probed}"
    );
    for marker in ["ACTION", "TERMTIME"] {
        assert_eq!(
            (
                marked(case, &probed, &format!("{marker}-STATUS")),
                marked(case, &probed, &format!("{marker}-BODY"))
            ),
            (HTTP_NOT_FOUND.to_string(), String::new()),
            "case {case:?}: a machine nothing has interrupted must publish no {marker} notice, \
             got {probed}"
        );
    }
}

/// The state and the status code `DescribeSpotInstanceRequests` reports for one request.
fn described_request(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    request_id: &str,
) -> (String, String, Option<String>) {
    let described = ec2_ok(
        router,
        runtime,
        case,
        "DescribeSpotInstanceRequests",
        &[("SpotInstanceRequestId.1", request_id)],
    );
    let status = block_of(&described, "status").unwrap_or_default();
    (
        element(&described, "state"),
        opt_element(status, "code").unwrap_or_default(),
        opt_element(&described, "instanceId"),
    )
}

#[test]
fn a_spot_market_launch_is_a_spot_instance_its_guest_can_read_and_its_request_can_be_cancelled() {
    std::thread::Builder::new()
        .name("spot-market-launch-guest".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            // Signatures are not what this suite is about; the router still reads the SigV4
            // credential scope, which is where each call's Region comes from.
            router.set_request_authentication(false);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_time()
                .build()
                .expect("a current-thread runtime");

            create_profile(&router, &runtime);
            let image = image_id(&router, &runtime);
            let (subnet_id, group_id) = create_network(&router, &runtime);

            // The launch: the `spot` market, into the network the client created, running as
            // the profile whose agent registers the node.
            let launched = ec2_ok(
                &router,
                &runtime,
                "the spot launch",
                "RunInstances",
                &[
                    ("ImageId", &image),
                    ("InstanceType", INSTANCE_TYPE),
                    ("MinCount", "1"),
                    ("MaxCount", "1"),
                    ("SubnetId", &subnet_id),
                    ("SecurityGroupId.1", &group_id),
                    ("IamInstanceProfile.Name", PROFILE),
                    ("InstanceMarketOptions.MarketType", LIFECYCLE_SPOT),
                    ("InstanceMarketOptions.SpotOptions.SpotInstanceType", "one-time"),
                    (
                        "InstanceMarketOptions.SpotOptions.InstanceInterruptionBehavior",
                        "terminate",
                    ),
                ],
            );
            let instance_id = element(&launched, "instanceId");
            assert_eq!(
                opt_element(&launched, "instanceLifecycle").as_deref(),
                Some(LIFECYCLE_SPOT),
                "the launch must report the spot lifecycle, got {launched}"
            );
            let request_id = opt_element(&launched, "spotInstanceRequestId").unwrap_or_else(|| {
                panic!("the launch must name the Spot request that placed it, got {launched}")
            });

            // The request it was placed by is a Spot Instance request of the account:
            // describable, fulfilled by this launch, and naming the instance it launched.
            let reported = described_request(&router, &runtime, "the launch's request", &request_id);
            assert_eq!(
                reported,
                (
                    "active".to_string(),
                    "fulfilled".to_string(),
                    Some(instance_id.clone())
                ),
                "the launch's request must be fulfilled and name its instance"
            );

            when_managed(&router, &runtime, "the spot node", &instance_id);
            assert_the_guest_reads_its_purchase_option(
                &router,
                &runtime,
                "before the cancellation",
                &instance_id,
            );

            // The cancellation: the request is cancelled and says that its instance is still
            // running, which the instance confirms — it keeps the spot lifecycle, it keeps
            // naming the cancelled request, and its guest still reads its purchase option with
            // no interruption notice.
            let cancelled = ec2_ok(
                &router,
                &runtime,
                "the cancellation",
                "CancelSpotInstanceRequests",
                &[("SpotInstanceRequestId.1", &request_id)],
            );
            assert_eq!(
                opt_element(&cancelled, "state").as_deref(),
                Some("cancelled"),
                "the cancellation must report the request cancelled, got {cancelled}"
            );
            let reported =
                described_request(&router, &runtime, "the cancelled request", &request_id);
            assert_eq!(
                (reported.0.as_str(), reported.1.as_str()),
                ("cancelled", "request-canceled-and-instance-running"),
                "a cancelled request whose instance runs on must say so, got {reported:?}"
            );
            let described = ec2_ok(
                &router,
                &runtime,
                "the instance after the cancellation",
                "DescribeInstances",
                &[("InstanceId.1", &instance_id)],
            );
            let state = block_of(&described, "instanceState").unwrap_or_default();
            assert!(
                elements(state, "name").iter().any(|name| name == RUNNING),
                "the instance must still be running after the cancellation, got {described}"
            );
            assert_eq!(
                opt_element(&described, "instanceLifecycle").as_deref(),
                Some(LIFECYCLE_SPOT),
                "the instance must keep the spot lifecycle, got {described}"
            );
            assert_eq!(
                opt_element(&described, "spotInstanceRequestId").as_deref(),
                Some(request_id.as_str()),
                "the instance must keep naming the request that placed it, got {described}"
            );
            assert_the_guest_reads_its_purchase_option(
                &router,
                &runtime,
                "after the cancellation",
                &instance_id,
            );
        })
        .expect("the sized thread spawns")
        .join()
        .expect("the suite's thread completes");
}
