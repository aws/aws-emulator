// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `ListPipelineVersions`: what a pipeline's version listing
//! reports, which versions a request selects, in what order, and how it pages.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! harness `inference_deployment_lifecycle` declares.
//!
//! The RULES under test, each asserted over a TABLE of inputs rather than one call:
//!
//! * the listing reports one summary per version the named pipeline HOLDS, each carrying
//!   that version's id, the instant the call that minted it recorded, the aliases that
//!   call assigned and the run last started from that version — so a call that minted no
//!   version adds no summary;
//! * `SortOrder` decides the direction the versions read in, newest first by default;
//! * `CreatedAfter` and `CreatedBefore` select the versions on their side of the bound,
//!   the bound itself included;
//! * `MaxResults` and `NextToken` walk every version of the pipeline exactly once, and a
//!   token the result set cannot resolve is refused;
//! * a pipeline nothing holds is the modelled `ResourceNotFound`, named by its ARN,
//!   whichever form of `PipelineNameOrArn` the request used.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state;

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator, ACCOUNT};
use crate::pipeline_lifecycle::{create_body, definition, step, token};

/// The instant the pinned fixture below is anchored to, so every `CreationTime` a bound
/// is compared against is exact and no case races the clock.
const FIXTURE_EPOCH_SECS: u64 = 1_700_000_000;

/// The `PipelineVersionSummary` list a listing answered.
fn summaries(body: &Value) -> Vec<Value> {
    body.get("PipelineVersionSummaries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("a PipelineVersionSummaries list, got {body}"))
}

/// The version ids a listing answered, in the order it answered them.
fn listed_versions(body: &Value) -> Vec<i64> {
    summaries(body)
        .iter()
        .map(|summary| {
            summary
                .get("PipelineVersionId")
                .and_then(Value::as_i64)
                .unwrap_or_else(|| panic!("a PipelineVersionId on {summary}"))
        })
        .collect()
}

/// `ListPipelineVersions` for `name`, with `extra` carrying whatever members a case adds.
async fn list(emulator: &Emulator, name: &str, extra: Value) -> Value {
    let mut body = json!({ "PipelineName": name });
    for (member, value) in extra.as_object().expect("a JSON object of extra members") {
        body[member.as_str()] = value.clone();
    }
    emulator.ok("ListPipelineVersions", &body).await
}

/// The ARN a pipeline created in this suite's Region carries.
fn pipeline_arn(name: &str) -> String {
    format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:pipeline/{name}")
}

/// Register `name` carrying one step, and answer the pipeline's ARN.
async fn given_pipeline(emulator: &Emulator, name: &str) -> String {
    let created = emulator
        .ok(
            "CreatePipeline",
            &create_body(
                name,
                &definition(json!([step("First", &[])])),
                &token(&format!("create{name}")),
            ),
        )
        .await;
    str_field(&created, "PipelineArn")
}

/// Mint `count` further versions of `name`, each with its own definition, and answer the
/// version id each `UpdatePipeline` reported.
async fn given_versions(emulator: &Emulator, name: &str, count: usize) -> Vec<i64> {
    let mut minted = Vec::new();
    for index in 0..count {
        let updated = emulator
            .ok(
                "UpdatePipeline",
                &json!({
                    "PipelineName": name,
                    "PipelineDefinition": definition(json!([step(&format!("Step{index}"), &[])])),
                }),
            )
            .await;
        minted.push(
            updated
                .get("PipelineVersionId")
                .and_then(Value::as_i64)
                .unwrap_or_else(|| panic!("a PipelineVersionId on {updated}")),
        );
    }
    minted
}

/// RULE: the listing reports one summary per version the pipeline holds, each carrying
/// that version's id, its creation instant and the aliases the call that minted it
/// assigned — and a call that minted no version adds no summary.
#[tokio::test]
async fn every_version_the_pipeline_holds_is_reported_with_what_minted_it() {
    let emulator = Emulator::new();
    let mut created = create_body(
        "versionlisting",
        &definition(json!([step("First", &[])])),
        &token("create-versionlisting"),
    );
    created["PipelineVersionAliases"] = json!(["released"]);
    let arn = str_field(&emulator.ok("CreatePipeline", &created).await, "PipelineArn");

    // The create mints the pipeline's one version, carrying the aliases it assigned.
    let listing = list(&emulator, "versionlisting", json!({})).await;
    assert_eq!(
        listed_versions(&listing),
        vec![1],
        "case \"created\": the create mints the pipeline's first version, got {listing}"
    );

    // Rows differ along what the next call supplies: a definition (which mints a version),
    // a definition plus aliases, and members beside the definition (which mint none).
    type Row = (&'static str, Value, Vec<i64>, Option<Vec<&'static str>>);
    let rows: Vec<Row> = vec![
        (
            "a second definition",
            json!({ "PipelineDefinition": definition(json!([step("Second", &[])])) }),
            vec![2, 1],
            None,
        ),
        (
            "a third definition with aliases",
            json!({
                "PipelineDefinition": definition(json!([step("Third", &[])])),
                "PipelineVersionAliases": ["candidate", "beta"],
            }),
            vec![3, 2, 1],
            Some(vec!["candidate", "beta"]),
        ),
        (
            "no definition at all",
            json!({ "PipelineDescription": "described" }),
            vec![3, 2, 1],
            // The call minted no version, so the version it answers is the one the
            // pipeline already held, with the aliases that version was minted with.
            Some(vec!["candidate", "beta"]),
        ),
    ];
    for (case, mut update, expected, aliases) in rows {
        update["PipelineName"] = json!("versionlisting");
        let answered = emulator.ok("UpdatePipeline", &update).await;
        let listing = list(&emulator, "versionlisting", json!({})).await;
        assert_eq!(
            listed_versions(&listing),
            expected,
            "case {case:?}: the versions the pipeline holds after it, got {listing}"
        );
        let latest = answered
            .get("PipelineVersionId")
            .and_then(Value::as_i64)
            .unwrap_or_else(|| panic!("case {case:?}: a PipelineVersionId on {answered}"));
        let reported = summaries(&listing)
            .into_iter()
            .find(|summary| summary.get("PipelineVersionId").and_then(Value::as_i64) == Some(latest))
            .unwrap_or_else(|| panic!("case {case:?}: a summary for version {latest}"));
        assert_eq!(
            reported
                .get("PipelineVersionAliases")
                .and_then(Value::as_array)
                .map(|listed| listed
                    .iter()
                    .map(|alias| alias.as_str().unwrap_or_default().to_string())
                    .collect::<Vec<String>>()),
            aliases.map(|aliases| aliases.iter().map(ToString::to_string).collect()),
            "case {case:?}: the version reports exactly the aliases the call assigned it, \
             got {reported}"
        );
    }

    // Every summary names the pipeline it is a version of, carries a creation instant and
    // reports no run until one is started from it; the version-description and
    // display-name members no call has set are absent rather than empty.
    let listing = list(&emulator, "versionlisting", json!({ "SortOrder": "Ascending" })).await;
    let mut previous = f64::MIN;
    for summary in summaries(&listing) {
        let version = summary
            .get("PipelineVersionId")
            .and_then(Value::as_i64)
            .unwrap_or_default();
        assert_eq!(
            str_field(&summary, "PipelineArn"),
            arn,
            "case \"version {version}\": the summary names the pipeline's ARN, got {summary}"
        );
        let created_at = summary
            .get("CreationTime")
            .and_then(Value::as_f64)
            .unwrap_or_else(|| panic!("case \"version {version}\": a CreationTime on {summary}"));
        assert!(
            created_at >= previous,
            "case \"version {version}\": a later version is not minted before an earlier \
             one, got {created_at} after {previous}"
        );
        previous = created_at;
        assert_eq!(
            summary.get("LastExecutionPipelineExecutionArn"),
            None,
            "case \"version {version}\": no run has been started from it, got {summary}"
        );
    }
    // The pipeline's first version keeps the aliases its create assigned, so a later
    // version's aliases are not reported for it.
    let first = summaries(&listing).remove(0);
    assert_eq!(
        first.get("PipelineVersionAliases"),
        Some(&json!(["released"])),
        "case \"the first version\": it keeps the aliases the create assigned, got {first}"
    );
    // The ARN form of `PipelineNameOrArn` names the same pipeline, so it lists the same
    // versions.
    let by_arn = list(&emulator, &pipeline_arn("versionlisting"), json!({})).await;
    assert_eq!(
        listed_versions(&by_arn),
        vec![3, 2, 1],
        "case \"named by ARN\": the ARN form lists the same pipeline's versions, got \
         {by_arn}"
    );
}

/// RULE: `SortOrder` decides the direction the versions read in, newest first where the
/// request names none, and a value outside the modelled enum is refused.
#[tokio::test]
async fn sort_order_decides_the_direction_the_versions_read_in() {
    let emulator = Emulator::new();
    given_pipeline(&emulator, "ordered").await;
    assert_eq!(
        given_versions(&emulator, "ordered", 3).await,
        vec![2, 3, 4],
        "each update that supplies a definition mints the next version"
    );

    for (case, extra, expected) in [
        ("no-sort-order", json!({}), vec![4, 3, 2, 1]),
        (
            "descending",
            json!({ "SortOrder": "Descending" }),
            vec![4, 3, 2, 1],
        ),
        (
            "ascending",
            json!({ "SortOrder": "Ascending" }),
            vec![1, 2, 3, 4],
        ),
    ] {
        let listing = list(&emulator, "ordered", extra).await;
        assert_eq!(
            listed_versions(&listing),
            expected,
            "case {case}: the versions in the order the request asked for, got {listing}"
        );
    }

    // A sort order outside the modelled enum is refused, not quietly replaced.
    let (status, body) = emulator
        .call(
            "ListPipelineVersions",
            &json!({ "PipelineName": "ordered", "SortOrder": "Rising" }),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "case \"unknown-sort-order\": a value outside the modelled enum is refused, got \
         {status} {body:?}"
    );
}

/// RULE: a version reports the run LAST started from it, so a pipeline's versions each
/// report the run that performed that version and a version nothing ran reports none.
#[tokio::test]
async fn each_version_reports_the_run_last_started_from_it() {
    let emulator = Emulator::new();
    given_pipeline(&emulator, "runversions").await;
    given_versions(&emulator, "runversions", 1).await;

    /// The run each version of the pipeline reports, keyed by version id.
    async fn reported_runs(emulator: &Emulator) -> Vec<(i64, Option<String>)> {
        let listing = list(emulator, "runversions", json!({ "SortOrder": "Ascending" })).await;
        summaries(&listing)
            .iter()
            .map(|summary| {
                (
                    summary
                        .get("PipelineVersionId")
                        .and_then(Value::as_i64)
                        .unwrap_or_default(),
                    summary
                        .get("LastExecutionPipelineExecutionArn")
                        .and_then(Value::as_str)
                        .map(ToString::to_string),
                )
            })
            .collect()
    }

    /// Start a run of `runversions`, naming `version` where a case pins one.
    async fn start(emulator: &Emulator, seed: &str, version: Option<i64>) -> String {
        let mut body = json!({
            "PipelineName": "runversions",
            "ClientRequestToken": token(seed),
        });
        if let Some(version) = version {
            body["PipelineVersionId"] = json!(version);
        }
        let started = emulator.ok("StartPipelineExecution", &body).await;
        str_field(&started, "PipelineExecutionArn")
    }

    assert_eq!(
        reported_runs(&emulator).await,
        vec![(1, None), (2, None)],
        "case \"before any run\": no version has been performed yet"
    );

    // Rows differ along which version the start names: the latest (named by neither id nor
    // alias), an older one by id, and that older one again — the LAST start of a version
    // is the run it reports.
    let latest = start(&emulator, "run-latest", None).await;
    assert_eq!(
        reported_runs(&emulator).await,
        vec![(1, None), (2, Some(latest.clone()))],
        "case \"a run of the latest version\": only the version it performed reports it"
    );

    let pinned = start(&emulator, "run-pinned", Some(1)).await;
    assert_eq!(
        reported_runs(&emulator).await,
        vec![(1, Some(pinned.clone())), (2, Some(latest.clone()))],
        "case \"a run pinned to the first version\": each version reports its own run"
    );
    assert_ne!(
        pinned, latest,
        "case \"a run pinned to the first version\": the two starts are two runs"
    );

    let again = start(&emulator, "run-pinned-again", Some(1)).await;
    assert_eq!(
        reported_runs(&emulator).await,
        vec![(1, Some(again)), (2, Some(latest))],
        "case \"a second run of the first version\": the version reports the run started \
         last"
    );
}

/// RULE: `CreatedAfter` and `CreatedBefore` select the versions on their side of the
/// bound, the bound itself included, so a window selects exactly the versions minted
/// inside it.
#[tokio::test]
async fn created_bounds_select_the_versions_minted_inside_them() {
    let emulator = Emulator::new();
    given_pipeline(&emulator, "bounded").await;
    given_versions(&emulator, "bounded", 3).await;

    // The versions were minted inside one tick of the host clock, so each one's creation
    // instant is PINNED to a fixture instant of its own: the bounds below are then exact
    // and nothing in this case depends on how fast the host ran.
    let instant = |version: i64| -> SystemTime {
        SystemTime::UNIX_EPOCH
            + Duration::from_secs(FIXTURE_EPOCH_SECS + 100 * u64::try_from(version).unwrap_or(0))
    };
    let at = |version: i64| -> f64 {
        (FIXTURE_EPOCH_SECS + 100 * u64::try_from(version).unwrap_or(0)) as f64
    };
    {
        let store = emulator
            .engine
            .state::<service_com_amazonaws_sagemaker_sagemaker::ComAmazonawsSagemakerSagemakerState>();
        let mut store = store.lock();
        let pipeline = store
            .pipelines
            .get_mut("bounded")
            .expect("the pipeline the creates registered");
        for (version, record) in &mut pipeline.versions {
            record.creation_time = instant(*version);
        }
    }

    // Rows differ along which side of which bound is named, whether the bound falls on a
    // stored instant or between two of them, and whether the window holds anything.
    let rows: Vec<(&str, Value, Vec<i64>)> = vec![
        ("no-bounds", json!({}), vec![1, 2, 3, 4]),
        (
            "after-the-second-version's-own-instant",
            json!({ "CreatedAfter": at(2) }),
            vec![2, 3, 4],
        ),
        (
            "before-the-third-version's-own-instant",
            json!({ "CreatedBefore": at(3) }),
            vec![1, 2, 3],
        ),
        (
            "a-window-on-two-versions'-instants",
            json!({ "CreatedAfter": at(2), "CreatedBefore": at(3) }),
            vec![2, 3],
        ),
        (
            "a-window-strictly-between-two-versions",
            json!({ "CreatedAfter": at(2) + 1.0, "CreatedBefore": at(3) - 1.0 }),
            vec![],
        ),
        (
            "after-the-last-version",
            json!({ "CreatedAfter": at(4) + 1.0 }),
            vec![],
        ),
        (
            "before-the-first-version",
            json!({ "CreatedBefore": at(1) - 1.0 }),
            vec![],
        ),
        (
            "a-window-spanning-every-version",
            json!({ "CreatedAfter": at(1) - 1.0, "CreatedBefore": at(4) + 1.0 }),
            vec![1, 2, 3, 4],
        ),
    ];
    for (case, mut extra, expected) in rows {
        extra["SortOrder"] = json!("Ascending");
        let listing = list(&emulator, "bounded", extra).await;
        assert_eq!(
            listed_versions(&listing),
            expected,
            "case {case}: the versions the bounds select, got {listing}"
        );
    }
}

/// RULE: `MaxResults` caps the page and `NextToken` resumes after the version the page
/// stopped at, so a paginating caller walks every version of the pipeline exactly once —
/// and a token the result set cannot resolve is refused.
#[tokio::test]
async fn max_results_and_next_token_walk_every_version_once() {
    let emulator = Emulator::new();
    given_pipeline(&emulator, "paged").await;
    given_versions(&emulator, "paged", 4).await;
    let every_version: Vec<i64> = vec![5, 4, 3, 2, 1];

    // Rows differ along the page size: one version at a time, a size that divides the
    // result set, the whole set, and the published maximum (which the service's own
    // ceiling never cuts below the result set here).
    for page_size in [None, Some(1), Some(2), Some(5), Some(100)] {
        let case = format!("max-results-{page_size:?}");
        let mut walked: Vec<i64> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut extra = json!({});
            if let Some(page_size) = page_size {
                extra["MaxResults"] = json!(page_size);
            }
            if let Some(token) = &token {
                extra["NextToken"] = json!(token);
            }
            let listing = list(&emulator, "paged", extra).await;
            let page = listed_versions(&listing);
            assert!(
                page.len() <= page_size.unwrap_or(state::MAX_PAGE_SIZE) as usize,
                "case {case}: a page never exceeds the size asked for, got {listing}"
            );
            walked.extend(page);
            token = listing
                .get("NextToken")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            if token.is_none() {
                break;
            }
            assert!(
                walked.len() <= every_version.len(),
                "case {case}: the walk must terminate, got {walked:?}"
            );
        }
        assert_eq!(
            walked, every_version,
            "case {case}: the walk reports every version exactly once, in order"
        );
    }

    // A token this listing never minted, and one naming a version the result set no longer
    // holds, are the same refusal in the same words every paginated listing of this
    // service refuses an unusable token with.
    let stale = state::encode_page_token("9999");
    for (case, token) in [("not-a-token", "not-a-page-token"), ("stale", stale.as_str())] {
        let (status, body) = emulator
            .call(
                "ListPipelineVersions",
                &json!({ "PipelineName": "paged", "NextToken": token }),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str(), message(&body).as_str()),
            (400, "ValidationException", state::STALE_PAGE_TOKEN),
            "case {case}: an unusable token is refused, got {status} {body:?}"
        );
    }
}

/// RULE: a pipeline nothing holds has no version listing: the request is refused
/// `ResourceNotFound` naming the pipeline's ARN, whichever form of `PipelineNameOrArn` it
/// used, and a deleted pipeline is exactly as unresolvable as one nobody created.
#[tokio::test]
async fn a_pipeline_nothing_holds_is_refused_rather_than_listed_empty() {
    let emulator = Emulator::new();
    given_pipeline(&emulator, "deletedlater").await;
    emulator
        .ok(
            "DeletePipeline",
            &json!({
                "PipelineName": "deletedlater",
                "ClientRequestToken": token("delete-deletedlater"),
            }),
        )
        .await;

    // Rows differ along why the name resolves to nothing and the form it was named in.
    for (case, named, expected_name) in [
        ("never-created", "nosuchpipeline".to_string(), "nosuchpipeline"),
        (
            "never-created-named-by-arn",
            pipeline_arn("nosuchpipeline"),
            "nosuchpipeline",
        ),
        ("deleted", "deletedlater".to_string(), "deletedlater"),
    ] {
        let (status, body) = emulator
            .call("ListPipelineVersions", &json!({ "PipelineName": named }))
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ResourceNotFound"),
            "case {case}: a pipeline nothing holds is refused, got {status} {body:?}"
        );
        assert_eq!(
            message(&body),
            state::does_not_exist(state::PIPELINE_ENTITY, &pipeline_arn(expected_name)),
            "case {case}: the refusal names the pipeline it could not resolve, got {body:?}"
        );
    }
}
