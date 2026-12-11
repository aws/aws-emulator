// SPDX-License-Identifier: CC0-1.0

//! A managed product's SUMMARY is a different text from its display name, end to end
//! over the wire.
//!
//! `ManagedProductDescriptor$ProductTitle` is "the display name for the managed rule
//! group" and `ManagedProductDescriptor$ProductDescription` "a short description of the
//! managed rule group"
//! (`smithy_query(query="shape",shape="ManagedProductDescriptor")`): two DISTINCT
//! members, each `@length(min 1)`. The RULE asserted here is what that makes a
//! descriptor: every published product carries the summary its publisher states ABOUT
//! the rule group, and never its display name standing in for one — so a client that
//! renders, filters or searches the summary can tell two products apart by it, and one
//! that renders both members reads two different texts.
//!
//! The table is the WHOLE published catalogue — both vendor families, one row per
//! product — crossed with both `Scope` namespaces and both operations that report a
//! managed product, so a product no issue of this catalogue cited is a row like any
//! other. Nothing here reads the catalogue's own summary back as the expectation: what
//! is asserted of each reported text is that it is not that product's title and carries
//! more than a display name's worth of words.
//!
//! Every call goes through the router's front door (the `Waf` harness in
//! [`crate::web_acl_lifecycle`]), the same door an SDK uses.

use serde_json::{json, Value};

use crate::managed_products::reported;
use crate::web_acl_lifecycle::Waf;

/// The two namespaces a request can be made in (`Scope`'s declared values): a managed
/// product is a vendor's publication, so the same products are reported in either.
const SCOPES: [&str; 2] = ["REGIONAL", "CLOUDFRONT"];

/// How many words of prose a short description of a rule group carries at the least.
///
/// A display name is a label — "Core rule set (CRS)", "API Security Rules" — while a
/// summary is a sentence ABOUT the group, so a text this short is a name rather than a
/// description. The floor is deliberately low: what is asserted is the KIND of text,
/// not any particular wording.
const FEWEST_WORDS_OF_PROSE: usize = 6;

/// Every descriptor the operation `describe` reports in `scope`, for the request body
/// that operation takes.
async fn described(waf: &Waf, describe: &str, scope: &str, vendor: Option<&str>) -> Vec<Value> {
    let mut request = json!({ "Scope": scope });
    if let Some(vendor) = vendor {
        request["VendorName"] = json!(vendor);
    }
    reported(&waf.ok(describe, request).await)
}

/// The two members under test, as the reported descriptor carries them; both must be
/// there, because the model declares each `@length(min 1)`.
fn title_and_summary(product: &Value, case: &str) -> (String, String) {
    let text = |member: &str| {
        product[member]
            .as_str()
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| {
                panic!("case {case:?}: every descriptor carries {member}, got {product}")
            })
            .to_string()
    };
    (text("ProductTitle"), text("ProductDescription"))
}

/// RULE: every published managed product's `ProductDescription` is the publisher's
/// description OF the rule group — a text distinct from the `ProductTitle` display name
/// beside it — in both namespaces and through both describes.
#[tokio::test]
async fn every_published_products_summary_is_not_its_display_name() {
    let waf = Waf::new();
    let mut products = 0_usize;
    for scope in SCOPES {
        // The whole catalogue, then the same products as the per-vendor describe reports
        // them: one row per product per operation.
        let all = described(&waf, "DescribeAllManagedProducts", scope, None).await;
        assert!(
            !all.is_empty(),
            "case {scope:?}: the catalogue must publish products for this table to span \
             the class, got {all:?}"
        );
        let mut rows: Vec<(String, Value)> = all
            .iter()
            .map(|product| (format!("{scope}/DescribeAllManagedProducts"), product.clone()))
            .collect();
        let vendors: Vec<String> = all
            .iter()
            .filter_map(|product| product["VendorName"].as_str().map(str::to_string))
            .collect();
        for vendor in vendors {
            for product in described(
                &waf,
                "DescribeManagedProductsByVendor",
                scope,
                Some(&vendor),
            )
            .await
            {
                rows.push((
                    format!("{scope}/DescribeManagedProductsByVendor/{vendor}"),
                    product,
                ));
            }
        }

        for (operation, product) in rows {
            let name = product["ManagedRuleSetName"].as_str().unwrap_or_default();
            let case = format!("{operation}/{name}");
            let (title, summary) = title_and_summary(&product, &case);
            assert_ne!(
                summary, title,
                "case {case:?}: the summary is a description OF the rule group, not its \
                 display name, got {summary:?} for both members"
            );
            // A seller may open its description with the product's name, so what says
            // the member was not backfilled from the title is that the two texts differ
            // and that the description reads as prose about the group.
            let words = summary.split_whitespace().count();
            assert!(
                words >= FEWEST_WORDS_OF_PROSE,
                "case {case:?}: a short description of the rule group carries at least \
                 {FEWEST_WORDS_OF_PROSE} words, got {words} in {summary:?}"
            );
            products += 1;
        }
    }
    assert!(
        products > 0,
        "the table must read at least one published product, got none"
    );
}
