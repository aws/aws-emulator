// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for a profile object type built from a published TEMPLATE.
//!
//! The rule under test: `PutProfileObjectTypeRequest$TemplateId` is "a unique identifier
//! for the object template. For some attributes in the request, the service will use the
//! default value from the object template when TemplateId is present ... These attributes
//! include: AllowProfileCreation, SourceLastUpdatedTimestampFormat, Fields, and Keys", and
//! a template is a resource the SERVICE publishes ("a predefined ProfileObjectType"). So:
//!
//! * a definition that names a template the catalogue LISTS inherits that template's
//!   settings, and stores no `Fields` or `Keys` of its own — the mapping stays the
//!   template's, which `GetProfileObjectTypeTemplate` is what serves;
//! * an object ingested under that definition is read through the TEMPLATE's mapping —
//!   "when a user sends a ProfileObject, using the PutProfileObject API, with an
//!   ObjectTypeName that matches one of the TemplateIds, it uses the mappings from the
//!   template" — so the profile it is tied to carries the members the template maps, and is
//!   searchable by the keys the template declares;
//! * a definition that names a template the catalogue does NOT list is refused as
//!   `BadRequestException` (400) and nothing is persisted for it.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing is this crate's one test harness, in
//! `tests/all/domain_profile_lifecycle.rs`, and the published catalogue each row's template
//! comes from is read through `ListProfileObjectTypeTemplates` rather than written out
//! here.

use serde_json::{json, Value};

use crate::domain_profile_lifecycle::{error_code, Emulator};
use crate::profile_object_type_template_surface::listed_templates;
use crate::profile_object_types::error_message;

/// The members the `TemplateId` documentation names as supplied by the template.
const TEMPLATE_SUPPLIED_MEMBERS: [&str; 4] = [
    "AllowProfileCreation",
    "SourceLastUpdatedTimestampFormat",
    "Fields",
    "Keys",
];

/// `PutProfileObjectType` over the wire:
/// `PUT /domains/{DomainName}/object-types/{ObjectTypeName}`.
async fn put(emulator: &Emulator, domain: &str, name: &str, body: Value) -> (u16, Value) {
    emulator
        .send(
            "PUT",
            &format!("/domains/{domain}/object-types/{name}"),
            Some(body),
        )
        .await
}

/// `GetProfileObjectType` over the wire:
/// `GET /domains/{DomainName}/object-types/{ObjectTypeName}`.
async fn get(emulator: &Emulator, domain: &str, name: &str) -> (u16, Value) {
    emulator
        .send("GET", &format!("/domains/{domain}/object-types/{name}"), None)
        .await
}

/// `GetProfileObjectTypeTemplate` over the wire, asserting it succeeded.
async fn template(emulator: &Emulator, template_id: &str) -> Value {
    let (status, body) = emulator
        .send("GET", &format!("/templates/{template_id}"), None)
        .await;
    assert_eq!(
        status, 200,
        "case {template_id:?}: expected the published template to be served, got \
         {status} {body:?}"
    );
    body
}

/// RULE: a definition built from a listed template inherits the template's settings and
/// stores no fields or keys, and the read reports exactly what was stored.
///
/// The rows are taken from the published catalogue itself — the first, the last and the
/// middle entry of it — so they differ along the template's source, its timestamp format
/// and whether it allows a profile to be created, and none of the expected values is a
/// literal in this file.
#[tokio::test]
async fn a_definition_built_from_a_listed_template_inherits_its_settings_and_stores_no_fields() {
    let emulator = Emulator::new();
    let domain = "templatedom";
    emulator.create_domain(domain, 30).await;

    let (catalogue, _) = listed_templates(&emulator, "the whole catalogue", "?max-results=100").await;
    assert!(
        catalogue.len() >= 3,
        "expected the catalogue to publish several templates, got {catalogue:?}"
    );
    let picked = [0, catalogue.len() / 2, catalogue.len() - 1];

    for (index, position) in picked.into_iter().enumerate() {
        let template_id = catalogue[position]
            .get("TemplateId")
            .and_then(Value::as_str)
            .expect("a TemplateId on the listed template")
            .to_string();
        let case = template_id.clone();
        let published = template(&emulator, &template_id).await;
        let name = format!("FromTemplate{index}");

        let (status, response) = put(
            &emulator,
            domain,
            &name,
            json!({ "Description": "built from a template", "TemplateId": template_id }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the definition to be stored, got {status} {response:?}"
        );

        let (status, read) = get(&emulator, domain, &name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the stored definition to be read back, got \
             {status} {read:?}"
        );

        for answer in [&response, &read] {
            assert_eq!(
                answer.get("TemplateId").and_then(Value::as_str),
                Some(template_id.as_str()),
                "case {case:?}: expected the definition to report its template, got {answer:?}"
            );
            // The two settings the template SUPPLIES come from the template, not from the
            // request, which carried neither.
            assert_eq!(
                answer.get("AllowProfileCreation"),
                published.get("AllowProfileCreation"),
                "case {case:?}: expected AllowProfileCreation to be the template's ({:?}), \
                 got {:?}",
                published.get("AllowProfileCreation"),
                answer.get("AllowProfileCreation")
            );
            assert_eq!(
                answer.get("SourceLastUpdatedTimestampFormat"),
                published.get("SourceLastUpdatedTimestampFormat"),
                "case {case:?}: expected SourceLastUpdatedTimestampFormat to be the \
                 template's ({:?}), got {:?}",
                published.get("SourceLastUpdatedTimestampFormat"),
                answer.get("SourceLastUpdatedTimestampFormat")
            );
            // The mapping is the TEMPLATE's, so the definition stores none of its own.
            for member in ["Fields", "Keys"] {
                assert_eq!(
                    answer.get(member),
                    None,
                    "case {case:?}: a definition built from a template stores no {member}, \
                     got {:?}",
                    answer.get(member)
                );
            }
        }

        // The definition the domain holds is the one the listing reports.
        let (status, listing) = emulator
            .send("GET", &format!("/domains/{domain}/object-types"), None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the object type listing to answer 200, got \
             {status} {listing:?}"
        );
        let listed: Vec<&str> = listing
            .get("Items")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected Items in {listing:?}"))
            .iter()
            .filter_map(|item| item.get("ObjectTypeName").and_then(Value::as_str))
            .collect();
        assert!(
            listed.contains(&name.as_str()),
            "case {case:?}: expected the listing to report {name:?}, got {listed:?}"
        );
    }
}

/// RULE: a `TemplateId` the published catalogue does not list names no template, so the
/// definition is refused as `BadRequestException` (400) and nothing is persisted — the
/// object type must not exist afterwards.
///
/// The rows span the admissible class of a `TemplateId` (`name`, len 1..64, pattern
/// `^[a-zA-Z0-9_-]+$`): both length bounds, the two-part form of a source the service has
/// no template for, and a published identifier in another case or with a suffix.
#[tokio::test]
async fn a_definition_naming_a_template_the_catalogue_does_not_list_is_refused() {
    let emulator = Emulator::new();
    let domain = "unlisteddom";
    emulator.create_domain(domain, 30).await;

    for (index, (case, submitted)) in [
        ("a template id at the length floor", "t".to_string()),
        ("a template id at the length ceiling", "t".repeat(64)),
        (
            "the two-part form of a source with no template",
            "Workday-Worker".to_string(),
        ),
        (
            "a published id in another case",
            "salesforce-account".to_string(),
        ),
        (
            "a published id with a suffix",
            "Salesforce-Account-2".to_string(),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("Unlisted{index}");
        let (status, body) = put(
            &emulator,
            domain,
            &name,
            json!({ "Description": "built from nothing", "TemplateId": submitted }),
        )
        .await;
        assert_eq!(
            (status, error_code(&body)),
            (400, "BadRequestException"),
            "case {case:?}: expected a 400 BadRequestException for {submitted:?}, got \
             {status} {body:?}"
        );
        let stated = error_message(&body);
        let expected = format!("Template {submitted} not found.");
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the Message {expected:?}, got {stated:?}"
        );

        // Nothing was created: the read answers 404, not a partial definition.
        let (status, read) = get(&emulator, domain, &name).await;
        assert_eq!(
            (status, error_code(&read)),
            (404, "ResourceNotFoundException"),
            "case {case:?}: the refused put must create nothing, got {status} {read:?}"
        );
    }
}

/// RULE: an object ingested under a definition built from a template is read through the
/// TEMPLATE's mapping, so the profile it is tied to carries the members the template maps
/// and the object is identified by the template's UNIQUE key.
///
/// The row drives the template whose source object identifies a person and whose template
/// therefore allows a profile to be created, and submits the object as that source writes
/// it: the fields the template names, plus one it does not, which maps onto nothing.
#[tokio::test]
async fn an_object_ingested_under_a_template_built_type_is_read_through_the_template() {
    let emulator = Emulator::new();
    let domain = "ingestdom";
    emulator.create_domain(domain, 30).await;

    const TEMPLATE_ID: &str = "Salesforce-Contact";
    let published = template(&emulator, TEMPLATE_ID).await;
    assert_eq!(
        published.get("AllowProfileCreation").and_then(Value::as_bool),
        Some(true),
        "case {TEMPLATE_ID:?}: this row needs the template that creates a profile for an \
         object no profile claims, got {published:?}"
    );

    let (status, stored) = put(
        &emulator,
        domain,
        "Contact",
        json!({ "Description": "contacts", "TemplateId": TEMPLATE_ID }),
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the definition to be stored, got {status} {stored:?}"
    );

    // The object as the source writes it: the template's own field names.
    let object = json!({
        "Id": "0035g00000AbCdEfGH",
        "FirstName": "Ada",
        "LastName": "Lovelace",
        "Email": "ada@example.com",
        "Phone": "+15550000101",
        "Department": "a member the template maps onto nothing",
    });
    let (status, ingested) = emulator
        .send(
            "PUT",
            &format!("/domains/{domain}/profiles/objects"),
            Some(json!({ "ObjectTypeName": "Contact", "Object": object.to_string() })),
        )
        .await;
    assert_eq!(
        status, 200,
        "expected the object to be ingested, got {status} {ingested:?}"
    );
    let unique_key = ingested
        .get("ProfileObjectUniqueKey")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("expected a ProfileObjectUniqueKey in {ingested:?}"))
        .to_string();

    // The profile the template's mapping created, found by the key the template declares.
    let (status, found) = emulator
        .search(
            domain,
            json!({ "KeyName": "_email", "Values": ["ada@example.com"] }),
            "",
        )
        .await;
    assert_eq!(
        status, 200,
        "expected the search to answer 200, got {status} {found:?}"
    );
    let items = found
        .get("Items")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected Items in {found:?}"));
    assert_eq!(
        items.len(),
        1,
        "expected the ingest to have created exactly one profile, got {items:?}"
    );
    let profile = &items[0];
    for (member, expected) in [
        ("FirstName", "Ada"),
        ("LastName", "Lovelace"),
        ("EmailAddress", "ada@example.com"),
        ("PhoneNumber", "+15550000101"),
    ] {
        assert_eq!(
            profile.get(member).and_then(Value::as_str),
            Some(expected),
            "expected the template's mapping to carry {member} = {expected:?} onto the \
             profile, got {profile:?}"
        );
    }
    let profile_id = profile
        .get("ProfileId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("expected a ProfileId in {profile:?}"));

    // The object is held against that profile under the key the template's UNIQUE key
    // derived, and re-ingesting the same object is the same object rather than a second
    // one.
    let (status, listing) = emulator
        .post(
            &format!("/domains/{domain}/profiles/objects"),
            json!({ "ObjectTypeName": "Contact", "ProfileId": profile_id }),
        )
        .await;
    assert_eq!(
        status, 200,
        "expected the object listing to answer 200, got {status} {listing:?}"
    );
    let held: Vec<&str> = listing
        .get("Items")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected Items in {listing:?}"))
        .iter()
        .filter_map(|item| item.get("ProfileObjectUniqueKey").and_then(Value::as_str))
        .collect();
    assert_eq!(
        held,
        vec![unique_key.as_str()],
        "expected the profile to hold exactly the ingested object, got {held:?}"
    );

    // The definition still stores no mapping of its own: the ingest read the template's.
    let (status, read) = get(&emulator, domain, "Contact").await;
    assert_eq!(
        status, 200,
        "expected the definition to be read back, got {status} {read:?}"
    );
    for member in TEMPLATE_SUPPLIED_MEMBERS {
        let stored_member = read.get(member);
        let expected = match member {
            "Fields" | "Keys" => None,
            _ => published.get(member),
        };
        assert_eq!(
            stored_member, expected,
            "expected {member} to be {expected:?} on a definition built from a template, \
             got {stored_member:?}"
        );
    }
}
