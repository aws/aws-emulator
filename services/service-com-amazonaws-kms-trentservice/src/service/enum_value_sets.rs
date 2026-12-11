// SPDX-License-Identifier: CC0-1.0

//! WHICH values a constraint clause of this service states for a member of an enumerated
//! type, and in WHICH order it lists them.
//!
//! # The rule
//!
//! A value outside the set an enumerated member admits is refused before any handler runs,
//! with one clause naming the rejected value, the member path it sat at and the requirement
//! it failed — `Member must satisfy enum value set: [<values>]`. The bracketed list is FIXED
//! text of that requirement: it is the set the front door publishes for the member's type,
//! listed in the order that layer enumerates its own copy of it, and no part of it comes
//! from the request. Two halves of it are this service's own; everything else — the
//! envelope, the clause count, the member path, the echoed value and every other requirement
//! — stays with the one place that writes them
//! ([`::service_common::validation_message`]).
//!
//! * the ORDER. This front door holds a type's admissible values in a hash table keyed on
//!   each value's own text and walks the TABLE rather than the type's declaration, so a set
//!   reads neither in the order the model declares it nor sorted
//!   ([`::service_common::validation_message::in_hashed_enum_order`], the tree's one
//!   derivation of that order: ascending bucket of the value's own string hash, a shared
//!   bucket read from the head each value was pushed onto). The bucket is computed from the
//!   value's text alone, so the order belongs to the enumerated TYPE: one type is listed
//!   alike under every member targeting it, in any operation and at any depth, and a type
//!   this model gains needs no row anywhere.
//! * the MEMBERSHIP, for the three types whose published set is not the one this model
//!   declares on them ([`BUILT_ENUM_VALUE_SETS`], [`PUBLISHED_ENUM_VALUE_SETS`]): a member
//!   the front door validates against a WIDER set than its target shape, and one whose
//!   published set LAGS the shape by a value the shape has gained. Which values a member
//!   ADMITS is never decided here — that is still the enum the model points the member at,
//!   checked by the framework's own walk — so this decides only what the refusal SAYS the
//!   service accepts.
//!
//! A row is found by the value set the violation carries, matched as a SET
//! (`::service_common::validation_message::stated_enum_value_set`), so one row covers every
//! member of every operation targeting that type, and a model revision that changes a type's
//! membership stops matching the row rather than stating a set of its own.
//!
//! # Evidence
//!
//! The listings this service's recorded refusals carry, in the `simparity-wire-aws-v1`
//! corpus. Four of them the derivation above reproduces from the values alone —
//! `EncryptionAlgorithmSpec` (`kms-decrypt-encryption-algorithm-values#task#4`),
//! `MacAlgorithmSpec` (`kms-generate-mac-algorithm-outside-enum-refused#task#4`),
//! `ExpirationModelType` (`kms-import-key-material-import-token-length-bound#task#3`) and
//! `XksProxyConnectivityType` (`kms-update-custom-key-store-name-length-bound#task#1`) —
//! and three need a published membership beside it: `DataKeyPairSpec`
//! (`kms-generate-data-key-pair-key-pair-spec-values#task#3`), `DataKeySpec`
//! (`kms-generate-data-key-key-spec-enum#task#4`) and `AlgorithmSpec`
//! (`kms-import-parameters-wrapping-algorithm-enum#task#2`). Each of the seven listings is
//! pinned by `tests/all/enum_value_set_listing.rs`, which drives them through the wire.
//!
//! A constraint broken by the ELEMENTS of a collection is stated at the collection member
//! with the element shape's whole declared constraint set nested inside it, which is read
//! off the operation's own input schema rather than off a violation
//! ([`super::submitted_collections`]); that nested set is this model's own declaration and
//! is not touched here.

use ::service_common::validation_message::{
    in_hashed_enum_order, in_stated_enum_order, StatedEnumValueSets,
};
use smithy_server_runtime::{Refusal, Violation};

use crate::ops::types::shared_types;

/// The asymmetric key specs, in the order the front door's own set of them is built.
///
/// A data key PAIR's spec is validated against this set rather than against the member's
/// target shape: it holds every spec `KeySpec` declares except the symmetric ones — those
/// with no key pair to generate, `SYMMETRIC_DEFAULT` and the `HMAC_*` specs — so it carries
/// the three `ML_DSA_*` specs the model's `DataKeyPairSpec` does not declare. The order is
/// the order `KeySpec` itself declares those values in (`smithy_query(query="shape",
/// shape="KeySpec")`), which is the order the set was pushed in; only the relative order of
/// values that share a bucket is observable in a listing, and three of this set's buckets
/// hold more than one value.
const ASYMMETRIC_KEY_SPEC_SET_ORDER: &[&str] = &[
    "RSA_2048",
    "RSA_3072",
    "RSA_4096",
    "ECC_NIST_P256",
    "ECC_NIST_P384",
    "ECC_NIST_P521",
    "ECC_SECG_P256K1",
    "SM2",
    "ML_DSA_44",
    "ML_DSA_65",
    "ML_DSA_87",
    "ECC_NIST_EDWARDS25519",
    "ML_KEM_512",
    "ML_KEM_768",
    "ML_KEM_1024",
];

/// Every enumerated type of this service whose own set is not the one the model declares on
/// the member, and whose listing the shared derivation reaches once that set is in place:
/// the values as the model declares them, and the set the front door holds.
///
/// Applied BEFORE the order is derived, so the listing is the table order of the set the
/// front door really holds.
const BUILT_ENUM_VALUE_SETS: &StatedEnumValueSets<'static> = &[(
    shared_types::DATA_KEY_PAIR_SPEC_VALUES,
    ASYMMETRIC_KEY_SPEC_SET_ORDER,
)];

/// The customer-master-key specs as the front door publishes them for a DATA KEY's spec
/// member, which is not the set the model points that member at (`DataKeySpec`, two
/// symmetric lengths) but the whole key-spec catalogue: every value `KeySpec` declares
/// (`smithy_query(query="shape", shape="KeySpec")`) except the `ML_KEM_*` specs, which are
/// not published for it.
///
/// Published outright rather than derived: the layer that refuses this member lists its set
/// as the set was WRITTEN — the model's `KeySpec` declaration with the Edwards curve beside
/// the other elliptic-curve specs — and not through the table above, so no order the values
/// themselves decide reaches it.
const DATA_KEY_SPEC_PUBLISHED_LISTING: &[&str] = &[
    "RSA_2048",
    "RSA_3072",
    "RSA_4096",
    "ECC_NIST_P256",
    "ECC_NIST_P384",
    "ECC_NIST_P521",
    "ECC_SECG_P256K1",
    "ECC_NIST_EDWARDS25519",
    "SYMMETRIC_DEFAULT",
    "HMAC_224",
    "HMAC_256",
    "HMAC_384",
    "HMAC_512",
    "SM2",
    "ML_DSA_44",
    "ML_DSA_65",
    "ML_DSA_87",
];

/// The wrapping algorithms as the front door publishes them for an import's wrapping
/// algorithm: the order the model declares `AlgorithmSpec` in
/// (`smithy_query(query="shape", shape="AlgorithmSpec")`) without `SM2PKE`, the value the
/// published set lags the shape by — so a client is not told an algorithm is permitted for
/// this member that the service does not advertise for it.
///
/// Published outright for the same reason as the listing above: this member's set is listed
/// as it was written rather than through the table the other types are walked from.
const WRAPPING_ALGORITHM_PUBLISHED_LISTING: &[&str] = &[
    "RSAES_PKCS1_V1_5",
    "RSAES_OAEP_SHA_1",
    "RSAES_OAEP_SHA_256",
    "RSA_AES_KEY_WRAP_SHA_1",
    "RSA_AES_KEY_WRAP_SHA_256",
];

/// Every enumerated type whose stated listing this service PUBLISHES rather than derives:
/// the values as the model declares them, and the listing a refusal states.
///
/// Applied AFTER the derivation, so a published listing is the one stated and the derivation
/// decides every type with no row here.
const PUBLISHED_ENUM_VALUE_SETS: &StatedEnumValueSets<'static> = &[
    (
        shared_types::DATA_KEY_SPEC_VALUES,
        DATA_KEY_SPEC_PUBLISHED_LISTING,
    ),
    (
        shared_types::ALGORITHM_SPEC_VALUES,
        WRAPPING_ALGORITHM_PUBLISHED_LISTING,
    ),
];

/// `violation` with an enumerated type's value set stated the way this service states it:
/// the set the front door holds in place of the one the schema presented
/// ([`BUILT_ENUM_VALUE_SETS`]), listed bucket by bucket of the table holding it — and, for a
/// type whose listing this service publishes outright ([`PUBLISHED_ENUM_VALUE_SETS`]), that
/// listing.
///
/// Only the values move: the member path, the echoed value and the requirement's wording all
/// keep coming from the one place that writes them, and a violation of any other class comes
/// back untouched.
pub(super) fn as_this_service_states(violation: &Violation) -> Violation {
    in_stated_enum_order(
        &in_hashed_enum_order(&in_stated_enum_order(violation, BUILT_ENUM_VALUE_SETS)),
        PUBLISHED_ENUM_VALUE_SETS,
    )
}

/// `refusal` with every one of its violations stated as [`as_this_service_states`] states
/// one, and a refusal that carries no violations — an authentication outcome — returned as
/// it came.
pub(super) fn as_this_service_states_refusal(refusal: &Refusal) -> Refusal {
    match refusal {
        Refusal::Invalid(violations) => {
            Refusal::Invalid(violations.iter().map(as_this_service_states).collect())
        }
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithy_server_runtime::ViolationKind;

    /// The listing this service's refusal of a `Decrypt` encryption algorithm states
    /// (`kms-decrypt-encryption-algorithm-values#task#4`), which the derivation reaches from
    /// the values alone.
    const ENCRYPTION_ALGORITHM_LISTING: [&str; 4] = [
        "RSAES_OAEP_SHA_1",
        "RSAES_OAEP_SHA_256",
        "SM2PKE",
        "SYMMETRIC_DEFAULT",
    ];

    /// The listing a refusal of a MAC algorithm states
    /// (`kms-generate-mac-algorithm-outside-enum-refused#task#4`).
    const MAC_ALGORITHM_LISTING: [&str; 4] = [
        "HMAC_SHA_384",
        "HMAC_SHA_256",
        "HMAC_SHA_224",
        "HMAC_SHA_512",
    ];

    /// The listing a refusal of an import's expiration model states
    /// (`kms-import-key-material-import-token-length-bound#task#3`).
    const EXPIRATION_MODEL_LISTING: [&str; 2] =
        ["KEY_MATERIAL_DOES_NOT_EXPIRE", "KEY_MATERIAL_EXPIRES"];

    /// The listing a refusal of an external key store's connectivity states
    /// (`kms-update-custom-key-store-name-length-bound#task#1`).
    const XKS_PROXY_CONNECTIVITY_LISTING: [&str; 2] = ["VPC_ENDPOINT_SERVICE", "PUBLIC_ENDPOINT"];

    /// The listing a refusal of a data key PAIR's spec states
    /// (`kms-generate-data-key-pair-key-pair-spec-values#task#3`): the table order of the
    /// asymmetric set above, which holds three values this model's `DataKeyPairSpec` does
    /// not declare.
    const KEY_PAIR_SPEC_LISTING: [&str; 15] = [
        "RSA_2048",
        "ECC_NIST_P384",
        "ML_KEM_512",
        "ECC_NIST_EDWARDS25519",
        "ML_DSA_87",
        "ML_DSA_65",
        "ECC_NIST_P256",
        "ML_KEM_1024",
        "ML_KEM_768",
        "ML_DSA_44",
        "ECC_NIST_P521",
        "RSA_3072",
        "SM2",
        "ECC_SECG_P256K1",
        "RSA_4096",
    ];

    /// One enum-constraint violation carrying `declared` as the values the type admits, as
    /// the framework's walk reports one.
    fn refused(member: &str, declared: &[&str]) -> Violation {
        Violation {
            path: member.to_string(),
            kind: ViolationKind::EnumValue(
                declared.iter().map(|value| (*value).to_string()).collect(),
            ),
            value: Some("NotAModelledValue".to_string()),
            sensitive: false,
        }
    }

    /// The values a restated violation lists, in the order it lists them.
    fn listed(violation: &Violation) -> Vec<String> {
        match &violation.kind {
            ViolationKind::EnumValue(values) => values.clone(),
            other => panic!("expected an enum value set, got {other:?}"),
        }
    }

    /// `values` sorted, for comparing two listings as SETS.
    fn as_a_set(values: &[&str]) -> Vec<String> {
        let mut sorted: Vec<String> = values.iter().map(|value| (*value).to_string()).collect();
        sorted.sort_unstable();
        sorted
    }

    /// One type this service's refusals are recorded listing.
    struct Recorded {
        /// What the row is about.
        case: &'static str,
        /// The member path a clause about this type is recorded at.
        member: &'static str,
        /// The values as the model declares them on that member, which is the order they
        /// reach the clause in.
        declared: Vec<&'static str>,
        /// The values the refusal lists, in the order it lists them.
        listing: Vec<&'static str>,
        /// Whether that listing holds exactly the values the member's own shape declares —
        /// false for the two members the front door publishes another set for.
        modelled_membership: bool,
    }

    /// Every type this service's refusals are recorded listing.
    fn recorded_listings() -> Vec<Recorded> {
        vec![
            Recorded {
                case: "an encryption algorithm",
                member: "encryptionAlgorithm",
                declared: vec![
                    "SYMMETRIC_DEFAULT",
                    "RSAES_OAEP_SHA_1",
                    "RSAES_OAEP_SHA_256",
                    "SM2PKE",
                ],
                listing: ENCRYPTION_ALGORITHM_LISTING.to_vec(),
                modelled_membership: true,
            },
            Recorded {
                case: "a MAC algorithm",
                member: "macAlgorithm",
                declared: vec![
                    "HMAC_SHA_224",
                    "HMAC_SHA_256",
                    "HMAC_SHA_384",
                    "HMAC_SHA_512",
                ],
                listing: MAC_ALGORITHM_LISTING.to_vec(),
                modelled_membership: true,
            },
            Recorded {
                case: "an expiration model",
                member: "expirationModel",
                declared: vec!["KEY_MATERIAL_EXPIRES", "KEY_MATERIAL_DOES_NOT_EXPIRE"],
                listing: EXPIRATION_MODEL_LISTING.to_vec(),
                modelled_membership: true,
            },
            Recorded {
                case: "an external key store's connectivity",
                member: "xksProxyConnectivity",
                declared: vec!["PUBLIC_ENDPOINT", "VPC_ENDPOINT_SERVICE"],
                listing: XKS_PROXY_CONNECTIVITY_LISTING.to_vec(),
                modelled_membership: true,
            },
            Recorded {
                case: "a data key pair's spec, whose published set is wider than the shape",
                member: "keyPairSpec",
                declared: shared_types::DATA_KEY_PAIR_SPEC_VALUES.to_vec(),
                listing: KEY_PAIR_SPEC_LISTING.to_vec(),
                modelled_membership: false,
            },
            Recorded {
                case: "a data key's spec, validated against the whole key-spec catalogue",
                member: "keySpec",
                declared: shared_types::DATA_KEY_SPEC_VALUES.to_vec(),
                listing: DATA_KEY_SPEC_PUBLISHED_LISTING.to_vec(),
                modelled_membership: false,
            },
            Recorded {
                case: "a wrapping algorithm, whose published set lags the shape",
                member: "wrappingAlgorithm",
                declared: shared_types::ALGORITHM_SPEC_VALUES.to_vec(),
                listing: WRAPPING_ALGORITHM_PUBLISHED_LISTING.to_vec(),
                modelled_membership: false,
            },
        ]
    }

    /// `values` as a listing reports them.
    fn as_listed(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_string()).collect()
    }

    /// Every listing this service's refusals are recorded stating comes out of the one
    /// derivation here — and none of them is the order the values reached the clause in, so
    /// taking it is a choice this pin holds the renderer to.
    #[test]
    fn every_recorded_listing_is_stated() {
        for row in recorded_listings() {
            let case = row.case;
            let actual = listed(&as_this_service_states(&refused(row.member, &row.declared)));
            assert_eq!(
                actual,
                as_listed(&row.listing),
                "case {case:?}: expected {:?}, got {actual:?}",
                row.listing
            );
            assert_ne!(
                actual,
                as_listed(&row.declared),
                "case {case:?}: the listing must not be the order the values were presented \
                 in, got {actual:?}"
            );
        }
    }

    /// The listing is a property of the TYPE, not of the order the values reached the
    /// clause: the same values presented the other way round are listed the same way.
    #[test]
    fn the_listing_does_not_depend_on_how_the_values_were_presented() {
        for row in recorded_listings() {
            let case = row.case;
            let reversed: Vec<&str> = row.declared.iter().rev().copied().collect();
            let actual = listed(&as_this_service_states(&refused(row.member, &reversed)));
            assert_eq!(
                actual,
                as_listed(&row.listing),
                "case {case:?}: presented as {reversed:?}: expected {:?}, got {actual:?}",
                row.listing
            );
        }
    }

    /// Nor of the member it is stated at: one type is listed alike under every member
    /// targeting it, so a second member of the same type earns the same listing.
    #[test]
    fn the_listing_does_not_depend_on_the_member_it_is_stated_at() {
        let declared = [
            "SYMMETRIC_DEFAULT",
            "RSAES_OAEP_SHA_1",
            "RSAES_OAEP_SHA_256",
            "SM2PKE",
        ];
        for member in [
            "encryptionAlgorithm",
            "sourceEncryptionAlgorithm",
            "destinationEncryptionAlgorithm",
        ] {
            let actual = listed(&as_this_service_states(&refused(member, &declared)));
            assert_eq!(
                actual,
                ENCRYPTION_ALGORITHM_LISTING
                    .iter()
                    .map(|value| (*value).to_string())
                    .collect::<Vec<String>>(),
                "case {member:?}: expected {ENCRYPTION_ALGORITHM_LISTING:?}, got {actual:?}"
            );
        }
    }

    /// Each published set is the MODEL's membership, re-ordered — except where the front
    /// door is recorded publishing a different one, which is exactly the two memberships
    /// stated here: the asymmetric key specs, and the key-spec catalogue without the values
    /// the member's own shape holds.
    #[test]
    fn a_published_set_is_tied_to_the_model() {
        // The asymmetric set is `KeySpec` without the specs no key PAIR has.
        let symmetric = ["SYMMETRIC_DEFAULT", "HMAC_224", "HMAC_256", "HMAC_384", "HMAC_512"];
        let asymmetric: Vec<String> = as_a_set(shared_types::KEY_SPEC_VALUES)
            .into_iter()
            .filter(|value| !symmetric.contains(&value.as_str()))
            .collect();
        assert_eq!(
            as_a_set(ASYMMETRIC_KEY_SPEC_SET_ORDER),
            asymmetric,
            "the asymmetric set must hold exactly the modelled key specs with no key pair \
             left out, got {ASYMMETRIC_KEY_SPEC_SET_ORDER:?}"
        );

        // The data key spec listing is `KeySpec` without the post-quantum KEM specs.
        let kem_specs = ["ML_KEM_512", "ML_KEM_768", "ML_KEM_1024"];
        let published: Vec<String> = as_a_set(shared_types::KEY_SPEC_VALUES)
            .into_iter()
            .filter(|value| !kem_specs.contains(&value.as_str()))
            .collect();
        assert_eq!(
            as_a_set(DATA_KEY_SPEC_PUBLISHED_LISTING),
            published,
            "the data key spec listing must hold exactly the modelled key specs it \
             publishes, got {DATA_KEY_SPEC_PUBLISHED_LISTING:?}"
        );

        // The wrapping algorithm listing is `AlgorithmSpec` without the one value it lags by.
        let lagging = ["SM2PKE"];
        let advertised: Vec<String> = as_a_set(shared_types::ALGORITHM_SPEC_VALUES)
            .into_iter()
            .filter(|value| !lagging.contains(&value.as_str()))
            .collect();
        assert_eq!(
            as_a_set(WRAPPING_ALGORITHM_PUBLISHED_LISTING),
            advertised,
            "the wrapping algorithm listing must hold exactly the modelled algorithms it \
             advertises, got {WRAPPING_ALGORITHM_PUBLISHED_LISTING:?}"
        );
    }

    /// A type whose published set is the model's own is listed from the modelled membership
    /// re-ordered, so a listing can neither gain nor lose a value the model declares.
    #[test]
    fn a_derived_listing_holds_exactly_the_modelled_values() {
        for row in recorded_listings() {
            let case = row.case;
            if !row.modelled_membership {
                continue;
            }
            let actual = listed(&as_this_service_states(&refused(row.member, &row.declared)));
            let stated: Vec<&str> = actual.iter().map(String::as_str).collect();
            assert_eq!(
                as_a_set(&stated),
                as_a_set(&row.declared),
                "case {case:?}: expected exactly the modelled values, got {actual:?}"
            );
        }
    }

    /// Nothing but the value set moves: the member path, the echoed value and every other
    /// violation class come back as the framework reported them.
    #[test]
    fn only_the_value_set_moves() {
        let reported = refused("macAlgorithm", &MAC_ALGORITHM_LISTING);
        let restated = as_this_service_states(&reported);
        assert_eq!(
            (restated.path.as_str(), restated.value.as_deref()),
            (reported.path.as_str(), reported.value.as_deref()),
            "expected the path and the value untouched, got {restated:?}"
        );

        let other = Violation {
            path: "customKeyStoreId".to_string(),
            kind: ViolationKind::MinLength(1),
            value: Some(String::new()),
            sensitive: false,
        };
        assert_eq!(
            as_this_service_states(&other).message(),
            other.message(),
            "a violation that is not an enum value set must be left alone"
        );

        // A refusal with no violations at all is not a constraint refusal and is untouched.
        assert_eq!(
            as_this_service_states_refusal(&Refusal::Unauthenticated),
            Refusal::Unauthenticated,
            "an authentication refusal must come back as it came"
        );
    }
}
