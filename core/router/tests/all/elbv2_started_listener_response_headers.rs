// SPDX-License-Identifier: CC0-1.0

//! The response headers an Application Load Balancer's listener sends, on the emulator a
//! client STARTS: the built binary, on its own port, with request authentication on, every
//! control-plane call signed — and the answers read off the address the load balancer
//! published by a client that holds that address and nothing else, in front of a LAMBDA
//! target whose own answer carries headers of its own.
//!
//! RULE under test: **a listener applies its `routing.http.response.*` attributes to every
//! answer it sends, whatever produced that answer** — while
//! `routing.http.response.server.enabled` allows it the load balancer names ITSELF in the
//! `Server` header of the answer, in place of whatever the target said; once a caller removes
//! it the load balancer adds nothing under that name and the target's own `Server` header
//! reaches the client unchanged; and
//! `routing.http.response.strict_transport_security.header_value` carrying a value adds that
//! header once beside whatever the target already sent, while the empty string — the value
//! the collection reports until a caller writes one — adds nothing
//! (`ListenerAttribute$Key`, `ModifyListenerAttributes`, `DescribeListenerAttributes`).
//!
//! Why it is pinned HERE as well as in process: the sibling in-process suite
//! `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/all/alb_https_listener_response_headers.rs`
//! drives the same rule on a router it assembles in its own process, with a client it writes
//! itself. What is new here is that the answer is read by a STOCK HTTP client off a socket of
//! a process no test is inside, on an emulator whose front door verifies the credentials of
//! every control-plane call — and the answers come both from a function Lambda really runs
//! behind that listener and from the listener's own `fixed-response` action.
//!
//! The rows span what the rule generalises over: the three states the pair of attributes can
//! be in (never written, written, written back to the defaults) against the three kinds of
//! answer the listener sends (a target's answer carrying no headers of its own, a target's
//! answer carrying its own `Server` and its own `Strict-Transport-Security`, and an answer the
//! load balancer produced itself).

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::{Started, REGION};
use crate::elbv2_https_listener_on_a_started_emulator::{
    create_zone, exchange, issued_certificate, register_the_name, trusting, CUSTOM_NAME,
};
use crate::elbv2_published_address_enforces_its_web_acl::dialable_port;
use crate::elbv2_stack_rule_priority_move_is_served_as_settled::{LOOK, SETTLE_DEADLINE};
use crate::query_wire::{element, elements};

/// The API versions the two form wires this suite calls carry.
const EC2_VERSION: &str = "2016-11-15";
const ELB_VERSION: &str = "2015-12-01";

/// The two attributes this suite drives, as `ListenerAttribute$Key` spells them.
const SERVER_ENABLED: &str = "routing.http.response.server.enabled";
const HSTS_VALUE: &str = "routing.http.response.strict_transport_security.header_value";

/// What an Application Load Balancer names itself in the `Server` header of an answer it sends
/// while the switch allows it.
const LOAD_BALANCER_SERVER: &str = "awselb/2.0";

/// The value a caller configures the listener's `Strict-Transport-Security` header with.
const CONFIGURED_HSTS: &str = "max-age=31536000; includeSubDomains; preload";

/// The headers the TARGET sends on the path that carries its own: a `Server` of its own, which
/// the load balancer must leave alone once its own is removed, and an HSTS value of its own,
/// which the configured value travels BESIDE rather than replacing.
const TARGET_SERVER: &str = "gunicorn/20.1.0";
const TARGET_HSTS: &str = "max-age=60";

/// The names this suite's estate is created under.
const LOAD_BALANCER: &str = "started-header-alb";
const TARGET_GROUP: &str = "started-header-tg";
const FUNCTION: &str = "started-header-target";
const FUNCTION_STACK: &str = "started-header-target-stack";

/// What the listener's priority-10 rule answers itself, and on which path.
const FIXED_PATH: &str = "/fixed";
const FIXED_BODY: &str = "ALB-FIXED";

/// The two paths the TARGET answers: one carrying no headers of its own, one carrying both of
/// its own.
const BARE_PATH: &str = "/bare";
const OWN_PATH: &str = "/own";

/// How long one exchange on the published address may take.
const EXCHANGE_TIMEOUT: Duration = Duration::from_secs(10);

/// The handler the target runs: the path decides which headers of its OWN the answer carries.
const HANDLER_SOURCE: &str = r#"
def handler(event, context):
    path = (event.get("path") or "/").strip("/")
    if path == "own":
        return {
            "statusCode": 200,
            "headers": {
                "content-type": "text/plain",
                "server": "gunicorn/20.1.0",
                "strict-transport-security": "max-age=60",
            },
            "body": "TARGET:/own",
        }
    return {
        "statusCode": 200,
        "headers": {"content-type": "text/plain"},
        "body": "TARGET:/" + path,
    }
"#;

/// One member of a form body.
fn p(name: &str, value: &str) -> (String, String) {
    (name.to_string(), value.to_string())
}

/// One form-wire call that has to be served, answered with its XML body.
fn query(
    emulator: &Started,
    signing_name: &str,
    version: &str,
    action: &str,
    members: &[(String, String)],
) -> String {
    let borrowed: Vec<(&str, &str)> = members
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let (status, answered) = emulator.form_call(signing_name, version, action, &borrowed);
    assert_eq!(
        status, 200,
        "setup: {signing_name} {action} must answer 200, got {status} with {answered}; the \
         log:\n{}",
        emulator.log()
    );
    answered
}

/// One Amazon EC2 call of the setup.
fn ec2(emulator: &Started, action: &str, members: &[(String, String)]) -> String {
    query(emulator, "ec2", EC2_VERSION, action, members)
}

/// One Elastic Load Balancing call of the setup.
fn elbv2(emulator: &Started, action: &str, members: &[(String, String)]) -> String {
    query(
        emulator,
        "elasticloadbalancing",
        ELB_VERSION,
        action,
        members,
    )
}

/// The template the target is deployed by: CloudFormation archives the inline source into a
/// deployment package this emulator can run.
fn function_template() -> String {
    json!({
        "Transform": "AWS::Serverless-2016-10-31",
        "Resources": {
            "Target": {
                "Type": "AWS::Serverless::Function",
                "Properties": {
                    "FunctionName": FUNCTION,
                    "Runtime": "python3.12",
                    "Handler": "index.handler",
                    "Timeout": 30,
                    "InlineCode": HANDLER_SOURCE,
                },
            },
        },
    })
    .to_string()
}

/// Deploy the target as a stack of its own and answer the ARN Lambda reports for it, once that
/// service reports it `Active` — "the function is ready to be invoked"
/// (`FunctionConfiguration$State`), which is the condition this waits on.
fn given_function(emulator: &Started) -> String {
    let (status, text) = emulator.cloudformation(
        "CreateStack",
        &[
            ("StackName", FUNCTION_STACK),
            ("TemplateBody", &function_template()),
            ("Capabilities.member.1", "CAPABILITY_IAM"),
            ("Capabilities.member.2", "CAPABILITY_AUTO_EXPAND"),
        ],
    );
    assert_eq!(
        status, 200,
        "setup: CreateStack for the target must answer 200, got {status} with {text}"
    );
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) = emulator.call(
            "lambda",
            "GET",
            &format!("/2015-03-31/functions/{FUNCTION}"),
            &[],
            Vec::new(),
        );
        if status == 200 {
            let parsed: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            let configuration = &parsed["Configuration"];
            if configuration["State"].as_str() == Some("Active") {
                return configuration["FunctionArn"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
            }
        }
        assert!(
            Instant::now() < deadline,
            "setup: the target function never reached Active, last answer {status} {body}; the \
             log:\n{}",
            emulator.log()
        );
        std::thread::sleep(LOOK);
    }
}

/// The network the load balancer is placed in, built through Amazon EC2 itself so every id the
/// placement carries is one that service handed out. Answers `(subnet ids, security group id)`.
fn network(emulator: &Started) -> (Vec<String>, String) {
    let vpc = element(&ec2(emulator, "CreateVpc", &[p("CidrBlock", "10.77.0.0/16")]), "vpcId");
    let gateway = element(
        &ec2(emulator, "CreateInternetGateway", &[]),
        "internetGatewayId",
    );
    ec2(
        emulator,
        "AttachInternetGateway",
        &[p("InternetGatewayId", &gateway), p("VpcId", &vpc)],
    );
    let mut subnets = Vec::new();
    for (index, zone) in [format!("{REGION}a"), format!("{REGION}b")]
        .iter()
        .enumerate()
    {
        let created = ec2(
            emulator,
            "CreateSubnet",
            &[
                p("VpcId", &vpc),
                p("CidrBlock", &format!("10.77.{}.0/24", index + 1)),
                p("AvailabilityZone", zone),
            ],
        );
        subnets.push(element(&created, "subnetId"));
    }
    let security_group = element(
        &ec2(
            emulator,
            "CreateSecurityGroup",
            &[
                p("GroupName", LOAD_BALANCER),
                p("GroupDescription", "admits the clients of the listener"),
                p("VpcId", &vpc),
            ],
        ),
        "groupId",
    );
    ec2(
        emulator,
        "AuthorizeSecurityGroupIngress",
        &[
            p("GroupId", &security_group),
            p("IpPermissions.1.IpProtocol", "tcp"),
            p("IpPermissions.1.FromPort", "80"),
            p("IpPermissions.1.ToPort", "80"),
            p("IpPermissions.1.IpRanges.1.CidrIp", "0.0.0.0/0"),
        ],
    );
    (subnets, security_group)
}

/// The whole estate: the load balancer, the `lambda` target group the function is registered
/// in, the grant that admits the load balancer's invocation, the HTTP listener forwarding to
/// that group and the priority-10 rule that answers [`FIXED_PATH`] itself.
///
/// Answers `(the listener ARN, the address the load balancer published)`.
fn estate(emulator: &Started, function_arn: &str) -> (String, String) {
    let (subnets, security_group) = network(emulator);
    let mut create = vec![
        p("Name", LOAD_BALANCER),
        p("Type", "application"),
        p("Scheme", "internet-facing"),
        p("SecurityGroups.member.1", &security_group),
    ];
    for (index, subnet) in subnets.iter().enumerate() {
        create.push(p(&format!("Subnets.member.{}", index + 1), subnet));
    }
    let created = elbv2(emulator, "CreateLoadBalancer", &create);
    let load_balancer_arn = element(&created, "LoadBalancerArn");
    let published = element(&created, "DNSName");

    let group = elbv2(
        emulator,
        "CreateTargetGroup",
        &[p("Name", TARGET_GROUP), p("TargetType", "lambda")],
    );
    let group_arn = element(&group, "TargetGroupArn");

    let (status, granted) = emulator.call(
        "lambda",
        "POST",
        &format!("/2015-03-31/functions/{FUNCTION}/policy"),
        &[("content-type", "application/json")],
        json!({
            "StatementId": "elbv2-invoke",
            "Action": "lambda:InvokeFunction",
            "Principal": "elasticloadbalancing.amazonaws.com",
            "SourceArn": group_arn,
        })
        .to_string()
        .into_bytes(),
    );
    assert_eq!(
        status, 201,
        "setup: AddPermission must answer 201, got {status} with {granted}"
    );

    elbv2(
        emulator,
        "RegisterTargets",
        &[
            p("TargetGroupArn", &group_arn),
            p("Targets.member.1.Id", function_arn),
        ],
    );

    let listener = elbv2(
        emulator,
        "CreateListener",
        &[
            p("LoadBalancerArn", &load_balancer_arn),
            p("Protocol", "HTTP"),
            p("Port", "80"),
            p("DefaultActions.member.1.Type", "forward"),
            p("DefaultActions.member.1.TargetGroupArn", &group_arn),
        ],
    );
    let listener_arn = element(&listener, "ListenerArn");

    elbv2(
        emulator,
        "CreateRule",
        &[
            p("ListenerArn", &listener_arn),
            p("Priority", "10"),
            p("Conditions.member.1.Field", "path-pattern"),
            p("Conditions.member.1.Values.member.1", FIXED_PATH),
            p("Actions.member.1.Type", "fixed-response"),
            p("Actions.member.1.FixedResponseConfig.StatusCode", "200"),
            p(
                "Actions.member.1.FixedResponseConfig.ContentType",
                "text/plain",
            ),
            p(
                "Actions.member.1.FixedResponseConfig.MessageBody",
                FIXED_BODY,
            ),
        ],
    );
    (listener_arn, published)
}

/// The listener's whole attribute collection, as `DescribeListenerAttributes` reports it.
fn described_attributes(emulator: &Started, listener_arn: &str) -> Vec<(String, String)> {
    let answered = elbv2(
        emulator,
        "DescribeListenerAttributes",
        &[p("ListenerArn", listener_arn)],
    );
    attribute_pairs(&answered)
}

/// Write `attributes` onto the listener and answer the whole collection it reports back.
fn modify_attributes(
    emulator: &Started,
    listener_arn: &str,
    attributes: &[(&str, &str)],
) -> Vec<(String, String)> {
    let mut members = vec![p("ListenerArn", listener_arn)];
    for (index, (key, value)) in attributes.iter().enumerate() {
        members.push(p(&format!("Attributes.member.{}.Key", index + 1), key));
        members.push(p(&format!("Attributes.member.{}.Value", index + 1), value));
    }
    let answered = elbv2(emulator, "ModifyListenerAttributes", &members);
    attribute_pairs(&answered)
}

/// The `(Key, Value)` pairs an attribute collection's XML carries, in the order it carries
/// them.
fn attribute_pairs(body: &str) -> Vec<(String, String)> {
    let keys = elements(body, "Key");
    let values = elements(body, "Value");
    keys.into_iter().zip(values).collect()
}

/// The value `key` is reported at in a collection, or the empty string where the collection
/// reports no such attribute at all.
fn reported(collection: &[(String, String)], key: &str) -> String {
    collection
        .iter()
        .find(|(held, _value)| held == key)
        .map(|(_held, value)| value.clone())
        .unwrap_or_default()
}

/// One answered request off the published address: the status, the body, and every value the
/// answer carried under each of the two header names the rule is about.
struct Answered {
    status: u16,
    body: String,
    server: Vec<String>,
    hsts: Vec<String>,
}

/// Exchange one request for `path` on the published address with a stock HTTP client.
fn probe(client: &reqwest::blocking::Client, published: &str, path: &str) -> Answered {
    match client.get(format!("http://{published}{path}")).send() {
        Ok(answer) => {
            let status = answer.status().as_u16();
            let values = |name: &str| -> Vec<String> {
                answer
                    .headers()
                    .get_all(name)
                    .iter()
                    .map(|value| value.to_str().unwrap_or_default().to_string())
                    .collect()
            };
            let server = values("server");
            let hsts = values("strict-transport-security");
            Answered {
                status,
                body: answer.text().unwrap_or_default(),
                server,
                hsts,
            }
        }
        Err(error) => Answered {
            status: 0,
            body: format!("no answer: {error}"),
            server: Vec::new(),
            hsts: Vec::new(),
        },
    }
}

/// What one leg expects on one path: the body, the `Server` values and the HSTS values.
struct Expected {
    path: &'static str,
    body: &'static str,
    server: Vec<&'static str>,
    hsts: Vec<&'static str>,
}

/// The leg the pair of attributes at the values the collection carries them at answers: the
/// load balancer's own `Server` header on every path, no HSTS of the listener's, and the
/// target's own headers as the target wrote them.
fn defaults_leg() -> Vec<Expected> {
    vec![
        Expected {
            path: BARE_PATH,
            body: "TARGET:/bare",
            server: vec![LOAD_BALANCER_SERVER],
            hsts: Vec::new(),
        },
        Expected {
            path: OWN_PATH,
            body: "TARGET:/own",
            server: vec![LOAD_BALANCER_SERVER],
            hsts: vec![TARGET_HSTS],
        },
        Expected {
            path: FIXED_PATH,
            body: FIXED_BODY,
            server: vec![LOAD_BALANCER_SERVER],
            hsts: Vec::new(),
        },
    ]
}

/// The leg the switch removed and an HSTS value configured answers: no header of the load
/// balancer's own under that name anywhere, the configured value exactly once on every path,
/// and the target's own `Server` and own HSTS still passed through beside it.
fn configured_leg() -> Vec<Expected> {
    vec![
        Expected {
            path: BARE_PATH,
            body: "TARGET:/bare",
            server: Vec::new(),
            hsts: vec![CONFIGURED_HSTS],
        },
        Expected {
            path: OWN_PATH,
            body: "TARGET:/own",
            server: vec![TARGET_SERVER],
            hsts: vec![TARGET_HSTS, CONFIGURED_HSTS],
        },
        Expected {
            path: FIXED_PATH,
            body: FIXED_BODY,
            server: Vec::new(),
            hsts: vec![CONFIGURED_HSTS],
        },
    ]
}

/// Look at the address until every path of `leg` answers exactly what the leg expects, which
/// is how a client judges a configuration to be in force.
///
/// `exchanged` is how ONE answer is fetched — in the clear or over TLS — so both transports
/// are judged and reported by this one body and cannot drift in what they assert. `addressed`
/// names the address in the diagnosis.
fn assert_leg(
    case: &str,
    addressed: &str,
    leg: &[Expected],
    exchanged: impl Fn(&str) -> Answered,
) {
    let started = Instant::now();
    loop {
        let mut disagreed: Option<String> = None;
        for expected in leg {
            let answered = exchanged(expected.path);
            let matches = answered.status == 200
                && answered.body == expected.body
                && answered.server == expected.server
                && answered.hsts == expected.hsts;
            if !matches {
                disagreed = Some(format!(
                    "{} answered {} {:?} with Server {:?} and HSTS {:?}, expected 200 {:?} with \
                     Server {:?} and HSTS {:?}",
                    expected.path,
                    answered.status,
                    answered.body,
                    answered.server,
                    answered.hsts,
                    expected.body,
                    expected.server,
                    expected.hsts
                ));
                break;
            }
        }
        match disagreed {
            None => return,
            Some(detail) => assert!(
                started.elapsed() < SETTLE_DEADLINE,
                "case {case:?}: {addressed} must answer every path of this leg: {detail}"
            ),
        }
        std::thread::sleep(LOOK);
    }
}

/// The certificate the HTTPS listener below presents: one Certificate Manager ISSUED to this
/// account for a name it holds the registration and the hosted zone of, which is the only way
/// a listener presents a certificate of the account's own.
fn given_certificate(emulator: &Started) -> String {
    register_the_name(emulator);
    let zone = create_zone(emulator);
    let (arn, _leaf, _chain) = issued_certificate(emulator, &zone);
    arn
}

/// The chain Certificate Manager reports for `certificate_arn`, which is the ONLY trust
/// anchor the TLS probes below dial with: the listener has to present the certificate the
/// owning service issued.
fn certificate_chain(emulator: &Started, certificate_arn: &str) -> String {
    let (status, text) = emulator.call(
        "acm",
        "POST",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1"),
            ("x-amz-target", "CertificateManager.GetCertificate"),
        ],
        json!({ "CertificateArn": certificate_arn })
            .to_string()
            .into_bytes(),
    );
    assert_eq!(
        status, 200,
        "setup: GetCertificate must answer 200, got {status} with {text}"
    );
    let parsed: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    parsed["CertificateChain"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: GetCertificate reports no chain: {parsed}"))
        .to_string()
}

/// The HTTPS listener of the SAME load balancer: it terminates TLS under `certificate_arn`,
/// forwards to the same target group as the listener in the clear, and answers [`FIXED_PATH`]
/// itself out of a rule of its own. Answers its ARN.
fn secure_listener(emulator: &Started, published: &str, certificate_arn: &str) -> String {
    let described = elbv2(
        emulator,
        "DescribeLoadBalancers",
        &[p("Names.member.1", LOAD_BALANCER)],
    );
    let load_balancer_arn = element(&described, "LoadBalancerArn");
    assert!(
        described.contains(&format!("<DNSName>{published}</DNSName>")),
        "setup: the load balancer must still publish {published}, got {described}"
    );
    let group = elbv2(
        emulator,
        "DescribeTargetGroups",
        &[p("Names.member.1", TARGET_GROUP)],
    );
    let group_arn = element(&group, "TargetGroupArn");
    let listener = elbv2(
        emulator,
        "CreateListener",
        &[
            p("LoadBalancerArn", &load_balancer_arn),
            p("Protocol", "HTTPS"),
            p("Port", "443"),
            p("Certificates.member.1.CertificateArn", certificate_arn),
            p("DefaultActions.member.1.Type", "forward"),
            p("DefaultActions.member.1.TargetGroupArn", &group_arn),
        ],
    );
    let listener_arn = element(&listener, "ListenerArn");
    elbv2(
        emulator,
        "CreateRule",
        &[
            p("ListenerArn", &listener_arn),
            p("Priority", "10"),
            p("Conditions.member.1.Field", "path-pattern"),
            p("Conditions.member.1.Values.member.1", FIXED_PATH),
            p("Actions.member.1.Type", "fixed-response"),
            p("Actions.member.1.FixedResponseConfig.StatusCode", "200"),
            p(
                "Actions.member.1.FixedResponseConfig.ContentType",
                "text/plain",
            ),
            p(
                "Actions.member.1.FixedResponseConfig.MessageBody",
                FIXED_BODY,
            ),
        ],
    );
    listener_arn
}

/// Exchange one request for `path` over TLS on the published address, asking for the name the
/// certificate covers, and read the answer off the connection.
fn tls_probe(port: u16, trust: &Arc<rustls::ClientConfig>, path: &str) -> Answered {
    let asked_for = rustls::pki_types::ServerName::try_from(CUSTOM_NAME)
        .expect("the certificate's name is a server name")
        .to_owned();
    let request =
        format!("GET {path} HTTP/1.1\r\nHost: {CUSTOM_NAME}\r\nConnection: close\r\n\r\n");
    match exchange(port, asked_for, Arc::clone(trust), &request) {
        Ok(served) => answered_of(&served.answer),
        Err(error) => Answered {
            status: 0,
            body: format!("no answer: {error}"),
            server: Vec::new(),
            hsts: Vec::new(),
        },
    }
}

/// One answer read off a TLS connection, split into the status, the body and the values it
/// carries under each of the two header names the rule is about.
fn answered_of(text: &str) -> Answered {
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((text, ""));
    let mut lines = head.lines();
    let status = lines
        .next()
        .unwrap_or_default()
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or_default();
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_string()))
        .collect();
    let values = |name: &str| -> Vec<String> {
        headers
            .iter()
            .filter(|(held, _value)| held == name)
            .map(|(_held, value)| value.clone())
            .collect()
    };
    Answered {
        status,
        body: body.to_string(),
        server: values("server"),
        hsts: values("strict-transport-security"),
    }
}

/// RULE: the listener's response-header attributes decide the headers of every answer it
/// sends — a target's and its own — read off the published address by a stock client in all
/// three states the pair of attributes can be in.
#[test]
fn a_started_listeners_response_header_attributes_decide_every_answer_it_sends() {
    let emulator = Started::start();
    let function_arn = given_function(&emulator);
    let (listener_arn, published) = estate(&emulator, &function_arn);
    let client = reqwest::blocking::Client::builder()
        .timeout(EXCHANGE_TIMEOUT)
        .build()
        .expect("a client that dials a plaintext address");

    // The two ways one answer is fetched: in the clear with a stock pooled client, and — once
    // the HTTPS listener below exists — over TLS at the same published address.
    let in_the_clear = |path: &str| probe(&client, &published, path);
    let addressed = format!("http://{published}");

    // LEG 0 — the defaults: the collection reports the switch on and no HSTS value, so every
    // answer carries the load balancer's own `Server` header and no HSTS of the listener's,
    // while the target's own headers travel as the target wrote them.
    let case = "the defaults";
    let collection = described_attributes(&emulator, &listener_arn);
    assert_eq!(
        (
            reported(&collection, SERVER_ENABLED),
            reported(&collection, HSTS_VALUE)
        ),
        ("true".to_string(), String::new()),
        "case {case:?}: expected {SERVER_ENABLED} to default on and {HSTS_VALUE} to default to \
         no value, got {collection:?}"
    );
    assert_leg(case, &addressed, &defaults_leg(), in_the_clear);

    // LEG 1 — the switch removed and an HSTS value configured: no header of the load
    // balancer's own under that name anywhere, the configured value exactly once on every
    // path, and the target's own `Server` and own HSTS still passed through beside it.
    let case = "the configured pair";
    let written = modify_attributes(
        &emulator,
        &listener_arn,
        &[(SERVER_ENABLED, "false"), (HSTS_VALUE, CONFIGURED_HSTS)],
    );
    assert_eq!(
        (
            reported(&written, SERVER_ENABLED),
            reported(&written, HSTS_VALUE)
        ),
        ("false".to_string(), CONFIGURED_HSTS.to_string()),
        "case {case:?}: expected the write to be reported back, got {written:?}"
    );
    assert_leg(case, &addressed, &configured_leg(), in_the_clear);

    // LEG 2 — both attributes written back to the values the collection carries them at: the
    // defaults return.
    let case = "the restored pair";
    let restored = modify_attributes(
        &emulator,
        &listener_arn,
        &[(SERVER_ENABLED, "true"), (HSTS_VALUE, "")],
    );
    assert_eq!(
        (
            reported(&restored, SERVER_ENABLED),
            reported(&restored, HSTS_VALUE)
        ),
        ("true".to_string(), String::new()),
        "case {case:?}: expected the write to be reported back, got {restored:?}"
    );
    assert_leg(case, &addressed, &defaults_leg(), in_the_clear);

    // Nothing the reads above did changed the collection: serving a request writes no
    // attribute.
    let after = described_attributes(&emulator, &listener_arn);
    assert_eq!(
        (
            reported(&after, SERVER_ENABLED),
            reported(&after, HSTS_VALUE)
        ),
        ("true".to_string(), String::new()),
        "case \"after the probes\": the collection must still report what the last write left, \
         got {after:?}"
    );

    // ...and the same rule over the transport the recorded flow used: an HTTPS listener of the
    // SAME load balancer, terminating TLS under a certificate the account holds, in front of
    // the same target. A connection in the clear reaches the HTTP listener and an encrypted one
    // reaches this one, so the two listeners' collections are read and written on their own.
    let certificate_arn = given_certificate(&emulator);
    let secure_arn = secure_listener(&emulator, &published, &certificate_arn);
    let port = dialable_port("the address the load balancer published", &published);
    let trust = trusting(&certificate_chain(&emulator, &certificate_arn));
    let under_tls = |path: &str| tls_probe(port, &trust, path);
    let secured = format!("the HTTPS listener at {published}");

    let case = "the defaults over TLS";
    let collection = described_attributes(&emulator, &secure_arn);
    assert_eq!(
        (
            reported(&collection, SERVER_ENABLED),
            reported(&collection, HSTS_VALUE)
        ),
        ("true".to_string(), String::new()),
        "case {case:?}: a listener of its own carries its own collection, at the values the \
         collection carries them at, got {collection:?}"
    );
    assert_leg(case, &secured, &defaults_leg(), under_tls);

    let case = "the configured pair over TLS";
    let written = modify_attributes(
        &emulator,
        &secure_arn,
        &[(SERVER_ENABLED, "false"), (HSTS_VALUE, CONFIGURED_HSTS)],
    );
    assert_eq!(
        (
            reported(&written, SERVER_ENABLED),
            reported(&written, HSTS_VALUE)
        ),
        ("false".to_string(), CONFIGURED_HSTS.to_string()),
        "case {case:?}: expected the write to be reported back, got {written:?}"
    );
    assert_leg(case, &secured, &configured_leg(), under_tls);
    // The attributes are the LISTENER's: the connection in the clear still reaches the other
    // listener, whose collection nothing wrote.
    assert_leg(
        "the listener in the clear beside it",
        &addressed,
        &defaults_leg(),
        in_the_clear,
    );

    let case = "the restored pair over TLS";
    modify_attributes(
        &emulator,
        &secure_arn,
        &[(SERVER_ENABLED, "true"), (HSTS_VALUE, "")],
    );
    assert_leg(case, &secured, &defaults_leg(), under_tls);
}
