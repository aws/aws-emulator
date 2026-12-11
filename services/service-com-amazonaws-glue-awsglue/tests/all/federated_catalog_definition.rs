// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the definition of a catalog whose databases live OUTSIDE the Glue
//! Data Catalog, and for the identity every catalog read reports.
//!
//! RULES under test:
//!
//! 1. A catalog that points at a federated source is written like any other: the properties a
//!    `CatalogInput` states — its description, its parameters, its property map, its default
//!    permissions — are the Data Catalog's own record of that catalog, so `UpdateCatalog`
//!    states them and a later read reports them. The SOURCE is not a write's to drop, because
//!    a catalog with no source outside the Data Catalog is one `CreateCatalog` does not make.
//! 2. The Lake Formation default permissions a catalog write states for its DATABASES are a
//!    setting with two admitted values — the empty list, or one grant of `ALL` to
//!    `IAM_ALLOWED_PRINCIPALS` ("The only permitted values are an empty array or an array that
//!    contains a single JSON object that grants ALL to IAM_ALLOWED_PRINCIPALS",
//!    `DataLakeSettings$CreateDatabaseDefaultPermissions`) — so a write stating any other list
//!    is refused as invalid input and stores nothing. An UPDATE, which states the catalog's
//!    whole definition, has to state the setting at all: one that states no list leaves it
//!    holding neither value and earns the same refusal, where a CREATE that states none leaves
//!    Glue's own default in place.
//! 3. `Catalog$CatalogIdentifier` is the id the Data Catalog ASSIGNED the catalog — an opaque
//!    id in this service's one spelling for such a value, which no client sends — and not the
//!    `CatalogId` a request addresses it by.
//! 4. `FederatedCatalog$ConnectionType` is a property of the connection the federation names,
//!    so a read reports it whether or not the write spelled it.
//!
//! Each suite is a TABLE: the rows differ along which members the write states, which managed
//! integration the federation is reached through, how the stated grant list fails the setting,
//! and how the catalog is addressed.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::messages;
use smithy_server_runtime::MultiServiceRouter;

use crate::catalog_property_updates::{get_catalog, update};
use crate::wire::{call, emulator, error_code, error_message, ok, ACCOUNT_ID, REGION};

/// `Catalog$CatalogType` of a catalog that points outside the Glue Data Catalog.
const FEDERATED: &str = "FEDERATED";

/// The connection of one of AWS's own managed federation integrations, named under the
/// prefix AWS reserves for its own resources — which is what makes the source one a create
/// may federate to, and which is the TYPE of connection it is.
const S3_TABLES_CONNECTION: &str = "aws:s3tables";

/// Another of them, so no row depends on one integration's name.
const REDSHIFT_CONNECTION: &str = "aws:redshift";

/// How many hexadecimal characters an id this service ASSIGNS a resource of its own carries,
/// and the predicate that measures one: one copy, in the suite that pins the form of every
/// generated identifier ([`crate::generated_identifier_form`]).
use crate::generated_identifier_form::{is_hex_token, ASSIGNED_ID_WIDTH};

/// The refusal a default-permission list outside the setting earns, written out here as a
/// literal rather than read from the service's own constant, so this suite pins the WORDING
/// instead of restating it: the whole sentence is fixed, and it closes with no full stop.
#[test]
fn the_default_permission_refusal_is_worded_as_glue_words_it() {
    assert_eq!(
        messages::CREATE_DATABASE_DEFAULT_UNSUPPORTED,
        "Create Database Default must be empty list or IAM_ALLOWED_PRINCIPALS with ALL permission",
        "unexpected default-permission refusal wording"
    );
}

/// A `FederatedCatalog` pointing at the source `name` through the managed `connection`.
fn federation(connection: &str, name: &str) -> Value {
    json!({
        "Identifier": format!("arn:aws:s3tables:{REGION}:{ACCOUNT_ID}:bucket/{name}"),
        "ConnectionName": connection,
    })
}

/// The one grant the Lake Formation default-permission setting admits beside the empty list.
fn iam_allowed_grant() -> Value {
    json!({
        "Principal": { "DataLakePrincipalIdentifier": "IAM_ALLOWED_PRINCIPALS" },
        "Permissions": ["ALL"],
    })
}

/// Whether `id` is an id this service assigned: [`ASSIGNED_ID_WIDTH`] lowercase hexadecimal
/// characters.
fn is_assigned_id(id: &str) -> bool {
    is_hex_token(id, ASSIGNED_ID_WIDTH)
}

/// Register the federated catalog `name`, reached through `connection`.
async fn given_federated_catalog(router: &MultiServiceRouter, name: &str, connection: &str) {
    ok(
        router,
        "CreateCatalog",
        &json!({
            "Name": name,
            "CatalogInput": {
                "Description": "the definition the create stored",
                "FederatedCatalog": federation(connection, name),
            },
        }),
    )
    .await;
}

// ---------------------------------------------------------------------------
// The write a federated catalog takes
// ---------------------------------------------------------------------------

/// An `UpdateCatalog` on a federated catalog is SERVED: it answers the modelled empty body,
/// the read reports the definition the input stated, and the catalog is still the federated
/// catalog it was — the source it points at survives a write that states none, because no
/// create could have made a catalog without one.
///
/// The rows differ along which members the input states (a description alone, a description
/// and parameters, a property map, each admitted default-permission value, the federation
/// restated) and along which managed integration the catalog is reached through.
#[tokio::test]
async fn an_update_of_a_federated_catalog_states_its_definition() {
    let router = emulator();

    let cases: Vec<(&str, &str, Value)> = vec![
        (
            "a description alone",
            S3_TABLES_CONNECTION,
            json!({
                "Description": "updated through UpdateCatalog",
                "CreateDatabaseDefaultPermissions": [],
            }),
        ),
        (
            "a description and parameters",
            S3_TABLES_CONNECTION,
            json!({
                "Description": "described and parameterised",
                "Parameters": { "owner": "lakeformation", "tier": "gold" },
                "CreateDatabaseDefaultPermissions": [],
            }),
        ),
        (
            "a property map",
            REDSHIFT_CONNECTION,
            json!({
                "Description": "with properties",
                "CatalogProperties": { "CustomProperties": { "lineage": "enabled" } },
                "CreateDatabaseDefaultPermissions": [],
            }),
        ),
        (
            "both default-permission lists, the database one empty",
            S3_TABLES_CONNECTION,
            json!({
                "Description": "governed by Lake Formation alone",
                "CreateDatabaseDefaultPermissions": [],
                "CreateTableDefaultPermissions": [],
            }),
        ),
        (
            "the one grant the database setting admits",
            REDSHIFT_CONNECTION,
            json!({
                "Description": "open to every IAM-allowed principal",
                "CreateDatabaseDefaultPermissions": [iam_allowed_grant()],
            }),
        ),
        (
            "the federation restated beside a new description",
            S3_TABLES_CONNECTION,
            json!({
                "Description": "restating the source",
                "FederatedCatalog": federation(S3_TABLES_CONNECTION, "restated"),
                "CreateDatabaseDefaultPermissions": [],
            }),
        ),
    ];

    for (index, (case, connection, input)) in cases.iter().enumerate() {
        let name = format!("federated-update-{index}");
        given_federated_catalog(&router, &name, connection).await;
        let created = get_catalog(&router, &name).await;

        update(&router, &name, input).await;
        let read = get_catalog(&router, &name).await;

        assert_eq!(
            read.get("Description"),
            input.get("Description"),
            "case {case}: the update must state the description, got {read}"
        );
        for member in ["Parameters", "CatalogProperties"] {
            if let Some(stated) = input.get(member) {
                assert_eq!(
                    read.get(member),
                    Some(stated),
                    "case {case}: the update must state {member}, got {read}"
                );
            }
        }
        assert_eq!(
            read["CreateDatabaseDefaultPermissions"]
                .as_array()
                .map(Vec::len),
            input["CreateDatabaseDefaultPermissions"]
                .as_array()
                .map(Vec::len),
            "case {case}: the update must state the database default permissions, got {read}"
        );

        // The catalog is still the federated catalog the create registered: the source it
        // points at is still reported, and its kind still follows that source.
        assert_eq!(
            read.get("CatalogType").and_then(Value::as_str),
            Some(FEDERATED),
            "case {case}: a written federated catalog stays {FEDERATED}, got {read}"
        );
        assert_eq!(
            read["FederatedCatalog"]["ConnectionName"]
                .as_str()
                .unwrap_or_default(),
            *connection,
            "case {case}: the federation's connection must survive the write, got {read}"
        );
        // The members no `CatalogInput` carries are not the update's to change.
        for member in [
            "Name",
            "CatalogId",
            "CatalogIdentifier",
            "ResourceArn",
            "CreateTime",
        ] {
            assert_eq!(
                read.get(member),
                created.get(member),
                "case {case}: {member} is not this request's to change, got {read}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The Lake Formation default-permission setting
// ---------------------------------------------------------------------------

/// A `CreateDatabaseDefaultPermissions` outside the two values the setting admits is refused
/// as invalid input — by the create and by the update alike, since it is the same member of
/// the same input — and nothing is written for it.
///
/// The rows differ along HOW the stated list fails the setting: another principal, the
/// admitted principal with another permission, the admitted principal with more than the
/// admitted permission, a grant carrying no permission at all, a grant naming no principal,
/// and two grants of which one is the admitted grant.
#[tokio::test]
async fn a_database_default_permission_outside_the_setting_is_refused() {
    let router = emulator();
    let analyst = format!("arn:aws:iam::{ACCOUNT_ID}:role/analyst");
    given_federated_catalog(&router, "governed", S3_TABLES_CONNECTION).await;
    let before = get_catalog(&router, "governed").await;

    let cases: Vec<(&str, Value)> = vec![
        (
            "another principal, granted everything",
            json!([{
                "Principal": { "DataLakePrincipalIdentifier": analyst },
                "Permissions": ["ALL"],
            }]),
        ),
        (
            "the admitted principal, granted something narrower",
            json!([{
                "Principal": { "DataLakePrincipalIdentifier": "IAM_ALLOWED_PRINCIPALS" },
                "Permissions": ["SELECT"],
            }]),
        ),
        (
            "the admitted principal, granted more than the one permission",
            json!([{
                "Principal": { "DataLakePrincipalIdentifier": "IAM_ALLOWED_PRINCIPALS" },
                "Permissions": ["ALL", "SELECT"],
            }]),
        ),
        (
            "a grant carrying no permission at all",
            json!([{ "Principal": { "DataLakePrincipalIdentifier": "IAM_ALLOWED_PRINCIPALS" } }]),
        ),
        (
            "a grant naming no principal",
            json!([{ "Permissions": ["ALL"] }]),
        ),
        (
            "two grants, one of them the admitted one",
            json!([
                iam_allowed_grant(),
                {
                    "Principal": { "DataLakePrincipalIdentifier": "IAM_ALLOWED_PRINCIPALS" },
                    "Permissions": ["ALL"],
                },
            ]),
        ),
    ];

    for (index, (case, stated)) in cases.iter().enumerate() {
        // The UPDATE of a catalog that exists.
        let (status, body) = call(
            &router,
            "UpdateCatalog",
            &json!({
                "CatalogId": "governed",
                "CatalogInput": {
                    "Description": "states a list the setting does not admit",
                    "CreateDatabaseDefaultPermissions": stated,
                },
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: the update must be refused with 400, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {case}: expected InvalidInputException, got {}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            messages::CREATE_DATABASE_DEFAULT_UNSUPPORTED,
            "case {case}: expected the setting's refusal, got {:?}",
            error_message(&body)
        );
        assert_eq!(
            get_catalog(&router, "governed").await,
            before,
            "case {case}: a refused update must change nothing"
        );

        // And the CREATE of a new one.
        let name = format!("ungovernable-{index}");
        let (status, body) = call(
            &router,
            "CreateCatalog",
            &json!({
                "Name": &name,
                "CatalogInput": {
                    "FederatedCatalog": federation(S3_TABLES_CONNECTION, &name),
                    "CreateDatabaseDefaultPermissions": stated,
                },
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: the create must be refused with 400, got {status} with {body}"
        );
        assert_eq!(
            error_message(&body),
            messages::CREATE_DATABASE_DEFAULT_UNSUPPORTED,
            "case {case}: expected the setting's refusal from the create, got {:?}",
            error_message(&body)
        );
        let (status, body) = call(&router, "GetCatalog", &json!({ "CatalogId": &name })).await;
        assert_eq!(
            status, 400,
            "case {case}: the refused create must have stored nothing under {name:?}, got \
             {status} with {body}"
        );
    }
}

/// An UPDATE states the catalog's WHOLE definition, so it has to state the setting at all: an
/// input that states no default-permission list for the catalog's databases would leave the
/// setting holding neither of its two values, and earns the same refusal as a list outside
/// them. The stored definition is untouched.
///
/// The rows differ along what else the input states — nothing, a description, the federation,
/// the TABLE default permissions beside the missing database ones — so the rule turns on the
/// member and not on the rest of the input.
#[tokio::test]
async fn an_update_stating_no_database_default_permissions_is_refused() {
    let router = emulator();
    given_federated_catalog(&router, "unstated", S3_TABLES_CONNECTION).await;
    let before = get_catalog(&router, "unstated").await;

    for (case, input) in [
        ("an input carrying nothing at all", json!({})),
        (
            "a description alone",
            json!({ "Description": "no setting stated" }),
        ),
        (
            "the federation restated",
            json!({ "FederatedCatalog": federation(S3_TABLES_CONNECTION, "unstated") }),
        ),
        (
            "the table default permissions alone",
            json!({ "CreateTableDefaultPermissions": [] }),
        ),
    ] {
        let (status, body) = call(
            &router,
            "UpdateCatalog",
            &json!({ "CatalogId": "unstated", "CatalogInput": input }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: expected 400, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {case}: expected InvalidInputException, got {}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            messages::CREATE_DATABASE_DEFAULT_UNSUPPORTED,
            "case {case}: expected the setting's refusal, got {:?}",
            error_message(&body)
        );
        assert_eq!(
            get_catalog(&router, "unstated").await,
            before,
            "case {case}: a refused update must change nothing"
        );
    }

    // The same update, stating the setting, is served — so the refusals above are about that
    // member and not about the update.
    update(
        &router,
        "unstated",
        &json!({
            "Description": "the setting stated",
            "CreateDatabaseDefaultPermissions": [],
        }),
    )
    .await;
    let read = get_catalog(&router, "unstated").await;
    assert_eq!(
        read.get("Description").and_then(Value::as_str),
        Some("the setting stated"),
        "the update stating the setting must be written, got {read}"
    );
}

/// The two values the setting DOES admit are served, by the create and the update alike, and
/// read back as stated — and a CREATE that states none is served too, because it leaves Glue's
/// own default in place rather than stating a value outside the setting.
#[tokio::test]
async fn the_admitted_database_default_permissions_are_served() {
    let router = emulator();

    for (index, (case, stated)) in [
        ("no list at all", None),
        ("the empty list", Some(json!([]))),
        (
            "one grant of ALL to IAM_ALLOWED_PRINCIPALS",
            Some(json!([iam_allowed_grant()])),
        ),
    ]
    .iter()
    .enumerate()
    {
        let name = format!("admitted-{index}");
        let mut input = json!({ "FederatedCatalog": federation(S3_TABLES_CONNECTION, &name) });
        if let Some(stated) = stated {
            input["CreateDatabaseDefaultPermissions"] = stated.clone();
        }
        ok(
            &router,
            "CreateCatalog",
            &json!({ "Name": &name, "CatalogInput": &input }),
        )
        .await;
        let read = get_catalog(&router, &name).await;
        let expected = stated.clone().unwrap_or_else(|| json!([]));
        assert_eq!(
            read["CreateDatabaseDefaultPermissions"]
                .as_array()
                .map(Vec::len),
            expected.as_array().map(Vec::len),
            "case {case}: expected the stated grants back, got {read}"
        );

        // The two ADMITTED values, stated through the update of a catalog that already
        // exists; an update states the setting always, so the create's "no list at all" is
        // driven here as the empty list it leaves behind.
        let mut updated = input.clone();
        updated["CreateDatabaseDefaultPermissions"] = expected.clone();
        update(&router, &name, &updated).await;
        let read = get_catalog(&router, &name).await;
        assert_eq!(
            read["CreateDatabaseDefaultPermissions"]
                .as_array()
                .map(Vec::len),
            expected.as_array().map(Vec::len),
            "case {case}: expected the stated grants back after the update, got {read}"
        );
    }
}

// ---------------------------------------------------------------------------
// The identity a catalog read reports
// ---------------------------------------------------------------------------

/// `CatalogIdentifier` is the id the Data Catalog ASSIGNED the catalog: an opaque id in this
/// service's own spelling, carrying nothing of the name or the account the request sent, held
/// for the life of the catalog and shared by no two catalogs. The id a client ADDRESSES the
/// catalog by is reported beside it, as `CatalogId`.
///
/// The rows differ along the kind of catalog (a federated source, a Redshift resource link),
/// the spelling the read addresses it by, and whether the catalog is the account's own Data
/// Catalog or a record a create wrote.
#[tokio::test]
async fn a_catalog_reports_the_identifier_the_catalog_assigned_it() {
    let router = emulator();
    given_federated_catalog(&router, "identified", S3_TABLES_CONNECTION).await;
    ok(
        &router,
        "CreateCatalog",
        &json!({
            "Name": "linked",
            "CatalogInput": {
                "TargetRedshiftCatalog": {
                    "CatalogArn": format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:catalog/remote"),
                },
            },
        }),
    )
    .await;

    let mut assigned: BTreeSet<String> = BTreeSet::new();
    for (case, catalog_id, expected_own_id) in [
        (
            "a federated catalog",
            "identified".to_string(),
            format!("{ACCOUNT_ID}:identified"),
        ),
        (
            "the same catalog, qualified by its account",
            format!("{ACCOUNT_ID}:identified"),
            format!("{ACCOUNT_ID}:identified"),
        ),
        (
            "the same catalog, in another casing",
            "IDENTIFIED".to_string(),
            format!("{ACCOUNT_ID}:identified"),
        ),
        (
            "a Redshift resource link",
            "linked".to_string(),
            format!("{ACCOUNT_ID}:linked"),
        ),
    ] {
        let read = get_catalog(&router, &catalog_id).await;
        let identifier = read
            .get("CatalogIdentifier")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case}: every catalog reports one, got {read}"));
        assert!(
            is_assigned_id(identifier),
            "case {case}: expected {ASSIGNED_ID_WIDTH} lowercase hexadecimal characters, got \
             {identifier:?}"
        );
        assert!(
            !identifier.contains(ACCOUNT_ID) && !identifier.contains("identified"),
            "case {case}: an assigned identifier carries nothing of the request, got \
             {identifier:?}"
        );
        assert_eq!(
            read.get("CatalogId").and_then(Value::as_str),
            Some(expected_own_id.as_str()),
            "case {case}: CatalogId is the id the catalog is addressed by, got {read}"
        );
        assigned.insert(identifier.to_string());
    }

    // Three of the four rows address ONE catalog, which reports one identifier however it is
    // addressed; the fourth is another catalog, which was assigned another.
    assert_eq!(
        assigned.len(),
        2,
        "two catalogs must hold two identifiers, one each however they are addressed, got \
         {assigned:?}"
    );

    // The account's own Data Catalog is no record a create wrote: it is the container the
    // others live in, and the identifier it reports is the account's own number.
    let container = get_catalog(&router, ACCOUNT_ID).await;
    assert_eq!(
        container.get("CatalogIdentifier").and_then(Value::as_str),
        Some(ACCOUNT_ID),
        "the account's own Data Catalog reports the account's number, got {container}"
    );
    assert!(
        !assigned.contains(ACCOUNT_ID),
        "no created catalog may be assigned the account's own number, got {assigned:?}"
    );
}

// ---------------------------------------------------------------------------
// The connection a federation is reached through
// ---------------------------------------------------------------------------

/// A read of a federated catalog reports the TYPE of connection its federation is reached
/// through: for one of AWS's own managed integrations that is the reserved-prefix name the
/// integration's connection is addressed by, and a write that stated a type of its own keeps
/// that value.
///
/// The rows differ along which managed integration the federation names, whether the write
/// stated the type, and whether the federation carries an identifier — and each is read back
/// through both the single read and the paging one, so the value comes from the store.
#[tokio::test]
async fn a_federated_catalog_reports_the_type_of_its_connection() {
    let router = emulator();

    let cases: Vec<(&str, Value, &str)> = vec![
        (
            "a managed connection and an identifier, with no type stated",
            json!({
                "Identifier": format!("arn:aws:s3tables:{REGION}:{ACCOUNT_ID}:bucket/typed"),
                "ConnectionName": S3_TABLES_CONNECTION,
            }),
            S3_TABLES_CONNECTION,
        ),
        (
            "a managed connection alone",
            json!({ "ConnectionName": S3_TABLES_CONNECTION }),
            S3_TABLES_CONNECTION,
        ),
        (
            "another managed integration's connection",
            json!({ "ConnectionName": REDSHIFT_CONNECTION }),
            REDSHIFT_CONNECTION,
        ),
        (
            "a type the write stated for itself",
            json!({
                "ConnectionName": REDSHIFT_CONNECTION,
                "ConnectionType": "REDSHIFT",
            }),
            "REDSHIFT",
        ),
    ];

    for (index, (case, federated, expected_type)) in cases.iter().enumerate() {
        let name = format!("connection-type-{index}");
        ok(
            &router,
            "CreateCatalog",
            &json!({
                "Name": &name,
                "CatalogInput": { "FederatedCatalog": federated },
            }),
        )
        .await;

        let read = get_catalog(&router, &name).await;
        assert_eq!(
            read["FederatedCatalog"]["ConnectionType"]
                .as_str()
                .unwrap_or_default(),
            *expected_type,
            "case {case}: expected the connection type {expected_type:?}, got {read}"
        );
        // Every member the write DID state comes back as sent.
        for member in ["Identifier", "ConnectionName"] {
            if let Some(stated) = federated.get(member) {
                assert_eq!(
                    read["FederatedCatalog"].get(member),
                    Some(stated),
                    "case {case}: {member} must come back as the create sent it, got {read}"
                );
            }
        }

        // The same value through the paging read, so it is the store's and not one handler's.
        let body = ok(&router, "GetCatalogs", &json!({})).await;
        let listed = body["CatalogList"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case}: GetCatalogs must report a list, got {body}"))
            .iter()
            .find(|catalog| catalog.get("Name").and_then(Value::as_str) == Some(name.as_str()))
            .cloned()
            .unwrap_or_else(|| panic!("case {case}: GetCatalogs must report {name}, got {body}"));
        assert_eq!(
            listed["FederatedCatalog"]["ConnectionType"],
            read["FederatedCatalog"]["ConnectionType"],
            "case {case}: the paging read must report the same connection type, got {listed}"
        );
    }
}
