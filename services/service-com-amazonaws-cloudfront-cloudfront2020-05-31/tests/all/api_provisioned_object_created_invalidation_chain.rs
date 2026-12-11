// SPDX-License-Identifier: CC0-1.0

//! The S3 `Object Created` -> EventBridge -> Lambda -> `CreateInvalidation` chain whose FUNCTION a
//! client uploaded itself: the deployment package is a `.zip` this suite writes, handed to
//! `lambda:CreateFunction`, and the distribution the handler invalidates is named by that
//! function's own `Environment`.
//!
//! RULE: every hop of a published object event is decided from the state the DECIDING service
//! holds at the instant the event is published — the bucket's `EventBridgeConfiguration`
//! ("enables delivery of events to Amazon EventBridge",
//! `NotificationConfiguration$EventBridgeConfiguration`), the rule's own `EventPattern` against
//! the envelope the write published (`source` `aws.s3`, `detail-type` `Object Created`,
//! `resources` naming the bucket's ARN and `detail.bucket.name` its name, `detail.object.key` the
//! written key), the target function's own resource-based policy ("for Lambda functions …
//! EventBridge relies on resource-based policies", `PutTargets`), and the identity policy in
//! force on the execution role the handler's own call is made under — and by NOTHING about how
//! the function was provisioned or how its handler is written: a function whose code a client
//! uploaded as a `.zip` through `CreateFunction`, reading what it invalidates out of its
//! `Environment`, runs on the same handover as any other. A fault in one hop withholds the event
//! published while it stands, and the SAME write made after the repair carries all the way
//! through, leaving CloudFront's own record: `ListInvalidations` reports the invalidation and
//! `GetInvalidation` reads it back under that `Id` with the batch's own `Paths` and a `Status`
//! that is `InProgress` until the batch has finished and `Completed` after it ("when the
//! invalidation batch is finished, the status is `Completed`",
//! `smithy_query(query="shape",shape="Invalidation")`).
//!
//! The sibling suites of this chain in `core/router/tests/all/` drive it with the function
//! declared by a CloudFormation estate, because that test crate's manifest is pinned and can take
//! no archive writer — so none of them can say whether a package a CLIENT uploaded, an
//! environment variable a client set, and a handler written the way the published guidance for
//! this pipeline writes one carry the same weight. This suite is the one that can: the archive
//! writer is already a dev-dependency here, so the function is created exactly the way a client
//! creates one — through the one packaging step this crate's suites share
//! ([`crate::edge_lambda_url_origin::package_of`]) — and every other service of the chain is
//! mounted on the same engine — Amazon S3
//! for the object and the bucket's configuration, EventBridge for the pattern match and the
//! handover, Lambda for the resource-based policy and the running handler, IAM for the execution
//! role and its grant, and this service for the invalidation.
//!
//! The rows differ along what the rule generalises over: WHICH hop is broken and then repaired
//! (the function's own resource-based policy with no statement at all, the rule's `EventPattern`
//! scoped to another bucket, and the execution role's identity policy with no
//! `cloudfront:CreateInvalidation` grant), WHICH member of the envelope the rule is scoped to the
//! bucket by (`detail.bucket.name` and `resources`), HOW the handler reads the key and mints the
//! batch's `CallerReference`, and the FORM of the written key — which is what the invalidated
//! path is made of (a key under a prefix, and deeply nested ones carrying dots and dashes). Each
//! row carries its own control: the key written while the fault stood, which the repair must
//! still invalidate nothing for.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::distribution_lifecycle::{
    call, get_invalidation, lambda_client, Answer, API_VERSION,
};
use crate::edge_lambda_url_origin::package_of;

/// The Region every call of this suite is made for.
const REGION: &str = "us-east-1";

/// The `source` and `detail-type` of the event a write into an EventBridge-enabled bucket
/// publishes, which is what each row's rule matches on.
const S3_SOURCE: &str = "aws.s3";
const OBJECT_CREATED: &str = "Object Created";

/// The service principal EventBridge hands a function target over as, the action a grant for it
/// has to name, and the principal a function's execution role has to admit.
const EVENTS_PRINCIPAL: &str = "events.amazonaws.com";
const INVOKE_ACTION: &str = "lambda:InvokeFunction";
const LAMBDA_PRINCIPAL: &str = "lambda.amazonaws.com";

/// The action the handler's own submission performs, which its execution role has to allow.
const INVALIDATE_ACTION: &str = "cloudfront:CreateInvalidation";

/// The name of the inline policy a role carries its invalidation grant under.
const ROLE_POLICY: &str = "invalidate-the-distribution";

/// The two `Status` values an invalidation is reported under: the transient one a batch that has
/// not finished carries, and the terminal one the model's own documentation names.
const IN_PROGRESS: &str = "InProgress";
const COMPLETED: &str = "Completed";

/// The bucket a row's broken pattern is scoped to: one no bucket of this suite has, so the
/// pattern names a bucket no event published here can carry.
const ANOTHER_BUCKET: &str = "api-provisioned-invalidation-some-other-bucket";

/// The environment variable every handler below reads the distribution it invalidates out of.
const DISTRIBUTION_VARIABLE: &str = "DISTRIBUTION_ID";

/// How long a row's observable end state is waited for, how long the half that must observe
/// NOTHING keeps looking, and how often either looks again.
///
/// Generous: no row measures a deadline, only the outcome. The quiet window rests on the re-check
/// at the end of each row as well — an invalidation that arrived late would be found by it — so
/// neither half of a row depends on how fast this host runs.
const DELIVERY_BUDGET: Duration = Duration::from_secs(60);
const QUIET_BUDGET: Duration = Duration::from_secs(5);
const LOOK_AGAIN: Duration = Duration::from_millis(250);

/// A handler that reads the written key straight off the event and makes the batch's
/// `CallerReference` the event's own id, so the invalidation a row reads back is the one the event
/// it published drove.
const EVENT_ID_REFERENCE: &str = r#"
import os

import boto3

CLIENT = boto3.client("cloudfront")


def lambda_handler(event, context):
    key = event["detail"]["object"]["key"]
    submitted = CLIENT.create_invalidation(
        DistributionId=os.environ["DISTRIBUTION_ID"],
        InvalidationBatch={
            "Paths": {"Quantity": 1, "Items": ["/" + key]},
            "CallerReference": event["id"],
        },
    )
    return {"id": submitted["Invalidation"]["Id"]}
"#;

/// A handler that unquotes the key the way the published S3-event samples do and mints the
/// reference itself.
const UNQUOTED_KEY_REFERENCE: &str = r#"
import os
import uuid
from urllib.parse import unquote_plus

import boto3

CLIENT = boto3.client("cloudfront")


def lambda_handler(event, context):
    key = unquote_plus(event["detail"]["object"]["key"])
    submitted = CLIENT.create_invalidation(
        DistributionId=os.environ["DISTRIBUTION_ID"],
        InvalidationBatch={
            "Paths": {"Quantity": 1, "Items": ["/" + key]},
            "CallerReference": str(uuid.uuid4()),
        },
    )
    return {"status": submitted["Invalidation"]["Status"]}
"#;

/// A handler that makes the batch's reference the request id of the run it was handed the event
/// in, and keeps a module-level client across runs.
const REQUEST_ID_REFERENCE: &str = r#"
import json
import os

import boto3

CLIENT = boto3.client("cloudfront")
DISTRIBUTION = os.environ["DISTRIBUTION_ID"]


def lambda_handler(event, context):
    key = event["detail"]["object"]["key"]
    submitted = CLIENT.create_invalidation(
        DistributionId=DISTRIBUTION,
        InvalidationBatch={
            "Paths": {"Quantity": 1, "Items": ["/" + key]},
            "CallerReference": context.aws_request_id,
        },
    )
    return json.dumps({"id": submitted["Invalidation"]["Id"]})
"#;

/// The ARN of a bucket, which is what an `aws.s3` event's envelope lists under `resources`.
fn bucket_arn(bucket: &str) -> String {
    format!("arn:aws:s3:::{bucket}")
}

/// The trust policy a function's execution role carries.
fn trust_policy() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": LAMBDA_PRINCIPAL},
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// The inline policy that lets the handler submit an invalidation of `distribution_arn` — the
/// resource the submission is judged against being the distribution's own ARN, the one CloudFront
/// hands a client back.
fn invalidation_policy(distribution_arn: &str) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": [INVALIDATE_ACTION],
            "Resource": distribution_arn,
        }],
    })
    .to_string()
}

// ---------------------------------------------------------------------------
// The emulator and what each service stages in it
// ---------------------------------------------------------------------------

/// This service, Amazon S3, EventBridge, Lambda, IAM and the token service over ONE shared
/// engine, with a callback into the same router: the event is S3's, the pattern match and the
/// handover EventBridge's, the resource-based policy and the running handler Lambda's, the
/// execution role and its grant IAM's, and the invalidation this service's own.
struct Chain {
    router: MultiServiceRouter,
    callback: EmbeddedEmulator,
}

impl Chain {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_cloudfront_cloudfront2020_05_31::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_eventbridge_awsevents::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(
            service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        let callback = EmbeddedEmulator::from_router(router.clone());
        Self { router, callback }
    }

    /// The Amazon S3 client, built by the one shared constructor over the in-process callback.
    fn s3(&self) -> ::aws_sdk_s3::Client {
        ::service_common::s3_client::s3_client(&self.callback, REGION)
    }

    /// The IAM client, built by the one shared constructor over the same callback.
    fn iam(&self) -> ::aws_sdk_iam::Client {
        ::service_common::iam_client::iam_client_through(&self.callback, REGION)
    }

    /// The Lambda client, built by this crate's one test-side constructor over the same
    /// callback.
    fn lambda(&self) -> ::aws_sdk_lambda::Client {
        lambda_client(&self.callback, REGION)
    }

    /// The EventBridge client, built by the one shared constructor over the same callback, so
    /// the rule and the target this suite writes travel the hop every in-process publication of
    /// this workspace does.
    fn events(&self) -> ::aws_sdk_eventbridge::Client {
        ::service_common::eventbridge_client::eventbridge_client(&self.callback, REGION)
    }

    /// `events:PutRule` carrying `pattern`, ENABLED: the ARN EventBridge minted for the rule,
    /// which is what a grant for the handover is scoped to.
    async fn rule(&self, case: &str, name: &str, pattern: &str) -> String {
        let ruled = self
            .events()
            .put_rule()
            .name(name)
            .event_pattern(pattern)
            .state(::aws_sdk_eventbridge::types::RuleState::Enabled)
            .send()
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: PutRule({name:?}): {error:?}"));
        ruled
            .rule_arn()
            .map(ToString::to_string)
            .filter(|arn| !arn.is_empty())
            .unwrap_or_else(|| panic!("case {case:?}: PutRule({name:?}) reports no RuleArn"))
    }

    /// `events:PutTargets` wiring the function `target_arn` to the rule `name`.
    async fn target(&self, case: &str, name: &str, target_arn: &str) {
        let wired = self
            .events()
            .put_targets()
            .rule(name)
            .targets(
                ::aws_sdk_eventbridge::types::Target::builder()
                    .id("function-target")
                    .arn(target_arn)
                    .build()
                    .unwrap_or_else(|error| {
                        panic!("case {case:?}: the target is not one EventBridge accepts: {error}")
                    }),
            )
            .send()
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: PutTargets({name:?}): {error:?}"));
        assert_eq!(
            wired.failed_entry_count(),
            0,
            "case {case:?}: PutTargets must wire the function target, got {:?}",
            wired.failed_entries()
        );
    }

    /// `s3:CreateBucket` followed by the `PutBucketNotificationConfiguration` that enables
    /// EventBridge delivery for it, and the read-back that proves the configuration is in force.
    async fn event_bridge_bucket(&self, case: &str, bucket: &str) {
        let s3 = self.s3();
        s3.create_bucket()
            .bucket(bucket)
            .send()
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: CreateBucket({bucket:?}): {error:?}"));
        s3.put_bucket_notification_configuration()
            .bucket(bucket)
            .notification_configuration(
                ::aws_sdk_s3::types::NotificationConfiguration::builder()
                    .event_bridge_configuration(
                        ::aws_sdk_s3::types::EventBridgeConfiguration::builder().build(),
                    )
                    .build(),
            )
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: PutBucketNotificationConfiguration({bucket:?}): {error:?}")
            });
        let read = s3
            .get_bucket_notification_configuration()
            .bucket(bucket)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: GetBucketNotificationConfiguration({bucket:?}): {error:?}")
            });
        assert!(
            read.event_bridge_configuration().is_some(),
            "case {case:?}: the bucket {bucket:?} must report its EventBridgeConfiguration at \
             once, got {read:?}"
        );
    }

    /// `cloudfront:CreateDistribution` over `bucket` as a plain S3 origin: the distribution's id
    /// and the ARN CloudFront minted for it.
    async fn distribution(&self, case: &str, bucket: &str) -> (String, String) {
        let config = format!(
            "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
             <CallerReference>api-provisioned-{bucket}</CallerReference>\
             <Comment>api-provisioned invalidation chain</Comment>\
             <Enabled>true</Enabled>\
             <Origins><Quantity>1</Quantity><Items><Origin>\
             <Id>origin-bucket</Id>\
             <DomainName>{bucket}.s3.{REGION}.amazonaws.com</DomainName>\
             <S3OriginConfig><OriginAccessIdentity></OriginAccessIdentity></S3OriginConfig>\
             </Origin></Items></Origins>\
             <DefaultCacheBehavior><TargetOriginId>origin-bucket</TargetOriginId>\
             <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>\
             <ForwardedValues><QueryString>false</QueryString>\
             <Cookies><Forward>none</Forward></Cookies></ForwardedValues>\
             <MinTTL>0</MinTTL></DefaultCacheBehavior>\
             </DistributionConfig>"
        );
        let created = call(
            &self.router,
            "POST",
            &format!("/{API_VERSION}/distribution"),
            Some(&config),
            None,
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: CreateDistribution must answer 201, got {} with {}",
            created.status, created.raw
        );
        let root = created.root();
        let id = root
            .find_text("Id")
            .unwrap_or_else(|| panic!("case {case:?}: the created distribution reports no Id"))
            .to_string();
        let arn = root
            .find_text("ARN")
            .unwrap_or_else(|| panic!("case {case:?}: the created distribution reports no ARN"))
            .to_string();
        (id, arn)
    }

    /// `iam:CreateRole` trusted by Lambda: the role ARN the function runs as.
    async fn execution_role(&self, case: &str, name: &str) -> String {
        let created = self
            .iam()
            .create_role()
            .role_name(name)
            .assume_role_policy_document(trust_policy())
            .send()
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: CreateRole({name:?}): {error:?}"));
        created
            .role()
            .map(|role| role.arn().to_string())
            .unwrap_or_else(|| panic!("case {case:?}: the created role {name:?} reports no ARN"))
    }

    /// `iam:PutRolePolicy` writing the invalidation grant onto `role`.
    async fn grant_invalidation(&self, case: &str, role: &str, distribution_arn: &str) {
        self.iam()
            .put_role_policy()
            .role_name(role)
            .policy_name(ROLE_POLICY)
            .policy_document(invalidation_policy(distribution_arn))
            .send()
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: PutRolePolicy({role:?}): {error:?}"));
    }

    /// `lambda:CreateFunction` over the UPLOADED package, naming the distribution it invalidates
    /// in the function's own environment, and the wait for the state the clock owes it: the
    /// function ARN a target names.
    async fn uploaded_function(
        &self,
        case: &str,
        name: &str,
        role_arn: &str,
        distribution: &str,
        source: &str,
    ) -> String {
        let created = self
            .lambda()
            .create_function()
            .function_name(name)
            .role(role_arn)
            .runtime(::aws_sdk_lambda::types::Runtime::Python312)
            .handler("index.lambda_handler")
            .environment(
                ::aws_sdk_lambda::types::Environment::builder()
                    .variables(DISTRIBUTION_VARIABLE, distribution)
                    .build(),
            )
            .code(
                ::aws_sdk_lambda::types::FunctionCode::builder()
                    .zip_file(::aws_smithy_types::Blob::new(package_of(source)))
                    .build(),
            )
            .send()
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: CreateFunction({name:?}): {error:?}"));
        let arn = created
            .function_arn()
            .map(ToString::to_string)
            .filter(|arn| !arn.is_empty())
            .unwrap_or_else(|| panic!("case {case:?}: the created function reports no ARN"));

        // A handover needs the function Active, which is a span the service owes: the CONDITION is
        // what is waited for, never a span of the host's clock.
        let deadline = Instant::now() + DELIVERY_BUDGET;
        loop {
            let configuration = self
                .lambda()
                .get_function_configuration()
                .function_name(name)
                .send()
                .await
                .unwrap_or_else(|error| {
                    panic!("case {case:?}: GetFunctionConfiguration({name:?}): {error:?}")
                });
            let state = configuration
                .state()
                .map(|state| state.as_str().to_string())
                .unwrap_or_default();
            if state == "Active" {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the function {name:?} never reached Active, last {state:?}"
            );
            ::tokio::time::sleep(LOOK_AGAIN).await;
        }
        arn
    }

    /// `lambda:AddPermission` for the EventBridge service principal, scoped to `rule_arn` — the
    /// statement a rule's handover of a matched event to a function target needs.
    async fn grant_events_invoke(&self, case: &str, function: &str, rule_arn: &str) {
        self.lambda()
            .add_permission()
            .function_name(function)
            .statement_id("events-invoke")
            .action(INVOKE_ACTION)
            .principal(EVENTS_PRINCIPAL)
            .source_arn(rule_arn)
            .send()
            .await
            .unwrap_or_else(|error| panic!("case {case:?}: AddPermission({function:?}): {error:?}"));
    }

    /// `s3:PutObject` of one key, which is what publishes the event.
    async fn put_object(&self, case: &str, bucket: &str, key: &str) {
        self.s3()
            .put_object()
            .bucket(bucket)
            .key(key)
            .body(::aws_sdk_s3::primitives::ByteStream::from(
                b"api-provisioned-object".to_vec(),
            ))
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: PutObject({bucket:?}, {key:?}): {error:?}")
            });
    }

    /// The invalidation of `distribution` whose batch names `path`, looked for until `budget` runs
    /// out: its id, the paths it carries and the status it reports, read through
    /// `ListInvalidations` and then `GetInvalidation`.
    ///
    /// `None` where no such invalidation turned up inside the budget — which is what the half of a
    /// row that must observe NOTHING asserts.
    async fn invalidation_for(
        &self,
        distribution: &str,
        path: &str,
        budget: Duration,
    ) -> Option<(String, Vec<String>, String)> {
        let deadline = Instant::now() + budget;
        loop {
            for id in self.listed_invalidations(distribution).await {
                let read = get_invalidation(&self.router, distribution, &id).await;
                assert_eq!(
                    read.status, 200,
                    "GetInvalidation({distribution:?}, {id:?}) must answer 200 for an \
                     invalidation the listing reports, got {} with {}",
                    read.status, read.raw
                );
                let (paths, status) = read_batch(&read);
                if paths.iter().any(|item| item == path) {
                    return Some((id, paths, status));
                }
            }
            if Instant::now() >= deadline {
                return None;
            }
            ::tokio::time::sleep(LOOK_AGAIN).await;
        }
    }

    /// The ids `ListInvalidations` reports for `distribution`.
    async fn listed_invalidations(&self, distribution: &str) -> Vec<String> {
        let listed = call(
            &self.router,
            "GET",
            &format!("/{API_VERSION}/distribution/{distribution}/invalidation"),
            None,
            None,
        )
        .await;
        if listed.status != 200 {
            return Vec::new();
        }
        listed
            .root()
            .at("Items")
            .map(|items| {
                items
                    .children_named("InvalidationSummary")
                    .iter()
                    .filter_map(|summary| summary.text_at("Id").map(ToString::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// The paths and the status one `GetInvalidation` answer carries.
fn read_batch(answer: &Answer) -> (Vec<String>, String) {
    let root = answer.root();
    let status = root.find_text("Status").unwrap_or_default().to_string();
    let paths = root
        .descendant("Paths")
        .and_then(|paths| paths.at("Items"))
        .map(|items| {
            items
                .children_named("Path")
                .iter()
                .map(|path| path.text().to_string())
                .collect()
        })
        .unwrap_or_default();
    (paths, status)
}

// ---------------------------------------------------------------------------
// The rows
// ---------------------------------------------------------------------------

/// WHICH member of the published envelope a row's rule scopes itself to the source bucket by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// `resources`, which lists the bucket's own ARN.
    Resources,
    /// `detail.bucket.name`, the bucket's name nested inside the event's detail.
    DetailBucketName,
}

impl Scope {
    /// The pattern a rule carries to match this chain's events scoped to `bucket`: the source, the
    /// detail-type and this scope's own member.
    fn pattern(self, bucket: &str) -> String {
        let mut pattern = json!({"source": [S3_SOURCE], "detail-type": [OBJECT_CREATED]});
        match self {
            Self::Resources => pattern["resources"] = json!([bucket_arn(bucket)]),
            Self::DetailBucketName => pattern["detail"] = json!({"bucket": {"name": [bucket]}}),
        }
        pattern.to_string()
    }
}

/// Which hop of the chain a row breaks and then repairs, each with the API call that repairs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fault {
    /// The function carries no resource-based statement for the EventBridge principal, so the
    /// rule's handover is withheld by the function's own policy; the repair is
    /// `lambda:AddPermission`.
    NoInvokeGrant,
    /// The rule's pattern names ANOTHER bucket under the member it is scoped by, so this bucket's
    /// event matches nothing; the repair is an `events:PutRule` carrying this bucket's own.
    PatternNamesAnotherBucket,
    /// The execution role carries no statement allowing the invalidation, so the handler RUNS and
    /// its own call is refused; the repair is an `iam:PutRolePolicy`.
    RoleWithholdsTheInvalidation,
}

/// One row: its bucket, rule, function and role, the keys on either side of the repair, the
/// handler its uploaded package carries, which envelope member its rule is scoped by, and the hop
/// it breaks.
struct Row {
    case: &'static str,
    bucket: &'static str,
    rule: &'static str,
    function: &'static str,
    role: &'static str,
    before: &'static str,
    after: &'static str,
    handler: &'static str,
    scope: Scope,
    fault: Fault,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the uploaded function carries no events.amazonaws.com invoke grant",
            bucket: "api-provisioned-no-grant-origin",
            rule: "api-provisioned-no-grant-rule",
            function: "api-provisioned-no-grant-fn",
            role: "api-provisioned-no-grant-role",
            before: "no-permission/object.txt",
            after: "with-permission/object.txt",
            handler: EVENT_ID_REFERENCE,
            scope: Scope::DetailBucketName,
            fault: Fault::NoInvokeGrant,
        },
        Row {
            case: "the rule's pattern names another bucket's ARN",
            bucket: "api-provisioned-wrong-arn-origin",
            rule: "api-provisioned-wrong-arn-rule",
            function: "api-provisioned-wrong-arn-fn",
            role: "api-provisioned-wrong-arn-role",
            before: "wrong-arn/object.txt",
            after: "right-arn/deeply/nested.dir/file-v2.0.txt",
            handler: UNQUOTED_KEY_REFERENCE,
            scope: Scope::Resources,
            fault: Fault::PatternNamesAnotherBucket,
        },
        Row {
            case: "the execution role withholds the invalidation the handler submits",
            bucket: "api-provisioned-no-role-grant-origin",
            rule: "api-provisioned-no-role-grant-rule",
            function: "api-provisioned-no-role-grant-fn",
            role: "api-provisioned-no-role-grant-role",
            before: "ungranted/object.txt",
            after: "granted/a.b-c/object-v3.txt",
            handler: REQUEST_ID_REFERENCE,
            scope: Scope::Resources,
            fault: Fault::RoleWithholdsTheInvalidation,
        },
    ]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_uploaded_function_carries_the_chain_once_its_broken_hop_is_repaired() {
    for row in rows() {
        let case = row.case;
        let chain = Chain::new();

        chain.event_bridge_bucket(case, row.bucket).await;
        let (distribution, distribution_arn) = chain.distribution(case, row.bucket).await;
        let role_arn = chain.execution_role(case, row.role).await;
        // Every row but the one that breaks the IAM hop carries its invalidation grant from the
        // start: the hop it breaks is another one.
        if row.fault != Fault::RoleWithholdsTheInvalidation {
            chain
                .grant_invalidation(case, row.role, &distribution_arn)
                .await;
        }
        let function_arn = chain
            .uploaded_function(case, row.function, &role_arn, &distribution, row.handler)
            .await;

        // The rule, carrying the pattern this row starts with: the bucket's own where the fault is
        // elsewhere, and another bucket's where the fault is the pattern.
        let scoped_to = if row.fault == Fault::PatternNamesAnotherBucket {
            ANOTHER_BUCKET
        } else {
            row.bucket
        };
        let rule_arn = chain
            .rule(case, row.rule, &row.scope.pattern(scoped_to))
            .await;

        chain.target(case, row.rule, &function_arn).await;

        // Likewise for the invoke grant: only the row that breaks the function's own policy starts
        // without it.
        if row.fault != Fault::NoInvokeGrant {
            chain
                .grant_events_invoke(case, row.function, &rule_arn)
                .await;
        }

        // The write made while the fault stands reaches no invalidation. This window is a BOUND on
        // the wait, not a measurement: a delivery that arrived after it would still be caught by
        // the re-check at the end of the row, which is why that re-check has to stay.
        chain.put_object(case, row.bucket, row.before).await;
        let withheld_path = format!("/{}", row.before);
        let withheld = chain
            .invalidation_for(&distribution, &withheld_path, QUIET_BUDGET)
            .await;
        assert!(
            withheld.is_none(),
            "case {case:?}: the chain is broken, so the write of {:?} must invalidate nothing, got \
             {withheld:?}",
            row.before
        );

        // The repair, which touches ONLY the hop the row broke — through the API that owns it.
        match row.fault {
            Fault::NoInvokeGrant => {
                chain
                    .grant_events_invoke(case, row.function, &rule_arn)
                    .await;
            }
            Fault::PatternNamesAnotherBucket => {
                chain
                    .rule(case, row.rule, &row.scope.pattern(row.bucket))
                    .await;
            }
            Fault::RoleWithholdsTheInvalidation => {
                chain
                    .grant_invalidation(case, row.role, &distribution_arn)
                    .await;
            }
        }

        // BACKED: the invalidation is CloudFront's own record, read through `ListInvalidations` and
        // `GetInvalidation` rather than out of anything the handler said.
        chain.put_object(case, row.bucket, row.after).await;
        let wanted = format!("/{}", row.after);
        let carried = chain
            .invalidation_for(&distribution, &wanted, DELIVERY_BUDGET)
            .await;
        let Some((id, paths, status)) = carried else {
            panic!(
                "case {case:?}: the repaired chain must invalidate {wanted:?} for the write of \
                 {:?}, got nothing",
                row.after
            )
        };
        assert_eq!(
            paths,
            vec![wanted.clone()],
            "case {case:?}: the invalidation {id:?} must carry exactly the written key's path, got \
             {paths:?}"
        );
        assert!(
            status == IN_PROGRESS || status == COMPLETED,
            "case {case:?}: the invalidation {id:?} must report {IN_PROGRESS} or {COMPLETED}, got \
             {status:?}"
        );

        // The row's own control: the key written while the fault stood is still invalidated by
        // nothing, so the repair carried the NEXT event and re-delivered none.
        let re_checked = chain
            .invalidation_for(&distribution, &withheld_path, Duration::ZERO)
            .await;
        assert!(
            re_checked.is_none(),
            "case {case:?}: the repair must not invalidate {withheld_path:?}, which was written \
             while the chain was broken, got {re_checked:?}"
        );
    }
}
