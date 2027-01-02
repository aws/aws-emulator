// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a function placed on a capacity provider's MANAGED INSTANCES
//! reports about a version published from it, and about the scaling of that version.
//!
//! Three rules under test, all of them about the qualifier a Managed Instances function is
//! addressed at rather than about the function as a whole:
//!
//! 1. A version published from a configuration that names a capacity provider is a resource
//!    that provider has to take on — what the provider runs is the versions registered with
//!    it — so the publish only STARTS its creation: the version reports `StateReason` "The
//!    function is being created." with `StateReasonCode` `Creating` (the pair
//!    `StateReasonCode` documents for that phase: "When the code is Creating, you can't
//!    invoke or modify the function") until the CLOCK makes the creation due, beside the
//!    `State` of the function whose configuration it froze. A version published from a
//!    function Lambda places on its own fleet has nothing to be taken on by and reports
//!    neither member.
//! 2. `GetFunctionScalingConfig` reports `AppliedFunctionScalingConfig`, "the scaling
//!    configuration that is currently applied to the function [...] the actual scaling
//!    settings in effect", and `RequestedFunctionScalingConfig`, "the scaling configuration
//!    that was requested". Scaling a Managed Instances function is the SERVICE's job from
//!    the moment the function exists, so a qualifier no `PutFunctionScalingConfig` call has
//!    touched already has the service-managed bounds IN EFFECT, and reports no requested
//!    configuration, which is what a call then makes outstanding.
//! 3. `PutFunctionScalingConfig`'s `FunctionState` is "the current state of the function
//!    after applying the scaling configuration": the configuration is applied to the
//!    qualifier its `@required` `Qualifier` names, so the state reported is that
//!    qualifier's — a published version, and the published view of the unpublished
//!    configuration, are what the provider runs, so they report the lifecycle `State` rather
//!    than the `ActiveNonInvocable` the unpublished configuration of such a function settles
//!    into.
//!
//! Every row drives real HTTP requests through the router and reads each value back through
//! `GetFunctionConfiguration` and `GetFunctionScalingConfig`, so a value that was answered
//! but never stored fails here. The rows differ along what the rules generalise over:
//! whether the function names a capacity provider, which placement members it states, which
//! qualifier is addressed (a published version number and the published view of the
//! unpublished configuration), and the bounds a call asks for. Nothing waits for a span of
//! wall clock: a span the CLOCK owes is brought forward by moving the stored due instant,
//! which is what the clock itself would do.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::ComAmazonawsLambdaAwsgirapiserviceState;
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, package_bytes, router_on, zip_file, Answer,
    ACCOUNT, REGION, ROLE,
};

/// Where `CreateFunction` and the function reads are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where the capacity-provider operations are bound, from
/// `smithy_query(query="operation", operation="CreateCapacityProvider")`.
const CAPACITY_PROVIDERS_URI: &str = "/2025-11-30/capacity-providers";

/// A well-formed capacity-provider operator role ARN.
const OPERATOR_ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-capacity";

/// The provider every managed function here runs on.
const PROVIDER: &str = "version-fleet";

/// The published view of the unpublished configuration, one of the two forms the model's
/// `PublishedFunctionQualifier` admits
/// (`smithy_query(query="shape", shape="PublishedFunctionQualifier")`:
/// `^(\$LATEST\.PUBLISHED|[0-9]+)$`).
const LATEST_PUBLISHED: &str = "$LATEST.PUBLISHED";

/// The `StateReason` and `StateReasonCode` a resource still being created reports, written
/// out here rather than read from a crate constant so a change to either fails this suite.
/// `StateReasonCode` documents the pair: "When the code is Creating, you can't invoke or
/// modify the function."
const CREATING_REASON: &str = "The function is being created.";
/// See [`CREATING_REASON`].
const CREATING_CODE: &str = "Creating";

/// The `State` values this suite expects, from `smithy_query(query="shape", shape="State")`
/// (`Pending | Active | Inactive | Failed | Deactivating | Deactivated | ActiveNonInvocable |
/// Deleting`).
const STATE_ACTIVE: &str = "Active";
/// See [`STATE_ACTIVE`].
const STATE_ACTIVE_NON_INVOCABLE: &str = "ActiveNonInvocable";

/// The minimum number of execution environments the service itself keeps a Managed
/// Instances function's qualifier at while no call has asked for anything else. Written as
/// the number itself rather than as a crate constant, so a changed floor fails here; it sits
/// inside the modelled `0..15000` range of both `FunctionScalingConfig` members.
const SERVICE_MANAGED_MINIMUM: i64 = 3;

/// The ARN a capacity provider of `name` carries.
fn provider_arn(name: &str) -> String {
    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:capacity-provider:{name}")
}

/// `CreateCapacityProvider`, stating the required configuration alone.
async fn create_provider(router: &MultiServiceRouter, name: &str) -> Answer {
    json_call(
        router,
        "POST",
        CAPACITY_PROVIDERS_URI,
        &json!({
            "CapacityProviderName": name,
            "VpcConfig": { "SubnetIds": ["subnet-10000000"], "SecurityGroupIds": [] },
            "PermissionsConfig": { "CapacityProviderOperatorRoleArn": OPERATOR_ROLE },
        }),
    )
    .await
}

/// `GetFunctionConfiguration` on `name` at `qualifier`.
async fn get_configuration(
    router: &MultiServiceRouter,
    name: &str,
    qualifier: &str,
) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{FUNCTIONS_URI}/{name}/configuration?Qualifier={qualifier}"),
        &Value::Null,
    )
    .await
}

/// `PublishVersion` on `name`.
async fn publish_version(router: &MultiServiceRouter, name: &str) -> Answer {
    json_call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/versions"),
        &json!({}),
    )
    .await
}

/// `GetFunctionScalingConfig` on `name` at the published `qualifier`
/// (`GET /2025-11-30/functions/{FunctionName}/function-scaling-config`).
async fn get_scaling(router: &MultiServiceRouter, name: &str, qualifier: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!(
            "/2025-11-30/functions/{name}/function-scaling-config?Qualifier={}",
            qualifier.replace('$', "%24")
        ),
        &Value::Null,
    )
    .await
}

/// `PutFunctionScalingConfig` on `name` at the published `qualifier`, asking for `minimum`
/// execution environments and no maximum.
async fn put_scaling(
    router: &MultiServiceRouter,
    name: &str,
    qualifier: &str,
    minimum: i64,
) -> Answer {
    json_call(
        router,
        "PUT",
        &format!(
            "/2025-11-30/functions/{name}/function-scaling-config?Qualifier={}",
            qualifier.replace('$', "%24")
        ),
        &json!({ "FunctionScalingConfig": { "MinExecutionEnvironments": minimum } }),
    )
    .await
}

/// Move every stored version's CREATION instant into the past, so the next read
/// materialises the end of the creation the clock owes. This is what waiting would do,
/// without waiting.
fn make_version_creation_due(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let mut store = state.lock();
    let past = SystemTime::now() - Duration::from_secs(1);
    for function in store.functions.values_mut() {
        for version in function.versions.values_mut() {
            if version.creating_due.is_some() {
                version.creating_due = Some(past);
            }
        }
    }
}

/// One row: a function to create, and whether its configuration names a capacity provider.
struct Row {
    case: &'static str,
    function: &'static str,
    /// The placement the create states, beside the provider's ARN; `None` names no provider
    /// at all, which is the function Lambda places on its own fleet.
    placement: Option<Value>,
}

/// The rows: a placement naming only its provider, placements naming each of its optional
/// members, and the contrast of a function that names no provider.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a placement naming only its provider",
            function: "managed-version-plain",
            placement: Some(json!({})),
        },
        Row {
            case: "a placement naming the memory per vCPU",
            function: "managed-version-memory",
            placement: Some(json!({ "ExecutionEnvironmentMemoryGiBPerVCpu": 4 })),
        },
        Row {
            case: "a placement naming the per-environment concurrency",
            function: "managed-version-concurrency",
            placement: Some(json!({ "PerExecutionEnvironmentMaxConcurrency": 32 })),
        },
        Row {
            case: "a function that runs on no capacity provider",
            function: "fleet-version",
            placement: None,
        },
    ]
}

/// `CreateFunction` for one row, with the function already settled.
async fn create_row_function(
    engine: &Arc<engine::InMemoryEngine>,
    router: &MultiServiceRouter,
    row: &Row,
) {
    let mut body = json!({
        "FunctionName": row.function,
        "Role": ROLE,
        "Runtime": "python3.13",
        "Handler": "index.handler",
        "Code": { "ZipFile": zip_file(&package_bytes(64)) },
    });
    if let Some(placement) = &row.placement {
        let mut managed = placement.clone();
        managed["CapacityProviderArn"] = json!(provider_arn(PROVIDER));
        body["CapacityProviderConfig"] =
            json!({ "LambdaManagedInstancesCapacityProviderConfig": managed });
    }
    let created = create_function(router, &body).await;
    assert_eq!(
        created.status,
        201,
        "case {:?}: CreateFunction must answer 201, got {} {}",
        row.case,
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    make_activation_due(engine);
}

/// RULE 1: the publish of a version from a Managed Instances configuration answers with the
/// version's own creation still in flight — the documented reason and code — beside the
/// `State` of the function it froze, every read of the version reports the same until the
/// clock makes the creation due, and neither member is reported for a version of a function
/// Lambda places on its own fleet.
#[tokio::test]
async fn a_managed_instances_version_reports_its_creation_until_the_clock_closes_it() {
    for row in rows() {
        let case = row.case;
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        create_provider(&router, PROVIDER).await;
        create_row_function(&engine, &router, &row).await;

        // What the row expects: a version of a managed-instances function is being taken on
        // by the provider, so it reports the creation; one of a fleet function reports
        // nothing beside its state.
        let expected = row
            .placement
            .is_some()
            .then(|| (CREATING_REASON.to_string(), CREATING_CODE.to_string()));

        let published = publish_version(&router, row.function).await;
        assert_eq!(
            published.status,
            201,
            "case {case:?}: PublishVersion must answer 201, got {} {}",
            published.status,
            String::from_utf8_lossy(&published.body)
        );
        for (surface, answer) in [
            ("PublishVersion", &published),
            (
                "GetFunctionConfiguration at the version",
                &get_configuration(&router, row.function, "1").await,
            ),
        ] {
            assert_eq!(
                (answer.string("StateReason"), answer.string("StateReasonCode")),
                (
                    expected.as_ref().map(|(reason, _)| reason.clone()),
                    expected.as_ref().map(|(_, code)| code.clone())
                ),
                "case {case:?}: {surface} must report {expected:?}, got {}",
                String::from_utf8_lossy(&answer.body)
            );
            // The state beside it is the function's own, which the provider has provisioned
            // already: a published version is what the provider runs, so it is invocable
            // where the unpublished configuration of such a function is not.
            assert_eq!(
                answer.string("State").as_deref(),
                Some(STATE_ACTIVE),
                "case {case:?}: {surface} must report State {STATE_ACTIVE}, got {}",
                String::from_utf8_lossy(&answer.body)
            );
        }

        // The unpublished configuration of the same function reports no creation at all: it
        // is the VERSION the publish created, not the function.
        let unpublished = get_configuration(&router, row.function, "$LATEST").await;
        assert_eq!(
            (
                unpublished.string("StateReason"),
                unpublished.string("StateReasonCode"),
                unpublished.string("State")
            ),
            (
                None,
                None,
                Some(if row.placement.is_some() {
                    STATE_ACTIVE_NON_INVOCABLE.to_string()
                } else {
                    STATE_ACTIVE.to_string()
                })
            ),
            "case {case:?}: the settled unpublished configuration reports no creation, got {}",
            String::from_utf8_lossy(&unpublished.body)
        );

        // And the creation is owed by the CLOCK: once it is due, the version reports neither
        // member, whichever kind of function it belongs to.
        make_version_creation_due(&engine);
        let settled = get_configuration(&router, row.function, "1").await;
        assert_eq!(
            (settled.string("StateReason"), settled.string("StateReasonCode")),
            (None, None),
            "case {case:?}: a version whose creation the clock has closed reports neither \
             member, got {}",
            String::from_utf8_lossy(&settled.body)
        );
    }
}

/// RULE 2 and RULE 3: a qualifier no call has configured reports the service-managed bounds
/// as the ones IN EFFECT and as the ones REQUESTED, and the write reports the state of the
/// qualifier it was applied to.
#[tokio::test]
async fn an_unconfigured_qualifier_reports_the_service_managed_bounds_as_applied() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    create_provider(&router, PROVIDER).await;
    let row = Row {
        case: "a placement naming only its provider",
        function: "managed-scaling",
        placement: Some(json!({})),
    };
    create_row_function(&engine, &router, &row).await;
    let published = publish_version(&router, row.function).await;
    assert_eq!(
        published.status,
        201,
        "PublishVersion must answer 201, got {} {}",
        published.status,
        String::from_utf8_lossy(&published.body)
    );

    // Both forms the model's `PublishedFunctionQualifier` admits, and the bounds a caller may
    // then ask for on each.
    for (qualifier, asked_for) in [(LATEST_PUBLISHED, 7_i64), ("1", 12_i64)] {
        let read = get_scaling(&router, row.function, qualifier).await;
        assert_eq!(
            read.status,
            200,
            "qualifier {qualifier:?}: GetFunctionScalingConfig must answer 200, got {} {}",
            read.status,
            String::from_utf8_lossy(&read.body)
        );
        assert_eq!(
            (
                read.json().get("AppliedFunctionScalingConfig").cloned(),
                read.json().get("RequestedFunctionScalingConfig").cloned()
            ),
            (
                Some(json!({ "MinExecutionEnvironments": SERVICE_MANAGED_MINIMUM })),
                None
            ),
            "qualifier {qualifier:?}: expected the service-managed floor reported as the \
             configuration in effect, with nothing outstanding to report as requested, got {}",
            String::from_utf8_lossy(&read.body)
        );

        // And the write reports the state of the qualifier it was applied to: a published
        // qualifier of a Managed Instances function is what the provider runs, so it is
        // `Active` where the unpublished configuration is `ActiveNonInvocable`.
        let written = put_scaling(&router, row.function, qualifier, asked_for).await;
        assert_eq!(
            (written.status, written.string("FunctionState")),
            (202, Some(STATE_ACTIVE.to_string())),
            "qualifier {qualifier:?}: expected 202 and FunctionState {STATE_ACTIVE}, got {} {}",
            written.status,
            String::from_utf8_lossy(&written.body)
        );

        // What the call asked for is outstanding, so it is reported as REQUESTED and the
        // bounds in effect are still the service-managed ones.
        let outstanding = get_scaling(&router, row.function, qualifier).await;
        assert_eq!(
            outstanding
                .json()
                .get("RequestedFunctionScalingConfig")
                .cloned(),
            Some(json!({ "MinExecutionEnvironments": asked_for })),
            "qualifier {qualifier:?}: expected the request {asked_for} reported as requested, \
             got {}",
            String::from_utf8_lossy(&outstanding.body)
        );
    }
}
