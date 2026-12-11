// SPDX-License-Identifier: CC0-1.0

//! What the software package catalog answers an operation addressed INSIDE a package whose
//! `{packageName}` label names no package the account holds.
//!
//! RULE: a package version lives inside the package the `{packageName}` path label names, so
//! every operation addressed at one resolves that OWNING package before it touches version
//! state — a `packageName` the catalog holds no package under leaves the request addressed at
//! nothing and is REFUSED, never answered as though the work had been done. Which refusal is
//! the operation's own model: the modelled `ResourceNotFoundException` (HTTP 404) where it
//! declares one, and the modelled `ValidationException` (HTTP 400) where it does not —
//! `smithy_query(query="operation",operation="DeletePackageVersion,CreatePackageVersion,
//! ListPackageVersions,GetPackageVersion,UpdatePackageVersion,
//! AssociateSbomWithPackageVersion")` is where each operation's error set comes from. The two
//! classes word the miss differently, and the catalog states each in its own words: a
//! not-found names the resource alone (`crate::state::missing_package_version_message`), while
//! a validation failure is about the request's own members and so names the member the
//! unresolved name arrived in (`crate::state::missing_package_validation_message`).
//!
//! The tables span what the rule generalises over:
//!
//! * the OPERATION — every implemented one addressed inside a package, over all four verbs
//!   the catalog binds (`DELETE`, `PUT`, `GET`, `PATCH`), and both halves of the error-set
//!   split;
//! * HOW the package comes to be absent — a name nothing ever created, a name whose package
//!   was created and then deleted, and a name differing from a held package's only in case
//!   (`PackageName` is case-sensitive, `pattern ^[a-zA-Z0-9-_.]+$`);
//! * the VERSION the request names — one the held package does hold and one it does not,
//!   because the parent is what decides, not the version.
//!
//! Every case also asserts that the refusal left the catalog alone: the package that IS held
//! still reads back whole, with its version, through `GetPackage` / `GetPackageVersion`.
//!
//! The counter-case is in the same test: with the owning package held, the same requests are
//! served (or refused at the VERSION level, which is a different answer), so a handler that
//! refused everything would fail here.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::state::{
    missing_package_validation_message, missing_package_version_message,
};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-east-1";

/// The package that IS held throughout, and the one version it holds: every refusal is
/// asserted to have left both untouched.
const HELD_PACKAGE: &str = "held-firmware";
/// See [`HELD_PACKAGE`].
const HELD_VERSION: &str = "1.0.0";

/// A SigV4 `Authorization` header whose credential scope names the `iot` signing name: the
/// scope is how the router picks the claiming service.
fn signed_for_iot() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTIOT/20260101/{REGION}/iot/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000"
    )
}

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_code: Option<String>,
    body: Value,
}

impl Reply {
    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// The emulator under test: ONE shared engine with the IoT service mounted on it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signature verification is the front door's concern: the credential scope is what
        // routes a request to the claiming service here.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<Value>) -> Reply {
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(&value).expect("a request body serializes")
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://iot.{REGION}.amazonaws.com{path}"))
            .header("authorization", signed_for_iot())
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply {
            status,
            error_code,
            body,
        }
    }

    /// `CreatePackage`: `PUT /packages/{packageName}`.
    async fn create_package(&self, package: &str) -> Reply {
        self.call("PUT", &format!("/packages/{package}"), Some(json!({})))
            .await
    }

    /// `DeletePackage`: `DELETE /packages/{packageName}`.
    async fn delete_package(&self, package: &str) -> Reply {
        self.call("DELETE", &format!("/packages/{package}"), None)
            .await
    }

    /// `GetPackage`: `GET /packages/{packageName}`.
    async fn get_package(&self, package: &str) -> Reply {
        self.call("GET", &format!("/packages/{package}"), None).await
    }

    /// `CreatePackageVersion`: `PUT /packages/{packageName}/versions/{versionName}`.
    async fn create_version(&self, package: &str, version: &str) -> Reply {
        self.call(
            "PUT",
            &format!("/packages/{package}/versions/{version}"),
            Some(json!({})),
        )
        .await
    }

    /// `GetPackageVersion`: `GET /packages/{packageName}/versions/{versionName}`.
    async fn get_version(&self, package: &str, version: &str) -> Reply {
        self.call(
            "GET",
            &format!("/packages/{package}/versions/{version}"),
            None,
        )
        .await
    }
}

/// Which of the catalog's two refusals an operation's own model lets it state for an
/// unresolved package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    /// The operation models no not-found error, so the unresolved `packageName` member is
    /// stated as its `ValidationException` (HTTP 400).
    Validation,
    /// The operation models `ResourceNotFoundException` (HTTP 404), which is how it states a
    /// version the catalog does not hold — a missing owning package included.
    NotFound,
}

impl Refusal {
    /// The status and `x-amzn-errortype` this refusal is carried by.
    fn wire(self) -> (u16, &'static str) {
        match self {
            Self::Validation => (400, "ValidationException"),
            Self::NotFound => (404, "ResourceNotFoundException"),
        }
    }

    /// The sentence this refusal states an unresolved `package` (naming `version`) with.
    fn message(self, package: &str, version: &str) -> String {
        match self {
            Self::Validation => missing_package_validation_message(package),
            Self::NotFound => missing_package_version_message(package, version),
        }
    }
}

/// One operation addressed inside a package: how it is driven on the wire, and which refusal
/// its model lets it state.
struct Addressed {
    case: &'static str,
    method: &'static str,
    /// The modelled URI with `{package}` and `{version}` left to fill in.
    uri: &'static str,
    /// The request body, for the operations that take one.
    body: Option<Value>,
    refusal: Refusal,
}

impl Addressed {
    fn path(&self, package: &str, version: &str) -> String {
        self.uri
            .replace("{package}", package)
            .replace("{version}", version)
    }
}

/// Every IMPLEMENTED operation addressed inside a package, with the refusal its own error set
/// admits. `DisassociateSbomFromPackageVersion` and `ListSbomValidationResults` are the two
/// others the model binds there; both are still scaffolds answering 501, so they are left to
/// their own stub issues rather than pinned here.
fn addressed_operations() -> Vec<Addressed> {
    vec![
        Addressed {
            case: "DeletePackageVersion",
            method: "DELETE",
            uri: "/packages/{package}/versions/{version}",
            body: None,
            refusal: Refusal::Validation,
        },
        Addressed {
            case: "CreatePackageVersion",
            method: "PUT",
            uri: "/packages/{package}/versions/{version}",
            body: Some(json!({})),
            refusal: Refusal::Validation,
        },
        Addressed {
            case: "ListPackageVersions",
            method: "GET",
            uri: "/packages/{package}/versions",
            body: None,
            refusal: Refusal::Validation,
        },
        Addressed {
            case: "GetPackageVersion",
            method: "GET",
            uri: "/packages/{package}/versions/{version}",
            body: None,
            refusal: Refusal::NotFound,
        },
        Addressed {
            case: "UpdatePackageVersion",
            method: "PATCH",
            uri: "/packages/{package}/versions/{version}",
            body: Some(json!({ "description": "a description the update carries" })),
            refusal: Refusal::NotFound,
        },
        Addressed {
            case: "AssociateSbomWithPackageVersion",
            method: "PUT",
            uri: "/packages/{package}/versions/{version}/sbom",
            body: Some(json!({
                "sbom": {
                    "s3Location": {
                        "bucket": "sbom-bucket",
                        "key": "sboms/v1.spdx.json",
                        "version": "1HL4kqtJlcpXroDTDmk"
                    }
                }
            })),
            refusal: Refusal::NotFound,
        },
    ]
}

/// RULE: an operation addressed inside a package resolves the owning package first, so a
/// `packageName` the catalog holds no package under is refused with the operation's own
/// modelled error — never answered as though it had done its work — and nothing of the
/// catalog changes.
#[tokio::test]
async fn an_operation_inside_a_package_is_refused_when_the_package_is_not_held() {
    let emulator = Emulator::new();

    // The package that is HELD: the counter-case below, and what every refusal is asserted to
    // have left alone.
    assert_eq!(
        emulator.create_package(HELD_PACKAGE).await.status,
        200,
        "the held package must be creatable"
    );
    assert_eq!(
        emulator.create_version(HELD_PACKAGE, HELD_VERSION).await.status,
        200,
        "the held package's version must be creatable"
    );

    // A package created and then DELETED: absent for the same reason as one never created,
    // reached by the path a reconciling client takes.
    let deleted = "deleted-firmware";
    assert_eq!(
        emulator.create_package(deleted).await.status,
        200,
        "the package to be deleted must be creatable"
    );
    assert_eq!(
        emulator.delete_package(deleted).await.status,
        200,
        "an empty package must be deletable"
    );

    // How a package name comes to name no package: never created, created then deleted, and a
    // spelling differing from a held one only in case.
    let absent: [(&str, &str); 4] = [
        ("a name nothing ever created", "never-created"),
        ("the shortest legal name, uncreated", "a"),
        ("a name whose package was deleted", deleted),
        (
            "a held package's name in another case",
            "Held-Firmware",
        ),
    ];

    // The version the request names: one the HELD package holds and one it does not. The
    // parent is what decides, so both must be refused the same way.
    let versions: [(&str, &str); 2] = [
        ("a version the held package holds", HELD_VERSION),
        ("a version nothing created", "9.9.9"),
    ];

    for operation in addressed_operations() {
        for (absence, package) in absent {
            for (version_case, version) in versions {
                let case = format!("{} / {absence} / {version_case}", operation.case);
                let refused = emulator
                    .call(
                        operation.method,
                        &operation.path(package, version),
                        operation.body.clone(),
                    )
                    .await;
                let (status, code) = operation.refusal.wire();
                assert_eq!(
                    (refused.status, refused.error_code.as_deref()),
                    (status, Some(code)),
                    "case {case:?}: expected {status} {code}, got {:?}",
                    refused
                );
                assert_eq!(
                    refused.message(),
                    operation.refusal.message(package, version),
                    "case {case:?}: expected the catalog's wording for an unresolved \
                     package, got {:?}",
                    refused.body
                );

                // The refusal created nothing: the name still names no package.
                let read = emulator.get_package(package).await;
                assert_eq!(
                    (read.status, read.error_code.as_deref()),
                    (404, Some("ResourceNotFoundException")),
                    "case {case:?}: the refused request must leave the name unheld, got {read:?}"
                );
                // ... and removed nothing: the package that IS held still reads back whole.
                assert_eq!(
                    emulator.get_package(HELD_PACKAGE).await.status,
                    200,
                    "case {case:?}: the refused request must leave the held package alone"
                );
                assert_eq!(
                    emulator.get_version(HELD_PACKAGE, HELD_VERSION).await.status,
                    200,
                    "case {case:?}: the refused request must leave the held version alone"
                );
            }
        }
    }
}

/// The counter-case: with the owning package HELD, the same requests are answered — so the
/// refusal above is the parent's absence and not a handler that refuses everything.
///
/// A version the package does not hold is a different answer per operation, which is the other
/// half of the split: the `@idempotent` delete that models no not-found error answers 200
/// (there is nothing left to remove), while a reader of that version answers its modelled
/// `ResourceNotFoundException`.
#[tokio::test]
async fn the_same_requests_are_served_while_the_owning_package_is_held() {
    let emulator = Emulator::new();
    assert_eq!(
        emulator.create_package(HELD_PACKAGE).await.status,
        200,
        "the held package must be creatable"
    );
    assert_eq!(
        emulator.create_version(HELD_PACKAGE, HELD_VERSION).await.status,
        200,
        "the held package's version must be creatable"
    );

    // Read, list and update the version the package holds: every one is served.
    for (case, method, uri, body) in [
        (
            "GetPackageVersion",
            "GET",
            format!("/packages/{HELD_PACKAGE}/versions/{HELD_VERSION}"),
            None,
        ),
        (
            "ListPackageVersions",
            "GET",
            format!("/packages/{HELD_PACKAGE}/versions"),
            None,
        ),
        (
            "UpdatePackageVersion",
            "PATCH",
            format!("/packages/{HELD_PACKAGE}/versions/{HELD_VERSION}"),
            Some(json!({ "description": "served while the package is held" })),
        ),
    ] {
        let served = emulator.call(method, &uri, body).await;
        assert_eq!(
            served.status, 200,
            "case {case:?}: expected the request to be served while the package is held, \
             got {served:?}"
        );
    }

    // A VERSION the held package does not hold: the delete is the idempotent 200 its model
    // leaves it, and the read of the same pair is the modelled not-found.
    let absent_version = "9.9.9";
    let deleted = emulator
        .call(
            "DELETE",
            &format!("/packages/{HELD_PACKAGE}/versions/{absent_version}"),
            None,
        )
        .await;
    assert_eq!(
        deleted.status, 200,
        "case \"DeletePackageVersion / a version the held package does not hold\": expected \
         the idempotent 200, got {deleted:?}"
    );
    let read = emulator.get_version(HELD_PACKAGE, absent_version).await;
    assert_eq!(
        (read.status, read.error_code.as_deref()),
        (404, Some("ResourceNotFoundException")),
        "case \"GetPackageVersion / a version the held package does not hold\": expected the \
         modelled not-found, got {read:?}"
    );
    assert_eq!(
        read.message(),
        missing_package_version_message(HELD_PACKAGE, absent_version),
        "case \"GetPackageVersion / a version the held package does not hold\": expected the \
         version-level wording, got {:?}",
        read.body
    );
}
