// SPDX-License-Identifier: CC0-1.0

//! Physical resources of an app version, end to end over HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with a
//! restJson1 request — and asserts the response BODY, not just the status.
//!
//! The rule under test: `CreateAppVersionResource` persists the physical resource
//! the request describes in the addressed application's DRAFT version, identified
//! by the whole `logicalResourceId`, deriving the `physicalResourceId`'s `type`
//! from the identifier's form (`Arn` for an ARN, `Native` otherwise) and its owning
//! region/account from the request, failing that from the identifier when it is
//! an ARN, and failing that from the caller's own region and account; naming the
//! resource by its logical identifier when the request names none; and binding each
//! `appComponents` name to the draft's component of that name, creating one when the
//! draft holds none; a later
//! `DescribeAppVersionResource` of the same `appArn`/`appVersion`, addressed by any
//! ONE of `resourceName`, `logicalResourceId` or `physicalResourceId`, returns that
//! stored resource member-for-member, and each link of the path that does not
//! resolve is refused with the modelled 404. A resource belongs to a SET of
//! components, so a repeated name binds once, and a request naming more than one
//! app version holds is refused.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_resiliencehub_awsresiliencehub::state::{
    DRAFT_APP_VERSION, MAX_APP_COMPONENTS_PER_APP_VERSION,
};
use service_com_amazonaws_resiliencehub_awsresiliencehub::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below signs for.
const REGION: &str = "us-east-1";

/// An emulator holding only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // These requests carry an unverifiable placeholder signature: this suite tests
    // the operations, not SigV4.
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// What a dispatched request answered.
#[derive(Debug)]
struct Reply {
    status: u16,
    /// The restJson1 error shape name, from `x-amzn-errortype`; empty on success.
    error_code: String,
    body: Value,
}

impl Reply {
    /// The response body, asserting the call succeeded.
    fn ok(&self, case: &str) -> &Value {
        assert_eq!(
            self.status, 200,
            "case {case:?}: expected HTTP 200, got {} {:?} {:?}",
            self.status, self.error_code, self.body
        );
        &self.body
    }

    /// Assert the call was refused with `status` and `code`.
    fn refused(&self, case: &str, status: u16, code: &str) {
        assert_eq!(
            (self.status, self.error_code.as_str()),
            (status, code),
            "case {case:?}: expected HTTP {status} {code}, got {} {:?} {:?}",
            self.status,
            self.error_code,
            self.body
        );
    }
}

/// POST one request through the router, exactly as the server front door does.
async fn post(router: &MultiServiceRouter, target: &str, body: &Value) -> Reply {
    let payload = serde_json::to_vec(body).expect("serializable body");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://resiliencehub.{REGION}.amazonaws.com{target}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/resiliencehub/\
                 aws4_request, SignedHeaders=host, Signature=00"
            ),
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let raw = response.into_body();
    let body = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| json!({"raw": String::from_utf8_lossy(&raw)}))
    };
    Reply {
        status,
        error_code,
        body,
    }
}

/// An application to hang resources off, and its ARN.
async fn create_an_app(router: &MultiServiceRouter, name: &str) -> String {
    let reply = post(router, "/create-app", &json!({"name": name})).await;
    reply.ok(name)["app"]["appArn"]
        .as_str()
        .expect("a minted appArn")
        .to_string()
}

/// A row of the resource table: a `CreateAppVersionResource` body (minus the
/// `appArn`, which the test fills in) and what the rule says the stored
/// `physicalResourceId` carries for it.
///
/// The rows differ along what the rule generalises over: the identifier's form
/// (native id or ARN, in this region/account or a foreign one), whether the request
/// names the owning region and account itself, how many members the
/// `logicalResourceId` carries, how many Application Components the resource
/// belongs to, whether it is named, and whether `additionalInfo` is absent, one
/// entry or full width.
struct Resource {
    label: &'static str,
    request: fn() -> Value,
    /// The `PhysicalIdentifierType` the identifier's form implies.
    identifier_type: &'static str,
    /// The `physicalResourceId.awsRegion` / `.awsAccountId` the rule reports —
    /// `None` for an `Arn` identifier, which states both within itself and is
    /// reported with its two required members alone.
    region: Option<&'static str>,
    account: Option<&'static str>,
}

/// The account every resource below is owned by when neither the request nor an
/// ARN identifier names one: the account this emulator serves.
const CALLER_ACCOUNT: &str = "000000000000";

/// A native physical identifier at the top of `PhysicalResourceId$identifier`'s
/// modelled `length` (1..255, from `smithy_query query="shape"
/// shape="PhysicalResourceId"`).
fn max_length_identifier() -> String {
    format!("r{}", "x".repeat(254))
}

/// The table: one row per form of the request the rule has to hold for.
fn resource_table() -> Vec<Resource> {
    vec![
        Resource {
            label: "a native identifier, one component, nothing optional",
            request: || {
                json!({
                    "logicalResourceId": {"identifier": "orders-queue"},
                    "physicalResourceId": "orders-queue",
                    // `resourceType` is free-form `String255` in the model, so the
                    // service stores whatever CloudFormation type it is handed.
                    "resourceType": "AWS::SQS::Queue",
                    "appComponents": ["queue-tier"],
                })
            },
            identifier_type: "Native",
            region: Some(REGION),
            account: Some(CALLER_ACCOUNT),
        },
        Resource {
            label: "an ARN identifier in this region and account",
            request: || {
                json!({
                    "resourceName": "orders-function",
                    "logicalResourceId": {"identifier": "OrdersFunction"},
                    "physicalResourceId":
                        "arn:aws:lambda:us-east-1:000000000000:function:orders",
                    "resourceType": "AWS::Lambda::Function",
                    "appComponents": ["compute-tier"],
                })
            },
            identifier_type: "Arn",
            region: None,
            account: None,
        },
        Resource {
            label: "an ARN identifier owned by another region and account",
            request: || {
                json!({
                    "resourceName": "failover-table",
                    "logicalResourceId": {"identifier": "FailoverTable"},
                    "physicalResourceId":
                        "arn:aws:dynamodb:eu-west-3:111122223333:table/Orders",
                    "resourceType": "AWS::DynamoDB::Table",
                    "appComponents": ["database-tier"],
                })
            },
            identifier_type: "Arn",
            region: None,
            account: None,
        },
        Resource {
            label: "a native identifier whose region and account the request names",
            request: || {
                json!({
                    "resourceName": "static-site",
                    "logicalResourceId": {"identifier": "StaticSite"},
                    "physicalResourceId": "static-site-bucket",
                    "resourceType": "AWS::S3::Bucket",
                    "awsRegion": "us-west-2",
                    "awsAccountId": "444455556666",
                    "appComponents": ["storage-tier"],
                })
            },
            identifier_type: "Native",
            region: Some("us-west-2"),
            account: Some("444455556666"),
        },
        Resource {
            label: "an ARN identifier beside a region the request names",
            request: || {
                json!({
                    "resourceName": "cross-account-topic",
                    "logicalResourceId": {"identifier": "CrossAccountTopic"},
                    "physicalResourceId": "arn:aws:sns:eu-west-3:111122223333:alerts",
                    "resourceType": "AWS::SNS::Topic",
                    "awsRegion": "ap-southeast-2",
                    "appComponents": ["messaging-tier"],
                })
            },
            identifier_type: "Arn",
            region: None,
            account: None,
        },
        Resource {
            label: "a logicalResourceId carrying every member it has",
            request: || {
                json!({
                    "resourceName": "every-member",
                    "logicalResourceId": {
                        "identifier": "WebTier",
                        "logicalStackName": "orders-stack",
                        "resourceGroupName": "orders-group",
                        "terraformSourceName": "orders.tfstate",
                        "eksSourceName": "orders-cluster/orders",
                    },
                    "physicalResourceId": "web-tier-asg",
                    "resourceType": "AWS::AutoScaling::AutoScalingGroup",
                    "appComponents": ["compute-tier"],
                })
            },
            identifier_type: "Native",
            region: Some(REGION),
            account: Some(CALLER_ACCOUNT),
        },
        Resource {
            label: "a resource belonging to three Application Components",
            request: || {
                json!({
                    "resourceName": "shared-cluster",
                    "logicalResourceId": {"identifier": "SharedCluster"},
                    "physicalResourceId": "shared-cluster",
                    "resourceType": "AWS::ECS::Cluster",
                    // One name the draft already holds a component for (created by
                    // an earlier row) and two it does not.
                    "appComponents": ["compute-tier", "batch-tier", "edge-tier"],
                })
            },
            identifier_type: "Native",
            region: Some(REGION),
            account: Some(CALLER_ACCOUNT),
        },
        Resource {
            label: "a resource belonging to no Application Component",
            request: || {
                json!({
                    "resourceName": "unassigned-resource",
                    "logicalResourceId": {"identifier": "UnassignedResource"},
                    "physicalResourceId": "unassigned-resource",
                    "resourceType": "AWS::EFS::FileSystem",
                    "appComponents": [],
                })
            },
            identifier_type: "Native",
            region: Some(REGION),
            account: Some(CALLER_ACCOUNT),
        },
        Resource {
            label: "one additionalInfo entry",
            request: || {
                json!({
                    "resourceName": "with-additional-info",
                    "logicalResourceId": {"identifier": "WithAdditionalInfo"},
                    "physicalResourceId": "with-additional-info",
                    "resourceType": "AWS::RDS::DBCluster",
                    "appComponents": ["database-tier"],
                    // The one key AWS documents for `additionalInfo`.
                    "additionalInfo": {
                        "failover-regions": ["[{\"region\":\"us-west-2\",\"accounts\":[{\"id\":\"111122223333\"}]}]"],
                    },
                })
            },
            identifier_type: "Native",
            region: Some(REGION),
            account: Some(CALLER_ACCOUNT),
        },
        Resource {
            label: "additionalInfo at the top of AdditionalInfoValueList's 1..10 length",
            request: || {
                json!({
                    "resourceName": "wide-additional-info",
                    "logicalResourceId": {"identifier": "WideAdditionalInfo"},
                    "physicalResourceId": "wide-additional-info",
                    "resourceType": "AWS::ApiGateway::RestApi",
                    "appComponents": ["edge-tier"],
                    "additionalInfo": {
                        "one": (1..=10).map(|n| format!("value-{n}")).collect::<Vec<_>>(),
                        "two": ["only-one"],
                    },
                })
            },
            identifier_type: "Native",
            region: Some(REGION),
            account: Some(CALLER_ACCOUNT),
        },
        Resource {
            label: "a physicalResourceId at the top of the identifier's 1..255 length",
            request: || {
                json!({
                    "resourceName": "long-identifier",
                    "logicalResourceId": {"identifier": "LongIdentifier"},
                    "physicalResourceId": max_length_identifier(),
                    "resourceType": "AWS::ElasticLoadBalancingV2::LoadBalancer",
                    "appComponents": ["edge-tier"],
                })
            },
            identifier_type: "Native",
            region: Some(REGION),
            account: Some(CALLER_ACCOUNT),
        },
        Resource {
            label: "a physicalResourceId at the bottom of the identifier's 1..255 length",
            request: || {
                json!({
                    "resourceName": "short-identifier",
                    "logicalResourceId": {"identifier": "ShortIdentifier"},
                    "physicalResourceId": "r",
                    "resourceType": "AWS::SNS::Topic",
                    "appComponents": ["messaging-tier"],
                })
            },
            identifier_type: "Native",
            region: Some(REGION),
            account: Some(CALLER_ACCOUNT),
        },
        Resource {
            label: "two resources may share a logical identifier under different stacks",
            request: || {
                json!({
                    "resourceName": "orders-queue-in-a-stack",
                    "logicalResourceId": {
                        "identifier": "orders-queue",
                        "logicalStackName": "another-stack",
                    },
                    "physicalResourceId": "orders-queue-two",
                    "resourceType": "AWS::SQS::Queue",
                    "appComponents": ["queue-tier"],
                })
            },
            identifier_type: "Native",
            region: Some(REGION),
            account: Some(CALLER_ACCOUNT),
        },
    ]
}

/// Assert `actual` is the physical resource `row`'s request describes.
///
/// Every member the rule fixes is checked: the caller's own members unchanged, the
/// derived physical identifier, the Application Component names in the order the
/// request listed them, and the two members a newly added resource is born with.
fn assert_resource(case: &str, actual: &Value, request: &Value, row: &Resource) {
    assert_eq!(
        actual["logicalResourceId"], request["logicalResourceId"],
        "case {case:?}: the logical id must be kept, got {actual:?}"
    );
    assert_eq!(
        actual["resourceType"], request["resourceType"],
        "case {case:?}: the resource type must be kept, got {actual:?}"
    );
    assert_eq!(
        actual["resourceName"],
        request
            .get("resourceName")
            .cloned()
            // A request that names no resource leaves it named by its logical
            // identifier.
            .unwrap_or_else(|| request["logicalResourceId"]["identifier"].clone()),
        "case {case:?}: the resource name must be kept, got {actual:?}"
    );
    assert_eq!(
        actual["physicalResourceId"]["identifier"], request["physicalResourceId"],
        "case {case:?}: the physical identifier must be kept, got {actual:?}"
    );
    assert_eq!(
        actual["physicalResourceId"]["type"],
        json!(row.identifier_type),
        "case {case:?}: expected identifier type {:?}, got {actual:?}",
        row.identifier_type
    );
    assert_eq!(
        actual["physicalResourceId"]["awsRegion"],
        json!(row.region),
        "case {case:?}: expected awsRegion {:?} (an Arn identifier states its own Region and \
         carries none beside it), got {actual:?}",
        row.region
    );
    assert_eq!(
        actual["physicalResourceId"]["awsAccountId"],
        json!(row.account),
        "case {case:?}: expected awsAccountId {:?} (an Arn identifier states its own account \
         and carries none beside it), got {actual:?}",
        row.account
    );
    assert_eq!(
        actual["additionalInfo"],
        request
            .get("additionalInfo")
            .cloned()
            .unwrap_or(Value::Null),
        "case {case:?}: additionalInfo must be kept, got {actual:?}"
    );
    assert_eq!(
        actual["excluded"],
        json!(false),
        "case {case:?}: a newly added resource is included in the assessment, got {actual:?}"
    );
    assert_eq!(
        actual["sourceType"],
        json!("AppTemplate"),
        "case {case:?}: a resource added through the API comes from the app template, \
         got {actual:?}"
    );

    let component_names: Vec<&str> = actual["appComponents"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no appComponents array in {actual:?}"))
        .iter()
        .map(|component| {
            component["name"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: a component without a name in {actual:?}"))
        })
        .collect();
    let requested: Vec<&str> = request["appComponents"]
        .as_array()
        .expect("the row lists appComponents")
        .iter()
        .map(|name| name.as_str().expect("a component name"))
        .collect();
    assert_eq!(
        component_names, requested,
        "case {case:?}: the resource belongs to the components the request named, got {actual:?}"
    );
    for component in actual["appComponents"].as_array().into_iter().flatten() {
        assert!(
            component["type"].as_str().is_some_and(|ty| !ty.is_empty()),
            "case {case:?}: AppComponent$type is required by the model, got {component:?}"
        );
        assert!(
            component["id"].as_str().is_some_and(|id| !id.is_empty()),
            "case {case:?}: every stored component carries an id, got {component:?}"
        );
    }
}

/// The create/describe round trip, over the whole table: each row's resource is
/// persisted in the draft version and read back, by each selector that addresses
/// it, exactly as it was stored.
#[tokio::test]
async fn each_created_resource_is_read_back_from_the_draft_version() {
    let router = emulator();
    let app_arn = create_an_app(&router, "avr-roundtrip").await;

    for row in resource_table() {
        let case = row.label;
        let mut request = (row.request)();
        request["appArn"] = json!(app_arn);

        let created = post(&router, "/create-app-version-resource", &request).await;
        let created = created.ok(case).clone();

        assert_eq!(
            created["appArn"],
            json!(app_arn),
            "case {case:?}: the response must echo the addressed appArn, got {created:?}"
        );
        assert_eq!(
            created["appVersion"],
            json!(DRAFT_APP_VERSION),
            "case {case:?}: a create updates the draft version, got {created:?}"
        );
        assert_resource(case, &created["physicalResource"], &request, &row);

        // The round trip: the stored resource is what a later read returns,
        // whichever of the three selectors addresses it.
        let mut selectors = vec![json!({"logicalResourceId": request["logicalResourceId"]})];
        selectors.push(json!({"physicalResourceId": request["physicalResourceId"]}));
        // Every resource has a name: the request's, or its logical identifier.
        selectors.push(json!({
            "resourceName": request
                .get("resourceName")
                .cloned()
                .unwrap_or_else(|| request["logicalResourceId"]["identifier"].clone()),
        }));
        if let (Some(region), Some(account)) =
            (request.get("awsRegion"), request.get("awsAccountId"))
        {
            selectors.push(json!({
                "physicalResourceId": request["physicalResourceId"],
                "awsRegion": region,
                "awsAccountId": account,
            }));
        }

        for selector in selectors {
            let mut body = json!({"appArn": app_arn, "appVersion": DRAFT_APP_VERSION});
            for (member, value) in selector.as_object().expect("a selector object") {
                body[member] = value.clone();
            }
            let described = post(&router, "/describe-app-version-resource", &body).await;
            assert_eq!(
                described.ok(case),
                &json!({
                    "appArn": app_arn,
                    "appVersion": DRAFT_APP_VERSION,
                    "physicalResource": created["physicalResource"].clone(),
                }),
                "case {case:?}: describe by {selector:?} must return what the create persisted"
            );
        }
    }

    // Every row of the table is still there: a later create never replaces an
    // earlier resource.
    for row in resource_table() {
        let case = row.label;
        let request = (row.request)();
        let described = post(
            &router,
            "/describe-app-version-resource",
            &json!({
                "appArn": app_arn,
                "appVersion": DRAFT_APP_VERSION,
                "logicalResourceId": request["logicalResourceId"],
            }),
        )
        .await;
        assert_resource(
            case,
            &described.ok(case)["physicalResource"],
            &request,
            &row,
        );
    }
}

/// The MEMBER SET a reported `physicalResourceId` carries follows the identifier's
/// type, and an ARN identifier carries no account beside it — the request that
/// states one is refused.
///
/// `PhysicalResourceId` makes `identifier` and `type` `@required` and leaves
/// `awsRegion` and `awsAccountId` OPTIONAL (`smithy_query query="shape"
/// shape="PhysicalResourceId"`). An `Arn` identifier names the Region and the
/// account of its resource within itself, so it is reported with the two required
/// members alone, whichever operation reports it; a `Native` identifier names
/// neither, so both are reported beside it — the request's, else the caller's own.
///
/// The rows differ along what the rule generalises over: the identifier's form and
/// service, whether the request states a Region, an account, both or neither, and
/// which read reports the resource back.
#[tokio::test]
async fn an_arn_identifier_is_reported_without_a_region_or_an_account() {
    let router = emulator();
    let app_arn = create_an_app(&router, "avr-identifier-members").await;

    // (case, the create body minus appArn, the physicalResourceId the rule reports)
    let rows: [(&str, Value, Value); 6] = [
        (
            "an SNS topic ARN, nothing else stated",
            json!({
                "logicalResourceId": {"identifier": "AlertsTopic"},
                "physicalResourceId": "arn:aws:sns:us-west-2:000000000000:alerts",
                "resourceType": "AWS::SNS::Topic",
                "appComponents": ["messaging-tier"],
            }),
            json!({
                "identifier": "arn:aws:sns:us-west-2:000000000000:alerts",
                "type": "Arn",
            }),
        ),
        (
            "a load balancer ARN of another account, beside the Region it states",
            json!({
                "logicalResourceId": {"identifier": "EdgeLoadBalancer"},
                "physicalResourceId":
                    "arn:aws:elasticloadbalancing:eu-west-3:111122223333:loadbalancer/app/edge/01",
                "resourceType": "AWS::ElasticLoadBalancingV2::LoadBalancer",
                "awsRegion": "eu-west-3",
                "appComponents": ["edge-tier"],
            }),
            json!({
                "identifier":
                    "arn:aws:elasticloadbalancing:eu-west-3:111122223333:loadbalancer/app/edge/01",
                "type": "Arn",
            }),
        ),
        (
            "an ARN of a partition and service of its own",
            json!({
                "logicalResourceId": {"identifier": "GovFunction"},
                "physicalResourceId": "arn:aws-us-gov:lambda:us-gov-west-1:111122223333:function:orders",
                "resourceType": "AWS::Lambda::Function",
                "appComponents": ["compute-tier"],
            }),
            json!({
                "identifier": "arn:aws-us-gov:lambda:us-gov-west-1:111122223333:function:orders",
                "type": "Arn",
            }),
        ),
        (
            "a native identifier, nothing else stated",
            json!({
                "logicalResourceId": {"identifier": "OrdersTable"},
                "physicalResourceId": "orders-table",
                "resourceType": "AWS::DynamoDB::Table",
                "appComponents": ["database-tier"],
            }),
            json!({
                "identifier": "orders-table",
                "type": "Native",
                "awsRegion": REGION,
                "awsAccountId": CALLER_ACCOUNT,
            }),
        ),
        (
            "a native identifier whose account the request states",
            json!({
                "logicalResourceId": {"identifier": "SharedBucket"},
                "physicalResourceId": "shared-bucket",
                "resourceType": "AWS::S3::Bucket",
                "awsAccountId": "444455556666",
                "appComponents": ["storage-tier"],
            }),
            json!({
                "identifier": "shared-bucket",
                "type": "Native",
                "awsRegion": REGION,
                "awsAccountId": "444455556666",
            }),
        ),
        (
            "a native identifier whose Region and account the request states",
            json!({
                "logicalResourceId": {"identifier": "FailoverGroup"},
                "physicalResourceId": "failover-group",
                "resourceType": "AWS::AutoScaling::AutoScalingGroup",
                "awsRegion": "ap-southeast-2",
                "awsAccountId": "777788889999",
                "appComponents": ["compute-tier"],
            }),
            json!({
                "identifier": "failover-group",
                "type": "Native",
                "awsRegion": "ap-southeast-2",
                "awsAccountId": "777788889999",
            }),
        ),
    ];

    for (case, body, expected) in rows {
        let mut request = body.clone();
        request["appArn"] = json!(app_arn);
        let created = post(&router, "/create-app-version-resource", &request).await;
        assert_eq!(
            created.ok(case)["physicalResource"]["physicalResourceId"],
            expected,
            "case {case:?}: expected the identifier {expected:?}, got {:?}",
            created.body
        );

        // The same member set on every read of the stored resource.
        let described = post(
            &router,
            "/describe-app-version-resource",
            &json!({
                "appArn": app_arn,
                "appVersion": DRAFT_APP_VERSION,
                "logicalResourceId": body["logicalResourceId"],
            }),
        )
        .await;
        assert_eq!(
            described.ok(case)["physicalResource"]["physicalResourceId"],
            expected,
            "case {case:?}: a read of the stored resource must report the same identifier, \
             got {:?}",
            described.body
        );

        // An ARN identifies its resource on its own, so a read that repeats the
        // Region and the account the ARN already states addresses that same
        // resource rather than narrowing past it; a Native identifier's owner is
        // what the pair addresses, so there it narrows.
        if expected["type"] == json!("Arn") {
            let narrowed = post(
                &router,
                "/describe-app-version-resource",
                &json!({
                    "appArn": app_arn,
                    "appVersion": DRAFT_APP_VERSION,
                    "physicalResourceId": expected["identifier"],
                    "awsRegion": "eu-west-3",
                    "awsAccountId": "111122223333",
                }),
            )
            .await;
            assert_eq!(
                narrowed.ok(case)["physicalResource"]["physicalResourceId"],
                expected,
                "case {case:?}: an ARN addresses its resource whatever Region or account a \
                 read states beside it, got {:?}",
                narrowed.body
            );
        }
    }

    // An ARN states the account that owns its resource, so an account stated
    // beside one is refused rather than stored.
    for (case, identifier) in [
        ("an SNS topic ARN", "arn:aws:sns:us-west-2:000000000000:other-alerts"),
        (
            "a table ARN of another account",
            "arn:aws:dynamodb:eu-west-3:111122223333:table/Orders",
        ),
    ] {
        let refused = post(
            &router,
            "/create-app-version-resource",
            &json!({
                "appArn": app_arn,
                "logicalResourceId": {"identifier": format!("{case}-rejected")},
                "physicalResourceId": identifier,
                "resourceType": "AWS::SNS::Topic",
                "awsAccountId": "000000000000",
                "appComponents": ["messaging-tier"],
            }),
        )
        .await;
        refused.refused(case, 400, "ValidationException");
        assert_eq!(
            refused.body["message"].as_str().unwrap_or_default(),
            "Property: accountId is not supported for resource identifier type: Arn",
            "case {case:?}: expected the account-not-supported refusal, got {:?}",
            refused.body
        );
    }
}

/// An Application Component the request names and the draft does not hold is
/// CREATED in the draft — readable through `DescribeAppVersionAppComponent` under
/// the id the resource reports — while a name the draft already holds binds to that
/// component instead of a second one.
#[tokio::test]
async fn named_app_components_are_created_once_and_then_reused() {
    let router = emulator();
    let app_arn = create_an_app(&router, "avr-components").await;

    // A component created the other way round: the resource below names it, so it
    // must bind to THIS component rather than create a second one.
    let existing = post(
        &router,
        "/create-app-version-app-component",
        &json!({
            "appArn": app_arn,
            "name": "compute-tier",
            "type": "AWS::ResilienceHub::ComputeAppComponent",
        }),
    )
    .await;
    let existing_id = existing.ok("an existing component")["appComponent"]["id"]
        .as_str()
        .expect("a minted component id")
        .to_string();

    let created = post(
        &router,
        "/create-app-version-resource",
        &json!({
            "appArn": app_arn,
            "resourceName": "orders-function",
            "logicalResourceId": {"identifier": "OrdersFunction"},
            "physicalResourceId": "arn:aws:lambda:us-east-1:000000000000:function:orders",
            "resourceType": "AWS::Lambda::Function",
            "appComponents": ["compute-tier", "brand-new-tier"],
        }),
    )
    .await;
    let components = created.ok("a resource naming one old and one new component")
        ["physicalResource"]["appComponents"]
        .as_array()
        .expect("appComponents")
        .clone();
    assert_eq!(
        components.len(),
        2,
        "one entry per named component, got {components:?}"
    );
    assert_eq!(
        components[0],
        json!({
            "id": existing_id,
            "name": "compute-tier",
            "type": "AWS::ResilienceHub::ComputeAppComponent",
        }),
        "a name the draft already holds must bind to that component, got {components:?}"
    );

    // The created component is in the draft version, not synthesised into the
    // response: the implemented reader finds it under the id the resource reports.
    let created_id = components[1]["id"].as_str().expect("a minted id").to_string();
    let described = post(
        &router,
        "/describe-app-version-app-component",
        &json!({"appArn": app_arn, "appVersion": DRAFT_APP_VERSION, "id": created_id}),
    )
    .await;
    // The component's OWN read reports its whole record, `additionalInfo` map
    // included; the summary the resource embeds is the stored record itself.
    let mut expected = components[1].clone();
    expected["additionalInfo"] = json!({});
    assert_eq!(
        described.ok("the created component")["appComponent"],
        expected,
        "the component this call created must be stored in the draft version, got {:?}",
        described.body
    );

    // A second resource naming the same new component binds to it rather than
    // creating another.
    let second = post(
        &router,
        "/create-app-version-resource",
        &json!({
            "appArn": app_arn,
            "resourceName": "orders-queue",
            "logicalResourceId": {"identifier": "OrdersQueue"},
            "physicalResourceId": "orders-queue",
            "resourceType": "AWS::SQS::Queue",
            "appComponents": ["brand-new-tier"],
        }),
    )
    .await;
    assert_eq!(
        second.ok("a second resource naming the new component")["physicalResource"]
            ["appComponents"],
        json!([components[1].clone()]),
        "a name the draft now holds must bind to that same component, got {:?}",
        second.body
    );

    // A resource belongs to a SET of components: a name repeated in one request —
    // or given once by name and once by the id it is stored under — binds once.
    let repeated = post(
        &router,
        "/create-app-version-resource",
        &json!({
            "appArn": app_arn,
            "resourceName": "repeated-names",
            "logicalResourceId": {"identifier": "RepeatedNames"},
            "physicalResourceId": "repeated-names",
            "resourceType": "AWS::SQS::Queue",
            "appComponents": [
                "compute-tier",
                "compute-tier",
                existing_id.clone(),
                "brand-new-tier",
                "compute-tier",
            ],
        }),
    )
    .await;
    assert_eq!(
        repeated.ok("a request repeating component names")["physicalResource"]["appComponents"],
        json!([components[0].clone(), components[1].clone()]),
        "a repeated component name must bind once, got {:?}",
        repeated.body
    );

    // The list is clamped: a request naming more components than one app version
    // holds is refused with the modelled 402, and nothing is stored for it.
    let too_many: Vec<String> = (0..=MAX_APP_COMPONENTS_PER_APP_VERSION)
        .map(|n| format!("tier-{n}"))
        .collect();
    post(
        &router,
        "/create-app-version-resource",
        &json!({
            "appArn": app_arn,
            "resourceName": "too-many-components",
            "logicalResourceId": {"identifier": "TooManyComponents"},
            "physicalResourceId": "too-many-components",
            "resourceType": "AWS::SQS::Queue",
            "appComponents": too_many,
        }),
    )
    .await
    .refused(
        "more component names than an app version holds",
        402,
        "ServiceQuotaExceededException",
    );
    post(
        &router,
        "/describe-app-version-resource",
        &json!({
            "appArn": app_arn,
            "appVersion": DRAFT_APP_VERSION,
            "logicalResourceId": {"identifier": "TooManyComponents"},
        }),
    )
    .await
    .refused(
        "the refused resource",
        404,
        "ResourceNotFoundException",
    );
}

/// A published version freezes the resources the draft held: a later write to the
/// draft cannot change what was published.
#[tokio::test]
async fn publishing_freezes_the_draft_s_resources() {
    let router = emulator();
    let app_arn = create_an_app(&router, "avr-publish").await;

    let before = post(
        &router,
        "/create-app-version-resource",
        &json!({
            "appArn": app_arn,
            "resourceName": "published-resource",
            "logicalResourceId": {"identifier": "PublishedResource"},
            "physicalResourceId": "published-resource",
            "resourceType": "AWS::SQS::Queue",
            "appComponents": ["queue-tier"],
        }),
    )
    .await;
    let published_resource = before.ok("the resource to publish")["physicalResource"].clone();

    let published = post(&router, "/publish-app-version", &json!({"appArn": app_arn})).await;
    let app_version = published.ok("publish")["appVersion"]
        .as_str()
        .expect("a published appVersion")
        .to_string();

    // A write to the draft AFTER the publish.
    post(
        &router,
        "/create-app-version-resource",
        &json!({
            "appArn": app_arn,
            "resourceName": "draft-only-resource",
            "logicalResourceId": {"identifier": "DraftOnlyResource"},
            "physicalResourceId": "draft-only-resource",
            "resourceType": "AWS::Lambda::Function",
            "appComponents": ["compute-tier"],
        }),
    )
    .await
    .ok("a resource added after the publish");

    for (case, version, expected_status) in [
        ("the published version", app_version.as_str(), 200),
        ("the draft version", DRAFT_APP_VERSION, 200),
    ] {
        let described = post(
            &router,
            "/describe-app-version-resource",
            &json!({
                "appArn": app_arn,
                "appVersion": version,
                "logicalResourceId": {"identifier": "PublishedResource"},
            }),
        )
        .await;
        assert_eq!(
            described.status, expected_status,
            "case {case:?}: the published resource is in both versions, got {:?}",
            described.body
        );
        assert_eq!(
            described.ok(case)["physicalResource"],
            published_resource,
            "case {case:?}: the frozen resource must be what the draft held, got {:?}",
            described.body
        );
    }

    // What the draft gained after the publish is NOT in the published version.
    post(
        &router,
        "/describe-app-version-resource",
        &json!({
            "appArn": app_arn,
            "appVersion": app_version,
            "logicalResourceId": {"identifier": "DraftOnlyResource"},
        }),
    )
    .await
    .refused(
        "a draft-only resource in the published version",
        404,
        "ResourceNotFoundException",
    );
    post(
        &router,
        "/describe-app-version-resource",
        &json!({
            "appArn": app_arn,
            "appVersion": DRAFT_APP_VERSION,
            "logicalResourceId": {"identifier": "DraftOnlyResource"},
        }),
    )
    .await
    .ok("a draft-only resource in the draft version");
}

/// Each link of a resource's path has to resolve, and a resource of one
/// application is never visible from another.
#[tokio::test]
async fn an_unresolvable_path_is_refused_with_the_modeled_404() {
    let router = emulator();
    let app_arn = create_an_app(&router, "avr-not-found").await;
    let other_arn = create_an_app(&router, "avr-not-found-other").await;
    let unknown_arn = format!(
        "arn:aws:resiliencehub:{REGION}:000000000000:app/00000000-0000-0000-0000-000000000000"
    );

    post(
        &router,
        "/create-app-version-resource",
        &json!({
            "appArn": app_arn,
            "resourceName": "scoped-resource",
            "logicalResourceId": {"identifier": "ScopedResource"},
            "physicalResourceId": "scoped-resource",
            "resourceType": "AWS::SQS::Queue",
            "appComponents": ["queue-tier"],
        }),
    )
    .await
    .ok("a resource of the first app");

    for (case, body) in [
        (
            "a create under an unknown application",
            json!({
                "appArn": unknown_arn,
                "logicalResourceId": {"identifier": "ScopedResource"},
                "physicalResourceId": "scoped-resource",
                "resourceType": "AWS::SQS::Queue",
                "appComponents": ["queue-tier"],
            }),
        ),
    ] {
        post(&router, "/create-app-version-resource", &body)
            .await
            .refused(case, 404, "ResourceNotFoundException");
    }

    for (case, body) in [
        (
            "an unknown application",
            json!({
                "appArn": unknown_arn,
                "appVersion": DRAFT_APP_VERSION,
                "resourceName": "scoped-resource",
            }),
        ),
        (
            "an app version the application does not have",
            json!({
                "appArn": app_arn,
                "appVersion": "77",
                "resourceName": "scoped-resource",
            }),
        ),
        (
            "a resourceName the draft holds no resource for",
            json!({
                "appArn": app_arn,
                "appVersion": DRAFT_APP_VERSION,
                "resourceName": "no-such-resource",
            }),
        ),
        (
            "a logicalResourceId that differs only in a member",
            json!({
                "appArn": app_arn,
                "appVersion": DRAFT_APP_VERSION,
                "logicalResourceId": {
                    "identifier": "ScopedResource",
                    "logicalStackName": "not-the-stack",
                },
            }),
        ),
        (
            "a physicalResourceId narrowed to the wrong region",
            json!({
                "appArn": app_arn,
                "appVersion": DRAFT_APP_VERSION,
                "physicalResourceId": "scoped-resource",
                "awsRegion": "eu-west-3",
            }),
        ),
        (
            "another application's view of the same resource",
            json!({
                "appArn": other_arn,
                "appVersion": DRAFT_APP_VERSION,
                "resourceName": "scoped-resource",
            }),
        ),
    ] {
        post(&router, "/describe-app-version-resource", &body)
            .await
            .refused(case, 404, "ResourceNotFoundException");
    }
}

/// A describe has to address exactly one resource: the model's own documentation
/// says this API accepts only one of `resourceName`, `logicalResourceId` and
/// `physicalResourceId`.
#[tokio::test]
async fn a_describe_that_addresses_no_single_resource_is_refused() {
    let router = emulator();
    let app_arn = create_an_app(&router, "avr-selectors").await;

    for (case, body) in [
        (
            "no selector at all",
            json!({"appArn": app_arn, "appVersion": DRAFT_APP_VERSION}),
        ),
        (
            "two selectors",
            json!({
                "appArn": app_arn,
                "appVersion": DRAFT_APP_VERSION,
                "resourceName": "scoped-resource",
                "physicalResourceId": "scoped-resource",
            }),
        ),
        (
            "all three selectors",
            json!({
                "appArn": app_arn,
                "appVersion": DRAFT_APP_VERSION,
                "resourceName": "scoped-resource",
                "logicalResourceId": {"identifier": "ScopedResource"},
                "physicalResourceId": "scoped-resource",
            }),
        ),
        (
            "awsRegion with no physicalResourceId to narrow",
            json!({
                "appArn": app_arn,
                "appVersion": DRAFT_APP_VERSION,
                "resourceName": "scoped-resource",
                "awsRegion": REGION,
            }),
        ),
    ] {
        post(&router, "/describe-app-version-resource", &body)
            .await
            .refused(case, 400, "ValidationException");
    }
}

/// A resource's identity within one app version is its whole `logicalResourceId`,
/// and its `resourceName` is what one selector addresses it by: neither can be
/// taken twice.
#[tokio::test]
async fn a_resource_cannot_take_an_identity_already_in_use() {
    let router = emulator();
    let app_arn = create_an_app(&router, "avr-conflicts").await;

    let first = json!({
        "appArn": app_arn,
        "resourceName": "taken-name",
        "logicalResourceId": {"identifier": "TakenIdentifier"},
        "physicalResourceId": "taken",
        "resourceType": "AWS::SQS::Queue",
        "appComponents": ["queue-tier"],
    });
    post(&router, "/create-app-version-resource", &first)
        .await
        .ok("the first resource");

    for (case, body) in [
        ("the same logicalResourceId", first.clone()),
        (
            "the same logicalResourceId under another name",
            json!({
                "appArn": app_arn,
                "resourceName": "another-name",
                "logicalResourceId": {"identifier": "TakenIdentifier"},
                "physicalResourceId": "another",
                "resourceType": "AWS::SQS::Queue",
                "appComponents": ["queue-tier"],
            }),
        ),
        (
            "the same resourceName under another logical id",
            json!({
                "appArn": app_arn,
                "resourceName": "taken-name",
                "logicalResourceId": {"identifier": "AnotherIdentifier"},
                "physicalResourceId": "another",
                "resourceType": "AWS::SQS::Queue",
                "appComponents": ["queue-tier"],
            }),
        ),
    ] {
        post(&router, "/create-app-version-resource", &body)
            .await
            .refused(case, 409, "ConflictException");
    }
}

/// A replayed `clientToken` returns the resource its first call created; the same
/// token with different parameters is a conflict.
#[tokio::test]
async fn a_replayed_client_token_does_not_create_a_second_resource() {
    let router = emulator();
    let app_arn = create_an_app(&router, "avr-idempotency").await;

    let request = json!({
        "appArn": app_arn,
        "resourceName": "idempotent-resource",
        "logicalResourceId": {"identifier": "IdempotentResource"},
        "physicalResourceId": "idempotent-resource",
        "resourceType": "AWS::SQS::Queue",
        "appComponents": ["queue-tier"],
        "clientToken": "token-1",
    });
    let first = post(&router, "/create-app-version-resource", &request).await;
    let first = first.ok("the first call").clone();
    let replay = post(&router, "/create-app-version-resource", &request).await;
    assert_eq!(
        replay.ok("the replay"),
        &first,
        "a replayed clientToken must return the first result, got {:?}",
        replay.body
    );

    let mut changed = request.clone();
    changed["logicalResourceId"] = json!({"identifier": "SomethingElse"});
    changed["physicalResourceId"] = json!("something-else");
    changed["resourceName"] = json!("something-else");
    post(&router, "/create-app-version-resource", &changed)
        .await
        .refused("the same token with other parameters", 409, "ConflictException");

    // A replay still replays when the request addresses its components in a form
    // that resolves to the same SET: a repeated name, and a component named by the
    // id it is stored under rather than by its name.
    let existing = post(
        &router,
        "/create-app-version-app-component",
        &json!({
            "appArn": app_arn,
            "name": "compute-tier",
            "type": "AWS::ResilienceHub::ComputeAppComponent",
        }),
    )
    .await;
    let existing_id = existing.ok("an existing component")["appComponent"]["id"]
        .as_str()
        .expect("a minted component id")
        .to_string();

    let repeated = json!({
        "appArn": app_arn,
        "resourceName": "repeated-component-names",
        "logicalResourceId": {"identifier": "RepeatedComponentNames"},
        "physicalResourceId": "repeated-component-names",
        "resourceType": "AWS::SQS::Queue",
        "appComponents": ["queue-tier", "queue-tier", existing_id, "compute-tier"],
        "clientToken": "token-2",
    });
    let first = post(&router, "/create-app-version-resource", &repeated).await;
    let first = first.ok("a request repeating component names").clone();
    let replay = post(&router, "/create-app-version-resource", &repeated).await;
    assert_eq!(
        replay.ok("the replay of a repeating request"),
        &first,
        "a replay whose names resolve to the same components must return the first \
         result, got {:?}",
        replay.body
    );
}

/// A create refused for the per-version component ceiling stores NOTHING: the
/// components the request would have created are counted before any is written.
#[tokio::test]
async fn a_create_refused_for_the_component_ceiling_creates_no_component() {
    let router = emulator();
    let app_arn = create_an_app(&router, "avr-component-ceiling").await;

    // Fill the draft to one component short of the ceiling.
    for n in 0..MAX_APP_COMPONENTS_PER_APP_VERSION - 1 {
        post(
            &router,
            "/create-app-version-app-component",
            &json!({
                "appArn": app_arn,
                "name": format!("filler-{n}"),
                "type": "AWS::ResilienceHub::AppCommonAppComponent",
            }),
        )
        .await
        .ok("a filler component");
    }

    // Two new names need two slots and only one is left.
    post(
        &router,
        "/create-app-version-resource",
        &json!({
            "appArn": app_arn,
            "resourceName": "over-the-ceiling",
            "logicalResourceId": {"identifier": "OverTheCeiling"},
            "physicalResourceId": "over-the-ceiling",
            "resourceType": "AWS::SQS::Queue",
            "appComponents": ["first-new-tier", "second-new-tier"],
        }),
    )
    .await
    .refused(
        "two new components with room for one",
        402,
        "ServiceQuotaExceededException",
    );

    // The refused call created neither component: the one remaining slot is still
    // free, so a request naming ONE new component succeeds.
    post(
        &router,
        "/create-app-version-resource",
        &json!({
            "appArn": app_arn,
            "resourceName": "at-the-ceiling",
            "logicalResourceId": {"identifier": "AtTheCeiling"},
            "physicalResourceId": "at-the-ceiling",
            "resourceType": "AWS::SQS::Queue",
            "appComponents": ["first-new-tier"],
        }),
    )
    .await
    .ok("one new component with room for one");

    // And now there is none left.
    post(
        &router,
        "/create-app-version-resource",
        &json!({
            "appArn": app_arn,
            "resourceName": "past-the-ceiling",
            "logicalResourceId": {"identifier": "PastTheCeiling"},
            "physicalResourceId": "past-the-ceiling",
            "resourceType": "AWS::SQS::Queue",
            "appComponents": ["second-new-tier"],
        }),
    )
    .await
    .refused(
        "a new component with no room left",
        402,
        "ServiceQuotaExceededException",
    );
}

/// A `physicalResourceId` longer than the stored
/// `PhysicalResourceId$identifier`'s modelled 255 characters is refused rather
/// than truncated; the bound itself and one below it are accepted.
#[tokio::test]
async fn a_physical_identifier_past_the_modeled_length_is_refused() {
    let router = emulator();
    let app_arn = create_an_app(&router, "avr-identifier-length").await;

    for (case, length, expected_status) in [
        ("one character", 1usize, 200u16),
        ("the modelled 255 ceiling", 255, 200),
        ("one past the ceiling", 256, 400),
    ] {
        let identifier = "r".repeat(length);
        let reply = post(
            &router,
            "/create-app-version-resource",
            &json!({
                "appArn": app_arn,
                "logicalResourceId": {"identifier": format!("Identifier{length}")},
                "physicalResourceId": identifier,
                "resourceType": "AWS::SQS::Queue",
                "appComponents": ["queue-tier"],
            }),
        )
        .await;
        assert_eq!(
            reply.status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {} {:?} {:?}",
            reply.status, reply.error_code, reply.body
        );
        if expected_status == 400 {
            reply.refused(case, 400, "ValidationException");
            // Nothing was persisted for the refused request.
            post(
                &router,
                "/describe-app-version-resource",
                &json!({
                    "appArn": app_arn,
                    "appVersion": DRAFT_APP_VERSION,
                    "logicalResourceId": {"identifier": format!("Identifier{length}")},
                }),
            )
            .await
            .refused(case, 404, "ResourceNotFoundException");
        }
    }
}

/// A resource mapping names a physical resource that REALLY EXISTS — as the service
/// that owns that resource says.
///
/// The rule under test: `CreateAppVersionResource` resolves the `physicalResourceId`
/// it is handed against the service owning a resource of the stated `resourceType`,
/// and refuses the mapping with the modelled 400 `ValidationException` when that
/// service answers that it holds no such resource; a mapping no owning service
/// answered for is accepted. Everything built on the app template afterwards — a
/// resolution, an assessment, a resiliency score — is about the resources the
/// template maps, so a mapping of a resource that is not there would put a resource
/// under assessment that nothing holds.
///
/// The rows differ along what the rule generalises over: the resource CLASS (an
/// object store bucket, a queue, a topic, a table), the FORM the mapping names the
/// resource by (a bare name, a queue url, an ARN), whether the resource was created
/// at all, and a class no owner here is asked about — which is accepted, because
/// nothing answered that it is missing. The publish half is the same rule's
/// consequence: a draft whose only mapping was refused maps no resource, so
/// `PublishAppVersion` refuses to freeze it.
///
/// The half of the mapping rule that takes two crates to read (Resilience Hub asks,
/// the owning service answers), mounted on ONE engine here — which this crate's own
/// integration-test target can do, the owners of the resource classes it asks about
/// being its dev-dependencies. It lives here rather than in the router's test target
/// because that target links EVERY service crate into one binary, whose compiled code
/// has to stay inside the link budget.
mod resource_mapping_existence {
    use std::sync::Arc;

    use bytes::Bytes;
    use serde_json::{json, Value};
    use smithy_server_runtime::MultiServiceRouter;

    /// The region every request below is signed for, and so the region each resource
    /// and each ARN belongs to.
    const REGION: &str = "us-east-1";

    /// The account id every ARN and queue url this emulator mints carries.
    const ACCOUNT: &str = "000000000000";

    /// The refusal a publish of a draft whose template maps no resource earns.
    const EMPTY_TEMPLATE_MESSAGE: &str =
        "Invalid app template. App template must have at least 1 resource";

    /// The services this suite exercises, mounted on ONE engine exactly as
    /// `core/router/src/lib.rs` mounts them: Resilience Hub plus the owners of the
    /// resource classes it asks about.
    fn build_router() -> MultiServiceRouter {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signing is not the subject here, so requests are unauthenticated; the
        // credential scope is still carried, because it is what names the Region and
        // routes the request.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_resiliencehub_awsresiliencehub::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_sns_amazonsimplenotificationservice::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_dynamodb_dynamodb_20120810::EmulatedService::new(engine),
        );
        router
    }

    /// A SigV4 `Authorization` header whose credential scope names `signing_name`,
    /// which is what routes the request. The signature is never checked.
    fn authorization(signing_name: &str) -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{signing_name}/\
             aws4_request, SignedHeaders=host, Signature=00"
        )
    }

    /// What a dispatched request answered: the status, the `x-amzn-errortype` code
    /// (empty on a success) and the parsed body.
    struct Answer {
        status: u16,
        code: String,
        body: Value,
    }

    impl Answer {
        /// The body, asserting the call succeeded.
        fn ok(&self, case: &str) -> &Value {
            assert_eq!(
                self.status, 200,
                "case {case:?}: expected HTTP 200, got {} {:?} {:?}",
                self.status, self.code, self.body
            );
            &self.body
        }

        /// The `message` the answer carried.
        fn message(&self) -> String {
            self.body["message"].as_str().unwrap_or_default().to_string()
        }
    }

    /// One Resilience Hub restJson1 call: `POST <path>` with a JSON body.
    async fn resiliencehub(router: &MultiServiceRouter, path: &str, body: &Value) -> Answer {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://resiliencehub.{REGION}.amazonaws.com{path}"))
            .header("host", format!("resiliencehub.{REGION}.amazonaws.com"))
            .header("content-type", "application/json")
            .header("authorization", authorization("resiliencehub"))
            .body(Bytes::from(body.to_string()))
            .expect("a well-formed request");
        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        let code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        Answer { status, code, body }
    }

    /// One `awsJson` RPC call, requiring a 200: `POST /` carrying
    /// `X-Amz-Target: <target_prefix>.<operation>`.
    async fn rpc(
        router: &MultiServiceRouter,
        signing_name: &str,
        target_prefix: &str,
        json_version: &str,
        operation: &str,
        body: &Value,
    ) -> Value {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
            .header(
                "content-type",
                format!("application/x-amz-json-{json_version}"),
            )
            .header("x-amz-target", format!("{target_prefix}.{operation}"))
            .header("authorization", authorization(signing_name))
            .body(Bytes::from(body.to_string()))
            .expect("a well-formed request");
        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed: Value = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        assert_eq!(
            status, 200,
            "setup: {signing_name} {operation} must succeed, got {status} with {parsed}"
        );
        parsed
    }

    /// `PUT /<bucket>` — Amazon S3's `CreateBucket`.
    ///
    /// A create in us-east-1 carries NO location constraint: that Region is the
    /// unspecified constraint, and S3 refuses a create that names it
    /// (`InvalidLocationConstraint`).
    async fn create_bucket(router: &MultiServiceRouter, bucket: &str) {
        let request = http::Request::builder()
            .method("PUT")
            .uri(format!("/{bucket}"))
            .header("host", format!("s3.{REGION}.amazonaws.com"))
            .header("authorization", authorization("s3"))
            .body(Bytes::new())
            .expect("a well-formed request");
        let response = router.dispatch(request).await;
        assert_eq!(
            response.status().as_u16(),
            200,
            "setup: CreateBucket({bucket:?}) must succeed, got {} with {:?}",
            response.status(),
            String::from_utf8_lossy(response.body())
        );
    }

    /// Create a queue and answer its url.
    async fn create_queue(router: &MultiServiceRouter, name: &str) -> String {
        let created = rpc(
            router,
            "sqs",
            "AmazonSQS",
            "1.0",
            "CreateQueue",
            &json!({"QueueName": name}),
        )
        .await;
        created["QueueUrl"]
            .as_str()
            .unwrap_or_else(|| panic!("setup: CreateQueue({name:?}) answered {created}"))
            .to_string()
    }

    /// Create a topic and answer its ARN. Amazon SNS speaks `awsQuery`, so the request
    /// is a form body.
    async fn create_topic(router: &MultiServiceRouter, name: &str) -> String {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", format!("sns.{REGION}.amazonaws.com"))
            .header("content-type", "application/x-www-form-urlencoded")
            .header("authorization", authorization("sns"))
            .body(Bytes::from(format!(
                "Action=CreateTopic&Version=2010-03-31&Name={name}"
            )))
            .expect("a well-formed request");
        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        let text = String::from_utf8_lossy(response.body()).to_string();
        assert_eq!(
            status, 200,
            "setup: CreateTopic({name:?}) must succeed, got {status} with {text}"
        );
        let opened = text
            .find("<TopicArn>")
            .map(|at| at + "<TopicArn>".len())
            .unwrap_or_else(|| panic!("setup: CreateTopic({name:?}) answered {text}"));
        let closed = text[opened..]
            .find("</TopicArn>")
            .unwrap_or_else(|| panic!("setup: CreateTopic({name:?}) answered {text}"));
        text[opened..opened + closed].to_string()
    }

    /// Create a table with one hash key.
    async fn create_table(router: &MultiServiceRouter, name: &str) {
        rpc(
            router,
            "dynamodb",
            "DynamoDB_20120810",
            "1.0",
            "CreateTable",
            &json!({
                "TableName": name,
                "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
                "BillingMode": "PAY_PER_REQUEST",
            }),
        )
        .await;
    }

    /// Create an application and answer its ARN.
    async fn create_an_app(router: &MultiServiceRouter, name: &str) -> String {
        let created = resiliencehub(router, "/create-app", &json!({"name": name})).await;
        created.ok(name)["app"]["appArn"]
            .as_str()
            .expect("a minted appArn")
            .to_string()
    }

    /// Map one resource into `app_arn`'s draft version.
    async fn map_a_resource(
        router: &MultiServiceRouter,
        app_arn: &str,
        logical: &str,
        resource_type: &str,
        physical: &str,
    ) -> Answer {
        resiliencehub(
            router,
            "/create-app-version-resource",
            &json!({
                "appArn": app_arn,
                "logicalResourceId": {"identifier": logical},
                "physicalResourceId": physical,
                "resourceType": resource_type,
                "appComponents": ["appcommon"],
            }),
        )
        .await
    }

    /// One row of the mapping table.
    struct Mapping {
        label: &'static str,
        resource_type: &'static str,
        /// The `physicalResourceId` the mapping names.
        physical: String,
        /// Whether the service owning this resource class holds it.
        exists: bool,
    }

    /// The whole table: a mapping of a resource its owner holds is stored and reads
    /// back, and a mapping of one its owner says it does not hold is the modelled 400
    /// naming the type and the identifier — while a class no owner here is asked about
    /// is accepted.
    #[tokio::test]
    async fn a_mapping_is_refused_only_where_the_owning_service_holds_no_such_resource() {
        let router = build_router();

        create_bucket(&router, "rh-mapped-bucket").await;
        let queue_url = create_queue(&router, "rh-mapped-queue").await;
        let topic_arn = create_topic(&router, "rh-mapped-topic").await;
        create_table(&router, "RhMappedTable").await;

        let app_arn = create_an_app(&router, "resource-mapping-existence").await;

        let rows = vec![
            Mapping {
                label: "a bucket the object store holds, by name",
                resource_type: "AWS::S3::Bucket",
                physical: "rh-mapped-bucket".to_string(),
                exists: true,
            },
            Mapping {
                label: "a bucket the object store holds, by ARN",
                resource_type: "AWS::S3::Bucket",
                physical: "arn:aws:s3:::rh-mapped-bucket".to_string(),
                exists: true,
            },
            Mapping {
                label: "a bucket nothing created",
                resource_type: "AWS::S3::Bucket",
                physical: "rh-ghost-bucket".to_string(),
                exists: false,
            },
            Mapping {
                label: "a queue the queue service holds, by name",
                resource_type: "AWS::SQS::Queue",
                physical: "rh-mapped-queue".to_string(),
                exists: true,
            },
            Mapping {
                label: "a queue the queue service holds, by url",
                resource_type: "AWS::SQS::Queue",
                physical: queue_url.clone(),
                exists: true,
            },
            Mapping {
                label: "a queue the queue service holds, by ARN",
                resource_type: "AWS::SQS::Queue",
                physical: format!("arn:aws:sqs:{REGION}:{ACCOUNT}:rh-mapped-queue"),
                exists: true,
            },
            Mapping {
                label: "a queue nothing created",
                resource_type: "AWS::SQS::Queue",
                physical: "rh-ghost-queue".to_string(),
                exists: false,
            },
            Mapping {
                label: "a topic the notification service holds, by ARN",
                resource_type: "AWS::SNS::Topic",
                physical: topic_arn.clone(),
                exists: true,
            },
            Mapping {
                label: "a topic nothing created",
                resource_type: "AWS::SNS::Topic",
                physical: format!("arn:aws:sns:{REGION}:{ACCOUNT}:rh-ghost-topic"),
                exists: false,
            },
            Mapping {
                label: "a table the database holds, by name",
                resource_type: "AWS::DynamoDB::Table",
                physical: "RhMappedTable".to_string(),
                exists: true,
            },
            Mapping {
                label: "a table the database holds, by ARN",
                resource_type: "AWS::DynamoDB::Table",
                physical: format!("arn:aws:dynamodb:{REGION}:{ACCOUNT}:table/RhMappedTable"),
                exists: true,
            },
            Mapping {
                label: "a table nothing created",
                resource_type: "AWS::DynamoDB::Table",
                physical: "RhGhostTable".to_string(),
                exists: false,
            },
            Mapping {
                // Nothing here is asked about an instance, so nothing answered that it
                // is missing: the mapping stands.
                label: "a resource class no owner here is asked about",
                resource_type: "AWS::EC2::Instance",
                physical: "i-0123456789abcdef0".to_string(),
                exists: true,
            },
        ];

        for (index, row) in rows.iter().enumerate() {
            let case = row.label;
            let logical = format!("Mapped{index}");
            let mapped = map_a_resource(
                &router,
                &app_arn,
                &logical,
                row.resource_type,
                &row.physical,
            )
            .await;

            if row.exists {
                let body = mapped.ok(case);
                assert_eq!(
                    body["physicalResource"]["physicalResourceId"]["identifier"].as_str(),
                    Some(row.physical.as_str()),
                    "case {case:?}: the mapping must be stored under the identifier the request \
                     named, got {body:?}"
                );
            } else {
                assert_eq!(
                    (mapped.status, mapped.code.as_str()),
                    (400, "ValidationException"),
                    "case {case:?}: expected the modelled 400 ValidationException, got {} {:?} \
                     {:?}",
                    mapped.status,
                    mapped.code,
                    mapped.body
                );
                let expected = format!(
                    "Invalid resource mapping. The given resource does not exist. Resource Type: \
                     {}, Resource Id: {}",
                    row.resource_type, row.physical
                );
                let actual = mapped.message();
                assert_eq!(
                    actual, expected,
                    "case {case:?}: expected {expected:?}, got {actual:?}"
                );
            }

            // The draft holds exactly the mappings that were accepted: a refused one
            // persisted nothing.
            let read = resiliencehub(
                &router,
                "/describe-app-version-resource",
                &json!({
                    "appArn": app_arn,
                    "appVersion": "draft",
                    "logicalResourceId": {"identifier": logical},
                }),
            )
            .await;
            assert_eq!(
                read.status == 200,
                row.exists,
                "case {case:?}: the draft must hold this resource only if the mapping was \
                 accepted, got {} {:?}",
                read.status,
                read.body
            );
        }
    }

    /// A draft whose every mapping was refused maps no resource, so publishing it is
    /// refused too — and mapping one resource that really exists is what makes the same
    /// publish succeed.
    #[tokio::test]
    async fn a_draft_whose_mappings_were_refused_cannot_be_published() {
        let router = build_router();
        let app_arn = create_an_app(&router, "refused-mappings-publish").await;

        // A component, so the draft is not empty — and a mapping of a bucket the object
        // store does not hold, which is refused.
        resiliencehub(
            &router,
            "/create-app-version-app-component",
            &json!({
                "appArn": app_arn,
                "id": "storage-tier",
                "name": "storage-tier",
                "type": "AWS::ResilienceHub::StorageAppComponent",
            }),
        )
        .await
        .ok("the component");
        let refused = map_a_resource(
            &router,
            &app_arn,
            "GhostResource",
            "AWS::S3::Bucket",
            "rh-publish-ghost-bucket",
        )
        .await;
        assert_eq!(
            (refused.status, refused.code.as_str()),
            (400, "ValidationException"),
            "the ghost mapping must be refused, got {} {:?} {:?}",
            refused.status,
            refused.code,
            refused.body
        );

        let unpublishable =
            resiliencehub(&router, "/publish-app-version", &json!({"appArn": app_arn})).await;
        assert_eq!(
            (unpublishable.status, unpublishable.code.as_str()),
            (409, "ConflictException"),
            "a draft mapping no resource must be refused with the modelled 409, got {} {:?} {:?}",
            unpublishable.status,
            unpublishable.code,
            unpublishable.body
        );
        let actual = unpublishable.message();
        assert_eq!(
            actual, EMPTY_TEMPLATE_MESSAGE,
            "expected {EMPTY_TEMPLATE_MESSAGE:?}, got {actual:?}"
        );

        // The same publish succeeds once a resource the object store really holds is
        // mapped.
        create_bucket(&router, "rh-publishable-bucket").await;
        map_a_resource(
            &router,
            &app_arn,
            "RealResource",
            "AWS::S3::Bucket",
            "rh-publishable-bucket",
        )
        .await
        .ok("the real mapping");
        let published =
            resiliencehub(&router, "/publish-app-version", &json!({"appArn": app_arn})).await;
        published.ok("the publish");
    }
}

/// The resources of an app version that were IMPORTED from its input sources,
/// rather than declared one by one through the app template.
///
/// The rule under test: `ImportResourcesToDraftAppVersion` registers each input
/// source the request names on the addressed application's DRAFT version and stores,
/// as discovered resources of that version, the resources the service that OWNS each
/// source reports for it, honouring the request's import strategy — `ReplaceAll`
/// replacing what earlier imports contributed, the additive default leaving it in
/// place — and answers the import it started, whose status the clock moves to its
/// terminal value one span later and which
/// `DescribeDraftAppVersionResourcesImportStatus` reports until another import
/// supersedes it. A source the owning service answers it holds nothing under, and a
/// request naming no source this service reads resources off at all, are refused with
/// the modelled 400.
///
/// The half of that rule that takes two crates to read (Resilience Hub asks, the
/// service holding the source answers), mounted on ONE engine here — which this
/// crate's own integration-test target can do, the holder of the sources it asks
/// about being a dev-dependency. It lives here rather than in the router's test
/// target because that target links EVERY service crate into one binary, whose
/// compiled code has to stay inside the link budget.
mod draft_app_version_resource_import {
    use std::sync::Arc;
    use std::time::Duration;

    use bytes::Bytes;
    use serde_json::{json, Value};
    use service_com_amazonaws_resiliencehub_awsresiliencehub::state::resource_imports::{
        IMPORT_STATUS_PENDING, IMPORT_STATUS_SUCCESS, MAX_INPUT_SOURCES_PER_APP_VERSION,
    };
    use service_com_amazonaws_resiliencehub_awsresiliencehub::state::ComAmazonawsResiliencehubAwsresiliencehubState;
    use smithy_server_runtime::MultiServiceRouter;

    /// The region every request below is signed for, and so the region each group
    /// and each imported resource belongs to.
    const REGION: &str = "us-east-1";

    /// The account id every ARN this emulator mints carries.
    const ACCOUNT: &str = "000000000000";

    /// The service configuration a group has to carry for Resource Groups to record
    /// a static membership against it — one of the types that service's
    /// `GroupResources` documents, and one declaring no allowed-resource-types
    /// limit, so the group admits a member of any class.
    const STATIC_MEMBERSHIP_CONFIGURATION: &str = "AWS::EC2::HostManagement";

    /// The refusal a read of an application's import status earns while no import
    /// has been started for it. Source: the recorded Resilience Hub answer for that
    /// read, which states the import request rather than the application.
    const NO_IMPORT_MESSAGE: &str = "Resource import request was never made.";

    /// Resilience Hub and the service that HOLDS the input sources it imports from,
    /// mounted on ONE engine exactly as `core/router/src/lib.rs` mounts them, with
    /// the engine handed back so a case can move the clock an import is waiting on.
    struct Emulator {
        engine: Arc<engine::InMemoryEngine>,
        router: MultiServiceRouter,
    }

    /// Build that emulator.
    fn emulator() -> Emulator {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signing is not the subject here, so requests are unauthenticated; the
        // credential scope is still carried, because it is what names the Region and
        // routes the request.
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_resiliencehub_awsresiliencehub::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        router.register_service(
            service_com_amazonaws_resourcegroups_ardi::EmulatedService::new(Arc::clone(&engine)),
        );
        Emulator { engine, router }
    }

    /// A SigV4 `Authorization` header whose credential scope names `signing_name`,
    /// which is what routes the request. The signature is never checked.
    fn authorization(signing_name: &str) -> String {
        format!(
            "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{signing_name}/\
             aws4_request, SignedHeaders=host, Signature=00"
        )
    }

    /// What a dispatched request answered: the status, the `x-amzn-errortype` code
    /// (empty on a success) and the parsed body.
    #[derive(Debug)]
    struct Answer {
        status: u16,
        code: String,
        body: Value,
    }

    impl Answer {
        /// The body, asserting the call succeeded.
        fn ok(&self, case: &str) -> &Value {
            assert_eq!(
                self.status, 200,
                "case {case:?}: expected HTTP 200, got {} {:?} {:?}",
                self.status, self.code, self.body
            );
            &self.body
        }

        /// The `message` the answer carried.
        fn message(&self) -> String {
            self.body["message"].as_str().unwrap_or_default().to_string()
        }
    }

    /// One restJson1 call to `signing_name`: `POST <path>` with a JSON body.
    async fn call(
        router: &MultiServiceRouter,
        signing_name: &str,
        path: &str,
        body: &Value,
    ) -> Answer {
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{signing_name}.{REGION}.amazonaws.com{path}"))
            .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
            .header("content-type", "application/json")
            .header("authorization", authorization(signing_name))
            .body(Bytes::from(body.to_string()))
            .expect("a well-formed request");
        let response = router.dispatch(request).await;
        let status = response.status().as_u16();
        let code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();
        let body = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        Answer { status, code, body }
    }

    /// One Resilience Hub call.
    async fn resiliencehub(router: &MultiServiceRouter, path: &str, body: &Value) -> Answer {
        call(router, "resiliencehub", path, body).await
    }

    /// One Resource Groups call.
    async fn resource_groups(router: &MultiServiceRouter, path: &str, body: &Value) -> Answer {
        call(router, "resource-groups", path, body).await
    }

    /// Create an application and answer its ARN.
    async fn create_an_app(router: &MultiServiceRouter, name: &str) -> String {
        let created = resiliencehub(router, "/create-app", &json!({"name": name})).await;
        created.ok(name)["app"]["appArn"]
            .as_str()
            .expect("a minted appArn")
            .to_string()
    }

    /// Create a resource group holding `members`, and answer its ARN.
    async fn create_a_group(
        router: &MultiServiceRouter,
        name: &str,
        members: &[String],
    ) -> String {
        let created = resource_groups(
            router,
            "/groups",
            &json!({
                "Name": name,
                "Configuration": [{"Type": STATIC_MEMBERSHIP_CONFIGURATION}],
            }),
        )
        .await;
        let group_arn = created.ok(name)["Group"]["GroupArn"]
            .as_str()
            .expect("a minted GroupArn")
            .to_string();
        if !members.is_empty() {
            resource_groups(
                router,
                "/group-resources",
                &json!({"Group": group_arn, "ResourceArns": members}),
            )
            .await
            .ok(name);
        }
        group_arn
    }

    /// Import `body` into a draft version.
    async fn import(router: &MultiServiceRouter, body: &Value) -> Answer {
        resiliencehub(router, "/import-resources-to-draft-app-version", body).await
    }

    /// The resources `app_arn`'s draft version holds, read back the way a client
    /// reads an app version's resources: resolve the version, then list what that
    /// resolution mapped.
    async fn resolved_resources(
        router: &MultiServiceRouter,
        case: &str,
        app_arn: &str,
    ) -> Vec<Value> {
        resiliencehub(
            router,
            "/resolve-app-version-resources",
            &json!({"appArn": app_arn, "appVersion": "draft"}),
        )
        .await
        .ok(case);
        let listed = resiliencehub(
            router,
            "/list-app-version-resources",
            &json!({"appArn": app_arn, "appVersion": "draft"}),
        )
        .await;
        listed.ok(case)["physicalResources"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    }

    /// The physical identifiers of `resources`, sorted, so a case compares the SET a
    /// version holds rather than one listing's order.
    fn physical_identifiers(resources: &[Value]) -> Vec<String> {
        let mut identifiers: Vec<String> = resources
            .iter()
            .map(|resource| {
                resource["physicalResourceId"]["identifier"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string()
            })
            .collect();
        identifiers.sort();
        identifiers
    }

    /// The ARN of a queue of this account and region.
    fn queue_arn(name: &str) -> String {
        format!("arn:aws:sqs:{REGION}:{ACCOUNT}:{name}")
    }

    /// The ARN of a bucket — an object store ARN names neither a region nor an
    /// account, so an imported bucket takes both from the source it came from.
    fn bucket_arn(name: &str) -> String {
        format!("arn:aws:s3:::{name}")
    }

    /// One row of the import table: what the source holds, and what the draft holds
    /// once it has been imported.
    struct Import {
        label: &'static str,
        /// The group's members, or none for a row that imports no group at all.
        members: Vec<String>,
        /// Whether the row imports a Terraform state file instead of a group.
        terraform: bool,
        /// The physical identifiers the draft must hold afterwards.
        expected: Vec<String>,
    }

    /// The whole table: an import stores exactly the resources the service holding
    /// the source reports for it.
    ///
    /// The rows differ along what the rule generalises over: how many resources the
    /// source holds (none, one, several), the CLASS of each one and the form its ARN
    /// takes (a regional ARN naming its own account, a global one naming neither),
    /// and a kind of source no component of this emulator holds resources for, which
    /// is registered and discovers nothing.
    #[tokio::test]
    async fn an_import_stores_the_resources_the_source_service_reports() {
        let Emulator { router, .. } = emulator();
        let rows = [
            Import {
                label: "a group holding one queue",
                members: vec![queue_arn("rh-import-orders")],
                terraform: false,
                expected: vec![queue_arn("rh-import-orders")],
            },
            Import {
                label: "a group holding a queue and a bucket",
                members: vec![queue_arn("rh-import-events"), bucket_arn("rh-import-store")],
                terraform: false,
                expected: vec![bucket_arn("rh-import-store"), queue_arn("rh-import-events")],
            },
            Import {
                label: "a group holding nothing",
                members: Vec::new(),
                terraform: false,
                expected: Vec::new(),
            },
            Import {
                label: "a Terraform state file no component here holds resources for",
                members: Vec::new(),
                terraform: true,
                expected: Vec::new(),
            },
        ];

        for (position, row) in rows.iter().enumerate() {
            let case = row.label;
            let app_arn = create_an_app(&router, &format!("rh-import-{position}")).await;
            let request = if row.terraform {
                json!({
                    "appArn": app_arn,
                    "terraformSources": [{"s3StateFileUrl": "s3://rh-import-state/app.tfstate"}],
                })
            } else {
                let group_arn =
                    create_a_group(&router, &format!("rh-import-group-{position}"), &row.members)
                        .await;
                json!({"appArn": app_arn, "sourceArns": [group_arn]})
            };
            let started = import(&router, &request).await;
            let reported = started.ok(case);
            assert_eq!(
                reported["appVersion"].as_str(),
                Some("draft"),
                "case {case:?}: an import writes the draft, got {reported}"
            );
            assert_eq!(
                reported["status"].as_str(),
                Some(IMPORT_STATUS_PENDING),
                "case {case:?}: expected the started import's status, got {reported}"
            );
            assert_eq!(
                reported["sourceArns"], request["sourceArns"],
                "case {case:?}: expected the imported sources echoed, got {reported}"
            );
            assert_eq!(
                reported["terraformSources"], request["terraformSources"],
                "case {case:?}: expected the imported state files echoed, got {reported}"
            );

            let held = resolved_resources(&router, case, &app_arn).await;
            let actual = physical_identifiers(&held);
            assert_eq!(
                actual, row.expected,
                "case {case:?}: expected the draft to hold {:?}, got {actual:?}",
                row.expected
            );
            for resource in &held {
                assert_eq!(
                    resource["sourceType"].as_str(),
                    Some("Discovered"),
                    "case {case:?}: an imported resource is discovered, got {resource}"
                );
                assert_eq!(
                    resource["physicalResourceId"]["type"].as_str(),
                    Some("Arn"),
                    "case {case:?}: a member named by ARN is identified by one, got {resource}"
                );
                assert_eq!(
                    resource["physicalResourceId"]["awsRegion"].as_str(),
                    Some(REGION),
                    "case {case:?}: expected the source's own Region, got {resource}"
                );
                assert_eq!(
                    resource["physicalResourceId"]["awsAccountId"].as_str(),
                    Some(ACCOUNT),
                    "case {case:?}: expected the source's own account, got {resource}"
                );
                assert_eq!(
                    resource["logicalResourceId"]["resourceGroupName"].as_str(),
                    Some(format!("rh-import-group-{position}").as_str()),
                    "case {case:?}: expected the group the resource belongs to, got {resource}"
                );
            }
        }
    }

    /// The strategy decides what an import REPLACES: the additive default leaves
    /// what the draft holds, `ReplaceAll` drops what earlier imports contributed —
    /// and neither touches a resource a caller declared through the app template,
    /// which came from no input source.
    #[tokio::test]
    async fn the_import_strategy_decides_what_an_import_replaces() {
        let Emulator { router, .. } = emulator();
        let app_arn = create_an_app(&router, "rh-import-strategy").await;
        let first = create_a_group(
            &router,
            "rh-import-strategy-one",
            &[queue_arn("rh-strategy-orders")],
        )
        .await;
        let second = create_a_group(
            &router,
            "rh-import-strategy-two",
            &[bucket_arn("rh-strategy-store")],
        )
        .await;

        // A resource the CALLER declared, which no import strategy may remove. No
        // object store is mounted here, so nothing answers that the bucket is
        // missing and the mapping stands.
        resiliencehub(
            &router,
            "/create-app-version-resource",
            &json!({
                "appArn": app_arn,
                "logicalResourceId": {"identifier": "DeclaredBucket"},
                "physicalResourceId": "rh-strategy-declared",
                "resourceType": "AWS::S3::Bucket",
                "appComponents": ["appcommon"],
            }),
        )
        .await
        .ok("the declared resource");

        let declared = "rh-strategy-declared".to_string();
        for (case, request, expected) in [
            (
                "the first group, with no strategy stated",
                json!({"appArn": app_arn, "sourceArns": [first]}),
                vec![declared.clone(), queue_arn("rh-strategy-orders")],
            ),
            (
                "the same group again, added only",
                json!({
                    "appArn": app_arn,
                    "sourceArns": [first],
                    "importStrategy": "AddOnly",
                }),
                vec![declared.clone(), queue_arn("rh-strategy-orders")],
            ),
            (
                "a second group, added only",
                json!({
                    "appArn": app_arn,
                    "sourceArns": [second],
                    "importStrategy": "AddOnly",
                }),
                vec![
                    bucket_arn("rh-strategy-store"),
                    declared.clone(),
                    queue_arn("rh-strategy-orders"),
                ],
            ),
            (
                "the second group alone, replacing all",
                json!({
                    "appArn": app_arn,
                    "sourceArns": [second],
                    "importStrategy": "ReplaceAll",
                }),
                vec![bucket_arn("rh-strategy-store"), declared.clone()],
            ),
        ] {
            import(&router, &request).await.ok(case);
            let held = resolved_resources(&router, case, &app_arn).await;
            let actual = physical_identifiers(&held);
            let mut expected = expected;
            expected.sort();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the draft to hold {expected:?}, got {actual:?}"
            );
        }
    }

    /// A request that names no source this service can read resources off is
    /// refused, and nothing is registered for it.
    ///
    /// The rows differ along what the rule generalises over: a request naming no
    /// source at all, an ARN naming a resource rather than a source, an ARN naming a
    /// source kind this service does not import from, a source the owning service
    /// answers it holds nothing under, and an application that does not exist.
    #[tokio::test]
    async fn an_import_is_refused_where_the_request_names_no_readable_source() {
        let Emulator { router, .. } = emulator();
        let app_arn = create_an_app(&router, "rh-import-refusals").await;
        let absent_group = format!("arn:aws:resource-groups:{REGION}:{ACCOUNT}:group/rh-no-group");
        let unknown_app = format!("arn:aws:resiliencehub:{REGION}:{ACCOUNT}:app/rh-no-app");
        // One entry past the ceiling on the sources one app version holds — which is
        // also the ceiling on the readings one import may ask for, each entry costing
        // a reading of the component that holds it.
        let over_the_ceiling: Vec<String> = (0..=MAX_INPUT_SOURCES_PER_APP_VERSION)
            .map(|index| {
                format!("arn:aws:resource-groups:{REGION}:{ACCOUNT}:group/rh-many-{index}")
            })
            .collect();

        for (case, request, status, code) in [
            (
                "a request naming no source at all",
                json!({"appArn": app_arn}),
                400,
                "ValidationException",
            ),
            (
                "a request naming one source more than an app version holds",
                json!({"appArn": app_arn, "sourceArns": over_the_ceiling}),
                402,
                "ServiceQuotaExceededException",
            ),
            (
                "an ARN naming a resource rather than a source",
                json!({"appArn": app_arn, "sourceArns": [queue_arn("rh-refused-queue")]}),
                400,
                "ValidationException",
            ),
            (
                "an ARN naming a source kind this service does not import from",
                json!({
                    "appArn": app_arn,
                    "sourceArns": [format!(
                        "arn:aws:servicecatalog:{REGION}:{ACCOUNT}:applications/rh-app"
                    )],
                }),
                400,
                "ValidationException",
            ),
            (
                "a group the owning service answers it does not hold",
                json!({"appArn": app_arn, "sourceArns": [absent_group.clone()]}),
                400,
                "ValidationException",
            ),
            (
                "an application that does not exist",
                json!({"appArn": unknown_app, "sourceArns": [absent_group.clone()]}),
                404,
                "ResourceNotFoundException",
            ),
        ] {
            let refused = import(&router, &request).await;
            assert_eq!(
                (refused.status, refused.code.as_str()),
                (status, code),
                "case {case:?}: expected {status} {code}, got {} {:?} {:?}",
                refused.status,
                refused.code,
                refused.body
            );
            assert!(
                !refused.message().is_empty(),
                "case {case:?}: a refusal states why, got {:?}",
                refused.body
            );
        }

        // Nothing was registered by any of them: the application still has no import
        // to report.
        let unimported = resiliencehub(
            &router,
            "/describe-draft-app-version-resources-import-status",
            &json!({"appArn": app_arn}),
        )
        .await;
        assert_eq!(
            (unimported.status, unimported.code.as_str()),
            (404, "ResourceNotFoundException"),
            "case \"a refused import registers nothing\": expected the modelled 404, got {} {:?} \
             {:?}",
            unimported.status,
            unimported.code,
            unimported.body
        );
        let actual = unimported.message();
        assert_eq!(
            actual, NO_IMPORT_MESSAGE,
            "case \"a refused import registers nothing\": expected {NO_IMPORT_MESSAGE:?}, got \
             {actual:?}"
        );
    }

    /// The import's STATUS is the clock's: it is reported non-terminal until the
    /// import is due and terminal from then on, with the instant it changed status
    /// beside it — and an application no import has been started for has no import
    /// to report.
    #[tokio::test]
    async fn the_import_status_is_the_clock_s() {
        let Emulator { engine, router } = emulator();
        let app_arn = create_an_app(&router, "rh-import-status").await;
        let group = create_a_group(
            &router,
            "rh-import-status-group",
            &[queue_arn("rh-status-orders")],
        )
        .await;

        let missing = resiliencehub(
            &router,
            "/describe-draft-app-version-resources-import-status",
            &json!({"appArn": app_arn}),
        )
        .await;
        assert_eq!(
            (missing.status, missing.code.as_str()),
            (404, "ResourceNotFoundException"),
            "case \"an application no import was started for\": expected the modelled 404, got {} \
             {:?} {:?}",
            missing.status,
            missing.code,
            missing.body
        );
        let actual = missing.message();
        assert_eq!(
            actual, NO_IMPORT_MESSAGE,
            "case \"an application no import was started for\": expected {NO_IMPORT_MESSAGE:?}, \
             got {actual:?}"
        );

        import(&router, &json!({"appArn": app_arn, "sourceArns": [group]}))
            .await
            .ok("the import");

        let running = resiliencehub(
            &router,
            "/describe-draft-app-version-resources-import-status",
            &json!({"appArn": app_arn}),
        )
        .await;
        let reported = running.ok("a running import");
        assert_eq!(
            reported["status"].as_str(),
            Some(IMPORT_STATUS_PENDING),
            "case \"a running import\": expected the non-terminal status, got {reported}"
        );
        let started_change = reported["statusChangeTime"].as_f64().unwrap_or_default();
        assert!(
            started_change > 0.0,
            "case \"a running import\": expected the instant it was started, got {reported}"
        );

        // The clock the import is waiting on, moved to just after the instant it was
        // started, so this case reads what the FINISHED import reports without
        // waiting for its span — and the instant it finished still follows the
        // instant it began.
        {
            let state = engine.state::<ComAmazonawsResiliencehubAwsresiliencehubState>();
            let mut store = state.lock();
            let import = store
                .draft_resource_import_mut(&app_arn)
                .expect("the import the call recorded");
            import.completes_at = import.started_at + Duration::from_millis(1);
        }

        let finished = resiliencehub(
            &router,
            "/describe-draft-app-version-resources-import-status",
            &json!({"appArn": app_arn}),
        )
        .await;
        let reported = finished.ok("a finished import");
        assert_eq!(
            reported["status"].as_str(),
            Some(IMPORT_STATUS_SUCCESS),
            "case \"a finished import\": expected the terminal status, got {reported}"
        );
        let finished_change = reported["statusChangeTime"].as_f64().unwrap_or_default();
        assert!(
            finished_change > started_change,
            "case \"a finished import\": expected a later statusChangeTime than \
             {started_change}, got {finished_change}"
        );
        assert!(
            reported.get("errorMessage").is_none() && reported.get("errorDetails").is_none(),
            "case \"a finished import\": an import that did not fail reports no failure, got \
             {reported}"
        );
    }
}
