// SPDX-License-Identifier: CC0-1.0

//! The documented Amazon Cognito identity-pool PRINCIPAL-TAG estate deployed beside the bucket
//! its tag-scoped role policy gates, end to end over the awsQuery wire with every owning
//! service mounted beside CloudFormation.
//!
//! RULE under test: **every call CloudFormation makes to provision a declared resource is
//! addressed at the endpoint of the Region the stack operation is running in and signed for
//! that same Region, and an `AWS::S3::Bucket` it creates is placed in that Region
//! (`CreateBucketConfiguration$LocationConstraint` stating it for every Region but the one an
//! absent constraint means) — so no owning service can refuse such a call for the Region its
//! SigV4 credential scope names, and a template that declares a bucket beside resources of
//! several other services deploys to `CREATE_COMPLETE` in any Region.**
//!
//! Amazon S3 is the service that makes that visible: a bucket is served only at the endpoint
//! of the Region it was created in, and a request whose credential scope names another Region
//! than the endpoint it reached could not have been signed for that endpoint at all, so S3
//! answers HTTP 400 `AuthorizationHeaderMalformed` for it rather than serving it. A bucket
//! created in one Region and then configured and deleted by calls signed for another therefore
//! fails its resource and rolls the whole stack back, taking every sibling resource — the user
//! pool, the identity pool, the principal-tag mapping, the role attachment — with it.
//!
//! The rows differ along what the rule generalises over: the REGION the estate is deployed in —
//! the Region these suites work in, where a created bucket carries no location constraint at
//! all ("buckets in Region us-east-1 have a LocationConstraint of null"), and three Regions on
//! other continents where that constraint is stated. Every row deploys the same declaration and
//! is held to the same assertions, so what a row can differ in is the Region alone.
//!
//! What each row asserts is the whole estate, read back in the service that OWNS each part: the
//! bucket at that Region's endpoint with the tag set a follow-up call applied, the user pool and
//! its app client in Amazon Cognito user pools, the identity pool, its principal-tag mapping and
//! its role attachment in Amazon Cognito Identity, and the role in IAM carrying the bucket ARN
//! that `Fn::GetAtt` resolved into the policy which scopes `s3:GetObject` by the principal tag.
//!
//! `in_process_calls_address_the_deployed_region.rs` holds the same rule for the smallest
//! declaration that shows it (a bucket and a role); this suite is the documented estate a client
//! deploys for principal-tag-governed tenant access, whose bucket is reached by follow-up calls
//! while six sibling resources of three other services are being created beside it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

use crate::harness::{
    call_in, resource_event_reason_in, settled_stack as settled_stack_in, AMBIENT_ACCESS_KEY_ID,
};
use crate::iam_identity_resources::xml_policy_document;
use crate::stack_lifecycle::{iam, member, output_value, router, xml_blocks, xml_text, REGION};
use crate::stack_resource_provisioning::s3_in;

/// The `Capabilities` a create whose template names an IAM role under a name of its own has to
/// acknowledge ("if you have IAM resources with custom names, you must specify
/// CAPABILITY_NAMED_IAM").
const NAMED_IAM: &str = "CAPABILITY_NAMED_IAM";

/// The media type the two Amazon Cognito services speak their awsJson1.1 wire in.
const AWS_JSON_1_1: &str = "application/x-amz-json-1.1";

/// The `(signing name, X-Amz-Target prefix)` of the two owning services this estate reaches
/// over awsJson, from their own models.
const COGNITO_IDP: (&str, &str) = ("cognito-idp", "AWSCognitoIdentityProviderService");
const COGNITO_IDENTITY: (&str, &str) = ("cognito-identity", "AWSCognitoIdentityService");

/// The Regions the rows deploy in: the one these suites work in, where a created bucket carries
/// no location constraint, and three where it carries one.
const REGIONS: [&str; 4] = [REGION, "us-west-2", "eu-central-1", "ap-southeast-2"];

/// The logical ids the template declares.
const BUCKET: &str = "Bucket";
const USER_POOL: &str = "UserPool";
const USER_POOL_CLIENT: &str = "UserPoolClient";
const IDENTITY_POOL: &str = "IdentityPool";
const PRINCIPAL_TAG: &str = "PrincipalTag";
const ROLE: &str = "TenantRole";
const ROLE_ATTACHMENT: &str = "RoleAttachment";

/// The inline policy the role carries, whose one statement scopes `s3:GetObject` to the tenant
/// prefix the principal tag names inside the bucket `Fn::GetAtt` resolves.
const TENANT_POLICY: &str = "tenant-prefix";

/// The tag the template puts on the bucket itself, which is applied by a `PutBucketTagging` on
/// the bucket the create had just made — one of the follow-up calls the rule is about.
const BUCKET_TAG_KEY: &str = "estate";
const BUCKET_TAG_VALUE: &str = "cognito-principal-tag";

/// The principal-tag mapping the estate declares: one tag, read from one custom attribute.
const PRINCIPAL_TAG_KEY: &str = "tenant";
const PRINCIPAL_TAG_ATTRIBUTE: &str = "custom:tenant";

/// The names the stack and its named resources carry in `region`, so every row is an estate of
/// its own on the one engine and nothing a row deploys can be mistaken for another row's.
struct Names {
    stack: String,
    bucket: String,
    role: String,
}

fn names(region: &str) -> Names {
    Names {
        stack: format!("cip-ptag-estate-{region}"),
        bucket: format!("cip-ptag-estate-{region}-bucket"),
        role: format!("cip-ptag-estate-{region}-role"),
    }
}

/// The declaration every row deploys: the bucket whose objects the tag-scoped policy gates, the
/// user pool and app client that federate into the identity pool, the principal-tag mapping, the
/// role the pool attaches for authenticated identities, and that attachment.
fn template(names: &Names) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            BUCKET: {
                "Type": "AWS::S3::Bucket",
                "Properties": {
                    "BucketName": names.bucket,
                    "Tags": [{"Key": BUCKET_TAG_KEY, "Value": BUCKET_TAG_VALUE}],
                },
            },
            USER_POOL: {
                "Type": "AWS::Cognito::UserPool",
                "Properties": {"UserPoolName": "ptag-estate-pool", "MfaConfiguration": "OFF"},
            },
            USER_POOL_CLIENT: {
                "Type": "AWS::Cognito::UserPoolClient",
                "Properties": {
                    "UserPoolId": {"Ref": USER_POOL},
                    "ClientName": "ptag-estate-client",
                    "GenerateSecret": false,
                },
            },
            IDENTITY_POOL: {
                "Type": "AWS::Cognito::IdentityPool",
                "Properties": {
                    "IdentityPoolName": "ptag_estate_identity_pool",
                    "AllowUnauthenticatedIdentities": false,
                    "CognitoIdentityProviders": [{
                        "ClientId": {"Ref": USER_POOL_CLIENT},
                        "ProviderName": {"Fn::GetAtt": [USER_POOL, "ProviderName"]},
                    }],
                },
            },
            PRINCIPAL_TAG: {
                "Type": "AWS::Cognito::IdentityPoolPrincipalTag",
                "Properties": {
                    "IdentityPoolId": {"Ref": IDENTITY_POOL},
                    "IdentityProviderName": {"Fn::GetAtt": [USER_POOL, "ProviderName"]},
                    "UseDefaults": false,
                    "PrincipalTags": {PRINCIPAL_TAG_KEY: PRINCIPAL_TAG_ATTRIBUTE},
                },
            },
            ROLE: {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "RoleName": names.role,
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Federated": "cognito-identity.amazonaws.com"},
                            "Action": "sts:AssumeRoleWithWebIdentity",
                            "Condition": {
                                "StringEquals": {
                                    "cognito-identity.amazonaws.com:aud": {"Ref": IDENTITY_POOL},
                                },
                            },
                        }],
                    },
                    "Policies": [{
                        "PolicyName": TENANT_POLICY,
                        "PolicyDocument": {
                            "Version": "2012-10-17",
                            "Statement": [{
                                "Effect": "Allow",
                                "Action": "s3:GetObject",
                                // Joined rather than substituted: the tenant segment is a
                                // policy VARIABLE the object store resolves per request, so
                                // the template must not expand it.
                                "Resource": {"Fn::Join": ["", [
                                    {"Fn::GetAtt": [BUCKET, "Arn"]},
                                    "/tenant/${aws:PrincipalTag/tenant}/*",
                                ]]},
                            }],
                        },
                    }],
                },
            },
            ROLE_ATTACHMENT: {
                "Type": "AWS::Cognito::IdentityPoolRoleAttachment",
                "Properties": {
                    "IdentityPoolId": {"Ref": IDENTITY_POOL},
                    "Roles": {"authenticated": {"Fn::GetAtt": [ROLE, "Arn"]}},
                },
            },
        },
        "Outputs": {
            "BucketName": {"Value": {"Ref": BUCKET}},
            "UserPoolId": {"Value": {"Ref": USER_POOL}},
            "ClientId": {"Value": {"Ref": USER_POOL_CLIENT}},
            "IdentityPoolId": {"Value": {"Ref": IDENTITY_POOL}},
            "ProviderName": {"Value": {"Fn::GetAtt": [USER_POOL, "ProviderName"]}},
            "PrincipalTagRef": {"Value": {"Ref": PRINCIPAL_TAG}},
            "RoleArn": {"Value": {"Fn::GetAtt": [ROLE, "Arn"]}},
        },
    })
    .to_string()
}

/// One awsJson call to an owning service, addressed at and signed for `region`'s own endpoint
/// the way a client's SDK addresses it: the HTTP status and the parsed answer.
async fn aws_json_in(
    router: &MultiServiceRouter,
    region: &str,
    service: (&str, &str),
    operation: &str,
    request: &Value,
) -> (u16, Value) {
    let (signing_name, target_prefix) = service;
    let http_request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{signing_name}.{region}.amazonaws.com/"))
        .header("host", format!("{signing_name}.{region}.amazonaws.com"))
        .header("content-type", AWS_JSON_1_1)
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={AMBIENT_ACCESS_KEY_ID}/20260101/{region}/\
                 {signing_name}/aws4_request, SignedHeaders=host;x-amz-target, \
                 Signature=0123456789abcdef"
            ),
        )
        .body(bytes::Bytes::from(request.to_string()))
        .expect("a well-formed awsJson request");
    let response = router.dispatch(http_request).await;
    let status_code = response.status().as_u16();
    let document: Value = serde_json::from_slice(&response.into_body()).unwrap_or(Value::Null);
    (status_code, document)
}

/// One Amazon S3 request of this suite, addressed at and signed for `region`'s own endpoint as
/// the account's own published credential — the target's one S3 caller
/// ([`crate::stack_resource_provisioning::s3_in`]).
async fn s3(
    router: &MultiServiceRouter,
    region: &str,
    method: &str,
    path: &str,
) -> crate::stack_resource_provisioning::S3Answer {
    s3_in(router, region, AMBIENT_ACCESS_KEY_ID, method, path, &[]).await
}

/// The `(LogicalResourceId, ResourceStatus)` pairs the stack reports, so a failure names the
/// resource that did not come up.
async fn resource_statuses(
    router: &MultiServiceRouter,
    region: &str,
    stack: &str,
) -> Vec<(String, String)> {
    let (_, body) = call_in(
        router,
        region,
        "DescribeStackResources",
        &[member("StackName", stack)],
    )
    .await;
    xml_blocks(&body, "member")
        .iter()
        .map(|entry| {
            (
                xml_text(entry, "LogicalResourceId").unwrap_or_default(),
                xml_text(entry, "ResourceStatus").unwrap_or_default(),
            )
        })
        .collect()
}

/// One output of the settled stack, which every row reads several of.
fn published(case: &str, described: &str, key: &str) -> String {
    output_value(described, key)
        .unwrap_or_else(|| panic!("case {case:?}: expected the stack to publish {key}: {described}"))
}

#[tokio::test]
async fn the_principal_tag_estate_deploys_beside_its_bucket_in_every_region() {
    for region in REGIONS {
        let case = region;
        let names = names(region);
        let (stack, bucket, role) = (&names.stack, &names.bucket, &names.role);
        let router = router();

        // ---- the deployment itself ----
        let (code, created) = call_in(
            &router,
            region,
            "CreateStack",
            &[
                member("StackName", stack),
                member("TemplateBody", &template(&names)),
                member("Capabilities.member.1", NAMED_IAM),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );
        let described = settled_stack_in(case, &router, region, stack).await;
        let reached = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            reached,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the estate to complete, got {reached:?} with the resources \
             {:?}, the bucket's own failure {:?} and {described}",
            resource_statuses(&router, region, stack).await,
            resource_event_reason_in(
                &router,
                region,
                stack,
                BUCKET,
                resource_status::CREATE_FAILED
            )
            .await,
        );
        for (logical, reported) in resource_statuses(&router, region, stack).await {
            assert_eq!(
                reported,
                resource_status::CREATE_COMPLETE,
                "case {case:?}: expected {logical} to be created, got {reported:?}"
            );
        }

        // ---- the object store holds the bucket, in the Region the stack was deployed in ----
        assert_eq!(
            published(case, &described, "BucketName"),
            *bucket,
            "case {case:?}: expected the bucket's Ref to be its name"
        );
        let located = s3(&router, region, "GET", &format!("/{bucket}?location")).await;
        assert_eq!(
            located.status, 200,
            "case {case:?}: expected the object store to answer for the deployed bucket at that \
             Region's endpoint, got HTTP {} with {}",
            located.status, located.body
        );
        let constraint = xml_blocks(&located.body, "LocationConstraint")
            .into_iter()
            .next()
            .unwrap_or_default();
        let expected_constraint = match region == REGION {
            // "Buckets in Region us-east-1 have a LocationConstraint of null."
            true => String::new(),
            false => region.to_string(),
        };
        assert_eq!(
            constraint, expected_constraint,
            "case {case:?}: expected the bucket's location constraint to be \
             {expected_constraint:?}, got {}",
            located.body
        );
        // ...and the follow-up call that addresses the bucket the create had just made reached
        // it too, which is the call a mis-addressed endpoint refuses.
        let tagged = s3(&router, region, "GET", &format!("/{bucket}?tagging")).await;
        assert_eq!(
            tagged.status, 200,
            "case {case:?}: expected the deployed bucket's tag set to be readable, got HTTP {} \
             with {}",
            tagged.status, tagged.body
        );
        let carried = xml_blocks(&tagged.body, "Tag").iter().any(|entry| {
            xml_text(entry, "Key").as_deref() == Some(BUCKET_TAG_KEY)
                && xml_text(entry, "Value").as_deref() == Some(BUCKET_TAG_VALUE)
        });
        assert!(
            carried,
            "case {case:?}: expected the deployed bucket to carry \
             {BUCKET_TAG_KEY}={BUCKET_TAG_VALUE}, got {}",
            tagged.body
        );

        // ---- Amazon Cognito user pools holds the pool and its app client ----
        let user_pool_id = published(case, &described, "UserPoolId");
        let client_id = published(case, &described, "ClientId");
        let (code, pool) = aws_json_in(
            &router,
            region,
            COGNITO_IDP,
            "DescribeUserPool",
            &json!({"UserPoolId": user_pool_id}),
        )
        .await;
        assert_eq!(
            (code, pool["UserPool"]["Id"].as_str()),
            (200, Some(user_pool_id.as_str())),
            "case {case:?}: expected the user pool the stack created to be readable, got {code} \
             with {pool}"
        );
        let (code, client) = aws_json_in(
            &router,
            region,
            COGNITO_IDP,
            "DescribeUserPoolClient",
            &json!({"UserPoolId": user_pool_id, "ClientId": client_id}),
        )
        .await;
        assert_eq!(
            (code, client["UserPoolClient"]["ClientId"].as_str()),
            (200, Some(client_id.as_str())),
            "case {case:?}: expected the app client the stack created to be readable, got {code} \
             with {client}"
        );

        // ---- Amazon Cognito Identity holds the identity pool, keyed by the provider name the
        // stack published for the user pool ----
        let identity_pool_id = published(case, &described, "IdentityPoolId");
        let provider_name = published(case, &described, "ProviderName");
        assert!(
            provider_name.ends_with(&format!("/{user_pool_id}")),
            "case {case:?}: expected the published provider name to address the pool the stack \
             created, got {provider_name:?}"
        );
        let (code, identity_pool) = aws_json_in(
            &router,
            region,
            COGNITO_IDENTITY,
            "DescribeIdentityPool",
            &json!({"IdentityPoolId": identity_pool_id}),
        )
        .await;
        assert_eq!(
            (code, identity_pool["IdentityPoolId"].as_str()),
            (200, Some(identity_pool_id.as_str())),
            "case {case:?}: expected the identity pool the stack created to be readable, got \
             {code} with {identity_pool}"
        );
        let federated = &identity_pool["CognitoIdentityProviders"][0];
        assert_eq!(
            (
                federated["ProviderName"].as_str(),
                federated["ClientId"].as_str()
            ),
            (Some(provider_name.as_str()), Some(client_id.as_str())),
            "case {case:?}: expected the identity pool to federate the published provider and \
             client, got {identity_pool}"
        );

        // ---- the principal-tag mapping is really set, addressed by the pair the stack
        // published for it ----
        let pair = published(case, &described, "PrincipalTagRef");
        assert_eq!(
            pair,
            format!("{identity_pool_id}|{provider_name}"),
            "case {case:?}: expected the mapping's Ref to be the pair it is addressed by"
        );
        let (code, mapping) = aws_json_in(
            &router,
            region,
            COGNITO_IDENTITY,
            "GetPrincipalTagAttributeMap",
            &json!({
                "IdentityPoolId": identity_pool_id,
                "IdentityProviderName": provider_name,
            }),
        )
        .await;
        assert_eq!(
            (
                code,
                mapping["UseDefaults"].as_bool(),
                mapping["PrincipalTags"][PRINCIPAL_TAG_KEY].as_str()
            ),
            (200, Some(false), Some(PRINCIPAL_TAG_ATTRIBUTE)),
            "case {case:?}: expected the declared principal-tag mapping to be in force, got \
             {code} with {mapping}"
        );

        // ---- and the role the pool attaches for authenticated identities, whose policy names
        // the bucket `Fn::GetAtt` resolved ----
        let role_arn = published(case, &described, "RoleArn");
        let (code, roles) = aws_json_in(
            &router,
            region,
            COGNITO_IDENTITY,
            "GetIdentityPoolRoles",
            &json!({"IdentityPoolId": identity_pool_id}),
        )
        .await;
        assert_eq!(
            (code, roles["Roles"]["authenticated"].as_str()),
            (200, Some(role_arn.as_str())),
            "case {case:?}: expected the identity pool to hold the attached role, got {code} \
             with {roles}"
        );
        let (code, body) = iam(
            &router,
            "GetRolePolicy",
            &[("RoleName", role), ("PolicyName", TENANT_POLICY)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected GetRolePolicy({role:?}, {TENANT_POLICY:?}) to answer, got \
             {code} {body}"
        );
        let document = xml_policy_document(&body, "PolicyDocument").unwrap_or_else(|| {
            panic!("case {case:?}: expected the inline policy's document, got {body}")
        });
        let gated = format!("arn:aws:s3:::{bucket}/tenant/${{aws:PrincipalTag/tenant}}/*");
        assert!(
            document.contains(&gated),
            "case {case:?}: expected the policy IAM holds to gate {gated:?}, got {document:?}"
        );
        for unresolved in [BUCKET, "Fn::"] {
            assert!(
                !document.contains(unresolved),
                "case {case:?}: expected no {unresolved:?} left in the policy IAM holds, got \
                 {document:?}"
            );
        }
    }
}
