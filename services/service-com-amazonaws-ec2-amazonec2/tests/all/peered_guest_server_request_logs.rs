// SPDX-License-Identifier: CC0-1.0

//! What a guest's own HTTP server RECORDS about the requests it answered, driven over the wire
//! the service speaks (`ec2Query`, through the crate's shared [`super::ec2_query`] harness) for
//! the control plane and from inside the machines themselves for the data plane.
//!
//! RULE: a server a guest's own program started logs ONE LINE for every request it answers —
//! whoever made it — on the stream the command that started it gave it, so where that command
//! sent the stream to a file of the machine the line lands in that file: a request carried to
//! the machine across an accepted VPC peering whose peer route both route tables hold leaves a
//! line on the machine that ANSWERED it, exactly as a request a program of that machine made
//! over its own loopback interface does.
//!
//! The rows differ along what the rule generalises over: WHERE the request came from (the
//! machine's own loopback interface, its own interface address, the guest of the peered VPC, in
//! both directions), WHICH FORM the command sent the server's stream in (the whole output with
//! the diagnostics duplicated onto it, standard error alone, and nowhere at all — where nothing
//! of the machine keeps the line), and WHAT was answered (a document the served root holds, and
//! a path it holds nothing at).
//!
//! Nothing here waits a fixed time: the spans it crosses — the launch's move to `running`, the
//! guest's first boot, the peering's move to `pending-acceptance` and then to `active` — are
//! stored due instants, so each step LOOKS AGAIN until the condition holds or [`DEADLINE`]
//! passes, and no assertion is made about elapsed time.

use std::sync::Arc;
use std::time::{Duration, Instant};

use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The ports each machine starts the interpreter's HTTP server module on, the directory they
/// serve and the document each machine's own program writes in it.
///
/// One port per form the command that starts the module can send its stream in: the appending
/// redirection of the whole output with the diagnostics duplicated onto it, the appending
/// redirection of standard ERROR alone, and no redirection at all.
const BOTH_STREAMS_PORT: &str = "8080";
const ERROR_STREAM_PORT: &str = "8081";
const NO_STREAM_PORT: &str = "8082";
const SERVED_PORTS: &str = "8080-8082";
const MODULE_ROOT: &str = "/srv/app";
const SERVED_PATH: &str = "nonce";

/// The files those commands send those streams to, which is therefore where each of those
/// servers' own request log lands — and nowhere for the server whose command sent its stream
/// nowhere.
const BOTH_STREAMS_LOG: &str = "/var/log/listener.log";
const ERROR_STREAM_LOG: &str = "/var/log/listener-errors.log";

/// How long a step is given for a condition the store's own clock owes, and how often it looks
/// again. Generous on purpose: every span is a stored due instant and nothing sleeps for one, so
/// all this bound is for is that a move that never comes fails instead of hanging.
const DEADLINE: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(25);

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One `action` call that must be served, answered as the response body.
async fn ok(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(String, String)],
) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} must succeed, got {status}: {body}"
    );
    body
}

/// The first `<name>` element of `body`, or a panic naming the case.
fn only(case: &str, action: &str, body: &str, name: &str) -> String {
    element(body, name)
        .unwrap_or_else(|| panic!("case {case:?}: {action} must report {name}, got {body}"))
}

/// One VPC with a subnet, a route table associated with it and a security group admitting the
/// peer's range on the served ports.
struct Network {
    vpc: String,
    subnet: String,
    group: String,
    route_table: String,
}

/// The address each side's machine answers at, pinned so a probe of the other side names it.
const LEFT_ADDRESS: &str = "10.61.1.10";
const RIGHT_ADDRESS: &str = "10.62.1.10";

/// One side of the peering as this suite drives it.
struct Side {
    /// How assertions name it.
    name: &'static str,
    /// The route table of its subnet, which the peer route goes into.
    route_table: String,
    /// The address range of the VPC on the OTHER side, which that route is written for.
    peer_cidr: &'static str,
    /// Its machine.
    instance: String,
    /// The document its servers serve out of the directory they were given.
    served: String,
}

/// Build the network above in `cidr`, admitting `peer_cidr`.
async fn network(
    router: &MultiServiceRouter,
    case: &'static str,
    cidr: &str,
    subnet_cidr: &str,
    peer_cidr: &str,
) -> Network {
    let body = ok(router, case, "CreateVpc", &[p("CidrBlock", cidr)]).await;
    let vpc = only(case, "CreateVpc", &body, "vpcId");
    let body = ok(
        router,
        case,
        "CreateSubnet",
        &[
            p("VpcId", &vpc),
            p("CidrBlock", subnet_cidr),
            p("AvailabilityZone", format!("{REGION}a")),
        ],
    )
    .await;
    let subnet = only(case, "CreateSubnet", &body, "subnetId");
    let body = ok(router, case, "CreateRouteTable", &[p("VpcId", &vpc)]).await;
    let route_table = only(case, "CreateRouteTable", &body, "routeTableId");
    ok(
        router,
        case,
        "AssociateRouteTable",
        &[p("RouteTableId", &route_table), p("SubnetId", &subnet)],
    )
    .await;
    let body = ok(
        router,
        case,
        "CreateSecurityGroup",
        &[
            p("VpcId", &vpc),
            p("GroupName", format!("{case}-peered")),
            p("GroupDescription", "admits the peer on the served ports"),
        ],
    )
    .await;
    let group = only(case, "CreateSecurityGroup", &body, "groupId");
    // "you must also ensure that the security groups … allow the traffic" (the Amazon VPC
    // peering guide): each machine is reached from the peer's range on the ports its servers
    // listen on, and on nothing else.
    let (first, last) = SERVED_PORTS
        .split_once('-')
        .expect("the served ports are a range");
    ok(
        router,
        case,
        "AuthorizeSecurityGroupIngress",
        &[
            p("GroupId", &group),
            p("IpPermissions.1.IpProtocol", "tcp"),
            p("IpPermissions.1.FromPort", first),
            p("IpPermissions.1.ToPort", last),
            p("IpPermissions.1.IpRanges.1.CidrIp", peer_cidr),
        ],
    )
    .await;
    Network {
        vpc,
        subnet,
        group,
        route_table,
    }
}

/// Launch one machine into `network` at `address`, and answer its instance id.
async fn launch(
    router: &MultiServiceRouter,
    case: &'static str,
    image_id: &str,
    network: &Network,
    address: &str,
) -> String {
    let body = ok(
        router,
        case,
        "RunInstances",
        &[
            p("ImageId", image_id),
            p("InstanceType", "t3.micro"),
            p("MinCount", "1"),
            p("MaxCount", "1"),
            p("SubnetId", &network.subnet),
            p("SecurityGroupId.1", &network.group),
            p("PrivateIpAddress", address),
        ],
    )
    .await;
    only(case, "RunInstances", &body, "instanceId")
}

/// Look again until that peering connection reports `wanted` as its state.
async fn peering_reaches(router: &MultiServiceRouter, case: &str, connection: &str, wanted: &str) {
    let until = Instant::now() + DEADLINE;
    loop {
        let body = ok(
            router,
            case,
            "DescribeVpcPeeringConnections",
            &[p("VpcPeeringConnectionId.1", connection)],
        )
        .await;
        if elements(&body, "code").iter().any(|code| code == wanted) {
            return;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected {connection} to reach {wanted:?}, last read {body}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Look again until the guest of `instance_id` performs a program at all — which is a machine
/// that is running and whose operating system has come up.
async fn when_booted(engine: &Arc<engine::InMemoryEngine>, case: &str, instance_id: &str) {
    let until = Instant::now() + DEADLINE;
    loop {
        let performed = {
            let store = engine.state::<Ec2State>();
            let mut guard = store.lock();
            guard.run_in_instance_guest(instance_id, &["true".to_string()])
        };
        if performed.is_some() {
            return;
        }
        assert!(
            Instant::now() < until,
            "case {case:?}: expected the guest of {instance_id} to come up"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Perform `script` in the guest of `instance_id` as one script, and answer what it wrote on
/// standard output.
fn ran(
    engine: &Arc<engine::InMemoryEngine>,
    case: &str,
    instance_id: &str,
    script: &[String],
) -> Vec<String> {
    let store = engine.state::<Ec2State>();
    let mut guard = store.lock();
    let run = guard
        .run_in_instance_guest(instance_id, script)
        .unwrap_or_else(|| panic!("case {case:?}: the running guest performs {script:?}"));
    run.output
}

/// The lines the guest of `instance_id` holds at `path` — empty for a machine holding nothing
/// there.
fn log_lines(engine: &Arc<engine::InMemoryEngine>, instance_id: &str, path: &str) -> Vec<String> {
    let store = engine.state::<Ec2State>();
    let guard = store.lock();
    guard
        .read_in_instance_guest(instance_id, path)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

/// One probe of the table: who makes it, what it asks for, and which log must gain the line for
/// it.
struct Probe {
    case: &'static str,
    /// The side whose guest makes the request, and the address, port and path it addresses.
    from: usize,
    host: &'static str,
    port: &'static str,
    path: &'static str,
    /// The side whose server answers it, whose own storage holds that log.
    answered_by: usize,
    /// The file the line must land in — `None` for a server the command that started it sent
    /// its stream nowhere, whose lines nothing of the machine keeps.
    log: Option<&'static str>,
    /// The address that line has to name as the one the request came from, and the status the
    /// server answered.
    client: &'static str,
    status: u16,
}

/// The rule, over the rows above.
#[tokio::test]
async fn a_guests_server_logs_every_request_it_answers_whoever_made_it() {
    let (router, engine) = super::ec2_query::emulator();
    let image_id = {
        let store = engine.state::<Ec2State>();
        let mut guard = store.lock();
        guard.insert_image(ImageSpec {
            name: "al2023-ami-2023.6.20241111.0-kernel-6.1-x86_64".to_string(),
            ..ImageSpec::default()
        })
    };

    let left_network =
        network(&router, "left", "10.61.0.0/16", "10.61.1.0/24", "10.62.0.0/16").await;
    let right_network = network(
        &router,
        "right",
        "10.62.0.0/16",
        "10.62.1.0/24",
        "10.61.0.0/16",
    )
    .await;

    // The peering itself: requested, waiting for its accepter, then accepted — read back
    // through the describe each time.
    let body = ok(
        &router,
        "peering",
        "CreateVpcPeeringConnection",
        &[
            p("VpcId", &left_network.vpc),
            p("PeerVpcId", &right_network.vpc),
        ],
    )
    .await;
    let connection = only(
        "peering",
        "CreateVpcPeeringConnection",
        &body,
        "vpcPeeringConnectionId",
    );
    peering_reaches(&router, "peering", &connection, "pending-acceptance").await;
    ok(
        &router,
        "peering",
        "AcceptVpcPeeringConnection",
        &[p("VpcPeeringConnectionId", &connection)],
    )
    .await;
    peering_reaches(&router, "peering", &connection, "active").await;

    let left_instance = launch(&router, "left", &image_id, &left_network, LEFT_ADDRESS).await;
    let right_instance = launch(&router, "right", &image_id, &right_network, RIGHT_ADDRESS).await;
    let sides = [
        Side {
            name: "left",
            route_table: left_network.route_table,
            peer_cidr: "10.62.0.0/16",
            instance: left_instance,
            served: "left-nonce-6101".to_string(),
        },
        Side {
            name: "right",
            route_table: right_network.route_table,
            peer_cidr: "10.61.0.0/16",
            instance: right_instance,
            served: "right-nonce-6201".to_string(),
        },
    ];
    // "to send private IPv4 traffic from your instance to an instance in a peer VPC, you must
    // add a route to the route table" (`CreateRoute`) — and the traffic is carried only while
    // BOTH tables hold one, so each side gets its own.
    for side in &sides {
        ok(
            &router,
            side.name,
            "CreateRoute",
            &[
                p("RouteTableId", &side.route_table),
                p("DestinationCidrBlock", side.peer_cidr),
                p("VpcPeeringConnectionId", &connection),
            ],
        )
        .await;
    }
    // Both machines come up on their own clock, so each is waited for after both were launched.
    for side in &sides {
        when_booted(&engine, side.name, &side.instance).await;
    }
    // What each machine SERVES: the interpreter's HTTP server module over a directory its own
    // program wrote the document into, started three times — once with the whole of its output
    // sent to a file of the machine, once with its standard ERROR alone sent to another, and
    // once with its streams sent nowhere at all.
    for side in &sides {
        ran(
            &engine,
            side.name,
            &side.instance,
            &[
                format!("mkdir -p {MODULE_ROOT}"),
                format!("echo {} > {MODULE_ROOT}/{SERVED_PATH}", side.served),
                format!(
                    "python3 -m http.server {BOTH_STREAMS_PORT} --directory {MODULE_ROOT} >> \
                     {BOTH_STREAMS_LOG} 2>&1 &"
                ),
                format!(
                    "python3 -m http.server {ERROR_STREAM_PORT} --directory {MODULE_ROOT} 2>> \
                     {ERROR_STREAM_LOG} &"
                ),
                format!(
                    "python3 -m http.server {NO_STREAM_PORT} --directory {MODULE_ROOT} &"
                ),
            ],
        );
    }

    let probes = [
        Probe {
            case: "a request a program of the machine made over its own loopback interface",
            from: 1,
            host: "127.0.0.1",
            port: BOTH_STREAMS_PORT,
            path: SERVED_PATH,
            answered_by: 1,
            log: Some(BOTH_STREAMS_LOG),
            client: "127.0.0.1",
            status: 200,
        },
        Probe {
            case: "a request it made to the address its own interface answers at",
            from: 1,
            host: RIGHT_ADDRESS,
            port: BOTH_STREAMS_PORT,
            path: SERVED_PATH,
            answered_by: 1,
            log: Some(BOTH_STREAMS_LOG),
            client: RIGHT_ADDRESS,
            status: 200,
        },
        Probe {
            case: "a request the guest of the peered VPC made across the peering",
            from: 0,
            host: RIGHT_ADDRESS,
            port: BOTH_STREAMS_PORT,
            path: SERVED_PATH,
            answered_by: 1,
            log: Some(BOTH_STREAMS_LOG),
            client: LEFT_ADDRESS,
            status: 200,
        },
        Probe {
            case: "a path across the peering the served root holds nothing at",
            from: 0,
            host: RIGHT_ADDRESS,
            port: BOTH_STREAMS_PORT,
            path: "missing-document",
            answered_by: 1,
            log: Some(BOTH_STREAMS_LOG),
            client: LEFT_ADDRESS,
            status: 404,
        },
        Probe {
            case: "a request across the peering to the server whose diagnostics alone were \
                   redirected",
            from: 0,
            host: RIGHT_ADDRESS,
            port: ERROR_STREAM_PORT,
            path: SERVED_PATH,
            answered_by: 1,
            log: Some(ERROR_STREAM_LOG),
            client: LEFT_ADDRESS,
            status: 200,
        },
        Probe {
            case: "a request across the peering to the server whose streams were sent nowhere",
            from: 0,
            host: RIGHT_ADDRESS,
            port: NO_STREAM_PORT,
            path: SERVED_PATH,
            answered_by: 1,
            log: None,
            client: LEFT_ADDRESS,
            status: 200,
        },
        Probe {
            case: "a request the other way across the peering",
            from: 1,
            host: LEFT_ADDRESS,
            port: BOTH_STREAMS_PORT,
            path: SERVED_PATH,
            answered_by: 0,
            log: Some(BOTH_STREAMS_LOG),
            client: RIGHT_ADDRESS,
            status: 200,
        },
    ];

    for probe in &probes {
        let from = &sides[probe.from];
        let answering = &sides[probe.answered_by];
        // Every log a server of the answering machine writes into, so a row that expects NO
        // line is held to all of them rather than to one.
        let logs = [BOTH_STREAMS_LOG, ERROR_STREAM_LOG];
        let before: Vec<Vec<String>> = logs
            .iter()
            .map(|log| log_lines(&engine, &answering.instance, log))
            .collect();
        let written = ran(
            &engine,
            probe.case,
            &from.instance,
            &[format!(
                "curl -s -m 8 -w '%{{http_code}}' http://{}:{}/{}",
                probe.host, probe.port, probe.path
            )],
        )
        .join("\n");
        assert!(
            written.contains(&probe.status.to_string()),
            "case {:?}: expected the client to report the status the server answered ({}), got \
             {written:?}",
            probe.case,
            probe.status
        );
        let after: Vec<Vec<String>> = logs
            .iter()
            .map(|log| log_lines(&engine, &answering.instance, log))
            .collect();
        for ((log, before), after) in logs.iter().zip(&before).zip(&after) {
            let gained = probe.log == Some(*log);
            assert_eq!(
                after.len(),
                before.len() + usize::from(gained),
                "case {:?}: {log} must gain {} line for the request, went from {before:?} to \
                 {after:?}",
                probe.case,
                if gained { "exactly one" } else { "no" }
            );
        }
        let Some(log) = probe.log else {
            // A server the command that started it sent its stream NOWHERE keeps no line for
            // the request anywhere, which the two counts above have just shown.
            continue;
        };
        let after = log_lines(&engine, &answering.instance, log);
        let logged = after
            .last()
            .unwrap_or_else(|| panic!("case {:?}: the log has a last line", probe.case));
        // The module's own handler writes the address, the request line it received, the status
        // it answered and the `-` it states for the size of every request it logs.
        let request = format!("\"GET /{} HTTP/1.1\" {} -", probe.path, probe.status);
        assert!(
            logged.starts_with(&format!("{} - - [", probe.client)),
            "case {:?}: expected the line to name the address the request came from ({}), got \
             {logged:?}",
            probe.case,
            probe.client
        );
        assert!(
            logged.ends_with(&request),
            "case {:?}: expected the line to end as that server's own format writes it \
             ({request:?}), got {logged:?}",
            probe.case
        );
    }
}
