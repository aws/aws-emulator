// SPDX-License-Identifier: CC0-1.0

//! Reading the resources of a deployed VPC NETWORK, and of a deployed IAM role, through this
//! API — end to end over the wire.
//!
//! RULE: `GetResource` "can be used to return information about an existing resource in your
//! account and Amazon Web Services Region, whether those resources were provisioned using Cloud
//! Control API", so a resource the owning service still holds READS — under the identifier that
//! service minted, which is the `PhysicalResourceId` the stack publishes for it — and the model
//! it answers with is the one that service reports for the resource, carrying the property the
//! identifier is the value of. `ResourceNotFoundException` is for an identifier with no resource
//! behind it.
//!
//! Why a client cares: the documented deploy-then-operate pattern is exactly this. A resource
//! the emulator itself provisioned that reads as gone makes a stack's resources unmappable by
//! their physical ids, and a read model without the resource's own identity cannot be
//! correlated back to the identifier it was asked about, nor round-tripped into a request.
//!
//! The model it answers is the resource TYPE's model: a member the owning service's own read
//! answers that the type's schema declares no property for is not part of it, which is what the
//! route's own case asserts.
//!
//! The rows span what the rule generalises over: the resource types of one deployed network —
//! including the ones Amazon EC2 holds as part of another resource (a route, an association and
//! a gateway attachment, none of which that service reads on its own) — and the form of the
//! identifier each is addressed by (an id EC2 assigned, a name the declaration chose, and a
//! COMPOSITE of a parent and a destination).

use serde_json::Value;

use crate::emulator::{code, element, text, Emulator};

/// The stack these cases deploy, and the name the role is declared under: a name of the
/// account, which is what makes the role readable by it.
const STACK: &str = "cc-network-reads";
const ROLE_NAME: &str = "cc-network-reads-role";

/// The inline policy the role is declared with, whose `{ PolicyName, PolicyDocument }` entry
/// the role's read model carries back.
const POLICY_NAME: &str = "read-one-bucket";

/// The template the stack deploys: a VPC network of the types a client deploys together, and a
/// role carrying an inline policy.
fn template() -> String {
    format!(
        r#"{{"Resources":{{
    "Vpc":{{"Type":"AWS::EC2::VPC","Properties":{{"CidrBlock":"10.43.0.0/16"}}}},
    "Subnet":{{"Type":"AWS::EC2::Subnet","Properties":{{
      "VpcId":{{"Ref":"Vpc"}},"CidrBlock":"10.43.1.0/24"}}}},
    "Gateway":{{"Type":"AWS::EC2::InternetGateway"}},
    "Attachment":{{"Type":"AWS::EC2::VPCGatewayAttachment","Properties":{{
      "VpcId":{{"Ref":"Vpc"}},"InternetGatewayId":{{"Ref":"Gateway"}}}}}},
    "Routes":{{"Type":"AWS::EC2::RouteTable","Properties":{{"VpcId":{{"Ref":"Vpc"}}}}}},
    "Route":{{"Type":"AWS::EC2::Route","DependsOn":"Attachment","Properties":{{
      "RouteTableId":{{"Ref":"Routes"}},"DestinationCidrBlock":"0.0.0.0/0",
      "GatewayId":{{"Ref":"Gateway"}}}}}},
    "Association":{{"Type":"AWS::EC2::SubnetRouteTableAssociation","Properties":{{
      "RouteTableId":{{"Ref":"Routes"}},"SubnetId":{{"Ref":"Subnet"}}}}}},
    "Role":{{"Type":"AWS::IAM::Role","Properties":{{
      "RoleName":"{ROLE_NAME}",
      "AssumeRolePolicyDocument":{{"Version":"2012-10-17","Statement":[{{
        "Effect":"Allow","Principal":{{"Service":"ec2.amazonaws.com"}},
        "Action":"sts:AssumeRole"}}]}},
      "Policies":[{{"PolicyName":"{POLICY_NAME}","PolicyDocument":{{
        "Version":"2012-10-17",
        "Statement":[{{"Effect":"Allow","Action":"s3:GetObject","Resource":"*"}}]}}}}]}}}}
}}}}"#
    )
}

/// Deploy that template and answer the emulator it was deployed in, with the stack polled to
/// its terminal status — the CONDITION, never a span.
async fn deployed() -> Emulator {
    let emulator = Emulator::with_stack_provisioned_estate();
    let body = emulator
        .cfn_ok(
            "CreateStack",
            &[
                ("StackName", STACK),
                ("TemplateBody", &template()),
                ("Capabilities.member.1", "CAPABILITY_NAMED_IAM"),
            ],
        )
        .await;
    assert!(
        !element(&body, "StackId").is_empty(),
        "the stack must be created, got {body}"
    );
    let started = ::std::time::Instant::now();
    loop {
        let described = emulator
            .cfn_ok("DescribeStacks", &[("StackName", STACK)])
            .await;
        let reached = element(&described, "StackStatus");
        if reached == "CREATE_COMPLETE" {
            return emulator;
        }
        assert!(
            reached.ends_with("_IN_PROGRESS"),
            "expected the stack to complete, it reached {reached:?}: {described}"
        );
        assert!(
            started.elapsed() < ::std::time::Duration::from_secs(120),
            "the stack is still {reached:?}"
        );
        tokio::time::sleep(::std::time::Duration::from_millis(100)).await;
    }
}

/// The `PhysicalResourceId` the stack publishes for one of its resources.
async fn physical_id(emulator: &Emulator, logical_id: &str) -> String {
    let body = emulator
        .cfn_ok(
            "DescribeStackResources",
            &[("StackName", STACK), ("LogicalResourceId", logical_id)],
        )
        .await;
    let id = element(&body, "PhysicalResourceId");
    assert!(
        !id.is_empty(),
        "expected the stack to publish a physical id for {logical_id:?}, got {body}"
    );
    id
}

#[tokio::test]
async fn every_resource_the_deployed_network_holds_reads_by_its_published_identifier() {
    let emulator = deployed().await;
    // One row per resource of the deployment: its logical id, its type, and the property its
    // read model carries the identifier the read was made with under — `None` for a resource
    // whose identifier is a COMPOSITE of other properties, which no single property holds.
    let rows: &[(&str, &str, Option<&str>)] = &[
        ("Vpc", "AWS::EC2::VPC", Some("VpcId")),
        ("Subnet", "AWS::EC2::Subnet", Some("SubnetId")),
        ("Gateway", "AWS::EC2::InternetGateway", Some("InternetGatewayId")),
        ("Routes", "AWS::EC2::RouteTable", Some("RouteTableId")),
        ("Route", "AWS::EC2::Route", None),
        (
            "Association",
            "AWS::EC2::SubnetRouteTableAssociation",
            Some("RouteTableAssociationId"),
        ),
        ("Attachment", "AWS::EC2::VPCGatewayAttachment", None),
        ("Role", "AWS::IAM::Role", Some("RoleName")),
    ];
    for (logical_id, type_name, identifier_property) in rows {
        let identifier = physical_id(&emulator, logical_id).await;
        let (status, body) = emulator.get(type_name, &identifier).await;
        assert_eq!(
            status,
            200,
            "case {type_name:?}: expected {identifier:?} to read, got {status} {code} {body:?}",
            code = code(&body)
        );
        let description = body.get("ResourceDescription").cloned().unwrap_or_default();
        assert_eq!(
            text(&description, "Identifier"),
            identifier,
            "case {type_name:?}: expected the read to report the identifier it was asked \
             about, got {body:?}"
        );
        let model: Value =
            serde_json::from_str(&text(&description, "Properties")).unwrap_or_default();
        assert!(
            model.as_object().is_some_and(|model| !model.is_empty()),
            "case {type_name:?}: expected a read model for {identifier:?}, got {model:?}"
        );
        if let Some(property) = identifier_property {
            assert_eq!(
                text(&model, property),
                identifier,
                "case {type_name:?}: expected the model to carry {property} as the identifier \
                 the read was made with, got {model:?}"
            );
        }
    }
}

#[tokio::test]
async fn the_routes_read_model_carries_only_the_properties_its_schema_declares() {
    let emulator = deployed().await;
    let route_table_id = physical_id(&emulator, "Routes").await;
    let gateway_id = physical_id(&emulator, "Gateway").await;
    let identifier = physical_id(&emulator, "Route").await;

    // Amazon EC2's own route structure answers more than the type declares — the `Origin` that
    // says which call created the route and the `State` it is in are members of THAT structure,
    // and of no resource model — so the model is exactly the four properties this route has.
    //
    // Catalog source: the `properties` object of the `AWS::EC2::Route` resource provider schema,
    // as CloudFormation publishes it (`DescribeType`), of which a route to a gateway carries the
    // table it is in and the read-only `CidrBlock` its identifier is the other half of, the
    // destination it was declared with, and the gateway it sends that destination to.
    let model = emulator.properties("AWS::EC2::Route", &identifier).await;
    let expected = serde_json::json!({
        "RouteTableId": route_table_id,
        "CidrBlock": "0.0.0.0/0",
        "DestinationCidrBlock": "0.0.0.0/0",
        "GatewayId": gateway_id,
    });
    assert_eq!(
        model, expected,
        "expected the route's model to be the properties its schema declares, {expected}, got \
         {model:?}"
    );

    // The control for the rule: the owning service DOES answer those members for this very
    // route, so what is asserted above is the projection rather than a value nothing holds.
    let (status, described) = emulator
        .ec2(
            "DescribeRouteTables",
            &[("RouteTableId.1", route_table_id.as_str())],
        )
        .await;
    assert_eq!(
        status, 200,
        "Amazon EC2 must report the route table the stack created, got {status} {described}"
    );
    for member in ["origin", "state"] {
        assert!(
            described.contains(&format!("<{member}>")),
            "expected Amazon EC2's own read to answer <{member}> for the route, got {described}"
        );
    }
}

#[tokio::test]
async fn the_roles_read_model_carries_its_identity_arn_and_inline_policies() {
    let emulator = deployed().await;
    let role_name = physical_id(&emulator, "Role").await;
    // The expectation is what IAM's OWN read reports for the role, so nothing is pinned to a
    // value one run happened to mint.
    let (status, iam) = emulator
        .iam("GetRole", &[("RoleName", role_name.as_str())])
        .await;
    assert_eq!(
        status, 200,
        "IAM must hold the role the stack created, got {status} {iam}"
    );
    let role_arn = element(&iam, "Arn");

    let model = emulator.properties("AWS::IAM::Role", &role_name).await;
    assert_eq!(
        (text(&model, "RoleName"), text(&model, "Arn")),
        (role_name.clone(), role_arn.clone()),
        "expected the read model to carry the role's own name and ARN, got {model:?}"
    );
    // ...and the inline policy the declaration embedded, as the `{ PolicyName, PolicyDocument }`
    // entry the property carries — the document read back as the JSON it is.
    let expected = serde_json::json!([{
        "PolicyName": POLICY_NAME,
        "PolicyDocument": {
            "Version": "2012-10-17",
            "Statement": [{"Effect": "Allow", "Action": "s3:GetObject", "Resource": "*"}],
        },
    }]);
    assert_eq!(
        model.get("Policies"),
        Some(&expected),
        "expected the read model to carry the role's embedded policies, got {model:?}"
    );
    // ...and the trust policy the role is assumed through, read the same way.
    let trust = serde_json::json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": "ec2.amazonaws.com"},
            "Action": "sts:AssumeRole",
        }],
    });
    assert_eq!(
        model.get("AssumeRolePolicyDocument"),
        Some(&trust),
        "expected the read model to carry the role's trust policy, got {model:?}"
    );
}
