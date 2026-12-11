// SPDX-License-Identifier: CC0-1.0

//! The scaffold census entry of `ListStackInstancesForProvisionedProduct`, against what that
//! operation answers.
//!
//! A scaffolded operation carries one marker line in its handler — the machine-readable
//! record of which operations are still stubs — and answers HTTP 501 `NotImplemented`. The
//! two halves have to agree, and this operation is implemented: its handler carries no
//! marker, and an identifier nothing is provisioned under is answered with the refusal the
//! model declares for it rather than with a stub's 501.

use std::fs;
use std::path::Path;

use serde_json::json;

use crate::harness::{call, emulator, error_code};

/// The line a scaffolded handler carries, as the census greps for it. Written here as a
/// value rather than as a comment so this suite is not itself a census entry.
const SCAFFOLD_MARKER: &str = "//! SCAFFOLDED, NOT IMPLEMENTED:";

/// The handler module of the operation under test.
const MODULE: &str = "list_stack_instances_for_provisioned_product";

/// Whether the handler of the operation whose module is `module` still carries the scaffold
/// marker.
fn is_scaffolded(module: &str) -> bool {
    let handler = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join("ops")
        .join(format!("{module}.rs"));
    let source = fs::read_to_string(&handler)
        .unwrap_or_else(|error| panic!("read {}: {error}", handler.display()));
    source
        .lines()
        .any(|line| line.starts_with(SCAFFOLD_MARKER))
}

/// The stack-instance read is off the census, and refuses an identifier nothing is
/// provisioned under as the resource it failed to address.
#[tokio::test]
async fn the_stack_instance_read_is_off_the_scaffold_census() {
    assert!(
        !is_scaffolded(MODULE),
        "ListStackInstancesForProvisionedProduct is implemented, so its handler carries no \
         census marker"
    );
    let router = emulator();
    let (status, body) = call(
        &router,
        "ListStackInstancesForProvisionedProduct",
        &json!({"ProvisionedProductId": "pp-000000000000"}),
    )
    .await;
    assert_eq!(
        status, 400,
        "an id nothing is provisioned under is the modelled not-found, got {status} with {body}"
    );
    assert_eq!(
        error_code(&body),
        "ResourceNotFoundException",
        "an id nothing is provisioned under is the modelled not-found, got {body}"
    );
}
