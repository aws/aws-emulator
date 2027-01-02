// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the TLS inspection configuration: the
//! `CreateTLSInspectionConfiguration`, `DescribeTLSInspectionConfiguration`,
//! `UpdateTLSInspectionConfiguration`, `DeleteTLSInspectionConfiguration` and
//! `ListTLSInspectionConfigurations` operations.
//!
//! Every test drives the service the way a client does, through the shared
//! [`Harness`] in `crate::harness`: an awsJson1_0 `POST /` with
//! `X-Amz-Target: NetworkFirewall_20201112.<OperationName>`, so what is asserted
//! is the WIRE behaviour and not a handler's return value.
//!
//! The tests are tables: each row is one input in the class the rule covers, and
//! every assertion names its row and the actual value.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_common::acm_certificate_associations::CertificateAssociationDirectory;

use crate::harness::{
    error_code, error_message, is_uuid_form, minimal_policy_document, string_at, with_tag_list,
    Harness, ACCOUNT, NOT_FOUND_MESSAGE, REGION,
};

/// The error code every bad-request refusal of these operations carries.
const INVALID_REQUEST: &str = "InvalidRequestException";

/// The error code a miss carries.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The error code the in-use refusal of a delete carries.
const INVALID_OPERATION: &str = "InvalidOperationException";

/// The error code a stale `UpdateToken` is refused with.
const INVALID_TOKEN: &str = "InvalidTokenException";

/// What a delete refused because something still references the object carries
/// (`crate::state::DELETE_IN_USE_MESSAGE`).
const DELETE_IN_USE_MESSAGE: &str = "Unable to delete the object because it is still in use";

/// What a configuration that does not carry exactly one server certificate
/// configuration is refused with.
const EXACTLY_ONE_MESSAGE: &str = "Exactly one ServerCertificateConfiguration must be set";

/// What an update that would give a firewall policy a TLS inspection
/// configuration it did not have, or take the one it had away, is refused with.
const BINDING_MESSAGE: &str =
    "TLS inspection configuration can't be added or removed when updating your firewall policy";

/// How long a poll for a transition the clock owes waits before giving up.
///
/// Generous: the release it waits for falls due a fraction of a second after the
/// call that starts it, so this is a backstop for a transition that is never
/// coming, never a budget a healthy run spends.
const POLL_DEADLINE: Duration = Duration::from_secs(30);

/// How long a poll waits between two looks.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The ARN a TLS inspection configuration of `name` carries in the region these
/// tests sign for: its own `tls-configuration` resource type.
fn configuration_arn(name: &str) -> String {
    format!("arn:aws:network-firewall:{REGION}:{ACCOUNT}:tls-configuration/{name}")
}

/// A Certificate Manager certificate ARN, numbered — the resource
/// `ServerCertificate$ResourceArn` and
/// `ServerCertificateConfiguration$CertificateAuthorityArn` each name.
fn acm_certificate(index: u8) -> String {
    format!("arn:aws:acm:{REGION}:{ACCOUNT}:certificate/{index:08x}-1111-1111-1111-111111111111")
}

/// A minimal `FirewallPolicy` document that names the TLS inspection
/// configuration `configuration`, or names none when it is `None`.
fn policy_document_using(configuration: Option<&str>) -> Value {
    let mut document = minimal_policy_document();
    if let Some(configuration) = configuration {
        document["TLSInspectionConfigurationArn"] = json!(configuration_arn(configuration));
    }
    document
}

/// One update of a firewall policy's TLS inspection configuration binding, named
/// for the transition it stands for.
struct BindingCase {
    label: &'static str,
    /// The firewall policy the row creates and then updates.
    policy: &'static str,
    /// The TLS inspection configuration the policy is CREATED naming, if any.
    stored: Option<&'static str>,
    /// The one the update's `FirewallPolicy` document names, if any.
    submitted: Option<&'static str>,
    /// Whether the update asks for a dry run.
    dry_run: bool,
    /// Whether the rule refuses this transition.
    refused: bool,
}

/// One TLS inspection configuration document, named for the class of document it
/// stands for.
struct ConfigurationCase {
    label: &'static str,
    name: &'static str,
    document: Value,
    /// Every Certificate Manager certificate the document references, inbound
    /// server certificates and the outbound CA certificate alike.
    certificates: Vec<String>,
}

/// The documents the round-trip rule is asserted over: they vary along what that
/// rule generalises over — which direction of inspection the one server
/// certificate configuration configures, how many certificates it names, how many
/// scopes it carries and how each scope selects traffic (addresses, port ranges,
/// protocol numbers, a domain list), and which of the optional revocation and
/// decryption settings are set.
fn configuration_cases() -> Vec<ConfigurationCase> {
    vec![
        ConfigurationCase {
            label: "inbound inspection: one server certificate and one port scope",
            name: "tls-inbound",
            document: json!({
                "ServerCertificateConfigurations": [{
                    "ServerCertificates": [{ "ResourceArn": acm_certificate(1) }],
                    "Scopes": [{
                        "Sources": [{ "AddressDefinition": "10.0.0.0/16" }],
                        "Destinations": [{ "AddressDefinition": "0.0.0.0/0" }],
                        "SourcePorts": [{ "FromPort": 0, "ToPort": 65535 }],
                        "DestinationPorts": [{ "FromPort": 443, "ToPort": 443 }],
                        "Protocols": [6],
                    }],
                }],
            }),
            certificates: vec![acm_certificate(1)],
        },
        ConfigurationCase {
            label: "outbound inspection: a CA certificate and a domain scope",
            name: "tls-outbound",
            document: json!({
                "ServerCertificateConfigurations": [{
                    "CertificateAuthorityArn": acm_certificate(2),
                    "Scopes": [{
                        "Protocols": [6],
                        "DomainMatch": { "Domains": ["example.com", "*.example.org"] },
                        "DecryptionAction": "DECRYPT",
                        "DeploymentMode": "ALL",
                    }],
                    "DefaultDecryptionBehavior": "BYPASS",
                    "CheckCertificateRevocationStatus": {
                        "RevokedStatusAction": "DROP",
                        "UnknownStatusAction": "PASS",
                    },
                }],
            }),
            certificates: vec![acm_certificate(2)],
        },
        ConfigurationCase {
            label: "both directions: two server certificates, a CA and two scopes",
            name: "tls-both",
            document: json!({
                "ServerCertificateConfigurations": [{
                    "ServerCertificates": [
                        { "ResourceArn": acm_certificate(3) },
                        { "ResourceArn": acm_certificate(4) },
                    ],
                    "CertificateAuthorityArn": acm_certificate(5),
                    "Scopes": [
                        {
                            "Sources": [{ "AddressDefinition": "10.1.0.0/16" }],
                            "Destinations": [{ "AddressDefinition": "10.2.0.0/16" }],
                            "SourcePorts": [{ "FromPort": 1024, "ToPort": 65535 }],
                            "DestinationPorts": [{ "FromPort": 443, "ToPort": 443 }],
                            "Protocols": [6],
                            "DeploymentMode": "TRANSPARENT_FIREWALL_ONLY",
                        },
                        {
                            "Protocols": [6],
                            "DomainMatch": { "Domains": ["inspect.example.net"] },
                            "DecryptionAction": "BYPASS",
                            "DeploymentMode": "EXPLICIT_PROXY_ONLY",
                        },
                    ],
                }],
            }),
            certificates: vec![
                acm_certificate(3),
                acm_certificate(4),
                acm_certificate(5),
            ],
        },
        ConfigurationCase {
            label: "a configuration with no scope at all",
            name: "tls-no-scope",
            document: json!({
                "ServerCertificateConfigurations": [{
                    "ServerCertificates": [{ "ResourceArn": acm_certificate(6) }],
                }],
            }),
            certificates: vec![acm_certificate(6)],
        },
    ]
}

/// The `Certificates` member the response reports for `document`: one entry per
/// inbound server certificate, carrying the ARN the document named.
fn expected_certificates(case: &ConfigurationCase) -> Value {
    let entries: Vec<Value> = case.document["ServerCertificateConfigurations"][0]
        ["ServerCertificates"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|certificate| json!({ "CertificateArn": certificate["ResourceArn"] }))
        .collect();
    if entries.is_empty() {
        Value::Null
    } else {
        json!(entries)
    }
}

/// The `CertificateAuthority` member the response reports for `document`: the ARN
/// of the outbound CA certificate, if the document names one.
fn expected_certificate_authority(case: &ConfigurationCase) -> Value {
    match &case.document["ServerCertificateConfigurations"][0]["CertificateAuthorityArn"] {
        Value::Null => Value::Null,
        arn => json!({ "CertificateArn": arn }),
    }
}

/// RULE: a TLS inspection configuration is a resource of this service: the create
/// stores the submitted document under a `tls-configuration/<name>` ARN with a
/// server-minted id and token, a read reports back exactly what was stored, the
/// listing carries its name and ARN, and a delete removes it.
///
/// The rows span the document classes [`configuration_cases`] describes.
#[tokio::test]
async fn a_tls_inspection_configuration_round_trips_through_its_own_operations() {
    let harness = Harness::new();
    for case in configuration_cases() {
        let created = harness
            .ok(
                "CreateTLSInspectionConfiguration",
                &json!({
                    "TLSInspectionConfigurationName": case.name,
                    "TLSInspectionConfiguration": case.document,
                    "Description": format!("{} configuration", case.label),
                }),
            )
            .await;
        let response = &created["TLSInspectionConfigurationResponse"];
        assert_eq!(
            response["TLSInspectionConfigurationName"],
            json!(case.name),
            "case {}: expected the name the request gave, got {created:?}",
            case.label
        );
        assert_eq!(
            response["TLSInspectionConfigurationArn"],
            json!(configuration_arn(case.name)),
            "case {}: expected the ARN built from the request's region, got {created:?}",
            case.label
        );
        assert!(
            is_uuid_form(string_at(
                &created,
                &[
                    "TLSInspectionConfigurationResponse",
                    "TLSInspectionConfigurationId"
                ]
            )),
            "case {}: expected a server-minted id, got {created:?}",
            case.label
        );
        assert!(
            is_uuid_form(string_at(&created, &["UpdateToken"])),
            "case {}: expected a server-minted update token, got {created:?}",
            case.label
        );
        assert_eq!(
            response["TLSInspectionConfigurationStatus"],
            json!("ACTIVE"),
            "case {}: expected the configuration ready to be used, got {created:?}",
            case.label
        );
        assert_eq!(
            response["NumberOfAssociations"],
            json!(0),
            "case {}: expected no policy using the new configuration, got {created:?}",
            case.label
        );
        assert_eq!(
            response["EncryptionConfiguration"],
            json!({ "Type": "AWS_OWNED_KMS_KEY", "KeyId": "AWS_OWNED_KMS_KEY" }),
            "case {}: expected the default encryption settings, got {created:?}",
            case.label
        );
        assert_eq!(
            response["Certificates"],
            expected_certificates(&case),
            "case {}: expected the inbound certificates the document names, got {created:?}",
            case.label
        );
        assert_eq!(
            response["CertificateAuthority"],
            expected_certificate_authority(&case),
            "case {}: expected the outbound CA the document names, got {created:?}",
            case.label
        );

        // The read reports the stored document and the same high-level properties
        // the create minted.
        let described = harness
            .ok(
                "DescribeTLSInspectionConfiguration",
                &json!({ "TLSInspectionConfigurationName": case.name }),
            )
            .await;
        assert_eq!(
            described["TLSInspectionConfiguration"], case.document,
            "case {}: expected the document as submitted, got {described:?}",
            case.label
        );
        assert_eq!(
            described["TLSInspectionConfigurationResponse"],
            with_tag_list(response),
            "case {}: expected the stored response, got {described:?}",
            case.label
        );
        assert_eq!(
            described["UpdateToken"], created["UpdateToken"],
            "case {}: expected the token the create minted, got {described:?}",
            case.label
        );

        // The same configuration is reachable by ARN alone.
        let by_arn = harness
            .ok(
                "DescribeTLSInspectionConfiguration",
                &json!({ "TLSInspectionConfigurationArn": configuration_arn(case.name) }),
            )
            .await;
        assert_eq!(
            by_arn, described,
            "case {}: expected the ARN to name the same configuration as the name, got {by_arn:?}",
            case.label
        );
    }

    // The listing carries every stored configuration, in name order.
    let listed = harness
        .ok("ListTLSInspectionConfigurations", &json!({}))
        .await;
    let mut expected: Vec<Value> = configuration_cases()
        .iter()
        .map(|case| json!({ "Name": case.name, "Arn": configuration_arn(case.name) }))
        .collect();
    expected.sort_by_key(|entry| entry["Name"].as_str().unwrap_or_default().to_string());
    assert_eq!(
        listed["TLSInspectionConfigurations"],
        json!(expected),
        "expected every stored configuration in name order, got {listed:?}"
    );

    // A delete reports the removed configuration as DELETING, and it is then gone
    // from the read and from the listing.
    for case in configuration_cases() {
        let deleted = harness
            .ok(
                "DeleteTLSInspectionConfiguration",
                &json!({ "TLSInspectionConfigurationName": case.name }),
            )
            .await;
        assert_eq!(
            deleted["TLSInspectionConfigurationResponse"]["TLSInspectionConfigurationStatus"],
            json!("DELETING"),
            "case {}: expected the terminal status of the removed configuration, got {deleted:?}",
            case.label
        );
        let (status, body) = harness
            .call(
                "DescribeTLSInspectionConfiguration",
                &json!({ "TLSInspectionConfigurationName": case.name }),
            )
            .await;
        assert_eq!(
            (
                status,
                error_code(&body).as_str(),
                error_message(&body).as_str()
            ),
            (400, NOT_FOUND, NOT_FOUND_MESSAGE),
            "case {}: expected the deleted configuration to be gone, got {status} {body:?}",
            case.label
        );
    }
    let listed = harness
        .ok("ListTLSInspectionConfigurations", &json!({}))
        .await;
    assert_eq!(
        listed["TLSInspectionConfigurations"],
        json!([]),
        "expected an empty listing once every configuration is deleted, got {listed:?}"
    );
}

/// RULE: a TLS inspection configuration carries exactly one server certificate
/// configuration, so a document carrying any other number of them is refused and
/// nothing is stored.
///
/// The rows span the ways a document misses that count: the member absent, an
/// empty list, and lists of two and of three entries.
#[tokio::test]
async fn a_configuration_without_exactly_one_server_certificate_configuration_is_refused() {
    let entry = json!({ "ServerCertificates": [{ "ResourceArn": acm_certificate(7) }] });
    // (case, the submitted document)
    let rows: [(&str, Value); 4] = [
        ("no ServerCertificateConfigurations member", json!({})),
        (
            "an empty ServerCertificateConfigurations list",
            json!({ "ServerCertificateConfigurations": [] }),
        ),
        (
            "two server certificate configurations",
            json!({ "ServerCertificateConfigurations": [entry.clone(), entry.clone()] }),
        ),
        (
            "three server certificate configurations",
            json!({
                "ServerCertificateConfigurations": [entry.clone(), entry.clone(), entry.clone()],
            }),
        ),
    ];

    let harness = Harness::new();
    for (case, document) in rows {
        let (status, body) = harness
            .call(
                "CreateTLSInspectionConfiguration",
                &json!({
                    "TLSInspectionConfigurationName": "tls-refused",
                    "TLSInspectionConfiguration": document,
                }),
            )
            .await;
        assert_eq!(
            (
                status,
                error_code(&body).as_str(),
                error_message(&body).as_str()
            ),
            (400, INVALID_REQUEST, EXACTLY_ONE_MESSAGE),
            "case {case:?}: expected the create refused, got {status} {body:?}"
        );

        // Nothing was stored, so the name is still free and the listing is empty.
        let listed = harness
            .ok("ListTLSInspectionConfigurations", &json!({}))
            .await;
        assert_eq!(
            listed["TLSInspectionConfigurations"],
            json!([]),
            "case {case:?}: expected the refused create to store nothing, got {listed:?}"
        );

        // The SAME document is refused by the update, which holds a submitted
        // document to the same rule.
        let (status, body) = harness
            .call(
                "UpdateTLSInspectionConfiguration",
                &json!({
                    "TLSInspectionConfigurationName": "tls-refused",
                    "TLSInspectionConfiguration": document,
                    "UpdateToken": "00000000-0000-0000-0000-000000000000",
                }),
            )
            .await;
        assert_eq!(
            (
                status,
                error_code(&body).as_str(),
                error_message(&body).as_str()
            ),
            (400, INVALID_REQUEST, EXACTLY_ONE_MESSAGE),
            "case {case:?}: expected the update refused on the same rule, got {status} {body:?}"
        );
    }
}

/// RULE: an update replaces the stored document under the caller's token and
/// re-mints that token, so a later read reports the new document and the stale
/// token no longer opens an update.
///
/// The rows span replacing the certificates, replacing the scopes, and adding the
/// outbound CA beside the inbound certificates.
#[tokio::test]
async fn an_update_replaces_the_stored_document_under_the_current_token() {
    // (case, the document the update submits)
    let rows: [(&str, Value); 3] = [
        (
            "another inbound certificate",
            json!({
                "ServerCertificateConfigurations": [{
                    "ServerCertificates": [{ "ResourceArn": acm_certificate(11) }],
                }],
            }),
        ),
        (
            "a narrower scope",
            json!({
                "ServerCertificateConfigurations": [{
                    "ServerCertificates": [{ "ResourceArn": acm_certificate(11) }],
                    "Scopes": [{
                        "Protocols": [6],
                        "DestinationPorts": [{ "FromPort": 8443, "ToPort": 8443 }],
                    }],
                }],
            }),
        ),
        (
            "an outbound CA beside the inbound certificate",
            json!({
                "ServerCertificateConfigurations": [{
                    "ServerCertificates": [{ "ResourceArn": acm_certificate(11) }],
                    "CertificateAuthorityArn": acm_certificate(12),
                    "Scopes": [{ "Protocols": [6] }],
                }],
            }),
        ),
    ];

    let harness = Harness::new();
    let name = "tls-updated";
    let created = harness
        .ok(
            "CreateTLSInspectionConfiguration",
            &json!({
                "TLSInspectionConfigurationName": name,
                "TLSInspectionConfiguration": json!({
                    "ServerCertificateConfigurations": [{
                        "ServerCertificates": [{ "ResourceArn": acm_certificate(10) }],
                    }],
                }),
                "Description": "the configuration before any update",
            }),
        )
        .await;
    let mut token = string_at(&created, &["UpdateToken"]).to_string();

    for (case, document) in rows {
        let stale = token.clone();
        let updated = harness
            .ok(
                "UpdateTLSInspectionConfiguration",
                &json!({
                    "TLSInspectionConfigurationName": name,
                    "TLSInspectionConfiguration": document,
                    "UpdateToken": stale,
                    "Description": format!("updated with {case}"),
                }),
            )
            .await;
        let minted = string_at(&updated, &["UpdateToken"]).to_string();
        assert!(
            is_uuid_form(&minted) && minted != stale,
            "case {case:?}: expected a freshly minted token, got {updated:?}"
        );

        let described = harness
            .ok(
                "DescribeTLSInspectionConfiguration",
                &json!({ "TLSInspectionConfigurationName": name }),
            )
            .await;
        assert_eq!(
            described["TLSInspectionConfiguration"], document,
            "case {case:?}: expected the replaced document, got {described:?}"
        );
        assert_eq!(
            described["UpdateToken"],
            json!(minted),
            "case {case:?}: expected the token the update minted, got {described:?}"
        );
        assert_eq!(
            described["TLSInspectionConfigurationResponse"]["Description"],
            json!(format!("updated with {case}")),
            "case {case:?}: expected the description the update gave, got {described:?}"
        );
        assert_eq!(
            described["TLSInspectionConfigurationResponse"]["TLSInspectionConfigurationId"],
            created["TLSInspectionConfigurationResponse"]["TLSInspectionConfigurationId"],
            "case {case:?}: expected the resource's id to survive the update, got {described:?}"
        );

        // The token the update consumed no longer opens another one.
        let (status, body) = harness
            .call(
                "UpdateTLSInspectionConfiguration",
                &json!({
                    "TLSInspectionConfigurationName": name,
                    "TLSInspectionConfiguration": document,
                    "UpdateToken": stale,
                }),
            )
            .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, INVALID_TOKEN),
            "case {case:?}: expected the stale token refused, got {status} {body:?}"
        );

        token = minted;
    }
}

/// RULE: a firewall policy uses a TLS inspection configuration by naming its ARN,
/// so the configuration reports how many policies use it and is not deleted while
/// any of them does.
///
/// The rows span the two generations of firewall policy that carry the member, so
/// the count is read from both policy stores.
#[tokio::test]
async fn a_configuration_a_firewall_policy_uses_is_not_deleted() {
    let harness = Harness::new();
    let name = "tls-in-use";
    harness
        .ok(
            "CreateTLSInspectionConfiguration",
            &json!({
                "TLSInspectionConfigurationName": name,
                "TLSInspectionConfiguration": json!({
                    "ServerCertificateConfigurations": [{
                        "ServerCertificates": [{ "ResourceArn": acm_certificate(20) }],
                    }],
                }),
            }),
        )
        .await;
    let arn = configuration_arn(name);

    // (case, the operation that creates the policy, its request body)
    let rows: [(&str, &str, Value); 2] = [
        (
            "a first-generation firewall policy",
            "CreateFirewallPolicy",
            json!({
                "FirewallPolicyName": "uses-tls-v1",
                "FirewallPolicy": {
                    "StatelessDefaultActions": ["aws:forward_to_sfe"],
                    "StatelessFragmentDefaultActions": ["aws:forward_to_sfe"],
                    "TLSInspectionConfigurationArn": arn,
                },
            }),
        ),
        (
            "a Next Generation firewall policy",
            "CreateFirewallPolicyV2",
            json!({
                "FirewallPolicyV2Name": "uses-tls-v2",
                "FirewallPolicyV2": { "TLSInspectionConfigurationArn": arn },
            }),
        ),
    ];

    for (index, (case, operation, body)) in rows.iter().enumerate() {
        harness.ok(operation, body).await;
        let expected_associations = i64::try_from(index + 1).expect("the row count fits");
        let described = harness
            .ok(
                "DescribeTLSInspectionConfiguration",
                &json!({ "TLSInspectionConfigurationArn": arn }),
            )
            .await;
        assert_eq!(
            described["TLSInspectionConfigurationResponse"]["NumberOfAssociations"],
            json!(expected_associations),
            "case {case:?}: expected {expected_associations} policies using it, got {described:?}"
        );

        let (status, refusal) = harness
            .call(
                "DeleteTLSInspectionConfiguration",
                &json!({ "TLSInspectionConfigurationArn": arn }),
            )
            .await;
        assert_eq!(
            (
                status,
                error_code(&refusal).as_str(),
                error_message(&refusal).as_str()
            ),
            (400, INVALID_OPERATION, DELETE_IN_USE_MESSAGE),
            "case {case:?}: expected the delete refused while in use, got {status} {refusal:?}"
        );
    }

    // Once no policy names it any more, the delete goes through.
    harness
        .ok(
            "DeleteFirewallPolicy",
            &json!({ "FirewallPolicyName": "uses-tls-v1" }),
        )
        .await;
    harness
        .ok(
            "DeleteFirewallPolicyV2",
            &json!({ "FirewallPolicyV2Name": "uses-tls-v2" }),
        )
        .await;
    let deleted = harness
        .ok(
            "DeleteTLSInspectionConfiguration",
            &json!({ "TLSInspectionConfigurationArn": arn }),
        )
        .await;
    assert_eq!(
        deleted["TLSInspectionConfigurationResponse"]["TLSInspectionConfigurationStatus"],
        json!("DELETING"),
        "expected the configuration removed once nothing uses it, got {deleted:?}"
    );

    // A policy that names no configuration at all leaves the count at nothing.
    harness
        .ok(
            "CreateFirewallPolicy",
            &json!({
                "FirewallPolicyName": "uses-no-tls",
                "FirewallPolicy": minimal_policy_document(),
            }),
        )
        .await;
    let recreated = harness
        .ok(
            "CreateTLSInspectionConfiguration",
            &json!({
                "TLSInspectionConfigurationName": name,
                "TLSInspectionConfiguration": json!({
                    "ServerCertificateConfigurations": [{
                        "ServerCertificates": [{ "ResourceArn": acm_certificate(20) }],
                    }],
                }),
            }),
        )
        .await;
    assert_eq!(
        recreated["TLSInspectionConfigurationResponse"]["NumberOfAssociations"],
        json!(0),
        "expected a policy naming no configuration to use none, got {recreated:?}"
    );
}

/// The resources the shared certificate-association directory reports as using
/// `certificate_arn`, read the way its reader reads it: every release the clock
/// has already made due applied first, then the question asked from the
/// certificate side.
fn consumers(harness: &Harness, certificate_arn: &str) -> Vec<String> {
    let directory = harness.engine().state::<CertificateAssociationDirectory>();
    let mut directory = directory.lock();
    directory.materialize_due(SystemTime::now());
    directory.resources_using(certificate_arn)
}

/// Look again until `certificate_arn` is used by nothing, or the generous
/// [`POLL_DEADLINE`] passes; answers whether it came free.
///
/// A reference a configuration gives up is released at an instant the clock owes,
/// so the test waits for the CONDITION rather than for a span.
async fn released(harness: &Harness, certificate_arn: &str) -> bool {
    let deadline = tokio::time::Instant::now() + POLL_DEADLINE;
    loop {
        if consumers(harness, certificate_arn).is_empty() {
            return true;
        }
        if tokio::time::Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: the Certificate Manager certificates a TLS inspection configuration
/// names are that service's resources, so the configuration is recorded as using
/// every one of them in the one shared directory the holding service reads, and
/// the whole set is rewritten by every call that changes it — a reference the
/// configuration gives up being released at the instant the clock owes it.
///
/// The rows span what the rule generalises over: an inbound server certificate, an
/// outbound CA certificate, and several certificates named by one configuration.
#[tokio::test]
async fn a_configuration_is_recorded_as_using_every_certificate_it_names() {
    let harness = Harness::new();
    for case in configuration_cases() {
        harness
            .ok(
                "CreateTLSInspectionConfiguration",
                &json!({
                    "TLSInspectionConfigurationName": case.name,
                    "TLSInspectionConfiguration": case.document,
                }),
            )
            .await;
        for certificate in &case.certificates {
            assert_eq!(
                consumers(&harness, certificate),
                vec![configuration_arn(case.name)],
                "case {}: expected the configuration recorded as using {certificate}",
                case.label
            );
        }
        // A certificate no configuration names is used by nothing.
        assert_eq!(
            consumers(&harness, &acm_certificate(200)),
            Vec::<String>::new(),
            "case {}: expected an unnamed certificate used by nothing",
            case.label
        );
    }

    // An update rewrites the whole set: the certificate the replaced document
    // names is recorded, and the one it dropped is released once that release
    // falls due.
    let dropped = acm_certificate(1);
    let taken = acm_certificate(99);
    let described = harness
        .ok(
            "DescribeTLSInspectionConfiguration",
            &json!({ "TLSInspectionConfigurationName": "tls-inbound" }),
        )
        .await;
    harness
        .ok(
            "UpdateTLSInspectionConfiguration",
            &json!({
                "TLSInspectionConfigurationName": "tls-inbound",
                "UpdateToken": string_at(&described, &["UpdateToken"]),
                "TLSInspectionConfiguration": {
                    "ServerCertificateConfigurations": [{
                        "ServerCertificates": [{ "ResourceArn": taken }],
                    }],
                },
            }),
        )
        .await;
    assert_eq!(
        consumers(&harness, &taken),
        vec![configuration_arn("tls-inbound")],
        "expected the certificate the update named recorded as in use"
    );
    assert!(
        released(&harness, &dropped).await,
        "expected the certificate the update dropped released, still used by {:?}",
        consumers(&harness, &dropped)
    );

    // A delete releases every reference the configuration made.
    harness
        .ok(
            "DeleteTLSInspectionConfiguration",
            &json!({ "TLSInspectionConfigurationName": "tls-outbound" }),
        )
        .await;
    assert!(
        released(&harness, &acm_certificate(2)).await,
        "expected the deleted configuration's CA certificate released, still used by {:?}",
        consumers(&harness, &acm_certificate(2))
    );
}

/// RULE: whether a firewall policy inspects TLS is fixed when the policy is
/// created — an update may only SWAP one TLS inspection configuration ARN for
/// another, never introduce the binding on a policy that has none nor strip it
/// from a policy that has one — and a refused update leaves the stored policy's
/// binding and its `UpdateToken` exactly as they were.
///
/// The rows span the transitions the rule separates: both shapes it refuses
/// (introducing and removing), each with and without `DryRun`, and both shapes it
/// serves (a swap to another configuration, and the same ARN named again).
#[tokio::test]
async fn a_firewall_policy_tls_inspection_binding_can_only_be_swapped() {
    let harness = Harness::new();
    for name in ["tls-bind-a", "tls-bind-b"] {
        harness
            .ok(
                "CreateTLSInspectionConfiguration",
                &json!({
                    "TLSInspectionConfigurationName": name,
                    "TLSInspectionConfiguration": json!({
                        "ServerCertificateConfigurations": [{
                            "ServerCertificates": [{ "ResourceArn": acm_certificate(30) }],
                        }],
                    }),
                }),
            )
            .await;
    }

    let rows = [
        BindingCase {
            label: "adding a configuration to a policy that has none",
            policy: "tls-bind-add",
            stored: None,
            submitted: Some("tls-bind-a"),
            dry_run: false,
            refused: true,
        },
        BindingCase {
            label: "adding one under a dry run",
            policy: "tls-bind-add-dry",
            stored: None,
            submitted: Some("tls-bind-a"),
            dry_run: true,
            refused: true,
        },
        BindingCase {
            label: "removing the configuration a policy has",
            policy: "tls-bind-remove",
            stored: Some("tls-bind-a"),
            submitted: None,
            dry_run: false,
            refused: true,
        },
        BindingCase {
            label: "removing it under a dry run",
            policy: "tls-bind-remove-dry",
            stored: Some("tls-bind-a"),
            submitted: None,
            dry_run: true,
            refused: true,
        },
        BindingCase {
            label: "swapping one configuration for another",
            policy: "tls-bind-swap",
            stored: Some("tls-bind-a"),
            submitted: Some("tls-bind-b"),
            dry_run: false,
            refused: false,
        },
        BindingCase {
            label: "naming the same configuration again",
            policy: "tls-bind-same",
            stored: Some("tls-bind-a"),
            submitted: Some("tls-bind-a"),
            dry_run: false,
            refused: false,
        },
    ];

    for BindingCase {
        label: case,
        policy,
        stored,
        submitted,
        dry_run,
        refused,
    } in rows
    {
        let created = harness
            .ok(
                "CreateFirewallPolicy",
                &json!({
                    "FirewallPolicyName": policy,
                    "FirewallPolicy": policy_document_using(stored),
                }),
            )
            .await;
        let token = string_at(&created, &["UpdateToken"]).to_string();

        let (status, body) = harness
            .call(
                "UpdateFirewallPolicy",
                &json!({
                    "FirewallPolicyName": policy,
                    "FirewallPolicy": policy_document_using(submitted),
                    "UpdateToken": token,
                    "DryRun": dry_run,
                }),
            )
            .await;
        if refused {
            assert_eq!(
                (
                    status,
                    error_code(&body).as_str(),
                    error_message(&body).as_str()
                ),
                (400, INVALID_REQUEST, BINDING_MESSAGE),
                "case {case:?}: expected the update refused, got {status} {body:?}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: expected the swap served, got {status} {body:?}"
            );
        }

        // Whatever the answer, the policy is read back: a refusal — and a dry run —
        // leaves the binding and the token as they were, and a served update leaves
        // the submitted ARN under a freshly minted token.
        let described = harness
            .ok(
                "DescribeFirewallPolicy",
                &json!({ "FirewallPolicyName": policy }),
            )
            .await;
        let expected = if refused { stored } else { submitted };
        assert_eq!(
            described["FirewallPolicy"]["TLSInspectionConfigurationArn"],
            expected.map_or(Value::Null, |name| json!(configuration_arn(name))),
            "case {case:?}: expected the policy to name {expected:?}, got {described:?}"
        );
        let read_token = string_at(&described, &["UpdateToken"]).to_string();
        if refused {
            assert_eq!(
                read_token, token,
                "case {case:?}: expected the refused update to leave the token, got {described:?}"
            );
        } else {
            assert!(
                is_uuid_form(&read_token) && read_token != token,
                "case {case:?}: expected the served update to mint a token, got {described:?}"
            );
        }
    }
}
