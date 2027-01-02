// SPDX-License-Identifier: CC0-1.0

//! WHICH services IAM issues a service-specific credential for, end to end over the
//! awsQuery wire.
//!
//! `CreateServiceSpecificCredential` resolves its `ServiceName` against the catalog of
//! credential-issuing services, so what that catalog holds decides which clients can
//! obtain a credential at all: a principal missing from it is refused as a service that
//! does not exist, and every flow that starts with the credential is unreachable. This
//! suite drives the whole catalog through the create, reads each credential back, and
//! asks IAM's own verifier the question the ISSUING service's endpoint asks of a
//! presented secret — so a minted credential is shown to be backed by state that
//! authenticates, rather than by a success message.
//!
//! The awsQuery harness (router, call, element) is the one `tests/all/user_lifecycle.rs`
//! owns, so every suite in this crate builds and reads a request the same way.

use aws_smithy_types::DateTime;
use aws_smithy_types::date_time::Format;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state;
use service_com_amazonaws_iam_awsidentitymanagementv20100508::state::ServiceCredentialForm;
use smithy_server_runtime::MultiServiceRouter;

use crate::user_lifecycle::{call, element, elements, error_code, router_with_engine};

/// Seconds in a day: the unit `CredentialAgeDays` counts.
const SECONDS_PER_DAY: i64 = 86_400;

/// One service AWS issues a service-specific credential for: its service principal and
/// the FORM of credential it issues.
#[derive(Debug)]
struct Issuer {
    principal: &'static str,
    form: ServiceCredentialForm,
}

/// Every service principal a service-specific credential is issued for, with the form
/// each issues.
///
/// Source: `CreateServiceSpecificCredential`'s own documentation
/// (`smithy_query(query="doc",shape="com.amazonaws.iam#CreateServiceSpecificCredential")`),
/// which names CodeCommit and Amazon Keyspaces (for Apache Cassandra) for the
/// user-name-and-password form and then "services that support long-term API keys" —
/// the API keys a client presents as a bearer token, issued for Amazon Bedrock's runtime
/// and for the OpenTelemetry protocol ingestion endpoints CloudWatch, CloudWatch Logs and
/// X-Ray each serve.
///
/// Stated here as well as in the service's own catalog
/// (`state::SERVICES_WITH_SPECIFIC_CREDENTIALS`) because a catalog cannot test itself: a
/// suite that iterated the constant would pass on a catalog an entry was dropped from.
const ISSUERS: &[Issuer] = &[
    Issuer {
        principal: "bedrock.amazonaws.com",
        form: ServiceCredentialForm::LongTermApiKey,
    },
    Issuer {
        principal: "cassandra.amazonaws.com",
        form: ServiceCredentialForm::UserNameAndPassword,
    },
    Issuer {
        principal: "cloudwatch.amazonaws.com",
        form: ServiceCredentialForm::LongTermApiKey,
    },
    Issuer {
        principal: "codecommit.amazonaws.com",
        form: ServiceCredentialForm::UserNameAndPassword,
    },
    Issuer {
        principal: "logs.amazonaws.com",
        form: ServiceCredentialForm::LongTermApiKey,
    },
    Issuer {
        principal: "xray.amazonaws.com",
        form: ServiceCredentialForm::LongTermApiKey,
    },
];

/// Create one IAM user, failing the test if the account would not take it.
async fn create_user(router: &MultiServiceRouter, user: &str) {
    let (status, body) = call(router, "CreateUser", &[("UserName", user)]).await;
    assert_eq!(
        status, 200,
        "case {user:?}: expected the fixture user to be created, got {status}: {body}"
    );
}

/// The instant an ISO-8601 element carries, in whole seconds since the epoch.
fn instant(body: &str, tag: &str) -> i64 {
    let text = element(body, tag);
    DateTime::from_str(&text, Format::DateTime)
        .unwrap_or_else(|error| panic!("expected an ISO-8601 <{tag}>, got {text:?}: {error}"))
        .secs()
}

/// The clock the store counts a credential's expiry against, in whole seconds.
fn now_secs() -> i64 {
    DateTime::from(std::time::SystemTime::now()).secs()
}

/// RULE: every service principal AWS issues a service-specific credential for is served
/// by the create — it mints the form that service issues, reports the service's own
/// spelling of the principal, persists the record for a later read, and leaves IAM
/// holding the verifier that resolves the presented secret back to the credential's user
/// for THAT service and for no other.
///
/// The rows are every issuing principal and both forms ([`ISSUERS`]); each is requested
/// in a spelling the catalog does not hold, since a service principal is a DNS name.
#[tokio::test]
async fn every_credential_issuing_service_mints_a_credential_its_own_endpoint_authenticates() {
    let (router, engine) = router_with_engine();

    for (row, issuer) in ISSUERS.iter().enumerate() {
        let case = issuer.principal;
        let user = format!("issuer.user.{row}");
        create_user(&router, &user).await;

        // A DNS name is not distinguished by case, so the request spells the principal in
        // a case the catalog does not hold and the answer reports the catalog's own.
        let requested = issuer.principal.to_ascii_uppercase();
        let (status, created) = call(
            &router,
            "CreateServiceSpecificCredential",
            &[
                ("UserName", user.as_str()),
                ("ServiceName", requested.as_str()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the credential to be minted, got {status}: {created}"
        );
        assert_eq!(
            element(&created, "ServiceName"),
            issuer.principal,
            "case {case:?}: expected the service's own spelling of the principal, got {:?}",
            element(&created, "ServiceName")
        );
        assert_eq!(
            element(&created, "UserName"),
            user,
            "case {case:?}: expected the credential to belong to the named user, got {:?}",
            element(&created, "UserName")
        );
        assert_eq!(
            element(&created, "Status"),
            "Active",
            "case {case:?}: expected a new credential to be Active, got {:?}",
            element(&created, "Status")
        );

        // Which members carry the credential is the FORM the service issues; the other
        // form's members are absent rather than empty. A long-term API key is presented
        // as a bearer token, so its secret half is the whole credential; a user name and
        // password is presented as both halves, so the handle is read back too.
        let (secret, presented_user_name, absent) = match issuer.form {
            ServiceCredentialForm::LongTermApiKey => (
                element(&created, "ServiceCredentialSecret"),
                None,
                ["ServiceUserName", "ServicePassword"],
            ),
            ServiceCredentialForm::UserNameAndPassword => (
                element(&created, "ServicePassword"),
                Some(element(&created, "ServiceUserName")),
                ["ServiceCredentialAlias", "ServiceCredentialSecret"],
            ),
        };
        assert!(
            !secret.is_empty(),
            "case {case:?}: expected the create to report the secret half of the {:?} form",
            issuer.form
        );
        for member in absent {
            assert!(
                elements(&created, member).is_empty(),
                "case {case:?}: expected no {member} on the {:?} form, got {:?}",
                issuer.form,
                elements(&created, member)
            );
        }

        // The record is persisted: the listing filtered on the same principal reports it.
        let id = element(&created, "ServiceSpecificCredentialId");
        let (status, listed) = call(
            &router,
            "ListServiceSpecificCredentials",
            &[
                ("UserName", user.as_str()),
                ("ServiceName", requested.as_str()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the listing to succeed, got {status}: {listed}"
        );
        assert_eq!(
            elements(&listed, "ServiceSpecificCredentialId"),
            vec![id.clone()],
            "case {case:?}: expected the listing to report the minted credential, got {:?}",
            elements(&listed, "ServiceSpecificCredentialId")
        );
        assert_eq!(
            element(&listed, "ServiceName"),
            issuer.principal,
            "case {case:?}: expected the stored principal to be read back, got {:?}",
            element(&listed, "ServiceName")
        );

        // The question the ISSUING service's endpoint asks of a presented credential, in
        // the form that service issues: the account holds the verifier of the secret it
        // minted, so the credential resolves to the user it was created for — and only for
        // the service it was minted for, the credential being usable "only for the
        // specified service".
        let store = state::service_state(&*engine).expect("the IAM store");
        let store = store.lock();
        let now = now_secs();
        let authenticated = match &presented_user_name {
            Some(service_user_name) => store.service_specific_credential_for_user_name(
                &requested,
                service_user_name,
                &secret,
                now,
            ),
            None => store.service_specific_credential_for_secret(&requested, &secret, now),
        }
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected the minted credential to authenticate for {case:?}")
        });
        assert_eq!(
            authenticated.service_specific_credential_id, id,
            "case {case:?}: expected the secret to resolve to the minted credential, got {:?}",
            authenticated.service_specific_credential_id
        );
        assert_eq!(
            authenticated.user_name, user,
            "case {case:?}: expected the secret to speak for its own user, got {:?}",
            authenticated.user_name
        );
        for other in ISSUERS.iter().filter(|other| other.principal != case) {
            assert!(
                store
                    .service_specific_credential_for_secret(other.principal, &secret, now)
                    .is_none(),
                "case {case:?}: expected the secret to authenticate nothing for {:?}",
                other.principal
            );
        }
        // A secret the account never issued authenticates nothing for this service
        // either: it is the verifier that answers, not the service name.
        assert!(
            store
                .service_specific_credential_for_secret(case, &format!("{secret}x"), now)
                .is_none(),
            "case {case:?}: expected an unissued secret to authenticate nothing"
        );
    }
}

/// RULE: the catalog the create resolves a `ServiceName` against holds exactly the
/// principals a service-specific credential is issued for — each with the form that
/// service issues, resolved case-insensitively — and a name outside it names no such
/// service, so a create against one is refused `NoSuchEntity` (HTTP 404).
///
/// The rows are every issuing principal ([`ISSUERS`]), each also spelled in a case the
/// catalog does not hold, and names that neighbour one: a bare label, a name extending a
/// held one and a name prefixing it.
#[tokio::test]
async fn the_catalog_holds_exactly_the_principals_that_issue_a_credential() {
    for issuer in ISSUERS {
        let case = issuer.principal;
        for spelling in [case.to_string(), case.to_ascii_uppercase()] {
            let held = state::service_with_credentials(&spelling).unwrap_or_else(|| {
                panic!("case {spelling:?}: expected the catalog to hold {case:?}")
            });
            assert_eq!(
                held.service_name, case,
                "case {spelling:?}: expected the entry for {case:?}, got {:?}",
                held.service_name
            );
            assert_eq!(
                held.form, issuer.form,
                "case {spelling:?}: expected the {:?} form, got {:?}",
                issuer.form, held.form
            );
        }
    }

    // The catalog holds no entry beyond those principals, so the two statements of the
    // set agree in both directions.
    for entry in state::SERVICES_WITH_SPECIFIC_CREDENTIALS {
        assert!(
            ISSUERS
                .iter()
                .any(|issuer| issuer.principal == entry.service_name),
            "expected the catalog to hold only the issuing principals, got {:?}",
            entry.service_name
        );
    }

    // A name that merely neighbours a held principal names no such service, and the
    // create says so rather than minting anything.
    let (router, _engine) = router_with_engine();
    create_user(&router, "catalog.neighbour").await;
    for service in [
        "xray",
        "xray.amazonaws.com.example.net",
        "notxray.amazonaws.com",
    ] {
        assert!(
            state::service_with_credentials(service).is_none(),
            "case {service:?}: expected no catalog entry"
        );
        let (status, body) = call(
            &router,
            "CreateServiceSpecificCredential",
            &[
                ("UserName", "catalog.neighbour"),
                ("ServiceName", service),
            ],
        )
        .await;
        assert_eq!(
            status, 404,
            "case {service:?}: expected HTTP 404, got {status}: {body}"
        );
        assert_eq!(
            error_code(&body),
            "NoSuchEntity",
            "case {service:?}: expected NoSuchEntity, got {:?}: {body}",
            error_code(&body)
        );
        assert_eq!(
            element(&body, "Message"),
            format!("No such service {service} is supported for Service Specific Credentials"),
            "case {service:?}: expected IAM's catalog-miss sentence, got {body}"
        );
    }
}

/// RULE: `CredentialAgeDays` applies to every service that issues a long-term API key —
/// the credential expires that many days after it was created, and the expiry is stored
/// rather than recomputed per read.
///
/// The rows are every API-key issuer ([`ISSUERS`]) at each published bound of
/// `credentialAgeDays` (range 1..36600), so the parameter is exercised on each service
/// whose form takes it rather than on one of them.
#[tokio::test]
async fn a_credential_age_expires_every_long_term_api_key() {
    let (router, _engine) = router_with_engine();

    for issuer in ISSUERS
        .iter()
        .filter(|issuer| issuer.form == ServiceCredentialForm::LongTermApiKey)
    {
        for days in [1_i64, 36_600] {
            let case = format!("{} for {days} days", issuer.principal);
            // A user per row, so the per-service quota is not what a row runs into.
            let user = format!("aged.{}.{days}", issuer.principal.replace('.', "-"));
            create_user(&router, &user).await;
            let (status, created) = call(
                &router,
                "CreateServiceSpecificCredential",
                &[
                    ("UserName", user.as_str()),
                    ("ServiceName", issuer.principal),
                    ("CredentialAgeDays", &days.to_string()),
                ],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the API key to be minted, got {status}: {created}"
            );
            let created_at = instant(&created, "CreateDate");
            let expires_at = instant(&created, "ExpirationDate");
            assert_eq!(
                expires_at - created_at,
                days * SECONDS_PER_DAY,
                "case {case:?}: expected the expiry {} seconds after creation, got {}",
                days * SECONDS_PER_DAY,
                expires_at - created_at
            );

            let (status, listed) = call(
                &router,
                "ListServiceSpecificCredentials",
                &[("UserName", user.as_str())],
            )
            .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected the listing to succeed, got {status}: {listed}"
            );
            assert_eq!(
                element(&listed, "ExpirationDate"),
                element(&created, "ExpirationDate"),
                "case {case:?}: expected the stored expiry to be read back, got {:?}",
                element(&listed, "ExpirationDate")
            );
        }
    }
}
