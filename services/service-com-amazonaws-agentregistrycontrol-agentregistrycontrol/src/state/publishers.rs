// SPDX-License-Identifier: CC0-1.0

//! The publisher surface of this service's state: a publisher of a domain, the association
//! that binds a registry record to one, and the values both are addressed by.
//!
//! A publisher is the domain a registry record is published under. The control plane for it
//! is four resources' worth of rules, all of which live here so that no two operations of
//! the surface word or derive the same thing differently:
//!
//! * the `VerificationStatus` a publisher's domain verification is in, and the DNS-01
//!   challenge the caller publishes to prove ownership of the domain;
//! * the `AssociationStatus` an association is in, and the curator's decision that moves it;
//! * the identifiers of both — the publisher's global (region-less) ARN and the record's
//!   public identifier, whose layout the model states in full; and
//! * how a request about either is refused.

use std::collections::BTreeMap;

use ::aws_smithy_types::DateTime;

use crate::ops::types::{DomainChallenge, Identifier, PublisherAssociation, RegistryRecordPublisherAssociation};

use super::{DueTransition, ARN_SERVICE};

/// `VerificationStatus` of a publisher whose domain is not verified yet: "the registry is
/// waiting to find the DNS TXT record described by `domainChallenge`".
pub const PUBLISHER_ACTION_REQUIRED: &str = "ACTION_REQUIRED";
/// `VerificationStatus` of a publisher whose domain is verified. Only an `ACTIVE` publisher
/// accepts new registry record associations.
pub const PUBLISHER_ACTIVE: &str = "ACTIVE";
/// `VerificationStatus` of a publisher whose verified domain stopped verifying, because a
/// later check found the TXT record missing or changed.
pub const PUBLISHER_SUSPENDED: &str = "SUSPENDED";
/// `VerificationStatus` of a publisher whose verification did not succeed.
pub const PUBLISHER_FAILED: &str = "FAILED";

/// The statuses domain verification can be RESTARTED from: a publisher whose verification
/// did not succeed, and one whose verified domain stopped verifying. Every other status is
/// either a verification already settled or in flight, or a delete, so a restart asked for
/// in one of those is refused. The whole catalogue is
/// `crate::ops::types::VERIFICATION_STATUS_VALUES`.
pub const PUBLISHER_REVALIDATABLE_STATUSES: &[&str] = &[PUBLISHER_FAILED, PUBLISHER_SUSPENDED];

/// Whether domain verification can be restarted for a publisher in `status`.
pub fn publisher_accepts_revalidation(status: &str) -> bool {
    PUBLISHER_REVALIDATABLE_STATUSES.contains(&status)
}

/// `AssociationStatus` of a new association, which "starts in PENDING_APPROVAL until a
/// curator approves or rejects it".
pub const ASSOCIATION_PENDING_APPROVAL: &str = "PENDING_APPROVAL";
/// `AssociationStatus` of an association a curator approved.
pub const ASSOCIATION_APPROVED: &str = "APPROVED";
/// `AssociationStatus` of an association a curator rejected.
pub const ASSOCIATION_REJECTED: &str = "REJECTED";

/// The statuses an association accepts a curator's decision in: one waiting for a decision,
/// and the two a decision already reached — "repeating the decision the association already
/// holds changes nothing; the same approvalStatus with a different approvalStatusReason
/// updates the reason". Every other `AssociationStatus` (an association the service itself
/// suspended) is not a state that accepts one. The whole catalogue is
/// `crate::ops::types::ASSOCIATION_STATUS_VALUES`.
pub const ASSOCIATION_DECIDABLE_STATUSES: &[&str] = &[
    ASSOCIATION_PENDING_APPROVAL,
    ASSOCIATION_APPROVED,
    ASSOCIATION_REJECTED,
];

/// Whether an association in `status` accepts a curator's decision.
pub fn association_accepts_decision(status: &str) -> bool {
    ASSOCIATION_DECIDABLE_STATUSES.contains(&status)
}

/// The one `IdentifierType` the model declares — "`DOMAIN` is the only supported value",
/// which is also the member's modelled default. The catalogue is
/// `crate::ops::types::IDENTIFIER_TYPE_VALUES`.
pub const IDENTIFIER_TYPE_DOMAIN: &str = "DOMAIN";

/// How many publishers one account may hold before `CreatePublisher` answers the modelled
/// `ServiceQuotaExceededException`.
///
/// CHOSEN, not documented: AWS publishes no Publisher quota for this service, so the
/// emulator picks a generous one. It exists so a caller-driven store cannot grow without
/// bound.
pub const MAX_PUBLISHERS: usize = 1_000;

/// How many associations one publisher may hold before `AssociatePublisher` answers the
/// modelled `ServiceQuotaExceededException`. CHOSEN for the same reason as
/// [`MAX_PUBLISHERS`].
pub const MAX_ASSOCIATIONS_PER_PUBLISHER: usize = 1_000;

/// A publisher of a domain, exactly as `CreatePublisher` stored it.
///
/// A publisher is a GLOBAL resource: its ARN carries no region, and the account holds one
/// publisher per domain, so the store keys it by the domain rather than by its minted id.
#[derive(Debug)]
pub struct Publisher {
    /// The domain the publisher publishes under, as the create supplied it.
    pub domain: String,
    /// The id this publisher was minted with, the last segment of its ARN: 16 lowercase
    /// hexadecimal characters, as this state mints a publisher's id. A publisher deleted and
    /// created again for the same domain gets a NEW one, so the ARN the first create handed
    /// out never names the second publisher.
    pub publisher_id: String,
    pub publisher_arn: String,
    pub status: String,
    pub status_reason: Option<String>,
    /// The challenge last issued for this domain. A new value is issued each time
    /// verification starts, and the earlier one no longer verifies the domain.
    pub domain_challenge: Option<DomainChallenge>,
    pub tags: BTreeMap<String, String>,
    pub created_at: DateTime,
    pub updated_at: DateTime,
    pub pending: Option<DueTransition<PublisherTransition>>,
}

impl Publisher {
    /// This publisher's `Identifier`: the union the model declares, whose `domain` member is
    /// the only one GA supports.
    pub fn identifier(&self) -> Identifier {
        Identifier::Domain(self.domain.clone())
    }

    /// Whether a delete of this publisher has been accepted and the removal the clock owes
    /// it has not happened yet.
    ///
    /// A delete in flight is held as the pending REMOVAL and nothing else: `DeletePublisher`
    /// answers a success that carries no output at all, so there is no status for it to
    /// publish, and a read of a publisher whose delete is in flight reports the publisher
    /// exactly as the delete found it until the removal takes it away. The operations that
    /// would act on a publisher on its way out ask this rather than reading a status.
    pub fn delete_in_progress(&self) -> bool {
        matches!(
            self.pending.as_ref().map(|pending| pending.to),
            Some(PublisherTransition::Removed)
        )
    }

    /// This publisher's tags as the modelled map, or `None` where it carries none — an
    /// absent member rather than an empty map, so a read reports a tag set only where one
    /// was written.
    pub fn tag_map(&self) -> Option<std::collections::HashMap<String, String>> {
        (!self.tags.is_empty()).then(|| self.tags.clone().into_iter().collect())
    }
}

/// What a publisher's pending transition turns it into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublisherTransition {
    /// `ACTION_REQUIRED` -> `ACTIVE`: the registry found the challenge record, so the
    /// domain is verified.
    Verified,
    /// Accepted delete -> gone: the publisher is removed. Until it is due the publisher is
    /// still there and reads report it unchanged ([`Publisher::delete_in_progress`]).
    Removed,
}

/// The key a publisher is stored and looked up under: the domain, lowercased.
///
/// A DNS name is case-insensitive, so one account cannot hold two publishers whose domains
/// differ only in case — they name the same domain. The value a read reports is the one the
/// create supplied; only the key is folded.
pub fn publisher_key(domain: &str) -> String {
    domain.to_lowercase()
}

/// The first segment of a publisher ARN's resource part: the resource type the ARN names.
///
/// `PublisherIdentifierArn` is "the ARN of a publisher", and an AWS resource ARN names the
/// resource TYPE before the identifier of the resource, so nothing that parses the ARN —
/// IAM resource matching, ARN-to-resource routing, a physical id — can take a publisher for
/// another resource of this namespace.
const PUBLISHER_RESOURCE_TYPE: &str = "publisher";

/// The resource part of a publisher's ARN: the resource type, the kind of identifier the
/// publisher is named by, the identifier value, and the publisher's own minted id.
///
/// The identifier kind is the `IdentifierType` the publisher carries, folded to lower case
/// the way an ARN resource path spells a type — `DOMAIN` is the only one the model declares
/// ([`IDENTIFIER_TYPE_DOMAIN`]), so the segment reads `domain`.
///
/// The identifier value is the domain in its canonical form ([`publisher_key`]): a DNS name
/// is case-insensitive, so two spellings that differ only in case name one domain and one
/// publisher, and an identity cannot depend on which of them a create was written with. The
/// `value` member a read reports still carries the domain exactly as the create supplied it.
fn publisher_resource(domain: &str, publisher_id: &str) -> String {
    format!(
        "{PUBLISHER_RESOURCE_TYPE}/{}/{}/{publisher_id}",
        IDENTIFIER_TYPE_DOMAIN.to_lowercase(),
        publisher_key(domain)
    )
}

/// The ARN of a publisher:
/// `arn:aws:agent-registry::<account>:publisher/domain/<domain>/<publisherId>`.
///
/// `PublisherIdentifierArn` is the ARN of a GLOBAL resource, so the region field is empty;
/// the resource part names the publisher resource ([`publisher_resource`]). The ONE builder
/// for it: every operation that reports a publisher's ARN reports the one its create stored,
/// which this built.
pub fn publisher_arn(domain: &str, publisher_id: &str) -> String {
    ::engine::emulator_arn(ARN_SERVICE, "", &publisher_resource(domain, publisher_id))
}

/// The publisher a `PublisherIdentifierArn` names: the domain it publishes under and the id
/// it was minted with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublisherName {
    /// The domain the ARN's identifier segment carries, as the ARN spells it.
    pub domain: String,
    /// The publisher id the ARN's last segment carries.
    pub publisher_id: String,
}

/// The publisher a `PublisherIdentifierArn` names, or `None` when the value is not the ARN of
/// a publisher this account could hold: a region-less ARN of this service's namespace, in the
/// account the emulator serves, whose resource part is the publisher resource path
/// ([`publisher_resource`]).
///
/// The account is part of what is resolved because a publisher is a global resource whose
/// ARN carries one: an ARN of ANOTHER account names a publisher shared with this account,
/// which this emulator holds none of, so it resolves to nothing rather than to the
/// same-named publisher of the account it does serve.
///
/// Splitting the value into its ARN fields is `service-common`'s single ARN parse, the same
/// one the tagging surface resolves its `resourceArn` through.
pub fn publisher_named_by_arn(arn: &str) -> Option<PublisherName> {
    let parsed = ::service_common::arn::parse(arn)?;
    let partitioned = parsed.partition == "aws" || parsed.partition.starts_with("aws-");
    if parsed.vendor != ARN_SERVICE
        || !partitioned
        || parsed.account != ::engine::emulator_account_id()
        || !parsed.region.is_empty()
    {
        return None;
    }
    let identifier_kind = IDENTIFIER_TYPE_DOMAIN.to_lowercase();
    match parsed.resource.split('/').collect::<Vec<&str>>().as_slice() {
        [PUBLISHER_RESOURCE_TYPE, kind, domain, publisher_id]
            if *kind == identifier_kind && !domain.is_empty() && !publisher_id.is_empty() =>
        {
            Some(PublisherName {
                domain: (*domain).to_string(),
                publisher_id: (*publisher_id).to_string(),
            })
        }
        _ => None,
    }
}

/// The DNS-01 challenge a caller publishes to prove ownership of `domain`: the name of the
/// TXT record to create, and the value to publish in it.
///
/// The record name is the challenge label on the domain itself, as the member documents
/// (`_acme-challenge.example.com`). The value is server-generated and a NEW one is issued
/// every time verification starts ([`super::mint_challenge_value`]), so two challenges for
/// one domain never share it.
pub fn domain_challenge_for(domain: &str) -> DomainChallenge {
    DomainChallenge {
        record_name: format!("{CHALLENGE_LABEL}.{domain}"),
        record_value: super::mint_challenge_value(),
    }
}

/// The DNS label a domain's challenge record sits at, as the member's own example states it.
const CHALLENGE_LABEL: &str = "_acme-challenge";

/// The authority segment of a record's public identifier: the publisher's domain with the
/// association's optional subdomain folded in as a leading label, in lower case.
///
/// The case is the model's: the authority is "the publisher's domain, prefixed by the
/// subdomain if you specified one, in lowercase"
/// (`smithy_query(query="doc", shape="AssociatePublisherResponse",
/// member="publicIdentifier")`). A DNS name is case-insensitive, so two spellings of one domain
/// name the same authority, and the fold is the ONE this module states for a DNS name
/// ([`publisher_key`]) rather than a second spelling of it. The publisher's own `value`
/// member still reports the domain exactly as the create supplied it.
///
/// It is a property of the ASSOCIATION's placement — the publisher it binds and the
/// subdomain it was made under — and of nothing about the record, so it is what the store
/// keeps for an association ([`StoredAssociation::authority`]) and the identifier's other
/// segments are derived around it.
pub fn identifier_authority(domain: &str, subdomain: Option<&str>) -> String {
    let authority = match subdomain {
        Some(label) => format!("{label}.{domain}"),
        None => domain.to_string(),
    };
    publisher_key(&authority)
}

/// The public identifier an association assigns a registry record, in the layout the model
/// states for it: `urn:air:<authority>:[<category>/...]<name>[:<kind>]`
/// (`smithy_query(query="doc", shape="AssociatePublisherResponse",
/// member="publicIdentifier")`).
///
/// * the authority is the publisher's domain with the association's optional subdomain
///   folded in as a leading label, lowercased ([`identifier_authority`]);
/// * the categories are the association's, "in order, each followed by `/`", and absent
///   altogether when none were supplied — they open the name segment rather than forming
///   segments of their own;
/// * the name is the registry record's name; and
/// * the kind is the artifact kind of the record's `recordType` ([`record_kind`]), appended
///   after `:` and absent for a record type that has none.
///
/// The last two parts are read off the RECORD, so this is a function of the record as it
/// stands and not of the record as the association found it: the ONE builder, called both
/// when an association is made and whenever the record's name or type changes under it
/// ([`StoredAssociation::public_identifier_for`]).
///
/// It is a URN and not an ARN: the identifier is a public-facing, provider-neutral name.
pub fn public_identifier_under(
    authority: &str,
    categories: &[String],
    record_name: &str,
    record_type: &str,
) -> String {
    let mut identifier = format!("urn:air:{authority}:");
    for category in categories {
        identifier.push_str(category);
        identifier.push('/');
    }
    identifier.push_str(record_name);
    if let Some(kind) = record_kind(record_type) {
        identifier.push(':');
        identifier.push_str(kind);
    }
    identifier
}

/// The artifact kind a public identifier carries for a record of `record_type`, or `None`
/// for a record type that carries none.
///
/// The mapping is the one the model states for the identifier's kind suffix: `MCP` is `mcp`,
/// `AGENT` and `CUSTOM` are `agent`, `SKILL` is `skill`, `WEB_BOT` is `webbot`, and a gateway
/// record has no suffix (`smithy_query(query="doc", shape="AssociatePublisherResponse",
/// member="publicIdentifier")`). A `RecordType` outside that list carries none either, rather
/// than a kind invented for it. The whole catalogue is
/// `crate::ops::types::RECORD_TYPE_VALUES`.
pub fn record_kind(record_type: &str) -> Option<&'static str> {
    match record_type {
        "MCP" => Some("mcp"),
        "AGENT" | "CUSTOM" => Some("agent"),
        "SKILL" => Some("skill"),
        "WEB_BOT" => Some("webbot"),
        _ => None,
    }
}

/// A publisher association as this state HOLDS it: the association the model reports, plus
/// the placement its public identifier is minted under.
///
/// The placement — the authority the association binds the record under, and the categories
/// it was made with — is what `AssociatePublisher` fixes and nothing afterwards changes. The
/// identifier itself is NOT fixed that way: its identity and kind segments are read off the
/// record, so the stored value is re-derived from the placement whenever the record's name
/// or type changes under the association (the state's `reminted_public_identifier`).
#[derive(Debug, Clone)]
pub struct StoredAssociation {
    /// The ARN of the registry record this association binds, which is also the key the
    /// store holds it under.
    pub record_arn: String,
    /// The record's public identifier as it stands for the record as it stands
    /// ([`public_identifier_under`]).
    pub public_identifier: String,
    /// The ARN of the publisher the record is published under.
    pub publisher: String,
    pub status: String,
    pub status_reason: Option<String>,
    /// The authority the identifier is minted under ([`identifier_authority`]): the
    /// publisher's domain with the association's subdomain folded in.
    pub authority: String,
    /// The categories the association was made with, in the order they were given.
    pub categories: Vec<String>,
}

impl StoredAssociation {
    /// This association as the model reports it, for the operations that serve the
    /// association ITSELF (`AssociatePublisher`, `ListPublisherAssociations`).
    pub fn reported(&self) -> PublisherAssociation {
        PublisherAssociation {
            record_arn: self.record_arn.clone(),
            public_identifier: self.public_identifier.clone(),
            publisher: self.publisher.clone(),
            status: self.status.clone(),
            status_reason: self.status_reason.clone(),
        }
    }

    /// The public identifier this association assigns a record named `record_name` whose
    /// type is `record_type`: the identifier minted under this association's placement for
    /// the record as it then stands.
    pub fn public_identifier_for(&self, record_name: &str, record_type: &str) -> String {
        public_identifier_under(&self.authority, &self.categories, record_name, record_type)
    }
}

/// The publisher association of a registry record, as a READ OF THE RECORD reports it.
///
/// The record's own reads carry a `RegistryRecordPublisherAssociation`, which is the stored
/// association seen from the record: the record is the one it binds, so the member naming it
/// is not part of that view, and the publisher is named by its ARN. Written once here, so
/// every read that reports a record's association reports the association the publisher
/// surface holds for it.
pub fn record_publisher_association(
    association: &StoredAssociation,
) -> RegistryRecordPublisherAssociation {
    RegistryRecordPublisherAssociation {
        public_identifier: association.public_identifier.clone(),
        publisher_arn: association.publisher.clone(),
        status: association.status.clone(),
        status_reason: association.status_reason.clone(),
    }
}

/// How this service states that the PUBLISHER an ARN named is not there.
///
/// The ONE place this sentence is written, so no two operations of this surface word the
/// same error class differently. Recorded behaviour: the whole sentence is FIXED text that
/// names the resource class and nothing else — a not-found answer discloses neither what was
/// looked up nor whether another account holds it, so the ARN the request supplied is not
/// echoed back into it.
pub const PUBLISHER_NOT_FOUND: &str = "Publisher not found.";

/// How this service denies a caller a read it is not entitled to make, and a WRITE it is not
/// entitled to make either.
///
/// Recorded behaviour: the whole sentence is FIXED text with no variable parts. A denial
/// names neither the resource that was addressed nor whether one exists, because an
/// authorization refusal that distinguished "not yours" from "not there" would let a caller
/// enumerate resources it may not reach.
pub const ACCESS_DENIED: &str = "Access denied.";

/// How this service states that the account already holds a publisher for the identifier a
/// create asked for: "your account can have one publisher per domain".
///
/// Recorded behaviour, from the wire replay of this surface's own create: the whole sentence
/// is FIXED text — it names the identifier the request carried no more than the not-found
/// sentence names the ARN that was looked up, and it is worded for the `Identifier` union
/// (an identifier "for this value") rather than for the one member GA supports. What the
/// caller asked for is in its own request, so the refusal reports the state of the account
/// and nothing of the value.
pub const DUPLICATE_PUBLISHER: &str = "This account already has an identifier for this value.";

/// How this service refuses an association for a publisher that is not verified yet: the
/// publisher's ARN, the status it is in, and the status it has to be in. "Only an `ACTIVE`
/// publisher accepts new registry record associations."
pub fn publisher_not_active_message(publisher_arn: &str, status: &str) -> String {
    format!(
        "Publisher {publisher_arn} is in status {status}; a registry record can be associated \
         once it is {PUBLISHER_ACTIVE}"
    )
}

/// How this service refuses a delete of a publisher that still holds associations: the
/// publisher's ARN, how many associations it holds, and what the caller has to do about it.
pub fn publisher_has_associations_message(publisher_arn: &str, associations: usize) -> String {
    format!(
        "Cannot delete publisher '{publisher_arn}' because it has {associations} registry \
         record associations. Disassociate every registry record from it before deleting the \
         publisher."
    )
}

/// How this service refuses a request about a publisher whose delete is already in flight:
/// the publisher's ARN, and the delete that is holding the request up.
///
/// The ONE wording for it, so the delete, the verification restart and the association all
/// state the same thing the same way. It names no status, because an accepted delete changes
/// none: the publisher reads back as the delete found it until it is removed.
pub fn publisher_delete_in_progress_message(publisher_arn: &str) -> String {
    format!("A delete is already in progress for publisher '{publisher_arn}'.")
}

/// How this service refuses a restart of verification for a publisher whose verification is
/// still in flight: "the request fails with ConflictException when ... verification is already
/// in progress".
///
/// Recorded behaviour: the whole sentence is FIXED text that names the condition and nothing
/// else — the publisher the request named is in its own request, so the refusal reports the
/// state of the verification and nothing of the publisher, exactly as every other refusal of
/// this surface does ([`PUBLISHER_NOT_FOUND`], [`ACCESS_DENIED`], [`DUPLICATE_PUBLISHER`]).
pub const VERIFICATION_IN_PROGRESS: &str = "Verification already in progress.";

/// How this service refuses a restart of verification for a publisher that is not in a
/// status it can be restarted from.
///
/// The model states three conditions for it — "the publisher is ACTIVE, verification is
/// already in progress (ACTION_REQUIRED), or the publisher is being deleted" — and each is
/// refused for what it is. A publisher still waiting for its challenge record to be found is
/// the second of them, whose recorded wording is [`VERIFICATION_IN_PROGRESS`]; a delete in
/// flight is the third and is refused before this ([`publisher_delete_in_progress_message`]).
/// Every other status names the publisher's ARN, the status it is in, and the statuses a
/// restart is made from, in the order [`PUBLISHER_REVALIDATABLE_STATUSES`] states them.
pub fn publisher_not_revalidatable_message(publisher_arn: &str, status: &str) -> String {
    if status == PUBLISHER_ACTION_REQUIRED {
        return VERIFICATION_IN_PROGRESS.to_string();
    }
    format!(
        "Cannot restart domain verification for publisher {publisher_arn} in status {status}. \
         Verification restarts from: {}",
        PUBLISHER_REVALIDATABLE_STATUSES.join(", ")
    )
}

/// How this service refuses an association for a registry record that is not approved: the
/// record's ARN, the status it is in, and the status it has to be in. "The registry record
/// must be APPROVED."
pub fn record_not_approved_message(record_arn: &str, status: &str) -> String {
    format!(
        "Registry record {record_arn} is in status {status}; it can be associated with a \
         publisher once it is {}",
        super::RECORD_APPROVED
    )
}

/// How this service refuses a second association for a registry record: "a registry record
/// can have only one publisher association". The variable parts are the record's ARN and the
/// publisher it is already associated with.
pub fn record_already_associated_message(record_arn: &str, publisher_arn: &str) -> String {
    format!(
        "Registry record {record_arn} is already associated with publisher {publisher_arn}; a \
         registry record can have only one publisher association"
    )
}

/// How this service refuses an association whose public identifier another registry record
/// already holds: the identifier, and the record holding it.
pub fn public_identifier_taken_message(public_identifier: &str, record_arn: &str) -> String {
    format!(
        "Public identifier {public_identifier} is already held by registry record {record_arn}"
    )
}

/// How this service refuses a curator's decision on an association that is not in a state
/// that accepts one: the record the association binds, the status it is in, and the statuses
/// a decision is accepted in, in the order [`ASSOCIATION_DECIDABLE_STATUSES`] states them.
pub fn association_not_decidable_message(record_arn: &str, status: &str) -> String {
    format!(
        "Cannot record an approval decision for the publisher association of registry record \
         {record_arn} in status {status}. A decision is accepted in: {}",
        ASSOCIATION_DECIDABLE_STATUSES.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One placement a public identifier is minted under, and the identifier the layout the
    /// model states gives it.
    struct IdentifierCase {
        case: &'static str,
        /// The publisher's domain as its create spelled it.
        domain: &'static str,
        subdomain: Option<&'static str>,
        categories: &'static [&'static str],
        record_name: &'static str,
        record_type: &'static str,
        expected: &'static str,
    }

    /// The placements the layout is pinned over. The rows differ along everything the layout
    /// varies over: whether a subdomain was given, how many categories were (none, one, two,
    /// and the model's maximum of eight — `smithy_query(query="shape",
    /// shape="AssociatePublisherRequest")` bounds `categories` at 0..8), which kind the record
    /// type contributes, the case the placement was spelled in, and a record name carrying the
    /// separators the layout itself uses.
    fn identifier_cases() -> Vec<IdentifierCase> {
        vec![
            IdentifierCase {
                case: "no subdomain and no categories",
                domain: "acme.example",
                subdomain: None,
                categories: &[],
                record_name: "weather",
                record_type: "MCP",
                expected: "urn:air:acme.example:weather:mcp",
            },
            IdentifierCase {
                case: "a subdomain and two categories",
                domain: "acme.example",
                subdomain: Some("agents"),
                categories: &["financial", "money"],
                record_name: "finance-agent",
                record_type: "AGENT",
                expected: "urn:air:agents.acme.example:financial/money/finance-agent:agent",
            },
            IdentifierCase {
                case: "one category and a record type that carries no kind",
                domain: "acme.example",
                subdomain: None,
                categories: &["tools"],
                record_name: "edge-gateway",
                record_type: "GATEWAY",
                expected: "urn:air:acme.example:tools/edge-gateway",
            },
            IdentifierCase {
                case: "the model's maximum of eight categories",
                domain: "acme.example",
                subdomain: Some("deep"),
                categories: &["a", "b", "c", "d", "e", "f", "g", "h"],
                record_name: "crawler",
                record_type: "WEB_BOT",
                expected: "urn:air:deep.acme.example:a/b/c/d/e/f/g/h/crawler:webbot",
            },
            IdentifierCase {
                case: "a mixed-case subdomain over a mixed-case domain",
                domain: "ACME.Example",
                subdomain: Some("Skills"),
                categories: &["ops"],
                record_name: "pdf-skill",
                record_type: "SKILL",
                expected: "urn:air:skills.acme.example:ops/pdf-skill:skill",
            },
            IdentifierCase {
                case: "a record name carrying the layout's own separators",
                domain: "lower.example",
                subdomain: None,
                categories: &[],
                record_name: "bespoke.thing/v2",
                record_type: "CUSTOM",
                expected: "urn:air:lower.example:bespoke.thing/v2:agent",
            },
        ]
    }

    /// The identifier an association assigns carries its placement in the layout the model
    /// states for the member — `urn:air:<authority>:[<category>/...]<name>[:<kind>]`, with the
    /// authority in lower case, each category followed by `/`, and the kind introduced by `:`
    /// (`smithy_query(query="doc", shape="AssociatePublisherResponse",
    /// member="publicIdentifier")`) — both when the association is made and when the
    /// identifier is re-minted for the record as it then stands.
    #[test]
    fn a_public_identifier_carries_its_placement_in_the_layout_the_model_states() {
        for row in identifier_cases() {
            let authority = identifier_authority(row.domain, row.subdomain);
            let categories: Vec<String> =
                row.categories.iter().map(|value| value.to_string()).collect();
            let actual =
                public_identifier_under(&authority, &categories, row.record_name, row.record_type);
            assert_eq!(
                actual, row.expected,
                "case {:?}: expected {:?}, got {actual:?}",
                row.case, row.expected
            );

            // The stored association re-mints through the same builder, so a record renamed or
            // retyped under it keeps the layout rather than acquiring a second spelling of it.
            let association = StoredAssociation {
                record_arn: "arn:aws:agent-registry:us-east-1:000000000000:registry/aaaaaaaaaaaa/record/bbbbbbbbbbbb".to_string(),
                public_identifier: actual.clone(),
                publisher: publisher_arn(row.domain, "0123456789abcdef"),
                status: ASSOCIATION_PENDING_APPROVAL.to_string(),
                status_reason: None,
                authority,
                categories,
            };
            let reminted = association.public_identifier_for(row.record_name, row.record_type);
            assert_eq!(
                reminted, row.expected,
                "case {:?}: a re-mint for the same record expected {:?}, got {reminted:?}",
                row.case, row.expected
            );
        }
    }

    /// Every `RecordType` contributes the kind suffix the model states for it, and a value
    /// outside the catalogue contributes none rather than a kind invented for it.
    #[test]
    fn every_record_type_contributes_the_kind_the_model_states() {
        // The mapping the member documents: "`mcp` for `MCP`, `agent` for `AGENT` and
        // `CUSTOM`, `skill` for `SKILL`, and `webbot` for `WEB_BOT`. Gateway records have no
        // suffix." (`smithy_query(query="doc", shape="AssociatePublisherResponse",
        // member="publicIdentifier")`).
        let catalogue: &[(&str, Option<&str>)] = &[
            ("MCP", Some("mcp")),
            ("AGENT", Some("agent")),
            ("CUSTOM", Some("agent")),
            ("SKILL", Some("skill")),
            ("WEB_BOT", Some("webbot")),
            ("GATEWAY", None),
            // Not a `RecordType` the model declares.
            ("NOT_A_RECORD_TYPE", None),
        ];
        for record_type in crate::ops::types::RECORD_TYPE_VALUES {
            assert!(
                catalogue.iter().any(|(value, _)| value == record_type),
                "case {record_type:?}: every modelled record type is pinned here, and this one \
                 is not in {catalogue:?}"
            );
        }
        for (record_type, kind) in catalogue {
            let actual = record_kind(record_type);
            assert_eq!(
                actual, *kind,
                "case {record_type:?}: expected the kind {kind:?}, got {actual:?}"
            );
            let identifier =
                public_identifier_under("acme.example", &["tools".to_string()], "thing", record_type);
            let expected = match kind {
                Some(kind) => format!("urn:air:acme.example:tools/thing:{kind}"),
                None => "urn:air:acme.example:tools/thing".to_string(),
            };
            assert_eq!(
                identifier, expected,
                "case {record_type:?}: expected {expected:?}, got {identifier:?}"
            );
        }
    }

    /// The layout's segments read back as the placement they were minted from: the authority
    /// is what sits between `urn:air:` and the next `:`, the categories open the name segment
    /// and are each followed by `/`, and a `:` after the authority appears only where a kind
    /// does.
    #[test]
    fn an_identifiers_segments_read_back_as_the_placement_it_was_minted_from() {
        for row in identifier_cases() {
            // A record name may itself carry `/` (`RegistryRecordName` admits it), so only the
            // rows whose name does not are read back segment by segment.
            if row.record_name.contains('/') {
                continue;
            }
            let authority = identifier_authority(row.domain, row.subdomain);
            let categories: Vec<String> =
                row.categories.iter().map(|value| value.to_string()).collect();
            let identifier =
                public_identifier_under(&authority, &categories, row.record_name, row.record_type);
            let rest = identifier
                .strip_prefix("urn:air:")
                .unwrap_or_else(|| panic!("case {:?}: {identifier:?} opens with the URN's namespace", row.case));
            let segments: Vec<&str> = rest.split(':').collect();
            let expected_segments = 2 + usize::from(record_kind(row.record_type).is_some());
            assert_eq!(
                segments.len(),
                expected_segments,
                "case {:?}: expected {expected_segments} `:`-separated segments after the \
                 namespace, got {segments:?}",
                row.case
            );
            assert_eq!(
                segments[0], authority,
                "case {:?}: expected the authority {authority:?}, got {:?}",
                row.case, segments[0]
            );
            assert_eq!(
                segments[0],
                segments[0].to_lowercase(),
                "case {:?}: expected the authority in lower case, got {:?}",
                row.case,
                segments[0]
            );
            let mut name_parts: Vec<&str> = segments[1].split('/').collect();
            let name = name_parts.pop().unwrap_or_default();
            assert_eq!(
                (name_parts.as_slice(), name),
                (row.categories, row.record_name),
                "case {:?}: expected the categories in order ahead of the name, got {:?}",
                row.case,
                segments[1]
            );
            assert_eq!(
                segments.get(2).copied(),
                record_kind(row.record_type),
                "case {:?}: expected the record type's kind as the last segment, got {segments:?}",
                row.case
            );
        }
    }

    /// Every id a publisher is minted with is drawn at the width the last segment of a
    /// `PublisherIdentifierArn` carries — 16 lowercase hexadecimal characters — whatever bits
    /// the draw produced, and no two draws coincide, so the ARN the create hands out is a
    /// fixed-width resource identity an ARN-shaped parser can match.
    #[test]
    fn every_minted_publisher_id_is_drawn_at_the_identitys_width() {
        /// The width of the id segment, and the class each of its characters is drawn from.
        const PUBLISHER_ID_LENGTH: usize = 16;
        /// How many draws the width is pinned over: enough that a draw rendered without its
        /// padding, or drawn from a narrower space, shows up, and nothing is left behind.
        const DRAWS: usize = 512;

        let mut drawn = ::std::collections::BTreeSet::new();
        for draw in 0..DRAWS {
            let id = crate::state::mint_publisher_identifier();
            assert_eq!(
                id.len(),
                PUBLISHER_ID_LENGTH,
                "draw {draw}: expected {PUBLISHER_ID_LENGTH} characters, got {id:?} ({} \
                 characters)",
                id.len()
            );
            assert!(
                id.bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
                "draw {draw}: expected lowercase hexadecimal characters only, got {id:?}"
            );
            // The id terminates the publisher's own resource path, so the ARN a create hands
            // out carries it at that same width.
            let arn = publisher_arn("acme.example", &id);
            assert!(
                arn.ends_with(&format!("/{id}")),
                "draw {draw}: expected the ARN to end in the drawn id {id:?}, got {arn:?}"
            );
            assert!(
                drawn.insert(id.clone()),
                "draw {draw}: expected a draw no earlier draw produced, got {id:?} again"
            );
        }
    }
}
