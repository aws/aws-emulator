// SPDX-License-Identifier: CC0-1.0

//! The `Fn::GetAtt` attributes an `AWS::EC2::VPCEndpoint` a stack declares publishes, read
//! both by another RESOURCE of the same stack and by its outputs, end to end over the
//! awsQuery wire.
//!
//! RULE: a resource type's READ-ONLY attributes are published from what the service that owns
//! the resource reported for it, so every one of them resolves for a resource the stack
//! created; a list-valued attribute is published element by element, in that service's own
//! order, and a composite entry carries the form CloudFormation documents for that attribute.
//! For a VPC endpoint those attributes are its `Id`, its `CreationTimestamp`, its `DnsEntries`
//! — each "a combination of the hosted zone ID and the DNS name", written
//! `<HostedZoneId>:<DnsName>` — and its `NetworkInterfaceIds`, whose backing values are the
//! endpoint record Amazon EC2 answers with (`VpcEndpoint$DnsEntries` -> `DnsEntrySet` of
//! `DnsEntry {DnsName, HostedZoneId}`, "(Interface endpoint) The DNS entries for the
//! endpoint", `VpcEndpoint$NetworkInterfaceIds` and `VpcEndpoint$CreationTimestamp`).
//!
//! Why a client cares: a read of such an attribute from another resource's property is
//! resolved as that resource is created, so an attribute nothing publishes is reported as
//! `Requested attribute <attribute> does not exist in schema for <type>` and fails the whole
//! deployment — the position a private-link template is in, where the record pointed at an
//! interface endpoint takes its value from `Fn::Select(1, Fn::Split(":", Fn::Select(0,
//! Fn::GetAtt(<endpoint>, "DnsEntries"))))`.
//!
//! The rows span what the rule generalises over: how many DNS entries and network interfaces
//! the endpoint has (one subnet and two, which is one zonal entry and two beside the regional
//! one), the template spelling (JSON and YAML with short-form intrinsics), and which
//! expression does the reading (a whole-list `Fn::Join`, an `Fn::Select` of one element, the
//! dotted read of one element, the `Fn::Select`/`Fn::Split` pair a private-link template pulls
//! the DNS name out with, and a plain scalar read). Every value asserted is compared against
//! what Amazon EC2 itself reports for the endpoint, never against a literal of this suite's.
//!
//! The second test is the same rule for a GATEWAY endpoint, which is served through no
//! endpoint network interface: the instant that service created it at is still published.
//!
//! Nothing here waits out a span: each stack is polled to its terminal status.

use smithy_server_runtime::MultiServiceRouter;

use crate::dynamic_references::ssm;
use crate::stack_lifecycle::{
    call, create_stack, ec2, member, router, settled_stack, xml_blocks, xml_text, xml_texts,
};

/// The endpoint service each row's endpoint is created to: a service of Amazon EC2's own
/// published catalogue that answers on an INTERFACE endpoint, in the Region these suites
/// deploy in.
const INTERFACE_SERVICE_NAME: &str = "com.amazonaws.us-east-1.logs";

/// The one each row's GATEWAY endpoint is created to, which is a service answering on a
/// gateway endpoint instead.
const GATEWAY_SERVICE_NAME: &str = "com.amazonaws.us-east-1.s3";

/// One deployment of an interface endpoint whose attributes are read.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: &'static str,
    /// The name of the Systems Manager parameter the stack's own resource writes the DNS name
    /// it pulled out of the endpoint's first DNS entry to.
    parameter: &'static str,
    /// How many subnets the endpoint is placed in, which is how many ZONAL DNS entries it
    /// answers on beside its one regional entry.
    subnets: usize,
}

const ROWS: &[Row] = &[
    Row {
        case: "an interface endpoint in one subnet, read in JSON",
        stack: "vpce-attributes-one-subnet",
        parameter: "/vpce-attributes/one-subnet/dns-name",
        subnets: 1,
        template: r#"{"Resources":{
            "Net":{"Type":"AWS::EC2::VPC","Properties":{"CidrBlock":"10.60.0.0/16"}},
            "TierA":{"Type":"AWS::EC2::Subnet","Properties":{
              "VpcId":{"Ref":"Net"},"CidrBlock":"10.60.1.0/24",
              "AvailabilityZone":"us-east-1a"}},
            "Vpce":{"Type":"AWS::EC2::VPCEndpoint","Properties":{
              "VpcId":{"Ref":"Net"},"ServiceName":"com.amazonaws.us-east-1.logs",
              "VpcEndpointType":"Interface","PrivateDnsEnabled":false,
              "SubnetIds":[{"Ref":"TierA"}]}},
            "ServiceDnsName":{"Type":"AWS::SSM::Parameter","Properties":{
              "Name":"/vpce-attributes/one-subnet/dns-name","Type":"String",
              "Value":{"Fn::Select":[1,{"Fn::Split":[":",
                {"Fn::Select":[0,{"Fn::GetAtt":["Vpce","DnsEntries"]}]}]}]}}}},
          "Outputs":{
            "Entries":{"Value":{"Fn::Join":[",",{"Fn::GetAtt":["Vpce","DnsEntries"]}]}},
            "FirstEntry":{"Value":{"Fn::Select":[0,{"Fn::GetAtt":["Vpce","DnsEntries"]}]}},
            "SecondEntry":{"Value":{"Fn::GetAtt":["Vpce","DnsEntries.1"]}},
            "Interfaces":{"Value":{"Fn::Join":[",",
              {"Fn::GetAtt":["Vpce","NetworkInterfaceIds"]}]}},
            "CreatedAt":{"Value":{"Fn::GetAtt":["Vpce","CreationTimestamp"]}},
            "EndpointId":{"Value":{"Fn::GetAtt":["Vpce","Id"]}}}}"#,
    },
    Row {
        case: "an interface endpoint in two subnets, read in YAML",
        stack: "vpce-attributes-two-subnets",
        parameter: "/vpce-attributes/two-subnets/dns-name",
        subnets: 2,
        template: concat!(
            "Resources:\n",
            "  Net:\n",
            "    Type: AWS::EC2::VPC\n",
            "    Properties:\n",
            "      CidrBlock: 10.61.0.0/16\n",
            "  TierA:\n",
            "    Type: AWS::EC2::Subnet\n",
            "    Properties:\n",
            "      VpcId: !Ref Net\n",
            "      CidrBlock: 10.61.1.0/24\n",
            "      AvailabilityZone: us-east-1a\n",
            "  TierB:\n",
            "    Type: AWS::EC2::Subnet\n",
            "    Properties:\n",
            "      VpcId: !Ref Net\n",
            "      CidrBlock: 10.61.2.0/24\n",
            "      AvailabilityZone: us-east-1b\n",
            "  Vpce:\n",
            "    Type: AWS::EC2::VPCEndpoint\n",
            "    Properties:\n",
            "      VpcId: !Ref Net\n",
            "      ServiceName: com.amazonaws.us-east-1.logs\n",
            "      VpcEndpointType: Interface\n",
            "      PrivateDnsEnabled: false\n",
            "      SubnetIds:\n",
            "        - !Ref TierA\n",
            "        - !Ref TierB\n",
            "  ServiceDnsName:\n",
            "    Type: AWS::SSM::Parameter\n",
            "    Properties:\n",
            "      Name: /vpce-attributes/two-subnets/dns-name\n",
            "      Type: String\n",
            "      Value: !Select [1, !Split [':', !Select [0, !GetAtt Vpce.DnsEntries]]]\n",
            "Outputs:\n",
            "  Entries:\n",
            "    Value: !Join [',', !GetAtt Vpce.DnsEntries]\n",
            "  FirstEntry:\n",
            "    Value: !Select [0, !GetAtt Vpce.DnsEntries]\n",
            "  SecondEntry:\n",
            "    Value: !GetAtt Vpce.DnsEntries.1\n",
            "  Interfaces:\n",
            "    Value: !Join [',', !GetAtt Vpce.NetworkInterfaceIds]\n",
            "  CreatedAt:\n",
            "    Value: !GetAtt Vpce.CreationTimestamp\n",
            "  EndpointId:\n",
            "    Value: !GetAtt Vpce.Id\n",
        ),
    },
];

/// A gateway endpoint, which Amazon EC2 serves through no endpoint network interface and
/// reports no DNS entry for — its `CreationTimestamp` is published all the same.
const GATEWAY_TEMPLATE: &str = concat!(
    "Resources:\n",
    "  Net:\n",
    "    Type: AWS::EC2::VPC\n",
    "    Properties:\n",
    "      CidrBlock: 10.62.0.0/16\n",
    "  Table:\n",
    "    Type: AWS::EC2::RouteTable\n",
    "    Properties:\n",
    "      VpcId: !Ref Net\n",
    "  Vpce:\n",
    "    Type: AWS::EC2::VPCEndpoint\n",
    "    Properties:\n",
    "      VpcId: !Ref Net\n",
    "      ServiceName: com.amazonaws.us-east-1.s3\n",
    "      RouteTableIds:\n",
    "        - !Ref Table\n",
    "Outputs:\n",
    "  CreatedAt:\n",
    "    Value: !GetAtt Vpce.CreationTimestamp\n",
    "  EndpointId:\n",
    "    Value: !GetAtt Vpce.Id\n",
);

/// The `PhysicalResourceId` the stack reports for one of its resources.
async fn physical_id(router: &MultiServiceRouter, stack: &str, logical_id: &str) -> String {
    let (status, body) = call(
        router,
        "DescribeStackResources",
        &[
            member("StackName", stack),
            member("LogicalResourceId", logical_id),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "DescribeStackResources({stack}, {logical_id}) must answer 200, got {status} {body}"
    );
    xml_text(&body, "PhysicalResourceId").unwrap_or_default()
}

/// One output's value, or the empty string where the stack published no such output.
///
/// The key and the value are read as PARALLEL lists and paired, so an output the stack
/// reported with no value is visible as such rather than borrowing the next one's.
fn output(body: &str, key: &str) -> String {
    xml_texts(body, "OutputKey")
        .into_iter()
        .zip(xml_texts(body, "OutputValue"))
        .find(|(name, _)| name == key)
        .map(|(_, value)| value)
        .unwrap_or_default()
}

/// The endpoint record Amazon EC2 holds for `endpoint_id`, as that service reports it.
async fn described_endpoint(
    case: &str,
    router: &MultiServiceRouter,
    endpoint_id: &str,
) -> String {
    let (status, described) = ec2(
        router,
        "DescribeVpcEndpoints",
        &[("VpcEndpointId.1", endpoint_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: Amazon EC2 must report the endpoint {endpoint_id:?} the stack created, \
         got {status} {described}"
    );
    described
}

/// The DNS entries Amazon EC2 reports for the described endpoint, each as the
/// `<HostedZoneId>:<DnsName>` pair CloudFormation publishes one as.
///
/// Read entry by entry out of the record's own `dnsEntrySet`, so a name stays paired with the
/// hosted zone that answers it.
fn reported_dns_entries(described: &str) -> Vec<String> {
    xml_blocks(described, "dnsEntrySet")
        .first()
        .map(|set| {
            xml_blocks(set, "item")
                .iter()
                .filter_map(|entry| {
                    let dns_name = xml_text(entry, "dnsName")?;
                    let hosted_zone_id = xml_text(entry, "hostedZoneId")?;
                    Some(format!("{hosted_zone_id}:{dns_name}"))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The endpoint network interfaces Amazon EC2 reports for the described endpoint, read out of
/// the record's own `networkInterfaceIdSet` so the subnets and security groups of the same
/// record — whose entries are `<item>`s too — are not folded in.
fn reported_network_interfaces(described: &str) -> Vec<String> {
    xml_blocks(described, "networkInterfaceIdSet")
        .first()
        .map(|set| xml_texts(set, "item"))
        .unwrap_or_default()
}

/// The value Systems Manager holds for the parameter the stack's own resource wrote.
async fn held_parameter(case: &str, router: &MultiServiceRouter, name: &str) -> String {
    let (status, body) = ssm(
        router,
        "GetParameter",
        &::serde_json::json!({ "Name": name }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetParameter({name}) must answer 200, got {status} {body}"
    );
    body.get("Parameter")
        .and_then(|parameter| parameter.get("Value"))
        .and_then(::serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string()
}

#[tokio::test]
async fn an_endpoints_published_attributes_are_what_amazon_ec2_reports_for_it() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        let (status, body) = create_stack(&router, row.stack, row.template, &[]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateStack must answer 200, got {status} {body}"
        );
        let settled = settled_stack(&router, case, row.stack).await;
        assert_eq!(
            xml_text(&settled, "StackStatus").as_deref(),
            Some("CREATE_COMPLETE"),
            "case {case:?}: expected the create to complete, got {settled}"
        );

        // What the endpoint really answers, read through Amazon EC2's own wire by the id the
        // stack published for it: every assertion below is against THIS, so nothing is pinned
        // to a value one run happened to mint.
        let endpoint_id = physical_id(&router, row.stack, "Vpce").await;
        let described = described_endpoint(case, &router, &endpoint_id).await;
        let entries = reported_dns_entries(&described);
        let interfaces = reported_network_interfaces(&described);
        let created_at = xml_text(&described, "creationTimestamp").unwrap_or_default();

        // An interface endpoint answers on one regional name plus one per zone it is served
        // in, and is reached through one endpoint network interface per subnet — which is what
        // says the row's reads below span lists of more than one element.
        assert_eq!(
            entries.len(),
            row.subnets + 1,
            "case {case:?}: expected Amazon EC2 to report one regional DNS entry and one per \
             subnet, got {entries:?}"
        );
        assert_eq!(
            interfaces.len(),
            row.subnets,
            "case {case:?}: expected one endpoint network interface per subnet, got \
             {interfaces:?}"
        );

        // The whole list resolves, in that service's own order...
        assert_eq!(
            output(&settled, "Entries"),
            entries.join(","),
            "case {case:?}: expected the DnsEntries read to resolve to every entry EC2 reports \
             ({entries:?}), got {settled}"
        );
        // ...one element reads on its own, by index and through the dotted path...
        assert_eq!(
            output(&settled, "FirstEntry"),
            entries.first().cloned().unwrap_or_default(),
            "case {case:?}: expected the first DNS entry {:?}, got {settled}",
            entries.first()
        );
        assert_eq!(
            output(&settled, "SecondEntry"),
            entries.get(1).cloned().unwrap_or_default(),
            "case {case:?}: expected the second DNS entry {:?}, got {settled}",
            entries.get(1)
        );
        // ...and so do the other three attributes the type publishes.
        assert_eq!(
            output(&settled, "Interfaces"),
            interfaces.join(","),
            "case {case:?}: expected the NetworkInterfaceIds read to resolve to {interfaces:?}, \
             got {settled}"
        );
        assert_eq!(
            output(&settled, "CreatedAt"),
            created_at,
            "case {case:?}: expected the CreationTimestamp read to resolve to the instant EC2 \
             reports ({created_at:?}), got {settled}"
        );
        assert_eq!(
            output(&settled, "EndpointId"),
            endpoint_id,
            "case {case:?}: expected the Id read to resolve to the id EC2 assigned, got {settled}"
        );

        // Every entry is the `<HostedZoneId>:<DnsName>` pair, which is what lets a template
        // pull the DNS name out of one...
        let first = entries.first().cloned().unwrap_or_default();
        let halves: Vec<&str> = first.splitn(2, ':').collect();
        assert!(
            halves.len() == 2 && halves.iter().all(|half| !half.is_empty()),
            "case {case:?}: expected the first DNS entry to be a <HostedZoneId>:<DnsName> pair, \
             got {first:?}"
        );
        let dns_name = halves.get(1).copied().unwrap_or_default().to_string();

        // ...which is what the stack's OWN RESOURCE did: a property reading the attribute is
        // resolved as that resource is created, so the parameter Systems Manager holds carries
        // the endpoint's DNS name rather than the resource having failed on an attribute
        // nothing publishes.
        let held = held_parameter(case, &router, row.parameter).await;
        assert_eq!(
            held, dns_name,
            "case {case:?}: expected the parameter the stack wrote to carry the DNS name of the \
             endpoint's first entry ({dns_name:?}), got {held:?}"
        );

        // The service the endpoint was created to is the one the template declared, so the
        // record these attributes were read off is the endpoint the stack asked for.
        assert_eq!(
            xml_text(&described, "serviceName").as_deref(),
            Some(INTERFACE_SERVICE_NAME),
            "case {case:?}: expected the endpoint to be the declared one, got {described}"
        );
    }
}

#[tokio::test]
async fn a_gateway_endpoint_publishes_the_instant_amazon_ec2_created_it_at() {
    let case = "a gateway endpoint on a route table";
    let stack = "vpce-attributes-gateway";
    let router = router();
    let (status, body) = create_stack(&router, stack, GATEWAY_TEMPLATE, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack must answer 200, got {status} {body}"
    );
    let settled = settled_stack(&router, case, stack).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the create to complete, got {settled}"
    );

    let endpoint_id = physical_id(&router, stack, "Vpce").await;
    let described = described_endpoint(case, &router, &endpoint_id).await;
    assert_eq!(
        xml_text(&described, "serviceName").as_deref(),
        Some(GATEWAY_SERVICE_NAME),
        "case {case:?}: expected the endpoint to be the declared one, got {described}"
    );
    let created_at = xml_text(&described, "creationTimestamp").unwrap_or_default();
    assert!(
        !created_at.is_empty(),
        "case {case:?}: expected Amazon EC2 to report when it created the endpoint, got \
         {described}"
    );
    assert_eq!(
        output(&settled, "CreatedAt"),
        created_at,
        "case {case:?}: expected the CreationTimestamp read to resolve to the instant EC2 \
         reports ({created_at:?}), got {settled}"
    );
    assert_eq!(
        output(&settled, "EndpointId"),
        endpoint_id,
        "case {case:?}: expected the Id read to resolve to the id EC2 assigned, got {settled}"
    );
}
