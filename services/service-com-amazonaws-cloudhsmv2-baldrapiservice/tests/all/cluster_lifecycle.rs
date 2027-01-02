// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the cluster/HSM lifecycle this crate implements:
//! `CreateCluster`, `DescribeClusters`, `CreateHsm`, `DeleteHsm`, `InitializeCluster`,
//! `ModifyCluster`, `DeleteCluster`, `ListTags`, `TagResource`, `UntagResource`.
//!
//! Every case drives the real wire path — `POST /` with
//! `X-Amz-Target: BaldrApiService.<Operation>` through the multi-service router — so
//! what is asserted is what a client sees, body and HTTP status included. The last
//! section drives the same endpoint over the OTHER protocol this model declares, Smithy
//! RPC v2 CBOR, which names the service and the operation in the request path and sends
//! no `X-Amz-Target` at all: one store, read and written through either.
//!
//! Every wait here is on a CONDITION — a record reaching the state the clock owes it, or
//! leaving the store — so a case looks again until that holds rather than sleeping for a
//! span: the deadline is generous, so a loaded or a faster host changes nothing about what
//! is asserted ([`poll_until`]).

use std::collections::BTreeMap;
use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant};

// The CBOR implementation the framework's own codec is built on: the last section writes
// its request bodies and reads its response bodies with it, so what is asserted there is
// what a client of that protocol sends and reads.
use aws_smithy_cbor::data::Type;
use aws_smithy_cbor::{Decoder, Encoder};
use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_cloudhsmv2_baldrapiservice::state::{
    encode_next_token, MAX_CLUSTERS, MAX_HSMS_PER_CLUSTER,
};
use service_com_amazonaws_cloudhsmv2_baldrapiservice::EmulatedService;
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

/// A router carrying this service and the owner of subnets, over one shared engine.
///
/// EC2 is mounted because a subnet is ITS resource: `CreateCluster` resolves every
/// identifier in `SubnetIds` against the subnets the account has, so a case has to name
/// subnets that account really holds — the ones EC2 answers with.
pub(crate) struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    pub(crate) fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
            engine,
        ));
        Self { router }
    }

    /// An EC2 client over the in-process callback into this same emulator, signed for
    /// `region` — the same hop the service under test makes.
    pub(crate) fn ec2(&self, region: &str) -> ::aws_sdk_ec2::Client {
        let config = ::aws_sdk_ec2::Config::builder()
            .behavior_version(::aws_sdk_ec2::config::BehaviorVersion::latest())
            .region(::aws_sdk_ec2::config::Region::new(region.to_string()))
            .endpoint_url(format!("https://ec2.{region}.amazonaws.com"))
            .http_client(EmbeddedEmulator::from_router(self.router.clone()).http_client())
            .credentials_provider(
                EmbeddedEmulator::from_router(self.router.clone()).aws_credentials_provider(),
            )
            .retry_config(::aws_sdk_ec2::config::retry::RetryConfig::disabled())
            .timeout_config(::aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
            .identity_cache(::aws_sdk_ec2::config::IdentityCache::no_cache())
            .stalled_stream_protection(
                ::aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled(),
            )
            .build();
        ::aws_sdk_ec2::Client::from_conf(config)
    }

    /// The account's subnets in `region`, as (Availability Zone, subnet id) pairs in zone
    /// order — ASKED of EC2, never assumed: these are the ids `CreateCluster` resolves
    /// `SubnetIds` against. Only the subnets in a zone OF THIS REGION are kept, so a case
    /// names a subnet of the region its requests are signed for.
    pub(crate) async fn subnets_in(&self, region: &str) -> Vec<(String, String)> {
        let described = self
            .ec2(region)
            .describe_subnets()
            .send()
            .await
            .expect("EC2 must report the account's subnets");
        let mut reported: Vec<(String, String)> = described
            .subnets()
            .iter()
            .filter_map(|subnet| {
                Some((
                    subnet.availability_zone()?.to_string(),
                    subnet.subnet_id()?.to_string(),
                ))
            })
            .filter(|(zone, _)| zone.len() == region.len() + 1 && zone.starts_with(region))
            .collect();
        reported.sort();
        assert!(
            !reported.is_empty(),
            "the account must have subnets in {region}, got none"
        );
        reported
    }

    /// The ids of [`Self::subnets_in`], for a case that only names them.
    pub(crate) async fn subnet_ids_in(&self, region: &str) -> Vec<String> {
        self.subnets_in(region)
            .await
            .into_iter()
            .map(|(_, id)| id)
            .collect()
    }

    /// The VPC EC2 reports `subnet_id` in — what a cluster placed in that subnet must
    /// report as its own `VpcId`.
    pub(crate) async fn vpc_of(&self, region: &str, subnet_id: &str) -> String {
        self.ec2(region)
            .describe_subnets()
            .subnet_ids(subnet_id)
            .send()
            .await
            .expect("EC2 must report the subnet")
            .subnets()
            .first()
            .and_then(::aws_sdk_ec2::types::Subnet::vpc_id)
            .expect("the subnet must name its VPC")
            .to_string()
    }

    /// Call `operation` with `body`, signed for `region` so the service resolves the
    /// request's region the way it does in production (the SigV4 credential scope).
    pub(crate) async fn call_in(&self, region: &str, operation: &str, body: &Value) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("BaldrApiService.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/cloudhsm/\
                     aws4_request, SignedHeaders=host;x-amz-date, Signature=deadbeef"
                ),
            )
            .body(Bytes::from(body.to_string()))
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        (status, parsed)
    }

    /// Call `operation` in the default test region.
    pub(crate) async fn call(&self, operation: &str, body: &Value) -> (u16, Value) {
        self.call_in(REGION, operation, body).await
    }

    /// Call `operation`, asserting a 200 and returning the response body.
    pub(crate) async fn ok(&self, case: &str, operation: &str, body: &Value) -> Value {
        let (status, response) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "case {case}: expected {operation} to answer 200, got {status} {response}"
        );
        response
    }
}

/// The region most cases sign for.
pub(crate) const REGION: &str = "us-east-1";

/// Whether `value` is one of the cloudhsm ids modelled as
/// `^<prefix>[2-7a-zA-Z]{11,16}$`.
pub(crate) fn is_modelled_id(value: &str, prefix: &str) -> bool {
    let Some(body) = value.strip_prefix(prefix) else {
        return false;
    };
    (11..=16).contains(&body.len())
        && body
            .bytes()
            .all(|b| b.is_ascii_alphabetic() || (b'2'..=b'7').contains(&b))
}

/// How many characters the body of an ISSUED cloudhsm id carries.
pub(crate) const ISSUED_BODY_LEN: usize = 11;

/// Whether `value` is a cloudhsm id of the form the service ISSUES one in,
/// `^<prefix>[a-z2-7]{11}$`: a body of [`ISSUED_BODY_LEN`] characters drawn from the
/// lowercase base32 alphabet.
///
/// Every issued id also satisfies [`is_modelled_id`] — the wider pattern the model
/// ACCEPTS, which admits uppercase letters and longer bodies — while most values that
/// pattern accepts are not ids CloudHSM ever hands out, which is why a client that
/// validates or canonicalises an id against the issued form needs this narrower one.
pub(crate) fn is_issued_id(value: &str, prefix: &str) -> bool {
    let Some(body) = value.strip_prefix(prefix) else {
        return false;
    };
    body.len() == ISSUED_BODY_LEN
        && body
            .bytes()
            .all(|b| b.is_ascii_lowercase() || (b'2'..=b'7').contains(&b))
}

/// Whether `value` is one of the ids modelled as `^<prefix>[0-9a-fA-F]{8,17}$`.
pub(crate) fn is_hex_id(value: &str, prefix: &str) -> bool {
    let Some(body) = value.strip_prefix(prefix) else {
        return false;
    };
    (8..=17).contains(&body.len()) && body.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The `__type` an awsJson1_1 error body carries.
pub(crate) fn error_code(response: &Value) -> String {
    response
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
        .to_string()
}

/// A cluster's `SubnetMapping` as a sorted AZ -> subnet map.
fn subnet_mapping(cluster: &Value) -> BTreeMap<String, String> {
    cluster
        .get("SubnetMapping")
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .map(|(az, subnet_id)| {
                    (
                        az.clone(),
                        subnet_id.as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// How long a case waits for a condition the clock owes before it gives up. Generous: it
/// is not the span under test, only the ceiling on waiting for one.
const DEADLINE: Duration = Duration::from_secs(60);

/// How long a case waits before looking again. See [`DEADLINE`].
const LOOK_AGAIN: Duration = Duration::from_millis(20);

/// Look again until `holds` answers true, or [`DEADLINE`] passes.
pub(crate) async fn poll_until<Look, Held>(what: &str, mut holds: Look)
where
    Look: FnMut() -> Held,
    Held: Future<Output = bool>,
{
    let started = Instant::now();
    loop {
        if holds().await {
            return;
        }
        assert!(
            started.elapsed() < DEADLINE,
            "case {what:?}: the condition did not hold within {DEADLINE:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// The clusters `DescribeClusters` reports with no filter at all.
async fn described_clusters(emulator: &Emulator, case: &str) -> Vec<Value> {
    emulator.ok(case, "DescribeClusters", &json!({})).await["Clusters"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// One `CreateCluster` request, and what the cluster it mints must report.
struct CreateCase {
    name: &'static str,
    region: &'static str,
    subnets: usize,
    hsm_type: &'static str,
    mode: Option<&'static str>,
    network_type: Option<&'static str>,
    retention: Option<(&'static str, &'static str)>,
    tags: Vec<(&'static str, &'static str)>,
    expected_mode: &'static str,
    expected_network_type: &'static str,
    expected_retention: (&'static str, &'static str),
}

/// The table: a `CreateCluster` answer is computed from the request, the subnets EC2
/// holds for the account and the service's documented defaults, and `DescribeClusters`
/// reports exactly the cluster that was stored. Rows vary the region, the subnet count
/// ("You must specify at least one subnet" and only one per Availability Zone), the mode,
/// the network type, the retention bounds and the tag count.
fn create_cases() -> Vec<CreateCase> {
    vec![
        CreateCase {
            name: "defaults, one subnet",
            region: "us-east-1",
            subnets: 1,
            hsm_type: "hsm2m.medium",
            mode: None,
            network_type: None,
            retention: None,
            tags: Vec::new(),
            expected_mode: "FIPS",
            expected_network_type: "IPV4",
            // CloudHSM's default retention window.
            expected_retention: ("DAYS", "90"),
        },
        CreateCase {
            name: "dualstack hsm2m across two subnets",
            region: "eu-west-2",
            subnets: 2,
            hsm_type: "hsm2m.medium",
            mode: Some("NON_FIPS"),
            network_type: Some("DUALSTACK"),
            // The published lower bound of `BackupRetentionPolicy$Value`.
            retention: Some(("DAYS", "7")),
            tags: vec![("Team", "crypto"), ("Env", "test")],
            expected_mode: "NON_FIPS",
            expected_network_type: "DUALSTACK",
            expected_retention: ("DAYS", "7"),
        },
        CreateCase {
            name: "gov region, one subnet in every Availability Zone it has",
            region: "us-gov-west-1",
            subnets: 3,
            hsm_type: "hsm2m.medium",
            mode: Some("FIPS"),
            network_type: Some("IPV4"),
            // The published upper bound of `BackupRetentionPolicy$Value`.
            retention: Some(("DAYS", "379")),
            tags: vec![("Owner", "sec")],
            expected_mode: "FIPS",
            expected_network_type: "IPV4",
            expected_retention: ("DAYS", "379"),
        },
    ]
}

impl CreateCase {
    /// This row as a `CreateCluster` request body, over `subnets` — the account's
    /// subnets in this row's region, as EC2 reports them.
    fn request(&self, subnets: &[(String, String)]) -> Value {
        let requested: Vec<String> = self
            .placed_in(subnets)
            .into_iter()
            .map(|(_, id)| id)
            .collect();
        let mut body = json!({ "HsmType": self.hsm_type, "SubnetIds": requested });
        if let Some(mode) = self.mode {
            body["Mode"] = json!(mode);
        }
        if let Some(network_type) = self.network_type {
            body["NetworkType"] = json!(network_type);
        }
        if let Some((retention_type, value)) = self.retention {
            body["BackupRetentionPolicy"] = json!({ "Type": retention_type, "Value": value });
        }
        if !self.tags.is_empty() {
            body["TagList"] = Value::Array(
                self.tags
                    .iter()
                    .map(|(key, value)| json!({ "Key": key, "Value": value }))
                    .collect(),
            );
        }
        body
    }

    /// The subnets of `subnets` this row places its cluster in: the first `self.subnets`
    /// of the account's subnets in this row's region, each in its own Availability Zone.
    fn placed_in(&self, subnets: &[(String, String)]) -> Vec<(String, String)> {
        assert!(
            subnets.len() >= self.subnets,
            "case {:?}: the account must have {} subnets in {}, got {subnets:?}",
            self.name,
            self.subnets,
            self.region
        );
        subnets[..self.subnets].to_vec()
    }

    /// The AZ -> subnet map this row's cluster must carry: the zone EC2 reports for each
    /// requested subnet, mapped to that subnet.
    fn expected_subnet_mapping(&self, subnets: &[(String, String)]) -> BTreeMap<String, String> {
        self.placed_in(subnets).into_iter().collect()
    }
}

#[tokio::test]
async fn create_cluster_computes_the_cluster_and_describe_clusters_returns_it() {
    let emulator = Emulator::new();
    let mut minted: Vec<String> = Vec::new();

    for case in create_cases() {
        let name = case.name;
        let subnets = emulator.subnets_in(case.region).await;
        let (status, response) = emulator
            .call_in(case.region, "CreateCluster", &case.request(&subnets))
            .await;
        assert_eq!(
            status, 200,
            "case {name:?}: expected CreateCluster to answer 200, got {status} {response}"
        );
        let cluster = response
            .get("Cluster")
            .cloned()
            .unwrap_or_else(|| panic!("case {name:?}: no Cluster in {response}"));

        let cluster_id = cluster["ClusterId"].as_str().unwrap_or_default().to_string();
        assert!(
            is_issued_id(&cluster_id, "cluster-"),
            "case {name:?}: expected an id of the form CloudHSM issues, \
             ^cluster-[a-z2-7]{{11}}$, got {cluster_id:?}"
        );
        assert!(
            is_modelled_id(&cluster_id, "cluster-"),
            "case {name:?}: expected an id matching ^cluster-[2-7a-zA-Z]{{11,16}}$, got \
             {cluster_id:?}"
        );
        assert!(
            !minted.contains(&cluster_id),
            "case {name:?}: expected a fresh cluster id, got the already-minted \
             {cluster_id:?}"
        );
        minted.push(cluster_id.clone());

        assert_eq!(
            cluster["HsmType"].as_str(),
            Some(case.hsm_type),
            "case {name:?}: expected the requested HsmType, got {:?}",
            cluster["HsmType"]
        );
        assert_eq!(
            cluster["State"].as_str(),
            Some("CREATE_IN_PROGRESS"),
            "case {name:?}: expected a cluster that is still being created, got {:?}",
            cluster["State"]
        );
        assert_eq!(
            cluster["BackupPolicy"].as_str(),
            Some("DEFAULT"),
            "case {name:?}: expected the only modelled BackupPolicy, got {:?}",
            cluster["BackupPolicy"]
        );
        assert_eq!(
            cluster["Mode"].as_str(),
            Some(case.expected_mode),
            "case {name:?}: expected Mode {:?}, got {:?}",
            case.expected_mode,
            cluster["Mode"]
        );
        assert_eq!(
            cluster["NetworkType"].as_str(),
            Some(case.expected_network_type),
            "case {name:?}: expected NetworkType {:?}, got {:?}",
            case.expected_network_type,
            cluster["NetworkType"]
        );
        assert_eq!(
            (
                cluster["BackupRetentionPolicy"]["Type"].as_str(),
                cluster["BackupRetentionPolicy"]["Value"].as_str()
            ),
            (
                Some(case.expected_retention.0),
                Some(case.expected_retention.1)
            ),
            "case {name:?}: expected retention {:?}, got {:?}",
            case.expected_retention,
            cluster["BackupRetentionPolicy"]
        );
        assert_eq!(
            subnet_mapping(&cluster),
            case.expected_subnet_mapping(&subnets),
            "case {name:?}: expected each requested subnet mapped under the Availability \
             Zone EC2 reports for it"
        );
        assert_eq!(
            cluster["Hsms"].as_array().map(Vec::len),
            Some(0),
            "case {name:?}: expected a new cluster to carry no HSMs, got {:?}",
            cluster["Hsms"]
        );
        assert!(
            cluster["CreateTimestamp"].is_number(),
            "case {name:?}: expected a CreateTimestamp, got {:?}",
            cluster["CreateTimestamp"]
        );
        // The VPC is the one that OWNS the requested subnets, as EC2 reports it — never
        // an id this service invented.
        let owning_vpc = emulator
            .vpc_of(case.region, &case.placed_in(&subnets)[0].1)
            .await;
        assert_eq!(
            cluster["VpcId"].as_str(),
            Some(owning_vpc.as_str()),
            "case {name:?}: expected the VPC owning the requested subnets, got {:?}",
            cluster["VpcId"]
        );
        assert!(
            is_hex_id(cluster["SecurityGroup"].as_str().unwrap_or_default(), "sg-"),
            "case {name:?}: expected a minted SecurityGroup, got {:?}",
            cluster["SecurityGroup"]
        );
        let expected_tags: Vec<Value> = case
            .tags
            .iter()
            .map(|(key, value)| json!({ "Key": key, "Value": value }))
            .collect();
        if expected_tags.is_empty() {
            assert!(
                cluster.get("TagList").is_none_or(Value::is_null),
                "case {name:?}: expected no TagList on an untagged cluster, got {:?}",
                cluster["TagList"]
            );
        } else {
            assert_eq!(
                cluster["TagList"].as_array(),
                Some(&expected_tags),
                "case {name:?}: expected the requested tags, got {:?}",
                cluster["TagList"]
            );
        }

        // The round trip: the stored cluster is what a describe returns.
        let described = emulator
            .ok(
                name,
                "DescribeClusters",
                &json!({ "Filters": { "clusterIds": [cluster_id] } }),
            )
            .await;
        let clusters = described["Clusters"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            clusters.len(),
            1,
            "case {name:?}: expected the created cluster to be described once, got \
             {described}"
        );
        let mut stored = clusters[0].clone();
        // The only member that may legitimately differ between the two answers is the
        // state, which the clock moves on its own.
        stored["State"] = cluster["State"].clone();
        assert_eq!(
            stored, cluster,
            "case {name:?}: expected DescribeClusters to return the cluster CreateCluster \
             computed"
        );
    }
}

#[tokio::test]
async fn an_hsm_is_visible_in_its_cluster_and_gone_after_it_is_deleted() {
    let emulator = Emulator::new();
    let subnets = emulator.subnets_in(REGION).await;

    // One cluster over every subnet the account has in this region, so each HSM lands in
    // a different Availability Zone and each row below selects a different subnet from
    // the stored mapping.
    let created = emulator
        .ok(
            "fixture",
            "CreateCluster",
            &json!({
                "HsmType": "hsm2m.medium",
                "SubnetIds": subnets.iter().map(|(_, id)| id.clone()).collect::<Vec<String>>(),
                "NetworkType": "DUALSTACK",
            }),
        )
        .await;
    let cluster_id = created["Cluster"]["ClusterId"]
        .as_str()
        .expect("a cluster id")
        .to_string();

    // Rows differ in the Availability Zone, in whether the caller chose the ENI
    // address, and in which of the three documented selectors deletes the HSM.
    let cases: Vec<(&str, usize, Option<&str>, &str)> = vec![
        ("the first zone, address chosen by the service, deleted by HsmId", 0, None, "HsmId"),
        ("the second zone, address chosen by the caller, deleted by EniIp", 1, Some("10.0.1.77"), "EniIp"),
        ("the third zone, address chosen by the service, deleted by EniId", 2, None, "EniId"),
    ];

    for (name, zone_index, requested_ip, selector) in cases {
        let (availability_zone, zone_subnet) = subnets[zone_index].clone();
        let mut request = json!({ "ClusterId": cluster_id, "AvailabilityZone": availability_zone });
        if let Some(ip) = requested_ip {
            request["IpAddress"] = json!(ip);
        }
        let created_hsm = emulator.ok(name, "CreateHsm", &request).await;
        let hsm = created_hsm["Hsm"].clone();

        let hsm_id = hsm["HsmId"].as_str().unwrap_or_default().to_string();
        assert!(
            is_issued_id(&hsm_id, "hsm-"),
            "case {name:?}: expected an id of the form CloudHSM issues, ^hsm-[a-z2-7]{{11}}$, \
             got {hsm_id:?}"
        );
        assert!(
            is_modelled_id(&hsm_id, "hsm-"),
            "case {name:?}: expected an id matching ^hsm-[2-7a-zA-Z]{{11,16}}$, got {hsm_id:?}"
        );
        let eni_id = hsm["EniId"].as_str().unwrap_or_default().to_string();
        assert!(
            is_hex_id(&eni_id, "eni-"),
            "case {name:?}: expected an id matching ^eni-[0-9a-fA-F]{{8,17}}$, got {eni_id:?}"
        );
        assert_eq!(
            hsm["SubnetId"].as_str(),
            Some(zone_subnet.as_str()),
            "case {name:?}: expected the cluster's subnet for {availability_zone}, got {:?}",
            hsm["SubnetId"]
        );
        assert_eq!(
            hsm["HsmType"].as_str(),
            Some("hsm2m.medium"),
            "case {name:?}: expected the cluster's HSM type, got {:?}",
            hsm["HsmType"]
        );
        assert_eq!(
            hsm["State"].as_str(),
            Some("CREATE_IN_PROGRESS"),
            "case {name:?}: expected a new HSM to still be creating, got {:?}",
            hsm["State"]
        );
        let eni_ip = hsm["EniIp"].as_str().unwrap_or_default().to_string();
        match requested_ip {
            Some(ip) => assert_eq!(
                eni_ip, ip,
                "case {name:?}: expected the requested IpAddress, got {eni_ip:?}"
            ),
            None => assert!(
                eni_ip.starts_with(&format!("10.0.{zone_index}.")),
                "case {name:?}: expected an address from that zone's range, got {eni_ip:?}"
            ),
        }
        assert!(
            hsm["EniIpV6"].as_str().is_some_and(|v6| v6.contains(':')),
            "case {name:?}: expected a DUALSTACK cluster's HSM to carry an IPv6 address, \
             got {:?}",
            hsm["EniIpV6"]
        );

        // The HSM is visible inside its cluster.
        let described = emulator
            .ok(name, "DescribeClusters", &json!({}))
            .await;
        let listed = described["Clusters"][0]["Hsms"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(
            listed.iter().any(|listed| listed["HsmId"] == hsm["HsmId"]),
            "case {name:?}: expected {hsm_id} in the cluster's Hsms, got {listed:?}"
        );

        // Deleted by whichever selector this row names.
        let mut delete = json!({ "ClusterId": cluster_id });
        delete[selector] = match selector {
            "HsmId" => json!(hsm_id),
            "EniId" => json!(eni_id),
            _ => json!(eni_ip),
        };
        let deleted = emulator.ok(name, "DeleteHsm", &delete).await;
        assert_eq!(
            deleted["HsmId"].as_str(),
            Some(hsm_id.as_str()),
            "case {name:?}: expected DeleteHsm to report the deleted HSM, got {deleted}"
        );

        // The deletion the clock owes leaves the HSM out of its cluster: look again
        // until it is gone rather than waiting for the span.
        poll_until(name, || async {
            !described_clusters(&emulator, name).await[0]["Hsms"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .any(|listed| listed["HsmId"] == hsm["HsmId"])
        })
        .await;
        let remaining = described_clusters(&emulator, name).await[0]["Hsms"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(
            !remaining.iter().any(|listed| listed["HsmId"] == hsm["HsmId"]),
            "case {name:?}: expected {hsm_id} to be gone, got {remaining:?}"
        );

        // Deleting it a second time finds nothing.
        let (status, response) = emulator.call("DeleteHsm", &delete).await;
        assert_eq!(
            (status, error_code(&response).contains("CloudHsmResourceNotFoundException")),
            (400, true),
            "case {name:?}: expected a second delete to be refused as not found, got \
             {status} {response}"
        );
    }
}

#[tokio::test]
async fn every_transition_this_emulator_owes_comes_due_on_its_own() {
    let emulator = Emulator::new();
    let subnets = emulator.subnets_in(REGION).await;
    let (zone, zone_subnet) = subnets[0].clone();

    let created = emulator
        .ok(
            "cluster",
            "CreateCluster",
            &json!({ "HsmType": "hsm2m.medium", "SubnetIds": [zone_subnet] }),
        )
        .await;
    let cluster_id = created["Cluster"]["ClusterId"]
        .as_str()
        .expect("a cluster id")
        .to_string();
    assert_eq!(
        created["Cluster"]["State"].as_str(),
        Some("CREATE_IN_PROGRESS"),
        "case \"cluster\": expected the create answer to show the transient state, got {:?}",
        created["Cluster"]["State"]
    );

    // The cluster is owed UNINITIALIZED: look again until it reports it.
    poll_until("cluster", || async {
        described_clusters(&emulator, "cluster").await[0]["State"] == json!("UNINITIALIZED")
    })
    .await;
    let described = described_clusters(&emulator, "cluster").await;
    assert_eq!(
        described[0]["State"].as_str(),
        Some("UNINITIALIZED"),
        "case \"cluster\": expected a created cluster to settle at UNINITIALIZED, got \
         {described:?}"
    );

    let hsm = emulator
        .ok(
            "hsm",
            "CreateHsm",
            &json!({ "ClusterId": cluster_id, "AvailabilityZone": zone }),
        )
        .await;
    assert_eq!(
        hsm["Hsm"]["State"].as_str(),
        Some("CREATE_IN_PROGRESS"),
        "case \"hsm\": expected the create answer to show the transient state, got {hsm}"
    );
    let hsm_id = hsm["Hsm"]["HsmId"].as_str().expect("an hsm id").to_string();

    // The HSM is owed ACTIVE.
    poll_until("hsm", || async {
        described_clusters(&emulator, "hsm").await[0]["Hsms"][0]["State"] == json!("ACTIVE")
    })
    .await;
    let described = described_clusters(&emulator, "hsm").await;
    assert_eq!(
        described[0]["Hsms"][0]["State"].as_str(),
        Some("ACTIVE"),
        "case \"hsm\": expected a created HSM to settle at ACTIVE, got {described:?}"
    );

    // A cluster that still contains an HSM cannot be deleted.
    let (status, response) = emulator
        .call("DeleteCluster", &json!({ "ClusterId": cluster_id }))
        .await;
    assert_eq!(
        (status, error_code(&response).contains("CloudHsmInvalidRequestException")),
        (400, true),
        "case \"cluster with an HSM\": expected the delete to be refused, got {status} {response}"
    );

    emulator
        .ok(
            "hsm",
            "DeleteHsm",
            &json!({ "ClusterId": cluster_id, "HsmId": hsm_id }),
        )
        .await;
    // The HSM leaves the cluster once its own deletion comes due, which is what lets the
    // cluster be deleted at all.
    poll_until("hsm", || async {
        described_clusters(&emulator, "hsm").await[0]["Hsms"]
            .as_array()
            .is_none_or(Vec::is_empty)
    })
    .await;

    let deleted = emulator
        .ok("cluster", "DeleteCluster", &json!({ "ClusterId": cluster_id }))
        .await;
    assert_eq!(
        deleted["Cluster"]["State"].as_str(),
        Some("DELETE_IN_PROGRESS"),
        "case \"cluster\": expected the delete answer to show the transient state, got {deleted}"
    );

    // The cluster is owed its terminal DELETED.
    poll_until("cluster", || async {
        described_clusters(&emulator, "cluster").await[0]["State"] == json!("DELETED")
    })
    .await;
    let described = described_clusters(&emulator, "cluster").await;
    assert_eq!(
        described[0]["State"].as_str(),
        Some("DELETED"),
        "case \"cluster\": expected a deleted cluster to settle at DELETED, got {described:?}"
    );


    // And it is no longer a resource another operation can act on.
    for (operation, body) in [
        (
            "CreateHsm",
            json!({ "ClusterId": cluster_id, "AvailabilityZone": zone }),
        ),
        ("DeleteCluster", json!({ "ClusterId": cluster_id })),
        (
            "DeleteHsm",
            json!({ "ClusterId": cluster_id, "HsmId": hsm_id }),
        ),
    ] {
        let (status, response) = emulator.call(operation, &body).await;
        assert_eq!(
            (status, error_code(&response).contains("CloudHsmResourceNotFoundException")),
            (400, true),
            "case {operation:?} on a deleted cluster: expected 400 \
             CloudHsmResourceNotFoundException, got {status} {response}"
        );
    }

    // DELETED is terminal, not a window: the record the delete left behind keeps being
    // reported in it — the refusals above resolved the cluster, and none of them, nor any
    // further read, takes the record out of the store.
    let described = described_clusters(&emulator, "cluster").await;
    assert_eq!(
        described
            .iter()
            .map(|cluster| cluster["State"].as_str())
            .collect::<Vec<Option<&str>>>(),
        vec![Some(DELETED_STATE)],
        "case \"cluster\": expected the deleted cluster to stay describable in its \
         terminal state, got {described:?}"
    );
}

/// One way a caller reads a deleted cluster back, and what that read must report: the
/// rows differ in the documented filter the read carries (none, each of `clusterIds`,
/// `states` and `vpcIds`, and a `states` list naming more than one state) and therefore
/// in which of the two clusters the answer must hold.
struct TombstoneRead {
    name: &'static str,
    /// The `Filters` member of the read, over (the deleted cluster, the live one, the
    /// VPC both are placed in).
    filters: fn(&str, &str, &str) -> Value,
    /// Whether the answer must hold the cluster whose deletion has come due.
    reports_deleted: bool,
    /// Whether it must hold the cluster that was never deleted.
    reports_live: bool,
}

/// The table: every documented way of asking for the deleted cluster back.
fn tombstone_reads() -> Vec<TombstoneRead> {
    vec![
        TombstoneRead {
            name: "no filter at all",
            filters: |_, _, _| json!({}),
            reports_deleted: true,
            reports_live: true,
        },
        TombstoneRead {
            name: "clusterIds naming the deleted cluster",
            filters: |deleted, _, _| json!({ "clusterIds": [deleted] }),
            reports_deleted: true,
            reports_live: false,
        },
        TombstoneRead {
            name: "clusterIds naming both clusters",
            filters: |deleted, live, _| json!({ "clusterIds": [deleted, live] }),
            reports_deleted: true,
            reports_live: true,
        },
        TombstoneRead {
            name: "states naming the terminal state only",
            filters: |_, _, _| json!({ "states": [DELETED_STATE] }),
            reports_deleted: true,
            reports_live: false,
        },
        TombstoneRead {
            name: "states naming the terminal state beside the live one",
            filters: |_, _, _| json!({ "states": [DELETED_STATE, SETTLED_STATE] }),
            reports_deleted: true,
            reports_live: true,
        },
        TombstoneRead {
            name: "states naming the live state only",
            filters: |_, _, _| json!({ "states": [SETTLED_STATE] }),
            reports_deleted: false,
            reports_live: true,
        },
        TombstoneRead {
            name: "vpcIds naming the VPC both clusters are placed in",
            filters: |_, _, vpc| json!({ "vpcIds": [vpc] }),
            reports_deleted: true,
            reports_live: true,
        },
        TombstoneRead {
            name: "the terminal state inside the VPC both clusters are placed in",
            filters: |_, _, vpc| json!({ "vpcIds": [vpc], "states": [DELETED_STATE] }),
            reports_deleted: true,
            reports_live: false,
        },
    ]
}

#[tokio::test]
async fn a_deleted_cluster_is_reported_in_its_terminal_state_by_every_documented_read() {
    let emulator = Emulator::new();
    let subnets = emulator.subnet_ids_in(REGION).await;
    let vpc = emulator.vpc_of(REGION, &subnets[0]).await;

    // Two clusters of the same VPC: one is deleted, the other is not, so a read that
    // reports the deleted one is shown to be SELECTING rather than reporting everything.
    let (deleted, _) = settled_cluster(&emulator, "the deleted cluster", &subnets[0]).await;
    let (live, _) = settled_cluster(&emulator, "the live cluster", &subnets[0]).await;
    emulator
        .ok(
            "the deleted cluster",
            "DeleteCluster",
            &json!({ "ClusterId": deleted }),
        )
        .await;
    // The delete is owed its terminal state: look again until the record reports it.
    poll_until("the deleted cluster", || async {
        described_cluster(&emulator, "the deleted cluster", &deleted).await["State"]
            == json!(DELETED_STATE)
    })
    .await;

    for case in tombstone_reads() {
        let name = case.name;
        let filters = (case.filters)(&deleted, &live, &vpc);
        // Read twice: a read reports a record, so the second answer must say what the
        // first did.
        for pass in ["the first read", "the second read"] {
            let answered = emulator
                .ok(name, "DescribeClusters", &json!({ "Filters": filters }))
                .await;
            let reported: Vec<(&str, &str)> = answered["Clusters"]
                .as_array()
                .map(|clusters| {
                    clusters
                        .iter()
                        .map(|cluster| {
                            (
                                cluster["ClusterId"].as_str().unwrap_or_default(),
                                cluster["State"].as_str().unwrap_or_default(),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();
            assert_eq!(
                reported
                    .iter()
                    .any(|(id, state)| *id == deleted && *state == DELETED_STATE),
                case.reports_deleted,
                "case {name:?} ({pass}): expected the deleted cluster {deleted} to be \
                 reported in {DELETED_STATE}: {}, got {reported:?}",
                case.reports_deleted
            );
            assert_eq!(
                reported.iter().any(|(id, _)| *id == live),
                case.reports_live,
                "case {name:?} ({pass}): expected the live cluster {live} to be \
                 reported: {}, got {reported:?}",
                case.reports_live
            );
        }
    }

    // A second deletion keeps the first record: the store holds a record per deleted
    // cluster, not one.
    emulator
        .ok(
            "the live cluster",
            "DeleteCluster",
            &json!({ "ClusterId": live }),
        )
        .await;
    poll_until("the live cluster", || async {
        described_cluster(&emulator, "the live cluster", &live).await["State"]
            == json!(DELETED_STATE)
    })
    .await;
    let mut both: Vec<(String, String)> = described_clusters(&emulator, "both clusters")
        .await
        .iter()
        .map(|cluster| {
            (
                cluster["ClusterId"].as_str().unwrap_or_default().to_string(),
                cluster["State"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    both.sort();
    let mut expected = vec![
        (deleted.clone(), DELETED_STATE.to_string()),
        (live.clone(), DELETED_STATE.to_string()),
    ];
    expected.sort();
    assert_eq!(
        both, expected,
        "case \"both clusters\": expected both deleted clusters to stay describable in \
         {DELETED_STATE}, got {both:?}"
    );
}

#[tokio::test]
async fn the_store_refuses_to_grow_past_the_ceilings_it_keeps_on_itself() {
    // Clusters: the store holds MAX_CLUSTERS of them and refuses the next create.
    let emulator = Emulator::new();
    let subnets = emulator.subnets_in(REGION).await;
    let (_, zone_subnet) = subnets[0].clone();
    for index in 0..MAX_CLUSTERS {
        emulator
            .ok(
                &format!("cluster {index}"),
                "CreateCluster",
                &json!({ "HsmType": "hsm2m.medium", "SubnetIds": [zone_subnet] }),
            )
            .await;
    }
    let (status, response) = emulator
        .call(
            "CreateCluster",
            &json!({ "HsmType": "hsm2m.medium", "SubnetIds": [zone_subnet] }),
        )
        .await;
    assert_eq!(
        (status, error_code(&response).contains("CloudHsmServiceException")),
        (400, true),
        "case \"one cluster past the ceiling\": expected 400 CloudHsmServiceException, got \
         {status} {response}"
    );

    // HSMs: one cluster holds MAX_HSMS_PER_CLUSTER of them — including the ones whose
    // address the caller chose, which is the path that bypasses address exhaustion —
    // and refuses the next create.
    let emulator = Emulator::new();
    // A fresh emulator holds a fresh account, so its subnets are its own.
    let subnets = emulator.subnets_in(REGION).await;
    let (zone, zone_subnet) = subnets[0].clone();
    let created = emulator
        .ok(
            "fixture",
            "CreateCluster",
            &json!({ "HsmType": "hsm2m.medium", "SubnetIds": [zone_subnet] }),
        )
        .await;
    let cluster_id = created["Cluster"]["ClusterId"]
        .as_str()
        .expect("a cluster id")
        .to_string();
    let availability_zone = zone;
    for index in 0..MAX_HSMS_PER_CLUSTER {
        let mut request =
            json!({ "ClusterId": cluster_id, "AvailabilityZone": availability_zone });
        // Half the rows let the service choose the address, half choose it themselves.
        if index % 2 == 0 {
            request["IpAddress"] = json!(format!("10.1.0.{}", index + 4));
        }
        emulator
            .ok(&format!("hsm {index}"), "CreateHsm", &request)
            .await;
    }
    let (status, response) = emulator
        .call(
            "CreateHsm",
            &json!({
                "ClusterId": cluster_id,
                "AvailabilityZone": availability_zone,
                "IpAddress": "10.2.0.9",
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&response).contains("CloudHsmServiceException")),
        (400, true),
        "case \"one HSM past the ceiling\": expected 400 CloudHsmServiceException, got \
         {status} {response}"
    );
}

#[tokio::test]
async fn describe_clusters_pages_by_max_results_and_round_trips_next_token() {
    let emulator = Emulator::new();
    let subnets = emulator.subnet_ids_in(REGION).await;

    let mut created: Vec<String> = Vec::new();
    for index in 0..7 {
        let response = emulator
            .ok(
                "fixture",
                "CreateCluster",
                &json!({
                    "HsmType": "hsm2m.medium",
                    "SubnetIds": [subnets[index % subnets.len()]],
                }),
            )
            .await;
        created.push(
            response["Cluster"]["ClusterId"]
                .as_str()
                .expect("a cluster id")
                .to_string(),
        );
    }
    created.sort();

    // Rows vary the page size across the modelled `range 1..25`: both bounds and two
    // sizes that do not divide the cluster count.
    for page_size in [1_usize, 2, 3, 25] {
        let name = format!("MaxResults {page_size}");
        let mut seen: Vec<String> = Vec::new();
        let mut next_token: Option<String> = None;
        let mut pages = 0;

        loop {
            let mut request = json!({ "MaxResults": page_size });
            if let Some(token) = &next_token {
                request["NextToken"] = json!(token);
            }
            let response = emulator.ok(&name, "DescribeClusters", &request).await;
            let page = response["Clusters"].as_array().cloned().unwrap_or_default();
            assert!(
                page.len() <= page_size,
                "case {name:?}: expected at most {page_size} clusters in a page, got {}",
                page.len()
            );
            for cluster in &page {
                seen.push(
                    cluster["ClusterId"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                );
            }
            next_token = response["NextToken"].as_str().map(str::to_string);
            pages += 1;
            assert!(
                pages <= 10,
                "case {name:?}: expected paging to terminate, got {pages} pages"
            );
            if next_token.is_none() {
                break;
            }
        }

        let mut unique = seen.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(
            unique.len(),
            seen.len(),
            "case {name:?}: expected no cluster on two pages, got {seen:?}"
        );
        let mut sorted = seen.clone();
        sorted.sort();
        assert_eq!(
            sorted, created,
            "case {name:?}: expected paging to report every stored cluster exactly once"
        );
        assert_eq!(
            pages,
            created.len().div_ceil(page_size),
            "case {name:?}: expected {} pages for {} clusters",
            created.len().div_ceil(page_size),
            created.len()
        );
    }
}

#[tokio::test]
async fn requests_outside_the_documented_rules_are_refused() {
    let emulator = Emulator::new();
    let subnets = emulator.subnet_ids_in(REGION).await;
    let first = subnets[0].clone();
    let second = subnets[1].clone();
    let zone = emulator.subnets_in(REGION).await[0].0.clone();

    let created = emulator
        .ok(
            "fixture",
            "CreateCluster",
            &json!({ "HsmType": "hsm2m.medium", "SubnetIds": [first, second] }),
        )
        .await;
    let cluster_id = created["Cluster"]["ClusterId"]
        .as_str()
        .expect("a cluster id")
        .to_string();
    let unknown_cluster = "cluster-aaaaaaaaaaa2";
    let unknown_hsm = "hsm-aaaaaaaaaaa2";

    // Each row: the rule, the request that breaks it, and the modelled error it must
    // answer with. Every one is a 400.
    let cases: Vec<(&str, &str, Value, &str)> = vec![
        (
            "an HSM type outside the documented catalog",
            "CreateCluster",
            json!({ "HsmType": "hsm9.large", "SubnetIds": [first] }),
            "CloudHsmInvalidRequestException",
        ),
        (
            "an HSM type CloudHSM no longer provisions",
            "CreateCluster",
            json!({ "HsmType": "hsm1.medium", "SubnetIds": [first] }),
            "CloudHsmInvalidRequestException",
        ),
        // A subnet named twice is NOT one zone twice: it names one subnet, which is served
        // (see the suite on `SubnetIds` as a set). Two DIFFERENT subnets of one zone are
        // what that rule refuses, and that is where it is covered.
        (
            "a retention window one day below the published range",
            "CreateCluster",
            json!({
                "HsmType": "hsm2m.medium",
                "SubnetIds": [first],
                "BackupRetentionPolicy": { "Type": "DAYS", "Value": "6" },
            }),
            "CloudHsmInvalidRequestException",
        ),
        (
            "a retention window one day above the published range",
            "CreateCluster",
            json!({
                "HsmType": "hsm2m.medium",
                "SubnetIds": [first],
                "BackupRetentionPolicy": { "Type": "DAYS", "Value": "380" },
            }),
            "CloudHsmInvalidRequestException",
        ),
        (
            "a retention policy missing its Value",
            "CreateCluster",
            json!({
                "HsmType": "hsm2m.medium",
                "SubnetIds": [first],
                "BackupRetentionPolicy": { "Type": "DAYS" },
            }),
            "CloudHsmInvalidRequestException",
        ),
        (
            "a source backup this emulator does not hold",
            "CreateCluster",
            json!({
                "HsmType": "hsm2m.medium",
                "SubnetIds": [first],
                "SourceBackupId": "backup-aaaaaaaaaaa2",
            }),
            "CloudHsmResourceNotFoundException",
        ),
        (
            "an HSM in a cluster that does not exist",
            "CreateHsm",
            json!({ "ClusterId": unknown_cluster, "AvailabilityZone": zone }),
            "CloudHsmResourceNotFoundException",
        ),
        (
            "an HSM in a zone the cluster has no subnet in",
            "CreateHsm",
            json!({ "ClusterId": cluster_id, "AvailabilityZone": format!("{REGION}f") }),
            "CloudHsmInvalidRequestException",
        ),
        (
            "an HSM in another region's zone",
            "CreateHsm",
            json!({ "ClusterId": cluster_id, "AvailabilityZone": "eu-west-2a" }),
            "CloudHsmInvalidRequestException",
        ),
        (
            "a delete naming no HSM at all",
            "DeleteHsm",
            json!({ "ClusterId": cluster_id }),
            "CloudHsmInvalidRequestException",
        ),
        (
            "a delete naming an HSM the cluster does not contain",
            "DeleteHsm",
            json!({ "ClusterId": cluster_id, "HsmId": unknown_hsm }),
            "CloudHsmResourceNotFoundException",
        ),
        (
            "a delete in a cluster that does not exist",
            "DeleteHsm",
            json!({ "ClusterId": unknown_cluster, "HsmId": unknown_hsm }),
            "CloudHsmResourceNotFoundException",
        ),
        (
            "a cluster delete naming a cluster that does not exist",
            "DeleteCluster",
            json!({ "ClusterId": unknown_cluster }),
            "CloudHsmResourceNotFoundException",
        ),
        (
            "a filter field the operation does not document",
            "DescribeClusters",
            json!({ "Filters": { "clusterNames": ["anything"] } }),
            "CloudHsmInvalidRequestException",
        ),
        (
            "a NextToken this emulator never minted",
            "DescribeClusters",
            json!({ "NextToken": "not-a-token" }),
            "CloudHsmInvalidRequestException",
        ),
    ];

    for (name, operation, body, expected) in cases {
        let (status, response) = emulator.call(operation, &body).await;
        let code = error_code(&response);
        assert_eq!(
            (status, code.contains(expected)),
            (400, true),
            "case {name:?}: expected {operation} to answer 400 {expected}, got {status} \
             {response}"
        );
    }
}

#[tokio::test]
async fn describe_clusters_filters_on_every_documented_field() {
    let emulator = Emulator::new();
    let subnets = emulator.subnet_ids_in(REGION).await;

    let mut clusters: Vec<Value> = Vec::new();
    for subnet_id in subnets.iter().take(3) {
        let response = emulator
            .ok(
                "fixture",
                "CreateCluster",
                &json!({ "HsmType": "hsm2m.medium", "SubnetIds": [subnet_id] }),
            )
            .await;
        clusters.push(response["Cluster"].clone());
    }
    // `states` selects on the state the clusters report, so look again until every one of
    // them has settled at the state the clock owes it.
    let created = clusters.len();
    poll_until("fixture", || async {
        described_clusters(&emulator, "fixture")
            .await
            .iter()
            .filter(|cluster| cluster["State"] == json!("UNINITIALIZED"))
            .count()
            == created
    })
    .await;

    let first_id = clusters[0]["ClusterId"].as_str().unwrap_or_default();
    // Every one of them was placed in a subnet of the account's default VPC, so that id
    // selects all of them — the VPC a cluster reports is the one that owns its subnets.
    let owning_vpc = clusters[1]["VpcId"].as_str().unwrap_or_default();

    let cases: Vec<(&str, Value, usize)> = vec![
        ("clusterIds", json!({ "clusterIds": [first_id] }), 1),
        ("vpcIds", json!({ "vpcIds": [owning_vpc] }), created),
        (
            "vpcIds, a VPC no cluster is in",
            json!({ "vpcIds": ["vpc-ffffffffffffffff0"] }),
            0,
        ),
        ("states", json!({ "states": ["UNINITIALIZED"] }), created),
        ("states, none matching", json!({ "states": ["ACTIVE"] }), 0),
        (
            "clusterIds and states together",
            json!({ "clusterIds": [first_id], "states": ["ACTIVE"] }),
            0,
        ),
        (
            "an id no cluster carries",
            json!({ "clusterIds": ["cluster-aaaaaaaaaaa2"] }),
            0,
        ),
    ];

    for (name, filters, expected) in cases {
        let response = emulator
            .ok(name, "DescribeClusters", &json!({ "Filters": filters }))
            .await;
        let returned = response["Clusters"].as_array().map(Vec::len).unwrap_or(0);
        assert_eq!(
            returned, expected,
            "case {name:?}: expected {expected} clusters, got {returned} in {response}"
        );
    }
}

#[tokio::test]
async fn operations_outside_this_slice_still_answer_501() {
    let emulator = Emulator::new();

    for (operation, body) in [
        ("GetResourcePolicy", json!({})),
        ("DescribeBackups", json!({})),
    ] {
        let (status, response) = emulator.call(operation, &body).await;
        assert_eq!(
            status, 501,
            "case {operation:?}: expected a scaffolded operation to answer 501, got \
             {status} {response}"
        );
    }
}

// --- `ListTags` -------------------------------------------------------------------
//
// The rule: `ListTags` reports exactly the tags the store holds for the resource the
// request names, in one total order, paged by `MaxResults` with a `NextToken` that
// resumes that order, and refuses an identifier no resource of this emulator carries.

/// The maxima the `Tag` shape models for a tag's members
/// (`smithy_query(query="shape",shape="Tag")`): `Key` is `len 1..128` and `Value` is
/// `len 0..256`, both matching `^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$`.
const TAG_KEY_MAX: usize = 128;
/// See [`TAG_KEY_MAX`].
const TAG_VALUE_MAX: usize = 256;

/// The most tags one resource carries: `TagList` models `len 1..50`.
const TAG_LIST_MAX: usize = 50;

/// The page-size bounds `ListTags` publishes for `MaxResults`: `MaxSize` models
/// `range 1..100`.
const LIST_TAGS_PAGE_MIN: usize = 1;
/// See [`LIST_TAGS_PAGE_MIN`].
const LIST_TAGS_PAGE_MAX: usize = 100;

/// The modelled error this service answers a request naming a resource it cannot find
/// with.
const NOT_FOUND: &str = "CloudHsmResourceNotFoundException";

/// The modelled error it answers a request that is not valid with.
const INVALID_REQUEST: &str = "CloudHsmInvalidRequestException";

/// A cluster id inside the modelled `ResourceId` pattern that no account holds.
const UNHELD_CLUSTER: &str = "cluster-aaaaaaaaaaa2";

/// A backup id inside the same pattern. This emulator mints no backups at all.
const UNHELD_BACKUP: &str = "backup-aaaaaaaaaaa2";

/// The tag sets the `ListTags` table creates its cluster with.
///
/// Rows differ in the tag COUNT (none, one, several, the modelled maximum), in the order
/// the keys arrive in, and in the form of the keys and values: every character class the
/// modelled `Tag` pattern allows, the empty value `TagValue`'s `len 0..256` permits, and
/// a key and a value at their modelled length maxima.
fn tag_cases() -> Vec<(&'static str, Vec<(String, String)>)> {
    let tag = |key: &str, value: &str| (key.to_string(), value.to_string());
    vec![
        ("no tags at all", Vec::new()),
        ("one tag", vec![tag("Team", "crypto")]),
        (
            "keys that arrive out of order, one with the empty value the model allows",
            vec![tag("zeta", "last"), tag("Alpha", ""), tag("mu", "middle")],
        ),
        (
            "every character class the modelled tag pattern allows",
            vec![
                tag("cost.center:ops/unit=1+2-3@aws", "a value with spaces"),
                tag("Ünicode Λetters", "wert"),
                tag("1_2", "3"),
            ],
        ),
        (
            "a key and a value at the modelled length maxima",
            vec![tag(&"k".repeat(TAG_KEY_MAX), &"v".repeat(TAG_VALUE_MAX))],
        ),
        (
            "the modelled maximum of 50 tags",
            (0..TAG_LIST_MAX)
                .map(|index| (format!("key-{index:02}"), format!("value-{index}")))
                .collect(),
        ),
    ]
}

/// `tags` as the `TagList` a request carries.
fn tag_list(tags: &[(String, String)]) -> Vec<Value> {
    tags.iter()
        .map(|(key, value)| json!({ "Key": key, "Value": value }))
        .collect()
}

/// `tags` in the order a listing must report them: tag keys are unique within a
/// resource, so ordering by key is the total order a resumable page token needs.
fn tags_by_key(tags: &[(String, String)]) -> Vec<Value> {
    let mut ordered = tags.to_vec();
    ordered.sort();
    tag_list(&ordered)
}

/// The `Key` of each tag of `listed`, so a difference names the tag rather than the
/// whole page.
fn tag_keys(listed: &[Value]) -> Vec<String> {
    listed
        .iter()
        .map(|tag| tag["Key"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Page `ListTags` over `resource_id` to exhaustion, answering the tags it reported in
/// order and how many pages that took.
///
/// Asserts along the way what paging itself promises: the required `TagList` member is
/// always there, no page is longer than the requested size, and the walk terminates.
async fn list_every_tag(
    emulator: &Emulator,
    case: &str,
    resource_id: &str,
    page_size: Option<usize>,
) -> (Vec<Value>, usize) {
    let mut listed: Vec<Value> = Vec::new();
    let mut next_token: Option<String> = None;
    let mut pages = 0;

    loop {
        let mut request = json!({ "ResourceId": resource_id });
        if let Some(size) = page_size {
            request["MaxResults"] = json!(size);
        }
        if let Some(token) = &next_token {
            request["NextToken"] = json!(token);
        }
        let response = emulator.ok(case, "ListTags", &request).await;
        let page = response["TagList"].as_array().cloned().unwrap_or_else(|| {
            panic!("case {case:?}: expected the required TagList member, got {response}")
        });
        if let Some(size) = page_size {
            assert!(
                page.len() <= size,
                "case {case:?}: expected at most {size} tags in a page, got {}",
                page.len()
            );
        }
        listed.extend(page);
        next_token = response["NextToken"].as_str().map(str::to_string);
        pages += 1;
        assert!(
            pages <= TAG_LIST_MAX + 1,
            "case {case:?}: expected paging to terminate, got {pages} pages"
        );
        if next_token.is_none() {
            break;
        }
    }

    (listed, pages)
}

#[tokio::test]
async fn list_tags_reports_the_tags_the_resource_carries_and_pages_them() {
    let emulator = Emulator::new();
    let subnets = emulator.subnet_ids_in(REGION).await;

    for (name, tags) in tag_cases() {
        let mut request = json!({ "HsmType": "hsm2m.medium", "SubnetIds": [subnets[0]] });
        if !tags.is_empty() {
            request["TagList"] = Value::Array(tag_list(&tags));
        }
        let created = emulator.ok(name, "CreateCluster", &request).await;
        let cluster_id = created["Cluster"]["ClusterId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {name:?}: no cluster id in {created}"))
            .to_string();
        let expected = tags_by_key(&tags);

        // Page sizes: none at all, both bounds the model publishes, and two sizes that do
        // not divide the tag count.
        for page_size in [
            None,
            Some(LIST_TAGS_PAGE_MIN),
            Some(2),
            Some(7),
            Some(LIST_TAGS_PAGE_MAX),
        ] {
            let case = format!("{name}, MaxResults {page_size:?}");
            let (listed, pages) = list_every_tag(&emulator, &case, &cluster_id, page_size).await;
            assert_eq!(
                listed,
                expected,
                "case {case:?}: expected every tag the cluster carries exactly once, \
                 ordered by key, got {:?}",
                tag_keys(&listed)
            );
            let expected_pages = match page_size {
                Some(size) => expected.len().div_ceil(size).max(1),
                None => 1,
            };
            assert_eq!(
                pages, expected_pages,
                "case {case:?}: expected {expected_pages} pages for {} tags, got {pages}",
                expected.len()
            );
        }

        // Listing is a READ: the tags are still exactly the ones the cluster carries, both
        // to a second listing and to the cluster the describe projects.
        let (again, _) = list_every_tag(&emulator, name, &cluster_id, None).await;
        assert_eq!(
            again,
            expected,
            "case {name:?}: expected a second listing to report the same tags, got {:?}",
            tag_keys(&again)
        );
        let described = emulator
            .ok(
                name,
                "DescribeClusters",
                &json!({ "Filters": { "clusterIds": [cluster_id] } }),
            )
            .await;
        let mut projected = described["Clusters"][0]["TagList"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        projected.sort_by_key(|tag| tag["Key"].as_str().unwrap_or_default().to_string());
        assert_eq!(
            projected,
            expected,
            "case {name:?}: expected the listed tags to be the ones the cluster carries, \
             got {:?}",
            tag_keys(&projected)
        );
    }
}

#[tokio::test]
async fn list_tags_refuses_an_identifier_and_a_token_it_cannot_resolve() {
    let emulator = Emulator::new();
    let subnets = emulator.subnet_ids_in(REGION).await;
    let created = emulator
        .ok(
            "fixture",
            "CreateCluster",
            &json!({
                "HsmType": "hsm2m.medium",
                "SubnetIds": [subnets[0]],
                "TagList": [{ "Key": "Team", "Value": "crypto" }],
            }),
        )
        .await;
    let cluster_id = created["Cluster"]["ClusterId"]
        .as_str()
        .expect("a cluster id")
        .to_string();

    // A token this emulator really mints, resuming at a key the resource does not carry:
    // well formed, and still not a page of this listing.
    let stale_token = encode_next_token("a key no tag of this cluster carries");

    // Each row: the rule, the request that breaks it, the modelled error it must answer
    // with, and the sentence that error carries when the rule fixes one. Every row is a
    // 400.
    let cases: Vec<(&str, Value, &str, Option<String>)> = vec![
        (
            "a cluster this emulator does not hold",
            json!({ "ResourceId": UNHELD_CLUSTER }),
            NOT_FOUND,
            Some(format!("The resource '{UNHELD_CLUSTER}' was not found.")),
        ),
        (
            "a backup, of which this emulator holds none",
            json!({ "ResourceId": UNHELD_BACKUP }),
            NOT_FOUND,
            Some(format!("The resource '{UNHELD_BACKUP}' was not found.")),
        ),
        (
            "an identifier outside the modelled ResourceId pattern",
            json!({ "ResourceId": "cluster-not+an+id" }),
            INVALID_REQUEST,
            None,
        ),
        (
            "no ResourceId at all",
            json!({}),
            INVALID_REQUEST,
            None,
        ),
        (
            "a NextToken this emulator never minted",
            json!({ "ResourceId": cluster_id, "NextToken": "not-a-token" }),
            INVALID_REQUEST,
            None,
        ),
        (
            "a NextToken resuming at a tag the resource does not carry",
            json!({ "ResourceId": cluster_id, "NextToken": stale_token }),
            INVALID_REQUEST,
            None,
        ),
        (
            "MaxResults one below the modelled range",
            json!({ "ResourceId": cluster_id, "MaxResults": LIST_TAGS_PAGE_MIN - 1 }),
            INVALID_REQUEST,
            None,
        ),
        (
            "MaxResults one above the modelled range",
            json!({ "ResourceId": cluster_id, "MaxResults": LIST_TAGS_PAGE_MAX + 1 }),
            INVALID_REQUEST,
            None,
        ),
    ];

    for (name, body, expected, expected_message) in cases {
        let (status, response) = emulator.call("ListTags", &body).await;
        let code = error_code(&response);
        assert_eq!(
            (status, code.contains(expected)),
            (400, true),
            "case {name:?}: expected ListTags to answer 400 {expected}, got {status} \
             {response}"
        );
        if let Some(sentence) = expected_message {
            let message = response["Message"].as_str().unwrap_or_default();
            assert_eq!(
                message, sentence,
                "case {name:?}: expected the refusal to say {sentence:?}, got {message:?}"
            );
        }
    }
}

/// The tag sets the "a tag set does not outlive its resource" table creates its clusters
/// with: the rows differ in the tag COUNT the deleted resource's set would hold (none,
/// one, the modelled maximum), so what is asserted is the resolution of the identifier
/// rather than the tags behind it.
fn outliving_tag_rows() -> Vec<(&'static str, Vec<(String, String)>)> {
    vec![
        ("no tags at all", Vec::new()),
        (
            "one tag",
            vec![("Team".to_string(), "crypto".to_string())],
        ),
        (
            "the modelled maximum of 50 tags",
            generated_tags("key", TAG_LIST_MAX),
        ),
    ]
}

/// Every operation of this service keyed by a `ResourceId`, as a request against
/// `resource_id` (`smithy_query(query="operation",operation="ListTags,TagResource,\
/// UntagResource")` — each models `CloudHsmResourceNotFoundException`).
fn resource_keyed_tag_calls(resource_id: &str) -> Vec<(&'static str, Value)> {
    vec![
        ("ListTags", json!({ "ResourceId": resource_id })),
        (
            "TagResource",
            json!({
                "ResourceId": resource_id,
                "TagList": [{ "Key": "Team", "Value": "crypto" }],
            }),
        ),
        (
            "UntagResource",
            json!({ "ResourceId": resource_id, "TagKeyList": ["Team"] }),
        ),
    ]
}

#[tokio::test]
async fn a_tag_set_does_not_outlive_the_cluster_that_carries_it() {
    let emulator = Emulator::new();
    let subnets = emulator.subnet_ids_in(REGION).await;

    for (row, tags) in outliving_tag_rows() {
        // The control: a cluster of the account that was NOT deleted reports the tags it
        // carries, so what the rows below assert is the deletion rather than the tag set.
        let live = cluster_with_tags(&emulator, row, &subnets[0], &tags).await;
        let listed = emulator
            .ok(row, "ListTags", &json!({ "ResourceId": live }))
            .await;
        assert_eq!(
            listed["TagList"].as_array().cloned().unwrap_or_default(),
            tags_by_key(&tags),
            "case {row:?}: expected a live cluster to report the tags it carries, got \
             {listed}"
        );

        // The two points a cluster's deletion is read at: accepted, and come due.
        for point in [
            "the delete has been accepted",
            "the delete has come due",
        ] {
            let case = format!("{row}, {point}");
            let cluster_id = cluster_with_tags(&emulator, &case, &subnets[0], &tags).await;
            emulator
                .ok(&case, "DeleteCluster", &json!({ "ClusterId": cluster_id }))
                .await;
            if point == "the delete has come due" {
                // Owed its terminal state: look again until the record reports it.
                poll_until(&case, || async {
                    described_cluster(&emulator, &case, &cluster_id).await["State"]
                        == json!(DELETED_STATE)
                })
                .await;
            }

            let expected_message = format!("The resource '{cluster_id}' was not found.");
            for (operation, body) in resource_keyed_tag_calls(&cluster_id) {
                let (status, response) = emulator.call(operation, &body).await;
                let message = response["Message"].as_str().unwrap_or_default().to_string();
                assert_eq!(
                    (status, error_code(&response).contains(NOT_FOUND), &message),
                    (400, true, &expected_message),
                    "case {case:?}: expected {operation} to answer 400 {NOT_FOUND} saying \
                     {expected_message:?}, got {status} {response}"
                );
            }

            // The refusal is the identifier resolving to nothing, not the record leaving
            // the store: the describe that reports records still reports this cluster.
            let described = described_cluster(&emulator, &case, &cluster_id).await;
            assert_eq!(
                described["ClusterId"].as_str(),
                Some(cluster_id.as_str()),
                "case {case:?}: expected the deleted cluster to stay describable, got \
                 {described}"
            );
        }
    }
}

// --- `TagResource` ----------------------------------------------------------------
//
// The rule: `TagResource` takes each tag of the request and, keyed by the tag's KEY,
// either replaces the value the named resource already holds for that key or adds the
// pair, leaving every other tag of the resource as it was ("Adds or overwrites one or
// more tags"); the resource ends up carrying at most the tags `TagList` models; and an
// identifier no resource of this emulator holds is refused as a missing resource with
// nothing written.

/// One row of the upsert table: the tags the cluster is created with, the tags one
/// `TagResource` call then applies, and what the resource must carry afterwards.
struct UpsertRow {
    name: &'static str,
    initial: Vec<(String, String)>,
    applied: Vec<(String, String)>,
    expected: Vec<(String, String)>,
}

/// `count` distinct tags, keyed `<prefix>-NN`.
fn generated_tags(prefix: &str, count: usize) -> Vec<(String, String)> {
    (0..count)
        .map(|index| (format!("{prefix}-{index:02}"), format!("value-{index}")))
        .collect()
}

/// The rows differ along what the rule generalises over: how many tags arrive, whether
/// each key is one the resource already carries, the FORM of the keys and values (every
/// character class the modelled `Tag` pattern allows, the empty value `TagValue`'s
/// `len 0..256` permits, a key and a value at their modelled length maxima), and how full
/// the resource already is.
fn tag_upsert_rows() -> Vec<UpsertRow> {
    let tag = |key: &str, value: &str| (key.to_string(), value.to_string());
    let every_class = tag("cost.center:ops/unit=1+2-3@aws", "Ünicode Λetters and spaces");
    vec![
        UpsertRow {
            name: "one tag onto an untagged cluster",
            initial: Vec::new(),
            applied: vec![tag("Team", "crypto")],
            expected: vec![tag("Team", "crypto")],
        },
        UpsertRow {
            name: "a key the cluster does not carry is added beside the ones it does",
            initial: vec![tag("Team", "crypto")],
            applied: vec![tag("Env", "prod")],
            expected: vec![tag("Env", "prod"), tag("Team", "crypto")],
        },
        UpsertRow {
            name: "a key the cluster carries is overwritten, not duplicated",
            initial: vec![tag("Team", "crypto")],
            applied: vec![tag("Team", "platform")],
            expected: vec![tag("Team", "platform")],
        },
        UpsertRow {
            name: "one request both overwrites and adds",
            initial: vec![tag("Team", "crypto"), tag("Env", "dev")],
            applied: vec![tag("Env", "prod"), tag("Owner", "security")],
            expected: vec![
                tag("Env", "prod"),
                tag("Owner", "security"),
                tag("Team", "crypto"),
            ],
        },
        UpsertRow {
            name: "the same tag applied again changes nothing",
            initial: vec![tag("Team", "crypto")],
            applied: vec![tag("Team", "crypto")],
            expected: vec![tag("Team", "crypto")],
        },
        UpsertRow {
            name: "a key named twice in one request keeps the last value",
            initial: Vec::new(),
            applied: vec![tag("Team", "crypto"), tag("Team", "platform")],
            expected: vec![tag("Team", "platform")],
        },
        UpsertRow {
            name: "every character class the modelled tag pattern allows",
            initial: Vec::new(),
            applied: vec![every_class.clone()],
            expected: vec![every_class],
        },
        UpsertRow {
            name: "the empty value the modelled TagValue permits",
            initial: vec![tag("Team", "crypto")],
            applied: vec![tag("Team", "")],
            expected: vec![tag("Team", "")],
        },
        UpsertRow {
            name: "a key and a value at their modelled length maxima",
            initial: Vec::new(),
            applied: vec![tag(&"k".repeat(TAG_KEY_MAX), &"v".repeat(TAG_VALUE_MAX))],
            expected: vec![tag(&"k".repeat(TAG_KEY_MAX), &"v".repeat(TAG_VALUE_MAX))],
        },
        UpsertRow {
            name: "several tags at once, filling the cluster to the modelled maximum",
            initial: generated_tags("held", TAG_LIST_MAX / 2),
            applied: generated_tags("more", TAG_LIST_MAX / 2),
            expected: generated_tags("held", TAG_LIST_MAX / 2)
                .into_iter()
                .chain(generated_tags("more", TAG_LIST_MAX / 2))
                .collect(),
        },
        UpsertRow {
            name: "a cluster already at the maximum takes an overwrite of a key it carries",
            initial: generated_tags("full", TAG_LIST_MAX),
            applied: vec![tag("full-07", "replaced")],
            expected: generated_tags("full", TAG_LIST_MAX)
                .into_iter()
                .map(|(key, value)| {
                    if key == "full-07" {
                        (key, "replaced".to_string())
                    } else {
                        (key, value)
                    }
                })
                .collect(),
        },
    ]
}

/// A cluster of the account in `subnet`, carrying `tags` from the start.
async fn cluster_with_tags(
    emulator: &Emulator,
    case: &str,
    subnet: &str,
    tags: &[(String, String)],
) -> String {
    let mut request = json!({ "HsmType": "hsm2m.medium", "SubnetIds": [subnet] });
    if !tags.is_empty() {
        request["TagList"] = Value::Array(tag_list(tags));
    }
    let created = emulator.ok(case, "CreateCluster", &request).await;
    created["Cluster"]["ClusterId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no cluster id in {created}"))
        .to_string()
}

/// The tags `DescribeClusters` projects onto the cluster `cluster_id` names, ordered by
/// key so one assertion reads either reader's answer.
async fn projected_tags(emulator: &Emulator, case: &str, cluster_id: &str) -> Vec<Value> {
    let described = emulator
        .ok(
            case,
            "DescribeClusters",
            &json!({ "Filters": { "clusterIds": [cluster_id] } }),
        )
        .await;
    let mut projected = described["Clusters"][0]["TagList"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    projected.sort_by_key(|tag| tag["Key"].as_str().unwrap_or_default().to_string());
    projected
}

#[tokio::test]
async fn tag_resource_adds_or_overwrites_the_tags_the_resource_carries() {
    let emulator = Emulator::new();
    let subnets = emulator.subnet_ids_in(REGION).await;

    for row in tag_upsert_rows() {
        let case = row.name;
        let cluster_id = cluster_with_tags(&emulator, case, &subnets[0], &row.initial).await;

        let tagged = emulator
            .ok(
                case,
                "TagResource",
                &json!({
                    "ResourceId": cluster_id,
                    "TagList": Value::Array(tag_list(&row.applied)),
                }),
            )
            .await;
        assert!(
            tagged.as_object().is_some_and(serde_json::Map::is_empty) || tagged.is_null(),
            "case {case:?}: TagResource models an empty output, got {tagged}"
        );

        let expected = tags_by_key(&row.expected);
        let (listed, _) = list_every_tag(&emulator, case, &cluster_id, None).await;
        assert_eq!(
            listed,
            expected,
            "case {case:?}: expected ListTags to report the tags the cluster now carries, \
             got {:?}",
            tag_keys(&listed)
        );
        let projected = projected_tags(&emulator, case, &cluster_id).await;
        assert_eq!(
            projected,
            expected,
            "case {case:?}: expected the describe to project the same tags, got {:?}",
            tag_keys(&projected)
        );
    }
}

/// One row of the ceiling table: how full the cluster already is, the tags one call then
/// applies, and the status that call must answer.
struct TagLimitRow {
    name: &'static str,
    held: usize,
    applied: Vec<(String, String)>,
    status: u16,
}

/// The modelled error this service answers a request that exceeds a CloudHSM limit with.
const LIMIT_EXCEEDED: &str = "CloudHsmResourceLimitExceededException";

#[tokio::test]
async fn tag_resource_keeps_a_resource_within_the_modelled_tag_maximum() {
    let emulator = Emulator::new();
    let subnets = emulator.subnet_ids_in(REGION).await;

    for row in [
        TagLimitRow {
            name: "two more tags fit exactly",
            held: TAG_LIST_MAX - 2,
            applied: generated_tags("extra", 2),
            status: 200,
        },
        TagLimitRow {
            name: "one tag past the maximum is refused",
            held: TAG_LIST_MAX,
            applied: generated_tags("extra", 1),
            status: 400,
        },
        TagLimitRow {
            name: "a request whose tags only partly fit is refused whole",
            held: TAG_LIST_MAX - 1,
            applied: generated_tags("extra", 3),
            status: 400,
        },
    ] {
        let case = row.name;
        let held = generated_tags("held", row.held);
        let cluster_id = cluster_with_tags(&emulator, case, &subnets[0], &held).await;

        let (status, response) = emulator
            .call(
                "TagResource",
                &json!({
                    "ResourceId": cluster_id,
                    "TagList": Value::Array(tag_list(&row.applied)),
                }),
            )
            .await;
        assert_eq!(
            status, row.status,
            "case {case:?}: expected HTTP {}, got {status} {response}",
            row.status
        );

        let (listed, _) = list_every_tag(&emulator, case, &cluster_id, None).await;
        if row.status == 200 {
            let mut both = held.clone();
            both.extend(row.applied.clone());
            assert_eq!(
                listed,
                tags_by_key(&both),
                "case {case:?}: expected the cluster to carry both sets, got {:?}",
                tag_keys(&listed)
            );
        } else {
            let code = error_code(&response);
            assert!(
                code.contains(LIMIT_EXCEEDED),
                "case {case:?}: expected 400 {LIMIT_EXCEEDED}, got {code} with {response}"
            );
            assert_eq!(
                listed,
                tags_by_key(&held),
                "case {case:?}: a refused request must write nothing, got {:?}",
                tag_keys(&listed)
            );
        }
    }
}

#[tokio::test]
async fn tag_resource_refuses_what_it_cannot_tag() {
    let emulator = Emulator::new();
    let subnets = emulator.subnet_ids_in(REGION).await;
    let one_tag = vec![("Team".to_string(), "crypto".to_string())];
    let tags = Value::Array(tag_list(&one_tag));

    // A cluster of the account taken into deletion: no longer a resource a tag can be
    // attached to, whether the store still holds its terminal record or has reclaimed it.
    let deleting = cluster_with_tags(&emulator, "a deleted cluster", &subnets[0], &one_tag).await;
    emulator
        .ok(
            "a deleted cluster",
            "DeleteCluster",
            &json!({ "ClusterId": deleting }),
        )
        .await;

    // Each row: the rule, the request that breaks it, the modelled error it must answer
    // with, and the sentence that error carries when the rule fixes one. Every row is a
    // 400.
    let cases: Vec<(&str, Value, &str, Option<String>)> = vec![
        (
            "a cluster this emulator does not hold",
            json!({ "ResourceId": UNHELD_CLUSTER, "TagList": tags }),
            NOT_FOUND,
            Some(format!("The resource '{UNHELD_CLUSTER}' was not found.")),
        ),
        (
            "a backup, of which this emulator holds none",
            json!({ "ResourceId": UNHELD_BACKUP, "TagList": tags }),
            NOT_FOUND,
            Some(format!("The resource '{UNHELD_BACKUP}' was not found.")),
        ),
        (
            "a cluster whose deletion has been accepted",
            json!({ "ResourceId": deleting, "TagList": tags }),
            NOT_FOUND,
            Some(format!("The resource '{deleting}' was not found.")),
        ),
        (
            "an identifier outside the modelled ResourceId pattern",
            json!({ "ResourceId": "cluster-not+an+id", "TagList": tags }),
            INVALID_REQUEST,
            None,
        ),
        (
            "no ResourceId at all",
            json!({ "TagList": tags }),
            INVALID_REQUEST,
            None,
        ),
        (
            "no TagList at all, which the input requires",
            json!({ "ResourceId": UNHELD_CLUSTER }),
            INVALID_REQUEST,
            None,
        ),
        (
            "an empty TagList, one below the modelled minimum",
            json!({ "ResourceId": UNHELD_CLUSTER, "TagList": [] }),
            INVALID_REQUEST,
            None,
        ),
        (
            "one tag above the modelled TagList maximum",
            json!({
                "ResourceId": UNHELD_CLUSTER,
                "TagList": Value::Array(tag_list(&generated_tags("over", TAG_LIST_MAX + 1))),
            }),
            INVALID_REQUEST,
            None,
        ),
        (
            "a tag key outside the modelled Tag pattern",
            json!({
                "ResourceId": UNHELD_CLUSTER,
                "TagList": [{ "Key": "bad*key", "Value": "x" }],
            }),
            INVALID_REQUEST,
            None,
        ),
        (
            "a tag key one character above its modelled length maximum",
            json!({
                "ResourceId": UNHELD_CLUSTER,
                "TagList": [{ "Key": "k".repeat(TAG_KEY_MAX + 1), "Value": "x" }],
            }),
            INVALID_REQUEST,
            None,
        ),
        (
            "a tag value one character above its modelled length maximum",
            json!({
                "ResourceId": UNHELD_CLUSTER,
                "TagList": [{ "Key": "Team", "Value": "v".repeat(TAG_VALUE_MAX + 1) }],
            }),
            INVALID_REQUEST,
            None,
        ),
    ];

    for (name, body, expected, expected_message) in cases {
        let (status, response) = emulator.call("TagResource", &body).await;
        let code = error_code(&response);
        assert_eq!(
            (status, code.contains(expected)),
            (400, true),
            "case {name:?}: expected TagResource to answer 400 {expected}, got {status} \
             {response}"
        );
        if let Some(sentence) = expected_message {
            let message = response["Message"].as_str().unwrap_or_default();
            assert_eq!(
                message, sentence,
                "case {name:?}: expected the refusal to say {sentence:?}, got {message:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The same endpoint over the OTHER protocol this model declares.
//
// RULE: a request is read, dispatched and answered in the protocol THE REQUEST
// names — the `awsJson1_1` one above, which posts to `/` and names its operation
// in `X-Amz-Target`, or Smithy RPC v2 CBOR, which names the service and the
// operation in the path `/service/{Service}/operation/{Operation}`, declares
// itself with `smithy-protocol: rpc-v2-cbor`, carries its body as CBOR and sends
// no `X-Amz-Target` at all (`smithy_query(query="service_info")` lists both).
// Both decode to the same modelled input, are served by the same operation over
// the same store, and answer the same payload and the same refusal wording, each
// in its own envelope.
// ---------------------------------------------------------------------------

/// The `{Service}` label of this service's RPC v2 CBOR paths: the local name of the
/// model's service shape, which is also the `X-Amz-Target` prefix of its awsJson1_1
/// wire (`smithy_query(query="service_info")` -> service `BaldrApiService`).
pub(crate) const SERVICE_LABEL: &str = "BaldrApiService";

/// The header that protocol's specification requires on every request and response of
/// it, and the value it carries.
pub(crate) const SMITHY_PROTOCOL: (&str, &str) = ("smithy-protocol", "rpc-v2-cbor");

/// The media type it carries its bodies under.
pub(crate) const CBOR_MEDIA_TYPE: &str = "application/cbor";

impl Emulator {
    /// Call `operation` over the RPC v2 CBOR wire with the input `body` names, signed for
    /// `region` exactly as [`Emulator::call_in`] signs its awsJson request — answering the
    /// status, the `smithy-protocol` header the response carries, and its decoded body.
    pub(crate) async fn call_cbor_in(
        &self,
        region: &str,
        operation: &str,
        body: &Value,
    ) -> (u16, String, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("/service/{SERVICE_LABEL}/operation/{operation}"))
            .header("content-type", CBOR_MEDIA_TYPE)
            .header("accept", CBOR_MEDIA_TYPE)
            .header(SMITHY_PROTOCOL.0, SMITHY_PROTOCOL.1)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{region}/cloudhsm/\
                     aws4_request, SignedHeaders=host;x-amz-date, Signature=deadbeef"
                ),
            )
            .body(Bytes::from(cbor_bytes(body)))
            .expect("build the request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let protocol = response
            .headers()
            .get(SMITHY_PROTOCOL.0)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let decoded = if response.body().is_empty() {
            Value::Null
        } else {
            cbor_value(response.body())
        };
        (status, protocol, decoded)
    }

    /// [`Emulator::call_cbor_in`] in the default test region.
    pub(crate) async fn call_cbor(&self, operation: &str, body: &Value) -> (u16, String, Value) {
        self.call_cbor_in(REGION, operation, body).await
    }
}

/// `value` as the CBOR item carrying the same members, every container declaring its
/// length up front — one of the two forms a client of this protocol writes.
pub(crate) fn cbor_bytes(value: &Value) -> Vec<u8> {
    fn write(encoder: &mut Encoder, value: &Value) {
        match value {
            Value::Null => {
                encoder.null();
            }
            Value::Bool(flag) => {
                encoder.boolean(*flag);
            }
            Value::Number(number) => match number.as_i64() {
                Some(whole) => {
                    encoder.long(whole);
                }
                None => {
                    encoder.double(number.as_f64().unwrap_or_default());
                }
            },
            Value::String(text) => {
                encoder.str(text);
            }
            Value::Array(elements) => {
                encoder.array(elements.len());
                for element in elements {
                    write(encoder, element);
                }
            }
            Value::Object(members) => {
                encoder.map(members.len());
                for (name, held) in members {
                    encoder.str(name);
                    write(encoder, held);
                }
            }
        }
    }
    let mut encoder = Encoder::new(Vec::new());
    write(&mut encoder, value);
    encoder.into_writer()
}

/// A CBOR body as the same shape the awsJson bodies above are asserted on, so one
/// assertion reads either envelope. Decoded with the CBOR implementation the framework's
/// own codec is built on rather than scanned as text, so what is asserted is the whole
/// decoded value a client of this protocol reads.
///
/// A timestamp arrives as the tagged epoch item that protocol writes one as and is read
/// back as the same number of seconds the JSON wire reports.
pub(crate) fn cbor_value(body: &[u8]) -> Value {
    fn number(value: f64) -> Value {
        serde_json::Number::from_f64(value).map_or(Value::Null, Value::Number)
    }

    fn read(decoder: &mut Decoder<'_>) -> Value {
        let datatype = decoder
            .datatype()
            .unwrap_or_else(|error| panic!("the body ends where an item was expected: {error}"));
        match datatype {
            Type::String | Type::StringIndef => Value::String(
                decoder
                    .string()
                    .unwrap_or_else(|error| panic!("a text item does not read: {error}")),
            ),
            Type::Bool => Value::Bool(
                decoder
                    .boolean()
                    .unwrap_or_else(|error| panic!("a boolean does not read: {error}")),
            ),
            Type::U8 | Type::U16 | Type::U32 | Type::U64 | Type::I8 | Type::I16 | Type::I32
            | Type::I64 | Type::Int => number(
                decoder
                    .long()
                    .unwrap_or_else(|error| panic!("a whole number does not read: {error}"))
                    as f64,
            ),
            Type::F16 | Type::F32 | Type::F64 => number(
                decoder
                    .double()
                    .unwrap_or_else(|error| panic!("a number does not read: {error}")),
            ),
            Type::Tag => number(
                decoder
                    .timestamp()
                    .unwrap_or_else(|error| panic!("a timestamp does not read: {error}"))
                    .as_secs_f64(),
            ),
            Type::Null => {
                decoder.null().expect("a null reads");
                Value::Null
            }
            Type::Array | Type::ArrayIndef => {
                let declared = decoder
                    .list()
                    .unwrap_or_else(|error| panic!("an array header does not read: {error}"));
                let mut elements = Vec::new();
                while !at_end(decoder, declared, elements.len()) {
                    elements.push(read(decoder));
                }
                end_container(decoder, declared);
                Value::Array(elements)
            }
            Type::Map | Type::MapIndef => {
                let declared = decoder
                    .map()
                    .unwrap_or_else(|error| panic!("a map header does not read: {error}"));
                let mut entries = serde_json::Map::new();
                while !at_end(decoder, declared, entries.len()) {
                    let key = decoder
                        .string()
                        .unwrap_or_else(|error| panic!("a map key is not text: {error}"));
                    entries.insert(key, read(decoder));
                }
                end_container(decoder, declared);
                Value::Object(entries)
            }
            other => panic!("a response body carries no item of type {other:?}"),
        }
    }

    /// Whether a container that declared `declared` entries (or none, for an
    /// indefinite one) ends here, `read` entries in.
    fn at_end(decoder: &mut Decoder<'_>, declared: Option<u64>, read: usize) -> bool {
        match declared {
            Some(entries) => read as u64 == entries,
            None => matches!(
                decoder
                    .datatype()
                    .unwrap_or_else(|error| panic!("a container ends mid-entry: {error}")),
                Type::Break
            ),
        }
    }

    /// Consume the break that terminates an indefinite-length container.
    fn end_container(decoder: &mut Decoder<'_>, declared: Option<u64>) {
        if declared.is_none() {
            decoder
                .skip()
                .unwrap_or_else(|error| panic!("the break of a container does not read: {error}"));
        }
    }

    read(&mut Decoder::new(body))
}

/// `value` with every number it carries rendered as a whole number of seconds, so two
/// answers can be compared across the two protocols.
///
/// Every number in a `Cluster` is an instant (`CreateTimestamp`), and each protocol writes
/// an instant in its own representation: the JSON wire writes epoch seconds with the
/// fraction the clock read, the CBOR wire the tagged epoch item that codec writes, whose
/// fraction is its own. The INSTANT is the payload and is the same; its rendering is the
/// codec's, so the comparison is to the second.
fn alike(value: &Value) -> Value {
    match value {
        Value::Number(number) => {
            serde_json::Number::from_f64(number.as_f64().unwrap_or_default().trunc())
                .map_or(Value::Null, Value::Number)
        }
        Value::Array(elements) => Value::Array(elements.iter().map(alike).collect()),
        Value::Object(members) => Value::Object(
            members
                .iter()
                .map(|(name, held)| (name.clone(), alike(held)))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// The cluster `DescribeClusters` reports for `cluster_id`, read over the CBOR wire when
/// `cbor`, over the awsJson one otherwise.
async fn described_over(emulator: &Emulator, cbor: bool, cluster_id: &str) -> Value {
    let body = json!({ "Filters": { "clusterIds": [cluster_id] } });
    let (status, response) = if cbor {
        let (status, protocol, response) = emulator.call_cbor("DescribeClusters", &body).await;
        assert_eq!(
            protocol, SMITHY_PROTOCOL.1,
            "expected the CBOR read to answer in its own protocol, got {protocol:?}"
        );
        (status, response)
    } else {
        emulator.call("DescribeClusters", &body).await
    };
    assert_eq!(
        status, 200,
        "expected DescribeClusters to answer 200, got {status} {response}"
    );
    response["Clusters"]
        .as_array()
        .and_then(|clusters| clusters.first())
        .cloned()
        .unwrap_or_else(|| panic!("expected the cluster {cluster_id} to be reported: {response}"))
}

/// RULE, over a table of inputs: a `CreateCluster` sent over the RPC v2 CBOR wire is the
/// same call as over the awsJson one — one store, one computed answer — and the cluster it
/// mints is reported by a read in either protocol.
///
/// The rows differ along what the rule generalises over: how many subnets the input names,
/// which optional members it carries (a nested structure, a list of structures, an enum,
/// none at all), and which protocol the read-back arrives in.
#[tokio::test]
async fn a_create_over_the_rpcv2_cbor_wire_is_the_same_call_as_over_the_json_wire() {
    let emulator = Emulator::new();
    let subnets = emulator.subnets_in(REGION).await;

    // (case, how many subnets, the optional members the input adds)
    let rows: Vec<(&str, usize, Value)> = vec![
        ("the required members alone", 1, json!({})),
        (
            "two subnets and the tags a cluster carries",
            2,
            json!({ "TagList": [{ "Key": "Team", "Value": "crypto" }] }),
        ),
        (
            "an enum member and a nested structure",
            1,
            json!({
                "Mode": "NON_FIPS",
                "NetworkType": "DUALSTACK",
                "BackupRetentionPolicy": { "Type": "DAYS", "Value": "7" },
            }),
        ),
    ];

    let mut minted: Vec<String> = Vec::new();
    for (case, count, extra) in rows {
        let placed: Vec<(String, String)> = subnets.iter().take(count).cloned().collect();
        let mut body = json!({
            "HsmType": "hsm2m.medium",
            "SubnetIds": placed.iter().map(|(_, id)| id.clone()).collect::<Vec<_>>(),
        });
        for (name, value) in extra.as_object().expect("the row's members are an object") {
            body[name] = value.clone();
        }

        let (status, protocol, response) = emulator.call_cbor("CreateCluster", &body).await;
        assert_eq!(
            (status, protocol.as_str()),
            (200, SMITHY_PROTOCOL.1),
            "case {case:?}: expected CreateCluster to answer 200 in its own protocol, got \
             {status} {protocol:?} {response}"
        );
        let cluster = response["Cluster"].clone();
        let cluster_id = cluster["ClusterId"].as_str().unwrap_or_default().to_string();
        assert!(
            is_issued_id(&cluster_id, "cluster-"),
            "case {case:?}: expected an id of the form CloudHSM issues, \
             ^cluster-[a-z2-7]{{11}}$, got {cluster_id:?}"
        );
        assert!(
            is_modelled_id(&cluster_id, "cluster-"),
            "case {case:?}: expected an id matching ^cluster-[2-7a-zA-Z]{{11,16}}$, got \
             {cluster_id:?}"
        );
        assert!(
            !minted.contains(&cluster_id),
            "case {case:?}: expected a fresh cluster id, got the already-minted {cluster_id:?}"
        );
        minted.push(cluster_id.clone());
        assert_eq!(
            subnet_mapping(&cluster),
            placed.iter().cloned().collect::<BTreeMap<String, String>>(),
            "case {case:?}: expected each requested subnet mapped under the Availability Zone \
             EC2 reports for it, got {cluster}"
        );
        assert!(
            cluster["CreateTimestamp"].is_number(),
            "case {case:?}: expected a CreateTimestamp, got {:?}",
            cluster["CreateTimestamp"]
        );
        for member in ["HsmType", "State", "Mode", "NetworkType", "BackupPolicy", "VpcId"] {
            assert!(
                cluster[member].is_string(),
                "case {case:?}: expected {member} on the created cluster, got {cluster}"
            );
        }

        // ONE STORE: the cluster the CBOR call created is the cluster the awsJson read
        // reports, member for member with the CBOR read of the same resource.
        let over_json = described_over(&emulator, false, &cluster_id).await;
        let mut over_cbor = described_over(&emulator, true, &cluster_id).await;
        // The only member that may legitimately differ between two answers is the state,
        // which the clock moves on its own between the two reads.
        over_cbor["State"] = over_json["State"].clone();
        assert_eq!(
            alike(&over_json),
            alike(&over_cbor),
            "case {case:?}: expected one cluster read alike in either protocol"
        );
        let mut stored = over_json;
        stored["State"] = cluster["State"].clone();
        assert_eq!(
            alike(&stored),
            alike(&cluster),
            "case {case:?}: expected the describe to report the created cluster unchanged"
        );
    }
}

// --- `UntagResource`, and the tag keys a caller cannot write -----------------------
//
// The rule: a tag a caller applies to a resource of this service belongs to that
// resource's tag set until an `UntagResource` naming its key removes it, and both readers
// of that set — `ListTags` and the `Cluster` projection — report exactly the keys that are
// in it, with each tag's `Key` and `Value` as the caller supplied them. A key in the
// namespace AWS keeps for the tags it sets itself is one a caller can neither apply nor
// remove, so a tag write naming one is refused as a malformed request and writes nothing.

/// The sentence this service refuses a tag write naming a key or value it does not accept
/// with. One sentence for the class, carrying no part of the request.
const MALFORMED_TAG: &str =
    "The request is malformed because of invalid patterns in tag keys or values.";

/// `pairs` as owned tag pairs, for a row written inline.
fn pairs(tags: &[(&str, &str)]) -> Vec<(String, String)> {
    tags.iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

/// `keys` as the owned `TagKeyList` a request carries.
fn key_list(keys: &[&str]) -> Vec<String> {
    keys.iter().map(|key| (*key).to_string()).collect()
}

/// One row of the removal table: the tags the cluster is created with, the keys one
/// `UntagResource` call then names, and what the resource must carry afterwards.
struct RemovalRow {
    name: &'static str,
    initial: Vec<(String, String)>,
    removed: Vec<String>,
    expected: Vec<(String, String)>,
}

/// The rows differ along what the rule generalises over: how many keys are named, whether
/// each one is a key the resource carries, the FORM of those keys (the character classes
/// the modelled `Tag` pattern allows, a key at its modelled length maximum), the order
/// they arrive in, repetition inside one request, and how many tags the resource holds.
fn tag_removal_rows() -> Vec<RemovalRow> {
    vec![
        RemovalRow {
            name: "the only key the resource carries",
            initial: pairs(&[("Team", "crypto")]),
            removed: key_list(&["Team"]),
            expected: Vec::new(),
        },
        RemovalRow {
            name: "one key of several, leaving the rest untouched",
            initial: pairs(&[("Team", "crypto"), ("environment", "probe"), ("owner", "sre")]),
            removed: key_list(&["environment"]),
            expected: pairs(&[("Team", "crypto"), ("owner", "sre")]),
        },
        RemovalRow {
            name: "several keys at once, named out of the order they were applied in",
            initial: pairs(&[("a", "1"), ("b", "2"), ("c", "3"), ("d", "4")]),
            removed: key_list(&["c", "a"]),
            expected: pairs(&[("b", "2"), ("d", "4")]),
        },
        RemovalRow {
            name: "a key the resource does not carry removes nothing",
            initial: pairs(&[("Team", "crypto")]),
            removed: key_list(&["environment"]),
            expected: pairs(&[("Team", "crypto")]),
        },
        RemovalRow {
            name: "the same key twice in one request is the one removal",
            initial: pairs(&[("Team", "crypto"), ("owner", "sre")]),
            removed: key_list(&["Team", "Team"]),
            expected: pairs(&[("owner", "sre")]),
        },
        RemovalRow {
            name: "a key differing only in case is a different key",
            initial: pairs(&[("Team", "crypto"), ("team", "platform")]),
            removed: key_list(&["team"]),
            expected: pairs(&[("Team", "crypto")]),
        },
        RemovalRow {
            name: "keys spanning the character classes the modelled tag pattern allows",
            initial: pairs(&[
                ("cost.center:ops/unit=1+2-3@aws", "a value with spaces"),
                ("Ünicode Λetters", "wert"),
                ("1_2", "3"),
            ]),
            removed: key_list(&["cost.center:ops/unit=1+2-3@aws", "Ünicode Λetters"]),
            expected: pairs(&[("1_2", "3")]),
        },
        RemovalRow {
            name: "a key at the modelled length maximum",
            initial: vec![
                ("k".repeat(TAG_KEY_MAX), "v".repeat(TAG_VALUE_MAX)),
                ("Team".to_string(), "crypto".to_string()),
            ],
            removed: vec!["k".repeat(TAG_KEY_MAX)],
            expected: pairs(&[("Team", "crypto")]),
        },
        RemovalRow {
            name: "every key of a resource carrying the modelled maximum of them",
            initial: generated_tags("held", TAG_LIST_MAX),
            removed: generated_tags("held", TAG_LIST_MAX)
                .into_iter()
                .map(|(key, _)| key)
                .collect(),
            expected: Vec::new(),
        },
    ]
}

#[tokio::test]
async fn untag_resource_removes_exactly_the_keys_the_request_names() {
    let emulator = Emulator::new();
    let subnets = emulator.subnet_ids_in(REGION).await;

    for row in tag_removal_rows() {
        let case = row.name;
        let cluster_id = cluster_with_tags(&emulator, case, &subnets[0], &row.initial).await;

        let untagged = emulator
            .ok(
                case,
                "UntagResource",
                &json!({ "ResourceId": cluster_id, "TagKeyList": row.removed }),
            )
            .await;
        assert!(
            untagged.as_object().is_some_and(serde_json::Map::is_empty) || untagged.is_null(),
            "case {case:?}: UntagResource models an empty output, got {untagged}"
        );

        // Both readers of the one tag set report what is left of it.
        let expected = tags_by_key(&row.expected);
        let (listed, _) = list_every_tag(&emulator, case, &cluster_id, None).await;
        assert_eq!(
            listed,
            expected,
            "case {case:?}: expected ListTags to report the tags the cluster still carries, \
             got {:?}",
            tag_keys(&listed)
        );
        let projected = projected_tags(&emulator, case, &cluster_id).await;
        assert_eq!(
            projected,
            expected,
            "case {case:?}: expected DescribeClusters to project the same tag set, got {:?}",
            tag_keys(&projected)
        );

        // A removal is not a ban: the key can be applied again, and the tag comes back
        // with the Key and Value the request supplies.
        let Some((key, value)) = row
            .initial
            .iter()
            .find(|(key, _)| row.removed.contains(key))
            .cloned()
        else {
            continue;
        };
        emulator
            .ok(
                case,
                "TagResource",
                &json!({
                    "ResourceId": cluster_id,
                    "TagList": Value::Array(tag_list(&[(key.clone(), value.clone())])),
                }),
            )
            .await;
        let (relisted, _) = list_every_tag(&emulator, case, &cluster_id, None).await;
        assert!(
            relisted.contains(&json!({ "Key": key, "Value": value })),
            "case {case:?}: expected a removed tag to be applicable again, got {:?}",
            tag_keys(&relisted)
        );
    }
}

#[tokio::test]
async fn untag_resource_refuses_what_it_cannot_untag() {
    let emulator = Emulator::new();
    let subnets = emulator.subnet_ids_in(REGION).await;
    let one_tag = pairs(&[("Team", "crypto")]);

    // A cluster of the account taken into deletion: no longer a resource whose tags can
    // be written, the way every other mutation of this service resolves one.
    let deleting = cluster_with_tags(&emulator, "a deleted cluster", &subnets[0], &one_tag).await;
    emulator
        .ok(
            "a deleted cluster",
            "DeleteCluster",
            &json!({ "ClusterId": deleting }),
        )
        .await;
    // A cluster that is still held, so a refusal can be shown to have removed nothing.
    let held = cluster_with_tags(&emulator, "a held cluster", &subnets[1], &one_tag).await;

    // Each row: the rule, the request that breaks it, the modelled error it must answer
    // with, and the sentence that error carries when the rule fixes one. Every row is a
    // 400.
    let cases: Vec<(&str, Value, &str, Option<String>)> = vec![
        (
            "a cluster this emulator does not hold",
            json!({ "ResourceId": UNHELD_CLUSTER, "TagKeyList": ["Team"] }),
            NOT_FOUND,
            Some(format!("The resource '{UNHELD_CLUSTER}' was not found.")),
        ),
        (
            "a backup, of which this emulator holds none",
            json!({ "ResourceId": UNHELD_BACKUP, "TagKeyList": ["Team"] }),
            NOT_FOUND,
            Some(format!("The resource '{UNHELD_BACKUP}' was not found.")),
        ),
        (
            "a cluster whose deletion has been accepted",
            json!({ "ResourceId": deleting, "TagKeyList": ["Team"] }),
            NOT_FOUND,
            Some(format!("The resource '{deleting}' was not found.")),
        ),
        (
            "an identifier outside the modelled ResourceId pattern",
            json!({ "ResourceId": "cluster-not+an+id", "TagKeyList": ["Team"] }),
            INVALID_REQUEST,
            None,
        ),
        (
            "no TagKeyList at all, which the input requires",
            json!({ "ResourceId": held }),
            INVALID_REQUEST,
            None,
        ),
        (
            "an empty TagKeyList, one below the modelled minimum",
            json!({ "ResourceId": held, "TagKeyList": [] }),
            INVALID_REQUEST,
            None,
        ),
        (
            "one key above the modelled TagKeyList maximum",
            json!({
                "ResourceId": held,
                "TagKeyList": (0..=TAG_LIST_MAX).map(|index| format!("key-{index:02}"))
                    .collect::<Vec<String>>(),
            }),
            INVALID_REQUEST,
            None,
        ),
        (
            "a key outside the modelled TagKey pattern",
            json!({ "ResourceId": held, "TagKeyList": ["bad*key"] }),
            INVALID_REQUEST,
            None,
        ),
        (
            "a key one character above its modelled length maximum",
            json!({ "ResourceId": held, "TagKeyList": ["k".repeat(TAG_KEY_MAX + 1)] }),
            INVALID_REQUEST,
            None,
        ),
    ];

    for (name, body, expected, expected_message) in cases {
        let (status, response) = emulator.call("UntagResource", &body).await;
        let code = error_code(&response);
        assert_eq!(
            (status, code.contains(expected)),
            (400, true),
            "case {name:?}: expected UntagResource to answer 400 {expected}, got {status} \
             {response}"
        );
        if let Some(sentence) = expected_message {
            let message = response["Message"].as_str().unwrap_or_default();
            assert_eq!(
                message, sentence,
                "case {name:?}: expected the refusal to say {sentence:?}, got {message:?}"
            );
        }
    }

    let (listed, _) = list_every_tag(&emulator, "a held cluster", &held, None).await;
    assert_eq!(
        listed,
        tags_by_key(&one_tag),
        "case \"a held cluster\": a refused request must remove nothing, got {:?}",
        tag_keys(&listed)
    );
}

/// Key spellings in the namespace AWS keeps for its own tags, and keys that only look
/// like one: the reservation is about the HEAD of the key, so a key carrying those
/// letters anywhere else is a caller's own and is written like any other.
fn reserved_key_rows() -> Vec<(&'static str, &'static str, bool)> {
    vec![
        ("the reserved prefix alone", "aws:", true),
        ("a key AWS itself sets", "aws:cloudformation:stack-name", true),
        ("the prefix in upper case", "AWS:Reserved", true),
        ("the prefix in mixed case", "aWs:managed", true),
        ("a key that only begins with those letters", "awsome", false),
        ("the prefix inside the key rather than at its head", "cost:aws:center", false),
        ("a key ending in those letters", "team-aws", false),
    ]
}

#[tokio::test]
async fn tag_writes_refuse_a_key_in_the_namespace_aws_keeps_for_itself() {
    let emulator = Emulator::new();
    let subnets = emulator.subnet_ids_in(REGION).await;
    let one_tag = pairs(&[("Team", "crypto")]);
    let cluster_id = cluster_with_tags(&emulator, "fixture", &subnets[0], &one_tag).await;

    for (name, key, reserved) in reserved_key_rows() {
        // The tag write a creation carries.
        let (status, response) = emulator
            .call(
                "CreateCluster",
                &json!({
                    "HsmType": "hsm2m.medium",
                    "SubnetIds": [subnets[0]],
                    "TagList": [{ "Key": key, "Value": "x" }],
                }),
            )
            .await;
        if reserved {
            assert_eq!(
                (status, error_code(&response).contains(INVALID_REQUEST)),
                (400, true),
                "case {name:?}: expected CreateCluster to answer 400 {INVALID_REQUEST} for \
                 {key:?}, got {status} {response}"
            );
            assert_eq!(
                response["Message"].as_str().unwrap_or_default(),
                MALFORMED_TAG,
                "case {name:?}: expected CreateCluster to say {MALFORMED_TAG:?}, got {response}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {name:?}: expected CreateCluster to serve {key:?}, got {status} {response}"
            );
            let created = response["Cluster"]["ClusterId"]
                .as_str()
                .unwrap_or_default()
                .to_string();
            let (listed, _) = list_every_tag(&emulator, name, &created, None).await;
            assert_eq!(
                listed,
                tags_by_key(&pairs(&[(key, "x")])),
                "case {name:?}: expected the created cluster to carry {key:?}, got {:?}",
                tag_keys(&listed)
            );
        }

        // The tag write of a later `TagResource`, and the removal `UntagResource` is.
        for (operation, body) in [
            (
                "TagResource",
                json!({
                    "ResourceId": cluster_id,
                    "TagList": [{ "Key": key, "Value": "x" }],
                }),
            ),
            (
                "UntagResource",
                json!({ "ResourceId": cluster_id, "TagKeyList": [key] }),
            ),
        ] {
            let (status, response) = emulator.call(operation, &body).await;
            if reserved {
                assert_eq!(
                    (status, error_code(&response).contains(INVALID_REQUEST)),
                    (400, true),
                    "case {name:?}: expected {operation} to answer 400 {INVALID_REQUEST} for \
                     {key:?}, got {status} {response}"
                );
                assert_eq!(
                    response["Message"].as_str().unwrap_or_default(),
                    MALFORMED_TAG,
                    "case {name:?}: expected {operation} to say {MALFORMED_TAG:?}, got \
                     {response}"
                );
            } else {
                assert_eq!(
                    status, 200,
                    "case {name:?}: expected {operation} to serve {key:?}, got {status} \
                     {response}"
                );
            }
        }

        // The fixture cluster is left carrying exactly the tag it was created with: a
        // refused write stores nothing, and the admitted key the rows above apply is
        // removed again by the `UntagResource` of the same row.
        let (listed, _) = list_every_tag(&emulator, name, &cluster_id, None).await;
        assert_eq!(
            listed,
            tags_by_key(&one_tag),
            "case {name:?}: expected the cluster's tag set unchanged by {key:?}, got {:?}",
            tag_keys(&listed)
        );
    }
}

// --- The invariant a removal keeps, over drawn tag sets ----------------------------
//
// The same rule as the table above, stated as an INVARIANT instead of a list of rows:
// whatever tags a resource carries and whatever keys one request names, the tag set
// afterwards is exactly the carried set MINUS the named keys. So the order the keys
// arrive in, a key repeated inside one request and a key the resource never carried
// change nothing about the answer, the same removal applied twice removes nothing more,
// and no OTHER resource's tag set moves. The cases are drawn rather than written out, so
// the invariant is asserted over combinations no row names.

/// How many removals the property case below draws. Bounded: every case drives the
/// operation over the wire, and each one mints a cluster, so the count stays well inside
/// the store's own cluster ceiling.
const DRAWN_REMOVALS: usize = 24;

/// The generator's seed, fixed and stated here so a failing case is reproducible; it is
/// printed by every assertion message below.
const REMOVAL_SEED: &str = "cloudhsmv2-untag-resource-draw-0";

/// The distinct keys a drawn case tags its cluster with and names for removal.
///
/// Spanning the character classes the modelled `Tag$Key` pattern admits
/// (`smithy_query(query="shape",shape="Tag")` gives
/// `^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$`): letters in either case, a separator the pattern
/// lists, a space, a digit, a non-ASCII letter, and a key at the modelled length maximum.
fn drawn_key_pool() -> Vec<String> {
    vec![
        "Team".to_string(),
        // Only the case differs from the key above: a different key.
        "team".to_string(),
        "cost.center".to_string(),
        "unit=1+2-3".to_string(),
        "ns:sub".to_string(),
        "path/seg".to_string(),
        "a key with spaces".to_string(),
        "Ünicode Λetters".to_string(),
        "1_2".to_string(),
        "owner@aws".to_string(),
        "k".repeat(TAG_KEY_MAX),
    ]
}

/// The value the tag of the pool key at `index` carries, so a drawn case asserts the
/// VALUE of every tag that survives, not only its key.
fn drawn_value(index: usize) -> String {
    format!("value-{index}")
}

/// The drawn cases: for each one, which pool keys the cluster carries and which pool keys
/// the `UntagResource` request names. Nothing is written to disk — failure persistence is
/// off and a drawn case is a pair of plain index vectors.
///
/// The carried set spans the empty tag set through every key in the pool; the named list
/// is drawn independently and with repetition, so it covers keys the resource carries,
/// keys it does not, the same key more than once, and any order of them.
fn drawn_removals() -> Vec<(Vec<usize>, Vec<usize>)> {
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};

    assert_eq!(
        REMOVAL_SEED.len(),
        32,
        "seed {REMOVAL_SEED:?}: the generator's seed is 32 bytes, got {}",
        REMOVAL_SEED.len()
    );
    let mut runner = TestRunner::new_with_rng(
        Config {
            // The count is the caller's below, which draws one value tree per case; what
            // this configuration contributes is that no failure is persisted to disk.
            failure_persistence: None,
            ..Config::default()
        },
        TestRng::from_seed(RngAlgorithm::ChaCha, REMOVAL_SEED.as_bytes()),
    );

    let indices: Vec<usize> = (0..drawn_key_pool().len()).collect();
    // `TagKeyList` is modelled `len 1..50`, so a drawn list names at least one key; the
    // empty list is a refusal, which the table above asserts.
    let strategy = (
        proptest::sample::subsequence(indices.clone(), 0..=indices.len()),
        proptest::collection::vec(proptest::sample::select(indices), 1..=5),
    );
    (0..DRAWN_REMOVALS)
        .map(|case| {
            strategy
                .new_tree(&mut runner)
                .unwrap_or_else(|error| {
                    panic!("seed {REMOVAL_SEED:?}: case {case} could not be generated: {error}")
                })
                .current()
        })
        .collect()
}

#[tokio::test]
async fn a_drawn_removal_leaves_exactly_the_tags_it_does_not_name() {
    let emulator = Emulator::new();
    let subnets = emulator.subnet_ids_in(REGION).await;
    let pool = drawn_key_pool();

    // A second cluster of the account, carrying every pool key: a removal names keys of
    // THIS cluster too, and must leave its tag set alone.
    let bystander_tags: Vec<(String, String)> = pool
        .iter()
        .enumerate()
        .map(|(index, key)| (key.clone(), drawn_value(index)))
        .collect();
    let bystander = cluster_with_tags(
        &emulator,
        "the bystander cluster",
        &subnets[0],
        &bystander_tags,
    )
    .await;

    for (case_index, (carried_indices, named_indices)) in drawn_removals().into_iter().enumerate() {
        let case = format!(
            "seed {REMOVAL_SEED:?} case {case_index} (carried {carried_indices:?}, named \
             {named_indices:?})"
        );
        let carried: Vec<(String, String)> = carried_indices
            .iter()
            .map(|index| (pool[*index].clone(), drawn_value(*index)))
            .collect();
        let named: Vec<String> = named_indices
            .iter()
            .map(|index| pool[*index].clone())
            .collect();
        // The invariant, computed from the drawn case rather than read off the emulator.
        let expected: Vec<(String, String)> = carried
            .iter()
            .filter(|(key, _)| !named.contains(key))
            .cloned()
            .collect();

        let cluster_id = cluster_with_tags(&emulator, &case, &subnets[0], &carried).await;
        let removed = emulator
            .ok(
                &case,
                "UntagResource",
                &json!({ "ResourceId": cluster_id, "TagKeyList": named }),
            )
            .await;
        assert!(
            removed.as_object().is_some_and(serde_json::Map::is_empty) || removed.is_null(),
            "case {case:?}: UntagResource models an empty output, got {removed}"
        );

        // Both readers of the one tag set report the difference, values included.
        let (listed, _) = list_every_tag(&emulator, &case, &cluster_id, None).await;
        assert_eq!(
            listed,
            tags_by_key(&expected),
            "case {case:?}: expected ListTags to report the carried tags minus the named \
             keys, got {:?}",
            tag_keys(&listed)
        );
        let projected = projected_tags(&emulator, &case, &cluster_id).await;
        assert_eq!(
            projected,
            tags_by_key(&expected),
            "case {case:?}: expected DescribeClusters to project the same tag set, got {:?}",
            tag_keys(&projected)
        );

        // Order and repetition are not part of the rule, and a removal already made is
        // not made again: the same keys reversed, each one named twice, answer the same
        // tag set.
        let mut again: Vec<String> = named.iter().rev().cloned().collect();
        again.extend(named.iter().cloned());
        emulator
            .ok(
                &case,
                "UntagResource",
                &json!({ "ResourceId": cluster_id, "TagKeyList": again }),
            )
            .await;
        let (relisted, _) = list_every_tag(&emulator, &case, &cluster_id, None).await;
        assert_eq!(
            relisted,
            tags_by_key(&expected),
            "case {case:?}: expected the same removal, reversed and repeated, to leave the \
             tag set as it was, got {:?}",
            tag_keys(&relisted)
        );

        // A removal names a resource: the cluster that was not named keeps every tag.
        let (bystander_listed, _) = list_every_tag(&emulator, &case, &bystander, None).await;
        assert_eq!(
            bystander_listed,
            tags_by_key(&bystander_tags),
            "case {case:?}: expected the cluster the request did not name to keep its tags, \
             got {:?}",
            tag_keys(&bystander_listed)
        );
    }
}

// --- `ModifyCluster` ----------------------------------------------------------------
//
// The rule: the precondition belongs to the MODIFICATION, not to the operation. A cluster's
// backup retention window is how long the service keeps that cluster's backups, so it is
// written for any cluster the store still holds, in EVERY lifecycle state one can be in —
// still being created, waiting to be claimed, being claimed, claimed. Moving a cluster's
// HSM type migrates the HSMs a claimed cluster holds key material in, so it is refused with
// the state the cluster is in whenever that state holds nothing to migrate, settled before
// the type the request names is judged and writing nothing of the request. A served
// modification writes exactly the members the request names onto the cluster, keeps every
// other member as it stands, and reports that from every later read. A request that names
// no modification, names a value the service does not accept, or names a cluster it cannot
// resolve changes NOTHING.

/// The cluster state a created cluster settles in, where it waits for
/// `InitializeCluster` (`smithy_query(query="shape",shape="ClusterState")`): terminal
/// until a caller claims it, so a modification is the only thing that changes the record.
const SETTLED_STATE: &str = "UNINITIALIZED";

/// The state `InitializeCluster` answers with while it installs the submitted certificate.
const CLAIMING_STATE: &str = "INITIALIZE_IN_PROGRESS";

/// The terminal state a cluster whose deletion has come due reports
/// (`smithy_query(query="shape",shape="ClusterState")`), and one of the values the
/// `states` filter selects on.
const DELETED_STATE: &str = "DELETED";

/// The state a claimed cluster settles in, where it waits for its HSMs to be activated —
/// one of the states in which this service serves a modification.
const CLAIMED_STATE: &str = "INITIALIZED";

/// The `HsmType` this service provisions a cluster with, and so the only one a
/// modification of one can name.
const SERVED_HSM_TYPE: &str = "hsm2m.medium";

/// The retired type the `HsmType` member doc names beside it ("The allowed values are
/// hsm1.medium and hsm2m.medium"), which CloudHSM no longer provisions.
const RETIRED_HSM_TYPE: &str = "hsm1.medium";

/// The retention window a cluster created without a `BackupRetentionPolicy` carries:
/// CloudHSM's default of 90 days.
const DEFAULT_RETENTION: (&str, &str) = ("DAYS", "90");

/// The bounds the `BackupRetentionPolicy$Value` doc publishes for the `DAYS` type ("Use
/// a value between 7 - 379.").
const RETENTION_DAYS_MIN: u32 = 7;
/// See [`RETENTION_DAYS_MIN`].
const RETENTION_DAYS_MAX: u32 = 379;

/// Every member of `Cluster` a modification of the two it CAN write must leave exactly as
/// it stands (`smithy_query(query="shape",shape="Cluster")`), `HsmTypeRollbackExpiration`
/// included: no type this service accepts differs from the one a cluster already has, so
/// no cluster has an original type to roll back to.
const UNTOUCHED_MEMBERS: &[&str] = &[
    "BackupPolicy",
    "Certificates",
    "ClusterId",
    "CreateTimestamp",
    "Hsms",
    "HsmTypeRollbackExpiration",
    "Mode",
    "NetworkType",
    "SecurityGroup",
    "SourceBackupId",
    "State",
    "StateMessage",
    "SubnetMapping",
    "TagList",
    "VpcId",
];

/// One `ModifyCluster` request, and what the cluster it modifies must report afterwards.
struct ModifyRow {
    name: &'static str,
    /// The `BackupRetentionPolicy` the request names, if any.
    retention: Option<(&'static str, &'static str)>,
    /// The `HsmType` the request names, if any.
    hsm_type: Option<&'static str>,
    /// The policy the cluster must carry after the call.
    expected_retention: (&'static str, &'static str),
}

/// The table: rows differ in WHICH of the two modifiable members the request names and in
/// the value it names for the retention policy — each published bound of the `DAYS` range
/// and a value inside it — so what is asserted is the rule rather than one request.
fn modify_rows() -> Vec<ModifyRow> {
    vec![
        ModifyRow {
            name: "the retention policy only, at the published lower bound",
            retention: Some(("DAYS", "7")),
            hsm_type: None,
            expected_retention: ("DAYS", "7"),
        },
        ModifyRow {
            name: "the retention policy only, at the published upper bound",
            retention: Some(("DAYS", "379")),
            hsm_type: None,
            expected_retention: ("DAYS", "379"),
        },
        ModifyRow {
            name: "the retention policy only, inside the published range",
            retention: Some(("DAYS", "180")),
            hsm_type: None,
            expected_retention: ("DAYS", "180"),
        },
        ModifyRow {
            // The one type this service provisions is the type every cluster of it
            // already has, so this row modifies the cluster to the type it carries: the
            // call is served and the record keeps every value it had.
            name: "the HsmType only",
            retention: None,
            hsm_type: Some(SERVED_HSM_TYPE),
            expected_retention: DEFAULT_RETENTION,
        },
        ModifyRow {
            name: "both modifiable members in one request",
            retention: Some(("DAYS", "30")),
            hsm_type: Some(SERVED_HSM_TYPE),
            expected_retention: ("DAYS", "30"),
        },
    ]
}

impl ModifyRow {
    /// This row as a `ModifyCluster` request body against `cluster_id`.
    fn request(&self, cluster_id: &str) -> Value {
        let mut body = json!({ "ClusterId": cluster_id });
        if let Some((retention_type, value)) = self.retention {
            body["BackupRetentionPolicy"] = json!({ "Type": retention_type, "Value": value });
        }
        if let Some(hsm_type) = self.hsm_type {
            body["HsmType"] = json!(hsm_type);
        }
        body
    }
}

/// The `BackupRetentionPolicy` a projected cluster carries, as a (Type, Value) pair.
fn retention_of(cluster: &Value) -> (String, String) {
    let policy = &cluster["BackupRetentionPolicy"];
    (
        policy["Type"].as_str().unwrap_or_default().to_string(),
        policy["Value"].as_str().unwrap_or_default().to_string(),
    )
}

/// The cluster `DescribeClusters` reports for `cluster_id`.
async fn described_cluster(emulator: &Emulator, case: &str, cluster_id: &str) -> Value {
    let described = emulator
        .ok(
            case,
            "DescribeClusters",
            &json!({ "Filters": { "clusterIds": [cluster_id] } }),
        )
        .await;
    described["Clusters"][0].clone()
}

/// Create a cluster of the account in `subnet` and answer its id, WITHOUT waiting for the
/// transition the clock owes it: the store holds it in one of [`UNCLAIMED_STATES`].
async fn created_cluster(emulator: &Emulator, case: &str, subnet: &str) -> String {
    let created = emulator
        .ok(
            case,
            "CreateCluster",
            &json!({ "HsmType": SERVED_HSM_TYPE, "SubnetIds": [subnet] }),
        )
        .await;
    created["Cluster"]["ClusterId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no cluster id in {created}"))
        .to_string()
}

/// A cluster of the account in `subnet`, settled in the state it waits for
/// `InitializeCluster` in, so the record a modification writes onto is not moving under
/// the case. Answers its id and the cluster as it stands before the modification.
async fn settled_cluster(emulator: &Emulator, case: &str, subnet: &str) -> (String, Value) {
    let cluster_id = created_cluster(emulator, case, subnet).await;
    poll_until(case, || async {
        described_cluster(emulator, case, &cluster_id).await["State"].as_str()
            == Some(SETTLED_STATE)
    })
    .await;
    let before = described_cluster(emulator, case, &cluster_id).await;
    (cluster_id, before)
}

/// A PEM-wrapped certificate carrying `body`, inside the alphabet the modelled `Cert`
/// shape declares (`smithy_query(query="shape",shape="Cert")`: `^[a-zA-Z0-9+-/=\s]*$`):
/// what a caller submits once its CA has signed the cluster's certificate.
fn pem_cert(body: &str) -> String {
    format!("-----BEGIN CERTIFICATE-----\n{body}\n-----END CERTIFICATE-----\n")
}

/// The certificate a case that only needs the cluster claimed submits.
fn a_cluster_certificate() -> String {
    pem_cert("Q2xvdWRIU00rY2x1c3RlcitjZXJ0aWZpY2F0ZQ==")
}

/// The CA root a case that only needs the cluster claimed submits beside it.
fn a_trust_anchor() -> String {
    pem_cert("Q2xvdWRIU00rdHJ1c3QrYW5jaG9y")
}

/// Submit the claim for `cluster_id` and answer the state `InitializeCluster` reports,
/// WITHOUT waiting for the installation the clock owes it.
async fn submit_claim(emulator: &Emulator, case: &str, cluster_id: &str) -> String {
    let answered = emulator
        .ok(
            case,
            "InitializeCluster",
            &json!({
                "ClusterId": cluster_id,
                "SignedCert": a_cluster_certificate(),
                "TrustAnchor": a_trust_anchor(),
            }),
        )
        .await;
    answered["State"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no state in {answered}"))
        .to_string()
}

/// Claim `cluster_id` and look again until the store reports it claimed.
pub(crate) async fn claim(emulator: &Emulator, case: &str, cluster_id: &str) {
    let answered = submit_claim(emulator, case, cluster_id).await;
    assert_eq!(
        answered, CLAIMING_STATE,
        "case {case:?}: expected the claim to answer the state it installs the certificate \
         in, got {answered:?}"
    );
    poll_until(case, || async {
        described_cluster(emulator, case, cluster_id).await["State"].as_str()
            == Some(CLAIMED_STATE)
    })
    .await;
}

/// A cluster of the account in `subnet`, CLAIMED: created, settled, initialized with a
/// signed certificate and polled until it reports the state a claimed cluster waits in —
/// the state in which a modification is served. Answers its id and the cluster as it
/// stands before the modification.
async fn claimed_cluster(emulator: &Emulator, case: &str, subnet: &str) -> (String, Value) {
    let (cluster_id, _) = settled_cluster(emulator, case, subnet).await;
    claim(emulator, case, &cluster_id).await;
    let before = described_cluster(emulator, case, &cluster_id).await;
    (cluster_id, before)
}

#[tokio::test]
async fn modify_cluster_writes_the_members_the_request_names_and_leaves_the_rest() {
    let emulator = Emulator::new();
    let subnets = emulator.subnet_ids_in(REGION).await;

    for row in modify_rows() {
        let case = row.name;
        let (cluster_id, before) = claimed_cluster(&emulator, case, &subnets[0]).await;
        assert_eq!(
            retention_of(&before),
            (
                DEFAULT_RETENTION.0.to_string(),
                DEFAULT_RETENTION.1.to_string()
            ),
            "case {case:?}: expected the created cluster to carry the default retention \
             window, got {before}"
        );

        let answered = emulator
            .ok(case, "ModifyCluster", &row.request(&cluster_id))
            .await;
        let modified = answered
            .get("Cluster")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: no Cluster in {answered}"));

        let expected = (
            row.expected_retention.0.to_string(),
            row.expected_retention.1.to_string(),
        );
        assert_eq!(
            retention_of(&modified),
            expected,
            "case {case:?}: expected the modified cluster to carry {expected:?}, got {modified}"
        );
        assert_eq!(
            modified["HsmType"].as_str(),
            Some(SERVED_HSM_TYPE),
            "case {case:?}: expected the cluster to carry the type this service provisions, \
             got {:?}",
            modified["HsmType"]
        );
        for member in UNTOUCHED_MEMBERS {
            assert_eq!(
                modified.get(member),
                before.get(member),
                "case {case:?}: expected {member} to be left as it stands, got {:?} where the \
                 cluster carried {:?}",
                modified.get(member),
                before.get(member)
            );
        }

        // The answer is the stored cluster, not a projection of the request: the reader
        // reports exactly what the modification wrote.
        let described = described_cluster(&emulator, case, &cluster_id).await;
        assert_eq!(
            described, modified,
            "case {case:?}: expected DescribeClusters to report the modified cluster, got \
             {described}"
        );

        // And the same modification applied again leaves the same cluster: a modification
        // names a value, never a step.
        let again = emulator
            .ok(case, "ModifyCluster", &row.request(&cluster_id))
            .await;
        assert_eq!(
            again.get("Cluster"),
            Some(&modified),
            "case {case:?}: expected the same modification to be idempotent, got {again}"
        );
    }
}

#[tokio::test]
async fn modify_cluster_refuses_what_it_cannot_modify_and_changes_nothing() {
    let emulator = Emulator::new();
    let subnets = emulator.subnet_ids_in(REGION).await;

    // The cluster every row that names a live one modifies — claimed, so its lifecycle
    // state admits a modification and what each row asserts is the value rule rather than
    // the state gate — and the one row that names a cluster whose deletion has been
    // accepted: no longer a resource that can be modified, whether the store still holds
    // its terminal record or has reclaimed it.
    let (live, before) = claimed_cluster(&emulator, "the live cluster", &subnets[0]).await;
    let (deleting, _) = settled_cluster(&emulator, "a deleted cluster", &subnets[0]).await;
    emulator
        .ok(
            "a deleted cluster",
            "DeleteCluster",
            &json!({ "ClusterId": deleting }),
        )
        .await;

    // Each row: the rule it breaks, the request, the modelled error it must answer with,
    // and the sentence that error carries when the rule fixes one. Every row is a 400.
    let cases: Vec<(&str, Value, &str, Option<String>)> = vec![
        (
            "no modification at all: neither modifiable member",
            json!({ "ClusterId": live }),
            INVALID_REQUEST,
            Some("Either BackupRetentionPolicy or HsmType must be specified.".to_string()),
        ),
        (
            "the retired HsmType no cluster is provisioned with",
            json!({ "ClusterId": live, "HsmType": RETIRED_HSM_TYPE }),
            INVALID_REQUEST,
            Some("Provided HsmType is not supported.".to_string()),
        ),
        (
            "an HsmType outside the modelled pattern",
            json!({ "ClusterId": live, "HsmType": "not-an-hsm-type" }),
            INVALID_REQUEST,
            None,
        ),
        (
            "a retention policy naming only its Type",
            json!({ "ClusterId": live, "BackupRetentionPolicy": { "Type": "DAYS" } }),
            INVALID_REQUEST,
            Some("BackupRetentionPolicy must carry both Type and Value".to_string()),
        ),
        (
            "a retention policy naming only its Value",
            json!({ "ClusterId": live, "BackupRetentionPolicy": { "Value": "90" } }),
            INVALID_REQUEST,
            Some("BackupRetentionPolicy must carry both Type and Value".to_string()),
        ),
        (
            "a DAYS value one below the published minimum",
            json!({
                "ClusterId": live,
                "BackupRetentionPolicy": {
                    "Type": "DAYS",
                    "Value": (RETENTION_DAYS_MIN - 1).to_string(),
                },
            }),
            INVALID_REQUEST,
            Some(format!(
                "BackupRetentionPolicy Value {} is outside the supported range \
                 {RETENTION_DAYS_MIN}-{RETENTION_DAYS_MAX}",
                RETENTION_DAYS_MIN - 1
            )),
        ),
        (
            "a DAYS value one above the published maximum",
            json!({
                "ClusterId": live,
                "BackupRetentionPolicy": {
                    "Type": "DAYS",
                    "Value": (RETENTION_DAYS_MAX + 1).to_string(),
                },
            }),
            INVALID_REQUEST,
            Some(format!(
                "BackupRetentionPolicy Value {} is outside the supported range \
                 {RETENTION_DAYS_MIN}-{RETENTION_DAYS_MAX}",
                RETENTION_DAYS_MAX + 1
            )),
        ),
        (
            "a retention value outside the modelled Value pattern",
            json!({
                "ClusterId": live,
                "BackupRetentionPolicy": { "Type": "DAYS", "Value": "ten" },
            }),
            INVALID_REQUEST,
            None,
        ),
        (
            "a cluster this emulator does not hold",
            json!({
                "ClusterId": UNHELD_CLUSTER,
                "BackupRetentionPolicy": { "Type": "DAYS", "Value": "30" },
            }),
            NOT_FOUND,
            Some(format!("The resource '{UNHELD_CLUSTER}' was not found.")),
        ),
        (
            "a cluster whose deletion has been accepted",
            json!({
                "ClusterId": deleting,
                "BackupRetentionPolicy": { "Type": "DAYS", "Value": "30" },
            }),
            NOT_FOUND,
            Some(format!("The resource '{deleting}' was not found.")),
        ),
        (
            "an identifier outside the modelled ClusterId pattern",
            json!({
                "ClusterId": "cluster-not+an+id",
                "BackupRetentionPolicy": { "Type": "DAYS", "Value": "30" },
            }),
            INVALID_REQUEST,
            None,
        ),
        (
            "no ClusterId at all, which the input requires",
            json!({ "BackupRetentionPolicy": { "Type": "DAYS", "Value": "30" } }),
            INVALID_REQUEST,
            None,
        ),
    ];

    for (name, body, expected, expected_message) in cases {
        let (status, response) = emulator.call("ModifyCluster", &body).await;
        let code = error_code(&response);
        assert_eq!(
            (status, code.contains(expected)),
            (400, true),
            "case {name:?}: expected ModifyCluster to answer 400 {expected}, got {status} \
             {response}"
        );
        if let Some(sentence) = expected_message {
            let message = response["Message"].as_str().unwrap_or_default();
            assert_eq!(
                message, sentence,
                "case {name:?}: expected the refusal to say {sentence:?}, got {message:?}"
            );
        }

        // A refused modification writes nothing: the live cluster is the record it was.
        let still = described_cluster(&emulator, name, &live).await;
        assert_eq!(
            still, before,
            "case {name:?}: expected a refused modification to leave the cluster as it \
             stands, got {still}"
        );
    }
}

/// The states a cluster passes through before it is claimed: `CREATE_IN_PROGRESS` while it
/// is being created and [`SETTLED_STATE`] once it is. Neither holds an HSM whose key
/// material a type move could migrate, so a case that calls `ModifyCluster` while the
/// cluster is still on its way to the settled state asserts the refusal names ONE of them —
/// and the whole sentence either way — rather than racing the transition.
const UNCLAIMED_STATES: &[&str] = &["CREATE_IN_PROGRESS", SETTLED_STATE];

/// The states a cluster whose claim has just been submitted can be in: the one the
/// certificate is installed in, and the one the installation the clock owes leaves it in.
const CLAIMING_STATES: &[&str] = &[CLAIMING_STATE, CLAIMED_STATE];

/// The sentence a modification a cluster's lifecycle state does not admit is refused with.
fn not_modifiable(cluster_id: &str, state: &str) -> String {
    format!("Cluster {cluster_id} is in state {state} and cannot be modified.")
}

/// Every shape a modification that MOVES THE CLUSTER'S HSM TYPE can take, as the members a
/// request carries beside its `ClusterId`: the type alone, with a value this service
/// accepts AND one it does not, and the type beside a retention policy the service does
/// accept — so what a gated case asserts is that the state is answered whatever the type
/// move asks for, and that nothing riding with it is written either.
fn gated_modifications() -> Vec<(&'static str, Value)> {
    vec![
        (
            "the HsmType this service provisions",
            json!({ "HsmType": SERVED_HSM_TYPE }),
        ),
        (
            "the retired HsmType no cluster is provisioned with",
            json!({ "HsmType": RETIRED_HSM_TYPE }),
        ),
        (
            "an HsmType beside a retention policy inside the published range",
            json!({
                "HsmType": SERVED_HSM_TYPE,
                "BackupRetentionPolicy": { "Type": "DAYS", "Value": "30" },
            }),
        ),
    ]
}

/// A `ModifyCluster` request against `cluster_id` carrying `members`.
fn modification_request(cluster_id: &str, members: &Value) -> Value {
    let mut body = json!({ "ClusterId": cluster_id });
    for (member, value) in members.as_object().into_iter().flatten() {
        body[member] = value.clone();
    }
    body
}

/// How far a case takes a cluster before it modifies its retention window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClusterProgress {
    /// Created, with the transition the clock owes it not waited out.
    JustCreated,
    /// Created and settled where it waits to be claimed.
    AwaitingClaim,
    /// Claimed, with the installation the clock owes it not waited out.
    BeingClaimed,
    /// Claimed and settled.
    Claimed,
}

impl ClusterProgress {
    /// The states the store can hold a cluster in at this point: one state for a progress
    /// that waits out the transition the clock owes, either side of it for one that does
    /// not — the case asserts the window is written whichever it is.
    fn states(self) -> &'static [&'static str] {
        match self {
            Self::JustCreated => UNCLAIMED_STATES,
            Self::AwaitingClaim => &[SETTLED_STATE],
            Self::BeingClaimed => CLAIMING_STATES,
            Self::Claimed => &[CLAIMED_STATE],
        }
    }
}

/// A cluster of the account in `subnet` taken as far as `progress` asks.
async fn cluster_at(
    emulator: &Emulator,
    case: &str,
    subnet: &str,
    progress: ClusterProgress,
) -> String {
    match progress {
        ClusterProgress::JustCreated => created_cluster(emulator, case, subnet).await,
        ClusterProgress::AwaitingClaim => settled_cluster(emulator, case, subnet).await.0,
        ClusterProgress::BeingClaimed => {
            let (cluster_id, _) = settled_cluster(emulator, case, subnet).await;
            submit_claim(emulator, case, &cluster_id).await;
            cluster_id
        }
        ClusterProgress::Claimed => claimed_cluster(emulator, case, subnet).await.0,
    }
}

/// One retention-window modification, the lifecycle state the cluster is in when it is
/// called, and the window the request names.
struct RetentionInStateRow {
    name: &'static str,
    /// How far the cluster is taken before the modification.
    progress: ClusterProgress,
    /// The `BackupRetentionPolicy` the request names.
    retention: (&'static str, &'static str),
}

/// The table: rows differ in the LIFECYCLE STATE the cluster is in when its retention
/// window is modified — every state this service holds a live cluster in, before the claim
/// and after it — and in the window they name, spanning each published bound of the `DAYS`
/// range and values inside it. What is asserted is the rule rather than one request.
fn retention_in_state_rows() -> Vec<RetentionInStateRow> {
    vec![
        RetentionInStateRow {
            name: "a cluster that is still being created, at the published lower bound",
            progress: ClusterProgress::JustCreated,
            retention: ("DAYS", "7"),
        },
        RetentionInStateRow {
            name: "a cluster waiting to be claimed, at the published upper bound",
            progress: ClusterProgress::AwaitingClaim,
            retention: ("DAYS", "379"),
        },
        RetentionInStateRow {
            name: "a cluster waiting to be claimed, inside the published range",
            progress: ClusterProgress::AwaitingClaim,
            retention: ("DAYS", "200"),
        },
        RetentionInStateRow {
            name: "a cluster whose claim is being installed, inside the published range",
            progress: ClusterProgress::BeingClaimed,
            retention: ("DAYS", "45"),
        },
        RetentionInStateRow {
            name: "a claimed cluster, inside the published range",
            progress: ClusterProgress::Claimed,
            retention: ("DAYS", "120"),
        },
    ]
}

#[tokio::test]
async fn modify_cluster_writes_the_retention_window_in_every_state_a_cluster_is_held_in() {
    let emulator = Emulator::new();
    let subnets = emulator.subnet_ids_in(REGION).await;

    for row in retention_in_state_rows() {
        let case = row.name;
        let cluster_id = cluster_at(&emulator, case, &subnets[0], row.progress).await;
        let before = described_cluster(&emulator, case, &cluster_id).await;
        let held = before["State"].as_str().unwrap_or_default().to_string();
        assert!(
            row.progress.states().contains(&held.as_str()),
            "case {case:?}: expected the cluster to be held in one of {:?}, got {held:?}",
            row.progress.states()
        );
        assert_eq!(
            retention_of(&before),
            (
                DEFAULT_RETENTION.0.to_string(),
                DEFAULT_RETENTION.1.to_string()
            ),
            "case {case:?}: expected the created cluster to carry the default retention \
             window, got {before}"
        );

        let answered = emulator
            .ok(
                case,
                "ModifyCluster",
                &modification_request(
                    &cluster_id,
                    &json!({
                        "BackupRetentionPolicy": {
                            "Type": row.retention.0,
                            "Value": row.retention.1,
                        },
                    }),
                ),
            )
            .await;
        let expected = (row.retention.0.to_string(), row.retention.1.to_string());
        assert_eq!(
            retention_of(&answered["Cluster"]),
            expected,
            "case {case:?}: expected the modification to answer the window it wrote \
             ({expected:?}), got {answered}"
        );

        // And the window is the stored cluster's, not the answer's: a later read reports
        // it whatever state the cluster has settled into since.
        let described = described_cluster(&emulator, case, &cluster_id).await;
        assert_eq!(
            retention_of(&described),
            expected,
            "case {case:?}: expected DescribeClusters to report the window the modification \
             wrote ({expected:?}), got {described}"
        );

        // Nothing else moved with it: the window is the only member the request named.
        for member in ["ClusterId", "HsmType", "SubnetMapping", "VpcId"] {
            assert_eq!(
                described.get(member),
                before.get(member),
                "case {case:?}: expected {member} to be left as it stands, got {:?} where \
                 the cluster carried {:?}",
                described.get(member),
                before.get(member)
            );
        }
    }
}

#[tokio::test]
async fn modify_cluster_answers_the_state_of_a_cluster_with_no_hsm_type_to_migrate() {
    let emulator = Emulator::new();
    let subnets = emulator.subnet_ids_in(REGION).await;

    // A cluster settled where it waits to be claimed: it holds no HSM whose key material a
    // type move could migrate, and the refusal names that state rather than judging the
    // type the request asked for.
    let (unclaimed, before) =
        settled_cluster(&emulator, "a cluster waiting to be claimed", &subnets[0]).await;
    for (name, members) in gated_modifications() {
        let (status, response) = emulator
            .call("ModifyCluster", &modification_request(&unclaimed, &members))
            .await;
        let code = error_code(&response);
        let message = response["Message"].as_str().unwrap_or_default().to_string();
        assert_eq!(
            (status, code.contains(INVALID_REQUEST), message.as_str()),
            (400, true, not_modifiable(&unclaimed, SETTLED_STATE).as_str()),
            "case {name:?}: expected 400 {INVALID_REQUEST} naming the state the cluster is \
             in, got {status} {response}"
        );

        // And it wrote nothing — the retention policy a row carries beside the type
        // included: a refused modification leaves the record it refused.
        let still = described_cluster(&emulator, name, &unclaimed).await;
        assert_eq!(
            still, before,
            "case {name:?}: expected the refused modification to write nothing, got {still}"
        );
    }

    // The same holds while a cluster is still being created, where the state the store
    // holds at the instant of the call is either of the two unclaimed ones.
    for (name, members) in gated_modifications() {
        let fresh = created_cluster(&emulator, name, &subnets[0]).await;
        let (status, response) = emulator
            .call("ModifyCluster", &modification_request(&fresh, &members))
            .await;
        let code = error_code(&response);
        let message = response["Message"].as_str().unwrap_or_default().to_string();
        let accepted: Vec<String> = UNCLAIMED_STATES
            .iter()
            .map(|state| not_modifiable(&fresh, state))
            .collect();
        assert_eq!(
            (status, code.contains(INVALID_REQUEST)),
            (400, true),
            "case {name:?}: expected 400 {INVALID_REQUEST} for a cluster that is still \
             being created, got {status} {response}"
        );
        assert!(
            accepted.contains(&message),
            "case {name:?}: expected the refusal to be one of {accepted:?}, got {message:?}"
        );
    }

    // The gate is the cluster's STATE, not the request: the type move the state refused is
    // served, unchanged, once the cluster has been claimed — and the cluster still carries
    // the default window, since no refused row ever wrote the one it carried.
    claim(&emulator, "the claimed cluster", &unclaimed).await;
    let served = emulator
        .ok(
            "the claimed cluster",
            "ModifyCluster",
            &modification_request(&unclaimed, &json!({ "HsmType": SERVED_HSM_TYPE })),
        )
        .await;
    assert_eq!(
        served["Cluster"]["HsmType"].as_str(),
        Some(SERVED_HSM_TYPE),
        "expected the claimed cluster to take the type move its state refused before, got \
         {served}"
    );
    assert_eq!(
        retention_of(&served["Cluster"]),
        (
            DEFAULT_RETENTION.0.to_string(),
            DEFAULT_RETENTION.1.to_string()
        ),
        "expected the refused rows to have written no retention window, got {served}"
    );
}

// --- `InitializeCluster` ------------------------------------------------------------
//
// The rule: claiming a cluster installs the cluster certificate the request submits and
// moves the cluster out of the state it waits to be claimed in, which is what every later
// read reports. A cluster that is not waiting to be claimed is refused with the state it
// is in, and nothing is installed.

/// The claims a case submits, differing in the size and the shape of the certificate they
/// carry — the rule is about installing whatever certificate the CA signed, so the rows
/// span that rather than one blob.
fn claim_rows() -> Vec<(&'static str, String, String)> {
    vec![
        (
            "a single-line certificate",
            pem_cert("Q2xvdWRIU00rc2lnbmVkK2NlcnQ="),
            pem_cert("Q2xvdWRIU00rcm9vdA=="),
        ),
        (
            "a certificate wrapped over several lines",
            pem_cert("QUJDREVGR0hJSktMTU5PUA==\nUVJTVFVWV1hZWjAxMjM0NQ==\nNjc4OQ=="),
            pem_cert("cm9vdA==\nY2VydGlmaWNhdGU="),
        ),
        (
            "a long certificate",
            pem_cert(&"QUJDREVG".repeat(250)),
            pem_cert(&"R0hJSktM".repeat(125)),
        ),
    ]
}

#[tokio::test]
async fn initialize_cluster_installs_the_submitted_certificate_and_the_reader_reports_it() {
    let emulator = Emulator::new();
    let subnets = emulator.subnet_ids_in(REGION).await;

    for (case, signed_cert, trust_anchor) in claim_rows() {
        let (cluster_id, before) = settled_cluster(&emulator, case, &subnets[0]).await;
        assert_eq!(
            before["Certificates"],
            json!({}),
            "case {case:?}: expected a cluster waiting to be claimed to report no \
             certificate at all, got {before}"
        );

        let answered = emulator
            .ok(
                case,
                "InitializeCluster",
                &json!({
                    "ClusterId": cluster_id,
                    "SignedCert": signed_cert,
                    "TrustAnchor": trust_anchor,
                }),
            )
            .await;
        assert_eq!(
            answered["State"].as_str(),
            Some(CLAIMING_STATE),
            "case {case:?}: expected the claim to answer the state it installs the \
             certificate in, got {answered}"
        );

        poll_until(case, || async {
            described_cluster(&emulator, case, &cluster_id).await["State"].as_str()
                == Some(CLAIMED_STATE)
        })
        .await;

        let claimed = described_cluster(&emulator, case, &cluster_id).await;
        assert_eq!(
            claimed["Certificates"]["ClusterCertificate"].as_str(),
            Some(signed_cert.as_str()),
            "case {case:?}: expected the cluster to report the certificate the claim \
             submitted, got {claimed}"
        );
        // The CA root that signed it is no member of what a read reports.
        let reported = claimed["Certificates"]
            .as_object()
            .cloned()
            .unwrap_or_default();
        assert!(
            reported
                .values()
                .all(|value| value.as_str() != Some(trust_anchor.as_str())),
            "case {case:?}: expected no certificate member to report the CA root, got \
             {claimed}"
        );

        // A claim applies to a cluster that is WAITING for one: this cluster is claimed
        // already, so a second claim is refused with the state it is in and installs
        // nothing.
        let (status, response) = emulator
            .call(
                "InitializeCluster",
                &json!({
                    "ClusterId": cluster_id,
                    "SignedCert": pem_cert("UmVwbGFjZW1lbnQ="),
                    "TrustAnchor": trust_anchor,
                }),
            )
            .await;
        let code = error_code(&response);
        let message = response["Message"].as_str().unwrap_or_default().to_string();
        let expected = format!(
            "Cluster {cluster_id} is in state {CLAIMED_STATE} and cannot be initialized."
        );
        assert_eq!(
            (status, code.contains(INVALID_REQUEST), message.as_str()),
            (400, true, expected.as_str()),
            "case {case:?}: expected a second claim to be refused 400 {INVALID_REQUEST} \
             naming the state the cluster is in, got {status} {response}"
        );
        let still = described_cluster(&emulator, case, &cluster_id).await;
        assert_eq!(
            still, claimed,
            "case {case:?}: expected the refused claim to install nothing, got {still}"
        );
    }
}

#[tokio::test]
async fn initialize_cluster_refuses_a_cluster_it_cannot_claim() {
    let emulator = Emulator::new();
    let subnets = emulator.subnet_ids_in(REGION).await;

    let (claimed_id, claimed) =
        claimed_cluster(&emulator, "a cluster already claimed", &subnets[0]).await;
    let (deleting, _) = settled_cluster(&emulator, "a deleted cluster", &subnets[0]).await;
    emulator
        .ok(
            "a deleted cluster",
            "DeleteCluster",
            &json!({ "ClusterId": deleting }),
        )
        .await;

    let cert = a_cluster_certificate();
    let anchor = a_trust_anchor();

    // Each row: the rule it breaks, the request, the modelled error it must answer with,
    // and the sentence that error carries when the rule fixes one. Every row is a 400.
    let cases: Vec<(&str, Value, &str, Option<String>)> = vec![
        (
            "a cluster that has already been claimed",
            json!({ "ClusterId": claimed_id, "SignedCert": cert, "TrustAnchor": anchor }),
            INVALID_REQUEST,
            Some(format!(
                "Cluster {claimed_id} is in state {CLAIMED_STATE} and cannot be initialized."
            )),
        ),
        (
            "a cluster this emulator does not hold",
            json!({ "ClusterId": UNHELD_CLUSTER, "SignedCert": cert, "TrustAnchor": anchor }),
            NOT_FOUND,
            Some(format!("The resource '{UNHELD_CLUSTER}' was not found.")),
        ),
        (
            "a cluster whose deletion has been accepted",
            json!({ "ClusterId": deleting, "SignedCert": cert, "TrustAnchor": anchor }),
            NOT_FOUND,
            Some(format!("The resource '{deleting}' was not found.")),
        ),
        (
            "an identifier outside the modelled ClusterId pattern",
            json!({
                "ClusterId": "cluster-not+an+id",
                "SignedCert": cert,
                "TrustAnchor": anchor,
            }),
            INVALID_REQUEST,
            None,
        ),
        (
            "no SignedCert at all, which the input requires",
            json!({ "ClusterId": claimed_id, "TrustAnchor": anchor }),
            INVALID_REQUEST,
            None,
        ),
        (
            "a certificate outside the modelled Cert pattern",
            json!({
                "ClusterId": claimed_id,
                "SignedCert": "this is not a cert: *",
                "TrustAnchor": anchor,
            }),
            INVALID_REQUEST,
            None,
        ),
    ];

    for (name, body, expected, expected_message) in cases {
        let (status, response) = emulator.call("InitializeCluster", &body).await;
        let code = error_code(&response);
        assert_eq!(
            (status, code.contains(expected)),
            (400, true),
            "case {name:?}: expected InitializeCluster to answer 400 {expected}, got \
             {status} {response}"
        );
        if let Some(sentence) = expected_message {
            let message = response["Message"].as_str().unwrap_or_default();
            assert_eq!(
                message, sentence,
                "case {name:?}: expected the refusal to say {sentence:?}, got {message:?}"
            );
        }

        // A refused claim writes nothing: the claimed cluster is the record it was.
        let still = described_cluster(&emulator, name, &claimed_id).await;
        assert_eq!(
            still, claimed,
            "case {name:?}: expected a refused claim to leave the cluster as it stands, \
             got {still}"
        );
    }
}
