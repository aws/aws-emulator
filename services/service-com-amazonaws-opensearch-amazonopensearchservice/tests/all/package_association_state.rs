// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the STATE a domain/package association rests in: when the
//! service reports the path a package's content sits at on the domain's nodes, and
//! what it answers a request for an association the domain already has.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the
//! multi-service router into the mounted service — so what is asserted is what a
//! client sees, not what a handler returns. The harness comes from
//! [`super::domain_lifecycle`], the package helpers from
//! [`super::package_associations`] and the two listings from the suites that own
//! them; this suite adds no second copy of any of them.
//!
//! The rules under test, each asserted over a SET of inputs rather than one recorded
//! call:
//!
//! * `DomainPackageDetails$ReferencePath` — "the relative path of the package on the
//!   OpenSearch Service cluster nodes" — is reported only while the content IS on
//!   those nodes: the answer of the call that starts an association carries none, and
//!   the association reports one once it is in place, over every `PackageType` value
//!   and both operations that make an association;
//! * a request for an association the domain already holds at the version the call
//!   would put in place asks for no change and is refused with the modelled
//!   `ConflictException`, while a request that WOULD change the association is served,
//!   over five ways a second call can differ from the first — again through both
//!   operations, which share the one decision;
//! * and a call that states other TERMS for that same version — other prerequisites, a
//!   key store configuration the association did not have — changes the association too,
//!   so it is served and the association carries the terms it stated, while the same
//!   prerequisites named in another order state the same set and are the repeat the rule
//!   above refuses.

use serde_json::{json, Value};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    DOMAIN_PACKAGE_STATUS_ACTIVE, DOMAIN_PACKAGE_STATUS_ASSOCIATING,
    PACKAGE_ALREADY_IN_DESIRED_STATE, PACKAGE_STATUS_AVAILABLE, PACKAGE_TYPE_TXT_DICTIONARY,
};

use super::domain_lifecycle::{
    create_baseline, error_code, poll_until, string_member, Answer, Emulator, PREFIX,
};
use super::package_associations::{
    create_package, member, stored_status, KEY_ACCESS_ROLE_ARN, PACKAGE_TYPES,
};
use super::package_dissociation::{dissociate_one, domains_of_package};

/// The two operations that link a package to a domain. Both go through the store's one
/// association decision, so every rule below is asserted through each of them.
const WAYS: [&str; 2] = ["AssociatePackage", "AssociatePackages"];

/// Link `package_id` to `domain` through the operation `way` names, on the TERMS the call
/// states for the association — its `PrerequisitePackageIDList` and its
/// `AssociationConfiguration`, which the single-package call carries in its body and the
/// batch one in the entry that names the package.
async fn associate(
    emulator: &Emulator,
    way: &str,
    domain: &str,
    package_id: &str,
    terms: &Value,
) -> Answer {
    match way {
        "AssociatePackage" => {
            emulator
                .call(
                    "POST",
                    &format!("{PREFIX}/packages/associate/{package_id}/{domain}"),
                    Some(terms.clone()),
                )
                .await
        }
        _ => {
            let mut entry = terms.clone();
            entry["PackageID"] = json!(package_id);
            emulator
                .call(
                    "POST",
                    &format!("{PREFIX}/packages/associateMultiple"),
                    Some(json!({ "DomainName": domain, "PackageList": [entry] })),
                )
                .await
        }
    }
}

/// The `DomainPackageDetails` of an accepted call, whichever of the two operations
/// answered it.
fn made(answer: &Answer, way: &str, case: &str) -> Value {
    assert_eq!(
        answer.status, 200,
        "case {case}: expected 200 from {way}, got {} with {:?}",
        answer.status, answer.body
    );
    let details = match way {
        "AssociatePackage" => answer.body["DomainPackageDetails"].clone(),
        _ => answer.body["DomainPackageDetailsList"][0].clone(),
    };
    assert!(
        details.is_object(),
        "case {case}: expected a DomainPackageDetails from {way}, got {:?}",
        answer.body
    );
    details
}

/// `DescribePackages`: `POST /2021-01-01/packages/describe`, for the one package a case
/// waits on.
async fn described(emulator: &Emulator, package_id: &str) -> Answer {
    emulator
        .call(
            "POST",
            &format!("{PREFIX}/packages/describe"),
            Some(json!({
                "Filters": [{ "Name": "PackageID", "Value": [package_id] }],
            })),
        )
        .await
}

/// Wait until the content of the package `package_id` names is in place, so the package
/// can be put on a domain.
///
/// The copy a create starts is owed its landing by the clock, so this waits for THAT
/// condition — the package reporting itself available — rather than for a stretch of
/// time. A sibling suite that needs a package it can associate reaches it here rather
/// than sleeping past the copy span.
pub(crate) async fn content_in_place(emulator: &Emulator, package_id: &str, case: &str) {
    poll_until(case, || async {
        described(emulator, package_id).await.body["PackageDetailsList"][0]["PackageStatus"]
            .as_str()
            == Some(PACKAGE_STATUS_AVAILABLE)
    })
    .await;
}

/// A package of `package_type` whose content is in place, so it can be put on a domain.
async fn available_package(emulator: &Emulator, name: &str, package_type: &str) -> String {
    let package_id = create_package(emulator, name, package_type).await;
    content_in_place(emulator, &package_id, &format!("the copy of {name} landing")).await;
    package_id
}

/// The `DomainPackageDetails` `ListDomainsForPackage` reports for the association
/// between `package_id` and `domain`, or `None` where that listing reports no such row.
async fn listed_for_package(
    emulator: &Emulator,
    domain: &str,
    package_id: &str,
    case: &str,
) -> Option<Value> {
    domains_of_package(emulator, package_id, case)
        .await
        .into_iter()
        .find(|details| details["DomainName"] == json!(domain))
}

/// Wait until the association between `domain` and `package_id` is in place, and answer
/// the row `ListDomainsForPackage` reports for it then.
///
/// The move from being made to being in place is owed by the clock, so the case waits
/// for the CONDITION rather than for the span the service takes over it. A sibling suite
/// whose case needs an association already in place reaches it here.
pub(crate) async fn in_place(
    emulator: &Emulator,
    domain: &str,
    package_id: &str,
    case: &str,
) -> Value {
    poll_until(case, || async {
        listed_for_package(emulator, domain, package_id, case)
            .await
            .is_some_and(|details| {
                details["DomainPackageStatus"] == json!(DOMAIN_PACKAGE_STATUS_ACTIVE)
            })
    })
    .await;
    listed_for_package(emulator, domain, package_id, case)
        .await
        .unwrap_or_else(|| panic!("case {case}: the association is listed once it is in place"))
}

#[tokio::test]
async fn a_reference_path_is_reported_only_once_the_content_is_on_the_nodes() {
    let emulator = Emulator::new();

    // One row per `PackageType` value times each operation that makes an association:
    // what the rule generalises over is the KIND of content a package holds and the
    // call that puts it on the domain, not either alone. The type set is pinned against
    // the model's own values by
    // `super::package_associations::every_package_type_is_covered`.
    for (index, package_type) in PACKAGE_TYPES.iter().enumerate() {
        let package_id =
            available_package(&emulator, &format!("ref-path-package-{index}"), package_type).await;

        for (position, way) in WAYS.iter().enumerate() {
            let case = format!("{way} / {package_type}");
            let domain = format!("ref-path-{index}-{position}");
            create_baseline(&emulator, &domain).await;

            // The content is not on the nodes the instant the call returns — the
            // association is still being made — so there is no path onto them to
            // report, whatever type the package is.
            let answer = associate(&emulator, way, &domain, &package_id, &json!({})).await;
            let starting = made(&answer, way, &case);
            assert_eq!(
                member(&starting, "DomainPackageStatus", &case),
                DOMAIN_PACKAGE_STATUS_ASSOCIATING,
                "case {case}: the association is being made, got {starting:?}"
            );
            assert!(
                starting["ReferencePath"].is_null(),
                "case {case}: an association still being made reports no ReferencePath, \
                 got {starting:?}"
            );

            // Once the content IS there, the association reports where it sits — the
            // analyzers directory followed by the package's own id, the form
            // `DomainPackageDetails$ReferencePath` documents for the dictionary content
            // an index setting names by path. Content of any other type is loaded onto
            // the nodes rather than named by a setting, so it never has such a path.
            let settled = in_place(&emulator, &domain, &package_id, &case).await;
            if *package_type == PACKAGE_TYPE_TXT_DICTIONARY {
                assert_eq!(
                    member(&settled, "ReferencePath", &case),
                    format!("analyzers/{package_id}"),
                    "case {case}: content on the nodes is reported at its path, got {settled:?}"
                );
            } else {
                assert!(
                    settled["ReferencePath"].is_null(),
                    "case {case}: content no index setting names by path has none, \
                     got {settled:?}"
                );
            }
        }
    }
}

/// How a second association call differs from the one that made the association — one
/// row of the table below.
#[derive(Debug, Clone, Copy)]
enum Second {
    /// The identical call, made once the association is in place.
    InPlace,
    /// The identical call, made while the first one is still being made.
    StillBeingMade,
    /// The identical call, once a NEWER version of the package's content is available.
    NewerVersion,
    /// A call for ANOTHER package of the account, with the first association in place.
    AnotherPackage,
    /// The identical call, once the association has been taken off the domain.
    TakenOff,
}

/// Whether the row's second call asks for a state the domain is already in, which is
/// what decides whether it is refused.
fn is_a_repeat(second: Second) -> bool {
    matches!(second, Second::InPlace | Second::StillBeingMade)
}

/// Put the package's content one version further on, the way the operation that imports
/// a new version leaves the store — reached exactly as a handler reaches it, because
/// what a case needs is the STATE and not the call that gets there.
///
/// A sibling suite whose cases need an associate that asks for a CHANGE rather than for
/// the state the domain is already in reaches it here rather than growing a second copy.
pub(crate) fn newer_content(emulator: &Emulator, package_id: &str, case: &str) {
    let store = emulator.store();
    let mut guard = store.lock();
    let package = guard
        .packages
        .get_mut(package_id)
        .unwrap_or_else(|| panic!("case {case}: the created package is in the store"));
    package.available_version = package.available_version.map(|version| version + 1);
}

#[tokio::test]
async fn an_association_the_domain_already_holds_is_refused_and_one_that_changes_it_is_served() {
    let emulator = Emulator::new();

    let table = [
        ("the association in place", Second::InPlace),
        ("the association still being made", Second::StillBeingMade),
        ("a newer version of the content", Second::NewerVersion),
        ("another package of the account", Second::AnotherPackage),
        ("the association taken off the domain", Second::TakenOff),
    ];

    for (position, (case_name, second)) in table.into_iter().enumerate() {
        for (way_position, way) in WAYS.iter().enumerate() {
            let case = format!("{way} / {case_name}");
            // Every row runs on its own domain and its own packages, so one row's
            // writes are not another's precondition.
            let domain = format!("desired-{position}-{way_position}");
            let first = available_package(
                &emulator,
                &format!("desired-package-{position}-{way_position}"),
                PACKAGE_TYPE_TXT_DICTIONARY,
            )
            .await;
            create_baseline(&emulator, &domain).await;

            let answer = associate(&emulator, way, &domain, &first, &json!({})).await;
            let started = made(&answer, way, &case);
            assert_eq!(
                member(&started, "PackageVersion", &case),
                "v1",
                "case {case}: the first association takes the version available now, \
                 got {started:?}"
            );

            // What the row asks for next, and the package the second call names.
            let named = match second {
                // A package of ANOTHER type, so the row that names a second package
                // names one whose content is a different kind as well.
                Second::AnotherPackage => {
                    available_package(
                        &emulator,
                        &format!("desired-other-{position}-{way_position}"),
                        PACKAGE_TYPES[1],
                    )
                    .await
                }
                _ => first.clone(),
            };
            match second {
                Second::StillBeingMade => {}
                Second::NewerVersion => {
                    in_place(&emulator, &domain, &first, &case).await;
                    newer_content(&emulator, &first, &case);
                }
                Second::TakenOff => {
                    in_place(&emulator, &domain, &first, &case).await;
                    let removed = dissociate_one(&emulator, &domain, &first).await;
                    assert_eq!(
                        removed.status, 200,
                        "case {case}: expected the dissociation to be accepted, got {} with {:?}",
                        removed.status, removed.body
                    );
                    poll_until(&case, || async {
                        stored_status(&emulator, &domain, &first).is_none()
                    })
                    .await;
                }
                _ => {
                    in_place(&emulator, &domain, &first, &case).await;
                }
            }

            let again = associate(&emulator, way, &domain, &named, &json!({})).await;
            if is_a_repeat(second) {
                // The domain is already in the state the call asks for, so there is
                // nothing to do and the request is refused as the conflict with that
                // state that it is.
                assert_eq!(
                    again.status, 409,
                    "case {case}: expected 409 for a repeat of the association, got {} with {:?}",
                    again.status, again.body
                );
                assert_eq!(
                    error_code(&again),
                    "ConflictException",
                    "case {case}: expected ConflictException, got {:?}",
                    again.body
                );
                assert_eq!(
                    again.error.as_deref(),
                    Some("ConflictException"),
                    "case {case}: the refusal names its type on the wire, got {:?}",
                    again.headers
                );
                assert_eq!(
                    string_member(&again.body, "message", &case),
                    PACKAGE_ALREADY_IN_DESIRED_STATE,
                    "case {case}: expected the service's already-in-state sentence, got {:?}",
                    again.body
                );
                // A refused request changes nothing: the version the domain holds is
                // the one the first call put there.
                let held = listed_for_package(&emulator, &domain, &first, &case)
                    .await
                    .unwrap_or_else(|| panic!("case {case}: the association is still listed"));
                assert_eq!(
                    member(&held, "PackageVersion", &case),
                    "v1",
                    "case {case}: the refused call left the association as it was, got {held:?}"
                );
                continue;
            }

            // Every other row asks for a state the domain is NOT in, so the call is
            // served and the association it makes is being put in place.
            let remade = made(&again, way, &case);
            assert_eq!(
                member(&remade, "DomainPackageStatus", &case),
                DOMAIN_PACKAGE_STATUS_ASSOCIATING,
                "case {case}: the association the call makes is being put in place, \
                 got {remade:?}"
            );
            assert_eq!(
                member(&remade, "PackageID", &case),
                named,
                "case {case}: the association names the package the call named, got {remade:?}"
            );
            let expected_version = match second {
                Second::NewerVersion => "v2",
                _ => "v1",
            };
            assert_eq!(
                member(&remade, "PackageVersion", &case),
                expected_version,
                "case {case}: the association carries the version available now, got {remade:?}"
            );
            assert_eq!(
                stored_status(&emulator, &domain, &named).as_deref(),
                Some(DOMAIN_PACKAGE_STATUS_ASSOCIATING),
                "case {case}: the association the call answered with is the one persisted"
            );
        }
    }
}

/// The terms a second call can state differently from the first — the two members an
/// association records beside the package version — with the member they are reported
/// under.
fn differing_terms(prerequisite: &str) -> Vec<(&'static str, Value, &'static str)> {
    vec![
        (
            "a prerequisite the domain already has",
            json!({ "PrerequisitePackageIDList": [prerequisite] }),
            "PrerequisitePackageIDList",
        ),
        (
            "a key store configuration the association did not have",
            json!({
                "AssociationConfiguration": {
                    "KeyStoreAccessOption": {
                        "KeyStoreAccessEnabled": true,
                        "KeyAccessRoleArn": KEY_ACCESS_ROLE_ARN,
                    },
                },
            }),
            "AssociationConfiguration",
        ),
    ]
}

#[tokio::test]
async fn an_association_the_call_would_change_in_its_terms_is_served() {
    let emulator = Emulator::new();

    for (way_position, way) in WAYS.iter().enumerate() {
        // One domain per operation, each with a package already on it that the second
        // call below can name as a prerequisite, and the package the rows re-associate.
        let domain = format!("terms-{way_position}");
        let prerequisite = available_package(
            &emulator,
            &format!("terms-prerequisite-{way_position}"),
            PACKAGE_TYPE_TXT_DICTIONARY,
        )
        .await;
        let package_id = available_package(
            &emulator,
            &format!("terms-package-{way_position}"),
            PACKAGE_TYPES[1],
        )
        .await;
        create_baseline(&emulator, &domain).await;
        let seeded = format!("{way} / the prerequisite association");
        associate(&emulator, way, &domain, &prerequisite, &json!({})).await;
        in_place(&emulator, &domain, &prerequisite, &seeded).await;

        for (row, terms, reported) in differing_terms(&prerequisite) {
            let case = format!("{way} / {row}");
            // The association is made on the plainest terms, and settled, so what the
            // second call changes is the TERMS alone: same package, same version.
            let first = associate(&emulator, way, &domain, &package_id, &json!({})).await;
            let made_first = made(&first, way, &case);
            assert!(
                made_first[reported].is_null(),
                "case {case}: expected the first association to state no {reported}, got \
                 {made_first:?}"
            );
            in_place(&emulator, &domain, &package_id, &case).await;

            // A call stating other terms for that same version CHANGES the association,
            // so it is served and the association it makes carries the terms it stated.
            let again = associate(&emulator, way, &domain, &package_id, &terms).await;
            let remade = made(&again, way, &case);
            assert_eq!(
                member(&remade, "DomainPackageStatus", &case),
                DOMAIN_PACKAGE_STATUS_ASSOCIATING,
                "case {case}: the association the call makes is being put in place, got \
                 {remade:?}"
            );
            assert_eq!(
                remade[reported], terms[reported],
                "case {case}: the association reports the terms the call stated, got {remade:?}"
            );

            // The domain is left as the rows found it, so one row's writes are not the
            // next row's precondition.
            in_place(&emulator, &domain, &package_id, &case).await;
            let removed = dissociate_one(&emulator, &domain, &package_id).await;
            assert_eq!(
                removed.status, 200,
                "case {case}: expected the dissociation to be accepted, got {} with {:?}",
                removed.status, removed.body
            );
            poll_until(&case, || async {
                stored_status(&emulator, &domain, &package_id).is_none()
            })
            .await;
        }

        // The prerequisites are a SET, so the SAME ids in another order ask for nothing
        // new: that call is the repeat the rule refuses, not a change.
        let case = format!("{way} / the same prerequisites in another order");
        let second = available_package(
            &emulator,
            &format!("terms-second-prerequisite-{way_position}"),
            PACKAGE_TYPES[2],
        )
        .await;
        associate(&emulator, way, &domain, &second, &json!({})).await;
        in_place(&emulator, &domain, &second, &case).await;
        let ordered = json!({ "PrerequisitePackageIDList": [&prerequisite, &second] });
        let reversed = json!({ "PrerequisitePackageIDList": [&second, &prerequisite] });
        let first = associate(&emulator, way, &domain, &package_id, &ordered).await;
        let made_first = made(&first, way, &case);
        assert_eq!(
            made_first["PrerequisitePackageIDList"], ordered["PrerequisitePackageIDList"],
            "case {case}: expected the first association to state the prerequisites it was \
             given, got {made_first:?}"
        );
        in_place(&emulator, &domain, &package_id, &case).await;

        let again = associate(&emulator, way, &domain, &package_id, &reversed).await;
        assert_eq!(
            again.status, 409,
            "case {case}: expected 409 for the same terms in another order, got {} with {:?}",
            again.status, again.body
        );
        assert_eq!(
            error_code(&again),
            "ConflictException",
            "case {case}: expected ConflictException, got {:?}",
            again.body
        );
        assert_eq!(
            string_member(&again.body, "message", &case),
            PACKAGE_ALREADY_IN_DESIRED_STATE,
            "case {case}: expected the service's already-in-state sentence, got {:?}",
            again.body
        );
        let held = listed_for_package(&emulator, &domain, &package_id, &case)
            .await
            .unwrap_or_else(|| panic!("case {case}: the association is still listed"));
        assert_eq!(
            held["PrerequisitePackageIDList"], ordered["PrerequisitePackageIDList"],
            "case {case}: the refused call left the association as it was, got {held:?}"
        );
    }
}
