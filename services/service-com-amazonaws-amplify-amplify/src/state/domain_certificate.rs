// SPDX-License-Identifier: CC0-1.0

//! The CERTIFICATE lifecycle of a custom-domain association: what the clock owes an
//! association after its create, the record the caller publishes to prove it controls the
//! domain, and the records the association's subdomains are served under.
//!
//! Associating a custom domain is ASYNCHRONOUS and VERIFICATION-DRIVEN. The model itself
//! describes the phases
//! (`smithy_query(query="doc",shape="DomainAssociation",member="updateStatus")`): the
//! certificate is requested (`REQUESTING_CERTIFICATE`), a managed certificate "is in the
//! process of being verified" (`PENDING_VERIFICATION`), a certificate the caller already
//! holds "is in the process of being imported" (`IMPORTING_CUSTOM_CERTIFICATE`), and the
//! association then waits "for CNAME records corresponding to subdomains to be
//! propagated" (`AWAITING_APP_CNAME`). Which phases one association walks is decided by
//! its CERTIFICATE ([`DomainCertificateOutcome`]), and the walk stops where the service is
//! waiting on the CALLER: at that point everything the caller has to publish exists and
//! the association reports it — the certificate verification record and one DNS record per
//! subdomain.
//!
//! The certificate itself is the certificate service's, so the two facts about it that
//! this service cannot answer are READ from that service rather than restated here:
//!
//! * whether a public certificate can be issued for the domain at all
//!   ([`uncertifiable_domain_name`]) — a name the registries reserve or the provider
//!   operates is held by nobody the account can prove control for, which is the one input
//!   that makes an association fail up front;
//! * the CHALLENGE a DNS-validated certificate request hands out
//!   ([`certificate_verification_record`]), which is the record `Certificate` carries
//!   ("the DNS record for certificate verification",
//!   `smithy_query(query="shape",shape="Certificate")`).
//!
//! So nothing here invents a certificate, a verdict or a record: the association holds the
//! challenge the certificate service minted for its domain, and the hosting target this
//! emulator really serves a branch's site at.
//!
//! What the association does NOT hold is a certificate of the ACCOUNT's: an
//! Amplify-managed certificate is the service's own, issued outside the account and named
//! by no member of this API, so no certificate of the certificate service corresponds to
//! the challenge above and none is requested there. That is why an association of this
//! emulator rests where it waits on the caller and reports no subdomain as `verified`:
//! reporting it served, or `AVAILABLE`, would be reporting an issuance no service
//! performed.

use ::service_com_amazonaws_acm_certificatemanager::state as certificate_service;

use super::*;

/// One domain association as this service persists it: the modelled
/// [`DomainAssociation`] record every reader returns, the instant at which the clock owes
/// the association its next status, and what the association publishes once it gets
/// there.
///
/// Associating a custom domain is ASYNCHRONOUS — the create call answers with a
/// non-terminal `domainStatus` and the association moves on afterwards — so the
/// record carries when that move is due instead of blocking the call that started
/// it. [`AmplifyDomain::settle`] materialises it.
#[derive(Debug, Clone)]
pub struct AmplifyDomain {
    /// The domain-association record, exactly as every reader returns it.
    pub association: DomainAssociation,
    /// Epoch milliseconds at which this association's status is due to move on, or
    /// `None` once it has reached the last status of its own progression
    /// ([`DomainCertificateOutcome::statuses`]), after which nothing more is owed.
    pub settles_at: Option<i64>,
    /// What this association's CERTIFICATE comes to, decided by the call that created it:
    /// it is what the statuses the clock walks are read from.
    pub certificate_outcome: DomainCertificateOutcome,
    /// The certificate verification record the caller publishes to prove it controls the
    /// domain — the challenge the certificate service minted for this association
    /// ([`certificate_verification_record`]) — and `None` for an association whose
    /// certificate needs no such proof.
    ///
    /// Held here rather than written onto the record at once, because the record exists
    /// only from the status at which the association is WAITING on it
    /// ([`awaits_the_callers_records`]): before that, nothing has been requested of the
    /// certificate service.
    ///
    /// Held by its three MEMBERS rather than as the one line the API reports, so the record
    /// this association reports ([`DomainDnsRecord::reported`]) and the record it publishes
    /// into the account's DNS ([`super::domain_dns_publication`]) are one record read two
    /// ways.
    pub verification_record: Option<DomainDnsRecord>,
    /// The host one branch's site is served at, by the `branchName` a subdomain setting
    /// names it with: the target of the DNS record the caller publishes for that
    /// subdomain.
    ///
    /// Keyed by BRANCH rather than by position, so a subdomain's record names the host the
    /// branch it is pointed at really answers on ([`hosted_branch_host`]), and two
    /// subdomains of one branch are handed the same target. Resolved once, by the create,
    /// from the app's own announced domain.
    pub hosting_targets: BTreeMap<String, String>,
}

impl AmplifyDomain {
    /// A newly created association: the first status of its progression
    /// ([`DOMAIN_STATUS_CREATING`]), with the next one due [`DOMAIN_STATUS_STEP_MILLIS`]
    /// from now.
    pub fn created(
        association: DomainAssociation,
        certificate_outcome: DomainCertificateOutcome,
        verification_record: Option<DomainDnsRecord>,
        hosting_targets: BTreeMap<String, String>,
    ) -> Self {
        Self {
            association,
            settles_at: Some(now_millis().saturating_add(DOMAIN_STATUS_STEP_MILLIS)),
            certificate_outcome,
            verification_record,
            hosting_targets,
        }
    }

    /// Materialise every status change the clock has ALREADY made due, and nothing
    /// else.
    ///
    /// Each change is owed at `settles_at` whether or not anybody calls, so a
    /// reporting operation applies it before answering rather than reporting a
    /// status the clock left behind seconds ago. The loop walks as many steps as the
    /// elapsed time owes, so a reader that arrives late sees the status the
    /// association would have reached while nobody was watching — up to the LAST status
    /// of its progression, where the clock owes nothing and every later read answers the
    /// same record. Before the next due instant this is a no-op, so a caller that reads
    /// straight after the create still observes the first status.
    pub fn settle(&mut self) {
        let statuses = self.certificate_outcome.statuses();
        while let Some(due) = self.settles_at {
            if now_millis() < due {
                return;
            }
            let Some(next) = next_status_in(statuses, &self.association.domain_status) else {
                self.settles_at = None;
                return;
            };
            self.enter(next);
            self.settles_at = next_status_in(statuses, next)
                .map(|_| due.saturating_add(DOMAIN_STATUS_STEP_MILLIS));
        }
    }

    /// Put the association INTO `status`, with everything that status reports.
    ///
    /// Each status carries the reason the service gives for being in it, so the reason a
    /// read reports can never belong to a status the association has left. And a status at
    /// which the service is WAITING on the caller's DNS is the status at which the records
    /// the caller has to publish exist ([`awaits_the_callers_records`]): the certificate's
    /// verification record, which is what the verification phase waits for, and one record
    /// per subdomain pointing at the host that subdomain's branch is served at. A status
    /// before that one reports neither — nothing has been requested of the certificate
    /// service and the association serves nothing — and the failure never reaches one, so a
    /// failed association keeps the unresolved placeholders.
    fn enter(&mut self, status: &'static str) {
        self.association.domain_status = status.to_string();
        self.association.status_reason = domain_status_reason(status).to_string();
        if !awaits_the_callers_records(status) {
            return;
        }
        let reported = self
            .verification_record
            .as_ref()
            .map(DomainDnsRecord::reported);
        self.association.certificate_verification_dns_record = reported.clone();
        if let Some(certificate) = self.association.certificate.as_mut() {
            certificate.certificate_verification_dns_record = reported;
        }
        let targets = &self.hosting_targets;
        for sub_domain in &mut self.association.sub_domains {
            if let Some(target) = targets.get(&sub_domain.sub_domain_setting.branch_name) {
                sub_domain.dns_record =
                    sub_domain_dns_record(&sub_domain.sub_domain_setting.prefix, target);
            }
        }
    }
}

/// What one association's CERTIFICATE comes to, which is what decides the statuses the
/// clock walks it through.
///
/// `CertificateSettings` offers two certificate types — the one "Amplify provisions for
/// you" and one "you have already added to Certificate Manager"
/// (`smithy_query(query="shape",shape="CertificateSettings")`) — and a certificate Amplify
/// requests is only issued for a name whose control the account can prove, which is the
/// certificate service's own verdict ([`uncertifiable_domain_name`]). Those are the three
/// cases, and each has its own progression.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DomainCertificateOutcome {
    /// Amplify requests the certificate it manages, for a domain a public certificate CAN
    /// be issued for: the association requests it and then waits for the caller to publish
    /// the verification record.
    Managed,
    /// Amplify requests the certificate it manages for a domain no public certificate can
    /// be issued for: the request fails, and the certificate service's own reason says why
    /// ([`CERTIFICATE_VERIFICATION_FAILED_REASON`]).
    Uncertifiable,
    /// The caller named a certificate it already holds: nothing is requested and nothing is
    /// verified — the certificate is imported, and the association then waits for the
    /// caller to point its subdomains at the app.
    Imported,
}

impl DomainCertificateOutcome {
    /// The statuses the clock walks an association of this outcome through, in order,
    /// ending in the one it rests at.
    ///
    /// `DomainStatus` is modelled `PENDING_VERIFICATION | IN_PROGRESS | AVAILABLE |
    /// IMPORTING_CUSTOM_CERTIFICATE | PENDING_DEPLOYMENT | AWAITING_APP_CNAME | FAILED |
    /// CREATING | REQUESTING_CERTIFICATE | UPDATING`
    /// (`smithy_query(query="shape",shape="DomainStatus")`), and the phase each of the
    /// statuses below names is the model's own (see this module's documentation).
    #[must_use]
    pub fn statuses(self) -> &'static [&'static str] {
        match self {
            Self::Managed => &[
                DOMAIN_STATUS_CREATING,
                DOMAIN_STATUS_REQUESTING_CERTIFICATE,
                DOMAIN_STATUS_PENDING_VERIFICATION,
            ],
            Self::Uncertifiable => &[
                DOMAIN_STATUS_CREATING,
                DOMAIN_STATUS_REQUESTING_CERTIFICATE,
                DOMAIN_STATUS_FAILED,
            ],
            Self::Imported => &[
                DOMAIN_STATUS_CREATING,
                DOMAIN_STATUS_IMPORTING_CUSTOM_CERTIFICATE,
                DOMAIN_STATUS_AWAITING_APP_CNAME,
            ],
        }
    }

    /// The status an association of this outcome RESTS at: the last of its progression,
    /// which is where a polling client stops.
    #[must_use]
    pub fn settled_status(self) -> &'static str {
        self.statuses()
            .last()
            .copied()
            .unwrap_or(DOMAIN_STATUS_CREATING)
    }
}

/// The status a domain association carries from its create call until the clock moves
/// it on: the association exists and nothing has been provisioned for it yet.
pub const DOMAIN_STATUS_CREATING: &str = "CREATING";

/// The status at which the association's certificate has been requested of the
/// certificate service and not issued yet.
pub const DOMAIN_STATUS_REQUESTING_CERTIFICATE: &str = "REQUESTING_CERTIFICATE";

/// The status at which an Amplify-managed certificate "is in the process of being
/// verified" (`DomainAssociation$updateStatus` doc): the association has handed out the
/// verification record and waits for the caller to publish it.
pub const DOMAIN_STATUS_PENDING_VERIFICATION: &str = "PENDING_VERIFICATION";

/// The status at which a certificate the CALLER holds "is in the process of being
/// imported" (`DomainAssociation$updateStatus` doc).
pub const DOMAIN_STATUS_IMPORTING_CUSTOM_CERTIFICATE: &str = "IMPORTING_CUSTOM_CERTIFICATE";

/// The status at which Amplify "is waiting for CNAME records corresponding to subdomains
/// to be propagated" (`DomainAssociation$updateStatus` doc): the association has handed
/// out those records and waits for the caller to publish them.
pub const DOMAIN_STATUS_AWAITING_APP_CNAME: &str = "AWAITING_APP_CNAME";

/// The TERMINAL status of an association whose certificate could not be requested at
/// all: it never serves the domain and the clock owes it nothing further.
pub const DOMAIN_STATUS_FAILED: &str = "FAILED";

/// Whether an association in `status` is WAITING on records the caller publishes, which is
/// the status from which it reports them.
///
/// Two statuses are such a wait, and the model says so of both: a managed certificate "in
/// the process of being verified" waits for the verification record, and
/// `AWAITING_APP_CNAME` waits "for CNAME records corresponding to subdomains to be
/// propagated" (`DomainAssociation$updateStatus` doc). Nothing can be published for a
/// status before them — nothing has been requested of the certificate service yet — and
/// nothing ever will be for the failure.
#[must_use]
pub fn awaits_the_callers_records(status: &str) -> bool {
    status == DOMAIN_STATUS_PENDING_VERIFICATION || status == DOMAIN_STATUS_AWAITING_APP_CNAME
}

/// The status after `current` in `statuses`, or `None` when `current` is the last one (or a
/// status that progression does not name, which the clock owes nothing).
#[must_use]
pub fn next_status_in(statuses: &[&'static str], current: &str) -> Option<&'static str> {
    let at = statuses.iter().position(|status| *status == current)?;
    statuses.get(at + 1).copied()
}

/// The `statusReason` an association carries while its `domainStatus` is `status`.
///
/// `statusReason` is "additional information that describes why the domain
/// association is in the current state"
/// (`smithy_query(query="shape",shape="DomainAssociation")`): a status the service
/// has nothing to add about carries NO reason — the empty value, which the wire
/// projection leaves out of the body — and the failure carries the message the
/// certificate service gives when no certificate can be requested for the domain names in
/// the request. That message is fixed text; it names no value of the request or of the
/// association.
#[must_use]
pub fn domain_status_reason(status: &str) -> &'static str {
    if status == DOMAIN_STATUS_FAILED {
        return CERTIFICATE_VERIFICATION_FAILED_REASON;
    }
    ""
}

/// Why a certificate request the certificate service will not carry out fails, worded as
/// that service words it — including the page it points the caller at, which is part of the
/// message.
pub const CERTIFICATE_VERIFICATION_FAILED_REASON: &str =
    "We require additional verification to request a certificate for one or more \
     domain names in this request. The following page describes this in more detail: \
     https://docs.aws.amazon.com/acm/latest/userguide/troubleshooting-failed.html#failed-additional-verification-required";

/// The DNS record a subdomain of an association reports while the service has
/// published none for it.
///
/// A subdomain's `dnsRecord` is "the DNS record for the subdomain"
/// (`smithy_query(query="shape",shape="SubDomain")`) — the record the CALLER
/// publishes at its DNS provider — and it cannot exist before the association's
/// certificate and the address it would point at do. Until then the service reports
/// the UNRESOLVED form: the name the subdomain is served under, pointing at
/// [`PENDING_DNS_TARGET`] rather than at a target no client could use.
#[must_use]
pub fn pending_sub_domain_dns_record(prefix: &str) -> String {
    sub_domain_dns_record(prefix, PENDING_DNS_TARGET)
}

/// The DNS record one subdomain of an association is served under: the name the subdomain
/// is served at, which is its `prefix` ([`APEX_SUBDOMAIN_PREFIX`] for the empty prefix, the
/// domain itself), as a `CNAME` pointing at `target`.
///
/// ONE rendering, so the placeholder a create reports ([`pending_sub_domain_dns_record`])
/// and the record an association hands the caller once it has one are the same three-field
/// record in the same spelling.
#[must_use]
pub fn sub_domain_dns_record(prefix: &str, target: &str) -> String {
    sub_domain_record(prefix, target).reported()
}

/// The record one subdomain of an association is served under, by its three DNS members —
/// the structured form of [`sub_domain_dns_record`], which is what renders it.
#[must_use]
pub fn sub_domain_record(prefix: &str, target: &str) -> DomainDnsRecord {
    DomainDnsRecord {
        name: if prefix.is_empty() {
            APEX_SUBDOMAIN_PREFIX.to_string()
        } else {
            prefix.to_string()
        },
        r#type: DOMAIN_RECORD_TYPE_CNAME.to_string(),
        value: target.to_string(),
    }
}

/// The name a DNS record reports for the subdomain whose prefix is empty — the apex,
/// which is the associated domain itself.
pub const APEX_SUBDOMAIN_PREFIX: &str = "*";

/// The type every DNS record an association hands the caller is published as: a `CNAME`,
/// which is what both of them are — the certificate service's challenge
/// ([`certificate_verification_record`]) and the alias a subdomain's site is served under
/// ([`sub_domain_dns_record`]).
pub const DOMAIN_RECORD_TYPE_CNAME: &str = "CNAME";

/// ONE DNS record a domain association hands the caller, by its three DNS members: the owner
/// name the record stands at, its type, and the data it carries.
///
/// Both records this service hands a caller are one of these — the certificate verification
/// record and the record a subdomain is served under — and each is REPORTED as one line of
/// three fields ([`DomainDnsRecord::reported`]) and PUBLISHED as a record set of the same
/// three members ([`super::domain_dns_publication`]), so what the API advertises and what the
/// account's DNS answers cannot disagree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DomainDnsRecord {
    /// The owner name the record stands at. Fully qualified for the certificate verification
    /// record, whose owner is a name under the associated domain; for a subdomain's record it
    /// is the LABEL the subdomain is served under, which the publication qualifies with the
    /// associated domain ([`super::domain_dns_publication::published_domain_records`]).
    pub name: String,
    /// The record type, which is [`DOMAIN_RECORD_TYPE_CNAME`] for both of them.
    pub r#type: String,
    /// The data the record carries: the target the owner name stands for.
    pub value: String,
}

impl DomainDnsRecord {
    /// The record as the API REPORTS it: the three fields of a DNS record, in the order a
    /// zone file writes them — `<owner> <type> <target>`.
    ///
    /// One rendering, shared by `DomainAssociation$certificateVerificationDNSRecord` and
    /// every `SubDomain$dnsRecord`, so the two members are spelled alike and the placeholder
    /// a create reports ([`pending_sub_domain_dns_record`]) is the same three-field line.
    #[must_use]
    pub fn reported(&self) -> String {
        format!("{} {} {}", self.name, self.r#type, self.value)
    }
}

/// The target a subdomain's DNS record carries until the record itself exists: the
/// marker that tells a caller to poll rather than publish.
pub const PENDING_DNS_TARGET: &str = "<pending>";

/// How long after a status the clock owes the next one.
///
/// CHOSEN, not documented: AWS publishes no duration for a domain association's
/// provisioning, and a real one takes minutes, which no caller of an emulator can
/// wait for. The span is non-zero so a caller that reads the association straight
/// after creating it still sees the first status a real client has to poll through.
pub const DOMAIN_STATUS_STEP_MILLIS: i64 = 500;

/// The certificate type an association created without `certificateSettings`
/// carries.
///
/// `CertificateType` is modelled `AMPLIFY_MANAGED | CUSTOM`
/// (`smithy_query(query="shape",shape="CertificateType")`) and the model states that
/// "If a certificate type isn't specified, Amplify uses the default AMPLIFY_MANAGED
/// certificate" (`smithy_query(query="shape",shape="CertificateSettings")`).
pub const CERTIFICATE_TYPE_AMPLIFY_MANAGED: &str = "AMPLIFY_MANAGED";

/// The certificate type that names a certificate the CALLER already holds, and so
/// the one whose ARN the request has to carry.
pub const CERTIFICATE_TYPE_CUSTOM: &str = "CUSTOM";

/// The name in this association's certificate request that NO public certificate could be
/// issued for, and `None` when the request is one the certificate service carries out.
///
/// Read from the certificate service, because it is that service's verdict and not this
/// one's: a name the registries reserve rather than delegate, and a name the provider
/// operates, is held by nobody whose control the account could prove, so the request fails
/// "upon being requested" — while a name the account is itself authoritative for in the
/// public DNS this emulator serves has a holder, and that holder is the caller. The verdict
/// is read live from the hosted zones in the shared engine, so an association created for a
/// name the account publishes is judged on the zones that exist then.
///
/// Only the association's DOMAIN is judged: both halves of that verdict are DNS-suffix
/// rules, so every subdomain the certificate also covers answers exactly as its domain
/// does.
///
/// LOCK ORDER: the certificate service takes its own stores and then the DNS stores, so
/// this is asked with NO store of this service held.
pub fn uncertifiable_domain_name<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    domain_name: &str,
) -> Option<String> {
    certificate_service::first_unvalidatable_name_in(engine, &[domain_name.to_string()])
}

/// The certificate verification record one association hands the caller: the challenge a
/// DNS-validated certificate request for `domain_name` is answered with, as the
/// three-field record `<owner> CNAME <target>`.
///
/// `DomainAssociation$certificateVerificationDNSRecord` is "the DNS record for certificate
/// verification" (`smithy_query(query="shape",shape="DomainAssociation")`) — one record,
/// which the caller publishes at its DNS provider — and the record itself is the
/// certificate service's: it is minted there, out of the association the certificate was
/// requested for (`owner_id`, the association's own ARN, so repeated reads of one
/// association report one record and two associations differ) and the name it proves
/// control of. Carried as the record's own three members, so the owner, the type and the
/// target are the ones that service published — and the record the association REPORTS
/// ([`DomainDnsRecord::reported`]) and the record it PUBLISHES into the account's DNS are the
/// same three values.
#[must_use]
pub fn certificate_verification_record(
    owner_id: &str,
    domain_name: &str,
) -> Option<DomainDnsRecord> {
    let minted = certificate_service::domain_validation_record(
        owner_id,
        domain_name,
        certificate_service::VALIDATION_METHOD_DNS,
        None,
    );
    let record = minted.resource_record?;
    Some(DomainDnsRecord {
        name: record.name,
        r#type: record.r#type,
        value: record.value,
    })
}
