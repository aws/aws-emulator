// SPDX-License-Identifier: CC0-1.0

//! The custom-domain workflow a polling client runs: a domain association is
//! provisioned asynchronously, so the record it answers is INCOMPLETE while the
//! provisioning runs and the client polls it to a TERMINAL status.
//!
//! Two rules, each asserted over a TABLE spanning what it generalises over rather
//! than over one recorded request:
//!
//! 1. An association's record carries only what the service has issued: a member it
//!    has no value for is ABSENT from the body — never present and empty — and a
//!    subdomain's `dnsRecord` is the unresolved placeholder until a record exists to
//!    publish, so `statusReason`, the certificate verification record and (on a
//!    REPORTED record) the apex subdomain's `prefix` are absent. The call that WROTE
//!    the association echoes the subdomain settings its caller configured, so the
//!    prefix it stated is the prefix that call answers.
//! 2. The clock drives every association to the `domainStatus` its CERTIFICATE rests
//!    at inside a bounded window — so a poll loop is always told where the association
//!    stands instead of hanging — the association hands the caller a verification
//!    record exactly where a certificate was requested AND can be issued, and the
//!    failure carries the certificate service's own fixed reason.
//! 3. `DeleteDomainAssociation` answers the record it removed, and the association is
//!    gone from the app afterwards: a read of it is the modelled 404, it is out of
//!    the app's listing, and the same name is associable again. (Implementing that
//!    operation is what lets the lifecycle above be driven end to end; no open issue
//!    carries its stub.)
//! 4. The CUSTOM-DOMAIN VERIFICATION workflow, over a table of domain classes: where a
//!    certificate is requested for the domain and a certificate authority can issue
//!    it, the association reports `certificateVerificationDNSRecord` — the three-field
//!    CNAME challenge `<owner under the domain> CNAME <validation target>` — beside one
//!    `dnsRecord` per subdomain naming the host that subdomain's branch is served at,
//!    while a domain no certificate could be issued for fails with the certificate
//!    service's additional-verification reason and no record at all.
//! 5. Those records are PUBLISHED where they are reported: a domain lying under a public
//!    hosted zone of the account has every record the association reports written into that
//!    zone, so each name server the zone is delegated to answers the reported owner
//!    AUTHORITATIVELY — rcode 0, the question echoed, exactly one CNAME to the reported
//!    target — while a domain the account holds no zone for is published nowhere, and
//!    deleting the association takes its records out of the zone again. Driven over both
//!    services' real wires (Amplify's restJson1 and Route 53's restXml `/2013-04-01/…`) on
//!    one shared engine, with each query carried through the register a client inside this
//!    emulator reaches a zone's name servers by (`service_common::authoritative_dns`).
//!
//! The harness (`Emulator`, `Reply`) is the one `app_branch_lifecycle` already drives;
//! only the cases are new.

use std::thread::sleep;
use std::time::Duration;

use serde_json::{json, Value};
use simple_dns::rdata::RData;
use simple_dns::{Name, Packet, PacketFlag, Question, QCLASS, QTYPE, RCODE, TYPE};

use service_common::authoritative_dns::{AuthoritativeDnsPlane, Querier, DNS_PORT};
use service_com_amazonaws_acm_certificatemanager::state::{
    PROVIDER_OPERATED_DOMAINS, RESERVED_SECOND_LEVEL_NAMES, RESERVED_TOP_LEVEL_LABELS,
};
use service_com_amazonaws_amplify_amplify::state::{
    DomainCertificateOutcome, CERTIFICATE_VERIFICATION_FAILED_REASON, DOMAIN_STATUS_STEP_MILLIS,
};
use service_com_amazonaws_route53_awsdnsv20130401::state::canonical_dns_name;

use crate::app_branch_lifecycle::{
    bool_member, list_member, string_member, Emulator, Reply, POLL_INTERVAL, POLL_PASSES,
};

/// The status a create answers with, which is the first of every progression.
const CREATING: &str = "CREATING";

/// The certificate types `CertificateType` models
/// (`smithy_query(query="shape",shape="CertificateType")`).
const AMPLIFY_MANAGED: &str = "AMPLIFY_MANAGED";
const CUSTOM: &str = "CUSTOM";

/// A certificate ARN satisfying `CertificateArn`'s modelled pattern
/// `^arn:aws:acm:[a-z0-9-]+:\d{12}:certificate\/.+$`
/// (`smithy_query(query="shape",shape="CertificateSettings")`).
const CUSTOM_CERTIFICATE_ARN: &str =
    "arn:aws:acm:us-east-1:000000000000:certificate/aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee";

/// `CreateDomainAssociation` over the wire.
async fn create_domain(emulator: &Emulator, app_id: &str, request: &Value) -> Reply {
    emulator
        .call("POST", &format!("/apps/{app_id}/domains"), Some(request))
        .await
}

/// `GetDomainAssociation` over the wire.
async fn get_domain(emulator: &Emulator, app_id: &str, domain_name: &str) -> Reply {
    emulator
        .call("GET", &format!("/apps/{app_id}/domains/{domain_name}"), None)
        .await
}

/// `DeleteDomainAssociation` over the wire.
async fn delete_domain(emulator: &Emulator, app_id: &str, domain_name: &str) -> Reply {
    emulator
        .call(
            "DELETE",
            &format!("/apps/{app_id}/domains/{domain_name}"),
            None,
        )
        .await
}

/// One `CreateDomainAssociation` request, and what rule 1 says the record it answers
/// must carry.
struct Case {
    /// What the case varies, named in every assertion it makes.
    case: &'static str,
    /// The `domainName` the request carries, which addresses the record afterwards.
    domain_name: &'static str,
    /// The certificate `type` the request asks for, and the record must report.
    certificate_type: &'static str,
    /// The `customCertificateArn` the request carries, if any.
    custom_certificate_arn: Option<&'static str>,
    /// `(prefix, dnsRecord)` per requested subdomain, in the order the request states
    /// them. Each expected record is written out rather than computed, so the table
    /// pins the form and not the implementation.
    sub_domains: &'static [(&'static str, &'static str)],
    /// What this case's CERTIFICATE comes to, which is what the statuses the clock
    /// walks the association through are read from: the domains under `example.com`,
    /// `example.net` and `example.org` are reserved by the registries, so no
    /// certificate authority issues for them, while an ordinary registrable name has a
    /// holder and a certificate the CALLER supplies is never verified at all.
    outcome: DomainCertificateOutcome,
}

/// The table: subdomain counts from none to several, prefixes from the apex (the
/// empty prefix) through single-label, hyphenated and digit-bearing ones, both
/// modelled certificate types, and both certificate verdicts on the domain name.
fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "apex subdomain only, default certificate",
            domain_name: "apex-only.example.com",
            certificate_type: AMPLIFY_MANAGED,
            custom_certificate_arn: None,
            sub_domains: &[("", "* CNAME <pending>")],
            outcome: DomainCertificateOutcome::Uncertifiable,
        },
        Case {
            case: "one labelled subdomain",
            domain_name: "labelled.example.com",
            certificate_type: AMPLIFY_MANAGED,
            custom_certificate_arn: None,
            sub_domains: &[("www", "www CNAME <pending>")],
            outcome: DomainCertificateOutcome::Uncertifiable,
        },
        Case {
            case: "apex and three labelled subdomains, mixed prefix forms",
            domain_name: "mixed.example.io",
            certificate_type: AMPLIFY_MANAGED,
            custom_certificate_arn: None,
            sub_domains: &[
                ("", "* CNAME <pending>"),
                ("docs-v2", "docs-v2 CNAME <pending>"),
                ("9lives", "9lives CNAME <pending>"),
                ("a", "a CNAME <pending>"),
            ],
            outcome: DomainCertificateOutcome::Managed,
        },
        Case {
            case: "no subdomains at all",
            domain_name: "bare.example.co.uk",
            certificate_type: AMPLIFY_MANAGED,
            custom_certificate_arn: None,
            sub_domains: &[],
            outcome: DomainCertificateOutcome::Managed,
        },
        Case {
            case: "the caller's own certificate",
            domain_name: "own-cert.example.net",
            certificate_type: CUSTOM,
            custom_certificate_arn: Some(CUSTOM_CERTIFICATE_ARN),
            sub_domains: &[("", "* CNAME <pending>"), ("beta", "beta CNAME <pending>")],
            outcome: DomainCertificateOutcome::Imported,
        },
    ]
}

impl Case {
    /// The request body this case sends.
    fn request(&self) -> Value {
        let settings: Vec<Value> = self
            .sub_domains
            .iter()
            .map(|(prefix, _)| json!({ "prefix": prefix, "branchName": "main" }))
            .collect();
        let mut request = json!({
            "domainName": self.domain_name,
            "subDomainSettings": settings,
        });
        if let Some(arn) = self.custom_certificate_arn {
            request["certificateSettings"] = json!({ "type": self.certificate_type, "customCertificateArn": arn });
        } else {
            request["certificateSettings"] = json!({ "type": self.certificate_type });
        }
        request
    }
}

/// How long to wait before expecting `steps` clock-owed status changes: the span the
/// service itself publishes, plus a margin for a slow machine.
fn past_the_status_steps(steps: i64) -> Duration {
    Duration::from_millis(
        u64::try_from(DOMAIN_STATUS_STEP_MILLIS.saturating_mul(steps) + 400).unwrap_or(1_400),
    )
}

/// Every path through `record` whose value is the EMPTY STRING, at any depth, as
/// `parent.member` paths.
///
/// A member the service has no value for is absent from the body, so a record that
/// reaches the wire carries no empty string anywhere: this is the invariant rule 1
/// states, checked over the whole record rather than member by member.
fn empty_string_members(path: &str, record: &Value, found: &mut Vec<String>) {
    match record {
        Value::String(text) if text.is_empty() => found.push(path.to_string()),
        Value::Object(members) => {
            for (name, value) in members {
                empty_string_members(&format!("{path}.{name}"), value, found);
            }
        }
        Value::Array(elements) => {
            for (index, value) in elements.iter().enumerate() {
                empty_string_members(&format!("{path}[{index}]"), value, found);
            }
        }
        _ => {}
    }
}

/// The member as a client sees it: JSON `null` for a member the body does not carry.
fn optional_member(record: &Value, member: &str) -> Value {
    record.get(member).cloned().unwrap_or(Value::Null)
}

/// Which view of an association an answer carries.
#[derive(Clone, Copy, Debug)]
enum Answer {
    /// The record the call that WROTE the association answered: its subdomain
    /// settings are the caller's configuration, echoed as configured.
    Written,
    /// The record a REPORTING operation answered: the service's own view, which
    /// carries a member only where it has a value for it.
    Reported,
}

/// Assert rule 1 over one answered record, whatever answered it: every call site is a
/// record read BEFORE the clock has moved the association past its create, which is
/// where nothing has been requested of the certificate service yet.
fn assert_only_valued_members(case: &str, from: &str, answer: Answer, record: &Value, expected: &Case) {
    if matches!(answer, Answer::Reported) {
        // The invariant over the WHOLE record, rather than member by member: a
        // reported record states no member it has no value for, so no string in it
        // anywhere is empty. A written record is exempt only for the configuration
        // it echoes, which is asserted per subdomain below.
        let mut empty = Vec::new();
        empty_string_members("$", record, &mut empty);
        assert!(
            empty.is_empty(),
            "case {case:?} ({from}): a member with no value is absent, but {empty:?} are \
             present and empty in {record:?}"
        );
    }
    assert_eq!(
        optional_member(record, "updateStatus"),
        Value::Null,
        "case {case:?} ({from}): no update is in progress, so updateStatus is absent, \
         got {record:?}"
    );
    assert_eq!(
        optional_member(record, "certificateVerificationDNSRecord"),
        Value::Null,
        "case {case:?} ({from}): nothing has been requested of the certificate service \
         yet, so there is no verification record, got {record:?}"
    );

    let certificate = record
        .get("certificate")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?} ({from}): no certificate in {record:?}"));
    assert_eq!(
        string_member(&certificate, "type"),
        expected.certificate_type,
        "case {case:?} ({from}): the certificate type follows the request, got {certificate:?}"
    );
    assert_eq!(
        optional_member(&certificate, "customCertificateArn"),
        expected
            .custom_certificate_arn
            .map_or(Value::Null, |arn| json!(arn)),
        "case {case:?} ({from}): the caller's certificate ARN is echoed, got {certificate:?}"
    );
    assert_eq!(
        optional_member(&certificate, "certificateVerificationDNSRecord"),
        Value::Null,
        "case {case:?} ({from}): the certificate carries no verification record either, \
         got {certificate:?}"
    );

    let sub_domains = list_member(record, "subDomains");
    assert_eq!(
        sub_domains.len(),
        expected.sub_domains.len(),
        "case {case:?} ({from}): expected {} subdomain(s), got {sub_domains:?}",
        expected.sub_domains.len()
    );
    for (actual, (prefix, dns_record)) in sub_domains.iter().zip(expected.sub_domains) {
        let setting = actual
            .get("subDomainSetting")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?} ({from}): no subDomainSetting in {actual:?}"));
        assert_eq!(
            optional_member(&setting, "prefix"),
            match answer {
                // The configuration the request stated, echoed as stated.
                Answer::Written => json!(prefix),
                // The service's own view: the empty prefix is the apex, the
                // associated domain itself, which has no prefix to report.
                Answer::Reported if prefix.is_empty() => Value::Null,
                Answer::Reported => json!(prefix),
            },
            "case {case:?} ({from}): expected the {answer:?} view of the prefix {prefix:?}, \
             got {setting:?}"
        );
        assert_eq!(
            string_member(actual, "dnsRecord"),
            *dns_record,
            "case {case:?} ({from}): until a record exists the subdomain reports the \
             placeholder, got {actual:?}"
        );
        assert!(
            !bool_member(actual, "verified"),
            "case {case:?} ({from}): nothing is verified while no DNS record is observed, \
             got {actual:?}"
        );
    }
}

/// Rule 1: a created association reports only what the service has issued.
#[tokio::test]
async fn a_created_association_omits_the_members_it_has_no_value_for() {
    let emulator = Emulator::new();

    for expected in cases() {
        let case = expected.case;
        let app_id = emulator.app_id_of_new_app(case).await;
        let created = create_domain(&emulator, &app_id, &expected.request()).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected HTTP 200 from CreateDomainAssociation, got {created:?}"
        );
        let record = created.member("domainAssociation");
        assert_eq!(
            optional_member(&record, "statusReason"),
            Value::Null,
            "case {case:?}: an association that is simply proceeding carries no reason, \
             got {record:?}"
        );
        assert_only_valued_members(case, "create", Answer::Written, &record, &expected);

        // The same record, read straight back: the create answered what it persisted,
        // and a read that arrives before the next due instant reports it unchanged.
        let read = get_domain(&emulator, &app_id, expected.domain_name).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected HTTP 200 from GetDomainAssociation, got {read:?}"
        );
        assert_only_valued_members(
            case,
            "read",
            Answer::Reported,
            &read.member("domainAssociation"),
            &expected,
        );
    }
}

/// Rule 2: a poll loop reaches the status the association's certificate rests at
/// inside a bounded window, is told why where no certificate could be requested, and
/// is handed a verification record exactly where one was.
#[tokio::test]
async fn a_poll_loop_reaches_the_status_the_certificate_rests_at() {
    let emulator = Emulator::new();

    for expected in cases() {
        let case = expected.case;
        let app_id = emulator.app_id_of_new_app(case).await;
        let created = create_domain(&emulator, &app_id, &expected.request()).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected HTTP 200 from CreateDomainAssociation, got {created:?}"
        );
        let rests_at = expected.outcome.settled_status();
        assert_eq!(
            string_member(&created.member("domainAssociation"), "domainStatus"),
            CREATING,
            "case {case:?}: provisioning is asynchronous, so a create answers the first \
             status of the progression, got {created:?}"
        );

        // The loop a client runs: poll until the status is the one the association
        // rests at. The budget is the whole progression plus a generous margin, so a
        // status the clock never reaches fails the case instead of hanging.
        let budget = expected.outcome.statuses().len() + 8;
        let mut record = Value::Null;
        let mut seen: Vec<String> = Vec::new();
        for _ in 0..budget {
            let read = get_domain(&emulator, &app_id, expected.domain_name).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: expected HTTP 200 from GetDomainAssociation, got {read:?}"
            );
            record = read.member("domainAssociation");
            let status = string_member(&record, "domainStatus");
            seen.push(status.clone());
            if status == rests_at {
                break;
            }
            sleep(past_the_status_steps(1));
        }
        assert_eq!(
            string_member(&record, "domainStatus"),
            rests_at,
            "case {case:?}: the poll must reach {rests_at:?} inside {budget} reads, saw \
             {seen:?}"
        );
        assert_eq!(
            optional_member(&record, "statusReason"),
            match expected.outcome {
                // The only failure here: no certificate authority issues for a domain
                // the registries reserve, and the certificate service's own fixed text
                // is what says so.
                DomainCertificateOutcome::Uncertifiable => {
                    json!(CERTIFICATE_VERIFICATION_FAILED_REASON)
                }
                // An association that is simply waiting on the caller's DNS records has
                // nothing to add about the status it is in.
                _ => Value::Null,
            },
            "case {case:?}: expected the {:?} reason, got {record:?}",
            expected.outcome
        );

        // The verification record exists exactly where a certificate was REQUESTED of
        // the certificate service and can be issued: a certificate the caller already
        // holds is never verified, and a domain no certificate can be requested for is
        // handed nothing to publish.
        let verification = optional_member(&record, "certificateVerificationDNSRecord");
        assert_eq!(
            verification.is_null(),
            expected.outcome != DomainCertificateOutcome::Managed,
            "case {case:?}: expected a verification record only for a requested managed \
             certificate ({:?}), got {record:?}",
            expected.outcome
        );
        let certificate = record
            .get("certificate")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: no certificate in {record:?}"));
        assert_eq!(
            optional_member(&certificate, "certificateVerificationDNSRecord"),
            verification,
            "case {case:?}: the certificate being verified carries the record the \
             association reports, got {certificate:?}"
        );

        // And the settled record is the same record on every later read: nothing a read
        // does moves it on, so looking again as many times as a client would answers the
        // same body each time.
        for pass in 0..3 {
            let again = get_domain(&emulator, &app_id, expected.domain_name).await;
            assert_eq!(
                again.member("domainAssociation"),
                record,
                "case {case:?}: a settled association reads the same on every call (pass \
                 {pass})"
            );
            sleep(POLL_INTERVAL);
        }
    }
}

/// Rule 3: a delete answers the record it removed, and the association is gone from
/// the app afterwards.
#[tokio::test]
async fn a_deleted_association_leaves_its_app_and_frees_its_name() {
    let emulator = Emulator::new();

    for expected in cases() {
        let case = expected.case;
        let app_id = emulator.app_id_of_new_app(case).await;
        let created = create_domain(&emulator, &app_id, &expected.request()).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected HTTP 200 from CreateDomainAssociation, got {created:?}"
        );

        let deleted = delete_domain(&emulator, &app_id, expected.domain_name).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: expected HTTP 200 from DeleteDomainAssociation, got {deleted:?}"
        );
        let removed = deleted.member("domainAssociation");
        assert_eq!(
            string_member(&removed, "domainName"),
            expected.domain_name,
            "case {case:?}: a delete answers the record it removed, got {removed:?}"
        );
        assert_only_valued_members(case, "delete", Answer::Reported, &removed, &expected);

        // Gone from the app: neither the read nor the listing can reach it.
        let read = get_domain(&emulator, &app_id, expected.domain_name).await;
        assert_eq!(
            read.status, 404,
            "case {case:?}: a deleted association is not found, got {read:?}"
        );
        assert_eq!(
            read.error_code.as_deref(),
            Some("NotFoundException"),
            "case {case:?}: expected the modelled NotFoundException, got {read:?}"
        );
        let listed = emulator
            .call("GET", &format!("/apps/{app_id}/domains"), None)
            .await;
        assert_eq!(
            listed.member("domainAssociations"),
            json!([]),
            "case {case:?}: the app lists no association after the delete, got {listed:?}"
        );
        let second_delete = delete_domain(&emulator, &app_id, expected.domain_name).await;
        assert_eq!(
            second_delete.status, 404,
            "case {case:?}: deleting what is already gone is not found, got {second_delete:?}"
        );

        // And the name is associable again, which is what removing it from the app's
        // map means.
        let again = create_domain(&emulator, &app_id, &expected.request()).await;
        assert_eq!(
            again.status, 200,
            "case {case:?}: the freed name is associable again, got {again:?}"
        );
    }

    // An association is addressed through its own app, so neither an unknown app nor
    // another app's association can be deleted here.
    let owner = emulator.app_id_of_new_app("delete-owner").await;
    let other = emulator.app_id_of_new_app("delete-other").await;
    let domain = "deletable.example.com";
    assert_eq!(
        create_domain(
            &emulator,
            &owner,
            &json!({ "domainName": domain, "subDomainSettings": [] })
        )
        .await
        .status,
        200,
        "case \"another app's association\": expected HTTP 200 from CreateDomainAssociation"
    );
    assert_eq!(
        delete_domain(&emulator, &other, domain).await.status,
        404,
        "case \"another app's association\": one app cannot delete another's"
    );
    assert_eq!(
        delete_domain(&emulator, "d0000000000000", domain).await.status,
        404,
        "case \"unknown app\": an association of an app that does not exist is not found"
    );
    assert_eq!(
        get_domain(&emulator, &owner, domain).await.status,
        200,
        "case \"another app's association\": the owner's association must still be readable"
    );
    // A malformed name is the same request-validation refusal every operation taking
    // a `domainName` gives, rather than a 404.
    let malformed = delete_domain(&emulator, &owner, "-bad.example.com").await;
    assert_eq!(
        malformed.status, 400,
        "case \"malformed name\": expected HTTP 400, got {malformed:?}"
    );
    assert_eq!(
        malformed.error_code.as_deref(),
        Some("ValidationException"),
        "case \"malformed name\": expected a request validation refusal, got {malformed:?}"
    );
}

/// The branch rule 4's associations point their subdomains at, created on the app
/// first so the records an association hands out name a branch that really exists.
const BRANCH: &str = "main";

/// The prefixes every rule-4 association asks for: the apex (the empty prefix, the
/// domain itself) and a labelled subdomain, so both forms of a subdomain record are
/// exercised by every row.
const VERIFIED_PREFIXES: &[&str] = &["", "www"];

/// One row of rule 4: a `domainName`, the certificate the request asks for, and what
/// the association's certificate therefore comes to.
struct Row {
    /// What the row varies, named in every assertion it makes.
    case: String,
    /// The `domainName` the association is created for.
    domain_name: String,
    /// The certificate `type` the request asks for.
    certificate_type: &'static str,
    /// What the certificate comes to, which decides the status the association rests
    /// at and whether it hands out a verification record.
    outcome: DomainCertificateOutcome,
}

/// Rule 4's table.
///
/// Which domains a public certificate can be issued for is the certificate service's
/// own verdict, so the rows are drawn from that service's own catalogues
/// (`service_com_amazonaws_acm_certificatemanager::state`: `RESERVED_SECOND_LEVEL_NAMES`,
/// `RESERVED_TOP_LEVEL_LABELS`, `PROVIDER_OPERATED_DOMAINS`), every entry of each:
///
/// * ordinary registrable names under delegated top-level labels — of two, three and
///   four labels, with hyphenated and digit-bearing labels — whose holder COULD publish
///   the evidence, so a managed certificate is requested and verified;
/// * one name under each name the registries reserve rather than delegate, and one
///   under each reserved top-level label;
/// * one name under each domain the provider operates, which no account is delegated;
/// * a certificate the CALLER holds, over both a certifiable and a reserved name:
///   nothing is requested, so neither name is judged at all.
fn verification_rows() -> Vec<Row> {
    let mut rows = vec![
        Row {
            case: "an ordinary two-label name".to_string(),
            domain_name: "amplify-probe.com".to_string(),
            certificate_type: AMPLIFY_MANAGED,
            outcome: DomainCertificateOutcome::Managed,
        },
        Row {
            case: "a three-label name under a country-code label".to_string(),
            domain_name: "shop.amplify-probe.co.uk".to_string(),
            certificate_type: AMPLIFY_MANAGED,
            outcome: DomainCertificateOutcome::Managed,
        },
        Row {
            case: "hyphenated and digit-bearing labels".to_string(),
            domain_name: "9to5-app.my-team.io".to_string(),
            certificate_type: AMPLIFY_MANAGED,
            outcome: DomainCertificateOutcome::Managed,
        },
        Row {
            case: "the caller's own certificate over a certifiable name".to_string(),
            domain_name: "imported.amplify-probe.net".to_string(),
            certificate_type: CUSTOM,
            outcome: DomainCertificateOutcome::Imported,
        },
        Row {
            case: "the caller's own certificate over a reserved name".to_string(),
            domain_name: "imported.example.org".to_string(),
            certificate_type: CUSTOM,
            outcome: DomainCertificateOutcome::Imported,
        },
    ];
    for reserved in RESERVED_SECOND_LEVEL_NAMES {
        rows.push(Row {
            case: format!("a name the registries reserve: under {reserved}"),
            domain_name: format!("site.{reserved}"),
            certificate_type: AMPLIFY_MANAGED,
            outcome: DomainCertificateOutcome::Uncertifiable,
        });
    }
    for label in RESERVED_TOP_LEVEL_LABELS {
        rows.push(Row {
            case: format!("a reserved top-level label: .{label}"),
            domain_name: format!("site.{label}"),
            certificate_type: AMPLIFY_MANAGED,
            outcome: DomainCertificateOutcome::Uncertifiable,
        });
    }
    for operated in PROVIDER_OPERATED_DOMAINS {
        rows.push(Row {
            case: format!("a domain the provider operates: under {operated}"),
            domain_name: format!("site.{operated}"),
            certificate_type: AMPLIFY_MANAGED,
            outcome: DomainCertificateOutcome::Uncertifiable,
        });
    }
    rows
}

impl Row {
    /// The request body this row sends.
    fn request(&self) -> Value {
        let settings: Vec<Value> = VERIFIED_PREFIXES
            .iter()
            .map(|prefix| json!({ "prefix": prefix, "branchName": BRANCH }))
            .collect();
        json!({
            "domainName": self.domain_name,
            "subDomainSettings": settings,
            "certificateSettings": match self.certificate_type {
                CUSTOM => json!({ "type": CUSTOM, "customCertificateArn": CUSTOM_CERTIFICATE_ARN }),
                other => json!({ "type": other }),
            },
        })
    }
}

/// The association `domain_name` names, polled until it rests at `rests_at`.
///
/// The wait is for the CONDITION and not for a span: each pass looks again, and the
/// pass count is generous enough that only a status the clock never reaches ends the
/// loop.
async fn settled_association(
    emulator: &Emulator,
    app_id: &str,
    case: &str,
    domain_name: &str,
    rests_at: &str,
) -> Value {
    let mut seen: Vec<String> = Vec::new();
    for _pass in 0..POLL_PASSES {
        let read = get_domain(emulator, app_id, domain_name).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: expected HTTP 200 from GetDomainAssociation, got {read:?}"
        );
        let record = read.member("domainAssociation");
        let status = string_member(&record, "domainStatus");
        if status == rests_at {
            return record;
        }
        seen.push(status);
        sleep(POLL_INTERVAL);
    }
    panic!("case {case:?}: the association never reached {rests_at:?}, saw {seen:?}")
}

/// The three fields of a DNS record a client reads out of an association: the owner,
/// the type and the target.
fn record_fields(case: &str, record: &str) -> (String, String, String) {
    let fields: Vec<&str> = record.split_whitespace().collect();
    assert_eq!(
        fields.len(),
        3,
        "case {case:?}: a DNS record the caller publishes is <owner> <type> <target>, \
         got {record:?}"
    );
    (
        fields[0].to_string(),
        fields[1].to_string(),
        fields[2].to_string(),
    )
}

/// A DNS name in the one form two spellings of it compare in, which is the form this
/// service's own edge reads a host in: lower case, no port, no trailing root dot. The
/// port matters because `App$defaultDomain` announces a `host[:port]` while a DNS record
/// carries a name alone.
fn dns_name(name: &str) -> String {
    let bare = name.trim_end_matches('.');
    let host = match bare.rsplit_once(':') {
        Some((host, port)) if port.chars().all(|digit| digit.is_ascii_digit()) => host,
        _ => bare,
    };
    host.to_ascii_lowercase()
}

/// Rule 4: a certificate that is requested and can be issued is verified through a
/// record the association hands the caller, beside the records its subdomains are
/// served under; a domain no certificate could be issued for fails instead.
#[tokio::test]
async fn an_association_hands_the_caller_the_records_its_certificate_waits_on() {
    let emulator = Emulator::new();

    for row in verification_rows() {
        let case = row.case.as_str();
        let app_id = emulator.app_id_of_new_app("verification").await;
        let branch = emulator
            .create_branch(&app_id, &json!({ "branchName": BRANCH }))
            .await;
        assert_eq!(
            branch.status, 200,
            "case {case:?}: expected HTTP 200 from CreateBranch, got {branch:?}"
        );
        let branch_label = string_member(&branch.member("branch"), "displayName");
        let default_domain =
            string_member(&emulator.get_app(&app_id).await.member("app"), "defaultDomain");
        // The host a client composes for that branch's site, which is what a subdomain
        // of this app is pointed at: the branch's label under the app's own announced
        // domain.
        let hosting_target = dns_name(&format!("{branch_label}.{default_domain}"));

        let created = create_domain(&emulator, &app_id, &row.request()).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected HTTP 200 from CreateDomainAssociation, got {created:?}"
        );

        let rests_at = row.outcome.settled_status();
        let record =
            settled_association(&emulator, &app_id, case, &row.domain_name, rests_at).await;
        let verification = optional_member(&record, "certificateVerificationDNSRecord");

        if row.outcome == DomainCertificateOutcome::Uncertifiable {
            // No certificate authority issues for this domain, so there is nothing for
            // the caller to publish, and the certificate service's own fixed text says
            // why.
            assert_eq!(
                verification,
                Value::Null,
                "case {case:?}: a domain no certificate can be requested for is handed no \
                 verification record, got {record:?}"
            );
            assert_eq!(
                string_member(&record, "statusReason"),
                CERTIFICATE_VERIFICATION_FAILED_REASON,
                "case {case:?}: the failure states the certificate service's reason, got \
                 {record:?}"
            );
            for sub_domain in list_member(&record, "subDomains") {
                assert!(
                    string_member(sub_domain, "dnsRecord").ends_with("<pending>"),
                    "case {case:?}: an association that never serves the domain publishes \
                     no subdomain record, got {sub_domain:?}"
                );
            }
            continue;
        }

        // Every other association is waiting on the caller, so the records the caller
        // has to publish exist: one per subdomain, naming the host that subdomain's
        // branch is served at.
        assert_eq!(
            optional_member(&record, "statusReason"),
            Value::Null,
            "case {case:?}: an association waiting on the caller's records has nothing to \
             add about its status, got {record:?}"
        );
        let sub_domains = list_member(&record, "subDomains");
        assert_eq!(
            sub_domains.len(),
            VERIFIED_PREFIXES.len(),
            "case {case:?}: expected one subdomain per requested prefix, got {sub_domains:?}"
        );
        for (sub_domain, prefix) in sub_domains.iter().zip(VERIFIED_PREFIXES) {
            let published = string_member(sub_domain, "dnsRecord");
            let (owner, kind, target) = record_fields(case, &published);
            // The apex subdomain is the domain itself, which a record reports as the
            // wildcard label rather than as an empty name.
            let expected_owner = if prefix.is_empty() { "*" } else { *prefix };
            assert_eq!(
                (owner.as_str(), kind.as_str(), dns_name(&target).as_str()),
                (expected_owner, "CNAME", hosting_target.as_str()),
                "case {case:?}: expected the subdomain {prefix:?} to be served at \
                 {hosting_target:?}, got {published:?}"
            );
            assert!(
                !bool_member(sub_domain, "verified"),
                "case {case:?}: nothing is verified until the published records are \
                 observed, got {sub_domain:?}"
            );
        }

        if row.outcome == DomainCertificateOutcome::Imported {
            // A certificate the caller already holds is imported, not verified: there is
            // no challenge to publish for it.
            assert_eq!(
                verification,
                Value::Null,
                "case {case:?}: a certificate the caller supplied is never verified, got \
                 {record:?}"
            );
            continue;
        }

        // The managed certificate's challenge: the owner is an underscore-prefixed name
        // under the associated domain, and the target is the validation name the
        // certificate service answers for, whose first label marks it as one.
        let published = verification
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: a requested managed certificate is verified through a \
                     record, got {record:?}"
                )
            })
            .to_string();
        let (owner, kind, target) = record_fields(case, &published);
        assert_eq!(
            kind, "CNAME",
            "case {case:?}: a certificate challenge is published as a CNAME, got {published:?}"
        );
        let domain = dns_name(&row.domain_name);
        let owner = dns_name(&owner);
        assert!(
            owner.ends_with(&format!(".{domain}")) && owner.len() > domain.len() + 1,
            "case {case:?}: the challenge's owner must be a name under {domain:?}, got \
             {published:?}"
        );
        assert!(
            owner.starts_with('_'),
            "case {case:?}: a challenge owner is an underscore-prefixed name, got {published:?}"
        );
        let target = dns_name(&target);
        assert!(
            target.starts_with('_') && target.contains('.'),
            "case {case:?}: the challenge target is a name under the validation domain, got \
             {published:?}"
        );
        assert_ne!(
            owner, target,
            "case {case:?}: a challenge points at the validation domain, not at itself, got \
             {published:?}"
        );
        let certificate = record
            .get("certificate")
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: no certificate in {record:?}"));
        assert_eq!(
            string_member(&certificate, "type"),
            AMPLIFY_MANAGED,
            "case {case:?}: the certificate type follows the request, got {certificate:?}"
        );
        assert_eq!(
            string_member(&certificate, "certificateVerificationDNSRecord"),
            published,
            "case {case:?}: the certificate carries the record the association reports, got \
             {certificate:?}"
        );

        // The record is the association's OWN: a second read reports the same one, and
        // another association of the same app is handed a different one.
        let again = get_domain(&emulator, &app_id, &row.domain_name).await;
        assert_eq!(
            optional_member(
                &again.member("domainAssociation"),
                "certificateVerificationDNSRecord"
            ),
            verification,
            "case {case:?}: the challenge a client polls for does not change between reads"
        );
        let other_name = format!("second.{}", row.domain_name);
        let other = create_domain(
            &emulator,
            &app_id,
            &json!({
                "domainName": other_name,
                "subDomainSettings": [],
                "certificateSettings": { "type": AMPLIFY_MANAGED },
            }),
        )
        .await;
        assert_eq!(
            other.status, 200,
            "case {case:?}: expected HTTP 200 for a second association, got {other:?}"
        );
        let other_record = settled_association(
            &emulator,
            &app_id,
            case,
            &other_name,
            DomainCertificateOutcome::Managed.settled_status(),
        )
        .await;
        assert_ne!(
            optional_member(&other_record, "certificateVerificationDNSRecord"),
            verification,
            "case {case:?}: each association is verified through its own challenge, got \
             {other_record:?}"
        );
    }
}

// ---------------------------------------------------------------------------------------
// Rule 5: the records an association reports are PUBLISHED in the account's own zone.
// ---------------------------------------------------------------------------------------

/// The host a Route 53 request addresses, which is also the routing signal the router
/// resolves that service from.
const DNS_ENDPOINT: &str = "route53.amazonaws.com";

/// How many name servers a public hosted zone is delegated to ("Route 53 assigns four name
/// servers to your hosted zone", the registrar's own documentation of the delegation).
const DELEGATED_NAME_SERVERS: usize = 4;

/// The id of every query rule 5 frames: one exchange is built and read back before the next
/// is framed, so it matches no other.
const QUERY_ID: u16 = 0x5c13;

/// One row of rule 5: the zone the account holds, the domain associated under (or outside)
/// it, and whether that zone is the authority for the domain.
struct PublicationRow {
    /// What the row varies, named in every assertion it makes.
    case: &'static str,
    /// The apex of the PUBLIC hosted zone the account creates.
    apex: &'static str,
    /// The `domainName` the association is created for.
    domain_name: &'static str,
    /// The subdomain prefixes the association asks for.
    prefixes: &'static [&'static str],
    /// Whether the account's zone covers `domain_name`, which is what decides whether the
    /// records the association reports are published at all.
    covered: bool,
}

/// Rule 5's table: where the associated domain sits against the zone's apex (the apex
/// itself, one label under it, two labels under it), how many subdomains the association
/// asks for and in which forms (none, one label, several labels, the apex prefix the
/// wildcard owner stands for), the registrable suffix the zone sits under (one the
/// registries delegate and one they reserve — a public zone of the account is the authority
/// for the name either way), and a domain the account holds no zone for at all.
const PUBLICATION_ROWS: &[PublicationRow] = &[
    PublicationRow {
        case: "the domain is the zone apex",
        apex: "amplify-dns-proof.net",
        domain_name: "amplify-dns-proof.net",
        prefixes: &["www"],
        covered: true,
    },
    PublicationRow {
        case: "a label under the apex of a zone on a reserved suffix",
        apex: "baseline-zone.example.net",
        domain_name: "site.baseline-zone.example.net",
        prefixes: &["www", ""],
        covered: true,
    },
    PublicationRow {
        case: "two labels under the apex, no subdomains at all",
        apex: "deep-zone.my-team.io",
        domain_name: "a.b.deep-zone.my-team.io",
        prefixes: &[],
        covered: true,
    },
    PublicationRow {
        case: "several subdomains of one branch",
        apex: "many-zone.amplify-dns-proof.org",
        domain_name: "many-zone.amplify-dns-proof.org",
        prefixes: &["www", "docs-v2", "9lives"],
        covered: true,
    },
    PublicationRow {
        case: "a domain the account holds no zone for",
        apex: "elsewhere.amplify-dns-proof.net",
        domain_name: "unhosted.amplify-dns-proof.com",
        prefixes: &["www"],
        covered: false,
    },
];

impl PublicationRow {
    /// The `CreateDomainAssociation` request this row sends.
    fn request(&self) -> Value {
        let settings: Vec<Value> = self
            .prefixes
            .iter()
            .map(|prefix| json!({ "prefix": prefix, "branchName": BRANCH }))
            .collect();
        json!({
            "domainName": self.domain_name,
            "subDomainSettings": settings,
            "certificateSettings": { "type": AMPLIFY_MANAGED },
        })
    }
}

/// Send one Route 53 request through the shared router and return `(status, body)`.
async fn dns_call(emulator: &Emulator, method: &str, uri: &str, body: &str) -> (u16, String) {
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header(http::header::HOST, DNS_ENDPOINT)
        .header(http::header::CONTENT_TYPE, "application/xml")
        .body(bytes::Bytes::from(body.to_owned()))
        .expect("a well-formed request");
    let response = emulator.dispatch(request).await;
    let status = response.status().as_u16();
    let body = String::from_utf8_lossy(&response.into_body()).to_string();
    (status, body)
}

/// Every value of `<{element}>` in a Route 53 reply, in document order.
fn xml_values(body: &str, element: &str) -> Vec<String> {
    let open = format!("<{element}>");
    let close = format!("</{element}>");
    let mut values = Vec::new();
    let mut rest = body;
    while let Some(start) = rest.find(&open) {
        let after = &rest[start + open.len()..];
        let Some(end) = after.find(&close) else { break };
        values.push(after[..end].to_string());
        rest = &after[end..];
    }
    values
}

/// Create a PUBLIC hosted zone for `apex` and return the bare (`Z…`) id it was minted with,
/// the way a client that owns the domain does.
async fn create_public_zone(emulator: &Emulator, case: &str, apex: &str) -> String {
    let body = format!(
        "<CreateHostedZoneRequest xmlns=\"https://route53.amazonaws.com/doc/2013-04-01/\">\
         <Name>{apex}</Name><CallerReference>{case}</CallerReference>\
         </CreateHostedZoneRequest>"
    );
    let (status, reply) = dns_call(emulator, "POST", "/2013-04-01/hostedzone", &body).await;
    assert_eq!(
        status, 201,
        "case {case:?}: creating the hosted zone {apex} must answer 201, got {status} {reply}"
    );
    let id = xml_values(&reply, "Id")
        .into_iter()
        .find(|id| id.starts_with("/hostedzone/"))
        .unwrap_or_else(|| panic!("case {case:?}: the reply must carry a zone id, got {reply}"));
    id.trim_start_matches("/hostedzone/").to_string()
}

/// The hosts the zone publishes in its delegation set, read back through `GetHostedZone` the
/// way a client that was handed the zone id does.
async fn delegation_set_of(emulator: &Emulator, case: &str, zone_id: &str) -> Vec<String> {
    let (status, reply) =
        dns_call(emulator, "GET", &format!("/2013-04-01/hostedzone/{zone_id}"), "").await;
    assert_eq!(
        status, 200,
        "case {case:?}: reading the hosted zone {zone_id} must answer 200, got {status} {reply}"
    );
    let hosts = xml_values(&reply, "NameServer");
    assert_eq!(
        hosts.len(),
        DELEGATED_NAME_SERVERS,
        "case {case:?}: expected {DELEGATED_NAME_SERVERS} published name servers, got {hosts:?}"
    );
    hosts
}

/// The record-set names the zone holds, as `ListResourceRecordSets` reports them.
async fn record_set_names(emulator: &Emulator, case: &str, zone_id: &str) -> Vec<String> {
    let (status, reply) = dns_call(
        emulator,
        "GET",
        &format!("/2013-04-01/hostedzone/{zone_id}/rrset"),
        "",
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: listing the record sets of {zone_id} must answer 200, got {status} \
         {reply}"
    );
    xml_values(&reply, "Name")
}

/// One question, as a client frames it on the wire: recursion NOT desired, which is what a
/// client asking an authoritative server sends.
fn query(name: &str, kind: QTYPE) -> Vec<u8> {
    let mut packet = Packet::new_query(QUERY_ID);
    packet.questions.push(Question::new(
        Name::new(name).expect("a well-formed name"),
        kind,
        QCLASS::CLASS(simple_dns::CLASS::IN),
        false,
    ));
    packet.build_bytes_vec().expect("the query encodes")
}

/// What one exchange with a name server came to.
#[derive(Debug)]
struct Answered {
    code: RCODE,
    authoritative: bool,
    /// The question the reply echoes, as `(name, qtype, qclass)`.
    questions: Vec<(String, QTYPE, QCLASS)>,
    /// The owner name of each answer record.
    owners: Vec<String>,
    /// The name inside each answer record whose data carries one.
    targets: Vec<String>,
}

/// Ask the name server published under `host` about `name` of `kind`, exactly as a client
/// following the zone's delegation does: resolve the published host, then exchange one DNS
/// message with the server at the address it resolves to.
fn asked(
    plane: &AuthoritativeDnsPlane,
    case: &str,
    host: &str,
    name: &str,
    kind: QTYPE,
) -> Answered {
    let addresses = plane.name_server_addresses(host);
    assert!(
        !addresses.is_empty(),
        "case {case:?}: the published name server {host:?} must resolve to an address, got \
         {addresses:?}"
    );
    let address = addresses[0];
    assert!(
        plane.answers_at(address, DNS_PORT),
        "case {case:?}: {host:?} must answer DNS at {address} on port {DNS_PORT}"
    );
    let reply = plane
        .reply(address, DNS_PORT, &query(name, kind), &Querier::nowhere())
        .unwrap_or_else(|| {
            panic!("case {case:?}: the server at {address} must answer the query for {name:?}")
        });
    let parsed = Packet::parse(&reply)
        .unwrap_or_else(|error| panic!("case {case:?}: the reply must parse: {error}"));
    assert_eq!(
        parsed.id(),
        QUERY_ID,
        "case {case:?}: the reply must carry the query's own id, got {parsed:?}"
    );
    Answered {
        code: parsed.rcode(),
        authoritative: parsed.has_flags(PacketFlag::AUTHORITATIVE_ANSWER),
        questions: parsed
            .questions
            .iter()
            .map(|question| {
                (
                    dns_name(&question.qname.to_string()),
                    question.qtype,
                    question.qclass,
                )
            })
            .collect(),
        owners: parsed
            .answers
            .iter()
            .map(|record| dns_name(&record.name.to_string()))
            .collect(),
        targets: parsed
            .answers
            .iter()
            .filter_map(|record| match &record.rdata {
                RData::CNAME(alias) => Some(dns_name(&alias.0.to_string())),
                _other => None,
            })
            .collect(),
    }
}

/// The name a client ASKS to read one published record: the owner itself, and — for the
/// WILDCARD owner the apex subdomain's record reports — a name that owner covers, because a
/// wildcard record set is not asked for by its own name but answers for the names beneath
/// it.
fn asked_name(owner: &str) -> String {
    match owner.strip_prefix("*.") {
        Some(covered) => format!("covered-by-the-wildcard.{covered}"),
        None => owner.to_string(),
    }
}

/// Whether `owner` is a WILDCARD owner, which is what the apex subdomain's record reports.
fn is_wildcard(owner: &str) -> bool {
    owner.starts_with("*.")
}

/// Whether the zone's record-set names (as `ListResourceRecordSets` reports them) include one
/// standing at `owner`.
///
/// Compared through the DNS service's own canonical form, because that is the form it stores
/// and reports a name in — the `*` of a wildcard label among them, which it spells as an
/// octal escape — so the comparison does not depend on the spelling either side wrote.
fn holds_record_at(held: &[String], owner: &str) -> bool {
    let owner = canonical_dns_name(owner);
    held.iter().any(|name| canonical_dns_name(name) == owner)
}

/// Assert that `host` answers the record standing at `owner` with exactly the one CNAME to
/// `target` the association reported, authoritatively and with the question echoed.
fn assert_answers_the_record(
    plane: &AuthoritativeDnsPlane,
    case: &str,
    host: &str,
    owner: &str,
    target: &str,
) {
    let name = asked_name(owner);
    let asked_about = format!("{case}: {name} asked of {host}");
    let answered = asked(plane, &asked_about, host, &name, QTYPE::TYPE(TYPE::CNAME));
    assert_eq!(
        answered.code,
        RCODE::NoError,
        "case {asked_about:?}: expected NOERROR for the reported record, got {answered:?}"
    );
    assert!(
        answered.authoritative,
        "case {asked_about:?}: the zone's own name server answers with authority, got \
         {answered:?}"
    );
    assert_eq!(
        answered.questions,
        vec![(
            dns_name(&name),
            QTYPE::TYPE(TYPE::CNAME),
            QCLASS::CLASS(simple_dns::CLASS::IN)
        )],
        "case {asked_about:?}: the question is echoed as it was asked, got {answered:?}"
    );
    assert_eq!(
        answered.owners,
        vec![dns_name(&name)],
        "case {asked_about:?}: expected exactly one answer, under the name asked about, got \
         {answered:?}"
    );
    assert_eq!(
        answered.targets,
        vec![dns_name(target)],
        "case {asked_about:?}: expected the reported target {target:?}, got {answered:?}"
    );
}

/// The name a reported record's owner stands at in DNS: the owner as reported for a name
/// already under the associated domain, and the LABEL a subdomain reports qualified with that
/// domain.
fn owner_in_dns(owner: &str, domain_name: &str) -> String {
    let owner = dns_name(owner);
    let domain = dns_name(domain_name);
    if owner == domain || owner.ends_with(&format!(".{domain}")) {
        return owner;
    }
    format!("{owner}.{domain}")
}

/// Every DNS record the association reports, as `(owner in DNS, target)`: the certificate
/// verification record, then one per subdomain.
fn reported_records(case: &str, record: &Value, domain_name: &str) -> Vec<(String, String)> {
    let mut reported = Vec::new();
    if let Some(published) = optional_member(record, "certificateVerificationDNSRecord").as_str() {
        let (owner, kind, target) = record_fields(case, published);
        assert_eq!(
            kind, "CNAME",
            "case {case:?}: a certificate challenge is published as a CNAME, got {published:?}"
        );
        reported.push((owner_in_dns(&owner, domain_name), target));
    }
    for sub_domain in list_member(record, "subDomains") {
        let published = string_member(sub_domain, "dnsRecord");
        let (owner, kind, target) = record_fields(case, &published);
        assert_eq!(
            kind, "CNAME",
            "case {case:?}: a subdomain is served under a CNAME, got {published:?}"
        );
        reported.push((owner_in_dns(&owner, domain_name), target));
    }
    reported
}

/// Rule 5: a domain association whose domain lies under a public hosted zone of the account
/// PUBLISHES every DNS record it reports into that zone, so each of the zone's own name
/// servers answers the reported owner authoritatively with the single CNAME to the reported
/// target; a domain the account holds no zone for is published nowhere, and deleting the
/// association takes its records out of the zone again.
#[tokio::test]
async fn the_records_an_association_reports_are_served_by_the_zones_name_servers() {
    for row in PUBLICATION_ROWS {
        let case = row.case;
        // A fresh store per row, so one row's zone or association cannot explain another's.
        let (emulator, engine) = Emulator::with_dns();
        let zone = create_public_zone(&emulator, case, row.apex).await;
        let plane = AuthoritativeDnsPlane::of(&*engine).expect("the engine vends the register");

        let app_id = emulator.app_id_of_new_app("publication").await;
        let branch = emulator
            .create_branch(&app_id, &json!({ "branchName": BRANCH }))
            .await;
        assert_eq!(
            branch.status, 200,
            "case {case:?}: expected HTTP 200 from CreateBranch, got {branch:?}"
        );
        let created = create_domain(&emulator, &app_id, &row.request()).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected HTTP 200 from CreateDomainAssociation, got {created:?}"
        );

        // The association is driven to the status it rests at, which is where it reports the
        // records the caller was told to look for — the poll a client runs.
        let record = settled_association(
            &emulator,
            &app_id,
            case,
            row.domain_name,
            DomainCertificateOutcome::Managed.settled_status(),
        )
        .await;
        let reported = reported_records(case, &record, row.domain_name);
        assert_eq!(
            reported.len(),
            1 + row.prefixes.len(),
            "case {case:?}: expected the verification record and one per subdomain, got \
             {reported:?} from {record:?}"
        );

        let hosts = delegation_set_of(&emulator, case, &zone).await;
        let held = record_set_names(&emulator, case, &zone).await;

        if !row.covered {
            // The account publishes no authority for this domain, so there is nothing for
            // Amplify to write into: the API still reports the records, and the zone the
            // account does hold carries none of them.
            for (owner, _target) in &reported {
                assert!(
                    !holds_record_at(&held, owner),
                    "case {case:?}: a domain outside the zone publishes nothing in it, but \
                     {owner:?} is among {held:?}"
                );
            }
            let (owner, _target) = &reported[0];
            let answered = asked(&plane, case, &hosts[0], owner, QTYPE::TYPE(TYPE::CNAME));
            assert!(
                answered.owners.is_empty(),
                "case {case:?}: a name outside every zone of the account is answered by no \
                 record, got {answered:?}"
            );
            continue;
        }

        for (owner, target) in &reported {
            assert!(
                holds_record_at(&held, owner),
                "case {case:?}: the zone must hold a record set at {owner:?}, got {held:?}"
            );
            // EVERY name server the zone is delegated to answers it, which is what a client
            // following the delegation reaches.
            for host in &hosts {
                assert_answers_the_record(&plane, case, host, owner, target);
            }
        }

        // Nothing here is canned: a name of the zone the association never reported does not
        // exist — asked only where no WILDCARD record stands, since a wildcard answers for
        // the names beneath it by design.
        if !reported.iter().any(|(owner, _target)| is_wildcard(owner)) {
            let unreported = format!("not-reported.{}", row.domain_name);
            let absent = asked(
                &plane,
                case,
                &hosts[0],
                &unreported,
                QTYPE::TYPE(TYPE::CNAME),
            );
            assert_eq!(
                absent.code,
                RCODE::NameError,
                "case {case:?}: a name the association published nothing at does not exist, \
                 got {absent:?}"
            );
        }

        // The records belong to the association, so deleting it takes them out of the zone
        // and the same question comes back as the absence it now is.
        let deleted = delete_domain(&emulator, &app_id, row.domain_name).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: expected HTTP 200 from DeleteDomainAssociation, got {deleted:?}"
        );
        let held_after = record_set_names(&emulator, case, &zone).await;
        for (owner, _target) in &reported {
            assert!(
                !holds_record_at(&held_after, owner),
                "case {case:?}: the deleted association's record {owner:?} is gone, got \
                 {held_after:?}"
            );
        }
        let (owner, _target) = &reported[0];
        let after = asked(
            &plane,
            case,
            &hosts[0],
            &asked_name(owner),
            QTYPE::TYPE(TYPE::CNAME),
        );
        assert_eq!(
            after.code,
            RCODE::NameError,
            "case {case:?}: the withdrawn record is gone from the answer, got {after:?}"
        );
    }
}
