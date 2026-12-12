// SPDX-License-Identifier: CC0-1.0

//! Cover for the IDENTITY the hardware catalog publishes each configuration under,
//! driven over the wire through the same front door as every other suite (the harness
//! in [`crate::site_and_outpost_lifecycle`]).
//!
//! The rule under test, stated once and then exercised over a SET of inputs: a
//! `CatalogItemId` is a `SkuCode` the catalog PUBLISHES for one hardware
//! configuration, carried as that configuration's own published datum rather than
//! computed from its figures — so every published configuration has one of the
//! modelled `SkuCode` form, no two share one, the code a caller holds keeps naming
//! the same hardware however the catalog is read, the catalog's stable served order is
//! the ascending order of those codes (which is what a `NextToken` names a position
//! in), and a well-formed code the catalog publishes nothing under is a 404
//! `NotFoundException` rather than some other configuration.
//!
//! Which codes the catalog publishes is service-owned reference data — the model
//! declares the catalog's contents nowhere — so the rows of [`PUBLISHED_HARDWARE`]
//! pin the published codes against drift: a configuration's identity must not move
//! when a figure of its hardware is re-measured, which is exactly what a code computed
//! from those figures would do.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::site_and_outpost_lifecycle::{query_value, segment, text, Outposts};

/// `ListCatalogItems`' route.
const CATALOG_ROUTE: &str = "/catalog/items";

/// The modelled `MaxResults1000` maximum (range 1..1000), so one call exhausts the
/// catalog.
const WHOLE_CATALOG: &str = "?MaxResults=1000";

/// The modelled `CatalogItemClass` values (`RACK` | `SERVER`), as
/// `smithy_query(query="shape", shape="CatalogItemClass")` reports them.
const ITEM_CLASSES: &[&str] = &["RACK", "SERVER"];

/// The modelled `SupportedStorageEnum` values, from the same model.
const STORAGE_OPTIONS: &[&str] = &["EBS", "S3"];

/// Well-formed `SkuCode`s — the modelled pattern `^OR-[A-Z0-9]{7}$` — that the
/// catalog is expected to publish nothing under. Every row is checked against the
/// published catalog itself before it is used, so a case cannot quietly start naming
/// a published configuration.
const UNPUBLISHED_SKUS: &[&str] = &["OR-0000000", "OR-ZZZZZZZ", "OR-1A2B3C4", "OR-9Z8Y7X6"];

/// How far a reported `PowerKva` may sit from the figure the catalog publishes: the
/// member is a `Float`, so the `6.39` of a published row reaches the wire as the
/// nearest single-precision value.
const POWER_TOLERANCE: f64 = 1e-4;

/// One published configuration, as the catalog publishes it: the `SkuCode` it is
/// published under and the hardware that code names.
struct PublishedHardware {
    /// The published `SkuCode`.
    sku: &'static str,
    /// `ItemClass`, `PowerKva` and `WeightLbs` of the hardware the code names.
    class: &'static str,
    power_kva: f64,
    weight_lbs: i64,
    /// Its EC2 capacity, as `(family, max size, quantity)` triples in the order the
    /// item reports them.
    capacities: &'static [(&'static str, &'static str, &'static str)],
}

/// Published codes and the hardware each one names, which the catalog must keep
/// publishing under exactly that code: an identity a caller holds, quotes and orders
/// by does not move when the hardware's figures are re-measured.
///
/// Service-owned reference data (the model declares no catalog contents), so the rows
/// are the catalog's own published codes; they are the first two the catalog serves,
/// because the served order is the ascending order of the published codes.
const PUBLISHED_HARDWARE: &[PublishedHardware] = &[
    PublishedHardware {
        sku: "OR-FWTFFXJ",
        class: "RACK",
        power_kva: 6.39,
        weight_lbs: 1328,
        capacities: &[("c5", "24xlarge", "1")],
    },
    PublishedHardware {
        sku: "OR-G4Q39QN",
        class: "RACK",
        power_kva: 13.3,
        weight_lbs: 1432,
        capacities: &[("m7i", "48xlarge", "2"), ("r7i", "48xlarge", "5")],
    },
];

/// Whether `id` is of the modelled `SkuCode` form `^OR-[A-Z0-9]{7}$`.
fn is_sku_code(id: &str) -> bool {
    match id.strip_prefix("OR-") {
        Some(body) => {
            body.len() == 7
                && body
                    .bytes()
                    .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
        }
        None => false,
    }
}

/// The `CatalogItems` of one answer.
fn items(output: &Value) -> Vec<Value> {
    output
        .get("CatalogItems")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// `ListCatalogItems` with `query` appended to its route, requiring HTTP 200.
async fn list(outposts: &Outposts, query: &str) -> Value {
    outposts
        .ok("GET", &format!("{CATALOG_ROUTE}{query}"), None)
        .await
}

/// The whole published catalog, in the order the service serves it.
async fn catalog(outposts: &Outposts) -> Vec<Value> {
    items(&list(outposts, WHOLE_CATALOG).await)
}

/// The published `CatalogItemId` of every item, in the order they were reported.
fn skus(catalog: &[Value]) -> Vec<String> {
    catalog
        .iter()
        .map(|item| text(item, "CatalogItemId"))
        .collect()
}

/// The catalog as a lookup from published code to the item published under it.
fn by_sku(catalog: &[Value]) -> BTreeMap<String, Value> {
    catalog
        .iter()
        .map(|item| (text(item, "CatalogItemId"), item.clone()))
        .collect()
}

/// `GetCatalogItem` on `sku`, requiring HTTP 200, answering the `CatalogItem`.
async fn get_item(outposts: &Outposts, sku: &str) -> Value {
    outposts
        .ok("GET", &format!("/catalog/item/{}", segment(sku)), None)
        .await
        .get("CatalogItem")
        .cloned()
        .unwrap_or(Value::Null)
}

/// Every family the catalog carries capacity of, in the order it first reports each.
fn published_families(catalog: &[Value]) -> Vec<String> {
    let mut families: Vec<String> = Vec::new();
    for item in catalog {
        for capacity in item
            .get("EC2Capacities")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
        {
            let family = text(&capacity, "Family");
            if !families.contains(&family) {
                families.push(family);
            }
        }
    }
    families
}

/// Every published configuration carries a published `SkuCode` of the modelled form,
/// no two share one, and the catalog is served in the ascending order of those codes —
/// checked over the WHOLE catalog, and over every page size the catalog can be cut
/// into, not over one row.
#[tokio::test]
async fn the_catalog_publishes_one_modelled_sku_code_per_configuration() {
    let outposts = Outposts::new();
    let published = catalog(&outposts).await;
    assert!(
        published.len() > 1,
        "the service publishes a catalog of configurations, got {published:?}"
    );

    let reported = skus(&published);
    for sku in &reported {
        assert!(
            is_sku_code(sku),
            "case {sku:?}: every published configuration carries a modelled SkuCode, got \
             {reported:?}"
        );
    }
    let distinct = by_sku(&published);
    assert_eq!(
        distinct.len(),
        reported.len(),
        "no two configurations are published under one SkuCode, got {reported:?}"
    );

    let ascending: Vec<String> = distinct.keys().cloned().collect();
    assert_eq!(
        reported, ascending,
        "the catalog's served order is the ascending order of the published SkuCodes"
    );
    assert_eq!(
        skus(&catalog(&outposts).await),
        reported,
        "the same call publishes the same configurations under the same codes every time"
    );

    // A page boundary names a position in that one published order, so paging at any
    // size visits the configurations in it — over a table of sizes spanning one item
    // per page, several, and more than the catalog holds.
    for size in [1usize, 2, 7, reported.len(), reported.len() + 1] {
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        for _ in 0..=reported.len() {
            let query = match &token {
                Some(token) => {
                    format!("?MaxResults={size}&NextToken={}", query_value(token))
                }
                None => format!("?MaxResults={size}"),
            };
            let page = list(&outposts, &query).await;
            walked.extend(skus(&items(&page)));
            match page.get("NextToken").and_then(Value::as_str) {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
        }
        assert_eq!(
            walked, reported,
            "case page size {size}: paging must visit the published codes in the published \
             order"
        );
    }
}

/// A published code names one configuration however the catalog is read: under every
/// narrowing the operation models, and through `GetCatalogItem`, the code reports the
/// same hardware the whole catalog publishes it for.
#[tokio::test]
async fn a_published_sku_code_names_the_same_configuration_however_it_is_read() {
    let outposts = Outposts::new();
    let published = catalog(&outposts).await;
    let whole = by_sku(&published);
    let families = published_families(&published);
    assert!(
        families.len() > 1,
        "the catalog must carry capacity of several families, got {families:?}"
    );

    // The narrowings: no filter, each modelled class, each modelled storage option,
    // and the first, a middle and the last family the catalog publishes capacity of.
    let mut narrowings: Vec<String> = vec![String::new()];
    narrowings.extend(
        ITEM_CLASSES
            .iter()
            .map(|class| format!("&ItemClassFilter={class}")),
    );
    narrowings.extend(
        STORAGE_OPTIONS
            .iter()
            .map(|option| format!("&SupportedStorageFilter={option}")),
    );
    for index in [0, families.len() / 2, families.len() - 1] {
        narrowings.push(format!("&EC2FamilyFilter={}", families[index]));
    }

    let mut narrowed_items = 0usize;
    for narrowing in &narrowings {
        let selected = items(&list(&outposts, &format!("{WHOLE_CATALOG}{narrowing}")).await);
        narrowed_items += selected.len();
        for item in &selected {
            let sku = text(item, "CatalogItemId");
            let case = format!("{narrowing} item {sku}");
            assert_eq!(
                Some(item),
                whole.get(&sku),
                "case {case:?}: a narrowed read reports the configuration the whole catalog \
                 publishes under that code, got {item:?}"
            );
        }
    }

    assert!(
        narrowed_items >= whole.len(),
        "the narrowings must read every published configuration at least once, got \
         {narrowed_items} items read over {} published",
        whole.len()
    );

    // The same identity reads the configuration back one at a time, for every code the
    // catalog publishes.
    for (sku, item) in &whole {
        let read = get_item(&outposts, sku).await;
        assert_eq!(
            &read, item,
            "case {sku:?}: the published code must read back the configuration the catalog \
             publishes under it, got {read:?}"
        );
    }
}

/// The hardware each published code names is the catalog's published reference data,
/// and a well-formed code the catalog publishes nothing under names no configuration
/// at all.
#[tokio::test]
async fn each_published_code_names_the_hardware_the_catalog_publishes_it_for() {
    let outposts = Outposts::new();
    let published = catalog(&outposts).await;
    let whole = by_sku(&published);
    let order = skus(&published);

    for (position, row) in PUBLISHED_HARDWARE.iter().enumerate() {
        let case = row.sku;
        let item = whole
            .get(case)
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the catalog must publish this code, got {order:?}"));
        assert_eq!(
            get_item(&outposts, case).await,
            item,
            "case {case:?}: the published code reads back the catalog's own entry"
        );
        assert_eq!(
            text(&item, "ItemClass"),
            row.class,
            "case {case:?}: expected ItemClass {:?}, got {item:?}",
            row.class
        );
        let power = item.get("PowerKva").and_then(Value::as_f64).unwrap_or(0.0);
        assert!(
            (power - row.power_kva).abs() < POWER_TOLERANCE,
            "case {case:?}: expected PowerKva {}, got {power}",
            row.power_kva
        );
        assert_eq!(
            item.get("WeightLbs").and_then(Value::as_i64),
            Some(row.weight_lbs),
            "case {case:?}: expected WeightLbs {}, got {item:?}",
            row.weight_lbs
        );
        let reported: Vec<(String, String, String)> = item
            .get("EC2Capacities")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|capacity| {
                (
                    text(capacity, "Family"),
                    text(capacity, "MaxSize"),
                    text(capacity, "Quantity"),
                )
            })
            .collect();
        let expected: Vec<(String, String, String)> = row
            .capacities
            .iter()
            .map(|(family, max_size, quantity)| {
                (
                    (*family).to_string(),
                    (*max_size).to_string(),
                    (*quantity).to_string(),
                )
            })
            .collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the EC2 capacity the catalog publishes for this code"
        );
        // The served order is the ascending order of the published codes, so these
        // codes are served at the positions their own codes put them in.
        assert_eq!(
            order.get(position).map(String::as_str),
            Some(case),
            "case {case:?}: expected position {position} of the published order, got {order:?}"
        );
    }

    for candidate in UNPUBLISHED_SKUS {
        assert!(
            !whole.contains_key(*candidate),
            "case {candidate:?}: this row must name a code the catalog publishes nothing under, \
             got {order:?}"
        );
        let reply = outposts
            .call("GET", &format!("/catalog/item/{}", segment(candidate)), None)
            .await;
        assert_eq!(
            (reply.status, reply.error_code.as_str()),
            (404, "NotFoundException"),
            "case {candidate:?}: a code the catalog publishes nothing under names no \
             configuration, got {} {} {}",
            reply.status,
            reply.error_code,
            reply.body
        );
    }
}
