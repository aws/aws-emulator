// SPDX-License-Identifier: CC0-1.0

//! How `ListStackInstancesForProvisionedProduct` refuses a `ProvisionedProductId` that names
//! no provisioned product this account holds, driven as awsJson1_1 requests through the same
//! `MultiServiceRouter` the production emulator mounts.
//!
//! The rule under test: Service Catalog words a not-found per OPERATION, so the stack-instances
//! read of a provisioned product reports HTTP 400 / `ResourceNotFoundException` with the
//! resource named by its modelled shape name as one CamelCase word, followed by the identifier
//! taken from the request — and the reads that word the same resource in prose keep their own
//! sentence, so neither operation reports the other's wording.
//!
//! The rows differ along the FORM of the identifier (its length at each modelled `Id` bound,
//! the character classes the modelled pattern admits, a minted-looking id) and along WHAT it
//! names (nothing at all, a provisioned product's name rather than its id, and two other
//! resource kinds' ids the account really holds), with the provisioned product the case really
//! launched as the control the same request is served from.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, create_portfolio, create_product, emulator, error_code, first_provisioning_artifact_id,
    message, seed_launch_path,
};

/// The longest `ProvisionedProductId` the model admits: `Id` is "len 1..100"
/// (`smithy_query query="operation" operation="ListStackInstancesForProvisionedProduct"`), so
/// an identifier of exactly this many characters is still the service's to resolve.
const LONGEST_ID: usize = 100;

/// The error this operation reports a provisioned product that did not resolve as
/// (`smithy_query query="operation" operation="ListStackInstancesForProvisionedProduct"`:
/// errors = InvalidParametersException | ResourceNotFoundException, both client, httpError 400).
const RESOURCE_NOT_FOUND: &str = "ResourceNotFoundException";

/// The sentence the STACK-INSTANCES read of a provisioned product reports a provisioned
/// product that did not resolve with: fixed text naming the resource by its modelled shape
/// name, then the one variable part — the identifier the request addressed it by, verbatim.
fn stack_instances_not_found_sentence(identifier: &str) -> String {
    format!("ProvisionedProduct not found: {identifier}")
}

/// The sentence the read that DESCRIBES a provisioned product reports the very same absence
/// with: the resource named in the two-word prose form instead. Kept here beside the one
/// above because the point of the case is that the two templates stay distinct.
fn describe_not_found_sentence(identifier: &str) -> String {
    format!("Provisioned product not found: {identifier}")
}

/// One `ListStackInstancesForProvisionedProduct` request by id.
async fn stack_instances(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    call(
        router,
        "ListStackInstancesForProvisionedProduct",
        &json!({"ProvisionedProductId": id}),
    )
    .await
}

/// One `DescribeProvisionedProduct` request by id.
async fn describe(router: &MultiServiceRouter, id: &str) -> (u16, Value) {
    call(router, "DescribeProvisionedProduct", &json!({"Id": id})).await
}

/// Every identifier that resolves to no provisioned product is refused with HTTP 400,
/// `ResourceNotFoundException` and this operation's own sentence, whatever the identifier's
/// form and whatever it names elsewhere — while the identifier of the provisioned product the
/// case launched is served.
#[tokio::test]
async fn the_stack_instances_read_words_an_unknown_provisioned_product_as_the_modelled_shape() {
    let router = emulator();
    let name = "stack-instances-unknown-pp";
    let portfolio_id =
        create_portfolio(&router, &format!("{name}-portfolio"), "acme", &[], name).await;
    let product_id = create_product(&router, &format!("{name}-product"), name).await;
    seed_launch_path(&router, &product_id, &portfolio_id).await;
    let provisioning_artifact_id = first_provisioning_artifact_id(&router, &product_id).await;

    let live_name = format!("{name}-live");
    let (status, provisioned) = call(
        &router,
        "ProvisionProduct",
        &json!({
            "ProductId": product_id,
            "ProvisioningArtifactId": provisioning_artifact_id,
            "ProvisionedProductName": live_name,
            "ProvisionToken": format!("{name}-provision"),
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "provisioning {live_name}: expected 200, got {status} with {provisioned}"
    );
    let record = provisioned["RecordDetail"].clone();
    let live_id = record["ProvisionedProductId"]
        .as_str()
        .unwrap_or_else(|| panic!("provisioning {live_name}: no ProvisionedProductId in {provisioned}"))
        .to_string();
    let record_id = record["RecordId"]
        .as_str()
        .unwrap_or_else(|| panic!("provisioning {live_name}: no RecordId in {provisioned}"))
        .to_string();

    // Rows differ along the form of the identifier and along what it names: each modelled
    // length bound, the character classes the modelled pattern `^[a-zA-Z0-9_\-]*$` admits, a
    // minted-looking id, this provisioned product's NAME (this read addresses it by id alone),
    // and the ids of two OTHER resource kinds the account really holds.
    let cases: Vec<(&str, String)> = vec![
        ("a minted-shape id nothing holds", "pp-4hc6tnmr2pxlb".to_string()),
        ("the shortest id the model admits", "p".to_string()),
        (
            "the longest id the model admits",
            format!("pp-{}", "k".repeat(LONGEST_ID - 3)),
        ),
        (
            "mixed case, digits, underscore and hyphen",
            "Absent_Provisioned-Product_7".to_string(),
        ),
        (
            "the provisioned product's name rather than its id",
            live_name.clone(),
        ),
        (
            "the id of the product it was provisioned from",
            product_id.clone(),
        ),
        (
            "the id of the record of its provisioning",
            record_id.clone(),
        ),
    ];

    for (case, identifier) in &cases {
        let (status, refused) = stack_instances(&router, identifier).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for {identifier:?}, got {status} with {refused}"
        );
        assert_eq!(
            error_code(&refused),
            RESOURCE_NOT_FOUND,
            "case {case:?}: expected {RESOURCE_NOT_FOUND} for {identifier:?}, got {refused}"
        );
        assert_eq!(
            message(&refused),
            stack_instances_not_found_sentence(identifier),
            "case {case:?}: expected {:?}, got {refused}",
            stack_instances_not_found_sentence(identifier)
        );

        // The same absence, read through the operation that DESCRIBES a provisioned product,
        // is worded the other way: the two templates are per operation, not per resource.
        let (status, described) = describe(&router, identifier).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected DescribeProvisionedProduct({identifier:?}) to be refused, \
             got {status} with {described}"
        );
        assert_eq!(
            message(&described),
            describe_not_found_sentence(identifier),
            "case {case:?}: expected {:?}, got {described}",
            describe_not_found_sentence(identifier)
        );
        assert_ne!(
            message(&described),
            message(&refused),
            "case {case:?}: the two reads must not share one not-found wording, both said {:?}",
            message(&refused)
        );
    }

    // The control: the identifier that DOES resolve takes the same request and is answered
    // with the stack instances that provisioned product was deployed as — none, because it is
    // not stack-set-backed — so the rows above are refused for the absence and nothing else.
    let (status, served) = stack_instances(&router, &live_id).await;
    assert_eq!(
        status, 200,
        "the control: an identifier that resolves must be served, got {status} with {served}"
    );
    let instances = served["StackInstances"].as_array().unwrap_or_else(|| {
        panic!("the control: expected a StackInstances list, got {served}")
    });
    assert!(
        instances.is_empty(),
        "the control: a provisioned product that is not stack-set-backed has no stack \
         instances, got {served}"
    );
}
