// SPDX-License-Identifier: CC0-1.0

//! The instants an `ExportForms` page carries, for EVERY entity of EVERY page.
//!
//! The rule under test: every entity an `ExportForms` page reports carries `createdAt` and
//! `modifiedAt` as date-time strings, read off the one stored record — whatever the form is
//! named, whichever page of the paginated walk it lands on, and whether or not it has been
//! updated or renamed since its create. The two members are reported although the modelled
//! `Form` (`smithy_query(query="shape", shape="Form")`) declares no timestamp member at
//! all, because the service being emulated reports them on every exported form.
//!
//! What the rows span, and so what the rule generalises over: the form's NAME (the shortest
//! name `FormName`'s `@length(min: 1, max: 255)` admits, a name at that maximum, a
//! generated-looking name carrying a hexadecimal suffix, a name of letters, digits and
//! underscores, and a name whose initial is a non-ASCII upper-case letter), the PAGE the
//! entity lands on (the walk is driven past the service's page bound, so rows land on the
//! first page and on a later one), and whether the form still carries the name it was
//! created under. `form_stamps.rs` pins the stamps each READER of a form reports on a single
//! page; this suite pins that the page walk never drops them and that nothing about them is
//! keyed to a form's name.
//!
//! Each suite in this crate carries its own request harness (see `form_lifecycle.rs`), so
//! this one does too.

use std::sync::Arc;

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_amplifyuibuilder_amplifyuibuilder as amplifyuibuilder;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 credential scope naming this service: it is what routes a request here.
const SIGNED_FOR_AMPLIFYUIBUILDER: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/eu-west-1/amplifyuibuilder/aws4_request, \
     SignedHeaders=host, Signature=abc";

/// The app and backend environment every case addresses. `AppId` is
/// `@length(min: 1, max: 20)` with pattern `^d[a-z0-9]+$`
/// (`smithy_query(query="shape", shape="AppId")`).
const APP_ID: &str = "d1234abcd";
const ENVIRONMENT: &str = "staging";

/// The two members every exported form carries beside the modelled ones.
const STAMPS: [&str; 2] = ["createdAt", "modifiedAt"];

/// The longest page this export serves, so a row count past it forces a second page.
const PAGE_LIMIT: usize = amplifyuibuilder::state::EXPORT_PAGE_LIMIT;

/// One emulator: a router carrying only this service, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(amplifyuibuilder::EmulatedService::new(engine));
    router
}

/// What the emulator answered: the HTTP status and the JSON body.
struct Answer {
    status: u16,
    body: Value,
}

impl Answer {
    /// The form id a `Form` payload carries, or the empty string.
    fn id(&self) -> String {
        self.body["id"].as_str().unwrap_or_default().to_string()
    }
}

async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "amplifyuibuilder.eu-west-1.amazonaws.com")
        .header("authorization", SIGNED_FOR_AMPLIFYUIBUILDER);
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{method} {uri} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    Answer { status, body }
}

fn forms_uri() -> String {
    format!("/app/{APP_ID}/environment/{ENVIRONMENT}/forms")
}

/// The `@http` URI `ExportForms` binds
/// (`smithy_query(query="operation", operation="ExportForms")`:
/// `/export/app/{appId}/environment/{environmentName}/forms`).
fn export_uri() -> String {
    format!("/export/app/{APP_ID}/environment/{ENVIRONMENT}/forms")
}

/// The seven members `CreateFormData` requires
/// (`smithy_query(query="shape", shape="CreateFormData")`), under the given name.
fn minimal_create(name: &str) -> Value {
    json!({
        "name": name,
        "formActionType": "create",
        "dataType": {"dataSourceType": "DataStore", "dataTypeName": "Post"},
        "fields": {},
        "style": {},
        "sectionalElements": {},
        "schemaVersion": "1.0",
    })
}

async fn create(router: &MultiServiceRouter, name: &str) -> Answer {
    let answer = call(router, "POST", &forms_uri(), Some(minimal_create(name))).await;
    assert_eq!(
        answer.status, 200,
        "case name={name:?}: CreateForm expected HTTP 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer
}

async fn update(router: &MultiServiceRouter, case: &str, id: &str, patch: Value) -> Answer {
    let uri = format!("{}/{id}", forms_uri());
    let answer = call(router, "PATCH", &uri, Some(patch)).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: UpdateForm expected HTTP 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer
}

/// Every entity of a complete walk of the export, each paired with the one-based number of
/// the page it was reported on.
async fn walk_export(router: &MultiServiceRouter) -> Vec<(usize, Value)> {
    let mut entities: Vec<(usize, Value)> = Vec::new();
    let mut token: Option<String> = None;
    let mut page = 0usize;
    loop {
        let uri = match token.as_deref() {
            Some(token) => format!("{}?nextToken={token}", export_uri()),
            None => export_uri(),
        };
        let answer = call(router, "GET", &uri, None).await;
        assert_eq!(
            answer.status, 200,
            "case nextToken={token:?}: ExportForms expected HTTP 200, got {} with {:?}",
            answer.status, answer.body
        );
        page += 1;
        let reported = answer.body["entities"].as_array().unwrap_or_else(|| {
            panic!(
                "case page {page}: an export must carry an entities list, got {:?}",
                answer.body
            )
        });
        assert!(
            reported.len() <= PAGE_LIMIT,
            "case page {page}: an export page serves at most {PAGE_LIMIT} entities, got {}",
            reported.len()
        );
        entities.extend(reported.iter().map(|entity| (page, entity.clone())));
        // The walk is bounded by the pages the rows can fill, so a token that never ends
        // fails here instead of looping.
        assert!(
            page <= 8,
            "ExportForms pagination did not terminate: {page} pages walked"
        );
        match answer.body["nextToken"].as_str() {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    entities
}

/// One stamp an exported entity carries, parsed as the date-time it must be. An absent
/// member, or one rendered as restJson1's default epoch number, fails here — which is the
/// defect this suite pins.
fn stamp(case: &str, page: usize, entity: &Value, member: &str) -> DateTime {
    let value = &entity[member];
    let text = value.as_str().unwrap_or_else(|| {
        panic!(
            "case {case:?}: the entity on page {page} must carry {member} as a date-time \
             string, got {value} in {entity}"
        )
    });
    DateTime::from_str(text, Format::DateTime).unwrap_or_else(|error| {
        panic!(
            "case {case:?}: the {member} of the entity on page {page} must parse as a \
             date-time ({error}): {text:?}"
        )
    })
}

/// The names the rows span: every one admissible, differing in length, in character classes
/// and in whether the initial is ASCII. `FormName` is `@length(min: 1, max: 255)`
/// (`smithy_query(query="shape", shape="FormName")`) and this service accepts an entity
/// name whose first character is upper-case, so each row is a name a create must accept.
fn named_rows() -> Vec<(&'static str, String)> {
    vec![
        ("the shortest name the length constraint admits", "A".to_string()),
        (
            "a name at the maximum the length constraint admits",
            format!("N{}", "a".repeat(254)),
        ),
        (
            "a generated name carrying a hexadecimal suffix",
            "OrderIntakeForm4b7e1d90".to_string(),
        ),
        (
            "a name of letters, digits and underscores",
            "Order_Form_2026".to_string(),
        ),
        (
            "a name whose initial is a non-ASCII upper-case letter",
            "Überblick".to_string(),
        ),
    ]
}

/// Every entity of every page of the export carries both stamps, whatever the form is named
/// and whichever page it lands on.
#[tokio::test]
async fn every_entity_of_every_export_page_carries_both_stamps() {
    let router = emulator();

    // The padding is what pushes the named rows across the page boundary: with two slots
    // left on the first page, the first two named rows end it and the rest are reported on
    // the next one.
    let padding = PAGE_LIMIT - 2;
    for index in 0..padding {
        create(&router, &format!("Padding{index}")).await;
    }

    let mut named: Vec<(&'static str, String, String)> = Vec::new();
    for (case, name) in named_rows() {
        let id = create(&router, &name).await.id();
        named.push((case, name, id));
    }

    let walked = walk_export(&router).await;
    assert_eq!(
        walked.len(),
        padding + named.len(),
        "the export must report every stored form once, got {}",
        walked.len()
    );

    // EVERY entity, the padding included: an untouched form reports its create instant as
    // both stamps, so neither member can be absent from any entity of any page.
    for (page, entity) in &walked {
        let name = entity["name"].as_str().unwrap_or_default().to_string();
        let case = format!("an untouched form named {name:?}");
        let created_at = stamp(&case, *page, entity, "createdAt");
        let modified_at = stamp(&case, *page, entity, "modifiedAt");
        assert_eq!(
            (created_at.secs(), created_at.subsec_nanos()),
            (modified_at.secs(), modified_at.subsec_nanos()),
            "case {case:?}: nothing has updated the form on page {page}, so its modifiedAt \
             must be its createdAt ({:?}), got {:?}",
            entity["createdAt"],
            entity["modifiedAt"]
        );
    }

    // The named rows are the ones the page boundary splits, and each is addressed by its own
    // case: a stamp missing for one name only would fail here.
    let pages_of_named: Vec<usize> = named
        .iter()
        .map(|(case, name, id)| {
            let (page, entity) = walked
                .iter()
                .find(|(_, entity)| entity["id"] == json!(id))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the export must report the form named {name:?}")
                });
            assert_eq!(
                entity["name"],
                json!(name),
                "case {case:?}: the exported entity must carry the name it was created \
                 under, got {:?}",
                entity["name"]
            );
            for member in STAMPS {
                stamp(case, *page, entity, member);
            }
            *page
        })
        .collect();
    assert!(
        pages_of_named.contains(&1) && pages_of_named.iter().any(|page| *page > 1),
        "the named rows must span more than one page of the walk, got pages \
         {pages_of_named:?}"
    );

    // A RENAME on a page past the first: the name an entity is reported under is the one
    // thing a reading of this rule keyed to a recorded form name would be sensitive to, so
    // the renamed entity must still carry both stamps, keep the instant the create put in
    // `createdAt`, and report the instant the rename applied in `modifiedAt`.
    let (case, _, renamed_id) = named
        .last()
        .expect("the name table drives at least one row")
        .clone();
    let case = format!("{case}, then renamed on a later page");
    let before = walked
        .iter()
        .find(|(_, entity)| entity["id"] == json!(renamed_id))
        .expect("the export reports the row that is about to be renamed")
        .clone();
    update(
        &router,
        &case,
        &renamed_id,
        json!({"name": "RenamedOnALaterPage"}),
    )
    .await;
    let (page, entity) = walk_export(&router)
        .await
        .into_iter()
        .find(|(_, entity)| entity["id"] == json!(renamed_id))
        .unwrap_or_else(|| panic!("case {case:?}: the renamed form must still be exported"));
    assert_eq!(
        entity["name"],
        json!("RenamedOnALaterPage"),
        "case {case:?}: the exported entity must carry the name the record now holds, got {:?}",
        entity["name"]
    );
    assert_eq!(
        page, before.0,
        "case {case:?}: the rename must not move which page reports the row (it was reported \
         on page {}), got page {page}",
        before.0
    );
    for member in STAMPS {
        stamp(&case, page, &entity, member);
    }
    assert_eq!(
        entity["createdAt"], before.1["createdAt"],
        "case {case:?}: a rename must leave createdAt where the create put it ({:?}), got {:?}",
        before.1["createdAt"], entity["createdAt"]
    );
    assert_ne!(
        entity["modifiedAt"], before.1["modifiedAt"],
        "case {case:?}: an applied rename dates the record again, got the instant it carried \
         before it ({:?})",
        before.1["modifiedAt"]
    );
}
