// SPDX-License-Identifier: CC0-1.0

//! The endpoint services a Region's catalogue holds for the services Amazon Web Services
//! publishes, and the TERMS on which a consumer's connection to one of them is admitted —
//! driven over the wire this service speaks (`ec2Query`, an
//! `application/x-www-form-urlencoded` POST answered with XML; README.md / OPERATIONS.md
//! "Wire protocol").
//!
//! THE RULE: the catalogue holds ONE ENTRY PER ENDPOINT SERVICE Amazon Web Services publishes
//! in a Region — whichever name family the service is published under (`com.amazonaws`,
//! `aws.api`, `api.aws`), a FIPS endpoint of a service and a second plane of one being endpoint
//! services of their own — so a request naming any published service answers that service's
//! own row rather than nothing, and each row carries the facts the catalogue records for THAT
//! service, among them "whether VPC endpoint connection requests to the service must be
//! accepted by the service owner" (`ServiceDetail$AcceptanceRequired`). An endpoint created to
//! a service reported that way waits for that acceptance (`pendingAcceptance`) instead of
//! coming into service, so the read path and the create path cannot disagree about the terms.
//!
//! The rows span what the rule generalises over: both of the name families Amazon Web Services
//! publishes under here, a plain label and two DOTTED ones (whose host form reverses them), a
//! FIPS endpoint service beside the plain service of its family, a service whose connections
//! must be accepted and services whose connections need no acceptance, and Regions with four
//! and with three zones.
//!
//! Each label's source is the Amazon Web Services PrivateLink User Guide's list of the services
//! that integrate with PrivateLink, which gives each service's endpoint service name beside the
//! private DNS name it answers on; the Amazon MSK Kafka API's acceptance term is the one a
//! recorded `DescribeVpcEndpointServices` reports for that service.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, emulator, indexed};
use super::published_endpoint_service_zones_and_private_dns::zones_of_region;
use super::wire::{self, param};

/// The read path this suite drives.
const ACTION: &str = "DescribeVpcEndpointServices";

/// The `State` a created endpoint sits in while it waits for the owner of the service it was
/// created to (`VpcEndpoint$State`).
const PENDING_ACCEPTANCE: &str = "pendingAcceptance";

/// The `State` an interface endpoint whose network interfaces are still being provisioned sits
/// in — where an endpoint to a service that needs no acceptance starts.
const PENDING: &str = "pending";

/// One row: a published endpoint service, the Region to describe it in, the default public DNS
/// name it publishes, and whether a connection to it has to be accepted.
struct Row {
    case: &'static str,
    region: &'static str,
    service_name: &'static str,
    private_dns_name: &'static str,
    acceptance_required: bool,
}

const ROWS: &[Row] = &[
    Row {
        // The Apache Kafka API of Amazon MSK, published under the `aws.api` name family: a
        // connection to a cluster's API is admitted only once the operator of that estate has
        // accepted the request.
        case: "a service whose connections must be accepted",
        region: "us-west-2",
        service_name: "aws.api.us-west-2.kafka-api",
        private_dns_name: "kafka-api.us-west-2.api.aws",
        acceptance_required: true,
    },
    Row {
        // The FIPS endpoint of that same API, an endpoint service of its own, described in a
        // three-zone Region.
        case: "the FIPS endpoint of that service",
        region: "eu-west-1",
        service_name: "aws.api.eu-west-1.kafka-api-fips",
        private_dns_name: "kafka-api-fips.eu-west-1.api.aws",
        acceptance_required: true,
    },
    Row {
        // Amazon MSK Connect, published beside the cluster API's own `kafka` label and taking
        // the endpoints consumers create to it without anyone accepting them.
        case: "a service of the same product needing no acceptance",
        region: "us-west-2",
        service_name: "com.amazonaws.us-west-2.kafkaconnect",
        private_dns_name: "kafkaconnect.us-west-2.amazonaws.com",
        acceptance_required: false,
    },
    Row {
        // The Amazon CloudWatch Observability Access Manager.
        case: "the observability access manager",
        region: "us-west-2",
        service_name: "com.amazonaws.us-west-2.oam",
        private_dns_name: "oam.us-west-2.amazonaws.com",
        acceptance_required: false,
    },
    Row {
        case: "the observability administration API",
        region: "eu-west-1",
        service_name: "com.amazonaws.eu-west-1.observabilityadmin",
        private_dns_name: "observabilityadmin.eu-west-1.amazonaws.com",
        acceptance_required: false,
    },
    Row {
        // Amazon OpenSearch Service, reached under the `es` label its API is reached by.
        case: "a search service",
        region: "us-west-2",
        service_name: "com.amazonaws.us-west-2.es",
        private_dns_name: "es.us-west-2.amazonaws.com",
        acceptance_required: false,
    },
    Row {
        case: "its serverless sibling",
        region: "eu-west-1",
        service_name: "com.amazonaws.eu-west-1.aoss",
        private_dns_name: "aoss.eu-west-1.amazonaws.com",
        acceptance_required: false,
    },
    Row {
        case: "its ingestion sibling",
        region: "us-west-2",
        service_name: "com.amazonaws.us-west-2.osis",
        private_dns_name: "osis.us-west-2.amazonaws.com",
        acceptance_required: false,
    },
    Row {
        // The synchronous execution endpoint of AWS Step Functions, published beside the
        // `states` one of the API.
        case: "a second endpoint of one API",
        region: "us-west-2",
        service_name: "com.amazonaws.us-west-2.sync-states",
        private_dns_name: "sync-states.us-west-2.amazonaws.com",
        acceptance_required: false,
    },
    Row {
        // A DOTTED label: the server plane of AWS Transfer Family, whose host form reverses it.
        case: "a dotted label whose host form reverses it",
        region: "us-west-2",
        service_name: "com.amazonaws.us-west-2.transfer.server",
        private_dns_name: "server.transfer.us-west-2.amazonaws.com",
        acceptance_required: false,
    },
    Row {
        // Another dotted label, beside the AWS IoT Core data plane's own.
        case: "the credential provider of a device fleet",
        region: "eu-west-1",
        service_name: "com.amazonaws.eu-west-1.iot.credentials",
        private_dns_name: "credentials.iot.eu-west-1.amazonaws.com",
        acceptance_required: false,
    },
    Row {
        // A FIPS endpoint published beside a plain service of the `com.amazonaws` family.
        case: "a FIPS endpoint of a file system service",
        region: "us-west-2",
        service_name: "com.amazonaws.us-west-2.elasticfilesystem-fips",
        private_dns_name: "elasticfilesystem-fips.us-west-2.amazonaws.com",
        acceptance_required: false,
    },
    Row {
        case: "a backup gateway",
        region: "eu-west-1",
        service_name: "com.amazonaws.eu-west-1.backup-gateway",
        private_dns_name: "backup-gateway.eu-west-1.amazonaws.com",
        acceptance_required: false,
    },
    Row {
        case: "credentials for a workload outside Amazon Web Services",
        region: "us-west-2",
        service_name: "com.amazonaws.us-west-2.rolesanywhere",
        private_dns_name: "rolesanywhere.us-west-2.amazonaws.com",
        acceptance_required: false,
    },
    Row {
        // A label no issue cited, which the catalogue held before: the default term is that
        // nothing has to accept a connection.
        case: "a long-standing service of the catalogue",
        region: "us-west-2",
        service_name: "com.amazonaws.us-west-2.monitoring",
        private_dns_name: "monitoring.us-west-2.amazonaws.com",
        acceptance_required: false,
    },
];

/// The one `serviceDetailSet` item `DescribeVpcEndpointServices` answers for exactly one service
/// name, as that call's own 200 body.
async fn described(case: &str, router: &MultiServiceRouter, row: &Row) -> String {
    let (status, body) = call(
        router,
        row.region,
        ACTION,
        &indexed("ServiceName", &[row.service_name]),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 for {}, got {status} with body {body}",
        row.service_name
    );
    body
}

/// The reported endpoint services of a body, as `(serviceName, serviceTypes)`.
fn reported(case: &str, body: &str) -> Vec<(String, Vec<String>)> {
    let document = wire::document(case, body);
    wire::set_items(document.root_element(), "serviceDetailSet")
        .into_iter()
        .map(|item| {
            (
                wire::child_text(item, "serviceName").unwrap_or_default(),
                wire::set_items(item, "serviceType")
                    .into_iter()
                    .filter_map(|entry| wire::child_text(entry, "serviceType"))
                    .collect(),
            )
        })
        .collect()
}

/// One scalar member of the one reported endpoint service of a body.
fn member_of(case: &str, body: &str, name: &str) -> Option<String> {
    let document = wire::document(case, body);
    let detail = document
        .descendants()
        .find(|node| node.is_element() && wire::child(*node, "serviceName").is_some())
        .unwrap_or_else(|| panic!("case {case:?}: no reported endpoint service in {body}"));
    wire::child_text(detail, name)
}

/// The entries of the `set` member of the one reported endpoint service of a body.
fn entries(case: &str, body: &str, set: &str) -> Vec<String> {
    let document = wire::document(case, body);
    let detail = document
        .descendants()
        .find(|node| node.is_element() && wire::child(*node, "serviceName").is_some())
        .unwrap_or_else(|| panic!("case {case:?}: no reported endpoint service in {body}"));
    wire::set_items(detail, set)
        .into_iter()
        .map(|item| item.text().unwrap_or_default().to_string())
        .collect()
}

/// Rule: every published endpoint service is in its Region's catalogue, answered for its own
/// name with the facts the catalogue records for it — including whether a connection to it has
/// to be accepted — rather than with an empty answer or a refusal.
#[tokio::test]
async fn a_published_endpoint_service_answers_its_own_name_with_the_terms_it_is_offered_on() {
    let (router, _engine) = emulator();

    for row in ROWS {
        let case = format!("{} ({})", row.case, row.service_name);
        let body = described(&case, &router, row).await;

        let details = reported(&case, &body);
        assert_eq!(
            details.len(),
            1,
            "case {case:?}: expected exactly the named endpoint service, got {details:?}"
        );
        let (reported_name, types) = &details[0];
        assert_eq!(
            reported_name, row.service_name,
            "case {case:?}: the report echoes the requested name, got {reported_name:?}"
        );
        assert_eq!(
            types,
            &vec!["Interface".to_string()],
            "case {case:?}: expected an Interface endpoint service, got {types:?}"
        );

        let acceptance = member_of(&case, &body, "acceptanceRequired");
        assert_eq!(
            acceptance.as_deref(),
            Some(if row.acceptance_required { "true" } else { "false" }),
            "case {case:?}: expected acceptanceRequired {}, got {acceptance:?}",
            row.acceptance_required
        );

        let private_dns_name = member_of(&case, &body, "privateDnsName");
        assert_eq!(
            private_dns_name.as_deref(),
            Some(row.private_dns_name),
            "case {case:?}: expected privateDnsName {:?}, got {private_dns_name:?}",
            row.private_dns_name
        );
        let published = {
            let document = wire::document(&case, &body);
            let detail = document
                .descendants()
                .find(|node| node.is_element() && wire::child(*node, "serviceName").is_some())
                .unwrap_or_else(|| panic!("case {case:?}: no reported endpoint service"));
            wire::set_items(detail, "privateDnsNameSet")
                .into_iter()
                .filter_map(|item| wire::child_text(item, "privateDnsName"))
                .collect::<Vec<String>>()
        };
        assert_eq!(
            published.first().map(String::as_str),
            Some(row.private_dns_name),
            "case {case:?}: the names assigned to the service open with the one it publishes, \
             got {published:?}"
        );

        // The service is available in the zones its Region has, and answers on at least one
        // address family: a row that reported neither would name a service nothing could reach.
        let zones = entries(&case, &body, "availabilityZoneSet");
        let expected: Vec<String> = zones_of_region(&case, &router, row.region)
            .await
            .into_iter()
            .map(|(zone_name, _zone_id)| zone_name)
            .collect();
        assert_eq!(
            zones, expected,
            "case {case:?}: expected the Region's zones {expected:?}, got {zones:?}"
        );
        let families = entries(&case, &body, "supportedIpAddressTypeSet");
        assert!(
            families.contains(&"ipv4".to_string()),
            "case {case:?}: expected the address families the service answers on, got {families:?}"
        );

        // `ServiceNames` reports the same selection as `ServiceDetails`.
        let names = {
            let document = wire::document(&case, &body);
            wire::set_items(document.root_element(), "serviceNameSet")
                .into_iter()
                .map(|item| item.text().unwrap_or_default().to_string())
                .collect::<Vec<String>>()
        };
        assert_eq!(
            names,
            vec![row.service_name.to_string()],
            "case {case:?}: the reported names are the reported services, got {names:?}"
        );
    }
}

/// Rule: an endpoint created to a published service whose connections must be accepted waits for
/// that acceptance, and one created to a service that needs none does not — the create reads the
/// term off the same catalogue the describe reports it from.
#[tokio::test]
async fn an_endpoint_to_a_service_that_must_accept_it_waits_for_that_acceptance() {
    let (router, _engine) = emulator();
    let region = "us-west-2";

    let vpc_id = {
        let (status, body) = call(
            &router,
            region,
            "CreateVpc",
            &[param("CidrBlock", "10.70.0.0/16")],
        )
        .await;
        assert_eq!(status, 200, "the network must be created, got {body}");
        element(&body, "vpcId").expect("a created VPC reports its id")
    };
    let subnet_id = {
        let (status, body) = call(
            &router,
            region,
            "CreateSubnet",
            &[
                param("VpcId", &vpc_id),
                param("CidrBlock", "10.70.1.0/24"),
                param("AvailabilityZone", "us-west-2a"),
            ],
        )
        .await;
        assert_eq!(status, 200, "the subnet must be created, got {body}");
        element(&body, "subnetId").expect("a created subnet reports its id")
    };

    // One row per term: the service that has to accept a connection, and one that does not.
    for (case, service_name, waits) in [
        (
            "a service that must accept the connection",
            "aws.api.us-west-2.kafka-api",
            true,
        ),
        (
            "a service that needs no acceptance",
            "com.amazonaws.us-west-2.oam",
            false,
        ),
    ] {
        let (status, body) = call(
            &router,
            region,
            "CreateVpcEndpoint",
            &[
                param("VpcId", &vpc_id),
                param("ServiceName", service_name),
                param("VpcEndpointType", "Interface"),
                param("SubnetId.1", &subnet_id),
                param("PrivateDnsEnabled", "false"),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateVpcEndpoint, got {status} with body \
             {body}"
        );
        let expected_state = if waits { PENDING_ACCEPTANCE } else { PENDING };
        let state = endpoint_state(case, &body);
        assert_eq!(
            state.as_deref(),
            Some(expected_state),
            "case {case:?}: expected the endpoint in {expected_state}, got {state:?} from {body}"
        );
        let endpoint_id = element(&body, "vpcEndpointId")
            .unwrap_or_else(|| panic!("case {case:?}: no endpoint id in {body}"));

        // The stored endpoint carries the same term: an endpoint waiting for an owner stays
        // there, nothing being owed on it, while one that needs no acceptance is never put
        // there — it is in service or on its way there, whenever the read happens.
        let (status, described) = call(
            &router,
            region,
            "DescribeVpcEndpoints",
            &[param("VpcEndpointId.1", &endpoint_id)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the endpoint must read back, got {status} with body {described}"
        );
        let read_state = endpoint_state(case, &described);
        if waits {
            assert_eq!(
                read_state.as_deref(),
                Some(PENDING_ACCEPTANCE),
                "case {case:?}: expected the stored endpoint still waiting, got {read_state:?} \
                 from {described}"
            );
        } else {
            assert!(
                read_state
                    .as_deref()
                    .is_some_and(|state| state != PENDING_ACCEPTANCE),
                "case {case:?}: expected the stored endpoint never to wait for an owner, got \
                 {read_state:?} from {described}"
            );
        }
    }
}

/// The `State` of the one VPC endpoint a body carries, read off the element that has the
/// endpoint's own id so no nested member of the same name is read instead.
fn endpoint_state(case: &str, body: &str) -> Option<String> {
    let document = wire::document(case, body);
    let endpoint = document
        .descendants()
        .find(|node| node.is_element() && wire::child(*node, "vpcEndpointId").is_some())
        .unwrap_or_else(|| panic!("case {case:?}: no VPC endpoint (no <vpcEndpointId>) in {body}"));
    wire::child_text(endpoint, "state")
}
