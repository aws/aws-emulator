// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a package RECORD reports about itself: which version of its
//! content is available, the status the delete that releases it answers with, and the
//! shape of the id a create mints for it.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a client
//! sees. The harness comes from [`super::domain_lifecycle`] and the Amazon S3 location a
//! package's content is imported from from [`super::package_associations`]; this suite
//! adds no second copy of either.
//!
//! The tests assert RULES over sets of inputs, not one recorded call:
//!
//! * `PackageDetails$AvailablePackageVersion` is the version whose content is IN PLACE,
//!   over a table spanning one, two and three imports of a package's content with the
//!   newest import's copy still in flight and landed — so a package with an import in
//!   flight reports the version that import replaces, and only a package no import has
//!   landed for reports none;
//! * a delete is done when the call returns: it answers the terminal `DELETED` status,
//!   still names the version the content was last in place at, and the package it
//!   released — its name included — is the account's no longer;
//! * every `PackageID` a create mints carries the `pkg-` prefix and the digest width this
//!   API's ids are written at, is unique, and is the same form the ids of the packages the
//!   SERVICE publishes take.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    package_version_label, PACKAGE_ID_DIGEST_DIGITS, PACKAGE_STATUS_AVAILABLE,
    PACKAGE_STATUS_COPYING, PACKAGE_STATUS_DELETED,
};

use super::domain_lifecycle::{poll_until, Answer, Emulator, PREFIX};
use super::package_associations::{package_key, PACKAGE_BUCKET, PACKAGE_CONTENT, PACKAGE_TYPES};

/// The `PackageDetails` of an accepted answer, with the case named on failure.
fn details(answer: &Answer, case: &str) -> Value {
    assert_eq!(
        answer.status, 200,
        "case {case}: expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    let details = answer.body["PackageDetails"].clone();
    assert!(
        details.is_object(),
        "case {case}: expected a PackageDetails object, got {:?}",
        answer.body
    );
    details
}

/// A required string member of a `PackageDetails`, with the case named on failure.
fn member(details: &Value, name: &str, case: &str) -> String {
    details[name]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected a string {name}, got {details:?}"))
        .to_string()
}

/// `CreatePackage`: `POST /2021-01-01/packages`, answering with the `PackageDetails` the
/// create minted.
///
/// The object the create IMPORTS is put at the Amazon S3 location it names first
/// ([`Emulator::given_object`]): a create whose location holds no object is refused, and
/// what these rows are about is the record rather than the content.
async fn create(emulator: &Emulator, name: &str, package_type: &str, case: &str) -> Value {
    let key = package_key(name);
    emulator.given_object(PACKAGE_BUCKET, &key, PACKAGE_CONTENT);
    let answer = emulator
        .call(
            "POST",
            &format!("{PREFIX}/packages"),
            Some(json!({
                "PackageName": name,
                "PackageType": package_type,
                "PackageSource": { "S3BucketName": PACKAGE_BUCKET, "S3Key": key },
            })),
        )
        .await;
    details(&answer, case)
}

/// `UpdatePackage`: `POST /2021-01-01/packages/update` — the path that imports another
/// version of a package's content, from a location of its own per revision.
async fn import_again(emulator: &Emulator, package_id: &str, revision: u32, case: &str) -> Value {
    let key = format!("packages/{package_id}-revision-{revision}");
    emulator.given_object(PACKAGE_BUCKET, &key, PACKAGE_CONTENT);
    let answer = emulator
        .call(
            "POST",
            &format!("{PREFIX}/packages/update"),
            Some(json!({
                "PackageID": package_id,
                "PackageSource": { "S3BucketName": PACKAGE_BUCKET, "S3Key": key },
            })),
        )
        .await;
    details(&answer, case)
}

/// `DeletePackage`: `DELETE /2021-01-01/packages/{PackageID}`.
async fn delete(emulator: &Emulator, package_id: &str) -> Answer {
    emulator
        .call("DELETE", &format!("{PREFIX}/packages/{package_id}"), None)
        .await
}

/// Every entry `DescribePackages` reports, which is the whole visible set: the packages
/// this account created beside the ones the service publishes.
async fn whole_listing(emulator: &Emulator, case: &str) -> Vec<Value> {
    let answer = emulator
        .call(
            "POST",
            &format!("{PREFIX}/packages/describe"),
            Some(json!({ "MaxResults": 100 })),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected the listing to be served, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body["PackageDetailsList"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The record the listing reports for `package_id`, and `None` where it reports no such
/// package — which is what the account holding none looks like to a client.
async fn described(emulator: &Emulator, package_id: &str, case: &str) -> Option<Value> {
    whole_listing(emulator, case)
        .await
        .into_iter()
        .find(|details| details["PackageID"].as_str() == Some(package_id))
}

/// Look again until the listing reports `package_id` `AVAILABLE` — the status the clock
/// owes a package whose content is being copied — and answer with the record it reports
/// then, rather than waiting a fixed stretch of time for the copy span to pass.
async fn settled(emulator: &Emulator, package_id: &str, case: &str) -> Value {
    poll_until(case, || async {
        described(emulator, package_id, case)
            .await
            .is_some_and(|details| details["PackageStatus"].as_str() == Some(PACKAGE_STATUS_AVAILABLE))
    })
    .await;
    described(emulator, package_id, case)
        .await
        .unwrap_or_else(|| panic!("case {case}: the listing reports the settled package"))
}

/// One row of the available-version table: how many imports of the package's content have
/// been made, whether the newest one's copy has landed, and the version the record must
/// then report as available.
struct Row {
    case: &'static str,
    imports: u32,
    landed: bool,
    available: Option<u32>,
}

/// The table: the rows differ along the number of imports a package's content has had and
/// whether the newest of them is still being copied, which is what the rule generalises
/// over. A row whose newest import is in flight is asserted on the answer of the call that
/// started it; one whose import has landed on a later read of the record.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the create's content still being copied",
            imports: 1,
            landed: false,
            available: None,
        },
        Row {
            case: "the create's content in place",
            imports: 1,
            landed: true,
            available: Some(1),
        },
        Row {
            case: "a second import still being copied",
            imports: 2,
            landed: false,
            available: Some(1),
        },
        Row {
            case: "the second import in place",
            imports: 2,
            landed: true,
            available: Some(2),
        },
        Row {
            case: "a third import still being copied",
            imports: 3,
            landed: false,
            available: Some(2),
        },
        Row {
            case: "the third import in place",
            imports: 3,
            landed: true,
            available: Some(3),
        },
    ]
}

#[tokio::test]
async fn the_available_version_is_the_one_whose_content_is_in_place() {
    let emulator = Emulator::new();

    for (index, row) in rows().into_iter().enumerate() {
        // Every row runs on its own package, so one row's imports are not another's
        // precondition, and the types are walked so the rule is asserted over more than
        // one kind of package.
        let package_type = PACKAGE_TYPES[index % PACKAGE_TYPES.len()];
        let name = format!("available-version-{index}");
        let mut reported = create(&emulator, &name, package_type, row.case).await;
        let package_id = member(&reported, "PackageID", row.case);
        for revision in 2..=row.imports {
            // An import is accepted only once the one before it is in place, so each
            // further revision waits for that condition and is then imported.
            settled(&emulator, &package_id, row.case).await;
            reported = import_again(&emulator, &package_id, revision, row.case).await;
        }
        if row.landed {
            reported = settled(&emulator, &package_id, row.case).await;
        }

        assert_eq!(
            reported["PackageStatus"].as_str(),
            Some(if row.landed {
                PACKAGE_STATUS_AVAILABLE
            } else {
                PACKAGE_STATUS_COPYING
            }),
            "case {}: expected the status of the newest import, got {reported:?}",
            row.case
        );
        assert_eq!(
            reported["AvailablePackageVersion"].as_str(),
            row.available.map(package_version_label).as_deref(),
            "case {}: expected the version in place to be {:?}, got {reported:?}",
            row.case,
            row.available,
        );
    }
}

#[tokio::test]
async fn a_delete_answers_the_terminal_status_and_releases_the_package_at_once() {
    let emulator = Emulator::new();

    // One row per `PackageType` value, and the content imported once on half of them and
    // twice on the other half, so what the delete answers is asserted over the types a
    // package can have and over the version its content was last in place at.
    for (index, package_type) in PACKAGE_TYPES.iter().enumerate() {
        let imports = u32::try_from(index % 2).unwrap_or_default() + 1;
        let case = format!("a {package_type} package with {imports} import(s)");
        let name = format!("released-package-{index}");
        let created = create(&emulator, &name, package_type, &case).await;
        let package_id = member(&created, "PackageID", &case);
        settled(&emulator, &package_id, &case).await;
        for revision in 2..=imports {
            import_again(&emulator, &package_id, revision, &case).await;
            settled(&emulator, &package_id, &case).await;
        }

        let removed = details(&delete(&emulator, &package_id).await, &case);
        assert_eq!(
            member(&removed, "PackageID", &case),
            package_id,
            "case {case}: the answer names the package it deleted, got {removed:?}"
        );
        assert_eq!(
            member(&removed, "PackageStatus", &case),
            PACKAGE_STATUS_DELETED,
            "case {case}: the delete is done when the call returns, got {removed:?}"
        );
        assert_eq!(
            removed["AvailablePackageVersion"].as_str(),
            Some(package_version_label(imports).as_str()),
            "case {case}: the answer names the version the content was in place at, got \
             {removed:?}"
        );

        // The account holds the package no longer, so no read reports it — and the NAME
        // it held is free at once, which is what a client that releases a package to
        // create it afresh needs.
        assert_eq!(
            described(&emulator, &package_id, &case).await,
            None,
            "case {case}: the listing reports the released package no more"
        );
        let afresh = create(&emulator, &name, package_type, &case).await;
        assert_ne!(
            member(&afresh, "PackageID", &case),
            package_id,
            "case {case}: the name is free and the create mints a new package, got \
             {afresh:?}"
        );
    }
}

/// Assert `value` is a `PackageID` of the form this API addresses a package by: the
/// `pkg-` alternative of the model's pattern (`^([FG][0-9]+)$|^(pkg-[a-f0-9]+)$`),
/// followed by [`PACKAGE_ID_DIGEST_DIGITS`] lowercase hex digits.
fn assert_package_id_shape(value: &str, case: &str) {
    let body = value
        .strip_prefix("pkg-")
        .unwrap_or_else(|| panic!("case {case}: expected an id behind the pkg- prefix, got {value:?}"));
    assert_eq!(
        body.len(),
        PACKAGE_ID_DIGEST_DIGITS,
        "case {case}: expected {PACKAGE_ID_DIGEST_DIGITS} digits behind the prefix, got \
         {value:?}"
    );
    assert!(
        body.bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase()),
        "case {case}: expected lowercase hex digits behind the prefix, got {value:?}"
    );
}

#[tokio::test]
async fn every_package_id_this_api_answers_with_carries_the_prefix_and_the_digest_width() {
    let emulator = Emulator::new();

    // Rows: one create per `PackageType` value, and three more of one type, so the rule is
    // asserted over every type a package can have and over ids minted one after another in
    // the same run — which is also what the uniqueness assertion needs.
    let types: Vec<&str> = PACKAGE_TYPES
        .iter()
        .copied()
        .chain([PACKAGE_TYPES[0], PACKAGE_TYPES[0], PACKAGE_TYPES[0]])
        .collect();
    let mut minted: BTreeSet<String> = BTreeSet::new();
    for (index, package_type) in types.iter().enumerate() {
        let case = format!("the id minted for a {package_type} package");
        let name = format!("minted-id-{index}");
        let created = create(&emulator, &name, package_type, &case).await;
        let package_id = member(&created, "PackageID", &case);
        assert_package_id_shape(&package_id, &case);
        assert!(
            minted.insert(package_id.clone()),
            "case {case}: no two packages share an id, got {package_id} twice"
        );
    }

    // The packages the SERVICE publishes are addressed by ids the same API answers with,
    // so they take the same form: the listing reports them beside the account's own.
    let listing = whole_listing(&emulator, "the whole package listing").await;
    let published: Vec<&Value> = listing
        .iter()
        .filter(|details| details["PackageOwner"].as_str() != Some(::engine::emulator_account_id()))
        .collect();
    assert!(
        !published.is_empty(),
        "expected the listing to report the packages the service publishes, got {listing:?}"
    );
    for entry in published {
        let case = format!("a published package's id in {entry:?}");
        assert_package_id_shape(&member(entry, "PackageID", &case), &case);
    }
}
