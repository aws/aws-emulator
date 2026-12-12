// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares an `AWS::EC2::EnclaveCertificateIamRoleAssociation`
//! deploys: the access is really granted in Amazon EC2's own control plane, the stack
//! publishes the pair that identifies it and the three facts of the certificate bundle that
//! service uploaded, EC2's own read reports the role among the certificate's associated roles,
//! and deleting the stack takes the access away — while a certificate Certificate Manager
//! never issued fails the RESOURCE with EC2's own refusal and rolls the stack back.
//!
//! The rule under test: **a resource type AWS publishes in the "AWS resource and property
//! types reference" is one a template may declare, and a declaration of it is deployed by
//! calling the service that OWNS the type — so what the stack publishes is what that service
//! answered, and what that service refuses is a FAILED RESOURCE rather than a template-format
//! error; `Template format error: Unrecognized resource types: [<types>]` is reserved for a
//! name that reference does NOT publish.** Three crates have to agree for that to hold
//! (CloudFormation submits the template and makes the call, Amazon EC2 serves it and holds the
//! association, Certificate Manager holds the certificate EC2 resolves), so the suite lives
//! here: a crate-local test can only ever see one side of it.
//!
//! The rows differ along what the rule generalises over:
//!
//! * the OPERATION that submits the body — `CreateStack` and `CreateChangeSet` are both held
//!   to the catalogue — and the FORM it is written in, JSON and YAML;
//! * for the deploy table: how many associations one stack declares, how many roles one
//!   certificate is given to, the form of the role ARN (a bare name and a path), the Region
//!   the stack deploys in, and which published value an output reads (`Ref` and each of the
//!   three `Fn::GetAtt` attributes);
//! * for the refusal table: the CLASS of refusal Amazon EC2 answers — an ARN of the right form
//!   naming a certificate nobody issued (`InvalidCertificateArn.NotFound`), a value that is no
//!   ACM certificate ARN at all (`InvalidCertificateArn.Malformed`) and a value that is no IAM
//!   role ARN (`InvalidRoleArn.Malformed`) — each reported on the resource that failed;
//! * for the refusing half of admission: the near misses of the same namespace — a plural, a
//!   wrong case and an invented resource — so admitting the published set is not admitting
//!   `AWS::EC2::<anything>`.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_cloudformation_cloudformation::state::resource_types::{
    is_published, is_recognized, AWS_RESOURCE_TYPES,
};
use service_com_amazonaws_cloudformation_cloudformation::state::template::COMPOSITE_IDENTITY_SEPARATOR;
use smithy_server_runtime::MultiServiceRouter;

use super::query_wire::{
    elements, form_encode, items_of, opt_element, outputs_of, physical_ids_of,
};

/// The account id every ARN this emulator mints carries.
const ACCOUNT: &str = "000000000000";

/// The API version Amazon EC2's query wire is addressed with.
const EC2_API_VERSION: &str = "2016-11-15";

/// How long the suite goes on polling for an outcome the clock already owes, and how often: a
/// loaded machine can be slower than the emulator's own spans without the rule being any
/// different, so the deadline is generous and the wait is for the CONDITION.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
const POLLS: usize = 400;

/// The `StackStatus` values the rule is stated in.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// The resource type this suite deploys.
const ASSOCIATION: &str = "AWS::EC2::EnclaveCertificateIamRoleAssociation";

/// The `Fn::GetAtt` attributes the type publishes, from its "Return values" section: the
/// Amazon S3 bucket the certificate bundle was uploaded to, the object key inside it and the
/// KMS key its private key is encrypted with.
const BUNDLE_ATTRIBUTES: &[&str] = &[
    "CertificateS3BucketName",
    "CertificateS3ObjectKey",
    "EncryptionKmsKeyId",
];

/// The elements Amazon EC2's own report of a certificate's roles carries those values under,
/// in the same order as [`BUNDLE_ATTRIBUTES`] — the `@xmlName` each member of `AssociatedRole`
/// fixes.
const REPORTED_BUNDLE_ELEMENTS: &[&str] = &[
    "certificateS3BucketName",
    "certificateS3ObjectKey",
    "encryptionKmsKeyId",
];

/// The fixed text CloudFormation refuses a template declaring a type it does NOT know with,
/// which is what the defect this suite pins answered for a type AWS publishes.
const UNRECOGNIZED_PREFIX: &str = "Template format error: Unrecognized resource types: [";

/// The emulator with the three services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
///
/// Request authentication is off, as in every other suite here; the in-process callback
/// CloudFormation makes signs its request either way (the credential scope is what routes it).
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_acm_certificatemanager::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service` in `region`, which is
/// what routes the request and what each handler reads its Region from.
fn authorization(service: &str, region: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{region}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one CloudFormation action over its awsQuery wire, signed for `region`.
async fn cloudformation(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{region}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation", region))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one Amazon EC2 action over its ec2Query wire, signed for `region`.
async fn ec2(
    router: &MultiServiceRouter,
    region: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={EC2_API_VERSION}");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ec2.{region}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("ec2", region))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one Certificate Manager operation the way an SDK drives it: `POST /` with
/// `X-Amz-Target: CertificateManager.<Op>` over its awsJson1_1 wire.
async fn acm(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("acm.{region}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("CertificateManager.{operation}"))
        .header("authorization", authorization("acm", region))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload)
}

/// Ask Certificate Manager for a certificate covering `domain_name` in `region`, and answer the
/// ARN it stored it under — a certificate that service really holds, which is what makes the
/// association's happy path the happy path.
async fn requested_certificate(
    router: &MultiServiceRouter,
    region: &str,
    domain_name: &str,
) -> String {
    let (status, answered) = acm(
        router,
        region,
        "RequestCertificate",
        &json!({"DomainName": domain_name, "ValidationMethod": "DNS"}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case RequestCertificate({domain_name:?}): expected HTTP 200, got {status} with \
         {answered}"
    );
    answered
        .get("CertificateArn")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            panic!(
                "case RequestCertificate({domain_name:?}): expected a CertificateArn in \
                 {answered}"
            )
        })
        .to_string()
}

/// One role Amazon EC2 reports as associated with a certificate, as every report of it reads.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ReportedRole {
    role_arn: String,
    /// The three bundle facts, in the order of [`BUNDLE_ATTRIBUTES`].
    bundle: Vec<String>,
}

/// Every role Amazon EC2 reports as associated with `certificate_arn`, in the order it reports
/// them — the one read that service publishes for an association.
async fn associated_roles(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    certificate_arn: &str,
) -> Vec<ReportedRole> {
    let (status, body) = ec2(
        router,
        region,
        "GetAssociatedEnclaveCertificateIamRoles",
        &[("CertificateArn", certificate_arn)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetAssociatedEnclaveCertificateIamRoles, got \
         {status} with {body}"
    );
    items_of(&body)
        .into_iter()
        .filter_map(|item| {
            let role_arn = opt_element(item, "associatedRoleArn")?;
            let bundle = REPORTED_BUNDLE_ELEMENTS
                .iter()
                .map(|element| opt_element(item, element).unwrap_or_default())
                .collect();
            Some(ReportedRole { role_arn, bundle })
        })
        .collect()
}

/// Poll the stack until it reports `expected`, answering the status it reported and the
/// `DescribeStacks` body that reported it.
///
/// The wait is for the CONDITION — a status the clock already owes — rather than for a fixed
/// span, so the suite is as fast as the emulator and still correct on a loaded machine.
async fn wait_for_status(
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
    expected: &str,
) -> (String, String) {
    let mut last = (String::new(), String::new());
    for _ in 0..POLLS {
        let (status, body) =
            cloudformation(router, region, "DescribeStacks", &[("StackName", stack)]).await;
        let reported = opt_element(&body, "StackStatus").unwrap_or_default();
        // A stack whose deletion completed is no longer resolvable by name, which is the
        // `DELETE_COMPLETE` a client reads as the delete having finished.
        if expected == DELETE_COMPLETE && status == 400 {
            return (DELETE_COMPLETE.to_string(), body);
        }
        if reported == expected {
            return (reported, body);
        }
        last = (reported, body);
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    last
}

/// Submit a template and answer the `DescribeStacks` body of the stack once it reports
/// `expected`.
async fn create_and_settle(
    router: &MultiServiceRouter,
    case: &str,
    region: &str,
    stack_name: &str,
    template: &str,
    expected: &str,
) -> String {
    let (status, body) = cloudformation(
        router,
        region,
        "CreateStack",
        &[("StackName", stack_name), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack — {ASSOCIATION} is a type a template \
         may declare — got {status} with body {body}"
    );
    assert!(
        !body.contains(UNRECOGNIZED_PREFIX),
        "case {case:?}: expected the type to be recognised, got {body}"
    );
    let (reached, described) = wait_for_status(router, region, stack_name, expected).await;
    assert_eq!(
        reached, expected,
        "case {case:?}: expected the stack to settle at {expected}, got {reached:?} with body \
         {described}"
    );
    described
}

/// The catalogue publishes the type and recognises it, and the near misses of the same
/// namespace stay unrecognised — the catalogue is a list of names, not a shape test.
#[test]
fn the_catalogue_publishes_the_enclave_certificate_association() {
    assert!(
        AWS_RESOURCE_TYPES.contains(&ASSOCIATION),
        "expected {ASSOCIATION:?} in the published catalogue, it is absent"
    );
    assert!(
        is_published(ASSOCIATION) && is_recognized(ASSOCIATION),
        "expected {ASSOCIATION:?} to be a type a template may declare, it is not"
    );
    // A plural, a wrong case, an invented resource, and the namespace spelled in lower case.
    for spelling in [
        "AWS::EC2::EnclaveCertificateIamRoleAssociations",
        "AWS::EC2::EnclaveCertificateIAMRoleAssociation",
        "AWS::EC2::EnclaveCertificate",
        "AWS::ec2::EnclaveCertificateIamRoleAssociation",
    ] {
        assert!(
            !is_recognized(spelling),
            "case {spelling:?}: expected an unpublished spelling to stay unrecognized, it is \
             recognized"
        );
    }
}

/// The type may be declared by each operation that submits a template for deployment, in
/// either body form: `CreateStack` answers with the stack it created, `CreateChangeSet` with
/// the change set it created — which the reported defect refused outright.
#[tokio::test]
async fn the_enclave_certificate_association_may_be_declared() {
    let router = build_router();
    let region = "us-east-1";
    let certificate_arn = requested_certificate(&router, region, "enclave.example.test").await;
    let role_arn = format!("arn:aws:iam::{ACCOUNT}:role/enclave-reader");
    let properties = json!({"CertificateArn": certificate_arn, "RoleArn": role_arn});

    for (form, body) in [
        (
            "JSON",
            json!({"Resources": {"Access": {"Type": ASSOCIATION, "Properties": properties}}})
                .to_string(),
        ),
        (
            "YAML",
            [
                "Resources:",
                "  Access:",
                &format!("    Type: {ASSOCIATION}"),
                "    Properties:",
                &format!("      CertificateArn: {certificate_arn}"),
                &format!("      RoleArn: {role_arn}"),
                "",
            ]
            .join("\n"),
        ),
    ] {
        let case = format!("{ASSOCIATION} declared in {form}");
        let stack_name = format!("enclave-assoc-declared-{}", form.to_ascii_lowercase());

        let (status, answer) = cloudformation(
            &router,
            region,
            "CreateStack",
            &[("StackName", &stack_name), ("TemplateBody", &body)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack for a published resource type, \
             got {status} with body {answer}"
        );
        let stack_id = opt_element(&answer, "StackId").unwrap_or_default();
        assert!(
            stack_id.contains(&format!(":stack/{stack_name}/")),
            "case {case:?}: expected CreateStack to answer with the stack's id, got \
             {stack_id:?} in {answer}"
        );

        // The stack really is there: the reported defect created none at all.
        let (status, described) =
            cloudformation(&router, region, "DescribeStacks", &[("StackName", &stack_name)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeStacks to report the created stack, got {status} \
             with body {described}"
        );

        let change_set_stack = format!("{stack_name}-change-set");
        let (status, answer) = cloudformation(
            &router,
            region,
            "CreateChangeSet",
            &[
                ("StackName", &change_set_stack),
                ("ChangeSetName", "a-change-set"),
                ("ChangeSetType", "CREATE"),
                ("TemplateBody", &body),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateChangeSet for a published resource \
             type, got {status} with body {answer}"
        );
        assert!(
            opt_element(&answer, "Id").is_some_and(|id| id.contains("changeSet/")),
            "case {case:?}: expected CreateChangeSet to answer with the change set's id, got \
             body {answer}"
        );
    }
}

/// A name the reference does NOT publish under this namespace is still refused, and the refusal
/// names exactly the type the body declared.
#[tokio::test]
async fn a_type_the_namespace_does_not_publish_is_still_refused() {
    let router = build_router();
    let region = "us-east-1";
    for (index, resource_type) in [
        "AWS::EC2::EnclaveCertificateIamRoleAssociations",
        "AWS::EC2::EnclaveCertificateIAMRoleAssociation",
        "AWS::EC2::EnclaveCertificate",
    ]
    .into_iter()
    .enumerate()
    {
        let case = format!("{resource_type} declared");
        let body = json!({"Resources": {"Subject": {"Type": resource_type}}}).to_string();
        let (status, answer) = cloudformation(
            &router,
            region,
            "CreateStack",
            &[
                ("StackName", &format!("enclave-assoc-unpublished-{index}")),
                ("TemplateBody", &body),
            ],
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for a type the reference does not publish, got \
             {status} with body {answer}"
        );
        assert!(
            answer.contains("ValidationError")
                && answer.contains(&format!("{UNRECOGNIZED_PREFIX}{resource_type}]")),
            "case {case:?}: expected the unrecognized-type refusal naming the declared type, got \
             {answer}"
        );
    }
}

/// One deploy row: the associations a stack declares, and the shape of the body it declares
/// them in.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    /// The Region the stack deploys in, which is the Region the certificates are issued in.
    region: &'static str,
    /// One entry per association: the domain its certificate covers, and the resource part of
    /// the IAM role ARN it gives access to. Two entries naming the same domain are two roles on
    /// ONE certificate.
    declared: &'static [(&'static str, &'static str)],
    /// Whether the body is written in YAML rather than JSON.
    yaml: bool,
}

const ROWS: &[Row] = &[
    // The issue's own stack: one association, every published value read back, in JSON.
    Row {
        case: "one association, every published value read back, JSON spelling",
        stack_name: "enclave-assoc-round-trip",
        region: "us-east-1",
        declared: &[("enclave.example-widgets.test", "role/enclave-app")],
        yaml: false,
    },
    // The same rule over TWO roles on ONE certificate, written in YAML, in another Region, with
    // one role ARN carrying a PATH: the certificate's roles are a set, and the bundle facts are
    // the certificate's, so both associations report the same bucket and key prefix.
    Row {
        case: "two roles on one certificate, a pathed role ARN, YAML spelling",
        stack_name: "enclave-assoc-two-roles",
        region: "eu-west-1",
        declared: &[
            ("shared.example-widgets.test", "role/enclave-first"),
            ("shared.example-widgets.test", "role/teams/enclave-second"),
        ],
        yaml: true,
    },
    // And over two CERTIFICATES in one stack, each with its own role.
    Row {
        case: "two certificates, one role each, JSON spelling",
        stack_name: "enclave-assoc-two-certificates",
        region: "us-west-2",
        declared: &[
            ("alpha.example-widgets.test", "role/enclave-alpha"),
            ("beta.example-widgets.test", "role/enclave-beta"),
        ],
        yaml: false,
    },
];

/// The logical id of the `index`th association a row declares.
fn logical_id(index: usize) -> String {
    format!("Access{index}")
}

/// The output key one published value of the `index`th association is read back under.
fn output_key(index: usize, value: &str) -> String {
    format!("{}{value}", logical_id(index))
}

/// The template a row submits: one association per declared pair, publishing its `Ref` and each
/// of the three attributes the type carries as outputs of its own.
fn template_of(row: &Row, pairs: &[(String, String)]) -> String {
    if row.yaml {
        let mut lines = vec![
            "AWSTemplateFormatVersion: '2010-09-09'".to_string(),
            "Resources:".to_string(),
        ];
        for (index, (certificate_arn, role_arn)) in pairs.iter().enumerate() {
            lines.push(format!("  {}:", logical_id(index)));
            lines.push(format!("    Type: {ASSOCIATION}"));
            lines.push("    Properties:".to_string());
            lines.push(format!("      CertificateArn: {certificate_arn}"));
            lines.push(format!("      RoleArn: {role_arn}"));
        }
        lines.push("Outputs:".to_string());
        for index in 0..pairs.len() {
            lines.push(format!("  {}:", output_key(index, "Ref")));
            lines.push(format!("    Value: !Ref {}", logical_id(index)));
            for attribute in BUNDLE_ATTRIBUTES {
                lines.push(format!("  {}:", output_key(index, attribute)));
                lines.push(format!(
                    "    Value: !GetAtt {}.{attribute}",
                    logical_id(index)
                ));
            }
        }
        lines.push(String::new());
        return lines.join("\n");
    }
    let mut resources = serde_json::Map::new();
    let mut outputs = serde_json::Map::new();
    for (index, (certificate_arn, role_arn)) in pairs.iter().enumerate() {
        resources.insert(
            logical_id(index),
            json!({
                "Type": ASSOCIATION,
                "Properties": {"CertificateArn": certificate_arn, "RoleArn": role_arn},
            }),
        );
        outputs.insert(
            output_key(index, "Ref"),
            json!({"Value": {"Ref": logical_id(index)}}),
        );
        for attribute in BUNDLE_ATTRIBUTES {
            outputs.insert(
                output_key(index, attribute),
                json!({"Value": {"Fn::GetAtt": [logical_id(index), attribute]}}),
            );
        }
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": Value::Object(resources),
        "Outputs": Value::Object(outputs),
    })
    .to_string()
}

/// A stack declaring enclave certificate associations deploys: each one is really granted in
/// Amazon EC2 — which is what puts the role in that service's own report of the certificate's
/// associated roles — the stack publishes the pair that identifies the access and the bundle
/// facts that service answered, and deleting the stack takes the access away again.
#[tokio::test]
async fn a_stack_deploys_enclave_certificate_associations() {
    for row in ROWS {
        let router = build_router();
        let case = row.case;
        let region = row.region;

        // One certificate per distinct domain the row names, requested in Certificate Manager
        // so Amazon EC2 really resolves it there.
        let mut certificates: BTreeMap<&str, String> = BTreeMap::new();
        let mut pairs: Vec<(String, String)> = Vec::new();
        for (domain, role) in row.declared {
            if !certificates.contains_key(domain) {
                let arn = requested_certificate(&router, region, domain).await;
                certificates.insert(domain, arn);
            }
            pairs.push((
                certificates[domain].clone(),
                format!("arn:aws:iam::{ACCOUNT}:{role}"),
            ));
        }

        // Before the stack, no certificate is associated with any role.
        for arn in certificates.values() {
            let reported = associated_roles(&router, case, region, arn).await;
            assert!(
                reported.is_empty(),
                "case {case:?}: expected {arn} to have no associated role before the stack, got \
                 {reported:?}"
            );
        }

        let template = template_of(row, &pairs);
        let described =
            create_and_settle(&router, case, region, row.stack_name, &template, CREATE_COMPLETE)
                .await;

        // The access really reached Amazon EC2: its own read reports exactly the roles the
        // stack declared for each certificate, with the bundle facts of that certificate.
        let mut reported_bundles: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
        for (domain, certificate_arn) in &certificates {
            let expected: Vec<String> = pairs
                .iter()
                .filter(|(arn, _)| arn == certificate_arn)
                .map(|(_, role_arn)| role_arn.clone())
                .collect();
            let reported = associated_roles(&router, case, region, certificate_arn).await;
            let mut reported_arns: Vec<String> =
                reported.iter().map(|role| role.role_arn.clone()).collect();
            reported_arns.sort();
            let mut wanted = expected.clone();
            wanted.sort();
            assert_eq!(
                reported_arns, wanted,
                "case {case:?}: expected {domain}'s certificate to be associated with \
                 {wanted:?}, Amazon EC2 reports {reported_arns:?}"
            );
            for role in reported {
                // "The object key is formatted as follows: role_arn/certificate_arn"
                // (`AssociatedRole$CertificateS3ObjectKey`), which is a value computed from the
                // pair rather than one read back out of the answer being checked.
                let expected_key = format!("{}/{certificate_arn}", role.role_arn);
                assert_eq!(
                    role.bundle[1], expected_key,
                    "case {case:?}: expected the bundle of {} to be stored under \
                     {expected_key:?}, got {:?}",
                    role.role_arn, role.bundle[1]
                );
                assert!(
                    role.bundle[0].contains(region) && !role.bundle[0].is_empty(),
                    "case {case:?}: expected a bucket in {region} for {}, got {:?}",
                    role.role_arn,
                    role.bundle[0]
                );
                assert!(
                    !role.bundle[2].is_empty(),
                    "case {case:?}: expected an encryption key for {}, got nothing",
                    role.role_arn
                );
                reported_bundles
                    .insert((certificate_arn.clone(), role.role_arn.clone()), role.bundle);
            }
        }

        // What the stack publishes is the pair that identifies the access, and the three bundle
        // facts Amazon EC2 answered — every expected value computed from the declaration and
        // from that service's own report rather than from the answer being checked.
        let mut expected_outputs: BTreeMap<String, String> = BTreeMap::new();
        let mut expected_ids: BTreeMap<String, String> = BTreeMap::new();
        for (index, (certificate_arn, role_arn)) in pairs.iter().enumerate() {
            let identity =
                format!("{certificate_arn}{COMPOSITE_IDENTITY_SEPARATOR}{role_arn}");
            expected_outputs.insert(output_key(index, "Ref"), identity.clone());
            expected_ids.insert(logical_id(index), identity);
            let bundle = &reported_bundles[&(certificate_arn.clone(), role_arn.clone())];
            for (position, attribute) in BUNDLE_ATTRIBUTES.iter().enumerate() {
                expected_outputs
                    .insert(output_key(index, attribute), bundle[position].clone());
            }
        }
        assert_eq!(
            outputs_of(&described),
            expected_outputs,
            "case {case:?}: expected the published values of each association, got {described}"
        );

        let (status, resources) = cloudformation(
            &router,
            region,
            "DescribeStackResources",
            &[("StackName", row.stack_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStackResources, got {status} with \
             {resources}"
        );
        assert_eq!(
            physical_ids_of(&resources),
            expected_ids,
            "case {case:?}: expected each resource's physical id to be the pair it binds, got \
             {resources}"
        );

        // Deleting the stack takes the access away, so no role can read the bundle any more.
        let (status, deleted) = cloudformation(
            &router,
            region,
            "DeleteStack",
            &[("StackName", row.stack_name)],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {deleted}"
        );
        let (reached, body) =
            wait_for_status(&router, region, row.stack_name, DELETE_COMPLETE).await;
        assert_eq!(
            reached, DELETE_COMPLETE,
            "case {case:?}: expected the stack to be deleted, got {reached:?} with body {body}"
        );
        for arn in certificates.values() {
            let reported = associated_roles(&router, case, region, arn).await;
            assert!(
                reported.is_empty(),
                "case {case:?}: expected {arn} to have no associated role once the stack is \
                 gone, got {reported:?}"
            );
        }
    }
}

/// One refusal row: a declared pair Amazon EC2 refuses, and what the failed resource must
/// report.
struct Refused {
    case: &'static str,
    stack_name: &'static str,
    /// The `CertificateArn` the declaration states. A `{}` placeholder is replaced by the
    /// Region, so a row states the ARN FORM rather than a recorded value.
    certificate_arn: &'static str,
    /// The `RoleArn` the declaration states, with `{}` replaced by the account.
    role_arn: &'static str,
    /// The FIXED text Amazon EC2 words that class of refusal with, which the resource's
    /// failure reason has to carry.
    sentence: &'static str,
    /// The error code that service answers, which the SDK diagnostic in the reason names.
    code: &'static str,
    /// The `HandlerErrorCode` class the provider puts that refusal in.
    handler_error_code: &'static str,
}

const REFUSED: &[Refused] = &[
    // The issue's own refusal: an ARN of exactly the right form whose certificate Certificate
    // Manager never issued. The certificate is that service's resource, so Amazon EC2 resolves
    // it there and refuses the association for a reference that resolves to nothing.
    Refused {
        case: "a well-formed certificate ARN nobody issued",
        stack_name: "enclave-assoc-unknown-certificate",
        certificate_arn: "arn:aws:acm:{}:000000000000:certificate/\
                          00000000-0000-0000-0000-000000000000",
        role_arn: "arn:aws:iam::{}:role/enclave-app",
        sentence: "CertificateArnNotFound",
        code: "InvalidCertificateArn.NotFound",
        handler_error_code: "NotFound",
    },
    // Another certificate id of the same form: the rule is about the certificate not being
    // there, not about one recorded id.
    Refused {
        case: "another certificate id of the same form",
        stack_name: "enclave-assoc-unknown-certificate-second",
        certificate_arn: "arn:aws:acm:{}:000000000000:certificate/\
                          7d9f2c41-5b6e-4a18-9c03-2fe8b1a47d55",
        role_arn: "arn:aws:iam::{}:role/enclave-app",
        sentence: "CertificateArnNotFound",
        code: "InvalidCertificateArn.NotFound",
        handler_error_code: "NotFound",
    },
    // A different CLASS of refusal: a value that is no ACM certificate ARN at all is a fault in
    // the request, which that service answers with its malformed-ARN code.
    Refused {
        case: "a CertificateArn that is not an ACM certificate ARN",
        stack_name: "enclave-assoc-malformed-certificate",
        certificate_arn: "arn:aws:acm:{}:000000000000:key/7d9f2c41-5b6e-4a18-9c03-2fe8b1a47d55",
        role_arn: "arn:aws:iam::{}:role/enclave-app",
        sentence: "The request must contain a valid certificate arn",
        code: "InvalidCertificateArn.Malformed",
        handler_error_code: "InvalidRequest",
    },
    // And the other half of the pair: a value that is no IAM role ARN, which that service says
    // so about rather than about the certificate.
    Refused {
        case: "a RoleArn that is not an IAM role ARN",
        stack_name: "enclave-assoc-malformed-role",
        certificate_arn: "arn:aws:acm:{}:000000000000:certificate/\
                          7d9f2c41-5b6e-4a18-9c03-2fe8b1a47d55",
        role_arn: "arn:aws:iam::{}:user/enclave-app",
        sentence: "The request must contain a valid role arn",
        code: "InvalidRoleArn.Malformed",
        handler_error_code: "InvalidRequest",
    },
];

/// A declared pair Amazon EC2 refuses fails the RESOURCE with that service's own refusal,
/// quoted in the handler-error reason its provider reports, and rolls the stack back — never
/// the template-format error a type CloudFormation does not know is refused with.
#[tokio::test]
async fn a_pair_amazon_ec2_refuses_rolls_the_stack_back() {
    let region = "us-east-1";
    for row in REFUSED {
        let router = build_router();
        let case = row.case;
        let certificate_arn = row.certificate_arn.replace("{}", region);
        let role_arn = row.role_arn.replace("{}", ACCOUNT);
        let template = json!({
            "Resources": {
                "Access": {
                    "Type": ASSOCIATION,
                    "Properties": {
                        "CertificateArn": certificate_arn,
                        "RoleArn": role_arn,
                    },
                }
            },
            "Outputs": {"AccessRef": {"Value": {"Ref": "Access"}}}
        })
        .to_string();

        let described = create_and_settle(
            &router,
            case,
            region,
            row.stack_name,
            &template,
            ROLLBACK_COMPLETE,
        )
        .await;
        assert!(
            outputs_of(&described).is_empty(),
            "case {case:?}: expected no output for a resource nothing created, got {described}"
        );

        let (_, events) = cloudformation(
            &router,
            region,
            "DescribeStackEvents",
            &[("StackName", row.stack_name)],
        )
        .await;
        assert!(
            !events.contains(UNRECOGNIZED_PREFIX),
            "case {case:?}: expected no template-format error for a type AWS publishes, got \
             {events}"
        );
        // The reason is the provider's report of the owning service's own refusal: that
        // service's sentence, the SDK's diagnostic of the call it made, and the
        // `HandlerErrorCode` class the refusal falls in.
        let reasons = elements(&events, "ResourceStatusReason");
        let expected_envelope =
            format!("(Service: Ec2; Status Code: 400; Error Code: {};", row.code);
        let expected_suffix = format!("HandlerErrorCode: {}", row.handler_error_code);
        assert!(
            reasons.iter().any(|reason| reason.contains(row.sentence)
                && reason.contains(&expected_envelope)
                && reason.contains(&expected_suffix)),
            "case {case:?}: expected a failure reason carrying {:?}, {expected_envelope:?} and \
             {expected_suffix:?}, got {reasons:?}",
            row.sentence
        );

        // And nothing was granted: the rolled-back stack left no association behind, so Amazon
        // EC2 reports no role for a certificate it can resolve at all.
        if row.code == "InvalidCertificateArn.NotFound" {
            let reported = associated_roles(&router, case, region, &certificate_arn).await;
            assert!(
                reported.is_empty(),
                "case {case:?}: expected no association left behind, got {reported:?}"
            );
        }
    }
}
