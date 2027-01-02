// SPDX-License-Identifier: CC0-1.0

//! WHICH published products a license endpoint meters licences for.
//!
//! A metered product of an endpoint is one row of this service's own published catalog
//! ([`super::metered_products`]) that the endpoint serves and meters licences for. The
//! catalog says which products EXIST; this module says which of them ONE endpoint meters,
//! which is the resource `PutMeteredProduct` creates, `ListMeteredProducts` reports and
//! `DeleteMeteredProduct` takes away.
//!
//! Two rules live here rather than in the three handlers, so none of them can answer a
//! different thing about one endpoint:
//!
//! * the set an endpoint meters is a SUBSET of the published catalog — a product id the
//!   catalog publishes no row for names no product this service could meter, so metering it
//!   is refused rather than stored ([`LicenseEndpoint::metered_product`]);
//! * what a read reports is that subset in the catalog's PUBLISHED order
//!   ([`LicenseEndpoint::metered_product_ids`]), the same order
//!   `ListAvailableMeteredProducts` pages the catalog in, so one page's token names one
//!   place in a sequence that is the same on every call.
//!
//! Nothing here is clock-owed: a metered product is created and removed by a call alone, so
//! neither a due instant nor a settle belongs to it.

use super::{available_metered_product, available_metered_product_ids, AvailableMeteredProduct};
use super::{ComAmazonawsDeadlineDeadlineState, LicenseEndpoint};

/// The resource type a refusal reports for a metered product, as this API's own path spells
/// it (`/2023-10-12/license-endpoints/{licenseEndpointId}/metered-products/{productId}`).
pub const RESOURCE_TYPE_METERED_PRODUCT: &str = "metered-product";

impl LicenseEndpoint {
    /// Whether this endpoint meters licences for the product `product_id` names.
    pub fn meters(&self, product_id: &str) -> bool {
        self.metered_products.contains(product_id)
    }

    /// The catalog row of a product this endpoint meters, or `None` when it meters none of
    /// that name.
    ///
    /// The one reader that turns a stored product id back into the four values a
    /// `MeteredProductSummary` carries: the row is the CATALOG's, so a reported family,
    /// vendor and port are the ones the catalog publishes for the product rather than values
    /// stored per endpoint.
    pub fn metered_product(&self, product_id: &str) -> Option<AvailableMeteredProduct> {
        if !self.meters(product_id) {
            return None;
        }
        available_metered_product(product_id)
    }

    /// Every product this endpoint meters, in the catalog's published order.
    ///
    /// Filtered OUT of the published sequence rather than read off the stored set and sorted,
    /// so the order a client pages in is the order it discovered the products in.
    pub fn metered_product_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = Vec::with_capacity(self.metered_products.len());
        for published in available_metered_product_ids() {
            if self.metered_products.contains(&published) {
                ids.push(published);
            }
        }
        ids
    }

    /// Start metering licences for the product `product_id` names.
    ///
    /// `PutMeteredProduct` is `@idempotent`, so a repeat changes nothing: the set already
    /// holds the product.
    pub fn meter(&mut self, product_id: &str) {
        self.metered_products.insert(product_id.to_string());
    }

    /// Stop metering licences for the product `product_id` names; `false` when this endpoint
    /// metered none of that name.
    pub fn stop_metering(&mut self, product_id: &str) -> bool {
        self.metered_products.remove(product_id)
    }
}

impl ComAmazonawsDeadlineDeadlineState {
    /// The license endpoint a metered-product call names, with everything the clock owes it
    /// already materialised: `None` for an endpoint this account never held and for one whose
    /// removal is due.
    ///
    /// A metered product hangs off the endpoint, so every call about one first has to find
    /// the endpoint — and an endpoint being removed is gone, which is why the settled reader
    /// is the one used.
    pub fn settled_license_endpoint_mut(
        &mut self,
        license_endpoint_id: &str,
    ) -> Option<&mut LicenseEndpoint> {
        self.settle_license_endpoints();
        self.license_endpoints.get_mut(license_endpoint_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// An endpoint stored with the ids a request carried, for a test that drives the record
    /// rather than the wire.
    fn endpoint() -> LicenseEndpoint {
        LicenseEndpoint::new(
            "le-0123456789abcdef0123456789abcdef".to_string(),
            "vpc-0123456789abcdef0".to_string(),
            vec!["subnet-0123456789abcdef0".to_string()],
            vec!["sg-0123456789abcdef0".to_string()],
            HashMap::new(),
            ComAmazonawsDeadlineDeadlineState::default().mint_license_endpoint_interface(),
        )
    }

    /// RULE: what an endpoint reports is the products it meters, in the catalog's published
    /// order — whatever order they were metered in.
    #[test]
    fn metered_products_are_reported_in_published_order() {
        let published = available_metered_product_ids();
        assert!(
            published.len() >= 3,
            "expected the catalog to publish at least three rows, got {}",
            published.len()
        );
        // Metered BACKWARDS through the published sequence, so insertion order and published
        // order disagree and only the published one can produce the expected answer.
        let chosen: Vec<String> = published.iter().rev().take(3).cloned().collect();
        let mut stored = endpoint();
        for product_id in &chosen {
            stored.meter(product_id);
        }
        let mut expected: Vec<String> = chosen.clone();
        expected.sort_by_key(|id| published.iter().position(|row| row == id));
        let reported = stored.metered_product_ids();
        assert_eq!(
            reported, expected,
            "case {chosen:?}: expected the published order, got {reported:?}"
        );
    }

    /// RULE: metering is idempotent, and stopping it reports whether anything was metered.
    #[test]
    fn metering_is_idempotent_and_removal_reports_what_it_took_away() {
        let product_id = available_metered_product_ids()
            .first()
            .expect("the catalog publishes at least one row")
            .clone();
        let mut stored = endpoint();
        stored.meter(&product_id);
        stored.meter(&product_id);
        assert_eq!(
            stored.metered_product_ids(),
            vec![product_id.clone()],
            "case {product_id:?}: expected one metered product after two puts, got {:?}",
            stored.metered_product_ids()
        );
        assert!(
            stored.stop_metering(&product_id),
            "case {product_id:?}: expected the first removal to take the product away, got \
             {stored:?}"
        );
        assert!(
            !stored.stop_metering(&product_id),
            "case {product_id:?}: expected the second removal to find nothing, got {stored:?}"
        );
    }

    /// RULE: the row a read reports is the CATALOG's, and an endpoint reports no row for a
    /// product it does not meter.
    #[test]
    fn a_reported_row_is_the_catalog_row_of_a_metered_product() {
        let published = available_metered_product_ids();
        let metered = published.first().expect("a published row").clone();
        let unmetered = published.last().expect("a published row").clone();
        assert_ne!(
            metered, unmetered,
            "expected the catalog to publish more than one row"
        );
        let mut stored = endpoint();
        stored.meter(&metered);
        let row = stored
            .metered_product(&metered)
            .unwrap_or_else(|| panic!("case {metered:?}: expected the catalog row, got none"));
        assert_eq!(
            row.product_id(),
            metered,
            "case {metered:?}: expected the row of that product, got {:?}",
            row.product_id()
        );
        assert!(
            stored.metered_product(&unmetered).is_none(),
            "case {unmetered:?}: expected no row for a product the endpoint does not meter, got \
             {:?}",
            stored.metered_product(&unmetered)
        );
    }
}
