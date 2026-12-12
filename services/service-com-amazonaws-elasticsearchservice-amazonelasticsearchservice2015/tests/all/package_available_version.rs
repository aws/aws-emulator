// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for ONE rule of this API's package record, driven as real restJson1
//! requests through the router.
//!
//! RULE: `PackageDetails$AvailablePackageVersion` is the version of the package's content
//! that is IN PLACE — the version a read of the package reports and a domain association
//! of it would pick up. That is the newest revision once its copy has landed, and the
//! revision BEFORE it while a newer copy is still in flight, because a revision being
//! copied is not available yet; only a package whose FIRST copy has not landed reports
//! none.
//!
//! ```text
//! smithy_query(query="shape",shape="PackageDetails",model_path="services/service-com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015/smithy-model/com-amazonaws-elasticsearchservice-amazonelasticsearchservice2015.json")
//! ```
//!
//! The rows differ along what the rule generalises over: how many revisions the package's
//! content has had (one, two, three) and whether the newest of them is still being copied
//! or in place. A row whose newest revision is in flight is asserted on the answer of the
//! call that started that copy — which is the state that call reports — and one whose copy
//! has landed on a later read of the record, so both the write paths and the read path are
//! covered.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{call_in, router, Answer};

/// The Region every call below is signed for.
const REGION: &str = "us-west-2";

/// How often the record is looked at again while the clock still owes it a copy, and how
/// long that looking goes on. The copy span belongs to the service, so nothing here sleeps
/// on its behalf: the wait is on the CONDITION, and the deadline is a generous ceiling on
/// the wait and nothing else.
const LOOK: Duration = Duration::from_millis(20);
/// See [`LOOK`].
const SETTLES_BY: Duration = Duration::from_secs(120);

/// The status a package carries once its content is in place.
const AVAILABLE: &str = "AVAILABLE";

/// The status a package carries while its content is being copied.
const COPYING: &str = "COPYING";

/// `CreatePackage`: `POST /2015-01-01/packages`.
async fn create_package(router: &MultiServiceRouter, name: &str) -> Answer {
    call_in(
        router,
        REGION,
        "POST",
        "/2015-01-01/packages",
        Some(&json!({
            "PackageName": name,
            "PackageType": "TXT-DICTIONARY",
            "PackageSource": {"S3BucketName": "pkg-bucket", "S3Key": "v1.txt"},
        })),
    )
    .await
}

/// `UpdatePackage`: `POST /2015-01-01/packages/update` — the call that imports the next
/// revision of a package's content.
async fn update_package(router: &MultiServiceRouter, package_id: &str, revision: u32) -> Answer {
    call_in(
        router,
        REGION,
        "POST",
        "/2015-01-01/packages/update",
        Some(&json!({
            "PackageID": package_id,
            "PackageSource": {
                "S3BucketName": "pkg-bucket",
                "S3Key": format!("v{revision}.txt"),
            },
        })),
    )
    .await
}

/// The `PackageDetails` of an accepted answer, with the case named on failure.
fn details(answer: &Answer, case: &str) -> Value {
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the call must answer 200, got {} {}",
        answer.status, answer.body
    );
    answer.at(case, "/PackageDetails").clone()
}

/// The one `PackageDetails` the listing reports for `package_id`.
async fn described(router: &MultiServiceRouter, package_id: &str, case: &str) -> Value {
    let answer = call_in(
        router,
        REGION,
        "POST",
        "/2015-01-01/packages/describe",
        Some(&json!({"Filters": [{"Name": "PackageID", "Value": [package_id]}]})),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: the describe must answer 200, got {} {}",
        answer.status, answer.body
    );
    answer
        .at(case, "/PackageDetailsList/0")
        .clone()
}

/// Look again until the listing reports `package_id` `AVAILABLE` — the condition the copy
/// span owes — and answer with the record it reports then.
async fn settled(router: &MultiServiceRouter, package_id: &str, case: &str) -> Value {
    let deadline = Instant::now() + SETTLES_BY;
    loop {
        let reported = described(router, package_id, case).await;
        if reported.pointer("/PackageStatus") == Some(&json!(AVAILABLE)) {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the copy never landed, last reported {reported}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// One row: how many revisions of the package's content have been imported, whether the
/// newest of them is still being copied, and the version the record must then report as
/// available.
struct Row {
    case: &'static str,
    revisions: u32,
    landed: bool,
    available: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the create's content still being copied",
            revisions: 1,
            landed: false,
            available: None,
        },
        Row {
            case: "the create's content in place",
            revisions: 1,
            landed: true,
            available: Some("v1"),
        },
        Row {
            case: "a second revision still being copied",
            revisions: 2,
            landed: false,
            available: Some("v1"),
        },
        Row {
            case: "the second revision in place",
            revisions: 2,
            landed: true,
            available: Some("v2"),
        },
        Row {
            case: "a third revision still being copied",
            revisions: 3,
            landed: false,
            available: Some("v2"),
        },
        Row {
            case: "the third revision in place",
            revisions: 3,
            landed: true,
            available: Some("v3"),
        },
    ]
}

#[tokio::test]
async fn the_available_version_is_the_revision_whose_content_is_in_place() {
    let router = router();

    for (index, row) in rows().into_iter().enumerate() {
        // Every row runs on its own package, so one row's revisions are not another's
        // precondition.
        let name = format!("available-version-{index}");
        let mut reported = details(&create_package(&router, &name).await, row.case);
        let package_id = reported
            .pointer("/PackageID")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {:?}: expected a PackageID, got {reported}", row.case))
            .to_string();
        for revision in 2..=row.revisions {
            // A revision is imported onto content that is in place, so each one waits for
            // the copy before it to land and is then imported.
            settled(&router, &package_id, row.case).await;
            reported = details(&update_package(&router, &package_id, revision).await, row.case);
        }
        if row.landed {
            reported = settled(&router, &package_id, row.case).await;
        }

        assert_eq!(
            reported.pointer("/PackageStatus"),
            Some(&json!(if row.landed { AVAILABLE } else { COPYING })),
            "case {:?}: expected the status of the newest revision, got {reported}",
            row.case
        );
        assert_eq!(
            reported
                .pointer("/AvailablePackageVersion")
                .and_then(Value::as_str),
            row.available,
            "case {:?}: expected the version in place to be {:?}, got {reported}",
            row.case,
            row.available
        );
    }
}
