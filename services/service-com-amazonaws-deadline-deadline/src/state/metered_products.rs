// SPDX-License-Identifier: CC0-1.0

//! The catalog of metered products this service offers for usage-based licensing.
//!
//! A metered product is a third-party application whose licences a license endpoint of this
//! service serves and meters. WHICH products can be metered is the service's own published
//! catalog — identical for every caller and unchanged by any call — so it lives here as a
//! constant rather than in the per-engine store, the way another service's published
//! version or bundle catalog does. A license endpoint's OWN metered products are a subset
//! of this catalog, each named by the `productId` of one of its rows.
//!
//! One catalog, two readers: a PUBLISHING reader ([`available_metered_product_ids`], what
//! the listing pages) serves the rows as published, and a QUESTION-ANSWERING reader
//! ([`available_metered_product`]) answers whether a product id names a row at all.

/// The prefix every published family name carries.
///
/// A family is not the bare application name: the service publishes the application under
/// this prefix, so a client grouping or matching on `family` matches a prefixed name. The
/// prefix is part of the published value for EVERY row, which is why no row spells its own
/// family — [`AvailableMeteredProduct::family`] derives it for all of them.
pub const METERED_PRODUCT_FAMILY_PREFIX: &str = "product-";

/// One product this service offers for metering, as the model's `MeteredProductSummary`
/// reports it.
///
/// The row stores what is particular to the product — its id, its vendor and its licence
/// port — and DERIVES the family, which the product id already names, so the family a row
/// reports cannot drift from the family its id names
/// (`smithy_query(query="shape", shape="MeteredProductSummary")` declares all four
/// members).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AvailableMeteredProduct {
    /// The product id, as `MeteredProductId` spells one: `<application>-<release>`, the
    /// pattern `^[0-9a-z]{1,32}-[.0-9a-z]{1,32}$` — whose second segment admits dots
    /// because it is the product's release, and admits no hyphen, so the first hyphen
    /// separates the application from the release.
    pub product_id: &'static str,
    /// The vendor that publishes the product.
    pub vendor: &'static str,
    /// The port the product's licences are served on: the port the application's own
    /// licence client dials, which is the vendor's published licence-server port for it.
    /// Inside the modelled `PortNumber` range (1024..65535).
    pub port: i32,
}

impl AvailableMeteredProduct {
    /// The application this row offers a release of: the first segment of its product id,
    /// the part before the release.
    pub fn application(&self) -> &'static str {
        self.product_id
            .split_once('-')
            .map_or(self.product_id, |(application, _release)| application)
    }
    /// The family this row belongs to, as the service publishes it: the application under
    /// [`METERED_PRODUCT_FAMILY_PREFIX`], so every release of one application shares it.
    pub fn family(&self) -> String {
        format!("{METERED_PRODUCT_FAMILY_PREFIX}{}", self.application())
    }
    /// This row as the summary a response carries.
    ///
    /// The ONE place a catalog row becomes a `MeteredProductSummary`, so every operation
    /// that reports a metered product reports the same four values for it.
    pub fn summary(&self) -> crate::ops::types::MeteredProductSummary {
        crate::ops::types::MeteredProductSummary {
            product_id: self.product_id.to_string(),
            family: self.family(),
            vendor: self.vendor.to_string(),
            port: self.port,
        }
    }
}

/// Every product this service offers for metering, in the order it publishes them.
///
/// The order is the PUBLICATION order, not an order this module computes: the rows are
/// grouped by family, the families follow one another in the order the service publishes
/// them (which is not alphabetical), and within a family the releases run oldest first.
/// That order is what the listing pages over, so it is stored here as written rather than
/// sorted on the way out.
///
/// Source: the AWS Deadline Cloud usage-based licensing catalog as the service publishes
/// it — the applications whose licences it meters, the releases of each one it offers, the
/// vendor that publishes each application, and the licence-server port that application's
/// licence client dials (the vendor's own published port: the Autodesk network licence
/// manager's `adskflex` port for Maya and 3ds Max, Arnold's own licence server, SideFX's
/// `sesinetd`, the ISV port of the Foundry licence server, Maxon's, and the Chaos licence
/// server). The row's shape is the model's
/// (`smithy_query(query="shape", shape="MeteredProductSummary")`): `productId` names a
/// release of an application, so a family appears once per release it is offered for, and
/// `family` is derived from the id ([`AvailableMeteredProduct::family`]) rather than spelled
/// per row.
///
/// Nothing outside that catalog belongs here: a product id the service does not publish
/// names no application whose licences it could meter, so a request naming one is
/// unsupported rather than merely unknown to this table. Nothing is missing from it
/// either — a row dropped here is a product a client cannot discover, and these rows are
/// what `ListAvailableMeteredProducts` pages.
pub const AVAILABLE_METERED_PRODUCTS: &[AvailableMeteredProduct] = &[
    AvailableMeteredProduct { product_id: "nuke-13", vendor: "foundry", port: 6101 },
    AvailableMeteredProduct { product_id: "nuke-14", vendor: "foundry", port: 6101 },
    AvailableMeteredProduct { product_id: "nuke-15", vendor: "foundry", port: 6101 },
    AvailableMeteredProduct { product_id: "nuke-16", vendor: "foundry", port: 6101 },
    AvailableMeteredProduct { product_id: "nuke-17", vendor: "foundry", port: 6101 },
    AvailableMeteredProduct { product_id: "maya-2023", vendor: "autodesk", port: 2702 },
    AvailableMeteredProduct { product_id: "maya-2024", vendor: "autodesk", port: 2702 },
    AvailableMeteredProduct { product_id: "maya-2025", vendor: "autodesk", port: 2702 },
    AvailableMeteredProduct { product_id: "maya-2026", vendor: "autodesk", port: 2702 },
    AvailableMeteredProduct { product_id: "3dsmax-2024", vendor: "autodesk", port: 2702 },
    AvailableMeteredProduct { product_id: "3dsmax-2025", vendor: "autodesk", port: 2702 },
    AvailableMeteredProduct { product_id: "arnold-7", vendor: "autodesk", port: 5056 },
    AvailableMeteredProduct { product_id: "cinema4d-2024", vendor: "maxon", port: 5057 },
    AvailableMeteredProduct { product_id: "cinema4d-2025", vendor: "maxon", port: 5057 },
    AvailableMeteredProduct { product_id: "houdini-19.5", vendor: "sidefx", port: 1715 },
    AvailableMeteredProduct { product_id: "houdini-20", vendor: "sidefx", port: 1715 },
    AvailableMeteredProduct { product_id: "katana-7", vendor: "foundry", port: 6101 },
    AvailableMeteredProduct { product_id: "redshift-3.5", vendor: "maxon", port: 5054 },
    AvailableMeteredProduct { product_id: "vray-6", vendor: "chaos", port: 30304 },
];

/// The product ids of [`AVAILABLE_METERED_PRODUCTS`], in published order.
///
/// The key sequence the listing pages over ([`super::page_keys`]): one page's token names
/// the row the next page starts at, so the order has to be the same on every call, which
/// the published order is.
pub fn available_metered_product_ids() -> Vec<String> {
    AVAILABLE_METERED_PRODUCTS
        .iter()
        .map(|product| product.product_id.to_string())
        .collect()
}

/// The catalog row `product_id` names, or `None` when the catalog publishes no such row.
///
/// The one question the catalog answers about a product id: a license endpoint can meter
/// exactly the products published here, so this is what tells an id that names a product
/// from an id that names none.
pub fn available_metered_product(product_id: &str) -> Option<&'static AvailableMeteredProduct> {
    AVAILABLE_METERED_PRODUCTS
        .iter()
        .find(|product| product.product_id == product_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Modelled bounds of the members of `MeteredProductSummary`, from
    /// `smithy_query(query="shape", shape="MeteredProductSummary")`: `family` and `vendor`
    /// target `BoundedString` (`@length 1..64`), `port` targets `PortNumber`
    /// (`@range 1024..65535`), and `productId` targets `MeteredProductId`
    /// (`@pattern ^[0-9a-z]{1,32}-[.0-9a-z]{1,32}$`).
    const MAX_BOUNDED_STRING: usize = 64;
    const PORT_RANGE: std::ops::RangeInclusive<i32> = 1024..=65535;

    /// Does `product_id` satisfy the modelled `MeteredProductId` pattern?
    fn is_product_id(product_id: &str) -> bool {
        let Some((application, release)) = product_id.split_once('-') else {
            return false;
        };
        (1..=32).contains(&application.len())
            && application
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
            && (1..=32).contains(&release.len())
            && release
                .chars()
                .all(|c| c == '.' || c.is_ascii_lowercase() || c.is_ascii_digit())
    }

    /// A release as its dot-separated numeric parts, so `19.5` sorts before `20` the way a
    /// release line runs rather than the way strings do.
    fn release_parts(product_id: &str) -> Vec<u32> {
        product_id
            .split_once('-')
            .map(|(_application, release)| release)
            .unwrap_or_default()
            .split('.')
            .map(|part| part.parse::<u32>().unwrap_or_default())
            .collect()
    }

    /// The family a row reports is its application under the published prefix — never the
    /// bare application name, and never a second prefix on an already prefixed name.
    ///
    /// The rows span what the ids differ along: a numeric-and-alphabetic application name, a
    /// release written plainly, a release written with a dot, a yearly release, and a
    /// single-digit release.
    #[test]
    fn a_family_is_the_application_under_the_published_prefix() {
        let cases: &[(&str, &str)] = &[
            ("nuke-13", "product-nuke"),
            ("maya-2026", "product-maya"),
            ("3dsmax-2024", "product-3dsmax"),
            ("houdini-19.5", "product-houdini"),
            ("redshift-3.5", "product-redshift"),
            ("arnold-7", "product-arnold"),
        ];
        for (product_id, want) in cases {
            let row = AvailableMeteredProduct {
                product_id,
                vendor: "vendor",
                port: 1024,
            };
            assert_eq!(
                row.family(),
                *want,
                "case {product_id:?}: expected family {want:?}, got {:?}",
                row.family()
            );
            assert_eq!(
                row.summary().family,
                *want,
                "case {product_id:?}: expected the summary to carry family {want:?}, got {:?}",
                row.summary().family
            );
        }

        // Every published row obeys the same rule, so no row can carry a family its id does
        // not name.
        for product in AVAILABLE_METERED_PRODUCTS {
            let case = product.product_id;
            let family = product.family();
            assert_eq!(
                family,
                format!("{METERED_PRODUCT_FAMILY_PREFIX}{}", product.application()),
                "case {case:?}: expected the application under the published prefix, got {family:?}"
            );
            assert!(
                case.starts_with(&format!("{}-", product.application())),
                "case {case:?}: expected the id to name its application {:?}",
                product.application()
            );
        }
    }

    /// Every published row satisfies the constraints the model states for a summary, and no
    /// product id is published twice.
    #[test]
    fn every_published_row_is_within_the_modelled_constraints() {
        let mut seen: Vec<&str> = Vec::new();
        for product in AVAILABLE_METERED_PRODUCTS {
            let case = product.product_id;
            assert!(
                is_product_id(case),
                "case {case:?}: expected a productId matching the modelled pattern"
            );
            let summary = product.summary();
            for (member, value) in [("family", &summary.family), ("vendor", &summary.vendor)] {
                assert!(
                    (1..=MAX_BOUNDED_STRING).contains(&value.len()),
                    "case {case:?}: expected {member} within 1..{MAX_BOUNDED_STRING} characters, got {value:?}"
                );
            }
            assert!(
                PORT_RANGE.contains(&summary.port),
                "case {case:?}: expected a port within {PORT_RANGE:?}, got {}",
                summary.port
            );
            assert!(
                !seen.contains(&case),
                "case {case:?}: expected each product id to be published once, got it twice"
            );
            seen.push(case);
        }
        assert!(
            !seen.is_empty(),
            "expected the service to publish at least one metered product, got none"
        );
    }

    /// The catalog is published grouped by family, each family's releases oldest first, and
    /// the families in the service's own publication order rather than sorted by product id.
    #[test]
    fn the_catalog_is_published_grouped_by_family_in_publication_order() {
        let ids = available_metered_product_ids();
        let published: Vec<&str> = AVAILABLE_METERED_PRODUCTS
            .iter()
            .map(|product| product.product_id)
            .collect();
        assert_eq!(
            ids, published,
            "expected the paging key sequence to be the published order, got {ids:?}"
        );

        // Each family occupies one contiguous run, so a client grouping the listing by
        // family never sees a family resume after another one.
        let mut runs: Vec<&str> = Vec::new();
        for product in AVAILABLE_METERED_PRODUCTS {
            if runs.last() != Some(&product.application()) {
                let case = product.product_id;
                assert!(
                    !runs.contains(&product.application()),
                    "case {case:?}: expected family {:?} to be published in one run, got it resumed",
                    product.application()
                );
                runs.push(product.application());
            }
        }

        // Within a family the releases run oldest first.
        for window in AVAILABLE_METERED_PRODUCTS.windows(2) {
            let (earlier, later) = (&window[0], &window[1]);
            if earlier.application() != later.application() {
                continue;
            }
            let case = later.product_id;
            assert!(
                release_parts(earlier.product_id) < release_parts(later.product_id),
                "case {case:?}: expected the releases of {:?} oldest first, got {:?} before {case:?}",
                later.application(),
                earlier.product_id
            );
        }

        // The publication order is the service's own: it is not the alphabetical order of
        // the product ids, which is what a sort would produce.
        let mut sorted = published.clone();
        sorted.sort_unstable();
        assert_ne!(
            published, sorted,
            "expected the published order to be the service's own rather than sorted by product id"
        );

        // A family the service publishes several releases of, and a row the issue did not
        // cite, are both reachable in that order.
        let nuke: Vec<&str> = published
            .iter()
            .copied()
            .filter(|id| id.starts_with("nuke-"))
            .collect();
        assert_eq!(
            nuke,
            vec!["nuke-13", "nuke-14", "nuke-15", "nuke-16", "nuke-17"],
            "expected every published release of the nuke family in order, got {nuke:?}"
        );
    }

    /// The catalog answers for a product id exactly when it publishes a row for it.
    #[test]
    fn the_catalog_resolves_a_published_id_and_only_a_published_id() {
        for product in AVAILABLE_METERED_PRODUCTS {
            let case = product.product_id;
            let found = available_metered_product(case);
            assert_eq!(
                found,
                Some(product),
                "case {case:?}: expected the published row, got {found:?}"
            );
        }

        // The rows are the forms an unpublished id takes: a release of a published family
        // that the service does not publish, an application it does not meter at all, the
        // published FAMILY name rather than a product id, and an id of no shape.
        let unpublished = [
            "nuke-12",
            "blender-4",
            "product-nuke",
            "not-a-product-id-at-all",
        ];
        for case in unpublished {
            let found = available_metered_product(case);
            assert!(
                found.is_none(),
                "case {case:?}: expected no published row, got {found:?}"
            );
        }
    }
}
