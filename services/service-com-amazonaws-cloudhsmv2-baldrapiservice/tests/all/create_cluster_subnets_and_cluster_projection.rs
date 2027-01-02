// SPDX-License-Identifier: CC0-1.0

//! `CreateCluster` refuses what its model and its network refuse, and the `Cluster` both
//! it and `DescribeClusters` project.
//!
//! Four rules are covered, each over a table rather than over one request:
//!
//! 1. A request that violates the modelled input shape is refused `400`
//!    `CloudHsmInvalidRequestException` — the one error this model declares for a request
//!    that "is not a valid request" — carrying the AWS input-validation envelope in the
//!    `Message` member every error shape of this model declares. Rows span the constraint
//!    classes the input shape declares: a missing `@required` member, `@pattern` on a
//!    member and on a list's elements, `@length` on a list at each bound, an enum's value
//!    set, and two violations in one request.
//! 2. `SubnetIds` is resolved against the subnets the ACCOUNT has — EC2's resources, read
//!    back from EC2 itself — so an identifier it holds no subnet for is refused `400`
//!    `CloudHsmResourceNotFoundException` with AWS's sentence for that resource, and a
//!    cluster is stored only for subnets the account really has.
//! 3. The `Cluster` both answers project carries `Certificates` — the empty structure
//!    until the cluster is initialized — and a `VpcId` and `SubnetMapping` read off what
//!    EC2 reports for the requested subnets.
//! 4. An `HsmType` no cluster can be created with is refused before the subnets are
//!    resolved at all.
//! 5. `SubnetIds` names a SET of subnets: an identifier repeated in it names the subnet it
//!    already named, so the request is served and the cluster is placed once in that
//!    subnet, while two DIFFERENT subnets of one Availability Zone are refused.
//! 6. Rule 1 holds in either protocol this model declares: the same request is refused
//!    with the same code and the same words over the RPC v2 CBOR wire, in that wire's own
//!    envelope.
//! 7. Every structure this service projects stays inside the shape the model declares for
//!    it: a `Cluster`, its `Hsm`s, its `Certificates`, its `BackupRetentionPolicy` and its
//!    `Tag`s carry only the members their shapes declare, each enum-valued member reports
//!    a value its enum declares (asserted against the value sets rendered FROM the model,
//!    so a name this service spells by hand and the model no longer declares fails), and
//!    every value this service mints for one satisfies that member's modelled constraint.
//!    An identifier it mints satisfies more than that constraint: a modelled id pattern is
//!    a wide ACCEPTANCE pattern, while an id the service hands back is one it ISSUED, so
//!    every `ClusterId` and `HsmId` projected here is of the issued form as well.
//! 8. `Cluster$SecurityGroup` names a security group the owner of security groups REALLY
//!    holds: created in the VPC the cluster was placed in, named and described after that
//!    cluster, admitting only itself on the ports an HSM client reaches an HSM on — and
//!    released in that owner when the cluster is deleted.
//!
//! Every case drives the real wire path (`POST /` with
//! `X-Amz-Target: BaldrApiService.<Operation>` through the multi-service router, or
//! `POST /service/BaldrApiService/operation/<Operation>` for the CBOR one), so what
//! is asserted is what a client sees, body and HTTP status included.

use std::collections::BTreeMap;

use aws_sdk_ec2::error::ProvideErrorMetadata as _;
use serde_json::{json, Value};

use service_com_amazonaws_cloudhsmv2_baldrapiservice::ops::types::shared_types::{
    BACKUP_POLICY_VALUES, BACKUP_RETENTION_TYPE_VALUES, CLUSTER_MODE_VALUES, CLUSTER_STATE_VALUES,
    HSM_STATE_VALUES, NETWORK_TYPE_VALUES,
};

use crate::cluster_lifecycle::{
    claim, error_code, is_hex_id, is_issued_id, is_modelled_id, poll_until, Emulator, REGION,
    SMITHY_PROTOCOL,
};

/// The value the `smithy-protocol` header carries on every request and response of the
/// RPC v2 CBOR wire this model declares beside its awsJson1_1 one.
const RPC_V2_CBOR: &str = SMITHY_PROTOCOL.1;

/// The `Message` member every error shape of this model declares — where a failure's text
/// is, whichever layer produced it.
fn error_message(response: &Value) -> String {
    response
        .get("Message")
        .and_then(Value::as_str)
        .unwrap_or("<no Message>")
        .to_string()
}

/// The modelled error this service answers a request that violates its input shape with.
const INVALID_REQUEST: &str = "CloudHsmInvalidRequestException";

/// The modelled error it answers a request naming a resource it cannot find with.
const NOT_FOUND: &str = "CloudHsmResourceNotFoundException";

/// A subnet id inside the modelled `^subnet-[0-9a-fA-F]{8,17}$` that no account holds.
const UNHELD_SUBNET: &str = "subnet-aaaaaaaaaaaaaaaa";

/// A second one, so a row can name two.
const OTHER_UNHELD_SUBNET: &str = "subnet-bbbbbbbbbbbbbbbb";

/// The `HsmType` pattern as a refusal of this service QUOTES it: the expression the model
/// declares (`smithy_query(query="operation",operation="CreateCluster")`,
/// `^((p|)hsm[0-9][a-z.]*\.[a-zA-Z]+)$`) without the whole-value anchors, which are how
/// Smithy turns a find into a whole-string match rather than part of the expression a
/// value has to satisfy.
const HSM_TYPE_PATTERN: &str = r"((p|)hsm[0-9][a-z.]*\.[a-zA-Z]+)";

/// The `SubnetId` pattern quoted the same way
/// (`smithy_query(query="shape",shape="SubnetIds")`, `^subnet-[0-9a-fA-F]{8,17}$`).
const SUBNET_ID_PATTERN: &str = "subnet-[0-9a-fA-F]{8,17}";

#[tokio::test]
async fn a_request_outside_the_modelled_input_shape_is_refused_as_an_invalid_request() {
    let emulator = Emulator::new();
    let subnets = emulator.subnet_ids_in(REGION).await;
    let held = subnets[0].clone();

    for (case, body, expected) in modelled_input_refusal_rows(&held) {
        let (status, response) = emulator.call("CreateCluster", &body).await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, INVALID_REQUEST),
            "case {case:?}: expected 400 {INVALID_REQUEST}, got {status} {response}"
        );
        assert_eq!(
            error_message(&response),
            expected,
            "case {case:?}: expected the AWS validation envelope, got {response}"
        );
    }
}

/// RULE: a request is refused for the same reason, with the same code and in the same
/// words whichever of the two protocols this model declares carries it — the refusal is a
/// property of the modelled input shape, not of the envelope the request arrived in. Only
/// the envelope differs: a CBOR map rather than a JSON object, with the text under the same
/// `Message` member every error shape of this model declares.
///
/// The rows are the ones above, so the two wires cannot drift into two sets of words; what
/// varies is the protocol, which is what this rule generalises over. A clause quoting a
/// list proves more than the wording: the collecting walk that states the submitted
/// collection read the request with the CBOR codec, so the value it quotes is the one that
/// request really carried.
#[tokio::test]
async fn the_same_request_is_refused_in_the_same_words_over_the_rpcv2_cbor_wire() {
    let emulator = Emulator::new();
    let subnets = emulator.subnet_ids_in(REGION).await;
    let held = subnets[0].clone();

    for (case, body, expected) in modelled_input_refusal_rows(&held) {
        let (status, protocol, response) = emulator.call_cbor("CreateCluster", &body).await;
        assert_eq!(
            (status, protocol.as_str(), error_code(&response).as_str()),
            (400, RPC_V2_CBOR, INVALID_REQUEST),
            "case {case:?}: expected 400 {INVALID_REQUEST} in the rpcv2Cbor envelope, got \
             {status} {protocol:?} {response}"
        );
        assert_eq!(
            error_message(&response),
            expected,
            "case {case:?}: expected the AWS validation envelope, got {response}"
        );
        assert!(
            response.get("message").is_none(),
            "case {case:?}: the text must be carried under ONE member, got {response}"
        );
    }
}

/// One request that violates the modelled input shape, and the whole message it must be
/// refused with. The message is the AWS input-validation envelope: `<n> validation
/// error(s) detected: ` over one clause per violated constraint, naming the member as a
/// path spells it and the requirement it failed.
///
/// `held` is a subnet the account really has, so a row about ANOTHER member is refused for
/// that member alone.
///
/// Rows span the constraint classes the input shape declares: a missing `@required`
/// member, `@pattern` on a member and on a list's elements, `@length` on a list at each
/// bound, an enum's value set, and two violations in one request.
fn modelled_input_refusal_rows(held: &str) -> Vec<(&'static str, Value, String)> {
    vec![
        (
            "a required member absent",
            json!({ "SubnetIds": [held] }),
            "1 validation error detected: Value null at 'hsmType' failed to satisfy \
             constraint: Member must not be null"
                .to_string(),
        ),
        (
            "the other required member absent",
            json!({ "HsmType": "hsm2m.medium" }),
            "1 validation error detected: Value null at 'subnetIds' failed to satisfy \
             constraint: Member must not be null"
                .to_string(),
        ),
        (
            "a value outside the member's pattern",
            json!({ "HsmType": "not-an-hsm-type", "SubnetIds": [held] }),
            format!(
                "1 validation error detected: Value 'not-an-hsm-type' at 'hsmType' failed \
                 to satisfy constraint: Member must satisfy regular expression pattern: \
                 {HSM_TYPE_PATTERN}"
            ),
        ),
        (
            "a list element outside the element's pattern",
            json!({ "HsmType": "hsm2m.medium", "SubnetIds": ["subnet-nothex"] }),
            format!(
                "1 validation error detected: Value '[subnet-nothex]' at 'subnetIds' \
                 failed to satisfy constraint: Member must satisfy constraint: [Member \
                 must satisfy regular expression pattern: {SUBNET_ID_PATTERN}]"
            ),
        ),
        (
            // Two offending elements of one list are ONE validation error about one
            // member, stated at the list and quoting the whole list.
            "two list elements outside the element's pattern",
            json!({
                "HsmType": "hsm2m.medium",
                "SubnetIds": ["subnet-nothex", "subnet-alsonothex"],
            }),
            format!(
                "1 validation error detected: Value '[subnet-nothex, \
                 subnet-alsonothex]' at 'subnetIds' failed to satisfy constraint: Member \
                 must satisfy constraint: [Member must satisfy regular expression \
                 pattern: {SUBNET_ID_PATTERN}]"
            ),
        ),
        (
            "a list below its @length minimum",
            json!({ "HsmType": "hsm2m.medium", "SubnetIds": [] }),
            "1 validation error detected: Value '[]' at 'subnetIds' failed to satisfy \
             constraint: Member must have length greater than or equal to 1"
                .to_string(),
        ),
        (
            "a list above its @length maximum",
            json!({
                "HsmType": "hsm2m.medium",
                // Eleven, one past the modelled `SubnetIds` maximum of ten.
                "SubnetIds": [
                    "subnet-00000000", "subnet-00000001", "subnet-00000002",
                    "subnet-00000003", "subnet-00000004", "subnet-00000005",
                    "subnet-00000006", "subnet-00000007", "subnet-00000008",
                    "subnet-00000009", "subnet-0000000a",
                ],
            }),
            "1 validation error detected: Value '[subnet-00000000, subnet-00000001, \
             subnet-00000002, subnet-00000003, subnet-00000004, subnet-00000005, \
             subnet-00000006, subnet-00000007, subnet-00000008, subnet-00000009, \
             subnet-0000000a]' at 'subnetIds' failed to satisfy constraint: Member must \
             have length less than or equal to 10"
                .to_string(),
        ),
        (
            "a value outside an enum's value set",
            json!({ "HsmType": "hsm2m.medium", "SubnetIds": [held], "Mode": "LENIENT" }),
            "1 validation error detected: Value 'LENIENT' at 'mode' failed to satisfy \
             constraint: Member must satisfy enum value set: [FIPS, NON_FIPS]"
                .to_string(),
        ),
        (
            "two violated constraints in one request",
            json!({ "HsmType": "not-an-hsm-type", "SubnetIds": [], "NetworkType": "IPV4" }),
            format!(
                "2 validation errors detected: Value 'not-an-hsm-type' at 'hsmType' \
                 failed to satisfy constraint: Member must satisfy regular expression \
                 pattern: {HSM_TYPE_PATTERN}; Value '[]' at 'subnetIds' failed to satisfy \
                 constraint: Member must have length greater than or equal to 1"
            ),
        ),
    ]
}

#[tokio::test]
async fn a_subnet_the_account_does_not_have_is_refused_and_mints_no_cluster() {
    let emulator = Emulator::new();
    let subnets = emulator.subnet_ids_in(REGION).await;
    let held = subnets[0].clone();
    let also_held = subnets[1].clone();

    // (case, the SubnetIds the request names, the identifier the refusal must name): the
    // one identifier the account has no subnet for, in the order the request lists them.
    let rows: Vec<(&str, Vec<String>, &str)> = vec![
        (
            "the only subnet named",
            vec![UNHELD_SUBNET.to_string()],
            UNHELD_SUBNET,
        ),
        (
            "an unheld subnet after a held one",
            vec![held.clone(), UNHELD_SUBNET.to_string()],
            UNHELD_SUBNET,
        ),
        (
            "an unheld subnet before a held one",
            vec![UNHELD_SUBNET.to_string(), also_held.clone()],
            UNHELD_SUBNET,
        ),
        (
            "two unheld subnets, named by the first in request order",
            vec![
                OTHER_UNHELD_SUBNET.to_string(),
                UNHELD_SUBNET.to_string(),
            ],
            OTHER_UNHELD_SUBNET,
        ),
    ];

    for (case, subnet_ids, named) in rows {
        let (status, response) = emulator
            .call(
                "CreateCluster",
                &json!({ "HsmType": "hsm2m.medium", "SubnetIds": subnet_ids }),
            )
            .await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, NOT_FOUND),
            "case {case:?}: expected 400 {NOT_FOUND}, got {status} {response}"
        );
        assert_eq!(
            error_message(&response),
            format!("The subnet ID '{named}' does not exist"),
            "case {case:?}: expected AWS's sentence for a subnet that does not exist, got \
             {response}"
        );
    }

    // Nothing was stored for any of them: a refused create mints no cluster.
    let described = emulator
        .ok("after every refusal", "DescribeClusters", &json!({}))
        .await;
    assert_eq!(
        described["Clusters"].as_array().map(Vec::len),
        Some(0),
        "expected no cluster to have been minted, got {described}"
    );
}

/// One subnet a case places a cluster in: the Availability Zone EC2 reports for it, and
/// its identifier.
type PlacedSubnet = (String, String);

/// One row of the projection table: the case, the subnets the cluster is placed in, and
/// the VPC it must report.
type ProjectionRow = (&'static str, Vec<PlacedSubnet>, String);

#[tokio::test]
async fn the_cluster_reports_its_certificates_and_the_vpc_owning_its_subnets() {
    let emulator = Emulator::new();
    let ec2 = emulator.ec2(REGION);

    // Rows: the account's default subnets, and the subnets of a VPC this caller minted —
    // so the VPC a cluster reports is read off the request's subnets rather than off the
    // account's only network.
    let default_subnets = emulator.subnets_in(REGION).await;
    let owned_vpc = ec2
        .create_vpc()
        .cidr_block("10.42.0.0/16")
        .send()
        .await
        .expect("EC2 must create the VPC")
        .vpc()
        .and_then(::aws_sdk_ec2::types::Vpc::vpc_id)
        .expect("the VPC must carry an id")
        .to_string();
    let owned_zone = default_subnets[0].0.clone();
    let owned_subnet = ec2
        .create_subnet()
        .vpc_id(&owned_vpc)
        .cidr_block("10.42.1.0/24")
        .availability_zone(&owned_zone)
        .send()
        .await
        .expect("EC2 must create the subnet")
        .subnet()
        .and_then(::aws_sdk_ec2::types::Subnet::subnet_id)
        .expect("the subnet must carry an id")
        .to_string();

    let default_vpc = emulator.vpc_of(REGION, &default_subnets[0].1).await;

    // (case, the subnets the cluster is placed in as (zone, id), the VPC it must report)
    let rows: Vec<ProjectionRow> = vec![
        (
            "one default subnet",
            vec![default_subnets[0].clone()],
            default_vpc.clone(),
        ),
        (
            "two default subnets, one per Availability Zone",
            vec![default_subnets[0].clone(), default_subnets[1].clone()],
            default_vpc.clone(),
        ),
        (
            "a subnet of a VPC the caller minted",
            vec![(owned_zone.clone(), owned_subnet.clone())],
            owned_vpc.clone(),
        ),
    ];

    for (case, placed_in, expected_vpc) in rows {
        let requested: Vec<String> = placed_in.iter().map(|(_, id)| id.clone()).collect();
        let created = emulator
            .ok(
                case,
                "CreateCluster",
                &json!({ "HsmType": "hsm2m.medium", "SubnetIds": requested }),
            )
            .await;
        let cluster = created["Cluster"].clone();
        let cluster_id = cluster["ClusterId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no ClusterId in {created}"))
            .to_string();

        // Both answers project the same `Cluster`, so each assertion is made on the create
        // and again on the read.
        let described = emulator
            .ok(
                case,
                "DescribeClusters",
                &json!({ "Filters": { "clusterIds": [cluster_id] } }),
            )
            .await;
        let read_back = described["Clusters"][0].clone();

        for (projection, cluster) in [("CreateCluster", &cluster), ("DescribeClusters", &read_back)]
        {
            assert_eq!(
                cluster.get("Certificates"),
                Some(&json!({})),
                "case {case:?} via {projection}: expected an uninitialized cluster to \
                 report an empty Certificates, got {cluster}"
            );
            assert_eq!(
                cluster["VpcId"].as_str(),
                Some(expected_vpc.as_str()),
                "case {case:?} via {projection}: expected the VPC owning the requested \
                 subnets, got {cluster}"
            );
            let mapping = cluster["SubnetMapping"]
                .as_object()
                .unwrap_or_else(|| panic!("case {case:?} via {projection}: no SubnetMapping"));
            assert_eq!(
                mapping.len(),
                placed_in.len(),
                "case {case:?} via {projection}: expected one zone per requested subnet, \
                 got {cluster}"
            );
            for (zone, subnet_id) in &placed_in {
                assert_eq!(
                    mapping.get(zone).and_then(Value::as_str),
                    Some(subnet_id.as_str()),
                    "case {case:?} via {projection}: expected {subnet_id} under the zone \
                     EC2 reports for it ({zone}), got {cluster}"
                );
            }
        }
    }
}

#[tokio::test]
async fn an_hsm_type_no_cluster_can_be_created_with_is_refused_before_the_subnets() {
    let emulator = Emulator::new();
    let held = emulator.subnet_ids_in(REGION).await[0].clone();

    // (case, the HsmType, the SubnetIds). Every row is INSIDE the modelled `HsmType`
    // pattern, so the request reaches the handler, and none of them names a type a
    // cluster can be created with — `hsm1.medium`, which the member doc still lists,
    // included.
    let rows: Vec<(&str, &str, Vec<String>)> = vec![
        ("a retired type", "hsm1.medium", vec![held.clone()]),
        (
            "a type no catalog published",
            "hsm9.large",
            vec![held.clone()],
        ),
        (
            "a type with the pattern's optional prefix",
            "phsm2.medium",
            vec![held.clone()],
        ),
        (
            // The type is judged BEFORE the subnets are resolved, so a request wrong in
            // both ways is refused for the type.
            "a retired type and a subnet the account does not have",
            "hsm1.medium",
            vec![UNHELD_SUBNET.to_string()],
        ),
    ];

    for (case, hsm_type, subnet_ids) in rows {
        let (status, response) = emulator
            .call(
                "CreateCluster",
                &json!({ "HsmType": hsm_type, "SubnetIds": subnet_ids }),
            )
            .await;
        assert_eq!(
            (status, error_code(&response).as_str()),
            (400, INVALID_REQUEST),
            "case {case:?}: expected 400 {INVALID_REQUEST}, got {status} {response}"
        );
        assert_eq!(
            error_message(&response),
            "Provided HsmType is not supported.",
            "case {case:?}: expected AWS's sentence for an unsupported HSM type, got \
             {response}"
        );
    }
}

/// The `SubnetMapping` a cluster projects, as a sorted zone -> subnet map.
fn mapping_of(cluster: &Value) -> BTreeMap<String, String> {
    cluster
        .get("SubnetMapping")
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .map(|(zone, subnet_id)| {
                    (
                        zone.clone(),
                        subnet_id.as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The state a freshly created cluster is in.
const CREATE_IN_PROGRESS: &str = "CREATE_IN_PROGRESS";

#[tokio::test]
async fn a_subnet_named_more_than_once_names_the_subnet_it_already_named() {
    let emulator = Emulator::new();
    let held = emulator.subnets_in(REGION).await;
    assert!(
        held.len() >= 2,
        "the account must have subnets in two zones of {REGION}, got {held:?}"
    );
    let (zone_a, subnet_a) = held[0].clone();
    let (zone_b, subnet_b) = held[1].clone();
    let vpc = emulator.vpc_of(REGION, &subnet_a).await;

    let one_subnet = BTreeMap::from([(zone_a.clone(), subnet_a.clone())]);
    let both_subnets = BTreeMap::from([
        (zone_a.clone(), subnet_a.clone()),
        (zone_b.clone(), subnet_b.clone()),
    ]);

    // (case, the SubnetIds the request names, the SubnetMapping the cluster must report).
    // Rows vary how many times an identifier is repeated, where the repeats sit, how many
    // distinct subnets the list names, and how long the list is — up to the ten members the
    // modelled `SubnetIds` allows (`smithy_query(query="shape",shape="SubnetIds")`: a list
    // of `SubnetId`, length 1..10, no uniqueness constraint).
    let rows: Vec<(&str, Vec<String>, BTreeMap<String, String>)> = vec![
        (
            "one subnet, named once",
            vec![subnet_a.clone()],
            one_subnet.clone(),
        ),
        (
            "one subnet, named twice",
            vec![subnet_a.clone(), subnet_a.clone()],
            one_subnet.clone(),
        ),
        (
            "one subnet, named three times",
            vec![subnet_a.clone(), subnet_a.clone(), subnet_a.clone()],
            one_subnet.clone(),
        ),
        (
            "one subnet filling every one of the modelled maximum of ten members",
            vec![subnet_a.clone(); 10],
            one_subnet.clone(),
        ),
        (
            "two subnets, each named twice",
            vec![
                subnet_a.clone(),
                subnet_b.clone(),
                subnet_a.clone(),
                subnet_b.clone(),
            ],
            both_subnets.clone(),
        ),
        (
            "a repeat split by the other subnet",
            vec![subnet_a.clone(), subnet_b.clone(), subnet_a.clone()],
            both_subnets.clone(),
        ),
        (
            "the second subnet repeated and the first named once, in the other order",
            vec![subnet_b.clone(), subnet_b.clone(), subnet_a.clone()],
            both_subnets.clone(),
        ),
    ];

    for (case, subnet_ids, expected) in rows {
        let created = emulator
            .ok(
                case,
                "CreateCluster",
                &json!({ "HsmType": "hsm2m.medium", "SubnetIds": subnet_ids }),
            )
            .await;
        let cluster = created["Cluster"].clone();
        let cluster_id = cluster["ClusterId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no ClusterId in {created}"))
            .to_string();
        assert_eq!(
            cluster["State"].as_str(),
            Some(CREATE_IN_PROGRESS),
            "case {case:?}: expected a created cluster to report {CREATE_IN_PROGRESS}, got \
             {cluster}"
        );

        // The create's own answer and the read-back project the same placement: one entry
        // per DISTINCT subnet the request named, each under the zone EC2 reports for it.
        let described = emulator
            .ok(
                case,
                "DescribeClusters",
                &json!({ "Filters": { "clusterIds": [cluster_id] } }),
            )
            .await;
        let read_back = described["Clusters"][0].clone();
        for (projection, cluster) in [("CreateCluster", &cluster), ("DescribeClusters", &read_back)]
        {
            assert_eq!(
                mapping_of(cluster),
                expected,
                "case {case:?} via {projection}: expected one entry per distinct subnet \
                 named, got {cluster}"
            );
            assert_eq!(
                cluster["VpcId"].as_str(),
                Some(vpc.as_str()),
                "case {case:?} via {projection}: expected the VPC owning the requested \
                 subnets, got {cluster}"
            );
        }
    }
}

#[tokio::test]
async fn two_different_subnets_of_one_zone_are_refused_where_one_named_twice_is_served() {
    let emulator = Emulator::new();
    let ec2 = emulator.ec2(REGION);
    let held = emulator.subnets_in(REGION).await;
    let (zone, first) = held[0].clone();
    let vpc = emulator.vpc_of(REGION, &first).await;

    // A SECOND subnet of the same VPC in the SAME zone, so the only rule a request naming
    // both can break is the one about a zone. Its block is inside the default VPC's own
    // /16 and outside the /20 blocks its default subnets were given.
    let second = ec2
        .create_subnet()
        .vpc_id(&vpc)
        .cidr_block("172.31.250.0/24")
        .availability_zone(&zone)
        .send()
        .await
        .expect("EC2 must create the subnet")
        .subnet()
        .and_then(::aws_sdk_ec2::types::Subnet::subnet_id)
        .expect("the subnet must carry an id")
        .to_string();

    let (status, response) = emulator
        .call(
            "CreateCluster",
            &json!({
                "HsmType": "hsm2m.medium",
                "SubnetIds": [first.clone(), second.clone()],
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&response).as_str()),
        (400, INVALID_REQUEST),
        "expected two different subnets of one zone to be refused 400 {INVALID_REQUEST}, \
         got {status} {response}"
    );
    let message = error_message(&response);
    assert!(
        message.contains(&zone) && message.contains("only one subnet per Availability Zone"),
        "expected the refusal to name the zone {zone} and the one-per-zone rule, got \
         {response}"
    );

    // Naming ONE of them twice is not two subnets of one zone: each is served, and the
    // cluster is placed once in the subnet the request named.
    for (case, subnet_id) in [("a default subnet", &first), ("a created subnet", &second)] {
        let created = emulator
            .ok(
                case,
                "CreateCluster",
                &json!({
                    "HsmType": "hsm2m.medium",
                    "SubnetIds": [subnet_id.clone(), subnet_id.clone()],
                }),
            )
            .await;
        assert_eq!(
            mapping_of(&created["Cluster"]),
            BTreeMap::from([(zone.clone(), subnet_id.clone())]),
            "case {case:?}: expected the repeated subnet to be placed once under its own \
             zone, got {created}"
        );
    }
}

#[tokio::test]
async fn subnets_in_two_different_vpcs_cannot_hold_one_cluster() {
    let emulator = Emulator::new();
    let ec2 = emulator.ec2(REGION);
    let default_subnets = emulator.subnets_in(REGION).await;

    // A second VPC with a subnet in a zone the default subnets do not use, so the only
    // rule the request breaks is the one about the VPC.
    let other_vpc = ec2
        .create_vpc()
        .cidr_block("10.43.0.0/16")
        .send()
        .await
        .expect("EC2 must create the VPC")
        .vpc()
        .and_then(::aws_sdk_ec2::types::Vpc::vpc_id)
        .expect("the VPC must carry an id")
        .to_string();
    let other_zone = default_subnets
        .last()
        .expect("the account must have subnets")
        .0
        .clone();
    let other_subnet = ec2
        .create_subnet()
        .vpc_id(&other_vpc)
        .cidr_block("10.43.1.0/24")
        .availability_zone(&other_zone)
        .send()
        .await
        .expect("EC2 must create the subnet")
        .subnet()
        .and_then(::aws_sdk_ec2::types::Subnet::subnet_id)
        .expect("the subnet must carry an id")
        .to_string();

    let (status, response) = emulator
        .call(
            "CreateCluster",
            &json!({
                "HsmType": "hsm2m.medium",
                "SubnetIds": [default_subnets[0].1.clone(), other_subnet],
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&response).as_str()),
        (400, INVALID_REQUEST),
        "expected subnets in two VPCs to be refused 400 {INVALID_REQUEST}, got {status} \
         {response}"
    );
    assert_eq!(
        error_message(&response),
        "All the subnets provided must be in the same VPC.",
        "expected CloudHSM's own sentence for the one-VPC rule, got {response}"
    );
}

// ---------------------------------------------------------------------------------------
// RULE 7: every structure this service projects stays inside the shapes the model declares
// ---------------------------------------------------------------------------------------

/// Every member the model declares for `Cluster`
/// (`smithy_query(query="shape",shape="Cluster",model_path="services/service-com-amazonaws-cloudhsmv2-baldrapiservice/smithy-model/com-amazonaws-cloudhsmv2-baldrapiservice.json")`).
///
/// A projection carrying a member outside this set answers a generated client a field its
/// deserializer does not have; one that drops a member this service knows answers nothing
/// where the model says there is a value.
const CLUSTER_MEMBERS: &[&str] = &[
    "BackupPolicy",
    "BackupRetentionPolicy",
    "Certificates",
    "ClusterId",
    "CreateTimestamp",
    "Hsms",
    "HsmType",
    "HsmTypeRollbackExpiration",
    "Mode",
    "NetworkType",
    "PreCoPassword",
    "SecurityGroup",
    "SourceBackupId",
    "State",
    "StateMessage",
    "SubnetMapping",
    "TagList",
    "VpcId",
];

/// The `Cluster` members this service knows for EVERY cluster it holds, whatever the
/// request that created it said: each is either computed from the request, read off the
/// network the cluster was placed in, or one of the documented defaults.
const CLUSTER_MEMBERS_ALWAYS: &[&str] = &[
    "BackupPolicy",
    "BackupRetentionPolicy",
    "Certificates",
    "ClusterId",
    "CreateTimestamp",
    "Hsms",
    "HsmType",
    "Mode",
    "NetworkType",
    "SecurityGroup",
    "State",
    "SubnetMapping",
    "VpcId",
];

/// Every member the model declares for `Hsm`
/// (`smithy_query(query="shape",shape="Hsm")`).
const HSM_MEMBERS: &[&str] = &[
    "AvailabilityZone",
    "ClusterId",
    "EniId",
    "EniIp",
    "EniIpV6",
    "HsmId",
    "HsmType",
    "State",
    "StateMessage",
    "SubnetId",
];

/// The `Hsm` members this service knows for every HSM it holds. `EniIpV6` is not one of
/// them: the model documents it as "the IPv6 address (if any)", which a cluster restricted
/// to IPv4 has none of.
const HSM_MEMBERS_ALWAYS: &[&str] = &[
    "AvailabilityZone",
    "ClusterId",
    "EniId",
    "EniIp",
    "HsmId",
    "HsmType",
    "State",
    "SubnetId",
];

/// Every member the model declares for `Certificates`
/// (`smithy_query(query="shape",shape="Certificates")`). None is known before the cluster
/// is initialized, so the structure is reported with as few as none of them.
const CERTIFICATES_MEMBERS: &[&str] = &[
    "AwsHardwareCertificate",
    "ClusterCertificate",
    "ClusterCsr",
    "HsmCertificate",
    "ManufacturerHardwareCertificate",
];

/// Both members the model declares for `BackupRetentionPolicy`
/// (`smithy_query(query="shape",shape="BackupRetentionPolicy")`), each of which a reported
/// policy carries.
const BACKUP_RETENTION_POLICY_MEMBERS: &[&str] = &["Type", "Value"];

/// Both members the model declares for `Tag` (`smithy_query(query="shape",shape="Tag")`),
/// both `@required`.
const TAG_MEMBERS: &[&str] = &["Key", "Value"];

/// The length the model allows a `StateMessage` (`len 0..300`).
const STATE_MESSAGE_MAX: usize = 300;

/// The lengths the model allows a `PreCoPassword` (`len 7..32`).
const PRE_CO_PASSWORD_MIN: usize = 7;
/// See [`PRE_CO_PASSWORD_MIN`].
const PRE_CO_PASSWORD_MAX: usize = 32;

/// The length the model allows an `IpV6Address` (`len 0..100`).
const ENI_IP_V6_MAX: usize = 100;

/// The lengths the model allows a `BackupRetentionValue` (`len 1..3`, `^[0-9]+$`).
const RETENTION_VALUE_MIN: usize = 1;
/// See [`RETENTION_VALUE_MIN`].
const RETENTION_VALUE_MAX: usize = 3;

/// The most tags one `TagList` carries (`len 1..50`).
const TAG_LIST_MAX: usize = 50;

/// The `NetworkType` whose HSMs also carry an IPv6 ENI address, as `NetworkType` spells it
/// (`smithy_query(query="shape",shape="NetworkType")`).
const DUALSTACK: &str = "DUALSTACK";

/// The one `HsmType` a cluster can be created with here.
const SERVED_HSM_TYPE: &str = "hsm2m.medium";

/// The state a cluster reaches once the create it is owed comes due, where it waits for
/// `InitializeCluster`.
const UNINITIALIZED: &str = "UNINITIALIZED";

/// The state an HSM reaches once its own create comes due.
const HSM_ACTIVE: &str = "ACTIVE";

/// The state `DeleteCluster` leaves a cluster in until the delete comes due.
const DELETING: &str = "DELETE_IN_PROGRESS";

/// One row of the projection table: a `CreateCluster` request, and how many HSMs the
/// cluster then gets.
struct ShapeCase {
    name: &'static str,
    /// The `Mode` the request states, or `None` to leave the service's default.
    mode: Option<&'static str>,
    /// The `NetworkType` it states, or `None` for the same reason.
    network_type: Option<&'static str>,
    /// The `BackupRetentionPolicy` it states, as (`Type`, `Value`), or `None`.
    retention: Option<(&'static str, &'static str)>,
    /// How many of the account's subnets the cluster is placed in.
    subnet_count: usize,
    /// The tags it is created with.
    tags: &'static [(&'static str, &'static str)],
    /// How many HSMs are added to it, one per mapped Availability Zone.
    hsms: usize,
}

/// The table. Rows differ along everything the projection is computed from — the cluster's
/// mode, its network type (the member that decides whether an HSM has an IPv6 address at
/// all), the retention policy at each published bound, how many subnets the cluster spans,
/// whether it carries tags, and how many HSMs it holds — because the rule is about the
/// SHAPES every projection stays inside rather than about any one cluster.
fn shape_cases() -> Vec<ShapeCase> {
    vec![
        ShapeCase {
            name: "every optional member left to the service's defaults, and no HSM",
            mode: None,
            network_type: None,
            retention: None,
            subnet_count: 1,
            tags: &[],
            hsms: 0,
        },
        ShapeCase {
            name: "a FIPS IPv4 cluster at the retention lower bound, tagged, two zones \
                   and one HSM in each",
            mode: Some("FIPS"),
            network_type: Some("IPV4"),
            retention: Some(("DAYS", "7")),
            subnet_count: 2,
            tags: &[("owner", "the projection table"), ("tier", "crypto")],
            hsms: 2,
        },
        ShapeCase {
            name: "a NON_FIPS DUALSTACK cluster at the retention upper bound, with one HSM",
            mode: Some("NON_FIPS"),
            network_type: Some(DUALSTACK),
            retention: Some(("DAYS", "379")),
            subnet_count: 1,
            tags: &[("owner", "the projection table")],
            hsms: 1,
        },
    ]
}

/// RULE: every structure this service projects carries only the members the model declares
/// for its shape, and every enum-valued member of it reports a value that enum declares.
///
/// The shapes are re-rendered from the model whenever it changes; the records behind them
/// and the state names they report are written by hand, so they are what a model change
/// can leave behind. The value sets asserted against are the ones rendered FROM the model
/// (`CLUSTER_STATE_VALUES` and the rest), so a state this service spells by hand and the
/// model no longer declares fails here rather than reaching a client.
///
/// Each row is driven through every projection of a `Cluster` this crate serves —
/// `CreateCluster`, `DescribeClusters`, `ModifyCluster`, `DeleteCluster` — and through the
/// `Hsm` that `CreateHsm` answers and that its cluster reports, at each stage of the
/// lifecycle: while the create is still owed, once it and the HSM creates have come due,
/// and once the delete has.
#[tokio::test]
async fn every_cluster_and_hsm_this_service_projects_stays_inside_the_modelled_shapes() {
    let emulator = Emulator::new();
    let held = emulator.subnets_in(REGION).await;
    assert!(
        held.len() >= 2,
        "the account must have subnets in two zones of {REGION}, got {held:?}"
    );

    for case in shape_cases() {
        let placed_in: Vec<(String, String)> =
            held.iter().take(case.subnet_count).cloned().collect();
        let mut request = json!({
            "HsmType": SERVED_HSM_TYPE,
            "SubnetIds": placed_in
                .iter()
                .map(|(_, subnet_id)| subnet_id.clone())
                .collect::<Vec<String>>(),
        });
        if let Some(mode) = case.mode {
            request["Mode"] = json!(mode);
        }
        if let Some(network_type) = case.network_type {
            request["NetworkType"] = json!(network_type);
        }
        if let Some((retention_type, value)) = case.retention {
            request["BackupRetentionPolicy"] = json!({ "Type": retention_type, "Value": value });
        }
        if !case.tags.is_empty() {
            request["TagList"] = json!(case
                .tags
                .iter()
                .map(|(key, value)| json!({ "Key": key, "Value": value }))
                .collect::<Vec<Value>>());
        }

        let created = emulator.ok(case.name, "CreateCluster", &request).await;
        let cluster = created["Cluster"].clone();
        assert_cluster_inside_the_model(&cluster, case.name, "CreateCluster");
        let cluster_id = cluster["ClusterId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {:?}: no ClusterId in {cluster}", case.name))
            .to_string();

        for (zone, _) in placed_in.iter().take(case.hsms) {
            let created_hsm = emulator
                .ok(
                    case.name,
                    "CreateHsm",
                    &json!({ "ClusterId": cluster_id, "AvailabilityZone": zone }),
                )
                .await;
            assert_hsm_inside_the_model(&created_hsm["Hsm"], &cluster, case.name, "CreateHsm");
        }

        let described = described_cluster(&emulator, case.name, &cluster_id)
            .await
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: DescribeClusters must report {cluster_id}",
                    case.name
                )
            });
        assert_cluster_inside_the_model(&described, case.name, "DescribeClusters");

        // The projection is computed from the request rather than from the shape alone:
        // what the row stated is what the stored cluster reports back.
        if let Some(mode) = case.mode {
            assert_eq!(
                described["Mode"].as_str(),
                Some(mode),
                "case {:?}: expected the stated Mode, got {described}",
                case.name
            );
        }
        if let Some(network_type) = case.network_type {
            assert_eq!(
                described["NetworkType"].as_str(),
                Some(network_type),
                "case {:?}: expected the stated NetworkType, got {described}",
                case.name
            );
        }
        if let Some((retention_type, value)) = case.retention {
            assert_eq!(
                (
                    described["BackupRetentionPolicy"]["Type"].as_str(),
                    described["BackupRetentionPolicy"]["Value"].as_str(),
                ),
                (Some(retention_type), Some(value)),
                "case {:?}: expected the stated BackupRetentionPolicy, got {described}",
                case.name
            );
        }
        assert_eq!(
            described["TagList"]
                .as_array()
                .map(Vec::len)
                .unwrap_or_default(),
            case.tags.len(),
            "case {:?}: expected the tags the cluster was created with, got {described}",
            case.name
        );

        assert_eq!(
            hsms_of(&described).len(),
            case.hsms,
            "case {:?}: expected the cluster to report its {} HSMs, got {described}",
            case.name,
            case.hsms
        );
        for hsm in hsms_of(&described) {
            assert_hsm_inside_the_model(&hsm, &described, case.name, "DescribeClusters");
        }

        // Every transition the clock owes this cluster and its HSMs, materialised: look
        // again until they are all there rather than waiting for the span.
        poll_until(case.name, || async {
            let Some(settling) = described_cluster(&emulator, case.name, &cluster_id).await else {
                return false;
            };
            settling["State"] == json!(UNINITIALIZED)
                && hsms_of(&settling)
                    .iter()
                    .all(|hsm| hsm["State"] == json!(HSM_ACTIVE))
        })
        .await;
        let settled = described_cluster(&emulator, case.name, &cluster_id)
            .await
            .unwrap_or_else(|| panic!("case {:?}: the cluster must still be there", case.name));
        assert_cluster_inside_the_model(
            &settled,
            case.name,
            "DescribeClusters, once the transitions came due",
        );
        for hsm in hsms_of(&settled) {
            assert_hsm_inside_the_model(
                &hsm,
                &settled,
                case.name,
                "DescribeClusters, once the transitions came due",
            );
        }

        // The cluster is claimed next, so the claimed projection is inside the modelled
        // shape too, certificate and new state included.
        claim(&emulator, case.name, &cluster_id).await;
        let claimed = described_cluster(&emulator, case.name, &cluster_id)
            .await
            .unwrap_or_else(|| panic!("case {:?}: the cluster must still be there", case.name));
        assert_cluster_inside_the_model(
            &claimed,
            case.name,
            "DescribeClusters, once the cluster is claimed",
        );

        // A modification answers the cluster as it now stands, which is a projection of
        // the same shape.
        let modified = emulator
            .ok(
                case.name,
                "ModifyCluster",
                &json!({
                    "ClusterId": cluster_id,
                    "BackupRetentionPolicy": { "Type": "DAYS", "Value": "90" },
                }),
            )
            .await;
        assert_cluster_inside_the_model(&modified["Cluster"], case.name, "ModifyCluster");
        assert_eq!(
            modified["Cluster"]["BackupRetentionPolicy"]["Value"].as_str(),
            Some("90"),
            "case {:?}: expected the modified retention window, got {}",
            case.name,
            modified["Cluster"]
        );

        // A cluster is deletable only once its HSMs are gone ("Before you can delete a
        // cluster, you must delete all HSMs in the cluster"), so each HSM is deleted and
        // the removals the clock owes are waited out before the cluster itself is.
        for hsm in hsms_of(&settled) {
            let hsm_id = hsm["HsmId"].as_str().unwrap_or_default().to_string();
            emulator
                .ok(
                    case.name,
                    "DeleteHsm",
                    &json!({ "ClusterId": cluster_id, "HsmId": hsm_id }),
                )
                .await;
        }
        poll_until(case.name, || async {
            described_cluster(&emulator, case.name, &cluster_id)
                .await
                .is_some_and(|cluster| hsms_of(&cluster).is_empty())
        })
        .await;

        let deleted = emulator
            .ok(
                case.name,
                "DeleteCluster",
                &json!({ "ClusterId": cluster_id }),
            )
            .await;
        assert_cluster_inside_the_model(&deleted["Cluster"], case.name, "DeleteCluster");
        assert_eq!(
            deleted["Cluster"]["State"].as_str(),
            Some(DELETING),
            "case {:?}: expected an accepted delete to report the cluster deleting, got {}",
            case.name,
            deleted["Cluster"]
        );

        // And the terminal state the delete comes due in is inside the model too, for as
        // long as the store still reports the deleted cluster.
        poll_until(case.name, || async {
            described_cluster(&emulator, case.name, &cluster_id)
                .await
                .is_none_or(|cluster| cluster["State"] != json!(DELETING))
        })
        .await;
        if let Some(terminal) = described_cluster(&emulator, case.name, &cluster_id).await {
            assert_cluster_inside_the_model(
                &terminal,
                case.name,
                "DescribeClusters, once the delete came due",
            );
        }
    }
}

/// The cluster `DescribeClusters` reports for `cluster_id` — through the service's own
/// `clusterIds` filter, so a row reads back the cluster it created and nothing else — or
/// `None` once the store no longer holds it.
async fn described_cluster(emulator: &Emulator, case: &str, cluster_id: &str) -> Option<Value> {
    let described = emulator
        .ok(
            case,
            "DescribeClusters",
            &json!({ "Filters": { "clusterIds": [cluster_id] } }),
        )
        .await;
    described["Clusters"]
        .as_array()
        .and_then(|clusters| clusters.first().cloned())
}

/// The HSMs a projected cluster reports.
fn hsms_of(cluster: &Value) -> Vec<Value> {
    cluster["Hsms"].as_array().cloned().unwrap_or_default()
}

/// Assert `value` carries only members `modelled` declares and every member of `always`.
fn assert_members(value: &Value, modelled: &[&str], always: &[&str], case: &str, what: &str) {
    let members = value.as_object().unwrap_or_else(|| {
        panic!("case {case:?}: expected {what} to be a structure, got {value}")
    });
    for member in members.keys() {
        assert!(
            modelled.contains(&member.as_str()),
            "case {case:?}: {what} carries {member:?}, which the model does not declare for \
             it; got {value}"
        );
    }
    for member in always {
        assert!(
            members.contains_key(*member),
            "case {case:?}: expected {what} to carry {member}, got {value}"
        );
    }
}

/// Assert `member` of `value` reports one of `values`: the set that enum declares, as
/// rendered from the model.
fn assert_modelled_enum(value: &Value, member: &str, values: &[&str], case: &str, what: &str) {
    let reported = value.get(member).and_then(Value::as_str).unwrap_or_else(|| {
        panic!("case {case:?}: expected {what} to carry {member}, got {value}")
    });
    assert!(
        values.contains(&reported),
        "case {case:?}: {what} reports {member} {reported:?}, which is not one the model \
         declares ({values:?})"
    );
}

/// Assert `cluster`, as `seen_through` projected it, is inside the modelled `Cluster`.
fn assert_cluster_inside_the_model(cluster: &Value, case: &str, seen_through: &str) {
    let what = format!("the Cluster {seen_through} projects");
    assert_members(
        cluster,
        CLUSTER_MEMBERS,
        CLUSTER_MEMBERS_ALWAYS,
        case,
        &what,
    );

    assert_modelled_enum(cluster, "State", CLUSTER_STATE_VALUES, case, &what);
    assert_modelled_enum(cluster, "Mode", CLUSTER_MODE_VALUES, case, &what);
    assert_modelled_enum(cluster, "NetworkType", NETWORK_TYPE_VALUES, case, &what);
    assert_modelled_enum(cluster, "BackupPolicy", BACKUP_POLICY_VALUES, case, &what);

    let cluster_id = cluster["ClusterId"].as_str().unwrap_or_default();
    assert!(
        is_issued_id(cluster_id, "cluster-"),
        "case {case:?}: {what} reports ClusterId {cluster_id:?}, which is not of the form \
         CloudHSM issues, ^cluster-[a-z2-7]{{11}}$"
    );
    assert!(
        is_modelled_id(cluster_id, "cluster-"),
        "case {case:?}: {what} reports ClusterId {cluster_id:?}, outside the modelled \
         ^cluster-[2-7a-zA-Z]{{11,16}}$"
    );
    let security_group = cluster["SecurityGroup"].as_str().unwrap_or_default();
    assert!(
        is_hex_id(security_group, "sg-"),
        "case {case:?}: {what} reports SecurityGroup {security_group:?}, outside the modelled \
         ^sg-[0-9a-fA-F]{{8,17}}$"
    );
    assert!(
        cluster["CreateTimestamp"]
            .as_f64()
            .is_some_and(|created_at| created_at > 0.0),
        "case {case:?}: {what} must report when the cluster was created, got {}",
        cluster["CreateTimestamp"]
    );
    assert!(
        cluster["SubnetMapping"]
            .as_object()
            .is_some_and(|mapped| !mapped.is_empty()),
        "case {case:?}: {what} must map every zone the cluster is placed in, got {}",
        cluster["SubnetMapping"]
    );

    let retention = &cluster["BackupRetentionPolicy"];
    let retention_is = format!("{what}'s BackupRetentionPolicy");
    assert_members(
        retention,
        BACKUP_RETENTION_POLICY_MEMBERS,
        BACKUP_RETENTION_POLICY_MEMBERS,
        case,
        &retention_is,
    );
    assert_modelled_enum(
        retention,
        "Type",
        BACKUP_RETENTION_TYPE_VALUES,
        case,
        &retention_is,
    );
    let days = retention["Value"].as_str().unwrap_or_default();
    assert!(
        (RETENTION_VALUE_MIN..=RETENTION_VALUE_MAX).contains(&days.len())
            && days.bytes().all(|digit| digit.is_ascii_digit()),
        "case {case:?}: {retention_is} reports Value {days:?}, outside the modelled \
         len {RETENTION_VALUE_MIN}..{RETENTION_VALUE_MAX} ^[0-9]+$"
    );

    assert_members(
        &cluster["Certificates"],
        CERTIFICATES_MEMBERS,
        &[],
        case,
        &format!("{what}'s Certificates"),
    );

    if let Some(message) = cluster.get("StateMessage").and_then(Value::as_str) {
        assert!(
            message.len() <= STATE_MESSAGE_MAX,
            "case {case:?}: {what} reports a StateMessage of {} characters, past the modelled \
             {STATE_MESSAGE_MAX}",
            message.len()
        );
    }
    if let Some(password) = cluster.get("PreCoPassword").and_then(Value::as_str) {
        assert!(
            (PRE_CO_PASSWORD_MIN..=PRE_CO_PASSWORD_MAX).contains(&password.len()),
            "case {case:?}: {what} reports a PreCoPassword of {} characters, outside the \
             modelled len {PRE_CO_PASSWORD_MIN}..{PRE_CO_PASSWORD_MAX}",
            password.len()
        );
    }
    if let Some(tags) = cluster.get("TagList") {
        let listed = tags.as_array().unwrap_or_else(|| {
            panic!("case {case:?}: expected {what} to report a TagList, got {tags}")
        });
        assert!(
            !listed.is_empty() && listed.len() <= TAG_LIST_MAX,
            "case {case:?}: {what} reports {} tags, outside the modelled len 1..{TAG_LIST_MAX}",
            listed.len()
        );
        for tag in listed {
            assert_members(
                tag,
                TAG_MEMBERS,
                TAG_MEMBERS,
                case,
                &format!("{what}'s Tag"),
            );
        }
    }

    // Two members the model documents as conditional, and the conditions this emulator
    // cannot meet: `SourceBackupId` "exists only when the cluster was created from a
    // backup", and nothing here mints a backup to create one from; and
    // `HsmTypeRollbackExpiration` is "the timestamp until when the cluster can be rolled
    // back to its original HSM type", which only a cluster whose type was MOVED to another
    // one has — while the one type a cluster can be created with is the only type
    // `ModifyCluster` accepts for it.
    assert!(
        cluster.get("SourceBackupId").is_none(),
        "case {case:?}: {what} reports a SourceBackupId for a cluster created from no \
         backup, got {cluster}"
    );
    assert!(
        cluster.get("HsmTypeRollbackExpiration").is_none(),
        "case {case:?}: {what} reports a rollback window for a cluster whose HSM type was \
         never moved, got {cluster}"
    );
}

/// Assert `hsm`, as `seen_through` projected it, is inside the modelled `Hsm` and belongs
/// to the `cluster` that reported it.
fn assert_hsm_inside_the_model(hsm: &Value, cluster: &Value, case: &str, seen_through: &str) {
    let what = format!("the Hsm {seen_through} projects");
    assert_members(hsm, HSM_MEMBERS, HSM_MEMBERS_ALWAYS, case, &what);
    assert_modelled_enum(hsm, "State", HSM_STATE_VALUES, case, &what);

    let hsm_id = hsm["HsmId"].as_str().unwrap_or_default();
    assert!(
        is_issued_id(hsm_id, "hsm-"),
        "case {case:?}: {what} reports HsmId {hsm_id:?}, which is not of the form CloudHSM \
         issues, ^hsm-[a-z2-7]{{11}}$"
    );
    assert!(
        is_modelled_id(hsm_id, "hsm-"),
        "case {case:?}: {what} reports HsmId {hsm_id:?}, outside the modelled \
         ^hsm-[2-7a-zA-Z]{{11,16}}$"
    );
    let eni_id = hsm["EniId"].as_str().unwrap_or_default();
    assert!(
        is_hex_id(eni_id, "eni-"),
        "case {case:?}: {what} reports EniId {eni_id:?}, outside the modelled \
         ^eni-[0-9a-fA-F]{{8,17}}$"
    );
    let eni_ip = hsm["EniIp"].as_str().unwrap_or_default();
    let octets: Vec<&str> = eni_ip.split('.').collect();
    assert!(
        octets.len() == 4
            && octets.iter().all(|octet| {
                (1..=3).contains(&octet.len()) && octet.bytes().all(|digit| digit.is_ascii_digit())
            }),
        "case {case:?}: {what} reports EniIp {eni_ip:?}, outside the modelled \
         ^\\d{{1,3}}\\.\\d{{1,3}}\\.\\d{{1,3}}\\.\\d{{1,3}}$"
    );

    // The HSM belongs to the cluster that reported it, in one of that cluster's zones and
    // in the subnet the cluster maps that zone to.
    assert_eq!(
        hsm["ClusterId"].as_str(),
        cluster["ClusterId"].as_str(),
        "case {case:?}: {what} names another cluster, got {hsm}"
    );
    assert_eq!(
        hsm["HsmType"].as_str(),
        cluster["HsmType"].as_str(),
        "case {case:?}: {what} reports another HSM type than its cluster's, got {hsm}"
    );
    let zone = hsm["AvailabilityZone"].as_str().unwrap_or_default();
    assert_eq!(
        hsm["SubnetId"].as_str(),
        cluster["SubnetMapping"][zone].as_str(),
        "case {case:?}: {what} must sit in the subnet its cluster maps {zone} to, got {hsm}"
    );

    // "The IPv6 address (if any) of the HSM's elastic network interface (ENI)": a cluster
    // whose NetworkType restricts it to IPv4 has none, a DUALSTACK one has one.
    let dualstack = cluster["NetworkType"] == json!(DUALSTACK);
    match hsm.get("EniIpV6").and_then(Value::as_str) {
        Some(address) => {
            assert!(
                dualstack,
                "case {case:?}: {what} reports EniIpV6 {address:?} for a cluster that is not \
                 {DUALSTACK}, got {cluster}"
            );
            assert!(
                address.contains(':') && address.len() <= ENI_IP_V6_MAX,
                "case {case:?}: {what} reports EniIpV6 {address:?}, which is no IPv6 address \
                 inside the modelled len 0..{ENI_IP_V6_MAX}"
            );
        }
        None => assert!(
            !dualstack,
            "case {case:?}: {what} reports no EniIpV6 for a {DUALSTACK} cluster, got {hsm}"
        ),
    }
}

// ---------------------------------------------------------------------------------------
// RULE 8: `Cluster$SecurityGroup` names a group the owner of security groups really holds
// ---------------------------------------------------------------------------------------

/// EC2's own code for an identifier it holds no security group under.
const GROUP_NOT_FOUND: &str = "InvalidGroup.NotFound";

/// The first port of the range the cluster's group admits: CloudHSM's own guidance for that
/// group (the CloudHSM User Guide's "Configure your Amazon EC2 instance's security groups")
/// is TCP 2223-2225 sourced from the group itself.
const HSM_CLIENT_FIRST_PORT: i32 = 2223;

/// The last port of that range.
const HSM_CLIENT_LAST_PORT: i32 = 2225;

/// The `IpPermission$IpProtocol` those ports are carried over.
const IP_PROTOCOL_TCP: &str = "tcp";

/// How the subnets a row's cluster is placed in are come by.
enum Placement {
    /// That many of the subnets EC2 materialises for the Region's default VPC, so the row
    /// spans a placement of one subnet and one of several.
    DefaultSubnets(usize),
    /// One subnet of a VPC the account creates for this row, cut from these two blocks, so
    /// the rule is asserted for a network the client built as well as for the ambient one.
    OwnVpc {
        vpc_block: &'static str,
        subnet_block: &'static str,
    },
}

/// One cluster this rule is asserted over.
struct GroupCase {
    name: &'static str,
    region: &'static str,
    placement: Placement,
}

/// The table: the rows differ along what the rule generalises over — the Region the create
/// is signed for, how many subnets the cluster is placed in, and whether those subnets
/// belong to the Region's default VPC or to one the account created.
fn security_group_cases() -> Vec<GroupCase> {
    vec![
        GroupCase {
            name: "one subnet of the Region's default VPC",
            region: REGION,
            placement: Placement::DefaultSubnets(1),
        },
        GroupCase {
            name: "two subnets of another Region's default VPC",
            region: "eu-west-2",
            placement: Placement::DefaultSubnets(2),
        },
        GroupCase {
            name: "a subnet of a VPC the account created",
            region: REGION,
            placement: Placement::OwnVpc {
                vpc_block: "10.57.0.0/16",
                subnet_block: "10.57.1.0/24",
            },
        },
    ]
}

impl GroupCase {
    /// The identifiers this row's create names, built in EC2 itself: either the account's
    /// own subnets of the Region or a network created for the row.
    async fn subnet_ids(&self, emulator: &Emulator, ec2: &::aws_sdk_ec2::Client) -> Vec<String> {
        let held = emulator.subnets_in(self.region).await;
        match self.placement {
            Placement::DefaultSubnets(count) => {
                assert!(
                    held.len() >= count,
                    "case {:?}: the account must have {count} subnets in {}, got {held:?}",
                    self.name,
                    self.region
                );
                held.iter().take(count).map(|(_, id)| id.clone()).collect()
            }
            Placement::OwnVpc {
                vpc_block,
                subnet_block,
            } => {
                let vpc_id = ec2
                    .create_vpc()
                    .cidr_block(vpc_block)
                    .send()
                    .await
                    .expect("EC2 must create the VPC")
                    .vpc()
                    .and_then(::aws_sdk_ec2::types::Vpc::vpc_id)
                    .expect("the VPC must carry an id")
                    .to_string();
                let subnet_id = ec2
                    .create_subnet()
                    .vpc_id(&vpc_id)
                    .cidr_block(subnet_block)
                    .availability_zone(&held[0].0)
                    .send()
                    .await
                    .expect("EC2 must create the subnet")
                    .subnet()
                    .and_then(::aws_sdk_ec2::types::Subnet::subnet_id)
                    .expect("the subnet must carry an id")
                    .to_string();
                vec![subnet_id]
            }
        }
    }
}

/// RULE: a cluster's `SecurityGroup` is the id of a group the service that OWNS security
/// groups really holds — in the VPC the cluster was placed in, named `cloudhsm-<ClusterId>-sg`
/// and described `Security group for CloudHSM cluster <ClusterId>`, carrying one inbound rule
/// whose only peer is the group itself, over the ports an HSM client reaches an HSM on — and
/// the group is released in that owner when the cluster is deleted.
///
/// Every assertion is READ BACK from EC2 itself, through its own `DescribeSecurityGroups`:
/// a group this service only minted an id for would be in no answer of the owner's, and one
/// it only pretended to delete would still be there.
#[tokio::test]
async fn the_cluster_reports_a_security_group_ec2_holds_and_releases_it_with_the_cluster() {
    for case in security_group_cases() {
        let name = case.name;
        let emulator = Emulator::new();
        let ec2 = emulator.ec2(case.region);
        let subnet_ids = case.subnet_ids(&emulator, &ec2).await;

        let (status, created) = emulator
            .call_in(
                case.region,
                "CreateCluster",
                &json!({
                    "HsmType": "hsm2m.medium",
                    "Mode": "FIPS",
                    "SubnetIds": subnet_ids,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected the create to be served, got {status} {created}"
        );
        let cluster = &created["Cluster"];
        let cluster_id = cluster["ClusterId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {name:?}: the create must report a ClusterId"))
            .to_string();
        let group_id = cluster["SecurityGroup"]
            .as_str()
            .unwrap_or_else(|| panic!("case {name:?}: expected a SecurityGroup, got {created}"))
            .to_string();
        let vpc_id = cluster["VpcId"].as_str().unwrap_or_default().to_string();

        // The id names a group the OWNER of security groups holds, and that group is the
        // cluster's: its name, its description and its network all follow from the cluster.
        let described = ec2
            .describe_security_groups()
            .group_ids(&group_id)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {name:?}: EC2 must report the cluster's group {group_id}: {error:?}")
            });
        let groups = described.security_groups();
        assert_eq!(
            groups.len(),
            1,
            "case {name:?}: expected EC2 to report one group for {group_id}, got {groups:?}"
        );
        let group = &groups[0];
        assert_eq!(
            group.group_name().unwrap_or_default(),
            format!("cloudhsm-{cluster_id}-sg"),
            "case {name:?}: expected the group to be named after the cluster, got {group:?}"
        );
        assert_eq!(
            group.description().unwrap_or_default(),
            format!("Security group for CloudHSM cluster {cluster_id}"),
            "case {name:?}: expected the group to be described after the cluster, got {group:?}"
        );
        assert_eq!(
            group.vpc_id().unwrap_or_default(),
            vpc_id,
            "case {name:?}: expected the group in the cluster's own VPC, got {group:?}"
        );
        assert!(
            vpc_id.starts_with("vpc-"),
            "case {name:?}: expected the cluster to report the VPC it was placed in, got \
             {cluster}"
        );

        // The group admits only itself on the HSM client ports: ONE inbound rule, naming no
        // address range and no prefix list. (Its OUTBOUND side is left as EC2 seeds every
        // new group, so nothing is asserted of it here — `src/state/ec2_security_group.rs`
        // states why.)
        let permissions = group.ip_permissions();
        assert_eq!(
            permissions.len(),
            1,
            "case {name:?}: expected one inbound rule on {group_id}, got {permissions:?}"
        );
        let rule = &permissions[0];
        assert_eq!(
            (rule.ip_protocol(), rule.from_port(), rule.to_port()),
            (
                Some(IP_PROTOCOL_TCP),
                Some(HSM_CLIENT_FIRST_PORT),
                Some(HSM_CLIENT_LAST_PORT)
            ),
            "case {name:?}: expected the inbound rule to carry the HSM client ports, got \
             {rule:?}"
        );
        let peers: Vec<&str> = rule
            .user_id_group_pairs()
            .iter()
            .filter_map(::aws_sdk_ec2::types::UserIdGroupPair::group_id)
            .collect();
        assert_eq!(
            peers,
            vec![group_id.as_str()],
            "case {name:?}: expected the inbound rule to admit only the group itself, got \
             {rule:?}"
        );
        assert!(
            rule.ip_ranges().is_empty()
                && rule.ipv6_ranges().is_empty()
                && rule.prefix_list_ids().is_empty(),
            "case {name:?}: expected no address range on the inbound rule, got {rule:?}"
        );

        // The group lives as long as the cluster: the delete that takes the cluster away
        // takes the group out of the owner that holds it, which then answers for that id
        // the way it answers for one it holds nothing under.
        let (status, deleted) = emulator
            .call_in(
                case.region,
                "DeleteCluster",
                &json!({ "ClusterId": cluster_id }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected the delete to be served, got {status} {deleted}"
        );
        assert_eq!(
            deleted["Cluster"]["SecurityGroup"].as_str(),
            Some(group_id.as_str()),
            "case {name:?}: expected the delete to answer with the cluster as it stands, got \
             {deleted}"
        );
        let refused = ec2
            .describe_security_groups()
            .group_ids(&group_id)
            .send()
            .await
            .expect_err("the group of a deleted cluster must not be described");
        assert_eq!(
            refused.code(),
            Some(GROUP_NOT_FOUND),
            "case {name:?}: expected {GROUP_NOT_FOUND} for the released {group_id}, got \
             {refused:?}"
        );
        assert_eq!(
            refused.message(),
            Some(format!("The security group '{group_id}' does not exist").as_str()),
            "case {name:?}: expected the not-found message to name {group_id}, got {refused:?}"
        );
    }
}
