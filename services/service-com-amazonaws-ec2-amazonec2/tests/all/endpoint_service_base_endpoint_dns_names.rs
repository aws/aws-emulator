// SPDX-License-Identifier: CC0-1.0

//! "The DNS names for the service" (`ServiceDetail$BaseEndpointDnsNames`, xmlName
//! `baseEndpointDnsNameSet`) of the endpoint services Amazon Web Services offers in a Region, as
//! `DescribeVpcEndpointServices` reports them — driven over the wire the service speaks
//! (`ec2Query`, an `application/x-www-form-urlencoded` POST answered with XML; README.md /
//! OPERATIONS.md "Wire protocol").
//!
//! The rule: a base endpoint DNS name is the PUBLISHED name the endpoint-specific names of an
//! endpoint to the service extend, so it follows the way that service is reached — an INTERFACE
//! endpoint service is reached through PrivateLink, whose names sit in the Region's PrivateLink
//! domain (`<service-host>.<region>.vpce.<partition-dns-suffix>`), and a GATEWAY endpoint service
//! is reached through the service's own prefix list in a route table, which leaves the service's
//! own endpoint under the partition's DNS suffix as the one name there is for it. The
//! `<service-host>` is the host form of the service name's label (its dotted components in
//! reverse order), never the possibly-wildcard host of the service's default public name, which
//! is a different member (`ServiceDetail$PrivateDnsName`).
//!
//! Every row is a distinct input along what that rule generalises over: how many components the
//! label has, which published name family it belongs to (`com.amazonaws`, `aws.api` with a global
//! scope, `api.aws`), whether the service's default public name is its label's host form, how
//! many endpoint types the name is published under and which, and which partition the asking
//! Region belongs to.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::indexed;
use super::wire::{Param, child, child_text, document, set_items};

/// The action every call below drives.
const ACTION: &str = "DescribeVpcEndpointServices";

/// The `ServiceType` member an interface endpoint service reports.
const INTERFACE: &str = "Interface";

/// The `ServiceType` member a gateway endpoint service reports.
const GATEWAY: &str = "Gateway";

/// The label Amazon Web Services publishes the PrivateLink endpoint names of a Region under,
/// between the Region's own label and the DNS suffix of its partition — the `vpce` of
/// `<service>.<region>.vpce.amazonaws.com`. Written out here, independently of the code that
/// builds the reported name.
const PRIVATE_LINK_LABEL: &str = "vpce";

/// One row: an endpoint service of the published catalogue and the host its name names.
struct Row {
    case: &'static str,
    /// The service's whole name, with `{region}` standing for the Region the call asks about —
    /// a service answered from one global estate carries its own scope instead.
    service_name: &'static str,
    /// The HOST form of the service's label: its dotted components in reverse order, since an
    /// endpoint service name is the reverse-domain spelling of the host the service answers on
    /// (`com.amazonaws.<region>.ecr.dkr` is reached at `dkr.ecr.<region>.amazonaws.com`).
    /// Written out here, independently of the code that derives it.
    dns_host: &'static str,
    /// The endpoint types the name is published under, in the order the report carries them.
    types: &'static [&'static str],
}

/// The rows, none of them a service the recordings this suite's rule came from named: a
/// one-component label, a dotted label (so the reversal is visible), a label whose default public
/// name is NOT its own host form (Amazon Kinesis Data Streams answers
/// `com.amazonaws.<region>.kinesis-streams` on `kinesis.<region>.amazonaws.com`), the one label
/// reachable through BOTH kinds of endpoint — whose default public names are wildcard hosts — a
/// gateway-only label, a service of the `aws.api` family answered from one global estate, and one
/// of the `api.aws` family.
const ROWS: [Row; 7] = [
    Row {
        case: "a one-component label",
        service_name: "com.amazonaws.{region}.logs",
        dns_host: "logs",
        types: &[INTERFACE],
    },
    Row {
        case: "the Docker registry label, reversed",
        service_name: "com.amazonaws.{region}.ecr.dkr",
        dns_host: "dkr.ecr",
        types: &[INTERFACE],
    },
    Row {
        case: "a label whose default public name is another host",
        service_name: "com.amazonaws.{region}.kinesis-streams",
        dns_host: "kinesis-streams",
        types: &[INTERFACE],
    },
    Row {
        case: "the one label reachable through either kind of endpoint",
        service_name: "com.amazonaws.{region}.s3",
        dns_host: "s3",
        types: &[GATEWAY, INTERFACE],
    },
    Row {
        case: "a gateway-only label",
        service_name: "com.amazonaws.{region}.dynamodb",
        dns_host: "dynamodb",
        types: &[GATEWAY],
    },
    Row {
        case: "a service of the aws.api family, answered from one global estate",
        service_name: "aws.api.global.codecatalyst",
        dns_host: "codecatalyst",
        types: &[INTERFACE],
    },
    Row {
        case: "a service of the api.aws family",
        service_name: "api.aws.{region}.cassandra-streams",
        dns_host: "cassandra-streams",
        types: &[INTERFACE],
    },
];

/// The Regions the table is driven in, each with the DNS suffix its PARTITION publishes its
/// endpoints under — the `dnsSuffix` of that partition in the AWS SDK partition metadata
/// (`endpoints.json`): `aws` and `aws-us-gov` `amazonaws.com`, `aws-cn` `amazonaws.com.cn`. Two
/// commercial Regions of different naming, one of AWS China and one of GovCloud, so neither the
/// Region nor the partition is fixed.
const REGIONS: [(&str, &str); 4] = [
    ("us-west-2", "amazonaws.com"),
    ("eu-central-1", "amazonaws.com"),
    ("cn-north-1", "amazonaws.com.cn"),
    ("us-gov-west-1", "amazonaws.com"),
];

/// This row's service name as the Region `region` carries it.
fn service_name(row: &Row, region: &str) -> String {
    row.service_name.replace("{region}", region)
}

/// Every reported endpoint service as the pair this suite is about: the `ServiceType` members it
/// reports, and its `baseEndpointDnsNameSet` entries — read through the XML parser so one set's
/// items are never read as another's.
fn reported(case: &str, body: &str) -> Vec<(Vec<String>, Vec<String>)> {
    let parsed = document(case, body);
    let Some(set) = child(parsed.root_element(), "serviceDetailSet") else {
        return Vec::new();
    };
    set.children()
        .filter(|node| node.is_element() && node.tag_name().name() == "item")
        .map(|item| {
            let types = set_items(item, "serviceType")
                .into_iter()
                .filter_map(|entry| child_text(entry, "serviceType"))
                .collect();
            let base_names = set_items(item, "baseEndpointDnsNameSet")
                .into_iter()
                .map(|entry| entry.text().unwrap_or_default().to_string())
                .collect();
            (types, base_names)
        })
        .collect()
}

/// One `DescribeVpcEndpointServices` call signed for `region` that has to succeed, and the body it
/// answered.
async fn ok(case: &str, router: &MultiServiceRouter, region: &str, params: &[Param]) -> String {
    let (status, body) = super::ec2_query::call(router, region, ACTION, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    body
}

/// The base endpoint DNS name of each endpoint service published under one name is the name the
/// way it is reached carries, in the Region's own partition.
#[tokio::test]
async fn a_base_endpoint_dns_name_is_the_published_name_of_the_way_the_service_is_reached() {
    let router = super::ec2_query::emulator().0;

    for (region, dns_suffix) in REGIONS {
        for row in &ROWS {
            let name = service_name(row, region);
            let case = format!("{} ({name} asked about in {region})", row.case);
            let body = ok(&case, &router, region, &indexed("ServiceName", &[&name])).await;
            let services = reported(&case, &body);
            // An endpoint service is one (name, endpoint type) pair, so a label reachable both
            // ways carries one row for each.
            assert_eq!(
                services.len(),
                row.types.len(),
                "case {case:?}: expected one endpoint service per type {:?}, got {services:?}",
                row.types
            );
            for ((types, base_names), endpoint_type) in services.iter().zip(row.types) {
                let case = format!("{case} ({endpoint_type})");
                assert_eq!(
                    types.as_slice(),
                    [(*endpoint_type).to_string()].as_slice(),
                    "case {case:?}: a row reports the one type it is reached through, got \
                     {types:?}"
                );
                // The one name the way this endpoint service is reached publishes: the Region's
                // PrivateLink domain for an interface endpoint, and the service's own endpoint
                // under the partition's suffix for a gateway one.
                let expected = if *endpoint_type == INTERFACE {
                    vec![format!(
                        "{host}.{region}.{PRIVATE_LINK_LABEL}.{dns_suffix}",
                        host = row.dns_host
                    )]
                } else {
                    vec![format!("{host}.{region}.{dns_suffix}", host = row.dns_host)]
                };
                assert_eq!(
                    base_names, &expected,
                    "case {case:?}: expected the base endpoint DNS names {expected:?}, got \
                     {base_names:?}"
                );
            }
        }
    }
}

/// The services whose FIPS 140 endpoint Amazon Web Services publishes as an endpoint service of
/// its own, by the two labels each is published under — the plain API and the FIPS one, whose own
/// label already names that endpoint.
const FIPS_SIBLINGS: [(&str, &str); 3] = [
    ("kms", "kms-fips"),
    ("elasticfilesystem", "elasticfilesystem-fips"),
    ("healthlake", "healthlake-fips"),
];

/// A query naming a service AND the FIPS endpoint published beside it reports one row for each,
/// in name order, each carrying the base endpoint DNS name of its own label.
#[tokio::test]
async fn a_query_naming_a_service_and_its_fips_endpoint_reports_a_row_for_each() {
    let router = super::ec2_query::emulator().0;
    let (region, dns_suffix) = REGIONS[0];

    for (plain, fips) in FIPS_SIBLINGS {
        let names = [
            format!("com.amazonaws.{region}.{plain}"),
            format!("com.amazonaws.{region}.{fips}"),
        ];
        let case = format!("{plain} and {fips} named together in {region}");
        let asked: Vec<&str> = names.iter().map(String::as_str).collect();
        let body = ok(&case, &router, region, &indexed("ServiceName", &asked)).await;
        let services = reported(&case, &body);
        // Each name carries one interface endpoint service, so the query reports two rows —
        // in the order the catalogue walks, which is by name.
        let expected: Vec<Vec<String>> = [plain, fips]
            .iter()
            .map(|label| vec![format!("{label}.{region}.{PRIVATE_LINK_LABEL}.{dns_suffix}")])
            .collect();
        let reported_base_names: Vec<Vec<String>> = services
            .iter()
            .map(|(_, base_names)| base_names.clone())
            .collect();
        assert_eq!(
            reported_base_names, expected,
            "case {case:?}: expected one row per name with the base endpoint DNS names \
             {expected:?}, got {reported_base_names:?}"
        );
    }
}

/// Every name the whole catalogue of a Region reports is a published PrivateLink or service
/// endpoint name of that Region's partition — a page of the catalogue rather than a name-scoped
/// query, so nothing of the rule above rests on the request naming the service.
#[tokio::test]
async fn every_catalogued_base_endpoint_dns_name_is_a_published_name_of_the_partition() {
    let router = super::ec2_query::emulator().0;

    for (region, dns_suffix) in REGIONS {
        let case = format!("the catalogue of {region}");
        let private_link = format!(".{region}.{PRIVATE_LINK_LABEL}.{dns_suffix}");
        let service_endpoint = format!(".{region}.{dns_suffix}");
        let mut seen = 0usize;
        for (types, base_names) in reported(&case, &ok(&case, &router, region, &[]).await) {
            for base_name in &base_names {
                seen += 1;
                let expected_suffix = if types.iter().any(|named| named == INTERFACE) {
                    &private_link
                } else {
                    &service_endpoint
                };
                assert!(
                    base_name.ends_with(expected_suffix.as_str()),
                    "case {case:?}: expected a {types:?} service's base endpoint DNS name under \
                     {expected_suffix:?}, got {base_name:?}"
                );
                // A label of the name, not an empty one: the host form of the service's own
                // label sits ahead of the suffix.
                assert!(
                    base_name.len() > expected_suffix.len(),
                    "case {case:?}: expected a service host ahead of {expected_suffix:?}, got \
                     {base_name:?}"
                );
            }
        }
        assert!(
            seen > 1,
            "case {case:?}: expected the catalogue to report base endpoint DNS names, got {seen}"
        );
    }
}
