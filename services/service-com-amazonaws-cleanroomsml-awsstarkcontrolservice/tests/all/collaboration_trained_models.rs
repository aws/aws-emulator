// SPDX-License-Identifier: CC0-1.0

//! `ListCollaborationTrainedModels`, `StartTrainedModelExportJob` and
//! `ListCollaborationTrainedModelExportJobs`, end to end over HTTP.
//!
//! The rule under test: the call reports exactly the persisted trained models whose
//! collaboration is the one the request names and whose region is the endpoint the
//! request reached, each projected from the stored record as a
//! `CollaborationTrainedModelSummary`, in the one stable order the store's ARN keys
//! give, paged by `maxResults` with `nextToken` resuming — so a collaboration holding
//! none is reported as an empty list rather than refused.
//!
//! Every assertion goes through the router, so each case exercises routing,
//! deserialization, the handler, the persisted state and serialization — the same path a
//! client takes. `CreateTrainedModel` is still a scaffold stub with its own issue, so the
//! records each case reports on are written into the SAME store the handler reads through
//! `crate::state::service_state`: this crate's state module, reached from the one shared
//! engine the router was built over.
//!
//! The rule under test for the EXPORT (at the end of this file): a start hands one version
//! of a trained model's artifacts to the members it names only when the collaboration the
//! addressed membership belongs to grants the CALLER — the member whose membership the
//! request addresses, which is the member receiving the artifacts — the ML ability that
//! admits receiving model output, only when that membership has an ML configuration of its
//! own to receive them into, and only when the model it names resolves to one of that
//! collaboration's models this regional endpoint holds. Either condition of the caller's own
//! membership is the modelled `ValidationException` (400), naming the account, the membership
//! and what is missing; a model that resolves to nothing is the modelled
//! `ResourceNotFoundException` (404), naming the kind and the ARN the request carried. Either
//! way nothing is persisted. The job a start does accept carries the transient
//! `TrainedModelExportJobStatus` until the span the start began has passed, and
//! `ListCollaborationTrainedModelExportJobs` is the read it is reported back through. Those
//! cases live beside the list's because both turn on the one persisted trained-model record
//! this suite owns the seeding of, and this crate still declares its suites by hand in
//! `tests/all.rs`, which a fix may not edit.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use service_com_amazonaws_cleanroomsml_awsstarkcontrolservice::ops::types::IncrementalTrainingDataChannelOutput;
use service_com_amazonaws_cleanroomsml_awsstarkcontrolservice::state::{
    trained_model_arn, ComAmazonawsCleanroomsmlAwsstarkcontrolserviceState, PendingTransition,
    TrainedModel,
};
use service_com_amazonaws_cleanroomsml_awsstarkcontrolservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

// The HTTP harness every suite in this crate drives the router through, defined once in
// the sibling suite rather than copied here.
use crate::training_dataset_audience_model_lifecycle::{
    is_timestamp, label, signed_call, timestamp_seconds, Answer,
};
// The Clean Rooms harness, defined once in the suite that owns the membership-scoped cases
// rather than copied here: an export's abilities are granted by a Clean Rooms
// collaboration, so the export cases read the collaboration that service's own create
// persisted.
use crate::configured_model_algorithm_associations::cleanrooms_call;

/// The region the requests in this suite are signed for, unless a case signs for another.
const REGION: &str = "us-east-2";

/// A second endpoint, for the cases that pin that a Clean Rooms ML endpoint reports its
/// own region's resources and no others.
const OTHER_REGION: &str = "eu-central-1";

/// The account id every emulated ARN carries (`emulator_server::EMULATOR_ACCOUNT_ID`),
/// spelled out here rather than imported so a wrong account in the handler fails.
const ACCOUNT: &str = "000000000000";

/// Another account id, for the payer member — a 12-digit `AccountId`.
const PAYER_ACCOUNT: &str = "210987654321";

/// Every value `TrainedModelStatus` admits, from
/// `smithy_query(query="shape", shape="TrainedModelStatus")`. The cases below report
/// models carrying entries the issue never cited, so no handler can special-case one
/// spelling.
const TRAINED_MODEL_STATUSES: &[&str] = &[
    "CREATE_PENDING",
    "CREATE_IN_PROGRESS",
    "CREATE_FAILED",
    "ACTIVE",
    "DELETE_PENDING",
    "DELETE_IN_PROGRESS",
    "DELETE_FAILED",
    "INACTIVE",
    "CANCEL_PENDING",
    "CANCEL_IN_PROGRESS",
    "CANCEL_FAILED",
];

/// The largest page `ListCollaborationTrainedModelsRequest$maxResults` admits
/// (`@range(min: 1, max: 100)`), spelled out rather than imported so a wrong ceiling in
/// the handler fails.
const MAX_RESULTS_CEILING: i64 = 100;

/// One emulator: a router carrying only this service, over one shared engine, and the
/// handle to that engine — the store the handler reads is the store a case seeds.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    (router, engine)
}

/// A `UUID` (`^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`) built from
/// `index`, so a case can name as many distinct collaborations, memberships or versions
/// as it needs.
fn uuid(index: u32) -> String {
    format!("{index:08x}-2222-4333-8444-{index:012x}")
}

/// An instant that is the same on every run, so a seeded `createTime` is checked against
/// a value no clock can drift away from.
fn instant(seconds: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(seconds)
}

/// A `ConfiguredModelAlgorithmAssociationArn` under `membership`, matching that shape's
/// `…:membership/{uuid}/configured-model-algorithm-association/[-a-zA-Z0-9_/.]+` pattern.
///
/// `pub(crate)` because the sibling suite that drives the inference-job start names an
/// association of this shape too, and builds it here rather than copying the form.
pub(crate) fn association_arn(membership: &str, id: &str, region: &str) -> String {
    format!(
        "arn:aws:cleanrooms-ml:{region}:{ACCOUNT}:membership/{membership}\
         /configured-model-algorithm-association/{id}"
    )
}

/// One trained model to persist: the required members, with the optional ones absent. A
/// case sets only what it varies.
///
/// `pub(crate)` because the sibling suite that drives the inference-job start seeds the
/// trained model such a start references through this one builder.
pub(crate) fn trained_model(
    collaboration: &str,
    membership: &str,
    region: &str,
    id: &str,
) -> TrainedModel {
    TrainedModel {
        arn: trained_model_arn(membership, id, region),
        region: region.to_string(),
        membership_identifier: membership.to_string(),
        collaboration_identifier: collaboration.to_string(),
        name: format!("model-{id}"),
        version_identifier: None,
        incremental_training_data_channels: None,
        configured_model_algorithm_association_arn: association_arn(membership, id, region),
        description: None,
        creator_account_id: ACCOUNT.to_string(),
        ml_model_training_payer_account_id: None,
        tags: Default::default(),
        status: "ACTIVE".to_string(),
        pending: None,
        create_time: instant(1_760_000_000),
        update_time: instant(1_760_000_060),
    }
}

/// Write `model` into the store the handler reads, and answer the ARN it is keyed by.
///
/// `pub(crate)` for the same reason as [`trained_model`]: one writer of a trained model
/// record, read by every suite that needs one.
pub(crate) fn seed(engine: &engine::InMemoryEngine, model: TrainedModel) -> String {
    let arn = model.arn.clone();
    engine
        .state::<ComAmazonawsCleanroomsmlAwsstarkcontrolserviceState>()
        .lock()
        .trained_models
        .insert(arn.clone(), model);
    arn
}

/// `ListCollaborationTrainedModels` on `collaboration`, through `region`'s endpoint, with
/// `query` appended verbatim.
async fn list(
    router: &MultiServiceRouter,
    region: &str,
    collaboration: &str,
    query: &str,
) -> Answer {
    signed_call(
        router,
        region,
        "GET",
        &format!("/collaborations/{collaboration}/trained-models{query}"),
        None,
    )
    .await
}

/// The summaries the call reported, in the order it reported them.
fn summaries(answer: &Answer) -> Vec<Value> {
    answer.body["collaborationTrainedModels"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "ListCollaborationTrainedModels must return a collaborationTrainedModels list: \
                 {:?}",
                answer.body
            )
        })
        .clone()
}

/// The `trainedModelArn` of each reported summary, in the reported order.
fn listed_arns(answer: &Answer) -> Vec<String> {
    summaries(answer)
        .iter()
        .map(|summary| {
            summary["trainedModelArn"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// Assert `observed` is exactly the summary `expected` describes: every member reported
/// with the stored value, and no member the record does not hold.
fn assert_summary(case: &str, expected: &Value, observed: &Value) {
    let expected_members = expected
        .as_object()
        .expect("a case describes a summary as a JSON object");
    let observed_members = observed
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: expected a summary object, got {observed:?}"));
    for (member, value) in expected_members {
        let reported = observed_members.get(member).unwrap_or_else(|| {
            panic!("case {case:?}: member {member:?} is missing from {observed:?}")
        });
        if member.ends_with("Time") {
            let expected_seconds = timestamp_seconds(value);
            let reported_seconds = timestamp_seconds(reported);
            assert!(
                (expected_seconds - reported_seconds).abs() < 0.001,
                "case {case:?}: member {member:?} was stored as {value:?} but is reported as \
                 {reported:?}"
            );
            continue;
        }
        assert_eq!(
            reported, value,
            "case {case:?}: member {member:?} was stored as {value:?} but is reported as \
             {reported:?}"
        );
    }
    let extra: Vec<&String> = observed_members
        .keys()
        .filter(|member| !expected_members.contains_key(*member))
        .collect();
    assert!(
        extra.is_empty(),
        "case {case:?}: the summary reports {extra:?}, which the stored record does not hold: \
         {observed:?}"
    );
}

/// Before any trained model is created, every collaboration holds none — and a
/// collaboration holding none is reported as an empty list, not refused: the operation
/// models no not-found error for a collaboration.
///
/// The rows differ along why the collaboration holds nothing, and each row is a distinct
/// input: an empty store, a store holding other collaborations' models only, and a store
/// holding that collaboration's own models in another region only.
#[tokio::test]
async fn a_collaboration_holding_no_trained_models_reports_an_empty_list() {
    let (router, engine) = emulator();

    // (case, the collaboration asked about, what the store holds that it must not report)
    let cases: &[(&str, u32)] = &[
        ("empty store", 1),
        ("only other collaborations hold trained models", 2),
        ("this collaboration's trained models are in another region", 3),
    ];

    for (case, index) in cases.iter().copied() {
        let asked_about = uuid(index);
        match case {
            "only other collaborations hold trained models" => {
                for other in [index + 100, index + 200] {
                    seed(
                        &engine,
                        trained_model(&uuid(other), &uuid(other), REGION, &format!("m{other}")),
                    );
                }
            }
            "this collaboration's trained models are in another region" => {
                seed(
                    &engine,
                    trained_model(&asked_about, &uuid(index + 300), OTHER_REGION, "elsewhere"),
                );
            }
            _ => {}
        }

        let answer = list(&router, REGION, &asked_about, "").await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200, got {} with {:?}",
            answer.status, answer.body
        );
        assert!(
            summaries(&answer).is_empty(),
            "case {case:?}: expected no summaries, got {:?}",
            answer.body
        );
        assert_eq!(
            answer.at("nextToken"),
            Value::Null,
            "case {case:?}: a page that ends the list carries no nextToken, got {:?}",
            answer.body
        );
    }
}

/// A trained model is reported through its OWN collaboration and its own region's
/// endpoint, and through no other: the same store serves each view only what it holds.
///
/// The rows differ in how many models a collaboration holds (none, one, several), in how
/// many memberships they are spread over, and in the region they were created in.
#[tokio::test]
async fn trained_models_are_reported_only_through_their_own_collaboration_and_region() {
    let (router, engine) = emulator();

    // (case, collaboration, region, how many memberships, models per membership)
    let cases: &[(&str, u32, &str, u32, u32)] = &[
        ("one model, one membership", 10, REGION, 1, 1),
        ("three models in one membership", 11, REGION, 1, 3),
        ("four models across two memberships", 12, REGION, 2, 2),
        ("one model in the other region", 13, OTHER_REGION, 1, 1),
        ("two memberships in the other region", 14, OTHER_REGION, 2, 1),
        ("no models at all", 15, REGION, 0, 0),
    ];

    let mut expected: Vec<(&str, String, &str, Vec<String>)> = Vec::new();
    for (case, index, region, memberships, per_membership) in cases.iter().copied() {
        let collaboration = uuid(index);
        let mut arns = Vec::new();
        for membership_index in 0..memberships {
            let membership = uuid(100 * index + membership_index);
            for model_index in 0..per_membership {
                arns.push(seed(
                    &engine,
                    trained_model(
                        &collaboration,
                        &membership,
                        region,
                        &format!("model-{membership_index}-{model_index}"),
                    ),
                ));
            }
        }
        arns.sort();
        expected.push((case, collaboration, region, arns));
    }

    for (case, collaboration, region, arns) in &expected {
        let answer = list(&router, region, collaboration, "").await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            &listed_arns(&answer),
            arns,
            "case {case:?}: expected exactly this collaboration's trained models, in ARN order"
        );

        // The other endpoint reports none of them, unless it holds its own.
        let elsewhere = if *region == REGION { OTHER_REGION } else { REGION };
        let across = list(&router, elsewhere, collaboration, "").await;
        assert_eq!(
            across.status, 200,
            "case {case:?}: expected HTTP 200 from {elsewhere}, got {} with {:?}",
            across.status, across.body
        );
        assert!(
            listed_arns(&across).is_empty(),
            "case {case:?}: {elsewhere}'s endpoint must report none of {region}'s trained \
             models, got {:?}",
            across.body
        );
    }
}

/// Each reported summary is the `CollaborationTrainedModelSummary` projection of the
/// stored record: every member comes back as it was stored, and an optional member the
/// record does not hold is not reported at all.
///
/// The rows differ along what the projection generalises over — the status, whether the
/// description, the version identifier, the incremental training data channels and the
/// payer account are set, the name, and the create/update instants.
#[tokio::test]
async fn a_summary_projects_the_stored_record() {
    let (router, engine) = emulator();
    let collaboration = uuid(20);
    let membership = uuid(21);

    let mut expected: Vec<(String, Value)> = Vec::new();
    for (index, status) in TRAINED_MODEL_STATUSES.iter().enumerate() {
        let id = format!("model-{index}");
        let mut record = trained_model(&collaboration, &membership, REGION, &id);
        record.status = (*status).to_string();
        record.create_time = instant(1_700_000_000 + index as u64);
        record.update_time = instant(1_700_000_500 + index as u64);
        // Every other row carries the optional members, so a handler that always
        // reports them, or never does, fails here.
        if index % 2 == 0 {
            record.description = Some(format!("the {status} model"));
            record.version_identifier = Some(uuid(2_000 + index as u32));
            record.ml_model_training_payer_account_id = Some(PAYER_ACCOUNT.to_string());
            record.incremental_training_data_channels =
                Some(vec![IncrementalTrainingDataChannelOutput {
                    channel_name: format!("channel-{index}"),
                    version_identifier: Some(uuid(3_000 + index as u32)),
                    model_name: format!("base-model-{index}"),
                }]);
        }
        if index == 1 {
            // `NameString` admits 1..63 characters; a one-character name is the shortest
            // the model allows.
            record.name = "m".to_string();
        }

        let mut summary = json!({
            "trainedModelArn": &record.arn,
            "membershipIdentifier": &membership,
            "collaborationIdentifier": &collaboration,
            "name": &record.name,
            "configuredModelAlgorithmAssociationArn":
                &record.configured_model_algorithm_association_arn,
            "status": &record.status,
            "creatorAccountId": ACCOUNT,
            "createTime": record
                .create_time
                .duration_since(UNIX_EPOCH)
                .expect("the seeded instant is past the Unix epoch")
                .as_secs(),
            "updateTime": record
                .update_time
                .duration_since(UNIX_EPOCH)
                .expect("the seeded instant is past the Unix epoch")
                .as_secs(),
        });
        if let Some(description) = record.description.as_deref() {
            summary["description"] = json!(description);
        }
        if let Some(version) = record.version_identifier.as_deref() {
            summary["versionIdentifier"] = json!(version);
        }
        if let Some(payer) = record.ml_model_training_payer_account_id.as_deref() {
            summary["mlModelTrainingPayerAccountId"] = json!(payer);
        }
        if let Some(channels) = record.incremental_training_data_channels.as_ref() {
            summary["incrementalTrainingDataChannels"] = Value::Array(
                channels
                    .iter()
                    .map(|channel| {
                        json!({
                            "channelName": &channel.channel_name,
                            "versionIdentifier": &channel.version_identifier,
                            "modelName": &channel.model_name,
                        })
                    })
                    .collect(),
            );
        }
        expected.push((seed(&engine, record), summary));
    }

    let answer = list(&router, REGION, &collaboration, "").await;
    assert_eq!(
        answer.status, 200,
        "listing the collaboration must answer HTTP 200, got {} with {:?}",
        answer.status, answer.body
    );
    let reported = summaries(&answer);
    assert_eq!(
        reported.len(),
        expected.len(),
        "expected one summary per stored trained model, got {:?}",
        answer.body
    );
    expected.sort_by(|left, right| left.0.cmp(&right.0));
    for ((arn, want), got) in expected.iter().zip(reported.iter()) {
        assert_summary(arn, want, got);
    }
}

/// `ListCollaborationTrainedModels` is `@paginated(items: collaborationTrainedModels)`:
/// whatever `maxResults` it is given, following `nextToken` to the end enumerates every
/// trained model of the collaboration exactly once, in one stable order, and no page is
/// longer than was asked for.
#[tokio::test]
async fn paging_enumerates_every_trained_model_exactly_once() {
    let (router, engine) = emulator();
    let collaboration = uuid(30);
    let mut expected = Vec::new();
    for index in 0..7 {
        expected.push(seed(
            &engine,
            trained_model(
                &collaboration,
                &uuid(31 + index % 2),
                REGION,
                &format!("model-{index}"),
            ),
        ));
    }
    expected.sort();

    // Rows differ in the page size: none at all, one, a size that does not divide the
    // total, the exact total, and the ceiling the model admits.
    let cases: &[(&str, Option<i64>)] = &[
        ("no maxResults at all", None),
        ("one at a time", Some(1)),
        ("two at a time", Some(2)),
        ("three at a time, which does not divide seven", Some(3)),
        ("exactly the number persisted", Some(7)),
        ("the ceiling the model admits", Some(MAX_RESULTS_CEILING)),
    ];

    for (case, max_results) in cases.iter().copied() {
        let page_limit = max_results.unwrap_or(MAX_RESULTS_CEILING);
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        // One more page than the smallest size could need, so a token that never
        // terminates fails here instead of hanging.
        for page in 0..=expected.len() + 1 {
            let mut query = String::new();
            if let Some(max) = max_results {
                query.push_str(&format!("?maxResults={max}"));
            }
            if let Some(token) = token.as_deref() {
                query.push(if query.is_empty() { '?' } else { '&' });
                query.push_str(&format!("nextToken={token}"));
            }
            let answer = list(&router, REGION, &collaboration, &query).await;
            assert_eq!(
                answer.status, 200,
                "case {case:?}: page {page} expected HTTP 200, got {} with {:?}",
                answer.status, answer.body
            );
            let page_arns = listed_arns(&answer);
            assert!(
                i64::try_from(page_arns.len()).expect("a page fits in i64") <= page_limit,
                "case {case:?}: page {page} is longer than {page_limit}, got {page_arns:?}"
            );
            walked.extend(page_arns);
            token = answer
                .at("nextToken")
                .as_str()
                .map(std::string::ToString::to_string);
            if token.is_none() {
                break;
            }
        }
        assert!(
            token.is_none(),
            "case {case:?}: paging must terminate, still holding {token:?} after {} pages",
            expected.len() + 2
        );
        assert_eq!(
            walked, expected,
            "case {case:?}: following nextToken must enumerate every trained model exactly \
             once, in the unpaged order"
        );
    }
}

/// `maxResults` is modelled `@range(min: 1, max: 100)`: each published bound is served
/// and a value past either one is refused.
#[tokio::test]
async fn max_results_outside_the_modelled_range_is_refused() {
    let (router, engine) = emulator();
    let collaboration = uuid(40);
    seed(
        &engine,
        trained_model(&collaboration, &uuid(41), REGION, "model-0"),
    );

    for accepted in [1, MAX_RESULTS_CEILING] {
        let answer = list(
            &router,
            REGION,
            &collaboration,
            &format!("?maxResults={accepted}"),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {accepted:?}: a published bound must be served, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            listed_arns(&answer).len(),
            1,
            "case {accepted:?}: expected the one persisted trained model, got {:?}",
            answer.body
        );
    }

    for refused in [0, MAX_RESULTS_CEILING + 1] {
        let answer = list(
            &router,
            REGION,
            &collaboration,
            &format!("?maxResults={refused}"),
        )
        .await;
        assert_eq!(
            answer.status, 400,
            "case {refused:?}: a value past the modelled range must be refused with HTTP 400, \
             got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {refused:?}: expected ValidationException, got {:?}",
            answer.body
        );
    }
}

/// A `nextToken` this operation never issued is refused rather than silently serving the
/// first page, and a token of the right shape past the last trained model reports the
/// empty tail.
#[tokio::test]
async fn an_unissued_next_token_is_refused() {
    let (router, engine) = emulator();
    let collaboration = uuid(50);
    let membership = uuid(51);
    seed(
        &engine,
        trained_model(&collaboration, &membership, REGION, "model-0"),
    );

    // Rows differ along how the token is wrong: not an ARN at all, an ARN of another
    // resource type in this service, a membership identifier that is not a UUID, a
    // missing trained-model segment, an empty resource id and a short account id.
    let cases: &[(&str, String)] = &[
        ("not an ARN at all", "page-2".to_string()),
        (
            "a training-dataset ARN",
            format!("arn:aws:cleanrooms-ml:{REGION}:{ACCOUNT}:training-dataset/abc"),
        ),
        (
            "an ML input channel ARN",
            format!(
                "arn:aws:cleanrooms-ml:{REGION}:{ACCOUNT}:membership/{membership}\
                 /ml-input-channel/channel-0"
            ),
        ),
        (
            "a membership that is not a UUID",
            format!(
                "arn:aws:cleanrooms-ml:{REGION}:{ACCOUNT}:membership/not-a-uuid\
                 /trained-model/model-0"
            ),
        ),
        (
            "no trained-model segment",
            format!("arn:aws:cleanrooms-ml:{REGION}:{ACCOUNT}:membership/{membership}"),
        ),
        (
            "an empty trained-model id",
            format!(
                "arn:aws:cleanrooms-ml:{REGION}:{ACCOUNT}:membership/{membership}\
                 /trained-model/"
            ),
        ),
        (
            "a short account id",
            format!("arn:aws:cleanrooms-ml:{REGION}:00000:membership/{membership}/trained-model/m"),
        ),
    ];

    for (case, token) in cases {
        let answer = list(
            &router,
            REGION,
            &collaboration,
            &format!("?nextToken={token}"),
        )
        .await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: an unissued nextToken must be refused with HTTP 400, got {} with \
             {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {:?}",
            answer.body
        );
    }

    // A token this operation DID issue the shape of — a trained model ARN past every
    // persisted one — is honoured, and reports the empty tail.
    let tail = trained_model_arn(&uuid(52), "zzzz", REGION);
    let answer = list(&router, REGION, &collaboration, &format!("?nextToken={tail}")).await;
    assert_eq!(
        answer.status, 200,
        "a well-formed token past the last trained model must be honoured, got {} with {:?}",
        answer.status, answer.body
    );
    assert!(
        listed_arns(&answer).is_empty(),
        "a token past the last trained model reports no models, got {:?}",
        answer.body
    );
}

/// A trained model is trained asynchronously, so the status a reader reports is the one
/// the clock owes it now: a transition already due is materialised, one not yet due is
/// not, and reading changes nothing a later caller sees.
#[tokio::test]
async fn the_reported_status_is_the_one_the_clock_owes() {
    let (router, engine) = emulator();
    let collaboration = uuid(60);
    let membership = uuid(61);
    let now = SystemTime::now();

    // (case, the stored status, when the transition falls due, the status it moves to,
    //  the status the call must report)
    let cases: &[(&str, &str, Option<Duration>, &str, &str)] = &[
        ("no transition owed", "ACTIVE", None, "ACTIVE", "ACTIVE"),
        (
            "a transition already due",
            "CREATE_PENDING",
            Some(Duration::from_secs(0)),
            "ACTIVE",
            "ACTIVE",
        ),
        (
            "a transition not yet due",
            "CREATE_PENDING",
            Some(Duration::from_secs(3_600)),
            "ACTIVE",
            "CREATE_PENDING",
        ),
        (
            "a cancel not yet due",
            "CANCEL_PENDING",
            Some(Duration::from_secs(3_600)),
            "INACTIVE",
            "CANCEL_PENDING",
        ),
    ];

    let mut expected = Vec::new();
    for (index, (case, stored, due_in, moves_to, reported)) in cases.iter().copied().enumerate() {
        let mut record = trained_model(
            &collaboration,
            &membership,
            REGION,
            &format!("model-{index}"),
        );
        record.status = stored.to_string();
        record.pending = due_in.map(|due_in| PendingTransition {
            // A transition "already due" is one whose instant has passed, so it is owed
            // whether or not anybody called.
            due: if due_in.is_zero() {
                now - Duration::from_secs(1)
            } else {
                now + due_in
            },
            status: moves_to.to_string(),
        });
        expected.push((case, seed(&engine, record), reported));
    }

    for attempt in 0..2 {
        let answer = list(&router, REGION, &collaboration, "").await;
        assert_eq!(
            answer.status, 200,
            "attempt {attempt}: expected HTTP 200, got {} with {:?}",
            answer.status, answer.body
        );
        let reported = summaries(&answer);
        for (case, arn, want) in &expected {
            let summary = reported
                .iter()
                .find(|summary| summary["trainedModelArn"].as_str() == Some(arn.as_str()))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: {arn} is missing from {:?}", answer.body)
                });
            assert_eq!(
                summary["status"].as_str(),
                Some(*want),
                "case {case:?}: attempt {attempt} expected status {want:?}, got {summary:?}"
            );
        }
    }
}

// `StartTrainedModelExportJob` and `ListCollaborationTrainedModelExportJobs` below. An
// export hands a trained model's artifacts to collaboration members, so these cases drive
// Clean Rooms as well: the abilities that decide the start are granted by the collaboration
// that service persists.

/// An account the collaboration declares as a member beside its creator — twelve digits, as
/// `AccountId` declares.
const MEMBER_ACCOUNT: &str = "333344445555";

/// An account the collaboration holds no grant for at all, so it holds none of its
/// abilities either.
const OUTSIDE_ACCOUNT: &str = "999988887777";

/// The two values of the Clean Rooms model's `CustomMLMemberAbility` catalog: the one that
/// admits receiving a trained model's artifacts, and the other one, which does not.
const ML_ABILITY_MODEL_OUTPUT: &str = "CAN_RECEIVE_MODEL_OUTPUT";
/// See [`ML_ABILITY_MODEL_OUTPUT`].
const ML_ABILITY_INFERENCE_OUTPUT: &str = "CAN_RECEIVE_INFERENCE_OUTPUT";

/// How long a case waits for the status the clock owes an accepted export before it gives
/// up. Far longer than the span the start begins: the loop waits for the CONDITION, so a
/// loaded host takes longer to answer rather than failing.
const SETTLING_DEADLINE: Duration = Duration::from_secs(60);

/// One emulator carrying Clean Rooms ML AND Clean Rooms over one shared engine, plus the
/// handle to that engine.
///
/// Both services are registered because the ML ability an export turns on is granted by a
/// Clean Rooms collaboration: the collaboration and the membership each case exports under
/// are the ones Clean Rooms' own creates persisted, not records written behind the
/// handler's back. The trained model itself is still seeded, because `CreateTrainedModel`
/// is a scaffold stub with its own issue.
fn emulator_with_cleanrooms() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_cleanrooms_awsbastioncontrolplaneservicelambda::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    (router, engine)
}

/// A declared collaboration member (`MemberSpecification`) granted `ml_abilities` and no
/// member ability at all: what decides an export is the ML abilities.
fn declared_member(account: &str, ml_abilities: &[&str]) -> Value {
    let mut member = json!({
        "accountId": account,
        "memberAbilities": [],
        "displayName": "partner",
    });
    if !ml_abilities.is_empty() {
        member["mlMemberAbilities"] = json!({ "customMLMemberAbilities": ml_abilities });
    }
    member
}

/// A collaboration whose creator is granted `creator_ml_abilities` and which declares
/// `members`, plus a membership in it — both created through Clean Rooms in `region`.
/// Answers `(collaboration identifier, membership identifier)`.
async fn collaboration_granting(
    router: &MultiServiceRouter,
    region: &str,
    name: &str,
    creator_ml_abilities: &[&str],
    members: Value,
) -> (String, String) {
    let mut request = json!({
        "name": name,
        "creatorDisplayName": "creator",
        "creatorMemberAbilities": ["CAN_QUERY"],
        "members": members,
        "queryLogStatus": "ENABLED",
    });
    if !creator_ml_abilities.is_empty() {
        request["creatorMLMemberAbilities"] =
            json!({ "customMLMemberAbilities": creator_ml_abilities });
    }
    let created = cleanrooms_call(router, region, "POST", "/collaborations", Some(request)).await;
    assert_eq!(
        created.status, 200,
        "CreateCollaboration {name:?} failed: {:?}",
        created.body
    );
    let collaboration = created
        .at("collaboration/id")
        .as_str()
        .unwrap_or_else(|| panic!("CreateCollaboration {name:?} reported no id: {:?}", created.body))
        .to_string();

    let joined = cleanrooms_call(
        router,
        region,
        "POST",
        "/memberships",
        Some(json!({
            "collaborationIdentifier": collaboration,
            "queryLogStatus": "ENABLED",
        })),
    )
    .await;
    assert_eq!(
        joined.status, 200,
        "CreateMembership in {collaboration} failed: {:?}",
        joined.body
    );
    let membership = joined
        .at("membership/id")
        .as_str()
        .unwrap_or_else(|| panic!("CreateMembership reported no id: {:?}", joined.body))
        .to_string();

    (collaboration, membership)
}

/// Assign `membership` its ML configuration through `region`'s endpoint: the ML output
/// location every ML result of that membership is handed to, which `PutMLConfiguration` is
/// the assignment of and which an export requires the RECEIVING membership to have.
async fn configure_ml(router: &MultiServiceRouter, region: &str, membership: &str) {
    let assigned = signed_call(
        router,
        region,
        "PUT",
        &format!("/memberships/{membership}/ml-configurations"),
        Some(json!({
            "defaultOutputLocation": {
                "roleArn": format!("arn:aws:iam::{ACCOUNT}:role/CleanRoomsMLOutput"),
                "destination": { "s3Destination": { "s3Uri": "s3://ml-output/exports/" } },
            },
        })),
    )
    .await;
    assert_eq!(
        assigned.status, 200,
        "PutMLConfiguration for {membership} failed: {:?}",
        assigned.body
    );
}

/// `StartTrainedModelExportJob` for `trained_model_arn` under `membership`, through
/// `region`'s endpoint.
async fn start_export(
    router: &MultiServiceRouter,
    region: &str,
    membership: &str,
    trained_model_arn: &str,
    request: Value,
) -> Answer {
    signed_call(
        router,
        region,
        "POST",
        &format!(
            "/memberships/{membership}/trained-models/{}/export-jobs",
            label(trained_model_arn)
        ),
        Some(request),
    )
    .await
}

/// `ListCollaborationTrainedModelExportJobs` on `collaboration` for `trained_model_arn`,
/// through `region`'s endpoint, with `query` appended verbatim.
async fn list_exports(
    router: &MultiServiceRouter,
    region: &str,
    collaboration: &str,
    trained_model_arn: &str,
    query: &str,
) -> Answer {
    signed_call(
        router,
        region,
        "GET",
        &format!(
            "/collaborations/{collaboration}/trained-models/{}/export-jobs{query}",
            label(trained_model_arn)
        ),
        None,
    )
    .await
}

/// The export job summaries the call reported, in the order it reported them.
fn export_jobs(answer: &Answer) -> Vec<Value> {
    answer.body["collaborationTrainedModelExportJobs"]
        .as_array()
        .unwrap_or_else(|| {
            panic!(
                "ListCollaborationTrainedModelExportJobs must return a \
                 collaborationTrainedModelExportJobs list: {:?}",
                answer.body
            )
        })
        .clone()
}

/// The `name` of each reported export job, in the reported order.
fn exported_names(answer: &Answer) -> Vec<String> {
    export_jobs(answer)
        .iter()
        .map(|job| job["name"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The one reported job named `name`, or a panic naming what was reported instead.
fn exported_named(case: &str, answer: &Answer, name: &str) -> Value {
    export_jobs(answer)
        .into_iter()
        .find(|job| job["name"].as_str() == Some(name))
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: no export job named {name:?} was reported: {:?}",
                answer.body
            )
        })
}

/// Assert `observed` reports exactly what `expected` describes, plus the two instants every
/// export job summary carries.
///
/// `createTime` and `updateTime` come from the start's own clock, so they are checked for
/// being timestamps and for being the ONE instant the start stamped, rather than against a
/// value a case could spell out.
fn assert_export_summary(case: &str, expected: &Value, observed: &Value) {
    let expected_members = expected
        .as_object()
        .expect("a case describes a summary as a JSON object");
    let observed_members = observed
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: expected a summary object, got {observed:?}"));
    for (member, value) in expected_members {
        let reported = observed_members.get(member).unwrap_or_else(|| {
            panic!("case {case:?}: member {member:?} is missing from {observed:?}")
        });
        assert_eq!(
            reported, value,
            "case {case:?}: member {member:?} was started as {value:?} but is reported as \
             {reported:?}"
        );
    }
    for instant in ["createTime", "updateTime"] {
        let reported = observed_members.get(instant).unwrap_or_else(|| {
            panic!("case {case:?}: member {instant:?} is missing from {observed:?}")
        });
        assert!(
            is_timestamp(reported),
            "case {case:?}: member {instant:?} must be a timestamp, got {reported:?}"
        );
    }
    let created = timestamp_seconds(&observed["createTime"]);
    let updated = timestamp_seconds(&observed["updateTime"]);
    assert!(
        (created - updated).abs() < 0.001,
        "case {case:?}: a job nothing has changed since the start reports that one instant \
         twice, got {observed:?}"
    );
    let extra: Vec<&String> = observed_members
        .keys()
        .filter(|member| {
            !expected_members.contains_key(*member)
                && *member != "createTime"
                && *member != "updateTime"
        })
        .collect();
    assert!(
        extra.is_empty(),
        "case {case:?}: the summary reports {extra:?}, which the stored job does not hold: \
         {observed:?}"
    );
}

/// The sentence a refusal decided from the caller's own ML member abilities states: the
/// account that asked, the membership it asked under and the ability the collaboration has
/// not granted it. Spelled out here rather than built from the crate's formatter, so a
/// changed template fails the cases that read it.
fn ability_refusal(account: &str, membership: &str) -> String {
    format!(
        "Account {account} with membership ID {membership} does not have \
         CAN_RECEIVE_MODEL_OUTPUT member ability."
    )
}

/// The sentence a refusal decided from the caller's own ML configuration states — spelled
/// out for the same reason as [`ability_refusal`].
fn configuration_refusal(account: &str, membership: &str) -> String {
    format!(
        "Account {account} with membership ID {membership} does not have a valid ML \
         Configuration setup."
    )
}

/// The sentence a refusal states for a trained model the request named that the
/// collaboration does not hold — spelled out for the same reason.
fn reference_refusal(trained_model_arn: &str) -> String {
    format!("Trained Model: {trained_model_arn} not found.")
}

/// The message the answer carries, or the empty string when it carries none.
fn message_of(answer: &Answer) -> String {
    answer
        .at("message")
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// A start the collaboration admits persists one export job and nothing else, and the
/// collaboration-scoped read reports it with exactly what the start carried: the members it
/// hands the artifacts to, the model and the version, the membership it was started under
/// and the collaboration it is visible in, in the transient status the start began.
///
/// The rows differ along what the start varies: whether the model carries a version,
/// whether the request names that version, whether a description is carried, and which
/// granted member receives the artifacts — the creator or a declared member.
#[tokio::test]
async fn an_accepted_export_is_reported_by_the_collaboration_list() {
    let (router, engine) = emulator_with_cleanrooms();
    let (collaboration, membership) = collaboration_granting(
        &router,
        REGION,
        "export-round-trip",
        &[ML_ABILITY_MODEL_OUTPUT],
        json!([declared_member(MEMBER_ACCOUNT, &[ML_ABILITY_MODEL_OUTPUT])]),
    )
    .await;
    configure_ml(&router, REGION, &membership).await;

    let unversioned = seed(
        &engine,
        trained_model(&collaboration, &membership, REGION, "unversioned"),
    );
    let version = uuid(77);
    let mut versioned_record = trained_model(&collaboration, &membership, REGION, "versioned");
    versioned_record.version_identifier = Some(version.clone());
    let versioned = seed(&engine, versioned_record);

    // (case, the model exported, the start's body)
    let cases: Vec<(&str, &String, Value)> = vec![
        (
            "an unversioned model, every optional member absent",
            &unversioned,
            json!({
                "name": "export-creator",
                "outputConfiguration": { "members": [{ "accountId": ACCOUNT }] },
            }),
        ),
        (
            "a versioned model, the version and a description named",
            &versioned,
            json!({
                "name": "export-versioned",
                "description": "hand the artifacts over",
                "trainedModelVersionIdentifier": version,
                "outputConfiguration": { "members": [{ "accountId": ACCOUNT }] },
            }),
        ),
        (
            "a declared member granted the ability receives the artifacts",
            &unversioned,
            json!({
                "name": "export-member",
                "outputConfiguration": { "members": [{ "accountId": MEMBER_ACCOUNT }] },
            }),
        ),
        (
            "a versioned model exported without naming the version",
            &versioned,
            json!({
                "name": "export-unnamed-version",
                "outputConfiguration": { "members": [{ "accountId": MEMBER_ACCOUNT }] },
            }),
        ),
    ];

    for (case, model, request) in cases {
        let started = start_export(&router, REGION, &membership, model, request.clone()).await;
        assert_eq!(
            started.status, 200,
            "case {case:?}: expected HTTP 200, got {} with {:?}",
            started.status, started.body
        );
        assert_eq!(
            started.error_code(),
            "",
            "case {case:?}: StartTrainedModelExportJob must answer no error, got {:?}",
            started.body
        );

        let listed = list_exports(&router, REGION, &collaboration, model, "").await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: expected HTTP 200 from the list, got {} with {:?}",
            listed.status, listed.body
        );
        let name = request["name"].as_str().expect("a case names its job");
        let reported = exported_named(case, &listed, name);

        let mut expected = json!({
            "name": name,
            "outputConfiguration": request["outputConfiguration"],
            // The status the start began, which the clock owes `ACTIVE` once the span the
            // sibling case drives has passed.
            "status": "CREATE_PENDING",
            "creatorAccountId": ACCOUNT,
            "trainedModelArn": model,
            "membershipIdentifier": membership,
            "collaborationIdentifier": collaboration,
        });
        if let Some(description) = request.get("description") {
            expected["description"] = description.clone();
        }
        if let Some(named) = request.get("trainedModelVersionIdentifier") {
            expected["trainedModelVersionIdentifier"] = named.clone();
        }
        assert_export_summary(case, &expected, &reported);
    }
}

/// The artifacts are handed over asynchronously: an accepted job carries the transient
/// `TrainedModelExportJobStatus` the start began and reaches `ACTIVE` only once the span
/// has passed — and then stays there, because the settled status is persisted rather than
/// recomputed per call.
#[tokio::test]
async fn an_accepted_export_settles_to_active() {
    let (router, engine) = emulator_with_cleanrooms();
    let (collaboration, membership) = collaboration_granting(
        &router,
        REGION,
        "export-settling",
        &[ML_ABILITY_MODEL_OUTPUT],
        json!([]),
    )
    .await;
    configure_ml(&router, REGION, &membership).await;
    let model = seed(
        &engine,
        trained_model(&collaboration, &membership, REGION, "settling"),
    );

    let started = start_export(
        &router,
        REGION,
        &membership,
        &model,
        json!({
            "name": "export-settling",
            "outputConfiguration": { "members": [{ "accountId": ACCOUNT }] },
        }),
    )
    .await;
    assert_eq!(
        started.status, 200,
        "expected HTTP 200, got {} with {:?}",
        started.status, started.body
    );

    // Look again until the status the clock owes is there, or a deadline far past the span
    // passes: the case waits for the condition rather than for a fixed time.
    let deadline = Instant::now() + SETTLING_DEADLINE;
    loop {
        let listed = list_exports(&router, REGION, &collaboration, &model, "").await;
        let reported = exported_named("settling", &listed, "export-settling");
        let status = reported["status"].as_str().unwrap_or_default().to_string();
        if status == "ACTIVE" {
            break;
        }
        assert_eq!(
            status, "CREATE_PENDING",
            "before it is ACTIVE a job carries the status the start began, got {reported:?}"
        );
        assert!(
            Instant::now() < deadline,
            "the job never reached ACTIVE: {:?}",
            listed.body
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    // And it stays there.
    let again = list_exports(&router, REGION, &collaboration, &model, "").await;
    let reported = exported_named("settled", &again, "export-settling");
    assert_eq!(
        reported["status"].as_str(),
        Some("ACTIVE"),
        "a settled job stays ACTIVE, got {reported:?}"
    );
}

/// The membership an export is started under is the RECEIVING member's
/// (`StartTrainedModelExportJobRequest$membershipIdentifier`), so the grant that decides the
/// start is the CALLER's own: a collaboration that has not granted the calling account the
/// ability that admits receiving a model's artifacts refuses the start with the modelled
/// `ValidationException` (400), naming the account, the membership it called under and the
/// ability it needs — and nothing is persisted.
///
/// The rows differ along what the caller's grant leaves out and along what the request asks
/// for while it is missing: no ML ability at all or only the other ability of the catalog,
/// the calling account or a declared member of the collaboration receiving, that member
/// granted the ability or not — and a membership of its own per row, so both variable parts
/// of the sentence are checked against more than one value.
#[tokio::test]
async fn a_start_is_refused_when_the_calling_membership_lacks_the_model_output_ability() {
    let (router, engine) = emulator_with_cleanrooms();

    // (case, the creator's ML abilities, the declared members, the receiving account)
    let cases: Vec<(&str, &[&str], Value, &str)> = vec![
        (
            "the caller is granted no ML ability at all",
            &[],
            json!([]),
            ACCOUNT,
        ),
        (
            "the caller is granted only the other ability of the catalog",
            &[ML_ABILITY_INFERENCE_OUTPUT],
            json!([]),
            ACCOUNT,
        ),
        (
            "the caller holds nothing while a granted member would receive",
            &[],
            json!([declared_member(MEMBER_ACCOUNT, &[ML_ABILITY_MODEL_OUTPUT])]),
            MEMBER_ACCOUNT,
        ),
        (
            "the caller holds only the other ability while a member granted none would receive",
            &[ML_ABILITY_INFERENCE_OUTPUT],
            json!([declared_member(MEMBER_ACCOUNT, &[])]),
            MEMBER_ACCOUNT,
        ),
    ];

    for (index, (case, creator_abilities, members, receiver)) in cases.into_iter().enumerate() {
        let (collaboration, membership) = collaboration_granting(
            &router,
            REGION,
            &format!("export-denied-{index}"),
            creator_abilities,
            members,
        )
        .await;
        let model = seed(
            &engine,
            trained_model(&collaboration, &membership, REGION, &format!("denied-{index}")),
        );

        let answer = start_export(
            &router,
            REGION,
            &membership,
            &model,
            json!({
                "name": "export-denied",
                "outputConfiguration": { "members": [{ "accountId": receiver }] },
            }),
        )
        .await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {:?}",
            answer.body
        );
        let expected = ability_refusal(ACCOUNT, &membership);
        let message = message_of(&answer);
        assert_eq!(
            message, expected,
            "case {case:?}: expected the refusal to say {expected:?}, got {message:?}"
        );

        // Nothing was started: the collaboration-scoped read reports no job.
        let listed = list_exports(&router, REGION, &collaboration, &model, "").await;
        assert_eq!(
            exported_names(&listed),
            Vec::<String>::new(),
            "case {case:?}: a refused start persisted a job: {:?}",
            listed.body
        );
    }
}

/// The other half of the same rule: once the collaboration grants the CALLER the ability
/// that admits receiving a model's artifacts, the start is accepted whatever the receiving
/// members hold — the grant the start turns on is the one of the membership the request
/// addresses, which is the member the artifacts are handed to.
///
/// The rows differ along who the request names as receiving: the calling account, a declared
/// member granted nothing, and an account the collaboration holds no grant for.
/// `TrainedModelExportOutputConfiguration$members` is modelled `len 1..1`, so each row names
/// exactly one.
#[tokio::test]
async fn a_start_by_a_granted_membership_is_accepted_whatever_the_named_members_hold() {
    let (router, engine) = emulator_with_cleanrooms();
    let (collaboration, membership) = collaboration_granting(
        &router,
        REGION,
        "export-granted-caller",
        &[ML_ABILITY_MODEL_OUTPUT],
        json!([declared_member(MEMBER_ACCOUNT, &[])]),
    )
    .await;
    configure_ml(&router, REGION, &membership).await;
    let model = seed(
        &engine,
        trained_model(&collaboration, &membership, REGION, "granted-caller"),
    );

    // (case, the account the request hands the artifacts to)
    let cases: Vec<(&str, &str)> = vec![
        ("the calling account receives", ACCOUNT),
        (
            "a declared member granted no ML ability receives",
            MEMBER_ACCOUNT,
        ),
        (
            "an account the collaboration holds no grant for receives",
            OUTSIDE_ACCOUNT,
        ),
    ];

    for (index, (case, receiver)) in cases.into_iter().enumerate() {
        let name = format!("export-granted-{index}");
        let answer = start_export(
            &router,
            REGION,
            &membership,
            &model,
            json!({
                "name": name,
                "outputConfiguration": { "members": [{ "accountId": receiver }] },
            }),
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "",
            "case {case:?}: the start must answer no error, got {:?}",
            answer.body
        );

        let listed = list_exports(&router, REGION, &collaboration, &model, "").await;
        let reported = exported_named(case, &listed, &name);
        assert_eq!(
            reported["outputConfiguration"]["members"],
            json!([{ "accountId": receiver }]),
            "case {case:?}: the job reports the member the start named, got {reported:?}"
        );
    }
}

/// A membership that has assigned no ML configuration is not set up to receive a model's
/// artifacts: the start is refused the modelled `ValidationException` (400), naming the
/// account, the membership and the setup it does not have — and nothing is persisted. The
/// grant is answered before this, so a caller that holds neither is told about the grant.
///
/// The rows differ along why this membership holds no configuration: none was ever assigned
/// while a sibling membership's is, and the one it had was released.
#[tokio::test]
async fn a_start_is_refused_when_the_calling_membership_has_no_ml_configuration() {
    let (router, engine) = emulator_with_cleanrooms();

    // A sibling membership, configured, so a case can show that one membership's
    // configuration is not another's.
    let (_sibling_collaboration, sibling) = collaboration_granting(
        &router,
        REGION,
        "export-unconfigured-sibling",
        &[ML_ABILITY_MODEL_OUTPUT],
        json!([]),
    )
    .await;
    configure_ml(&router, REGION, &sibling).await;

    // (case, whether this membership's configuration is assigned and then released)
    for (index, (case, released)) in [
        ("no ML configuration was ever assigned", false),
        ("the configuration this membership had was released", true),
    ]
    .into_iter()
    .enumerate()
    {
        let (collaboration, membership) = collaboration_granting(
            &router,
            REGION,
            &format!("export-unconfigured-{index}"),
            &[ML_ABILITY_MODEL_OUTPUT],
            json!([]),
        )
        .await;
        let model = seed(
            &engine,
            trained_model(
                &collaboration,
                &membership,
                REGION,
                &format!("unconfigured-{index}"),
            ),
        );
        if released {
            configure_ml(&router, REGION, &membership).await;
            let deleted = signed_call(
                &router,
                REGION,
                "DELETE",
                &format!("/memberships/{membership}/ml-configurations"),
                None,
            )
            .await;
            assert_eq!(
                deleted.status, 200,
                "case {case:?}: DeleteMLConfiguration failed: {:?}",
                deleted.body
            );
        }

        let answer = start_export(
            &router,
            REGION,
            &membership,
            &model,
            json!({
                "name": "export-unconfigured",
                "outputConfiguration": { "members": [{ "accountId": ACCOUNT }] },
            }),
        )
        .await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {:?}",
            answer.body
        );
        let expected = configuration_refusal(ACCOUNT, &membership);
        let message = message_of(&answer);
        assert_eq!(
            message, expected,
            "case {case:?}: expected the refusal to say {expected:?}, got {message:?}"
        );

        let listed = list_exports(&router, REGION, &collaboration, &model, "").await;
        assert_eq!(
            exported_names(&listed),
            Vec::<String>::new(),
            "case {case:?}: a refused start persisted a job: {:?}",
            listed.body
        );

        // The other half of the same rule: once THIS membership has a configuration of its
        // own, the same start is accepted.
        configure_ml(&router, REGION, &membership).await;
        let accepted = start_export(
            &router,
            REGION,
            &membership,
            &model,
            json!({
                "name": "export-configured",
                "outputConfiguration": { "members": [{ "accountId": ACCOUNT }] },
            }),
        )
        .await;
        assert_eq!(
            accepted.status, 200,
            "case {case:?}: a configured membership's start must be accepted, got {} with {:?}",
            accepted.status, accepted.body
        );
        let listed = list_exports(&router, REGION, &collaboration, &model, "").await;
        assert_eq!(
            exported_names(&listed),
            vec!["export-configured".to_string()],
            "case {case:?}: the accepted start is the one job reported: {:?}",
            listed.body
        );
    }

    // And when the caller holds neither the ability nor a configuration, the grant is what
    // the refusal is decided from: it is answered first.
    let (collaboration, neither) = collaboration_granting(
        &router,
        REGION,
        "export-neither-setup",
        &[],
        json!([]),
    )
    .await;
    let model = seed(
        &engine,
        trained_model(&collaboration, &neither, REGION, "neither-setup"),
    );
    let answer = start_export(
        &router,
        REGION,
        &neither,
        &model,
        json!({
            "name": "export-neither-setup",
            "outputConfiguration": { "members": [{ "accountId": ACCOUNT }] },
        }),
    )
    .await;
    let expected = ability_refusal(ACCOUNT, &neither);
    let message = message_of(&answer);
    assert_eq!(
        message, expected,
        "the grant is answered first: expected {expected:?}, got {message:?}"
    );
}

/// A trained model the request names that does not resolve to one of the membership's
/// collaboration in the endpoint's own region names no model to export: the start is refused
/// the modelled `ResourceNotFoundException` (404), stating the kind that was looked for and
/// the ARN the request carried, and nothing is persisted.
///
/// The rows differ along why the reference does not resolve: the endpoint holds no such
/// model, it holds one but in another collaboration, it holds one of this collaboration in
/// another region, and it holds the model but not the version the request asked for.
#[tokio::test]
async fn a_start_is_refused_for_a_trained_model_the_collaboration_does_not_hold() {
    let (router, engine) = emulator_with_cleanrooms();
    let (collaboration, membership) = collaboration_granting(
        &router,
        REGION,
        "export-unresolved",
        &[ML_ABILITY_MODEL_OUTPUT],
        json!([]),
    )
    .await;
    configure_ml(&router, REGION, &membership).await;

    let never_minted = trained_model_arn(&membership, "never-trained", REGION);
    let in_another_collaboration = seed(
        &engine,
        trained_model(&uuid(91), &membership, REGION, "foreign-collaboration"),
    );
    let in_another_region = seed(
        &engine,
        trained_model(&collaboration, &membership, OTHER_REGION, "foreign-region"),
    );
    let version = uuid(92);
    let mut versioned_record = trained_model(&collaboration, &membership, REGION, "one-version");
    versioned_record.version_identifier = Some(version.clone());
    let versioned = seed(&engine, versioned_record);
    let other_version = uuid(93);

    // (case, the model the start names, the version it names)
    let cases: Vec<(&str, &String, Option<&String>)> = vec![
        ("the endpoint holds no such model", &never_minted, None),
        (
            "the model it holds is in another collaboration",
            &in_another_collaboration,
            None,
        ),
        (
            "the model it holds is in another region",
            &in_another_region,
            None,
        ),
        (
            "the model is held but carries another version",
            &versioned,
            Some(&other_version),
        ),
    ];

    for (case, model, named_version) in cases {
        let mut request = json!({
            "name": "export-unresolved",
            "outputConfiguration": { "members": [{ "accountId": ACCOUNT }] },
        });
        if let Some(named) = named_version {
            request["trainedModelVersionIdentifier"] = json!(named);
        }
        let answer = start_export(&router, REGION, &membership, model, request).await;
        assert_eq!(
            answer.status, 404,
            "case {case:?}: expected HTTP 404, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {:?}",
            answer.body
        );
        let expected = reference_refusal(model);
        let message = message_of(&answer);
        assert_eq!(
            message, expected,
            "case {case:?}: expected the refusal to say {expected:?}, got {message:?}"
        );

        let listed = list_exports(&router, REGION, &collaboration, model, "").await;
        assert_eq!(
            exported_names(&listed),
            Vec::<String>::new(),
            "case {case:?}: a refused start persisted a job: {:?}",
            listed.body
        );
    }

    // The other half of the same rule: the model and the version the endpoint DOES hold in
    // this collaboration are accepted.
    let accepted = start_export(
        &router,
        REGION,
        &membership,
        &versioned,
        json!({
            "name": "export-resolved",
            "trainedModelVersionIdentifier": version,
            "outputConfiguration": { "members": [{ "accountId": ACCOUNT }] },
        }),
    )
    .await;
    assert_eq!(
        accepted.status, 200,
        "the model and version this collaboration holds must be accepted, got {} with {:?}",
        accepted.status, accepted.body
    );

    // And when BOTH questions would refuse — the collaboration grants the caller nothing AND
    // holds no such model — the grant is what the refusal is decided from, because that
    // question turns on resolving nothing and is answered first.
    let (_ungranted, ungranted_membership) =
        collaboration_granting(&router, REGION, "export-neither", &[], json!([])).await;
    let absent = trained_model_arn(&ungranted_membership, "never-trained", REGION);
    let answer = start_export(
        &router,
        REGION,
        &ungranted_membership,
        &absent,
        json!({
            "name": "export-neither",
            "outputConfiguration": { "members": [{ "accountId": ACCOUNT }] },
        }),
    )
    .await;
    assert_eq!(
        answer.status, 400,
        "a start that fails both questions is refused on the grant, got {} with {:?}",
        answer.status, answer.body
    );
    let expected = ability_refusal(ACCOUNT, &ungranted_membership);
    let message = message_of(&answer);
    assert_eq!(
        message, expected,
        "the grant is answered first, so the refusal names it: expected {expected:?}, got \
         {message:?}"
    );
}

/// The membership an export is started under is Clean Rooms', so one that service does not
/// hold in this region names no scope to export in: the start is the modelled
/// `ResourceNotFoundException` (404), stating the kind and the identifier the request
/// carried.
///
/// The rows differ along why the membership does not resolve: none was ever created, and
/// one was created through another region's endpoint.
#[tokio::test]
async fn a_start_under_a_membership_this_endpoint_does_not_hold_is_not_found() {
    let (router, engine) = emulator_with_cleanrooms();
    let (collaboration, elsewhere) = collaboration_granting(
        &router,
        OTHER_REGION,
        "export-elsewhere",
        &[ML_ABILITY_MODEL_OUTPUT],
        json!([]),
    )
    .await;
    seed(
        &engine,
        trained_model(&collaboration, &elsewhere, REGION, "elsewhere"),
    );
    let never_created = uuid(94);

    for (case, membership) in [
        ("no membership was ever created", &never_created),
        ("the membership belongs to another region", &elsewhere),
    ] {
        let answer = start_export(
            &router,
            REGION,
            membership,
            &trained_model_arn(membership, "any", REGION),
            json!({
                "name": "export-not-found",
                "outputConfiguration": { "members": [{ "accountId": ACCOUNT }] },
            }),
        )
        .await;
        assert_eq!(
            answer.status, 404,
            "case {case:?}: expected HTTP 404, got {} with {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {:?}",
            answer.body
        );
        let expected = format!("Membership {membership} does not exist.");
        let message = message_of(&answer);
        assert_eq!(
            message, expected,
            "case {case:?}: expected the refusal to say {expected:?}, got {message:?}"
        );
    }
}

/// `StartTrainedModelExportJob` is modelled `@idempotent`: a repeat — the same job name for
/// the same model and version — is the job the first call started, not a second one beside
/// it. A start that differs in what identifies it is a job of its own.
///
/// The rows differ along what the second start varies: nothing, the name, and the version
/// named for the same model.
#[tokio::test]
async fn a_repeated_start_leaves_the_one_job_it_started() {
    let (router, engine) = emulator_with_cleanrooms();
    let (collaboration, membership) = collaboration_granting(
        &router,
        REGION,
        "export-idempotent",
        &[ML_ABILITY_MODEL_OUTPUT],
        json!([]),
    )
    .await;
    configure_ml(&router, REGION, &membership).await;
    let version = uuid(95);
    let mut record = trained_model(&collaboration, &membership, REGION, "idempotent");
    record.version_identifier = Some(version.clone());
    let model = seed(&engine, record);

    let receiver = json!({ "members": [{ "accountId": ACCOUNT }] });
    // (case, the second start's body, the names the collaboration then reports)
    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "the same start, repeated",
            json!({ "name": "export-once", "outputConfiguration": receiver.clone() }),
            vec!["export-once"],
        ),
        (
            "another name for the same model",
            json!({ "name": "export-twice", "outputConfiguration": receiver.clone() }),
            vec!["export-once", "export-twice"],
        ),
        (
            "the same name, now naming the model's version",
            json!({
                "name": "export-once",
                "trainedModelVersionIdentifier": version,
                "outputConfiguration": receiver.clone(),
            }),
            vec!["export-once", "export-once", "export-twice"],
        ),
    ];

    let first = start_export(
        &router,
        REGION,
        &membership,
        &model,
        json!({ "name": "export-once", "outputConfiguration": receiver }),
    )
    .await;
    assert_eq!(
        first.status, 200,
        "the first start must be accepted, got {} with {:?}",
        first.status, first.body
    );

    for (case, request, expected) in cases {
        let answer = start_export(&router, REGION, &membership, &model, request).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: expected HTTP 200, got {} with {:?}",
            answer.status, answer.body
        );
        let listed = list_exports(&router, REGION, &collaboration, &model, "").await;
        let mut reported = exported_names(&listed);
        reported.sort();
        let mut want: Vec<String> = expected.iter().map(|name| (*name).to_string()).collect();
        want.sort();
        assert_eq!(
            reported, want,
            "case {case:?}: expected the collaboration to report {want:?}, got {:?}",
            listed.body
        );
    }
}

/// The collaboration-scoped read reports the export jobs of ONE model in one collaboration
/// and one region: in the stable order the store's keys give, narrowed by the version the
/// request filters on, one page at a time with `nextToken` resuming — and a token it never
/// issued is refused rather than served as page one.
#[tokio::test]
async fn the_collaboration_list_pages_and_filters_the_export_jobs_of_one_model() {
    let (router, engine) = emulator_with_cleanrooms();
    let (collaboration, membership) = collaboration_granting(
        &router,
        REGION,
        "export-paging",
        &[ML_ABILITY_MODEL_OUTPUT],
        json!([]),
    )
    .await;
    configure_ml(&router, REGION, &membership).await;
    let version = uuid(96);
    let mut record = trained_model(&collaboration, &membership, REGION, "paged");
    record.version_identifier = Some(version.clone());
    let model = seed(&engine, record);
    let other_model = seed(
        &engine,
        trained_model(&collaboration, &membership, REGION, "unpaged"),
    );

    let receiver = json!({ "members": [{ "accountId": ACCOUNT }] });
    // Three jobs on one model, the middle one naming the model's version, and one job on
    // another model of the same collaboration.
    for (name, named_version) in [
        ("export-a", None),
        ("export-b", Some(version.clone())),
        ("export-c", None),
    ] {
        let mut request = json!({ "name": name, "outputConfiguration": receiver.clone() });
        if let Some(named) = named_version {
            request["trainedModelVersionIdentifier"] = json!(named);
        }
        let answer = start_export(&router, REGION, &membership, &model, request).await;
        assert_eq!(
            answer.status, 200,
            "the start of {name:?} must be accepted, got {} with {:?}",
            answer.status, answer.body
        );
    }
    let answer = start_export(
        &router,
        REGION,
        &membership,
        &other_model,
        json!({ "name": "export-other", "outputConfiguration": receiver.clone() }),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "the start on the other model must be accepted, got {} with {:?}",
        answer.status, answer.body
    );

    // One page at a time, in the order the jobs were started.
    let mut pages: Vec<Vec<String>> = Vec::new();
    let mut token: Option<String> = None;
    for page in 0..3 {
        let mut query = "?maxResults=1".to_string();
        if let Some(resume) = token.as_deref() {
            query.push_str(&format!("&nextToken={resume}"));
        }
        let answer = list_exports(&router, REGION, &collaboration, &model, &query).await;
        assert_eq!(
            answer.status, 200,
            "page {page}: expected HTTP 200, got {} with {:?}",
            answer.status, answer.body
        );
        pages.push(exported_names(&answer));
        token = answer.at("nextToken").as_str().map(ToString::to_string);
        if token.is_none() {
            break;
        }
    }
    assert_eq!(
        pages,
        vec![
            vec!["export-a".to_string()],
            vec!["export-b".to_string()],
            vec!["export-c".to_string()],
        ],
        "a maxResults=1 walk reports every job of the model once, in order"
    );
    assert_eq!(
        token, None,
        "the page that ends the list carries no nextToken, got {token:?}"
    );

    // The version filter narrows the same walk, and the other model's job is reported only
    // through that model.
    let filtered = list_exports(
        &router,
        REGION,
        &collaboration,
        &model,
        &format!("?trainedModelVersionIdentifier={version}"),
    )
    .await;
    assert_eq!(
        exported_names(&filtered),
        vec!["export-b".to_string()],
        "the version filter reports only the job that named it, got {:?}",
        filtered.body
    );
    let other = list_exports(&router, REGION, &collaboration, &other_model, "").await;
    assert_eq!(
        exported_names(&other),
        vec!["export-other".to_string()],
        "a model's list reports its own jobs only, got {:?}",
        other.body
    );

    // Another collaboration, and another region's endpoint, hold none of these jobs.
    let elsewhere = list_exports(&router, REGION, &uuid(97), &model, "").await;
    assert_eq!(
        exported_names(&elsewhere),
        Vec::<String>::new(),
        "another collaboration reports none of this collaboration's jobs, got {:?}",
        elsewhere.body
    );
    let other_region = list_exports(&router, OTHER_REGION, &collaboration, &model, "").await;
    assert_eq!(
        exported_names(&other_region),
        Vec::<String>::new(),
        "another region's endpoint reports none of this region's jobs, got {:?}",
        other_region.body
    );

    // A token this operation never issued is refused; one it did issue the shape of, past
    // every stored job, is honoured and reports the empty tail.
    for (case, bad) in [
        ("a trained model ARN with no job segment", model.clone()),
        ("a job key under no trained model", format!("{membership}/export-job/x")),
        ("a value that is no key at all", "page-2".to_string()),
    ] {
        let answer = list_exports(
            &router,
            REGION,
            &collaboration,
            &model,
            &format!("?nextToken={bad}"),
        )
        .await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: an unissued nextToken must be refused with HTTP 400, got {} with \
             {:?}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code(),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {:?}",
            answer.body
        );
    }
    let tail = format!("{model}/export-job/zzzz");
    let answer = list_exports(
        &router,
        REGION,
        &collaboration,
        &model,
        &format!("?nextToken={tail}"),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "a well-formed token past the last job must be honoured, got {} with {:?}",
        answer.status, answer.body
    );
    assert_eq!(
        exported_names(&answer),
        Vec::<String>::new(),
        "the tail past every stored job is empty, got {:?}",
        answer.body
    );
}
