// SPDX-License-Identifier: CC0-1.0

//! `ListTagsForResource`, end to end over HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` with a signed
//! restJson1 request — so what is asserted is what a QuickSight SDK client would see:
//! the route, the status, and a body the handler computed from the shared store.
//!
//! The rule under test: the tag read reports the tag list the addressed resource holds —
//! the very list its own create persisted, in the order the create carried it — and the
//! resource is selected by the ARN alone, because the operation takes no `AwsAccountId`
//! label. So the table below spans the kinds of resource this store persists tags for and
//! the tag lists a create may carry (none, one, several, the longest key and value the
//! model admits), rather than re-running one recorded ARN; the ARN a case reads is the one
//! the create itself reported, never a string this file assembles.
//!
//! The refusal half of the rule is the other two suites: an ARN of this service that
//! addresses no resource this store holds — an id nothing created, another account's,
//! another Region's, or a kind this store holds none of — is a miss named by that very
//! ARN, while a value that is no ARN of this service at all is a bad parameter instead.

use percent_encoding::{utf8_percent_encode, AsciiSet, CONTROLS};
use serde_json::{json, Value};

use super::data_source_data_set_lifecycle::Harness;
use super::namespace_lifecycle::create_namespace_in;
use super::user_lifecycle::{register_user, sign_up_for_quicksight_identities};

/// The account every case uses unless it is about account keying.
const ACCOUNT: &str = "000000000000";
/// A second, unrelated 12-digit account id, for the rows about account keying.
const OTHER_ACCOUNT: &str = "210987654321";
/// The region the harness signs for; it is the region in every ARN below.
const REGION: &str = "us-west-2";
/// A second region, for the row that reads a held resource's ARN with another Region in
/// it.
const OTHER_REGION: &str = "eu-central-1";
/// The namespace every account already has, and the one a user row registers in.
const DEFAULT_NAMESPACE: &str = "default";

/// The longest `TagKey` the model admits.
/// Source: smithy_query(query="shape", shape="Tag") — `Key` is len 1..128.
const MAX_TAG_KEY_LEN: usize = 128;
/// The longest `TagValue` the model admits.
/// Source: smithy_query(query="shape", shape="Tag") — `Value` is len 1..256.
const MAX_TAG_VALUE_LEN: usize = 256;

/// The bytes a `ResourceArn` is percent-encoded over when it goes into the URI path label
/// `ListTagsForResource` addresses (`/resources/{ResourceArn}/tags`).
///
/// An ARN carries `/` inside its resource portion, and the label is one path segment, so
/// the separators a URI reads structurally are escaped — which is what an AWS SDK client
/// sends for a label too.
const RESOURCE_ARN_LABEL: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'%')
    .add(b'/')
    .add(b'?')
    .add(b'#')
    .add(b'+')
    .add(b':');

/// `ListTagsForResource`: `GET /resources/{ResourceArn}/tags`.
/// Source: smithy_query(query="operation", operation="ListTagsForResource").
async fn list_tags(harness: &Harness, resource_arn: &str) -> (u16, Value) {
    list_tags_in_region(harness, REGION, resource_arn).await
}

/// [`list_tags`], signed for `region`: the resource an ARN addresses is the one the ARN
/// itself names, so a case can show the signed region does not pick it.
async fn list_tags_in_region(harness: &Harness, region: &str, resource_arn: &str) -> (u16, Value) {
    harness
        .call_in_region(
            region,
            "GET",
            &format!(
                "/resources/{}/tags",
                utf8_percent_encode(resource_arn, RESOURCE_ARN_LABEL)
            ),
            None,
        )
        .await
}

/// Which kind of resource a row creates. Each kind is one of the kinds this store
/// persists a create's `Tags` on, and each is addressed by its own ARN segment.
#[derive(Debug, Clone, Copy)]
enum Kind {
    DataSource,
    DataSet,
    Theme,
    Folder,
    Topic,
    Namespace,
    User,
}

/// One row of the create-then-read-the-tags table.
struct Row {
    /// The case label every assertion names.
    case: &'static str,
    kind: Kind,
    /// The `Tags` the create submits, exactly as the request carries them; `None` for a
    /// create that submits none.
    tags: Option<Value>,
}

/// The rows: every kind whose create persists tags, crossed with the tag lists a create
/// may carry — so what varies is the kind, the number of tags and the size of a tag,
/// rather than the name of the resource.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "data-source-with-one-tag",
            kind: Kind::DataSource,
            tags: Some(json!([{ "Key": "team", "Value": "analytics" }])),
        },
        Row {
            // Several tags, so the read has an order to preserve.
            case: "data-set-with-three-tags",
            kind: Kind::DataSet,
            tags: Some(json!([
                { "Key": "team", "Value": "finance" },
                { "Key": "cost-centre", "Value": "4711" },
                { "Key": "env", "Value": "prod" },
            ])),
        },
        Row {
            // A value with the spaces and punctuation `TagValue` admits.
            case: "theme-with-a-punctuated-value",
            kind: Kind::Theme,
            tags: Some(json!([{ "Key": "owner", "Value": "Jane Doe (ops), +1" }])),
        },
        Row {
            // A create that carries no tags: the resource exists and holds none.
            case: "folder-with-no-tags",
            kind: Kind::Folder,
            tags: None,
        },
        Row {
            // The published bounds of a tag: the longest key and the longest value.
            case: "topic-with-the-longest-key-and-value",
            kind: Kind::Topic,
            tags: Some(json!([{
                "Key": "k".repeat(MAX_TAG_KEY_LEN),
                "Value": "v".repeat(MAX_TAG_VALUE_LEN),
            }])),
        },
        Row {
            case: "namespace-with-two-tags",
            kind: Kind::Namespace,
            tags: Some(json!([
                { "Key": "team", "Value": "sales" },
                { "Key": "tier", "Value": "gold" },
            ])),
        },
        Row {
            case: "user-with-one-tag",
            kind: Kind::User,
            tags: Some(json!([{ "Key": "role", "Value": "analyst" }])),
        },
        Row {
            // A user registered with no tags, so the no-tags half of the rule holds for
            // an identity as well as for an asset.
            case: "user-with-no-tags",
            kind: Kind::User,
            tags: None,
        },
    ]
}

/// Add `Tags` to `body` when the row carries them, leaving the member out otherwise.
fn with_tags(mut body: Value, tags: Option<&Value>) -> Value {
    if let Some(tags) = tags {
        body["Tags"] = tags.clone();
    }
    body
}

/// The ARN a response reports at `pointer`, or a panic naming the case.
fn reported_arn(case: &str, body: &Value, pointer: &str) -> String {
    body.pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: the create reported no ARN at {pointer}: {body}"))
        .to_string()
}

/// Create the resource `row` describes under [`ACCOUNT`], and answer the ARN its own
/// create reported — the address every later assertion reads it by.
async fn create_resource(harness: &Harness, row: &Row, index: usize) -> String {
    let case = row.case;
    let id = format!("tagged-{index}");
    let tags = row.tags.as_ref();
    match row.kind {
        Kind::DataSource => {
            let (status, body) = harness
                .call(
                    "POST",
                    &format!("/accounts/{ACCOUNT}/data-sources"),
                    Some(with_tags(
                        json!({
                            "DataSourceId": id,
                            "Name": "a tagged source",
                            "Type": "ATHENA",
                        }),
                        tags,
                    )),
                )
                .await;
            assert_eq!(
                status, 202,
                "case {case:?}: the data-source create expected 202, got {status} with {body}"
            );
            reported_arn(case, &body, "/Arn")
        }
        Kind::DataSet => {
            let source_arn = create_data_source(harness, case, &format!("src-{id}")).await;
            let (status, body) = harness
                .call(
                    "POST",
                    &format!("/accounts/{ACCOUNT}/data-sets"),
                    Some(with_tags(
                        json!({
                            "DataSetId": id,
                            "Name": "a tagged set",
                            "ImportMode": "DIRECT_QUERY",
                            "PhysicalTableMap": relational_table_map(&source_arn),
                        }),
                        tags,
                    )),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the data-set create expected 200, got {status} with {body}"
            );
            reported_arn(case, &body, "/Arn")
        }
        Kind::Theme => {
            let (status, body) = harness
                .call(
                    "POST",
                    &format!("/accounts/{ACCOUNT}/themes/{id}"),
                    Some(with_tags(
                        json!({
                            "Name": "A tagged theme",
                            "BaseThemeId": "MIDNIGHT",
                            "Configuration": {},
                        }),
                        tags,
                    )),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the theme create expected 200, got {status} with {body}"
            );
            reported_arn(case, &body, "/Arn")
        }
        Kind::Folder => {
            let (status, body) = harness
                .call(
                    "POST",
                    &format!("/accounts/{ACCOUNT}/folders/{id}"),
                    Some(with_tags(json!({ "Name": "A tagged folder" }), tags)),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the folder create expected 200, got {status} with {body}"
            );
            reported_arn(case, &body, "/Arn")
        }
        Kind::Topic => {
            let (status, body) = harness
                .call(
                    "POST",
                    &format!("/accounts/{ACCOUNT}/topics"),
                    Some(with_tags(
                        json!({ "TopicId": id, "Topic": { "Name": "A tagged topic" } }),
                        tags,
                    )),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the topic create expected 200, got {status} with {body}"
            );
            reported_arn(case, &body, "/Arn")
        }
        Kind::Namespace => {
            let (status, body) = create_namespace_in(
                harness,
                REGION,
                ACCOUNT,
                with_tags(
                    json!({ "Namespace": id, "IdentityStore": "QUICKSIGHT" }),
                    tags,
                ),
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: the namespace create expected 200, got {status} with {body}"
            );
            reported_arn(case, &body, "/Arn")
        }
        Kind::User => {
            let (status, body) = register_user(
                harness,
                ACCOUNT,
                DEFAULT_NAMESPACE,
                with_tags(
                    json!({
                        "IdentityType": "QUICKSIGHT",
                        "Email": "analyst@example.com",
                        "UserRole": "READER",
                        "UserName": id,
                    }),
                    tags,
                ),
            )
            .await;
            assert_eq!(
                status, 201,
                "case {case:?}: the user registration expected 201, got {status} with {body}"
            );
            reported_arn(case, &body, "/User/Arn")
        }
    }
}

/// Create one `ATHENA` data source under [`ACCOUNT`] and answer its ARN — the data source
/// a tagged data set reads its rows through.
async fn create_data_source(harness: &Harness, case: &str, id: &str) -> String {
    let (status, body) = harness
        .call(
            "POST",
            &format!("/accounts/{ACCOUNT}/data-sources"),
            Some(json!({
                "DataSourceId": id,
                "Name": "a fixture source",
                "Type": "ATHENA",
            })),
        )
        .await;
    assert_eq!(
        status, 202,
        "case {case:?}: the fixture data-source create expected 202, got {status} with {body}"
    );
    reported_arn(case, &body, "/Arn")
}

/// A one-entry `PhysicalTableMap` reading `data_source_arn`, so a row can create the data
/// set whose tags it then reads.
fn relational_table_map(data_source_arn: &str) -> Value {
    json!({
        "orders-table": {
            "RelationalTable": {
                "DataSourceArn": data_source_arn,
                "Schema": "public",
                "Name": "orders",
                "InputColumns": [{ "Name": "order_id", "Type": "INTEGER" }],
            }
        }
    })
}

#[tokio::test]
async fn the_tag_read_reports_the_tags_the_create_persisted_for_every_kind() {
    let harness = Harness::new();
    // The user rows register a user QuickSight manages itself, which needs the account
    // signed up for an identity store of its own; it is done once, because the sign-up
    // is itself a create.
    sign_up_for_quicksight_identities(&harness, ACCOUNT).await;

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let arn = create_resource(&harness, row, index).await;

        let (status, body) = list_tags(&harness, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the tag read of {arn:?} expected 200, got {status} with {body}"
        );
        match &row.tags {
            // The list the create carried, in that order: a tag read reports what the
            // create persisted rather than a set the service re-orders.
            Some(tags) => assert_eq!(
                &body["Tags"], tags,
                "case {case:?}: expected the tags the create submitted {tags}, got {body}"
            ),
            // `TagList` is a list of length 1..200, so a resource holding no tags
            // reports no list at all rather than an empty one.
            None => assert!(
                body.get("Tags").is_none(),
                "case {case:?}: a resource created with no tags reports no Tags member, got {body}"
            ),
        }
        let request_id = body["RequestId"].as_str().unwrap_or_default().to_string();
        assert!(
            !request_id.is_empty(),
            "case {case:?}: the tag read reported no RequestId: {body}"
        );
        // `Status` is `@httpResponseCode`-bound, so it IS the HTTP status asserted above
        // rather than a body member.
        assert_eq!(
            body["Status"],
            Value::Null,
            "case {case:?}: Status is bound to the HTTP status, so it is not a body member: {body}"
        );

        // The read changes nothing a later caller sees: the same ARN answers with the
        // same tags the second time, and the region the request was signed for does not
        // select the resource — the ARN does. The `RequestId` is per call, so it is the
        // one member that differs.
        let (repeat_status, repeat_body) = list_tags(&harness, &arn).await;
        assert_eq!(
            (repeat_status, &repeat_body["Tags"]),
            (status, &body["Tags"]),
            "case {case:?}: a second tag read of {arn:?} must report the same tags, got \
             {repeat_status} with {repeat_body}"
        );
        let (other_region_status, other_region_body) =
            list_tags_in_region(&harness, OTHER_REGION, &arn).await;
        assert_eq!(
            (other_region_status, &other_region_body["Tags"]),
            (status, &body["Tags"]),
            "case {case:?}: the ARN names the resource whichever region the call was \
             signed for, got {other_region_status} with {other_region_body}"
        );
    }
}

#[tokio::test]
async fn the_default_namespace_every_account_has_reports_no_tags() {
    let harness = Harness::new();

    // No create minted this namespace and nothing ever tagged it, so it exists with no
    // tags — which is what separates it from an address this store holds nothing under.
    let arn = format!("arn:aws:quicksight:{REGION}:{ACCOUNT}:namespace/{DEFAULT_NAMESPACE}");
    let (status, body) = list_tags(&harness, &arn).await;
    assert_eq!(
        status, 200,
        "the default namespace expected 200, got {status} with {body}"
    );
    assert!(
        body.get("Tags").is_none(),
        "the default namespace carries no tags, so it reports no Tags member, got {body}"
    );
}

/// One row of the not-found table: the ARN read, and what the refusal has to name.
struct MissRow {
    case: &'static str,
    /// The resource portion of the ARN, after `arn:aws:quicksight:<region>:<account>:`.
    resource: String,
    /// The resource kind the message names.
    kind: &'static str,
    /// The `ExceptionResourceType` the refusal reports, and `None` for a kind the model's
    /// enum has no member for.
    /// Source: smithy_query(query="shape", shape="ExceptionResourceType").
    resource_type: Option<&'static str>,
}

/// The rows: one per kind of ARN a tag call can carry, each addressing something the
/// store holds nothing under — an id nothing created, and the kinds no create of this
/// crate persists.
fn miss_rows() -> Vec<MissRow> {
    vec![
        MissRow {
            case: "data-set-nothing-created",
            resource: "dataset/absent".to_string(),
            kind: "DataSet",
            resource_type: Some("DATA_SET"),
        },
        MissRow {
            case: "data-source-nothing-created",
            resource: "datasource/absent".to_string(),
            kind: "DataSource",
            resource_type: Some("DATA_SOURCE"),
        },
        MissRow {
            case: "dashboard-nothing-created",
            resource: "dashboard/absent".to_string(),
            kind: "Dashboard",
            resource_type: None,
        },
        MissRow {
            case: "theme-nothing-created",
            resource: "theme/absent".to_string(),
            kind: "Theme",
            resource_type: None,
        },
        MissRow {
            case: "folder-nothing-created",
            resource: "folder/absent".to_string(),
            kind: "Folder",
            resource_type: None,
        },
        MissRow {
            case: "topic-nothing-created",
            resource: "topic/absent".to_string(),
            kind: "Topic",
            resource_type: None,
        },
        MissRow {
            case: "namespace-nothing-created",
            resource: "namespace/absent".to_string(),
            kind: "Namespace",
            resource_type: Some("NAMESPACE"),
        },
        MissRow {
            case: "user-nothing-registered",
            resource: format!("user/{DEFAULT_NAMESPACE}/absent"),
            kind: "User",
            resource_type: Some("USER"),
        },
        MissRow {
            // A user is addressed by its namespace AND its name, so an ARN naming only
            // one of them addresses no user: it is read as no kind at all.
            case: "user-without-a-namespace",
            resource: "user/absent".to_string(),
            kind: "Resource",
            resource_type: None,
        },
        MissRow {
            // A kind of QuickSight resource this store holds no record of at all.
            case: "analysis-this-store-holds-none-of",
            resource: "analysis/absent".to_string(),
            kind: "Resource",
            resource_type: None,
        },
        MissRow {
            // A group is a real resource of this service, but nothing tags one, so its
            // ARN addresses no tag collection.
            case: "group-which-carries-no-tags",
            resource: format!("group/{DEFAULT_NAMESPACE}/analysts"),
            kind: "Resource",
            resource_type: None,
        },
        MissRow {
            // A resource portion with no `/` at all names nothing.
            case: "resource-portion-with-no-kind",
            resource: "whatever".to_string(),
            kind: "Resource",
            resource_type: None,
        },
    ]
}

/// Require the tag read of `arn` to refuse with 404, `ResourceNotFoundException`, the
/// message naming `kind` and that very ARN, and `resource_type`.
async fn assert_not_found(
    harness: &Harness,
    case: &str,
    arn: &str,
    kind: &str,
    resource_type: Option<&str>,
) {
    let (status, body) = list_tags(harness, arn).await;
    assert_eq!(
        status, 404,
        "case {case:?}: an ARN addressing no held resource expected 404, got {status} with {body}"
    );
    assert_eq!(
        body["__type"],
        json!("ResourceNotFoundException"),
        "case {case:?}: expected ResourceNotFoundException, got {body}"
    );
    let expected = format!("{kind} {arn} is not found");
    assert_eq!(
        body["Message"],
        json!(expected),
        "case {case:?}: expected Message {expected:?}, got {body}"
    );
    assert_eq!(
        body.get("ResourceType").and_then(Value::as_str),
        resource_type,
        "case {case:?}: expected ResourceType {resource_type:?}, got {body}"
    );
}

#[tokio::test]
async fn an_arn_addressing_no_held_resource_is_a_miss_named_by_that_arn() {
    let harness = Harness::new();

    for row in miss_rows() {
        let arn = format!("arn:aws:quicksight:{REGION}:{ACCOUNT}:{}", row.resource);
        assert_not_found(&harness, row.case, &arn, row.kind, row.resource_type).await;
    }
}

#[tokio::test]
async fn a_held_resource_is_reached_only_through_its_own_account_and_region() {
    let harness = Harness::new();

    // One held data set, tagged, read by the ARN its create reported.
    let source_arn = create_data_source(&harness, "held", "src-held").await;
    let (status, body) = harness
        .call(
            "POST",
            &format!("/accounts/{ACCOUNT}/data-sets"),
            Some(json!({
                "DataSetId": "held",
                "Name": "a held set",
                "ImportMode": "DIRECT_QUERY",
                "PhysicalTableMap": relational_table_map(&source_arn),
                "Tags": [{ "Key": "team", "Value": "analytics" }],
            })),
        )
        .await;
    assert_eq!(
        status, 200,
        "the held data-set create expected 200, got {status} with {body}"
    );
    let held_arn = reported_arn("held", &body, "/Arn");

    let (status, body) = list_tags(&harness, &held_arn).await;
    assert_eq!(
        status, 200,
        "the held data set's tag read expected 200, got {status} with {body}"
    );
    assert_eq!(
        body["Tags"],
        json!([{ "Key": "team", "Value": "analytics" }]),
        "the held data set must report the tags its create persisted, got {body}"
    );

    // The same id under another account, and the same id in another Region: each is a
    // different resource, so each addresses nothing.
    assert_not_found(
        &harness,
        "same-id-another-account",
        &format!("arn:aws:quicksight:{REGION}:{OTHER_ACCOUNT}:dataset/held"),
        "DataSet",
        Some("DATA_SET"),
    )
    .await;
    assert_not_found(
        &harness,
        "same-id-another-region",
        &format!("arn:aws:quicksight:{OTHER_REGION}:{ACCOUNT}:dataset/held"),
        "DataSet",
        Some("DATA_SET"),
    )
    .await;

    // And the held data set is still there afterwards: a refusal reports, it does not
    // disturb the store.
    let (status, body) = list_tags(&harness, &held_arn).await;
    assert_eq!(
        status, 200,
        "the held data set must stay readable after the misses, got {status} with {body}"
    );
    assert_eq!(
        body["Tags"],
        json!([{ "Key": "team", "Value": "analytics" }]),
        "the held data set must keep its tags, got {body}"
    );
}

#[tokio::test]
async fn a_value_that_is_no_arn_of_this_service_is_refused_as_a_bad_parameter() {
    let harness = Harness::new();

    // A value that is no ARN at all, an ARN of another vendor, an ARN missing fields, and
    // one whose vendor differs only in case — none of them names anything in this
    // service's namespace, whatever the store holds.
    let values = [
        "not-an-arn",
        "arn:aws:s3:::a-bucket",
        &format!("arn:aws:athena:{REGION}:{ACCOUNT}:workgroup/primary"),
        "arn:aws:quicksight:dataset",
        &format!("arn:aws:QuickSight:{REGION}:{ACCOUNT}:dataset/held"),
    ];

    for value in values {
        let (status, body) = list_tags(&harness, value).await;
        assert_eq!(
            status, 400,
            "case {value:?}: a value that is no ARN of this service expected 400, got \
             {status} with {body}"
        );
        assert_eq!(
            body["__type"],
            json!("InvalidParameterValueException"),
            "case {value:?}: expected InvalidParameterValueException, got {body}"
        );
        let expected =
            format!("Invalid ResourceArn. It must be the ARN of an Amazon Quick Sight resource: {value}");
        assert_eq!(
            body["Message"],
            json!(expected),
            "case {value:?}: expected Message {expected:?}, got {body}"
        );
    }
}
