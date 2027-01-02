// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the job lifecycle: `CreateJob`, `GetJob` and `ListJobs`.
//!
//! Every test drives the service the way the emulator does: through
//! `MultiServiceRouter::dispatch`, with a real restJson1 request, so the route, the
//! status code, the boundary validator and the serialized body are all exercised.
//! The harness (`emulator`, `harness`, `call`, `seconds`, `is_modelled_id`) is the
//! one `data_sets.rs` already uses.
//!
//! The tables span the class each rule generalises over — EVERY value of the model's
//! `Type` enum paired with the `Details` member the model pairs it with, the
//! mismatched pairings of that same catalog, and every way a named resource can be
//! absent — rather than the one recorded example.

use std::collections::HashSet;
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_dataexchange_dataexchange as dataexchange;
use service_com_amazonaws_dataexchange_dataexchange::state::ComAmazonawsDataexchangeDataexchangeState;
use smithy_server_runtime::MultiServiceRouter;

use crate::data_sets::{
    call, create_data_set, emulator, harness, is_modelled_id, seconds, Answer, ACCOUNT, REGION,
};

/// A well-formed `Id` (`^[a-zA-Z0-9]{30,40}$`) for a resource this emulator does not
/// hold, so the answer is about the resource rather than about the request.
pub(crate) const ABSENT_ID: &str = "0123456789abcdef0123456789abcdef";

/// An `AssetId` a job's details may name. Assets are minted by a job that runs, which
/// is `StartJob`'s business, so this is only a well-formed id for the detail member.
const ASSET_ID: &str = "a1b2c3d4e5f60718293a4b5c6d7e8f90";

/// A value satisfying the model's `Md5Hash` / `ApiSpecificationMd5Hash` constraint
/// (`@length(min: 24, max: 24)` plus the base64 pattern): the base64 MD5 of no bytes.
const MD5_HASH: &str = "1B2M2Y8AsgTpgAmY7PhCfg==";

/// Every query field a SigV4 query-presigned URL carries its authorization in: the
/// algorithm, the credential scope that names the service and the caller, the signing
/// instant, the window, the headers the signature covers, and the signature itself,
/// which is what makes the URL unguessable.
///
/// Source: the SigV4 query form AWS documents under *Authenticating requests: using
/// query parameters*, which is what `smithy_server_runtime::UrlSigner` writes.
pub(crate) const PRESIGN_FIELDS: &[&str] = &[
    "X-Amz-Algorithm",
    "X-Amz-Credential",
    "X-Amz-Date",
    "X-Amz-Expires",
    "X-Amz-SignedHeaders",
    "X-Amz-Signature",
];

/// The value of one query field of `url`, as written, or `None` when it carries none.
pub(crate) fn query_field<'u>(url: &'u str, field: &str) -> Option<&'u str> {
    let query = url.split_once('?').map(|(_, query)| query)?;
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find_map(|(name, value)| (name == field).then_some(value))
}

/// One row of the job catalog: a `Type`, the `Details` member the model pairs it
/// with, a well-formed body for that member, and whether the job would add assets to
/// the revision it names (an import, or the S3 data access create) rather than only
/// read it (an export).
///
/// Source: the model's `Type` enum and the members of `RequestDetails`, which carry
/// the same names as `ResponseDetails`'
/// (`smithy_query(query="shape", shape="Type,RequestDetails,ResponseDetails")`), and
/// which the handler's own `DETAILS_MEMBER_FOR_TYPE` table mirrors.
pub(crate) struct JobCase {
    pub(crate) job_type: &'static str,
    pub(crate) member: &'static str,
    pub(crate) detail: Value,
    writes_assets: bool,
}

/// The one `Type` whose `Details` NO request can carry: the model constrains its
/// `CatalogId` with the pattern `/^[\d]{12}$/`, whose literal `/` delimiters are
/// part of the pattern, so no value satisfies it and the boundary validator refuses
/// every such request before a handler sees it. Kept out of [`job_cases`] for that
/// reason and asserted on its own in
/// `lake_formation_tag_policy_jobs_are_refused_by_the_models_own_pattern`.
pub(crate) const LAKE_FORMATION_TYPE: &str = "IMPORT_ASSETS_FROM_LAKE_FORMATION_TAG_POLICY";

/// A `Details` body for [`LAKE_FORMATION_TYPE`] that is well formed in every respect
/// the model can satisfy.
fn lake_formation_detail(data_set_id: &str, revision_id: &str) -> Value {
    json!({ "ImportAssetsFromLakeFormationTagPolicy": {
        "CatalogId": ACCOUNT,
        "Database": {
            "Expression": [{ "TagKey": "tier", "TagValues": ["gold"] }],
            "Permissions": ["DESCRIBE"],
        },
        "RoleArn": format!("arn:aws:iam::{ACCOUNT}:role/dataexchange-lf"),
        "DataSetId": data_set_id,
        "RevisionId": revision_id,
    }})
}

/// Every `Type` the model admits and a request can carry, with the `Details` member
/// it names, against the data set `data_set_id` and its revision `revision_id`.
/// [`LAKE_FORMATION_TYPE`] is the one exception, and says why.
pub(crate) fn job_cases(data_set_id: &str, revision_id: &str) -> Vec<JobCase> {
    vec![
        JobCase {
            job_type: "CREATE_S3_DATA_ACCESS_FROM_S3_BUCKET",
            member: "CreateS3DataAccessFromS3Bucket",
            detail: json!({
                "AssetSource": {
                    "Bucket": "source-bucket",
                    "KeyPrefixes": ["prefix/"],
                    "Keys": ["prefix/object.csv"],
                },
                "DataSetId": data_set_id,
                "RevisionId": revision_id,
            }),
            writes_assets: true,
        },
        JobCase {
            job_type: "EXPORT_ASSETS_TO_S3",
            member: "ExportAssetsToS3",
            detail: json!({
                "AssetDestinations": [
                    { "AssetId": ASSET_ID, "Bucket": "destination-bucket", "Key": "out.csv" },
                ],
                "DataSetId": data_set_id,
                "Encryption": { "Type": "AES256" },
                "RevisionId": revision_id,
            }),
            writes_assets: false,
        },
        JobCase {
            job_type: "EXPORT_ASSET_TO_SIGNED_URL",
            member: "ExportAssetToSignedUrl",
            detail: json!({
                "AssetId": ASSET_ID,
                "DataSetId": data_set_id,
                "RevisionId": revision_id,
            }),
            writes_assets: false,
        },
        JobCase {
            job_type: "EXPORT_REVISIONS_TO_S3",
            member: "ExportRevisionsToS3",
            detail: json!({
                "DataSetId": data_set_id,
                "RevisionDestinations": [
                    {
                        "Bucket": "destination-bucket",
                        "KeyPattern": "${Revision.id}/${Asset.name}",
                        "RevisionId": revision_id,
                    },
                ],
            }),
            writes_assets: false,
        },
        JobCase {
            job_type: "IMPORT_ASSETS_FROM_REDSHIFT_DATA_SHARES",
            member: "ImportAssetsFromRedshiftDataShares",
            detail: json!({
                "AssetSources": [
                    {
                        "DataShareArn":
                            format!("arn:aws:redshift:{REGION}:{ACCOUNT}:datashare:cluster/share"),
                    },
                ],
                "DataSetId": data_set_id,
                "RevisionId": revision_id,
            }),
            writes_assets: true,
        },
        JobCase {
            job_type: "IMPORT_ASSETS_FROM_S3",
            member: "ImportAssetsFromS3",
            detail: json!({
                "AssetSources": [{ "Bucket": "source-bucket", "Key": "object.csv" }],
                "DataSetId": data_set_id,
                "RevisionId": revision_id,
            }),
            writes_assets: true,
        },
        JobCase {
            job_type: "IMPORT_ASSET_FROM_API_GATEWAY_API",
            member: "ImportAssetFromApiGatewayApi",
            detail: json!({
                "ApiDescription": "an imported REST API",
                "ApiId": "a1b2c3d4e5",
                "ApiKey": "a-key",
                "ApiName": "orders",
                "ApiSpecificationMd5Hash": MD5_HASH,
                "DataSetId": data_set_id,
                "ProtocolType": "REST",
                "RevisionId": revision_id,
                "Stage": "prod",
            }),
            writes_assets: true,
        },
        JobCase {
            job_type: "IMPORT_ASSET_FROM_SIGNED_URL",
            member: "ImportAssetFromSignedUrl",
            detail: json!({
                "AssetName": "object.csv",
                "DataSetId": data_set_id,
                "Md5Hash": MD5_HASH,
                "RevisionId": revision_id,
            }),
            writes_assets: true,
        },
    ]
}

/// A data set holding one revision, as every job in these tables names one.
pub(crate) async fn data_set_with_revision(
    router: &MultiServiceRouter,
    name: &str,
) -> (String, String) {
    let data_set = create_data_set(router, name, "for jobs", "S3_SNAPSHOT", None).await;
    assert_eq!(
        data_set.status, 201,
        "case {name}: expected 201 from CreateDataSet, got {} body {:?}",
        data_set.status, data_set.body
    );
    let data_set_id = data_set.string("Id");
    let revision = call(
        router,
        "POST",
        &format!("/v1/data-sets/{data_set_id}/revisions"),
        Some(json!({ "Comment": "for jobs" })),
    )
    .await;
    assert_eq!(
        revision.status, 201,
        "case {name}: expected 201 from CreateRevision, got {} body {:?}",
        revision.status, revision.body
    );
    (data_set_id, revision.string("Id"))
}

pub(crate) async fn create_job(
    router: &MultiServiceRouter,
    job_type: &str,
    details: Value,
    asset_configuration: Option<Value>,
) -> Answer {
    let mut body = json!({ "Type": job_type, "Details": details });
    if let Some(configuration) = asset_configuration {
        body["AssetConfiguration"] = configuration;
    }
    call(router, "POST", "/v1/jobs", Some(body)).await
}

/// Every `Type` the model admits paired with the `AssetType` a data set must carry for a
/// job of that type to be admitted against it.
///
/// Source: the model's `Type` enum read against its `AssetType` enum
/// (`smithy_query(query="shape", shape="Type,AssetType")`) — each import and the S3 data
/// access create produce an asset of exactly one of those kinds, and the exports read the
/// asset that IS a data object, the Amazon S3 snapshot. The handler's own
/// `REQUIRED_ASSET_TYPE_FOR_TYPE` table states the same pairing; it is written out again
/// here so these tests state it independently, and
/// `every_job_type_the_model_admits_is_paired_here` pins its keys against the model's own
/// `Type` catalog so neither can drift.
pub(crate) const REQUIRED_ASSET_TYPE_BY_JOB_TYPE: &[(&str, &str)] = &[
    ("CREATE_S3_DATA_ACCESS_FROM_S3_BUCKET", "S3_DATA_ACCESS"),
    ("EXPORT_ASSETS_TO_S3", "S3_SNAPSHOT"),
    ("EXPORT_ASSET_TO_SIGNED_URL", "S3_SNAPSHOT"),
    ("EXPORT_REVISIONS_TO_S3", "S3_SNAPSHOT"),
    (
        "IMPORT_ASSETS_FROM_LAKE_FORMATION_TAG_POLICY",
        "LAKE_FORMATION_DATA_PERMISSION",
    ),
    (
        "IMPORT_ASSETS_FROM_REDSHIFT_DATA_SHARES",
        "REDSHIFT_DATA_SHARE",
    ),
    ("IMPORT_ASSETS_FROM_S3", "S3_SNAPSHOT"),
    ("IMPORT_ASSET_FROM_API_GATEWAY_API", "API_GATEWAY_API"),
    ("IMPORT_ASSET_FROM_SIGNED_URL", "S3_SNAPSHOT"),
];

/// The `AssetType` [`REQUIRED_ASSET_TYPE_BY_JOB_TYPE`] pairs `job_type` with. A `Type` the
/// table does not pair is a fault of the table rather than a default, so it panics instead
/// of assuming one.
pub(crate) fn required_asset_type(job_type: &str) -> &'static str {
    REQUIRED_ASSET_TYPE_BY_JOB_TYPE
        .iter()
        .find(|(value, _)| *value == job_type)
        .map(|(_, asset_type)| *asset_type)
        .unwrap_or_else(|| {
            panic!("case {job_type}: this suite's table pairs no AssetType with that Type")
        })
}

/// Put the data set `data_set_id` into the `Origin` AND the `AssetType` a job of
/// `job_type` needs of it.
///
/// A `Type` whose work only one side of a data set can do is admitted only for a data
/// set carrying the matching `Origin`: taking whole revisions out to Amazon S3 is what
/// a subscriber does with a data set shared with it, so it needs an entitled one, while
/// every other type in these tables works on a data set this account owns. No operation
/// this emulator implements mints an entitled data set (AWS does it by accepting a data
/// grant or an AWS Marketplace subscription), so the test writes that `Origin` through
/// the shared engine, the way `event_actions.rs` does. A data set the store does not
/// hold is left alone: a job naming one is refused for naming it.
///
/// A `Type` also works on assets of ONE kind, so the data set's `AssetType` has to be the
/// one [`required_asset_type`] pairs with it; a suite driving every job type against ONE
/// data set writes that pairing the same way.
pub(crate) fn align_data_set_for_job(
    engine: &Arc<engine::InMemoryEngine>,
    data_set_id: &str,
    job_type: &str,
) {
    let origin = match job_type {
        "EXPORT_REVISIONS_TO_S3" => dataexchange::state::ORIGIN_ENTITLED,
        _ => dataexchange::state::ORIGIN_OWNED,
    };
    set_data_set_origin(engine, data_set_id, origin);
    set_data_set_asset_type(engine, data_set_id, required_asset_type(job_type));
}

/// Put the data set `data_set_id` into `asset_type`, whatever it was created as — the
/// other write behind [`align_data_set_for_job`], and what lets a table drive a job type
/// against every value the model's `AssetType` admits. A data set the store does not hold
/// is left alone.
pub(crate) fn set_data_set_asset_type(
    engine: &Arc<engine::InMemoryEngine>,
    data_set_id: &str,
    asset_type: &str,
) {
    let state = dataexchange::state::service_state(&**engine).expect("the dataexchange store");
    let mut store = state.lock();
    if let Some(data_set) = store.data_sets.get_mut(data_set_id) {
        data_set.asset_type = asset_type.to_string();
    }
}

/// Put the data set `data_set_id` into `origin`, whatever it was created as — the one
/// write behind [`align_data_set_for_job`], and what lets a table drive a job type
/// against BOTH values the model's `Origin` admits. A data set the store does not hold
/// is left alone.
pub(crate) fn set_data_set_origin(
    engine: &Arc<engine::InMemoryEngine>,
    data_set_id: &str,
    origin: &str,
) {
    let state = dataexchange::state::service_state(&**engine).expect("the dataexchange store");
    let mut store = state.lock();
    if let Some(data_set) = store.data_sets.get_mut(data_set_id) {
        data_set.origin = origin.to_string();
    }
}

/// How many jobs the store holds, so a refusal can be shown to have persisted
/// nothing.
pub(crate) fn stored_jobs(engine: &engine::InMemoryEngine) -> usize {
    engine
        .state::<ComAmazonawsDataexchangeDataexchangeState>()
        .lock()
        .jobs
        .len()
}

/// RULE: `CreateJob` records the job described by `Type` and the one `Details` member
/// that `Type` names — a freshly minted `Id`, an `Arn` built from it, `State`
/// `WAITING` because nothing has started the job, those details in their response
/// form, the asset configuration as given, no errors and equal timestamps — and
/// `GetJob` answers out of that same stored record. This holds for every `Type` the
/// model admits.
#[tokio::test]
async fn create_then_get_round_trips_every_job_type() {
    let (router, engine) = harness();
    let (data_set_id, revision_id) = data_set_with_revision(&router, "every-job-type").await;
    let mut minted: HashSet<String> = HashSet::new();

    for (index, case) in job_cases(&data_set_id, &revision_id).into_iter().enumerate() {
        let label = case.job_type;
        align_data_set_for_job(&engine, &data_set_id, case.job_type);
        // Rows differ along the job type, the details member and — so the echo is
        // exercised both ways — whether an asset configuration was asked for.
        let configuration = match index % 2 {
            0 => None,
            _ => Some(json!({ "Tags": [{ "Key": "team", "Value": "data" }] })),
        };
        let created = create_job(
            &router,
            case.job_type,
            json!({ case.member: case.detail.clone() }),
            configuration.clone(),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {label}: expected 201 from CreateJob, got {} body {:?}",
            created.status, created.body
        );

        let id = created.string("Id");
        assert!(
            is_modelled_id(&id),
            "case {label}: expected Id to match ^[a-zA-Z0-9]{{30,40}}$, got {id:?}"
        );
        assert!(
            minted.insert(id.clone()),
            "case {label}: expected a freshly minted Id, got the already-issued {id:?}"
        );
        assert_eq!(
            created.string("Arn"),
            format!("arn:aws:dataexchange:{REGION}:{ACCOUNT}:jobs/{id}"),
            "case {label}: expected the Arn to be derived from the region, account and Id"
        );
        assert_eq!(
            created.string("Type"),
            case.job_type,
            "case {label}: expected the requested Type back"
        );
        assert_eq!(
            created.string("State"),
            "WAITING",
            "case {label}: expected State=WAITING on a job nothing has started, got {:?}",
            created.member("State")
        );
        assert!(
            created.member("Errors").is_null(),
            "case {label}: expected no Errors on a job that has not run, got {:?}",
            created.member("Errors")
        );
        let created_at = seconds(created.member("CreatedAt"), label);
        assert_eq!(
            created_at,
            seconds(created.member("UpdatedAt"), label),
            "case {label}: expected CreatedAt == UpdatedAt on a freshly created job"
        );
        match &configuration {
            None => assert!(
                created.member("AssetConfiguration").is_null(),
                "case {label}: expected no AssetConfiguration when none was asked for, got {:?}",
                created.member("AssetConfiguration")
            ),
            Some(expected) => assert_eq!(
                created.member("AssetConfiguration"),
                expected,
                "case {label}: expected the requested AssetConfiguration back"
            ),
        }

        // The details come back under exactly the member `Type` names, and nothing
        // else.
        let details = created
            .member("Details")
            .as_object()
            .unwrap_or_else(|| panic!("case {label}: Details is not an object: {:?}", created.body));
        assert_eq!(
            details.keys().collect::<Vec<_>>(),
            vec![case.member],
            "case {label}: expected Details to carry only {}, got {:?}",
            case.member,
            details.keys().collect::<Vec<_>>()
        );
        let answered = &details[case.member];
        // Every member the caller sent comes back unchanged.
        for (member, requested) in case
            .detail
            .as_object()
            .expect("the table's details are objects")
        {
            assert_eq!(
                answered.get(member),
                Some(requested),
                "case {label}: expected {member} echoed as {requested:?}, got {:?}",
                answered.get(member)
            );
        }

        // A URL this service hands out is PRESIGNED for this emulator at the upload path
        // of this job, and expires after the job was created; it is minted only for the
        // upload an import takes its content from.
        for (url_member, expiry_member, leaf) in [
            ("SignedUrl", "SignedUrlExpiresAt", "asset"),
            (
                "ApiSpecificationUploadUrl",
                "ApiSpecificationUploadUrlExpiresAt",
                "api-specification",
            ),
        ] {
            let Some(url) = answered.get(url_member).and_then(Value::as_str) else {
                continue;
            };
            let expected_path = format!("/v1/jobs/{id}/{leaf}");
            let addressed = url
                .split_once("://")
                .and_then(|(_, rest)| rest.split_once('/'))
                .map(|(_, path)| format!("/{}", path.split('?').next().unwrap_or_default()))
                .unwrap_or_default();
            assert_eq!(
                addressed, expected_path,
                "case {label}: expected {url_member} to address {expected_path:?}, got {url:?}"
            );
            for field in PRESIGN_FIELDS {
                assert!(
                    query_field(url, field).is_some_and(|value| !value.is_empty()),
                    "case {label}: expected {url_member} to carry {field}, got {url:?}"
                );
            }
            // The credential a presigned URL carries states the service it was signed
            // for, which is what routes a client following it back to this service.
            let credential = query_field(url, "X-Amz-Credential").unwrap_or_default();
            assert!(
                credential.contains("dataexchange"),
                "case {label}: expected {url_member} signed for this service, got \
                 {credential:?}"
            );
            let expires = seconds(
                answered
                    .get(expiry_member)
                    .unwrap_or_else(|| panic!("case {label}: {url_member} without {expiry_member}")),
                label,
            );
            assert!(
                expires > created_at,
                "case {label}: expected {expiry_member} after CreatedAt, got {expires} vs {created_at}"
            );
        }
        // An import that uploads its content needs that URL at create time; an export
        // has nothing to hand out yet, because nothing has been exported.
        assert_eq!(
            answered.get("ApiSpecificationUploadUrl").is_some(),
            case.member == "ImportAssetFromApiGatewayApi",
            "case {label}: expected ApiSpecificationUploadUrl only for the API Gateway import, \
             got {:?}",
            answered.get("ApiSpecificationUploadUrl")
        );
        assert_eq!(
            answered.get("SignedUrl").is_some(),
            case.member == "ImportAssetFromSignedUrl",
            "case {label}: expected SignedUrl only for the signed-URL import, got {:?}",
            answered.get("SignedUrl")
        );

        let fetched = call(&router, "GET", &format!("/v1/jobs/{id}"), None).await;
        assert_eq!(
            fetched.status, 200,
            "case {label}: expected 200 from GetJob, got {} body {:?}",
            fetched.status, fetched.body
        );
        for member in [
            "Arn",
            "AssetConfiguration",
            "CreatedAt",
            "Details",
            "Errors",
            "Id",
            "State",
            "Type",
            "UpdatedAt",
        ] {
            assert_eq!(
                fetched.member(member),
                created.member(member),
                "case {label}: expected GetJob to report the persisted {member}, got {:?} \
                 after a create that answered {:?}",
                fetched.member(member),
                created.member(member)
            );
        }
    }
}

/// RULE: `Type` names exactly one `Details` member, so a request whose `Details` is
/// not exactly that member — another type's member, no member, or two at once — is
/// refused as a 400 `ValidationException` and persists nothing.
#[tokio::test]
async fn details_that_do_not_match_the_type_are_refused() {
    let (router, engine) = harness();
    let (data_set_id, revision_id) = data_set_with_revision(&router, "mismatched-details").await;
    let cases = job_cases(&data_set_id, &revision_id);

    // Rows: every type paired with the NEXT type's details member (so each member in
    // the catalog is wrong for some type), then the two degenerate shapes.
    let mut rows: Vec<(String, &str, Value)> = Vec::new();
    for (index, case) in cases.iter().enumerate() {
        let other = &cases[(index + 1) % cases.len()];
        rows.push((
            format!("{} carrying {}", case.job_type, other.member),
            case.job_type,
            json!({ other.member: other.detail.clone() }),
        ));
    }
    rows.push((
        "details carrying no member".to_string(),
        cases[0].job_type,
        json!({}),
    ));
    rows.push((
        format!("{} carrying two members", cases[0].job_type),
        cases[0].job_type,
        json!({
            cases[0].member: cases[0].detail.clone(),
            cases[1].member: cases[1].detail.clone(),
        }),
    ));
    // The one type a request cannot carry the details of is still refused when its
    // `Details` names another type's member: the disagreement is settled before any
    // of that member's own constraints matter.
    rows.push((
        format!("{LAKE_FORMATION_TYPE} carrying {}", cases[0].member),
        LAKE_FORMATION_TYPE,
        json!({ cases[0].member: cases[0].detail.clone() }),
    ));

    for (label, job_type, details) in rows {
        let before = stored_jobs(&engine);
        let refused = create_job(&router, job_type, details, None).await;
        assert_eq!(
            refused.status, 400,
            "case {label}: expected 400, got {} body {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error.as_deref(),
            Some("ValidationException"),
            "case {label}: expected ValidationException, got {:?}",
            refused.error
        );
        assert_eq!(
            stored_jobs(&engine),
            before,
            "case {label}: expected a refused CreateJob to persist nothing"
        );
    }
}

/// RULE: a job names the resources it will work on, so a `Details` naming a data set
/// or a revision this emulator does not hold is refused as a 404
/// `ResourceNotFoundException` reporting which resource was missing — whichever job
/// type named it.
#[tokio::test]
async fn a_job_naming_an_absent_resource_is_not_found() {
    let (router, engine) = harness();
    let (data_set_id, revision_id) = data_set_with_revision(&router, "absent-resources").await;

    // Rows: the data set absent, the revision absent, and — for the one job type
    // whose details name several revisions — one present and one absent.
    let mut rows: Vec<(String, &str, Value, &str)> = Vec::new();
    for case in job_cases(ABSENT_ID, revision_id.as_str()) {
        rows.push((
            format!("{} naming an absent data set", case.job_type),
            case.job_type,
            json!({ case.member: case.detail }),
            "DATA_SET",
        ));
    }
    for case in job_cases(data_set_id.as_str(), ABSENT_ID) {
        rows.push((
            format!("{} naming an absent revision", case.job_type),
            case.job_type,
            json!({ case.member: case.detail }),
            "REVISION",
        ));
    }
    rows.push((
        "EXPORT_REVISIONS_TO_S3 naming one present and one absent revision".to_string(),
        "EXPORT_REVISIONS_TO_S3",
        json!({
            "ExportRevisionsToS3": {
                "DataSetId": data_set_id,
                "RevisionDestinations": [
                    { "Bucket": "b", "RevisionId": revision_id },
                    { "Bucket": "b", "RevisionId": ABSENT_ID },
                ],
            },
        }),
        "REVISION",
    ));

    for (label, job_type, details, resource_type) in rows {
        align_data_set_for_job(&engine, &data_set_id, job_type);
        let before = stored_jobs(&engine);
        let refused = create_job(&router, job_type, details, None).await;
        assert_eq!(
            refused.status, 404,
            "case {label}: expected 404, got {} body {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error.as_deref(),
            Some("ResourceNotFoundException"),
            "case {label}: expected ResourceNotFoundException, got {:?}",
            refused.error
        );
        assert_eq!(
            refused.member("ResourceId").as_str(),
            Some(ABSENT_ID),
            "case {label}: expected the absent id reported, got {:?}",
            refused.member("ResourceId")
        );
        assert_eq!(
            refused.member("ResourceType").as_str(),
            Some(resource_type),
            "case {label}: expected ResourceType={resource_type}, got {:?}",
            refused.member("ResourceType")
        );
        assert_eq!(
            stored_jobs(&engine),
            before,
            "case {label}: expected a refused CreateJob to persist nothing"
        );
    }
}

/// RULE: a finalized revision is read-only (the model's own `Finalized`
/// documentation calls it "this read-only state"), so a job that would ADD assets to
/// one conflicts with its state and is refused as a 409 `ConflictException`, while a
/// job that only READS that revision is accepted.
///
/// Finalizing is `UpdateRevision`'s job and that operation is still a scaffold, so
/// the revision is finalized in state here rather than over the wire.
#[tokio::test]
async fn a_job_adding_assets_to_a_finalized_revision_conflicts() {
    let (router, engine) = harness();
    let (data_set_id, revision_id) = data_set_with_revision(&router, "finalized").await;
    {
        let state = engine.state::<ComAmazonawsDataexchangeDataexchangeState>();
        let mut store = state.lock();
        let data_set = store
            .data_sets
            .get_mut(&data_set_id)
            .expect("the data set this test created");
        data_set
            .revisions
            .get_mut(&revision_id)
            .expect("the revision this test created")
            .finalized = true;
    }

    for case in job_cases(&data_set_id, &revision_id) {
        let label = case.job_type;
        align_data_set_for_job(&engine, &data_set_id, case.job_type);
        let answer = create_job(
            &router,
            case.job_type,
            json!({ case.member: case.detail }),
            None,
        )
        .await;
        if case.writes_assets {
            assert_eq!(
                answer.status, 409,
                "case {label}: expected 409 for a job adding assets to a finalized revision, \
                 got {} body {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.error.as_deref(),
                Some("ConflictException"),
                "case {label}: expected ConflictException, got {:?}",
                answer.error
            );
            assert_eq!(
                answer.member("ResourceId").as_str(),
                Some(revision_id.as_str()),
                "case {label}: expected the conflicting revision reported, got {:?}",
                answer.member("ResourceId")
            );
            assert_eq!(
                answer.member("ResourceType").as_str(),
                Some("REVISION"),
                "case {label}: expected ResourceType=REVISION, got {:?}",
                answer.member("ResourceType")
            );
        } else {
            assert_eq!(
                answer.status, 201,
                "case {label}: expected 201 for a job that only reads a finalized revision, \
                 got {} body {:?}",
                answer.status, answer.body
            );
        }
    }
}

/// RULE: a caller-sized detail list the model does not bound is still bounded by the
/// store: the bound itself is accepted and one entry past it is refused as a 400
/// `ValidationException`.
#[tokio::test]
async fn caller_sized_detail_lists_are_bounded() {
    use service_com_amazonaws_dataexchange_dataexchange::state::MAX_JOB_DETAIL_ENTRIES;

    let (router, engine) = harness();
    let (data_set_id, revision_id) = data_set_with_revision(&router, "bounded-details").await;

    /// A `Details` body for one job type as a function of its list's entry count.
    type DetailsOfSize = fn(usize, &str, &str) -> Value;

    // Rows: one list per job type that carries one, as a function of its entry count.
    let rows: Vec<(&str, &str, DetailsOfSize)> = vec![
        (
            "IMPORT_ASSETS_FROM_S3",
            "ImportAssetsFromS3.AssetSources",
            |count, data_set_id, revision_id| {
                json!({ "ImportAssetsFromS3": {
                    "AssetSources": (0..count)
                        .map(|index| json!({ "Bucket": "b", "Key": format!("k{index}") }))
                        .collect::<Vec<_>>(),
                    "DataSetId": data_set_id,
                    "RevisionId": revision_id,
                }})
            },
        ),
        (
            "EXPORT_ASSETS_TO_S3",
            "ExportAssetsToS3.AssetDestinations",
            |count, data_set_id, revision_id| {
                json!({ "ExportAssetsToS3": {
                    "AssetDestinations": (0..count)
                        .map(|_| json!({ "AssetId": ASSET_ID, "Bucket": "b" }))
                        .collect::<Vec<_>>(),
                    "DataSetId": data_set_id,
                    "RevisionId": revision_id,
                }})
            },
        ),
        (
            "EXPORT_REVISIONS_TO_S3",
            "ExportRevisionsToS3.RevisionDestinations",
            |count, data_set_id, revision_id| {
                json!({ "ExportRevisionsToS3": {
                    "DataSetId": data_set_id,
                    "RevisionDestinations": (0..count)
                        .map(|_| json!({ "Bucket": "b", "RevisionId": revision_id }))
                        .collect::<Vec<_>>(),
                }})
            },
        ),
        (
            "IMPORT_ASSETS_FROM_REDSHIFT_DATA_SHARES",
            "ImportAssetsFromRedshiftDataShares.AssetSources",
            |count, data_set_id, revision_id| {
                json!({ "ImportAssetsFromRedshiftDataShares": {
                    "AssetSources": (0..count)
                        .map(|index| json!({
                            "DataShareArn":
                                format!("arn:aws:redshift:{REGION}:{ACCOUNT}:datashare:c/s{index}"),
                        }))
                        .collect::<Vec<_>>(),
                    "DataSetId": data_set_id,
                    "RevisionId": revision_id,
                }})
            },
        ),
        (
            "CREATE_S3_DATA_ACCESS_FROM_S3_BUCKET",
            "CreateS3DataAccessFromS3Bucket.AssetSource.Keys",
            |count, data_set_id, revision_id| {
                json!({ "CreateS3DataAccessFromS3Bucket": {
                    "AssetSource": {
                        "Bucket": "b",
                        "Keys": (0..count).map(|index| json!(format!("k{index}"))).collect::<Vec<_>>(),
                    },
                    "DataSetId": data_set_id,
                    "RevisionId": revision_id,
                }})
            },
        ),
    ];

    for (job_type, member, details) in rows {
        align_data_set_for_job(&engine, &data_set_id, job_type);
        let accepted = create_job(
            &router,
            job_type,
            details(MAX_JOB_DETAIL_ENTRIES, &data_set_id, &revision_id),
            None,
        )
        .await;
        assert_eq!(
            accepted.status, 201,
            "case {member} at the bound of {MAX_JOB_DETAIL_ENTRIES}: expected 201, got {} \
             body {:?}",
            accepted.status, accepted.body
        );

        let refused = create_job(
            &router,
            job_type,
            details(MAX_JOB_DETAIL_ENTRIES + 1, &data_set_id, &revision_id),
            None,
        )
        .await;
        assert_eq!(
            refused.status, 400,
            "case {member} one past the bound: expected 400, got {} body {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error.as_deref(),
            Some("ValidationException"),
            "case {member} one past the bound: expected ValidationException, got {:?}",
            refused.error
        );
        assert!(
            refused
                .member("Message")
                .as_str()
                .is_some_and(|message| message.contains(member.rsplit('.').next().unwrap_or(member))),
            "case {member} one past the bound: expected the message to name the member, got {:?}",
            refused.member("Message")
        );
    }
}

/// RULE: an `AssetConfiguration` tag key or value past AWS's tagging limits is
/// refused as a 400 `ValidationException`; the limits themselves are accepted.
#[tokio::test]
async fn asset_configuration_tags_are_bounded() {
    use service_com_amazonaws_dataexchange_dataexchange::state::{
        MAX_TAG_KEY_CHARS, MAX_TAG_VALUE_CHARS,
    };

    let router = emulator();
    let (data_set_id, revision_id) = data_set_with_revision(&router, "bounded-tags").await;
    let details = json!({ "ImportAssetsFromS3": {
        "AssetSources": [{ "Bucket": "b", "Key": "k" }],
        "DataSetId": data_set_id,
        "RevisionId": revision_id,
    }});

    // Rows: each tagging bound, at the bound and one character past it.
    let rows = [
        ("tag key", MAX_TAG_KEY_CHARS, true),
        ("tag value", MAX_TAG_VALUE_CHARS, false),
    ];
    for (label, bound, on_key) in rows {
        for (case, length) in [("at the bound", bound), ("past the bound", bound + 1)] {
            let tag = if on_key {
                json!({ "Key": "k".repeat(length), "Value": "v" })
            } else {
                json!({ "Key": "k", "Value": "v".repeat(length) })
            };
            let answer = create_job(
                &router,
                "IMPORT_ASSETS_FROM_S3",
                details.clone(),
                Some(json!({ "Tags": [tag] })),
            )
            .await;
            let expected = if length > bound { 400 } else { 201 };
            assert_eq!(
                answer.status, expected,
                "case {label} {case}: expected {expected}, got {} body {:?}",
                answer.status, answer.body
            );
        }
    }
}

/// RULE: a modelled constraint is enforced before a handler runs, so a `Details`
/// member whose own pattern admits no value at all is refused as a 400
/// `ValidationException` naming that member — this model gives
/// `ImportAssetsFromLakeFormationTagPolicy.CatalogId` the pattern `/^[\d]{12}$/`,
/// whose `/` delimiters are part of the pattern, so no `CatalogId` satisfies it.
#[tokio::test]
async fn lake_formation_tag_policy_jobs_are_refused_by_the_models_own_pattern() {
    let (router, engine) = harness();
    let (data_set_id, revision_id) = data_set_with_revision(&router, "lake-formation").await;

    // Rows: a 12-digit account id, and the same id with the pattern's own delimiters
    // written out — neither satisfies a pattern that admits nothing.
    for (label, catalog_id) in [
        ("twelve digits", ACCOUNT.to_string()),
        ("the pattern's delimiters written out", format!("/{ACCOUNT}/")),
    ] {
        let mut details = lake_formation_detail(&data_set_id, &revision_id);
        details["ImportAssetsFromLakeFormationTagPolicy"]["CatalogId"] = json!(catalog_id);
        let refused = create_job(&router, LAKE_FORMATION_TYPE, details, None).await;
        assert_eq!(
            refused.status, 400,
            "case {label}: expected 400, got {} body {:?}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error.as_deref(),
            Some("ValidationException"),
            "case {label}: expected ValidationException, got {:?}",
            refused.error
        );
        assert_eq!(
            stored_jobs(&engine),
            0,
            "case {label}: expected a refused CreateJob to persist nothing"
        );
    }
}

/// RULE: a well-formed `JobId` that names no stored job is a 404
/// `ResourceNotFoundException` reporting the job id, while a `JobId` outside the
/// modelled `^[a-zA-Z0-9]{30,40}$` pattern is a 400 `ValidationException` — the
/// request is malformed, not the resource absent.
#[tokio::test]
async fn get_job_answers_404_for_an_unknown_id_and_400_for_a_malformed_one() {
    let router = emulator();

    // Rows differ along HOW the id breaks (or satisfies) the modelled pattern.
    let ids = [
        ("too short", "a".repeat(29)),
        ("at the minimum length", "a".repeat(30)),
        ("at the maximum length", "a".repeat(40)),
        ("too long", "a".repeat(41)),
        (
            "a hyphen is not alphanumeric",
            format!("{}-{}", "a".repeat(16), "b".repeat(15)),
        ),
    ];

    for (label, id) in ids {
        let answer = call(&router, "GET", &format!("/v1/jobs/{id}"), None).await;
        if is_modelled_id(&id) {
            assert_eq!(
                answer.status, 404,
                "case {label}: expected 404 for the well-formed but unknown {id:?}, got {} \
                 body {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.error.as_deref(),
                Some("ResourceNotFoundException"),
                "case {label}: expected ResourceNotFoundException, got {:?}",
                answer.error
            );
            assert_eq!(
                answer.member("ResourceId").as_str(),
                Some(id.as_str()),
                "case {label}: expected the requested JobId reported, got {:?}",
                answer.member("ResourceId")
            );
            assert_eq!(
                answer.member("ResourceType").as_str(),
                Some("JOB"),
                "case {label}: expected ResourceType=JOB, got {:?}",
                answer.member("ResourceType")
            );
        } else {
            assert_eq!(
                answer.status, 400,
                "case {label}: expected 400 for {id:?}, got {} body {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.error.as_deref(),
                Some("ValidationException"),
                "case {label}: expected ValidationException for {id:?}, got {:?}",
                answer.error
            );
        }
    }
}

/// RULE: `GetJob` reports, so reading a job neither changes it nor changes what a
/// later reader sees — the same job read twice answers the same bytes.
#[tokio::test]
async fn reading_a_job_changes_nothing() {
    let (router, engine) = harness();
    let (data_set_id, revision_id) = data_set_with_revision(&router, "stable-reads").await;

    for case in job_cases(&data_set_id, &revision_id) {
        let label = case.job_type;
        align_data_set_for_job(&engine, &data_set_id, case.job_type);
        let created = create_job(
            &router,
            case.job_type,
            json!({ case.member: case.detail }),
            None,
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {label}: expected 201 from CreateJob, got {} body {:?}",
            created.status, created.body
        );
        let id = created.string("Id");
        let before = stored_jobs(&engine);
        let first = call(&router, "GET", &format!("/v1/jobs/{id}"), None).await;
        let second = call(&router, "GET", &format!("/v1/jobs/{id}"), None).await;
        assert_eq!(
            first.body, second.body,
            "case {label}: expected two reads of one job to answer the same, got {:?} then {:?}",
            first.body, second.body
        );
        assert_eq!(
            stored_jobs(&engine),
            before,
            "case {label}: expected GetJob to persist nothing"
        );
    }
}

/// The jobs one `ListJobs` answer reports, as `(Id, State)` in the order it reported
/// them, with the page's `NextToken`.
async fn list_jobs(router: &MultiServiceRouter, query: &str) -> (Vec<(String, String)>, Option<String>) {
    let answer = call(router, "GET", &format!("/v1/jobs{query}"), None).await;
    assert_eq!(
        answer.status, 200,
        "case ListJobs{query}: expected 200, got {} body {:?}",
        answer.status, answer.body
    );
    let reported = answer
        .member("Jobs")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            (
                entry["Id"].as_str().unwrap_or_default().to_string(),
                entry["State"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    (
        reported,
        answer
            .member("NextToken")
            .as_str()
            .map(ToString::to_string),
    )
}

/// RULE: `ListJobs` reports the stored jobs, newest first (the model documents it as
/// "sorted by CreatedAt in descending order"), narrowed to the jobs whose details name
/// the data set and the revision the request filters on, and bounded by the page size
/// the request asks for, with a `NextToken` that resumes the walk exactly where the page
/// ended.
#[tokio::test]
async fn list_jobs_pages_the_stored_jobs_newest_first() {
    let (router, engine) = harness();
    let (data_set_id, revision_id) = data_set_with_revision(&router, "listed-jobs").await;
    let (other_data_set, other_revision) = data_set_with_revision(&router, "other-jobs").await;

    // An empty store reports an empty list rather than an absent member: the model's
    // `Jobs` is a list, and nothing has been created yet.
    let (empty, token) = list_jobs(&router, "").await;
    assert!(
        empty.is_empty() && token.is_none(),
        "case an empty store: expected no job and no NextToken, got {empty:?} and {token:?}"
    );

    // Rows differ along the job type and along which data set and revision the job's
    // details name, so the filters below are asserted over a collection holding both.
    let mut here: Vec<String> = Vec::new();
    let mut elsewhere: Vec<String> = Vec::new();
    for case in job_cases(&data_set_id, &revision_id) {
        align_data_set_for_job(&engine, &data_set_id, case.job_type);
        let created = create_job(
            &router,
            case.job_type,
            json!({ case.member: case.detail }),
            None,
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {}: expected 201 from CreateJob, got {} body {:?}",
            case.job_type, created.status, created.body
        );
        here.push(created.string("Id"));
    }
    for case in job_cases(&other_data_set, &other_revision) {
        align_data_set_for_job(&engine, &other_data_set, case.job_type);
        let created = create_job(
            &router,
            case.job_type,
            json!({ case.member: case.detail }),
            None,
        )
        .await;
        elsewhere.push(created.string("Id"));
    }

    // Newest first, over every job in the store.
    let mut newest_first: Vec<String> = here.iter().chain(&elsewhere).cloned().collect();
    newest_first.reverse();
    let (listed, token) = list_jobs(&router, "").await;
    assert_eq!(
        listed.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>(),
        newest_first,
        "case every stored job: expected creation order reversed, got {listed:?}"
    );
    assert!(
        token.is_none(),
        "case a page that exhausted the collection: expected no NextToken, got {token:?}"
    );
    assert!(
        listed.iter().all(|(_, state)| state == "WAITING"),
        "case every stored job: expected each to be WAITING, got {listed:?}"
    );

    // The filters: each selects exactly the jobs whose details name it, and one naming
    // nothing this emulator holds selects nothing rather than refusing the listing.
    let mut here_newest_first = here.clone();
    here_newest_first.reverse();
    for (case, query, expected) in [
        (
            "the data set the first batch names",
            format!("?dataSetId={data_set_id}"),
            here_newest_first.clone(),
        ),
        (
            "that data set and its revision",
            format!("?dataSetId={data_set_id}&revisionId={revision_id}"),
            here_newest_first.clone(),
        ),
        (
            "a revision of the other data set",
            format!("?revisionId={other_revision}"),
            elsewhere.iter().rev().cloned().collect::<Vec<_>>(),
        ),
        (
            "a data set this emulator does not hold",
            format!("?dataSetId={ABSENT_ID}"),
            Vec::new(),
        ),
        (
            "a data set paired with another data set's revision",
            format!("?dataSetId={data_set_id}&revisionId={other_revision}"),
            Vec::new(),
        ),
    ] {
        let (listed, _) = list_jobs(&router, &query).await;
        assert_eq!(
            listed.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>(),
            expected,
            "case filtering on {case}: expected {expected:?}, got {listed:?}"
        );
    }

    // Paging: rows differ along the page size asked for, and the pages together are the
    // whole collection, in the same order, each job once.
    for size in [1_usize, 3, newest_first.len()] {
        let mut walked: Vec<String> = Vec::new();
        let mut query = format!("?maxResults={size}");
        loop {
            let (page, token) = list_jobs(&router, &query).await;
            assert!(
                page.len() <= size,
                "case maxResults={size}: expected at most {size} entries, got {page:?}"
            );
            walked.extend(page.iter().map(|(id, _)| id.clone()));
            match token {
                Some(token) => query = format!("?maxResults={size}&nextToken={token}"),
                None => break,
            }
        }
        assert_eq!(
            walked, newest_first,
            "case maxResults={size}: expected the whole collection in order, got {walked:?}"
        );
    }

    // A token this caller was never issued is refused as a 400 rather than served as a
    // page.
    let refused = call(&router, "GET", "/v1/jobs?nextToken=not-a-token", None).await;
    assert_eq!(
        refused.status, 400,
        "case a token this service never issued: expected 400, got {} body {:?}",
        refused.status, refused.body
    );
}

/// RULE: `ListJobs` reports, so listing jobs neither changes them nor changes what a
/// later reader sees — and it reports the same `State` for a job as `GetJob` does.
#[tokio::test]
async fn listing_jobs_changes_nothing() {
    let (router, engine) = harness();
    let (data_set_id, revision_id) = data_set_with_revision(&router, "stable-listings").await;
    for case in job_cases(&data_set_id, &revision_id) {
        align_data_set_for_job(&engine, &data_set_id, case.job_type);
        let created = create_job(
            &router,
            case.job_type,
            json!({ case.member: case.detail }),
            None,
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {}: expected 201 from CreateJob, got {} body {:?}",
            case.job_type, created.status, created.body
        );
    }

    let before = stored_jobs(&engine);
    let first = call(&router, "GET", "/v1/jobs", None).await;
    let second = call(&router, "GET", "/v1/jobs", None).await;
    assert_eq!(
        first.body, second.body,
        "case two listings: expected the same answer twice, got {:?} then {:?}",
        first.body, second.body
    );
    assert_eq!(
        stored_jobs(&engine),
        before,
        "case the store after two listings: expected ListJobs to persist nothing"
    );

    for (id, state) in list_jobs(&router, "").await.0 {
        let read = call(&router, "GET", &format!("/v1/jobs/{id}"), None).await;
        assert_eq!(
            read.string("State"),
            state,
            "case job {id}: expected ListJobs and GetJob to report one State, got {:?}",
            read.member("State")
        );
    }
}

// ---------------------------------------------------------------------------
// The semantics of an S3 export's own details: the encryption it writes under, the
// objects its destinations name, and the data set a job type can work on at all. Each
// is refused before anything is recorded.
// ---------------------------------------------------------------------------

/// The whole refusal sentence for an export encryption that names `aws:kms` and no key.
/// Stated here independently of the crate's own constants, so a change to the wording
/// shows up as a failure of this suite.
const KMS_KEY_ARN_REQUIRED: &str =
    "The following parameter(s) are not valid: \"KmsKeyArn\" is required.";

/// The whole refusal sentence for a request carrying a parameter it may not carry here
/// — an export encryption that names a key its type does not take.
const UNSUPPORTED_PARAMETERS: &str =
    "The following parameter(s) are not valid: Unsupported request parameter(s) were found.";

/// The whole refusal sentence for an export whose destinations name one Amazon S3
/// object for two different assets.
const COLLIDING_DESTINATIONS: &str =
    "The request was rejected because it attempted to export distinct assets to the same \
     target Amazon S3 object. When no key is specified in the request, Asset name is used \
     as the default target key.";

/// A well-formed AWS KMS key ARN, as an export's `KmsKeyArn` carries one.
fn kms_key_arn() -> String {
    format!("arn:aws:kms:{REGION}:{ACCOUNT}:key/12345678-1234-1234-1234-123456789012")
}

/// One `Encryption` an export's details may carry, and what the service answers it
/// with.
struct EncryptionCase {
    case: &'static str,
    /// The `Encryption` member as sent, or `None` for a request that carries none.
    encryption: Option<Value>,
    /// The whole refusal `Message`, or `None` when the configuration is admitted.
    refused_with: Option<&'static str>,
}

/// Every combination of the model's `ServerSideEncryptionTypes` values with the
/// presence of the key `KmsKeyArn` names, plus the request that carries no encryption
/// at all.
///
/// Source: `smithy_query(query="shape", shape="ServerSideEncryptionTypes")` ->
/// `["aws:kms", "AES256"]`, with `KmsKeyArn` documented "required if you choose aws:kms
/// as an encryption type" (`smithy_query(query="doc",
/// shape="ExportServerSideEncryption", member="KmsKeyArn")`).
fn encryption_cases() -> Vec<EncryptionCase> {
    vec![
        EncryptionCase {
            case: "no Encryption at all",
            encryption: None,
            refused_with: None,
        },
        EncryptionCase {
            case: "aws:kms with the key it requires",
            encryption: Some(json!({ "Type": "aws:kms", "KmsKeyArn": kms_key_arn() })),
            refused_with: None,
        },
        EncryptionCase {
            case: "aws:kms with no key",
            encryption: Some(json!({ "Type": "aws:kms" })),
            refused_with: Some(KMS_KEY_ARN_REQUIRED),
        },
        EncryptionCase {
            case: "AES256 with no key",
            encryption: Some(json!({ "Type": "AES256" })),
            refused_with: None,
        },
        EncryptionCase {
            case: "AES256 with a key it does not take",
            encryption: Some(json!({ "Type": "AES256", "KmsKeyArn": kms_key_arn() })),
            refused_with: Some(UNSUPPORTED_PARAMETERS),
        },
    ]
}

/// RULE: an export's `Encryption` is admitted only where its `Type` and its `KmsKeyArn`
/// agree — the key is required for the type that encrypts with a caller's AWS KMS key
/// and is not admitted for any other type — and an encryption that does not agree is
/// refused with the modelled 400 `ValidationException`, recording no job. Holds for
/// every detail member that carries that shape.
#[tokio::test]
async fn export_encryption_is_refused_unless_its_type_and_key_agree() {
    let (router, engine) = harness();
    let (data_set_id, revision_id) = data_set_with_revision(&router, "export-encryption").await;

    // Rows differ along the encryption itself and along WHICH export carries it: the
    // one whose details name assets, and the one whose details name whole revisions.
    for job_type in ["EXPORT_ASSETS_TO_S3", "EXPORT_REVISIONS_TO_S3"] {
        align_data_set_for_job(&engine, &data_set_id, job_type);
        for row in encryption_cases() {
            let case = format!("{job_type} with {}", row.case);
            let mut detail = match job_type {
                "EXPORT_ASSETS_TO_S3" => json!({
                    "AssetDestinations": [
                        { "AssetId": ASSET_ID, "Bucket": "destination-bucket", "Key": "out.csv" },
                    ],
                    "DataSetId": data_set_id,
                    "RevisionId": revision_id,
                }),
                _ => json!({
                    "DataSetId": data_set_id,
                    "RevisionDestinations": [
                        { "Bucket": "destination-bucket", "RevisionId": revision_id },
                    ],
                }),
            };
            if let Some(encryption) = row.encryption.clone() {
                detail["Encryption"] = encryption;
            }
            let member = match job_type {
                "EXPORT_ASSETS_TO_S3" => "ExportAssetsToS3",
                _ => "ExportRevisionsToS3",
            };

            let before = stored_jobs(&engine);
            let answer = create_job(&router, job_type, json!({ member: detail }), None).await;
            match row.refused_with {
                Some(expected) => {
                    assert_eq!(
                        answer.status, 400,
                        "case {case}: expected 400, got {} body {:?}",
                        answer.status, answer.body
                    );
                    assert_eq!(
                        answer.error.as_deref(),
                        Some("ValidationException"),
                        "case {case}: expected ValidationException, got {:?}",
                        answer.error
                    );
                    assert_eq!(
                        answer.string("Message"),
                        expected,
                        "case {case}: expected the refusal sentence {expected:?}, got {:?}",
                        answer.member("Message")
                    );
                    assert_eq!(
                        stored_jobs(&engine),
                        before,
                        "case {case}: expected a refused CreateJob to record no job"
                    );
                }
                None => {
                    assert_eq!(
                        answer.status, 201,
                        "case {case}: expected 201, got {} body {:?}",
                        answer.status, answer.body
                    );
                    assert_eq!(
                        answer.member("Details")[member].get("Encryption"),
                        row.encryption.as_ref(),
                        "case {case}: expected the admitted Encryption reported back"
                    );
                }
            }
        }
    }
}

/// Put one asset per entry of `names` into the revision, as the import that created it
/// would have, and hand back their freshly minted identifiers in that order.
///
/// An asset is only ever created by a job that runs, so a test about what an export's
/// destinations RESOLVE to writes the assets it exports through the shared engine, the
/// way `revision_finalization.rs` does.
fn place_assets(
    engine: &Arc<engine::InMemoryEngine>,
    data_set_id: &str,
    revision_id: &str,
    names: &[&str],
) -> Vec<String> {
    let state = dataexchange::state::service_state(&**engine).expect("the dataexchange store");
    let mut store = state.lock();
    let data_set = store
        .data_sets
        .get_mut(data_set_id)
        .expect("the data set the test just created");
    let asset_type = data_set.asset_type.clone();
    let imported_at = dataexchange::state::now();
    let revision = data_set
        .revisions
        .get_mut(revision_id)
        .expect("the revision the test just created");
    names
        .iter()
        .map(|name| {
            let asset_id = dataexchange::state::mint_id();
            revision.assets.push(dataexchange::state::Asset {
                arn: dataexchange::state::asset_arn(REGION, data_set_id, revision_id, &asset_id),
                id: asset_id.clone(),
                name: (*name).to_string(),
                asset_type: asset_type.clone(),
                content: Vec::new(),
                content_type: None,
                api: None,
                s3_data_access: None,
                redshift_data_share: None,
                created_at: imported_at,
                updated_at: imported_at,
            });
            asset_id
        })
        .collect()
}

/// RULE: an export writes one Amazon S3 object per asset it names — the object its
/// destination's `Bucket` and `Key` name, and, where it names no key, the one its
/// asset's own `Name` names — so an export whose destinations resolve two DIFFERENT
/// assets to one object is refused with the modelled 400 `ValidationException` and
/// records no job.
#[tokio::test]
async fn an_export_of_distinct_assets_to_one_object_is_refused() {
    let (router, engine) = harness();
    let (data_set_id, revision_id) = data_set_with_revision(&router, "colliding-exports").await;
    let assets = place_assets(
        &engine,
        &data_set_id,
        &revision_id,
        &["stores.csv", "orders.csv"],
    );
    let (first, second) = (assets[0].as_str(), assets[1].as_str());

    // Rows span what the rule generalises over: which part of the target two
    // destinations share, whether the key is written out or defaulted from the asset's
    // name, whether the assets are distinct at all, and how many destinations there are.
    let rows: Vec<(&str, Value, bool)> = vec![
        (
            "two assets under one written key",
            json!([
                { "AssetId": first, "Bucket": "b", "Key": "combined/out.csv" },
                { "AssetId": second, "Bucket": "b", "Key": "combined/out.csv" },
            ]),
            true,
        ),
        (
            "two assets under one key, in different buckets",
            json!([
                { "AssetId": first, "Bucket": "b", "Key": "combined/out.csv" },
                { "AssetId": second, "Bucket": "other", "Key": "combined/out.csv" },
            ]),
            false,
        ),
        (
            "two assets under no key, so each under its own name",
            json!([
                { "AssetId": first, "Bucket": "b" },
                { "AssetId": second, "Bucket": "b" },
            ]),
            false,
        ),
        (
            "one asset's written key is the other's default",
            json!([
                { "AssetId": first, "Bucket": "b", "Key": "orders.csv" },
                { "AssetId": second, "Bucket": "b" },
            ]),
            true,
        ),
        (
            "one asset named twice for one object",
            json!([
                { "AssetId": first, "Bucket": "b", "Key": "combined/out.csv" },
                { "AssetId": first, "Bucket": "b", "Key": "combined/out.csv" },
            ]),
            false,
        ),
        (
            "three destinations of which two collide",
            json!([
                { "AssetId": first, "Bucket": "b", "Key": "one.csv" },
                { "AssetId": second, "Bucket": "b", "Key": "two.csv" },
                { "AssetId": first, "Bucket": "b", "Key": "two.csv" },
            ]),
            true,
        ),
    ];

    for (case, destinations, refused) in rows {
        let before = stored_jobs(&engine);
        let answer = create_job(
            &router,
            "EXPORT_ASSETS_TO_S3",
            json!({ "ExportAssetsToS3": {
                "AssetDestinations": destinations,
                "DataSetId": data_set_id,
                "RevisionId": revision_id,
            }}),
            None,
        )
        .await;
        if refused {
            assert_eq!(
                answer.status, 400,
                "case {case}: expected 400, got {} body {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.error.as_deref(),
                Some("ValidationException"),
                "case {case}: expected ValidationException, got {:?}",
                answer.error
            );
            assert_eq!(
                answer.string("Message"),
                COLLIDING_DESTINATIONS,
                "case {case}: expected the colliding-destination sentence, got {:?}",
                answer.member("Message")
            );
            assert_eq!(
                stored_jobs(&engine),
                before,
                "case {case}: expected a refused CreateJob to record no job"
            );
        } else {
            assert_eq!(
                answer.status, 201,
                "case {case}: expected 201, got {} body {:?}",
                answer.status, answer.body
            );
            assert_eq!(
                stored_jobs(&engine),
                before + 1,
                "case {case}: expected the admitted export to be recorded"
            );
        }
    }
}

/// RULE: a job whose `Type` can only do its work on one side of a data set is admitted
/// only for a data set whose `Origin` is that side — taking whole revisions out to
/// Amazon S3 is what a subscriber does with a data set shared with it — and a job the
/// stored `Origin` cannot support is refused with the modelled 400
/// `ValidationException` naming that `Type` and that `Origin`, recording no job.
#[tokio::test]
async fn a_revision_export_is_admitted_only_for_an_entitled_data_set() {
    let (router, engine) = harness();
    let (data_set_id, revision_id) = data_set_with_revision(&router, "origin-compatibility").await;

    // Rows: every `Type` a request can carry against BOTH values the model's `Origin`
    // admits (`smithy_query(query="shape", shape="Origin")`), so the refusal is shown
    // to be keyed to the pair rather than to the job type or the origin alone.
    for origin in ["OWNED", "ENTITLED"] {
        for case in job_cases(&data_set_id, &revision_id) {
            let label = format!("{} against an {origin} data set", case.job_type);
            set_data_set_origin(&engine, &data_set_id, origin);
            // The other property of the data set a job type is keyed to is held at the
            // one this type works on, so each row varies only in `Origin`.
            set_data_set_asset_type(&engine, &data_set_id, required_asset_type(case.job_type));
            let before = stored_jobs(&engine);
            let answer = create_job(
                &router,
                case.job_type,
                json!({ case.member: case.detail }),
                None,
            )
            .await;
            let incompatible = case.job_type == "EXPORT_REVISIONS_TO_S3" && origin == "OWNED";
            if incompatible {
                assert_eq!(
                    answer.status, 400,
                    "case {label}: expected 400, got {} body {:?}",
                    answer.status, answer.body
                );
                assert_eq!(
                    answer.error.as_deref(),
                    Some("ValidationException"),
                    "case {label}: expected ValidationException, got {:?}",
                    answer.error
                );
                assert_eq!(
                    answer.string("Message"),
                    format!(
                        "Cannot start the requested Job. Jobs with Type {} are not compatible \
                         with Data Sets where the value for Origin is {origin}.",
                        case.job_type
                    ),
                    "case {label}: expected the incompatibility sentence, got {:?}",
                    answer.member("Message")
                );
                assert_eq!(
                    stored_jobs(&engine),
                    before,
                    "case {label}: expected a refused CreateJob to record no job"
                );
            } else {
                assert_eq!(
                    answer.status, 201,
                    "case {label}: expected 201, got {} body {:?}",
                    answer.status, answer.body
                );
                assert_eq!(
                    stored_jobs(&engine),
                    before + 1,
                    "case {label}: expected the admitted job to be recorded"
                );
            }
        }
    }
}

/// Every `AssetType` the model admits, IN THE ORDER THE MODEL DECLARES THEM
/// (`smithy_query(query="shape", shape="AssetType")`). The generated
/// `crate::ops::types::ASSET_TYPE_VALUES` is the same set, sorted, which
/// `every_asset_type_the_model_admits_is_a_row_here` pins this list against.
const ASSET_TYPES_IN_MODEL_ORDER: &[&str] = &[
    "S3_SNAPSHOT",
    "REDSHIFT_DATA_SHARE",
    "API_GATEWAY_API",
    "S3_DATA_ACCESS",
    "LAKE_FORMATION_DATA_PERMISSION",
];

/// RULE: this suite's `AssetType` catalog is the model's own, so the rows below span
/// every kind of data set a job can be pointed at.
#[test]
fn every_asset_type_the_model_admits_is_a_row_here() {
    let generated = dataexchange::ops::types::ASSET_TYPE_VALUES;
    assert_eq!(
        ASSET_TYPES_IN_MODEL_ORDER.len(),
        generated.len(),
        "case AssetType catalog: this suite lists {} values but the model has {}: \
         {generated:?}",
        ASSET_TYPES_IN_MODEL_ORDER.len(),
        generated.len()
    );
    for asset_type in ASSET_TYPES_IN_MODEL_ORDER {
        assert!(
            generated.contains(asset_type),
            "case {asset_type}: expected a value of the model's AssetType, which holds \
             {generated:?}"
        );
    }
}

/// RULE: this suite's Type -> AssetType pairing covers every `Type` the model admits, so
/// a job type the model gains later cannot be assumed to work on some default kind of data
/// set — here or at any `align_data_set_for_job` call site.
#[test]
fn every_job_type_the_model_admits_is_paired_here() {
    let generated = dataexchange::ops::types::TYPE_VALUES;
    assert_eq!(
        REQUIRED_ASSET_TYPE_BY_JOB_TYPE.len(),
        generated.len(),
        "case Type catalog: this suite pairs {} job types but the model has {}: {generated:?}",
        REQUIRED_ASSET_TYPE_BY_JOB_TYPE.len(),
        generated.len()
    );
    for job_type in generated {
        let paired = required_asset_type(job_type);
        assert!(
            dataexchange::ops::types::ASSET_TYPE_VALUES.contains(&paired),
            "case {job_type}: expected the paired {paired:?} to be a value of the model's \
             AssetType"
        );
    }
}

/// RULE: a job's `Type` does its work on assets of ONE kind, and a data set's
/// `AssetType` is the kind of asset its revisions hold, so `CreateJob` is admitted only
/// for a data set of the kind the requested `Type` works on; pointed at a data set of any
/// other kind it is refused with the modelled 400 `ValidationException` naming the stored
/// asset type, the requested job type and the one that type requires, and records no job —
/// so a later `ListJobs` on that revision reports only the admitted ones.
#[tokio::test]
async fn a_job_is_admitted_only_for_a_data_set_of_the_asset_type_it_works_on() {
    let (router, engine) = harness();
    let (data_set_id, revision_id) =
        data_set_with_revision(&router, "asset-type-compatibility").await;

    // Rows: every `Type` a request can carry against EVERY value the model's `AssetType`
    // admits, so the refusal is shown to be keyed to the pair rather than to the job type
    // or the asset type alone.
    let mut admitted: Vec<String> = Vec::new();
    for asset_type in ASSET_TYPES_IN_MODEL_ORDER {
        for case in job_cases(&data_set_id, &revision_id) {
            let label = format!("{} against a {asset_type} data set", case.job_type);
            // The data set's `Origin` is held at the one this job type needs, so each row
            // varies only in `AssetType`.
            align_data_set_for_job(&engine, &data_set_id, case.job_type);
            set_data_set_asset_type(&engine, &data_set_id, asset_type);
            let before = stored_jobs(&engine);
            let answer = create_job(
                &router,
                case.job_type,
                json!({ case.member: case.detail }),
                None,
            )
            .await;
            let required = required_asset_type(case.job_type);
            if *asset_type == required {
                assert_eq!(
                    answer.status, 201,
                    "case {label}: expected 201, got {} body {:?}",
                    answer.status, answer.body
                );
                assert_eq!(
                    stored_jobs(&engine),
                    before + 1,
                    "case {label}: expected the admitted job to be recorded"
                );
                admitted.push(answer.string("Id"));
            } else {
                assert_eq!(
                    answer.status, 400,
                    "case {label}: expected 400, got {} body {:?}",
                    answer.status, answer.body
                );
                assert_eq!(
                    answer.error.as_deref(),
                    Some("ValidationException"),
                    "case {label}: expected ValidationException, got {:?}",
                    answer.error
                );
                assert_eq!(
                    answer.string("Message"),
                    format!(
                        "Cannot create job with incompatible asset type. The given data set's \
                         asset type: {asset_type} does not match the required asset type for a \
                         {} job: {required}.",
                        case.job_type
                    ),
                    "case {label}: expected the incompatibility sentence, got {:?}",
                    answer.member("Message")
                );
                assert_eq!(
                    stored_jobs(&engine),
                    before,
                    "case {label}: expected a refused CreateJob to record no job"
                );
            }
        }
    }

    // Exactly the admitted jobs reached the revision: a refusal left nothing behind for a
    // reader to find.
    let (listed, _) = list_jobs(
        &router,
        &format!("?dataSetId={data_set_id}&revisionId={revision_id}"),
    )
    .await;
    let mut expected: Vec<String> = admitted.clone();
    expected.reverse();
    assert_eq!(
        listed.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>(),
        expected,
        "case the revision's jobs: expected only the admitted jobs, newest first, got \
         {listed:?}"
    );
}
