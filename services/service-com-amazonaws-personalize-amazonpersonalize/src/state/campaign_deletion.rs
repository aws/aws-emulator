// SPDX-License-Identifier: CC0-1.0

//! What a `DeleteCampaign` this service accepts leaves behind, on BOTH planes.
//!
//! RULE: deleting a campaign removes the deployment it names — the control plane stops
//! reporting that campaign and the inference plane stops serving it — while the solution
//! it deployed, its versions and every campaign the request did not name are left exactly
//! as they were, so the solution can be redeployed and a solution whose last campaign is
//! gone becomes deletable.
//!
//! Every case drives the production `MultiServiceRouter` with the Personalize control
//! plane, the Personalize Events ingestion plane and the Personalize Runtime inference
//! plane mounted on ONE shared engine, so what is asserted is what a signing AWS client
//! would see: routing, deserialization, constraint validation, the handlers and
//! serialization included — and whether the campaign still EXISTS is read from the plane
//! that owns each answer rather than from the store directly.
//!
//! The table's rows differ along what the rule generalises over: the recipe the deployed
//! solution version was trained with, and therefore which inference operation served the
//! campaign and with what input.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The region every request is signed for, and every minted ARN is scoped to.
const REGION: &str = "us-east-1";

/// The terminal status of a create in this emulator.
const STATUS_ACTIVE: &str = "ACTIVE";

/// The Avro document an Interactions dataset's schema is written with: exactly the fields
/// that type requires ([`super::REQUIRED_SCHEMA_FIELDS`]), in the Avro JSON form
/// `CreateSchema` documents.
const INTERACTIONS_SCHEMA: &str = r#"{"type":"record","name":"Interactions",
     "namespace":"com.amazonaws.personalize.schema",
     "fields":[{"name":"USER_ID","type":"string"},{"name":"ITEM_ID","type":"string"},
               {"name":"TIMESTAMP","type":"long"}],"version":"1.0"}"#;

/// What a lookup of a campaign that resolves to nothing answers. Written out here rather
/// than read from [`super::resource_not_found_message`]: a test that asserted the
/// handler's own helper would pass whatever that helper said.
fn campaign_not_found_message(arn: &str) -> String {
    format!("Resource Arn {arn} does not exist.")
}

/// One emulator: the Personalize control plane, the Personalize Events ingestion plane and
/// the Personalize Runtime inference plane, all on ONE shared engine — which is what the
/// assembled router does.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are verified by the emulator, never by a service; this suite is about
        // behaviour, so it signs with a fixed scope and verifies nothing.
        router.set_request_authentication(false);
        router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            ::service_com_amazonaws_personalizeevents_amazonpersonalizeevents::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            ::service_com_amazonaws_personalizeruntime_amazonpersonalizeruntime::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router }
    }

    /// One control-plane call (`AmazonPersonalize.<Operation>` on `POST /`).
    async fn call(&self, operation: &str, body: Value) -> (u16, Value) {
        let host = format!("personalize.{REGION}.amazonaws.com");
        let request = ::http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", host)
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("AmazonPersonalize.{operation}"))
            .header("authorization", sigv4())
            .body(::bytes::Bytes::from(
                ::serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        (status, parse(&response.into_body()))
    }

    /// One call on another plane's endpoint (restJson1 `POST <route>`), told apart from the
    /// control plane by its host and path.
    async fn plane(&self, service: &str, route: &str, body: Value) -> (u16, Value) {
        let host = format!("{service}.{REGION}.amazonaws.com");
        let request = ::http::Request::builder()
            .method("POST")
            .uri(route)
            .header("host", host)
            .header("content-type", "application/json")
            .header("authorization", sigv4())
            .body(::bytes::Bytes::from(
                ::serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        (status, parse(&response.into_body()))
    }
}

/// The `Authorization` header every request carries: it is what names the region and the
/// signing name, exactly as a signing client's would.
fn sigv4() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}\
         /personalize/aws4_request, SignedHeaders=host, Signature=0"
    )
}

/// A response body as JSON, or `Null` when it carries none.
fn parse(body: &[u8]) -> Value {
    if body.is_empty() {
        Value::Null
    } else {
        ::serde_json::from_slice(body).unwrap_or(Value::Null)
    }
}

/// The `__type` discriminator an error body carries, or `""`.
fn error_code(body: &Value) -> &str {
    body.get("__type").and_then(Value::as_str).unwrap_or("")
}

/// The `message` an error body carries, or `""`.
fn error_message(body: &Value) -> &str {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("")
}

/// Assert `operation` answered 200, and return the body it answered with.
async fn ok(emulator: &Emulator, operation: &str, body: Value, case: &str) -> Value {
    let (status, answered) = emulator.call(operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to answer 200, got {status} {answered:?}"
    );
    answered
}

/// The member of `body` as text.
fn text(body: &Value, member: &str, case: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member}, got {body:?}"))
        .to_string()
}

/// One row: the recipe the campaign's solution version was trained with, the inference
/// route that serves a campaign deploying it, and the request that route takes.
struct Row {
    case: &'static str,
    recipe: &'static str,
    route: &'static str,
    /// What the inference request carries besides `campaignArn`.
    input: fn() -> Value,
}

/// RULE: an accepted `DeleteCampaign` removes the campaign from BOTH planes — the control
/// plane refuses every later read of it as absent and the inference plane refuses to serve
/// it — while the solution behind it, its versions and every other campaign survive, and
/// the solution whose last campaign is gone can then be deleted.
#[tokio::test]
async fn a_deleted_campaign_is_gone_from_the_control_plane_and_the_inference_plane() {
    // Recipes the control plane publishes, each deployed in a campaign and served by the
    // inference operation its type names. Source: the catalog `CreateSolution` resolves
    // `recipeArn` against ([`super::pipeline::RECIPES`]).
    let rows: &[Row] = &[
        Row {
            case: "a USER_PERSONALIZATION campaign served by GetRecommendations",
            recipe: "arn:aws:personalize:::recipe/aws-user-personalization",
            route: "/recommendations",
            input: || json!({"userId": "user-1", "numResults": 3}),
        },
        Row {
            case: "a PERSONALIZED_RANKING campaign served by GetPersonalizedRanking",
            recipe: "arn:aws:personalize:::recipe/aws-personalized-ranking",
            route: "/personalize-ranking",
            input: || json!({"userId": "user-1", "inputList": ["item-1", "item-2"]}),
        },
        Row {
            case: "a RELATED_ITEMS campaign served by GetRecommendations for an item",
            recipe: "arn:aws:personalize:::recipe/aws-sims",
            route: "/recommendations",
            input: || json!({"itemId": "item-1", "numResults": 2}),
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let stem = format!("row{index}");
        let group = create_group_with_records(&emulator, &stem, case).await;

        let solution = text(
            &ok(
                &emulator,
                "CreateSolution",
                json!({
                    "name": format!("{stem}-solution"),
                    "datasetGroupArn": group,
                    "recipeArn": row.recipe,
                }),
                case,
            )
            .await,
            "solutionArn",
            case,
        );
        let version = text(
            &ok(
                &emulator,
                "CreateSolutionVersion",
                json!({"solutionArn": solution}),
                case,
            )
            .await,
            "solutionVersionArn",
            case,
        );

        // TWO campaigns on one solution version: the one this case deletes, and a sibling
        // that must be untouched by it.
        let deleted = text(
            &ok(
                &emulator,
                "CreateCampaign",
                json!({"name": format!("{stem}-deleted"), "solutionVersionArn": version}),
                case,
            )
            .await,
            "campaignArn",
            case,
        );
        let kept = text(
            &ok(
                &emulator,
                "CreateCampaign",
                json!({"name": format!("{stem}-kept"), "solutionVersionArn": version}),
                case,
            )
            .await,
            "campaignArn",
            case,
        );

        // The deployment exists on the inference plane before the delete, so what the
        // delete changes is observable rather than assumed.
        for campaign in [&deleted, &kept] {
            let mut body = (row.input)();
            body["campaignArn"] = json!(campaign);
            let (status, answered) = emulator.plane("personalize-runtime", row.route, body).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected {} to serve the deployed campaign {campaign}, got \
                 {status} {answered:?}",
                row.route
            );
        }

        // THE DELETE: 200 with an empty body, so a caller's delete-then-wait loop breaks on
        // its first attempt.
        let (status, answered) = emulator
            .call("DeleteCampaign", json!({"campaignArn": deleted}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DeleteCampaign to answer 200, got {status} {answered:?}"
        );
        assert!(
            answered.is_null() || answered == json!({}),
            "case {case:?}: expected DeleteCampaign to answer an empty body, got {answered:?}"
        );

        // The control plane no longer holds it: the describe is refused as absent, with the
        // ARN the request named as the message's one variable part.
        let (status, body) = emulator
            .call("DescribeCampaign", json!({"campaignArn": deleted}))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected DescribeCampaign of the deleted campaign to be refused, got \
             {status} {body:?}"
        );
        assert!(
            error_code(&body).contains("ResourceNotFoundException"),
            "case {case:?}: expected ResourceNotFoundException, got {body:?}"
        );
        assert_eq!(
            error_message(&body),
            campaign_not_found_message(&deleted),
            "case {case:?}: expected the absent-campaign wording for {deleted}, got {body:?}"
        );
        let kept_still_there = ok(
            &emulator,
            "DescribeCampaign",
            json!({"campaignArn": kept.clone()}),
            case,
        )
        .await;
        assert_eq!(
            kept_still_there["campaign"]["status"].as_str(),
            Some(STATUS_ACTIVE),
            "case {case:?}: expected the campaign the request did not name to survive, got \
             {kept_still_there:?}"
        );

        // And neither does the inference plane: serving it is refused exactly as a campaign
        // that was never created, while the sibling campaign keeps being served.
        let mut gone = (row.input)();
        gone["campaignArn"] = json!(deleted);
        let (status, answered) = emulator.plane("personalize-runtime", row.route, gone).await;
        assert!(
            status >= 400,
            "case {case:?}: expected {} to refuse the deleted campaign, got {status} {answered:?}",
            row.route
        );
        let mut still = (row.input)();
        still["campaignArn"] = json!(kept);
        let (status, answered) = emulator.plane("personalize-runtime", row.route, still).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {} to keep serving {kept}, got {status} {answered:?}",
            row.route
        );

        // The solution the campaign deployed is untouched — "the solution that the campaign
        // is based on is not deleted and can be redeployed when needed" — and still reports
        // the version the deleted campaign had deployed.
        let described = ok(
            &emulator,
            "DescribeSolution",
            json!({"solutionArn": solution}),
            case,
        )
        .await;
        assert_eq!(
            described["solution"]["status"].as_str(),
            Some(STATUS_ACTIVE),
            "case {case:?}: expected the solution to survive the delete, got {described:?}"
        );
        ok(
            &emulator,
            "DescribeSolutionVersion",
            json!({"solutionVersionArn": version}),
            case,
        )
        .await;

        // The campaign that is left still deploys the solution, so deleting the solution is
        // still refused; once it goes too, the solution is deletable — which is what the
        // delete having REALLY removed the first campaign is worth to a caller.
        let (status, body) = emulator
            .call("DeleteSolution", json!({"solutionArn": solution}))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected DeleteSolution to be refused while {kept} deploys it, got \
             {status} {body:?}"
        );
        assert!(
            error_code(&body).contains("ResourceInUseException"),
            "case {case:?}: expected ResourceInUseException, got {body:?}"
        );
        ok(
            &emulator,
            "DeleteCampaign",
            json!({"campaignArn": kept}),
            case,
        )
        .await;
        ok(
            &emulator,
            "DeleteSolution",
            json!({"solutionArn": solution}),
            case,
        )
        .await;
    }
}

/// RULE: an ARN naming no campaign resolves to nothing, so the delete is refused as absent
/// — including a second delete of a campaign this service has already removed.
#[tokio::test]
async fn deleting_a_campaign_that_is_not_there_is_refused_as_absent() {
    let emulator = Emulator::new();
    let group = create_group_with_records(&emulator, "absent", "a campaign that was created").await;
    let case = "a campaign that was created";
    let solution = text(
        &ok(
            &emulator,
            "CreateSolution",
            json!({
                "name": "absent-solution",
                "datasetGroupArn": group,
                "recipeArn": "arn:aws:personalize:::recipe/aws-user-personalization",
            }),
            case,
        )
        .await,
        "solutionArn",
        case,
    );
    let version = text(
        &ok(
            &emulator,
            "CreateSolutionVersion",
            json!({"solutionArn": solution}),
            case,
        )
        .await,
        "solutionVersionArn",
        case,
    );
    let campaign = text(
        &ok(
            &emulator,
            "CreateCampaign",
            json!({"name": "absent-campaign", "solutionVersionArn": version}),
            case,
        )
        .await,
        "campaignArn",
        case,
    );
    ok(
        &emulator,
        "DeleteCampaign",
        json!({"campaignArn": campaign.clone()}),
        case,
    )
    .await;

    // The rows differ along WHY the ARN names no campaign: one this service has just
    // removed, one of a campaign nothing ever created, and one naming another resource
    // kind of this very service.
    let rows = [
        ("a campaign this service has already deleted", campaign),
        (
            "a campaign nothing ever created",
            format!("arn:aws:personalize:{REGION}:000000000000:campaign/never-created"),
        ),
        ("the ARN of a solution rather than a campaign", solution),
    ];
    for (case, arn) in rows {
        let (status, body) = emulator
            .call("DeleteCampaign", json!({"campaignArn": arn}))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected DeleteCampaign of {arn} to be refused, got {status} {body:?}"
        );
        assert!(
            error_code(&body).contains("ResourceNotFoundException"),
            "case {case:?}: expected ResourceNotFoundException for {arn}, got {body:?}"
        );
        assert_eq!(
            error_message(&body),
            campaign_not_found_message(&arn),
            "case {case:?}: expected the absent-campaign wording for {arn}, got {body:?}"
        );
    }
}

/// One redeploy: what the campaign created AFTER the delete names. The rows differ along
/// what the rule generalises over — whether the new campaign takes the name the deleted one
/// held, and whether it deploys the version the deleted campaign deployed or a freshly
/// trained version of the same solution.
struct Redeploy {
    case: &'static str,
    /// Whether the new campaign is created under the name the deleted campaign held.
    same_name: bool,
    /// Whether the new campaign deploys a NEWLY created version of the same solution
    /// rather than the version the deleted campaign had deployed.
    retrained: bool,
}

/// RULE: an accepted `DeleteCampaign` releases everything the campaign held — its name, the
/// ARN minted from that name and the inference registration — so the solution it deployed
/// "can be redeployed when needed": a later `CreateCampaign` on the same solution version,
/// under the same name or another, is accepted and the campaign it mints is reported by the
/// control plane and served by the inference plane.
#[tokio::test]
async fn a_deleted_campaign_releases_its_name_so_the_solution_can_be_redeployed() {
    let rows: &[Redeploy] = &[
        Redeploy {
            case: "redeployed under the name the deleted campaign held",
            same_name: true,
            retrained: false,
        },
        Redeploy {
            case: "redeployed under a different name",
            same_name: false,
            retrained: false,
        },
        Redeploy {
            case: "redeployed under the same name onto a newly trained solution version",
            same_name: true,
            retrained: true,
        },
    ];

    // One recipe for every row: WHICH inference operation serves the campaign is the
    // recipe's property and is already covered by the table above, so the rows here vary
    // only what the redeploy names.
    let recipe = "arn:aws:personalize:::recipe/aws-user-personalization";
    let route = "/recommendations";

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let stem = format!("redeploy{index}");
        let group = create_group_with_records(&emulator, &stem, case).await;
        let solution = text(
            &ok(
                &emulator,
                "CreateSolution",
                json!({
                    "name": format!("{stem}-solution"),
                    "datasetGroupArn": group,
                    "recipeArn": recipe,
                }),
                case,
            )
            .await,
            "solutionArn",
            case,
        );
        let version = text(
            &ok(
                &emulator,
                "CreateSolutionVersion",
                json!({"solutionArn": solution.clone()}),
                case,
            )
            .await,
            "solutionVersionArn",
            case,
        );

        let name = format!("{stem}-campaign");
        let first = text(
            &ok(
                &emulator,
                "CreateCampaign",
                json!({"name": name, "solutionVersionArn": version}),
                case,
            )
            .await,
            "campaignArn",
            case,
        );
        ok(
            &emulator,
            "DeleteCampaign",
            json!({"campaignArn": first.clone()}),
            case,
        )
        .await;

        // The redeploy: the name and the solution version this row asked for.
        let redeployed_name = if row.same_name {
            name.clone()
        } else {
            format!("{stem}-again")
        };
        let redeployed_version = if row.retrained {
            text(
                &ok(
                    &emulator,
                    "CreateSolutionVersion",
                    json!({"solutionArn": solution}),
                    case,
                )
                .await,
                "solutionVersionArn",
                case,
            )
        } else {
            version.clone()
        };
        let (status, answered) = emulator
            .call(
                "CreateCampaign",
                json!({
                    "name": redeployed_name,
                    "solutionVersionArn": redeployed_version.clone(),
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the redeploy of {redeployed_name} to be accepted after the \
             delete, got {status} {answered:?}"
        );
        let second = text(&answered, "campaignArn", case);
        if row.same_name {
            assert_eq!(
                second, first,
                "case {case:?}: expected the released name to mint the same ARN again, got \
                 {second}"
            );
        } else {
            assert_ne!(
                second, first,
                "case {case:?}: expected another name to mint another ARN, got {second}"
            );
        }

        // The control plane reports the NEW deployment: the version this redeploy named,
        // not the one the deleted campaign had deployed.
        let described = ok(
            &emulator,
            "DescribeCampaign",
            json!({"campaignArn": second.clone()}),
            case,
        )
        .await;
        assert_eq!(
            described["campaign"]["status"].as_str(),
            Some(STATUS_ACTIVE),
            "case {case:?}: expected the redeployed campaign to be {STATUS_ACTIVE}, got \
             {described:?}"
        );
        assert_eq!(
            described["campaign"]["solutionVersionArn"].as_str(),
            Some(redeployed_version.as_str()),
            "case {case:?}: expected the redeployed campaign to deploy {redeployed_version}, got \
             {described:?}"
        );
        assert_eq!(
            described["campaign"]["campaignArn"].as_str(),
            Some(second.as_str()),
            "case {case:?}: expected the described campaign to be {second}, got {described:?}"
        );

        // And the inference plane serves it. What shows the delete really WITHDREW the
        // registration is that the create above was accepted at all: a registration left
        // behind under that ARN makes `CreateCampaign` refuse the redeploy as a campaign
        // that already exists. The row that redeploys under another name is the one where
        // this call reaches an ARN the registry can only hold because the redeploy seeded
        // it.
        let (status, answered) = emulator
            .plane(
                "personalize-runtime",
                route,
                json!({"campaignArn": second, "userId": "user-1", "numResults": 3}),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {route} to serve the redeployed campaign, got {status} \
             {answered:?}"
        );
    }
}

/// Create a dataset group HOLDING RECORDS and return its ARN.
///
/// A solution is fitted to the records of its dataset group, so a group nothing has been
/// loaded into takes no solution at all ([`super::holds_records`]): the records arrive here
/// the way a group with no object storage can take them — an Interactions dataset and an
/// event tracker, with a handful of interactions streamed in through it.
async fn create_group_with_records(emulator: &Emulator, stem: &str, case: &str) -> String {
    let group = text(
        &ok(
            emulator,
            "CreateDatasetGroup",
            json!({"name": format!("{stem}-group")}),
            case,
        )
        .await,
        "datasetGroupArn",
        case,
    );
    let schema = text(
        &ok(
            emulator,
            "CreateSchema",
            json!({"name": format!("{stem}-schema"), "schema": INTERACTIONS_SCHEMA}),
            case,
        )
        .await,
        "schemaArn",
        case,
    );
    ok(
        emulator,
        "CreateDataset",
        json!({
            "name": format!("{stem}-interactions"),
            "datasetGroupArn": group,
            "datasetType": "Interactions",
            "schemaArn": schema,
        }),
        case,
    )
    .await;
    let tracking_id = text(
        &ok(
            emulator,
            "CreateEventTracker",
            json!({"name": format!("{stem}-tracker"), "datasetGroupArn": group}),
            case,
        )
        .await,
        "trackingId",
        case,
    );
    for (user, item) in [
        ("user-1", "item-1"),
        ("user-1", "item-2"),
        ("user-2", "item-2"),
        ("user-2", "item-3"),
    ] {
        let (status, answered) = emulator
            .plane(
                "personalize-events",
                "/events",
                json!({
                    "trackingId": tracking_id,
                    "sessionId": format!("session-{user}"),
                    "userId": user,
                    "eventList": [{
                        "eventType": "click",
                        "sentAt": 1_764_000_000.0,
                        "itemId": item,
                    }],
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected PutEvents to answer 200, got {status} {answered:?}"
        );
    }
    group
}
