// SPDX-License-Identifier: CC0-1.0

//! Which of this service's key-pair specs are offered in the Region a request was signed
//! for.
//!
//! # The rule
//!
//! A `DataKeyPairSpec` the service offers in one PARTITION alone is refused in every
//! Region outside it, with the modelled `UnsupportedOperationException` — "the request was
//! rejected because a specified parameter is not supported" — naming the member's spec, and
//! nothing is generated. The pair is not a resource the account holds, so the refusal is a
//! property of the Region the request was signed for ([`super::request_region`]) and of the
//! spec alone: it needs no state and the same request reaches a pair through a Region of
//! the partition that offers it.
//!
//! The one spec that is partitioned is `SM2`, the key pair of GM/T 0003-2012: "Use the
//! KeyPairSpec parameter to choose an RSA or Elliptic Curve (ECC) data key pair. In China
//! Regions, you can also choose an SM2 data key pair"
//! (`smithy_query(query="doc",shape="GenerateDataKeyPair")`, and the same sentence on
//! `GenerateDataKeyPairWithoutPlaintext`). Every other spec the model declares is offered
//! everywhere, so a spec gains a row here only when its own doc confines it.
//!
//! This decides the DATA KEY PAIR specs alone — the member those two operations declare —
//! and says nothing about the `KeySpec` of a KMS key, whose own availability is a question
//! about the keys this service holds rather than about a pair it generates and forgets.

/// The Region prefix of the China partition, which is the partition `SM2` is offered in.
///
/// A Region name opens with its partition's prefix, so this is what distinguishes a Region
/// of that partition from every other one.
const CHINA_REGION_PREFIX: &str = "cn-";

/// The `DataKeyPairSpec` values offered in the China Regions ALONE (see the module docs).
pub const CHINA_ONLY_DATA_KEY_PAIR_SPECS: &[&str] = &["SM2"];

/// Why `key_pair_spec` cannot be generated in `region`, or `None` when that Region offers
/// it — which every Region does for every spec with no row above.
///
/// The sentence names the member and the value the request carried, so a caller is told
/// which of its parameters the Region does not offer.
#[must_use]
pub fn unoffered_data_key_pair_spec(region: &str, key_pair_spec: &str) -> Option<String> {
    let offered_in_china_alone = CHINA_ONLY_DATA_KEY_PAIR_SPECS.contains(&key_pair_spec);
    (offered_in_china_alone && !region.starts_with(CHINA_REGION_PREFIX))
        .then(|| format!("DataKeyPairSpec {key_pair_spec} is not supported in this Region"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A spec offered in the China Regions alone is refused in every other Region, and the
    /// sentence names the member and the spec; every other spec is offered everywhere.
    #[test]
    fn a_china_only_spec_is_offered_in_the_china_regions_alone() {
        // (case, Region, spec, whether that Region offers it)
        let cases: [(&str, &str, &str, bool); 8] = [
            ("a China Region", "cn-north-1", "SM2", true),
            ("the other China Region", "cn-northwest-1", "SM2", true),
            ("a commercial Region", "us-east-1", "SM2", false),
            ("another commercial Region", "eu-west-1", "SM2", false),
            // A Region whose name merely CONTAINS the prefix is not in that partition.
            ("a Region named after a country", "us-cn-1", "SM2", false),
            ("an RSA pair in a commercial Region", "us-east-1", "RSA_2048", true),
            ("an ECC pair in a commercial Region", "us-west-2", "ECC_NIST_P256", true),
            ("an RSA pair in a China Region", "cn-north-1", "RSA_4096", true),
        ];

        for (case, region, spec, offered) in cases {
            let refusal = unoffered_data_key_pair_spec(region, spec);
            assert_eq!(
                refusal.is_none(),
                offered,
                "case {case:?}: expected offered={offered}, got {refusal:?}"
            );
            if let Some(message) = refusal {
                assert_eq!(
                    message,
                    format!("DataKeyPairSpec {spec} is not supported in this Region"),
                    "case {case:?}: the sentence must name the member and the spec, got \
                     {message:?}"
                );
            }
        }
    }
}
