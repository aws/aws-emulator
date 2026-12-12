// SPDX-License-Identifier: CC0-1.0

//! The DNS records a custom-domain association PUBLISHES into the account's own hosted zone,
//! which is how the records it reports become records a resolver can read.
//!
//! A domain association hands the caller DNS records to publish — the certificate
//! verification record (`DomainAssociation$certificateVerificationDNSRecord`, "the DNS record
//! for certificate verification") and one per subdomain (`SubDomain$dnsRecord`, "the DNS
//! record for the subdomain") — and the custom-domain flow is to publish them, after which
//! the certificate can be issued and the subdomains served. Which is work the CALLER has to
//! do only where the caller's DNS is somewhere else: when the associated domain lies under a
//! PUBLIC hosted zone of the same account, Amplify writes those records into that zone
//! itself, so a client that associated such a domain finds the records it was told about
//! already live and the zone's own name servers answer for them.
//!
//! So that is what this module is: the records one association publishes
//! ([`published_domain_records`]) and their publication into the zone that answers for them
//! ([`publish_domain_records`], [`withdraw_domain_records`]). Every value in them comes from
//! the association itself — the owner name the certificate service minted, the type, and the
//! target the record stands for — so the record the API reports and the record the DNS
//! answers are the same record read two ways ([`DomainDnsRecord`]), and nothing is published
//! that the association does not report.
//!
//! The zone, the record sets inside it and the name servers that answer out of them belong to
//! the DNS service, so the publication is made THERE, against that service's own store
//! (`service_com_amazonaws_route53_awsdnsv20130401::state::service_record_publication`), and
//! not copied here: one record set, reported by `ListResourceRecordSets` and answered by the
//! zone's name servers because there is only one of it. A domain under no public zone of the
//! account is published nowhere, which is the position every such domain is in — the account
//! publishes no authority for it, so there is nothing to write into and the caller publishes
//! the records at its own provider.
//!
//! LOCK ORDER: the DNS store is taken by the publication itself, with NO store of this
//! service held — the order every other reader and writer of another service's store in this
//! crate takes.

use super::*;

use ::service_com_amazonaws_route53_awsdnsv20130401::state as dns_store;

/// How long a resolver may hold one of these records.
///
/// CHOSEN, not documented: neither API states a TTL for these records. It is a positive span,
/// so the record is cacheable at all, and short, so a target that moves is followed quickly.
pub const DOMAIN_RECORD_TTL_SECONDS: i64 = 300;

/// The records association `domain` publishes into the account's DNS, with each owner name
/// fully qualified.
///
/// Exactly the records the association REPORTS, and only once it reports them:
///
/// * the certificate verification record, whose owner the certificate service minted as a
///   name under the associated domain, published as it stands;
/// * one record per subdomain, whose reported owner is the LABEL the subdomain is served
///   under — qualified here with the associated domain, because that is the name the record
///   stands at in DNS — pointing at the host that subdomain's branch is served on.
///
/// A record the association has no target for is NOT among them: a subdomain still carrying
/// the unresolved placeholder ([`PENDING_DNS_TARGET`]) names no host, so there is nothing to
/// publish for it, and an association whose certificate needs no proof has no verification
/// record at all.
#[must_use]
pub fn published_domain_records(domain: &AmplifyDomain) -> Vec<DomainDnsRecord> {
    let apex = &domain.association.domain_name;
    let verification = domain.verification_record.iter().cloned();
    let sub_domains = domain
        .association
        .sub_domains
        .iter()
        .filter_map(|sub_domain| {
            let target = domain
                .hosting_targets
                .get(&sub_domain.sub_domain_setting.branch_name)?;
            let record = sub_domain_record(&sub_domain.sub_domain_setting.prefix, target);
            Some(DomainDnsRecord {
                name: qualified_record_name(&record.name, apex),
                ..record
            })
        });
    verification
        .chain(sub_domains)
        .filter(|record| record.value != PENDING_DNS_TARGET)
        .collect()
}

/// Publish `records` into the public hosted zone of the account that answers for each one.
///
/// Answers how many of them were published, which is NONE for a domain under no public zone
/// of the account: the publication is the DNS service's, and that service writes a record
/// only into a zone it holds, so a count is all this can report and no record is claimed
/// published that is not in a zone.
pub fn publish_domain_records<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    records: &[DomainDnsRecord],
) -> usize {
    records
        .iter()
        .filter(|record| {
            dns_store::service_record_publication::publish_service_record(
                engine,
                &record.name,
                &record.r#type,
                &record.value,
                DOMAIN_RECORD_TTL_SECONDS,
            )
            .is_some()
        })
        .count()
}

/// Withdraw the records this service published for an association that no longer exists, and
/// answer how many were taken away.
///
/// The association is gone, so the records it published are gone with it: an association
/// deleted takes its own records out of the zone, and a record the account has since changed
/// to something else of its own is left where it is (the DNS service withdraws only a record
/// still carrying the value it was published with).
pub fn withdraw_domain_records<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    records: &[DomainDnsRecord],
) -> usize {
    records
        .iter()
        .filter(|record| {
            dns_store::service_record_publication::withdraw_service_record(
                engine,
                &record.name,
                &record.r#type,
                &record.value,
            )
        })
        .count()
}

/// The name a reported owner stands at in DNS: a name already under `apex` as it was
/// reported, and a bare LABEL (what a subdomain's record reports) qualified with `apex`.
///
/// A reported owner is either the fully qualified name the certificate service minted or the
/// one label a subdomain is served under, and DNS knows only fully qualified names — so the
/// label becomes `<label>.<apex>`, which is where that subdomain's record stands.
fn qualified_record_name(reported: &str, apex: &str) -> String {
    let name = reported.trim_end_matches('.');
    let apex = apex.trim_end_matches('.');
    if name.is_empty() {
        return apex.to_string();
    }
    let lowered = name.to_ascii_lowercase();
    if lowered == apex.to_ascii_lowercase()
        || lowered.ends_with(&format!(".{}", apex.to_ascii_lowercase()))
    {
        return name.to_string();
    }
    format!("{name}.{apex}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a reported owner is published at the name it stands at in DNS — a name already
    /// under the associated domain as reported, a bare label qualified with that domain.
    #[test]
    fn a_reported_owner_is_qualified_with_the_associated_domain() {
        // (case, the reported owner, the associated domain, the name it stands at)
        let rows: &[(&str, &str, &str, &str)] = &[
            (
                "a subdomain label",
                "www",
                "site.example.net",
                "www.site.example.net",
            ),
            (
                "the apex marker a subdomain with no prefix reports",
                APEX_SUBDOMAIN_PREFIX,
                "site.example.net",
                "*.site.example.net",
            ),
            (
                "a label of its own carrying a dot",
                "docs.beta",
                "site.example.net",
                "docs.beta.site.example.net",
            ),
            (
                "a validation owner the certificate service minted",
                "_abc123.site.example.net.",
                "site.example.net",
                "_abc123.site.example.net",
            ),
            (
                "that owner reported without the root dot",
                "_abc123.site.example.net",
                "site.example.net",
                "_abc123.site.example.net",
            ),
            (
                "an owner that is the domain itself",
                "site.example.net",
                "site.example.net",
                "site.example.net",
            ),
            (
                "an owner under the domain written in another case",
                "_abc123.SITE.example.net",
                "site.example.net",
                "_abc123.SITE.example.net",
            ),
            (
                "a domain reported with the root dot",
                "www",
                "site.example.net.",
                "www.site.example.net",
            ),
        ];
        for (case, reported, apex, expected) in rows {
            let qualified = qualified_record_name(reported, apex);
            assert_eq!(
                qualified, *expected,
                "case {case:?}: expected {expected:?}, got {qualified:?}"
            );
        }
    }
}
