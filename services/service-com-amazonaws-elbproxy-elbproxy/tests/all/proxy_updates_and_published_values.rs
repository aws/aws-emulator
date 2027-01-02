// SPDX-License-Identifier: CC0-1.0

//! What a proxy's reads report once the clock, a configuration rewrite or a network update
//! has moved it, over this service's own `rpcv2Cbor` wire.
//!
//! Every assertion goes through `MultiServiceRouter::dispatch`, so request and response
//! bodies travel through the generated schema codec: what is asserted is what a client reads.
//! Amazon EC2 is mounted BESIDE this service on one engine, because the VPC a proxy's
//! subnets belong to and the zone each lies in are EC2's facts.
//!
//! The rules under test, each over a SET of inputs rather than one request:
//!
//! * a proxy's published `dnsName` is a multi-label DNS name composed from the proxy's own
//!   identity — its name, the id its ARN carries, its Region and its addressability scheme —
//!   over the zone this emulator announces names in, whatever form the endpoint it is served
//!   at takes;
//! * a create whose IP addressing turns every address family off is refused and creates
//!   nothing;
//! * every timestamp this service reports is the whole epoch second its instant falls in -
//!   `createdAt` and both of `configurationMetadata`'s instants, on every operation that
//!   reports them;
//! * `UpdateProxyConfiguration` replaces the half of the configuration the request names and
//!   leaves the other as it was, so `GetProxyConfigurationContents` serves the last-stored
//!   bytes and `configFileHash`/`configArchiveHash` are the SHA-256 of exactly those bytes;
//! * `UpdateProxyNetworkConfiguration` replaces the subnets and the security groups the
//!   request names and leaves the omitted half as it was, and `GetProxy` reports the result;
//! * every operation that resolves a `proxyIdentifier` the account holds no proxy for is
//!   refused with one wording.

use std::sync::Arc;

use aws_smithy_schema::codec::{Codec, FinishSerializer};
use aws_smithy_schema::serde::{SerializableStruct, ShapeSerializer};
use aws_smithy_schema::Schema;
use aws_smithy_schema_server::{CborCodec, DeserializableStruct};
use aws_smithy_types::DateTime;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ec2_amazonec2::state as ec2;
use service_com_amazonaws_elbproxy_elbproxy::ops::types::{
    ConfigurationArchive, ConfigurationFile, ConfigurationMetadata, CreateProxyInput,
    CreateProxyOutput, GetProxyConfigurationContentsInput, GetProxyConfigurationContentsOutput,
    GetProxyInput, GetProxyOutput, ListProxiesInput, ListProxiesOutput, ProxyConfiguration,
    ProxyIpAddressingConfiguration, ProxyIpConfiguration, ProxyNetworkUserConfiguration,
    ProxyVpcUserConfiguration, SecurityGroupDetails, SubnetDetails, UpdateProxyConfigurationInput,
    UpdateProxyConfigurationOutput, UpdateProxyNetworkConfigurationInput,
    UpdateProxyNetworkConfigurationOutput, UpdateProxyVpcConfiguration, CREATE_PROXY_INPUT_SCHEMA,
    GET_PROXY_CONFIGURATION_CONTENTS_INPUT_SCHEMA, GET_PROXY_INPUT_SCHEMA, LIST_PROXIES_INPUT_SCHEMA,
    UPDATE_PROXY_CONFIGURATION_INPUT_SCHEMA, UPDATE_PROXY_NETWORK_CONFIGURATION_INPUT_SCHEMA,
};
use service_com_amazonaws_elbproxy_elbproxy::{state, EmulatedService};

/// The Region every request below is signed for.
const REGION: &str = "us-west-2";

/// This service's SigV4 signing name, the one it shares with the two Elastic Load Balancing
/// APIs.
const SIGNING_NAME: &str = "elasticloadbalancing";

/// The Smithy service shape name, which is the `rpcv2Cbor` URI's service segment.
const SERVICE_SHAPE: &str = "ELBProxy";

/// The media type an `rpcv2Cbor` body is labelled with, in both directions.
const CBOR_CONTENT_TYPE: &str = "application/cbor";

/// The value the `smithy-protocol` header carries on that wire.
const CBOR_PROTOCOL: &str = "rpc-v2-cbor";

/// The IAM role every proxy below runs its configuration under.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/elb-proxy";

/// A customer managed KMS key, of the form `CustomerKmsKeyArn`'s pattern requires.
const KMS_KEY_ARN: &str =
    "arn:aws:kms:us-west-2:123456789012:key/12345678-1234-1234-1234-123456789012";

/// The only value `ProxyType` admits.
const PROXY_TYPE: &str = "envoy";

/// What one dispatched request answered.
struct Answer {
    status: u16,
    body: Vec<u8>,
}

impl Answer {
    /// The body as printable text, for an assertion message.
    fn render(&self) -> String {
        String::from_utf8_lossy(&self.body).escape_debug().to_string()
    }

    /// Whether the body carries `needle` as text.
    fn mentions(&self, needle: &str) -> bool {
        self.body
            .windows(needle.len())
            .any(|window| window == needle.as_bytes())
    }

    /// The modelled output this answer carries, read back through the generated
    /// deserializer.
    fn output<O: DeserializableStruct>(&self, case: &str) -> O {
        assert_eq!(
            self.status,
            200,
            "case {case:?}: expected 200, got {} with body {}",
            self.status,
            self.render()
        );
        let codec = CborCodec::default();
        let mut deserializer = codec.create_deserializer(&self.body);
        O::deserialize(&mut deserializer).unwrap_or_else(|error| {
            panic!(
                "case {case:?}: the response does not deserialize ({error}), body {}",
                self.render()
            )
        })
    }
}

/// One emulator over one shared engine: every call sees the same store.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        Self::built(None)
    }

    /// One emulator whose OWN endpoint is `base`: the base URL `OperationContext::endpoint`
    /// reports, which is what the data port publishes when the emulator is served on one — and
    /// therefore the address every value a handler announces for a client to dial has to name.
    fn served_at(base: &str) -> Self {
        Self::built(Some(base))
    }

    fn built(base: Option<&str>) -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
            Arc::clone(&engine),
        ));
        if let Some(base) = base {
            router.set_url_base(
                smithy_server_runtime::EndpointUrl::parse(base)
                    .unwrap_or_else(|| panic!("{base:?} is a usable endpoint base")),
            );
        }
        Self { router, engine }
    }

    /// Dispatch one `rpcv2Cbor` request for `operation`, with `input` serialized against
    /// `schema`.
    async fn call<I: SerializableStruct>(
        &self,
        operation: &str,
        schema: &Schema,
        input: &I,
    ) -> Answer {
        let codec = CborCodec::default();
        let mut serializer = codec.create_serializer();
        serializer
            .write_struct(schema, input)
            .expect("a serializable request body");
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("/service/{SERVICE_SHAPE}/operation/{operation}"))
            .header("host", format!("elb-proxy.{REGION}.amazonaws.com"))
            .header("content-type", CBOR_CONTENT_TYPE)
            .header("smithy-protocol", CBOR_PROTOCOL)
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDELBPROXYTEST/20260101/{REGION}/\
                     {SIGNING_NAME}/aws4_request, SignedHeaders=host, Signature=0f0f"
                ),
            )
            .body(bytes::Bytes::from(serializer.finish()))
            .expect("a well-formed test request");
        let response = self.router.dispatch(request).await;
        Answer {
            status: response.status().as_u16(),
            body: response.body().to_vec(),
        }
    }

    async fn create(&self, input: &CreateProxyInput) -> Answer {
        self.call("CreateProxy", CREATE_PROXY_INPUT_SCHEMA, input)
            .await
    }

    async fn get(&self, identifier: &str) -> Answer {
        self.call(
            "GetProxy",
            GET_PROXY_INPUT_SCHEMA,
            &GetProxyInput {
                proxy_identifier: identifier.to_string(),
            },
        )
        .await
    }

    async fn configuration_contents(&self, identifier: &str) -> Answer {
        self.call(
            "GetProxyConfigurationContents",
            GET_PROXY_CONFIGURATION_CONTENTS_INPUT_SCHEMA,
            &GetProxyConfigurationContentsInput {
                proxy_identifier: identifier.to_string(),
                include_config_file: Some(true),
                include_config_archive: Some(true),
            },
        )
        .await
    }

    async fn list(&self) -> Answer {
        self.call(
            "ListProxies",
            LIST_PROXIES_INPUT_SCHEMA,
            &ListProxiesInput {
                max_results: None,
                next_token: None,
            },
        )
        .await
    }

    async fn update_configuration(&self, input: &UpdateProxyConfigurationInput) -> Answer {
        self.call(
            "UpdateProxyConfiguration",
            UPDATE_PROXY_CONFIGURATION_INPUT_SCHEMA,
            input,
        )
        .await
    }

    async fn update_network(&self, input: &UpdateProxyNetworkConfigurationInput) -> Answer {
        self.call(
            "UpdateProxyNetworkConfiguration",
            UPDATE_PROXY_NETWORK_CONFIGURATION_INPUT_SCHEMA,
            input,
        )
        .await
    }

    /// Every subnet the account holds in [`REGION`], as the service that OWNS subnets
    /// reports them.
    fn account_subnets(&self) -> Vec<String> {
        let network = ec2::service_state(&*self.engine).expect("the EC2 store is mounted");
        let mut store = network.lock();
        store.ensure_default_network(REGION);
        store
            .subnets
            .values()
            .filter(|subnet| {
                subnet.availability_zone.as_deref().is_some_and(|zone| {
                    ::service_common::aws_availability_zones::region_of_zone(zone) == Some(REGION)
                })
            })
            .filter_map(|subnet| subnet.subnet_id.clone())
            .collect()
    }
}

/// The SHA-256 of `bytes` as the hexadecimal string `ConfigurationMetadata`'s hash members
/// carry, computed here rather than read off the response.
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};

    hex::encode(Sha256::digest(bytes))
}

/// A create placing a proxy in `subnets` with `security_groups`, the addressability
/// `ipv4`/`ipv6` ask for, and the configuration `config_file`/`config_archive`.
fn create_input(
    name: &str,
    subnets: &[String],
    security_groups: &[&str],
    addressability: (&str, &str),
    config_file: Option<&[u8]>,
    config_archive: Option<&[u8]>,
) -> CreateProxyInput {
    CreateProxyInput {
        name: name.to_string(),
        r#type: PROXY_TYPE.to_string(),
        proxy_version: "1.27".to_string(),
        role_arn: ROLE_ARN.to_string(),
        configuration: ProxyConfiguration {
            configuration_file: config_file.map(|bytes| ConfigurationFile {
                configuration_bytes: bytes.to_vec(),
            }),
            configuration_archive: config_archive.map(|bytes| ConfigurationArchive {
                configuration_bytes: bytes.to_vec(),
            }),
        },
        network_configuration: ProxyNetworkUserConfiguration {
            ip_configuration: ProxyIpConfiguration {
                ip_addressing_configuration: ProxyIpAddressingConfiguration {
                    ipv4_addressability: addressability.0.to_string(),
                    ipv6_addressability: addressability.1.to_string(),
                },
            },
            vpc_configuration: ProxyVpcUserConfiguration {
                subnets: subnets
                    .iter()
                    .map(|subnet_id| SubnetDetails {
                        subnet_id: subnet_id.clone(),
                    })
                    .collect(),
                security_groups: security_groups
                    .iter()
                    .map(|security_group_id| SecurityGroupDetails {
                        security_group_id: (*security_group_id).to_string(),
                    })
                    .collect(),
            },
        },
        ..Default::default()
    }
}

/// The smallest create this suite uses: one subnet, one security group, an internal proxy
/// and a configuration file.
async fn create_proxy(emulator: &Emulator, case: &str, name: &str) -> CreateProxyOutput {
    let subnets = emulator.account_subnets();
    let placed: Vec<String> = subnets.iter().take(1).cloned().collect();
    emulator
        .create(&create_input(
            name,
            &placed,
            &["sg-0123456789abcdef0"],
            ("internal", "off"),
            Some(b"static_resources:\n  listeners: []\n"),
            None,
        ))
        .await
        .output::<CreateProxyOutput>(case)
}

/// Assert `answer` is the modelled refusal `code` with `status`, carrying `message`.
fn assert_refusal(case: &str, answer: &Answer, status: u16, code: &str, message: &str) {
    assert_eq!(
        answer.status,
        status,
        "case {case:?}: expected HTTP {status}, got {} with body {}",
        answer.status,
        answer.render()
    );
    assert!(
        answer.mentions(code),
        "case {case:?}: expected the error class {code}, got {}",
        answer.render()
    );
    assert!(
        answer.mentions(message),
        "case {case:?}: expected the message {message:?}, got {}",
        answer.render()
    );
}

/// Assert every instant in `instants` is a whole epoch second: no sub-second part at all,
/// which is the granularity this service reports its `Timestamp` members at.
fn assert_whole_seconds(case: &str, instants: &[(&str, Option<DateTime>)]) {
    for (member, instant) in instants {
        let Some(instant) = instant else {
            continue;
        };
        assert_eq!(
            instant.subsec_nanos(),
            0,
            "case {case:?}: {member} must be a whole epoch second, got {} s and {} ns",
            instant.secs(),
            instant.subsec_nanos()
        );
    }
}

/// Every instant a `configurationMetadata` carries, for [`assert_whole_seconds`].
fn metadata_instants(metadata: &Option<ConfigurationMetadata>) -> Vec<(&'static str, Option<DateTime>)> {
    let metadata = metadata.clone().unwrap_or_default();
    vec![
        (
            "configurationMetadata.configFileLastUpdatedAt",
            metadata.config_file_last_updated_at,
        ),
        (
            "configurationMetadata.configArchiveLastUpdatedAt",
            metadata.config_archive_last_updated_at,
        ),
    ]
}


/// The bases this emulator can be served at, and the ZONE every proxy's published `dnsName` sits
/// in when it is served there ([`Emulator::served_at`]).
///
/// Hand-written from `service_common::data_plane_addressing`'s published rule
/// (`announced_zone_of_authority`): the served host's own name, with the zone RFC 6761 reserves
/// for the loopback interface (`LOOPBACK_ZONE`) standing in wherever that authority names no zone
/// of this emulator's own — an address literal, every interface at once, a host AWS publishes its
/// own endpoints at, or no served endpoint at all.
///
/// The rows span the forms that base takes: a loopback literal with a port (the form a bind
/// address is written in), the loopback NAME with another port, a dotted name an operator serves
/// this emulator under, a single-label name with no port, a routable address, a wildcard bind, a
/// bracketed IPv6 literal, the base of an emulator served on no port at all, and a base in a
/// zone AWS serves.
const SERVED_BASES: &[(&str, &str, &str)] = &[
    (
        "a loopback literal",
        "https://127.0.0.1:9297",
        ::service_common::data_plane_addressing::LOOPBACK_ZONE,
    ),
    (
        "the loopback name",
        "https://localhost:39355",
        ::service_common::data_plane_addressing::LOOPBACK_ZONE,
    ),
    (
        "a dotted name an operator serves it under",
        "https://emulator.test:39355",
        "emulator.test",
    ),
    (
        "a single-label name",
        "https://emulator-host",
        "emulator-host",
    ),
    (
        "a routable address",
        "https://198.51.100.7:8443",
        ::service_common::data_plane_addressing::LOOPBACK_ZONE,
    ),
    (
        "the IPv4 wildcard bind",
        "https://0.0.0.0:9297",
        ::service_common::data_plane_addressing::LOOPBACK_ZONE,
    ),
    (
        "a bracketed IPv6 literal",
        "https://[::1]:8443",
        ::service_common::data_plane_addressing::LOOPBACK_ZONE,
    ),
    (
        "an emulator served on no port",
        ::smithy_server_runtime::UNSERVED_URL_BASE,
        ::service_common::data_plane_addressing::LOOPBACK_ZONE,
    ),
    (
        "a base in a zone AWS serves",
        "https://elb-proxy.us-west-2.on.aws",
        ::service_common::data_plane_addressing::LOOPBACK_ZONE,
    ),
];

/// RULE: a proxy's `dnsName` is a MULTI-LABEL DNS NAME composed from the proxy's own identity —
/// its `name` beside the id its ARN carries as the first label, prefixed with the internal scheme
/// word exactly when the proxy is addressable by internal clients only, then its Region as a
/// label of its own, the `elb` label and the zone this emulator announces names in — and never
/// the transport address the request arrived on. `CreateProxy`, `GetProxy`, `ListProxies` and
/// `UpdateProxyNetworkConfiguration` all publish that same name, and a caller-written `Host`
/// header does not move it.
///
/// The rows span what the composed name generalises over: the base this emulator is served at,
/// which decides the zone ([`SERVED_BASES`]) and, under each base, the pairings of
/// `ProxyIpv4Addressability` and `ProxyIpv6Addressability` (`off`, `internet-facing`, `internal`,
/// from `smithy_query(query="shape",shape="ProxyIpv4Addressability")`) that leave a proxy
/// addressable at all — which decide the scheme prefix — beside a different proxy name per row.
/// The pairing that leaves no family on is refused, which
/// [`a_proxy_addressable_on_no_family_is_refused`] covers. The addressability a proxy was created
/// with is reported by `networkConfiguration.ipConfiguration` too, which each row asserts.
#[tokio::test]
async fn every_proxy_publishes_a_dns_name_composed_from_its_own_identity() {
    // case, ipv4Addressability, ipv6Addressability, name, whether the proxy is internal.
    let rows: &[(&str, &str, &str, &str, bool)] = &[
        ("ipv4-internal", "internal", "off", "px-a", true),
        ("ipv6-internal", "off", "internal", "px-b", true),
        ("both-internal", "internal", "internal", "px-c", true),
        (
            "ipv4-internet-facing",
            "internet-facing",
            "off",
            "px-d",
            false,
        ),
        (
            "internal-ipv4-beside-an-internet-facing-ipv6",
            "internal",
            "internet-facing",
            "px-e",
            false,
        ),
        (
            "both-internet-facing",
            "internet-facing",
            "internet-facing",
            "px-f",
            false,
        ),
    ];

    for (base_case, base, zone) in SERVED_BASES {
        let emulator = Emulator::served_at(base);
        let subnets = emulator.account_subnets();
        let placed: Vec<String> = subnets.iter().take(1).cloned().collect();
        for (row_case, ipv4, ipv6, name, internal) in rows {
            let case = format!("{base_case} ({base}) / {row_case}");
            let created = emulator
                .create(&create_input(
                    name,
                    &placed,
                    &["sg-0123456789abcdef0"],
                    (ipv4, ipv6),
                    Some(b"listeners: []"),
                    None,
                ))
                .await
                .output::<CreateProxyOutput>(&case);
            let arn = created.arn.clone().unwrap_or_default();
            // The id the proxy's own ARN carries: the field after its final `:`.
            let id = arn.rsplit(':').next().unwrap_or_default().to_string();
            let published = created.dns_name.clone().unwrap_or_default();

            let prefix = match internal {
                true => state::INTERNAL_SCHEME_PREFIX,
                false => "",
            };
            let expected = format!(
                "{prefix}{name}-{id}.{REGION}.{}.{zone}",
                state::ELB_DNS_LABEL
            );
            assert_eq!(
                published, expected,
                "case {case:?}: expected the proxy's own DNS name ({expected:?}), got \
                 {published:?}"
            );
            // The structure a client reads off the value: more than one label, the scheme off the
            // first label, the identity in it, and the Region as a label of its own.
            let labels: Vec<&str> = published.split('.').collect();
            assert!(
                labels.len() > 1,
                "case {case:?}: expected a multi-label DNS name, got {published:?}"
            );
            assert_eq!(
                labels.first().copied().unwrap_or_default(),
                format!("{prefix}{name}-{id}"),
                "case {case:?}: the first label names the proxy, got {published:?}"
            );
            assert!(
                labels.contains(&REGION),
                "case {case:?}: the Region must be a label of its own, got {published:?}"
            );
            // A value a client resolves: a bare host with no port, naming no endpoint of AWS's
            // own and naming one interface rather than every interface at once.
            assert!(
                ::service_common::data_plane_addressing::is_announceable_host(&published),
                "case {case:?}: expected a host a client can resolve and dial, got {published:?}"
            );
            assert!(
                !::service_common::data_plane_addressing::addresses_an_aws_endpoint(&published),
                "case {case:?}: expected a host outside the zones AWS serves, got {published:?}"
            );
            assert!(
                ::service_common::data_plane_addressing::addressed_port(Some(published.as_str()))
                    .is_none(),
                "case {case:?}: expected a host carrying no port, got {published:?}"
            );
            // The request every call above states is addressed to one of AWS's own endpoint
            // hosts, and the published value is none of it: the zone this service publishes in is
            // the one this PROCESS is served under.
            assert!(
                !published.contains("amazonaws.com"),
                "case {case:?}: a caller-written Host must not decide the published name, got \
                 {published:?}"
            );

            // The addressability the proxy was created with is reported where the model carries
            // it too, beside the name that states its scheme.
            let addressing = created
                .network_configuration
                .clone()
                .unwrap_or_else(|| panic!("case {case:?}: a created proxy carries its network"))
                .ip_configuration
                .ip_addressing_configuration;
            assert_eq!(
                (
                    addressing.ipv4_addressability.clone(),
                    addressing.ipv6_addressability.clone()
                ),
                ((*ipv4).to_string(), (*ipv6).to_string()),
                "case {case:?}: expected the addressability the create asked for, got \
                 {addressing:?}"
            );

            // Every read publishes the same name.
            let read = emulator.get(&arn).await.output::<GetProxyOutput>(&case);
            assert_eq!(
                read.dns_name.clone().unwrap_or_default(),
                published,
                "case {case:?}: GetProxy must publish the name the create published, got {:?}",
                read.dns_name
            );
            let listed = emulator.list().await.output::<ListProxiesOutput>(&case);
            let summary = listed
                .items
                .iter()
                .find(|summary| summary.arn.as_deref() == Some(arn.as_str()))
                .unwrap_or_else(|| panic!("case {case:?}: ListProxies must report this proxy"));
            assert_eq!(
                summary.dns_name.clone().unwrap_or_default(),
                published,
                "case {case:?}: ListProxies must publish the name the create published, got {:?}",
                summary.dns_name
            );
            // Moving the proxy's placement changes WHERE its nodes sit; an update carries no
            // name, Region or addressability, so the name a client resolves is unchanged.
            let moved = emulator
                .update_network(&UpdateProxyNetworkConfigurationInput {
                    proxy_identifier: arn.clone(),
                    vpc_configuration: UpdateProxyVpcConfiguration {
                        subnets: Some(
                            subnets
                                .iter()
                                .take(2)
                                .map(|subnet_id| SubnetDetails {
                                    subnet_id: subnet_id.clone(),
                                })
                                .collect(),
                        ),
                        security_groups: None,
                    },
                })
                .await
                .output::<UpdateProxyNetworkConfigurationOutput>(&case);
            assert_eq!(
                moved.dns_name.clone().unwrap_or_default(),
                published,
                "case {case:?}: UpdateProxyNetworkConfiguration must publish the name the create \
                 published, got {:?}",
                moved.dns_name
            );
        }
    }
}

/// RULE: a create whose IP addressing configuration turns EVERY address family off asks for a
/// proxy no client could reach, so it is refused with `ValidationException` and nothing is
/// created; a create that leaves at least one family on is served.
///
/// The rows span the pairings of `ProxyIpv4Addressability`/`ProxyIpv6Addressability`
/// (`off`, `internet-facing`, `internal`, from
/// `smithy_query(query="shape",shape="ProxyIpv4Addressability")`): only the pairing that names
/// no family at all is refused, and the refusal reports the two values the request wrote.
#[tokio::test]
async fn a_proxy_addressable_on_no_family_is_refused() {
    let emulator = Emulator::new();
    let subnets = emulator.account_subnets();
    let placed: Vec<String> = subnets.iter().take(1).cloned().collect();
    let families = ["off", "internet-facing", "internal"];

    for (index, ipv4) in families.iter().enumerate() {
        for (offset, ipv6) in families.iter().enumerate() {
            let case = format!("ipv4 {ipv4} beside ipv6 {ipv6}");
            let name = format!("addr-{index}{offset}");
            let answer = emulator
                .create(&create_input(
                    &name,
                    &placed,
                    &["sg-0123456789abcdef0"],
                    (ipv4, ipv6),
                    Some(b"listeners: []"),
                    None,
                ))
                .await;
            if *ipv4 != "off" || *ipv6 != "off" {
                let created = answer.output::<CreateProxyOutput>(&case);
                assert!(
                    created.arn.is_some(),
                    "case {case:?}: an addressable proxy is created, got {created:?}"
                );
                continue;
            }
            assert_refusal(
                &case,
                &answer,
                400,
                "ValidationException",
                &format!(
                    "IP addressing configuration is invalid. IPv4 Addressability: {ipv4}, \
                     IPv6 Addressability: {ipv6}"
                ),
            );
            // Nothing was created, so the name is listed nowhere afterwards.
            let listed = emulator.list().await.output::<ListProxiesOutput>(&case);
            assert!(
                !listed
                    .items
                    .iter()
                    .any(|summary| summary.name.as_deref() == Some(name.as_str())),
                "case {case:?}: a refused create must list no proxy, got {:?}",
                listed.items
            );
        }
    }
}

/// RULE: every `Timestamp` member this service reports is the whole epoch second its instant
/// falls in, on every operation that reports one.
#[tokio::test]
async fn every_reported_timestamp_is_a_whole_epoch_second() {
    let emulator = Emulator::new();
    let subnets = emulator.account_subnets();
    let placed: Vec<String> = subnets.iter().take(1).cloned().collect();
    let created = emulator
        .create(&create_input(
            "stamped-proxy",
            &placed,
            &["sg-0123456789abcdef0"],
            ("internal", "off"),
            Some(b"listeners: []"),
            Some(b"PK\x03\x04archive-bytes"),
        ))
        .await
        .output::<CreateProxyOutput>("a create");
    let arn = created.arn.clone().unwrap_or_default();

    let mut instants: Vec<(&str, Option<DateTime>)> = vec![("createdAt", created.created_at)];
    instants.extend(metadata_instants(&created.configuration_metadata));
    assert_whole_seconds("CreateProxy", &instants);

    let read = emulator.get(&arn).await.output::<GetProxyOutput>("a read");
    let mut instants: Vec<(&str, Option<DateTime>)> = vec![("createdAt", read.created_at)];
    instants.extend(metadata_instants(&read.configuration_metadata));
    assert_whole_seconds("GetProxy", &instants);

    let contents = emulator
        .configuration_contents(&arn)
        .await
        .output::<GetProxyConfigurationContentsOutput>("a contents read");
    assert_whole_seconds(
        "GetProxyConfigurationContents",
        &metadata_instants(&contents.configuration_metadata),
    );

    let listed = emulator.list().await.output::<ListProxiesOutput>("a list");
    for summary in &listed.items {
        assert_whole_seconds("ListProxies", &[("createdAt", summary.created_at)]);
    }

    let updated = emulator
        .update_configuration(&UpdateProxyConfigurationInput {
            proxy_identifier: arn.clone(),
            configuration_file: Some(ConfigurationFile {
                configuration_bytes: b"listeners: [{}]".to_vec(),
            }),
            ..Default::default()
        })
        .await
        .output::<UpdateProxyConfigurationOutput>("a configuration rewrite");
    assert_whole_seconds(
        "UpdateProxyConfiguration",
        &metadata_instants(&Some(updated.configuration_metadata.clone())),
    );

    let placed_again: Vec<String> = subnets.iter().take(2).cloned().collect();
    let moved = emulator
        .update_network(&UpdateProxyNetworkConfigurationInput {
            proxy_identifier: arn.clone(),
            vpc_configuration: UpdateProxyVpcConfiguration {
                subnets: Some(
                    placed_again
                        .iter()
                        .map(|subnet_id| SubnetDetails {
                            subnet_id: subnet_id.clone(),
                        })
                        .collect(),
                ),
                security_groups: None,
            },
        })
        .await
        .output::<UpdateProxyNetworkConfigurationOutput>("a network update");
    let mut instants: Vec<(&str, Option<DateTime>)> = vec![("createdAt", moved.created_at)];
    instants.extend(metadata_instants(&moved.configuration_metadata));
    assert_whole_seconds("UpdateProxyNetworkConfiguration", &instants);
}

/// RULE: `UpdateProxyConfiguration` replaces the half of the configuration the request names
/// and leaves the other as it was, so every later read serves the LAST-STORED bytes, reports
/// the SHA-256 of exactly those bytes, and dates each half at the instant its own bytes were
/// stored.
///
/// The rows span what one call may rewrite: the file, the archive, both at once, and the
/// removal of the archive.
#[tokio::test]
async fn a_configuration_rewrite_is_what_every_later_read_serves() {
    /// One rewrite: what the request names, and the configuration the proxy holds after it.
    struct Rewrite {
        case: &'static str,
        file: Option<&'static [u8]>,
        archive: Option<&'static [u8]>,
        reset_archive: bool,
        expect_file: Option<&'static [u8]>,
        expect_archive: Option<&'static [u8]>,
    }

    const FIRST_FILE: &[u8] = b"static_resources:\n  listeners: []\n";
    const FIRST_ARCHIVE: &[u8] = b"PK\x03\x04first-archive";

    let rewrites: Vec<Rewrite> = vec![
        Rewrite {
            case: "the file alone",
            file: Some(b"static_resources:\n  listeners: [second revision]\n"),
            archive: None,
            reset_archive: false,
            expect_file: Some(b"static_resources:\n  listeners: [second revision]\n"),
            expect_archive: Some(FIRST_ARCHIVE),
        },
        Rewrite {
            case: "the archive alone",
            file: None,
            archive: Some(b"PK\x03\x04second-archive"),
            reset_archive: false,
            expect_file: Some(FIRST_FILE),
            expect_archive: Some(b"PK\x03\x04second-archive"),
        },
        Rewrite {
            case: "both halves at once",
            file: Some(b"admin:\n  address: {}\n"),
            archive: Some(b"PK\x03\x04both-archive"),
            reset_archive: false,
            expect_file: Some(b"admin:\n  address: {}\n"),
            expect_archive: Some(b"PK\x03\x04both-archive"),
        },
        Rewrite {
            case: "the removal of the archive",
            file: None,
            archive: None,
            reset_archive: true,
            expect_file: Some(FIRST_FILE),
            expect_archive: None,
        },
    ];

    for (index, rewrite) in rewrites.iter().enumerate() {
        let case = rewrite.case;
        let emulator = Emulator::new();
        let subnets = emulator.account_subnets();
        let placed: Vec<String> = subnets.iter().take(1).cloned().collect();
        let created = emulator
            .create(&create_input(
                &format!("rewritten-{index}"),
                &placed,
                &["sg-0123456789abcdef0"],
                ("internal", "off"),
                Some(FIRST_FILE),
                Some(FIRST_ARCHIVE),
            ))
            .await
            .output::<CreateProxyOutput>(case);
        let arn = created.arn.clone().unwrap_or_default();
        let created_at = created.created_at.map(|at| at.secs()).unwrap_or_default();

        let answered = emulator
            .update_configuration(&UpdateProxyConfigurationInput {
                proxy_identifier: arn.clone(),
                configuration_file: rewrite.file.map(|bytes| ConfigurationFile {
                    configuration_bytes: bytes.to_vec(),
                }),
                configuration_archive: rewrite.archive.map(|bytes| ConfigurationArchive {
                    configuration_bytes: bytes.to_vec(),
                }),
                reset_configuration_archive: rewrite.reset_archive.then_some(true),
                customer_kms_key_arn: Some(KMS_KEY_ARN.to_string()),
                reset_customer_kms_key_arn: None,
            })
            .await;
        let updated = answered.output::<UpdateProxyConfigurationOutput>(case);

        // The update reports the metadata of the proxy AFTER it, and names an update id of
        // the modelled form.
        let update_id = updated.update_id.clone().unwrap_or_default();
        assert!(
            !update_id.is_empty()
                && update_id.len() <= 64
                && update_id
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || character == '-'),
            "case {case:?}: expected an update id of the modelled form, got {update_id:?}"
        );
        assert_eq!(
            updated.customer_kms_key_arn.clone(),
            Some(KMS_KEY_ARN.to_string()),
            "case {case:?}: the key the request set is the one reported, got {:?}",
            updated.customer_kms_key_arn
        );

        let expected_hashes = (
            rewrite.expect_file.map(sha256_hex),
            rewrite.expect_archive.map(sha256_hex),
        );
        assert_eq!(
            (
                updated.configuration_metadata.config_file_hash.clone(),
                updated.configuration_metadata.config_archive_hash.clone(),
            ),
            expected_hashes.clone(),
            "case {case:?}: expected the SHA-256 of the bytes the proxy now holds, got {:?}",
            updated.configuration_metadata
        );

        // Every read serves those same bytes and that same metadata.
        let contents = emulator
            .configuration_contents(&arn)
            .await
            .output::<GetProxyConfigurationContentsOutput>(case);
        assert_eq!(
            (
                contents.configuration_file_contents.clone(),
                contents.configuration_archive_contents.clone(),
            ),
            (
                rewrite.expect_file.map(<[u8]>::to_vec),
                rewrite.expect_archive.map(<[u8]>::to_vec),
            ),
            "case {case:?}: expected the last-stored bytes"
        );
        let read = emulator.get(&arn).await.output::<GetProxyOutput>(case);
        let metadata = read.configuration_metadata.clone().unwrap_or_default();
        assert_eq!(
            (
                metadata.config_file_hash.clone(),
                metadata.config_archive_hash.clone(),
            ),
            expected_hashes,
            "case {case:?}: GetProxy must report the hash of the bytes the reads serve, got \
             {metadata:?}"
        );
        assert_eq!(
            metadata.config_file_last_updated_at.is_some(),
            rewrite.expect_file.is_some(),
            "case {case:?}: the file half is dated exactly when it exists, got {metadata:?}"
        );
        assert_eq!(
            metadata.config_archive_last_updated_at.is_some(),
            rewrite.expect_archive.is_some(),
            "case {case:?}: the archive half is dated exactly when it exists, got {metadata:?}"
        );
        for (member, instant) in [
            (
                "configFileLastUpdatedAt",
                metadata.config_file_last_updated_at,
            ),
            (
                "configArchiveLastUpdatedAt",
                metadata.config_archive_last_updated_at,
            ),
        ] {
            let Some(instant) = instant else {
                continue;
            };
            assert!(
                instant.secs() >= created_at,
                "case {case:?}: {member} must date the storing of the bytes it covers, which \
                 is not before the proxy was created ({created_at}), got {}",
                instant.secs()
            );
        }
        assert_eq!(
            read.customer_kms_key_arn.clone(),
            Some(KMS_KEY_ARN.to_string()),
            "case {case:?}: GetProxy must report the key the update set, got {:?}",
            read.customer_kms_key_arn
        );
    }
}

/// RULE: a configuration rewrite that only RESETS the customer managed key leaves the proxy
/// on the default service-owned key, which every read reports by leaving the member absent.
#[tokio::test]
async fn resetting_the_customer_managed_key_leaves_the_proxy_on_the_service_owned_key() {
    let emulator = Emulator::new();
    let subnets = emulator.account_subnets();
    let placed: Vec<String> = subnets.iter().take(1).cloned().collect();
    let mut input = create_input(
        "keyed-proxy",
        &placed,
        &["sg-0123456789abcdef0"],
        ("internal", "off"),
        Some(b"listeners: []"),
        None,
    );
    input.customer_kms_key_arn = Some(KMS_KEY_ARN.to_string());
    let created = emulator
        .create(&input)
        .await
        .output::<CreateProxyOutput>("a keyed create");
    let arn = created.arn.clone().unwrap_or_default();
    assert_eq!(
        created.customer_kms_key_arn.clone(),
        Some(KMS_KEY_ARN.to_string()),
        "case \"a keyed create\": the create reports the key it stored, got {:?}",
        created.customer_kms_key_arn
    );

    let updated = emulator
        .update_configuration(&UpdateProxyConfigurationInput {
            proxy_identifier: arn.clone(),
            reset_customer_kms_key_arn: Some(true),
            ..Default::default()
        })
        .await
        .output::<UpdateProxyConfigurationOutput>("a key reset");
    assert_eq!(
        updated.customer_kms_key_arn, None,
        "case \"a key reset\": expected no key reported once the proxy uses the \
         service-owned one, got {:?}",
        updated.customer_kms_key_arn
    );
    let read = emulator
        .get(&arn)
        .await
        .output::<GetProxyOutput>("a read after the key reset");
    assert_eq!(
        read.customer_kms_key_arn, None,
        "case \"a read after the key reset\": expected no key, got {:?}",
        read.customer_kms_key_arn
    );
}

/// RULE: `UpdateProxyNetworkConfiguration` replaces the subnets and the security groups the
/// request names, resolving new subnets against the account's network, and leaves the half
/// the request omits as it was, and `GetProxy` reports the result.
///
/// The rows span what one call may replace: the security groups, the subnets, or both.
#[tokio::test]
async fn a_network_update_is_what_every_later_read_reports() {
    /// One update: what the request names, and what the proxy is placed in after it.
    struct Row {
        case: &'static str,
        subnets: Option<usize>,
        security_groups: Option<&'static [&'static str]>,
    }

    let rows: &[Row] = &[
        Row {
            case: "the security groups alone",
            subnets: None,
            security_groups: Some(&["sg-00000000000000099"]),
        },
        Row {
            case: "the subnets alone",
            subnets: Some(2),
            security_groups: None,
        },
        Row {
            case: "both halves at once",
            subnets: Some(3),
            security_groups: Some(&["sg-0000000000000009e", "sg-0000000000000009f"]),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let subnets = emulator.account_subnets();
        let placed: Vec<String> = subnets.iter().take(1).cloned().collect();
        let created = emulator
            .create(&create_input(
                &format!("moved-{index}"),
                &placed,
                &["sg-0123456789abcdef0"],
                ("internal", "off"),
                Some(b"listeners: []"),
                None,
            ))
            .await
            .output::<CreateProxyOutput>(case);
        let arn = created.arn.clone().unwrap_or_default();

        let requested_subnets: Option<Vec<String>> = row
            .subnets
            .map(|count| subnets.iter().take(count).cloned().collect());
        let answered = emulator
            .update_network(&UpdateProxyNetworkConfigurationInput {
                proxy_identifier: arn.clone(),
                vpc_configuration: UpdateProxyVpcConfiguration {
                    subnets: requested_subnets.as_ref().map(|ids| {
                        ids.iter()
                            .map(|subnet_id| SubnetDetails {
                                subnet_id: subnet_id.clone(),
                            })
                            .collect()
                    }),
                    security_groups: row.security_groups.map(|groups| {
                        groups
                            .iter()
                            .map(|security_group_id| SecurityGroupDetails {
                                security_group_id: (*security_group_id).to_string(),
                            })
                            .collect()
                    }),
                },
            })
            .await;
        let updated = answered.output::<UpdateProxyNetworkConfigurationOutput>(case);

        // What the proxy is placed in afterwards: the halves the request named, replaced;
        // the half it omitted, as the create left it.
        let expected_groups: Vec<String> = match row.security_groups {
            Some(groups) => groups.iter().map(|id| (*id).to_string()).collect(),
            None => vec!["sg-0123456789abcdef0".to_string()],
        };
        let expected_subnets: Vec<String> = requested_subnets.clone().unwrap_or(placed.clone());

        for (source, network) in [
            ("the update", updated.network_configuration.clone()),
            (
                "GetProxy",
                emulator
                    .get(&arn)
                    .await
                    .output::<GetProxyOutput>(case)
                    .network_configuration
                    .clone(),
            ),
        ] {
            let vpc = network
                .unwrap_or_else(|| panic!("case {case:?}: {source} reports a network"))
                .vpc_configuration;
            assert_eq!(
                vpc.security_groups
                    .iter()
                    .map(|group| group.security_group_id.clone())
                    .collect::<Vec<String>>(),
                expected_groups,
                "case {case:?}: {source} must report the security groups the proxy now has"
            );
            assert_eq!(
                vpc.availability_zones
                    .iter()
                    .map(|zone| zone.subnet_id.clone())
                    .collect::<Vec<String>>(),
                expected_subnets,
                "case {case:?}: {source} must report the subnets the proxy is now placed in"
            );
            assert!(
                vpc.availability_zones
                    .iter()
                    .all(|zone| !zone.zone_id.is_empty()),
                "case {case:?}: {source} must report the zone EC2 holds each subnet in, got \
                 {:?}",
                vpc.availability_zones
            );
        }
    }
}

/// RULE: a network update naming a subnet the account holds none of is refused with the
/// sentence the owner of subnets worded, and the proxy keeps the placement it had.
#[tokio::test]
async fn a_network_update_naming_an_unheld_subnet_is_refused_and_changes_nothing() {
    let emulator = Emulator::new();
    let created = create_proxy(&emulator, "an unheld subnet", "unmoved-proxy").await;
    let arn = created.arn.clone().unwrap_or_default();
    let before = format!("{:?}", created.network_configuration);

    let answered = emulator
        .update_network(&UpdateProxyNetworkConfigurationInput {
            proxy_identifier: arn.clone(),
            vpc_configuration: UpdateProxyVpcConfiguration {
                subnets: Some(vec![SubnetDetails {
                    subnet_id: "subnet-0000000000000dead".to_string(),
                }]),
                security_groups: None,
            },
        })
        .await;
    assert_eq!(
        answered.status,
        400,
        "case \"an unheld subnet\": expected HTTP 400, got {} with body {}",
        answered.status,
        answered.render()
    );
    assert!(
        answered.mentions("subnet-0000000000000dead"),
        "case \"an unheld subnet\": the refusal names the id nothing was held for, got {}",
        answered.render()
    );
    let read = emulator
        .get(&arn)
        .await
        .output::<GetProxyOutput>("an unheld subnet");
    assert_eq!(
        format!("{:?}", read.network_configuration),
        before,
        "case \"an unheld subnet\": a refused update leaves the placement as it was"
    );
}

/// RULE: a request that asks for no change at all, or that both sets and resets one member,
/// is refused as a `ValidationException` rather than acted on.
#[tokio::test]
async fn a_contradictory_or_empty_update_is_refused() {
    let emulator = Emulator::new();
    let created = create_proxy(&emulator, "a refused update", "refused-proxy").await;
    let arn = created.arn.clone().unwrap_or_default();

    let rows: Vec<(&str, UpdateProxyConfigurationInput, &str)> = vec![
        (
            "a configuration update naming nothing",
            UpdateProxyConfigurationInput {
                proxy_identifier: arn.clone(),
                ..Default::default()
            },
            "Member must specify configurationFile",
        ),
        (
            "an archive both set and reset",
            UpdateProxyConfigurationInput {
                proxy_identifier: arn.clone(),
                configuration_archive: Some(ConfigurationArchive {
                    configuration_bytes: b"PK\x03\x04".to_vec(),
                }),
                reset_configuration_archive: Some(true),
                ..Default::default()
            },
            "Value at 'configurationArchive'",
        ),
        (
            "a key both set and reset",
            UpdateProxyConfigurationInput {
                proxy_identifier: arn.clone(),
                customer_kms_key_arn: Some(KMS_KEY_ARN.to_string()),
                reset_customer_kms_key_arn: Some(true),
                ..Default::default()
            },
            "Value at 'customerKmsKeyArn'",
        ),
    ];
    for (case, input, expected) in rows {
        assert_refusal(
            case,
            &emulator.update_configuration(&input).await,
            400,
            "ValidationException",
            expected,
        );
    }

    assert_refusal(
        "a network update naming neither half",
        &emulator
            .update_network(&UpdateProxyNetworkConfigurationInput {
                proxy_identifier: arn.clone(),
                vpc_configuration: UpdateProxyVpcConfiguration::default(),
            })
            .await,
        400,
        "ValidationException",
        "Member must specify subnets, securityGroups, or both",
    );

    // Nothing of the proxy moved.
    let read = emulator
        .get(&arn)
        .await
        .output::<GetProxyOutput>("a refused update");
    assert_eq!(
        format!("{:?}", read.configuration_metadata),
        format!("{:?}", created.configuration_metadata),
        "case \"a refused update\": a refused update leaves the configuration as it was"
    );
}

/// RULE: every operation that resolves a `proxyIdentifier` the account holds no proxy for is
/// refused 404 `ResourceNotFoundException` with ONE wording: the fixed text `Proxy not
/// found: ` and the identifier the request named.
#[tokio::test]
async fn an_unknown_proxy_is_refused_with_one_not_found_wording() {
    let emulator = Emulator::new();
    // A proxy of the account, so the refusals below are about the identifier rather than
    // about an empty store.
    create_proxy(&emulator, "a held proxy", "held-proxy").await;

    // Identifiers of the modelled form (`ProxyIdentifier`'s pattern) that name no proxy:
    // one never created, and one whose name a proxy of the account does carry.
    let unknown = [
        format!(
            "arn:aws:elasticloadbalancing:{REGION}:{}:proxy/absent-proxy:0123456789abcdef",
            engine::EMULATOR_ACCOUNT_ID
        ),
        format!(
            "arn:aws:elasticloadbalancing:{REGION}:{}:proxy/held-proxy:ffffffffffffffff",
            engine::EMULATOR_ACCOUNT_ID
        ),
    ];

    for identifier in &unknown {
        let expected = format!("Proxy not found: {identifier}");
        assert_eq!(
            state::proxy_not_found_message(identifier),
            expected,
            "the one wording is built from the identifier the request named"
        );

        assert_refusal(
            "GetProxy",
            &emulator.get(identifier).await,
            404,
            "ResourceNotFoundException",
            &expected,
        );
        assert_refusal(
            "GetProxyConfigurationContents",
            &emulator.configuration_contents(identifier).await,
            404,
            "ResourceNotFoundException",
            &expected,
        );
        assert_refusal(
            "UpdateProxyConfiguration",
            &emulator
                .update_configuration(&UpdateProxyConfigurationInput {
                    proxy_identifier: identifier.clone(),
                    configuration_file: Some(ConfigurationFile {
                        configuration_bytes: b"listeners: []".to_vec(),
                    }),
                    ..Default::default()
                })
                .await,
            404,
            "ResourceNotFoundException",
            &expected,
        );
        assert_refusal(
            "UpdateProxyNetworkConfiguration",
            &emulator
                .update_network(&UpdateProxyNetworkConfigurationInput {
                    proxy_identifier: identifier.clone(),
                    vpc_configuration: UpdateProxyVpcConfiguration {
                        subnets: None,
                        security_groups: Some(vec![SecurityGroupDetails {
                            security_group_id: "sg-0123456789abcdef0".to_string(),
                        }]),
                    },
                })
                .await,
            404,
            "ResourceNotFoundException",
            &expected,
        );
    }
}
