// SPDX-License-Identifier: CC0-1.0

//! The STUDIO ZONE a domain's web addresses are published in: the host every Studio address of
//! a domain carries, the reading that takes a domain's id back out of such a host, and the
//! record that makes those names resolve inside this emulator.
//!
//! `DescribeDomain$Url` is "the URL to the created domain" and `DescribeSpace$Url` "the URL of
//! the space", whose holder "can navigate to the URL after appending the respective redirect
//! parameter for the application type to be federated through IAM Identity Center" —
//! `&redirect=JupyterServer`, `&redirect=JupyterLab`, `&redirect=CodeEditor`
//! (`smithy_query(query="doc",shape="DescribeSpaceResponse",member="Url")`). So the value is an
//! address a BROWSER opens, and everything keyed on its HOST is keyed on the zone the domain is
//! published in: a per-domain host allow-list, the origin or content-security scope a page is
//! served under, the cookie a session is held in, and the reading that takes the domain off the
//! hostname. Studio publishes one host PER DOMAIN, in a zone of its own — the domain named by
//! the leading label, the Region behind it, and the label naming the Studio experience — so a
//! `&redirect=<app>` appended to such an address federates inside that same zone.
//!
//! That is the shape this service publishes ([`studio_domain_host`]), written over the zone THIS
//! EMULATOR may announce a name of its own in rather than the one AWS publishes Studio in: a
//! name in AWS's zone resolves at genuine Studio, or at nothing at all, for every client of this
//! emulator, so an address composed on it could never land anywhere. The port is the scheme's
//! own, as it is in AWS's zone: the value is a URL a browser opens, and the labels in front of
//! the zone are what carry the domain.
//!
//! Both halves of a published address live here, so neither can drift from the other:
//!
//! * the HOST an address is published on ([`studio_domain_host`]), and the reading that takes a
//!   domain's id back out of one ([`studio_host_domain`]) — which is how the route that SERVES
//!   the landing knows which domain a fetch addressed ([`crate::service::studio_landing`]);
//! * the RECORD that makes such a host resolve inside this emulator
//!   ([`register_published_studio_names`]): a client that resolves one is pointed at the
//!   interface the core binds its listeners on, which is the process serving the landing. It is
//!   read off this service's OWN live store, so a host of a domain this account does not hold
//!   resolves to nothing.
//!
//! Nothing here dials, resolves or opens anything: the host is text a caller reads, and the
//! record hands an address back to whichever resolver asked for it.

use ::std::sync::Arc;

use ::service_common::data_plane_addressing as addressing;
use ::service_common::published_resource_names::{
    PublishedNameAnswer, PublishedResourceNameRegister, PublishedResourceNames,
};

/// The label every Studio host carries between the Region and the domain's own label, which is
/// what names the Studio experience in the published host
/// (`<domain>.studio.<region>.<zone>`, the layout AWS publishes a domain's Studio under).
pub const STUDIO_ZONE_LABEL: &str = "studio";

/// How many labels a Studio host carries at least: the domain, [`STUDIO_ZONE_LABEL`], the
/// Region, and at least one label of the zone this emulator is served under.
const STUDIO_HOST_LABELS: usize = 4;

/// The SigV4 signing name this service records its published names under — one entry per
/// service, so mounting this service again records the same reading.
const SIGNING_NAME: &str = "sagemaker";

/// The host the Studio addresses of the domain `domain_id` of `region` are published on:
/// `<DomainId>.studio.<region>.<zone>` — the domain's own id as the leading label, the label
/// naming the Studio experience, the Region the domain lives in, and the zone this emulator may
/// announce a name of its own in.
///
/// The REGION is the DOMAIN's own ([`studio_resource_region`], read off the resource's ARN),
/// not the reader's credential scope: a domain is a regional resource and its Studio is
/// published in that Region's zone, so every reader of one domain — and the browser that later
/// opens the address, which signs nothing at all — is handed one host.
///
/// The ZONE is the tree's one reading of which zone this emulator may announce a name of its
/// own in (`service_common::data_plane_addressing::announced_zone_of_authority`), applied to the
/// address this emulator was reached at FOR THE REQUEST BEING ANSWERED — spelled the way the
/// client that opens the address can use it
/// (`announced_dialable_authority`, which answers the name RFC 6761 reserves for the loopback
/// interface where the request reached an address literal of it, and never a host AWS publishes
/// its own endpoints at). So the published host sits in the zone the operator serves this
/// emulator under, and the labels in front of it are the domain's.
///
/// Composed on EVERY call that publishes the address and never stored: the zone belongs to the
/// address the answering caller reached this process at, while the labels are the resource's and
/// are replayed.
#[must_use]
pub fn studio_domain_host(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    domain_id: &str,
) -> String {
    let reached =
        addressing::announced_bound_emulator_authority(ctx.parts(), ctx.endpoint().as_str());
    let zone = addressing::announced_zone_of_authority(&addressing::announced_dialable_authority(
        &reached,
    ));
    // Each composed label is written as ONE DNS label, so neither a Region nor an identifier
    // carrying a delimiter can make the published host name an authority somebody else chose; a
    // Region that folds to nothing at all leaves the Region this service scopes a request with
    // no scope to standing, so the host always carries all its labels.
    let region = match addressing::dns_label(region) {
        folded if folded.is_empty() => addressing::dns_label(super::DEFAULT_REGION),
        folded => folded,
    };
    format!(
        "{domain}.{STUDIO_ZONE_LABEL}.{region}.{zone}",
        domain = addressing::dns_label(domain_id),
    )
}

/// The Region the Studio resource whose ARN is `arn` lives in: the Region its own create was
/// signed for, read off that ARN by the workspace's one ARN parse
/// (`service_common::arn`) rather than from a second copy of it beside the record.
///
/// A value that is no ARN this emulator mints names no Region, and then the Region this service
/// scopes a request carrying no credential scope to stands ([`super::DEFAULT_REGION`]), so a
/// published host always carries a Region label.
#[must_use]
pub fn studio_resource_region(arn: &str) -> String {
    ::service_common::arn::parse_of(arn, super::ARN_SERVICE)
        .map_or_else(|| super::DEFAULT_REGION.to_string(), |parsed| {
            parsed.region.to_string()
        })
}

/// The `DomainId` the Studio host `host` names, and `None` for a host that is no Studio host of
/// this service's: the leading label, where the label behind it names the Studio experience and
/// the host carries the Region and a zone behind them.
///
/// The inverse of [`studio_domain_host`], so a host this service published resolves back to the
/// domain it names — read case-insensitively and with the trailing dot of a fully qualified
/// name removed, because a `Host` header carries whatever spelling the client wrote. Whether
/// that domain EXISTS is the store's answer and not this reading's.
#[must_use]
pub fn studio_host_domain(host: &str) -> Option<String> {
    let named = addressing::host_only(host.trim())
        .trim_end_matches('.')
        .to_ascii_lowercase();
    let labels: Vec<&str> = named.split('.').collect();
    if labels.len() < STUDIO_HOST_LABELS {
        return None;
    }
    if labels.get(1) != Some(&STUDIO_ZONE_LABEL) {
        return None;
    }
    labels
        .first()
        .filter(|domain| domain.starts_with(DOMAIN_ID_PREFIX))
        .map(|domain| (*domain).to_string())
}

/// What every `DomainId` begins with (`^d-(-*[a-z0-9]){1,61}$`, the modelled pattern), which is
/// what makes the leading label of a Studio host a domain's rather than some other name in the
/// operator's zone.
const DOMAIN_ID_PREFIX: &str = "d-";

/// Record this service as the publisher of its Studio hosts on `engine`, so every resolver of
/// this emulator answers them with the address the Studio landing is served at.
///
/// Called when the service is mounted; mounting it again records the same reading. Nothing is
/// recorded on an engine that vends no register, where such a name is simply one no service
/// covers.
///
/// What is recorded holds this service's own STORE rather than the engine: the register lives in
/// that same engine, so a reading holding the engine back would keep it alive through the
/// register it is recorded in. The store handle is the live record either way — a domain created
/// after the mount is answered for, because the handle reads the very store the handlers write.
pub fn register_published_studio_names<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) {
    let Some(register) = PublishedResourceNameRegister::of(&**engine) else {
        return;
    };
    let Some(state) = super::service_state(&**engine) else {
        return;
    };
    register.registering(SIGNING_NAME, Arc::new(PublishedStudioNames { state }));
}

/// The Studio hosts this service publishes, answered off its OWN live store: a host whose
/// leading label names a domain this account holds resolves to the interface the core binds its
/// listeners on, and every other name is one this service says nothing about.
struct PublishedStudioNames {
    /// This service's store in the shared engine, held as the handle rather than through the
    /// engine, for the reason [`register_published_studio_names`] gives.
    state: ::engine::ServiceState<super::ComAmazonawsSagemakerSagemakerState>,
}

/// Written by hand rather than derived: what is diagnosable about this reading is that it
/// answers for the Studio zone, and the store behind it carries no `Debug`.
impl ::std::fmt::Debug for PublishedStudioNames {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("PublishedStudioNames")
            .field("zone_label", &STUDIO_ZONE_LABEL)
            .finish()
    }
}

impl PublishedResourceNames for PublishedStudioNames {
    fn published_name_answer(&self, name: &str) -> Option<PublishedNameAnswer> {
        let domain_id = studio_host_domain(name)?;
        let holds = {
            let store = self.state.lock();
            store.domains.contains_key(&domain_id)
        };
        holds.then(|| PublishedNameAnswer::Addresses(vec![::emulator_server::DEFAULT_BIND_ADDRESS]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the reading that takes a domain's id out of a Studio host answers for the hosts
    /// this service publishes — whatever spelling a resolver or a `Host` header hands them in —
    /// and for no other name.
    ///
    /// The rows span what the reading generalises over: the zone the operator serves this
    /// emulator under (the loopback zone, a zone of their own, one of several labels), the
    /// spellings a host arrives in (with a port, fully qualified, in another case), and the
    /// names outside the class: a host whose second label names no Studio experience, a leading
    /// label that is no domain id, and the zone on its own.
    #[test]
    fn a_studio_host_names_the_domain_in_its_leading_label() {
        // (case, the host asked about, the domain it names)
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "the loopback zone",
                "d-825d87af75de.studio.us-west-2.localhost",
                Some("d-825d87af75de"),
            ),
            (
                "a zone of the operator's own, over several labels",
                "d-825d87af75de.studio.eu-central-1.sagemaker.internal",
                Some("d-825d87af75de"),
            ),
            (
                "the same host with the port the fetch reached",
                "d-825d87af75de.studio.us-west-2.localhost:9297",
                Some("d-825d87af75de"),
            ),
            (
                "the same host fully qualified and in upper case",
                "D-825D87AF75DE.STUDIO.US-WEST-2.LOCALHOST.",
                Some("d-825d87af75de"),
            ),
            (
                "a host whose second label names no Studio experience",
                "d-825d87af75de.console.us-west-2.localhost",
                None,
            ),
            (
                "a leading label that is no domain id",
                "analytics.studio.us-west-2.localhost",
                None,
            ),
            ("the Studio label with no zone behind it", "d-1.studio.localhost", None),
            ("the zone on its own", "localhost", None),
            ("no host at all", "", None),
        ];
        for (case, host, expected) in rows {
            let named = studio_host_domain(host);
            assert_eq!(
                named.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?} for {host:?}, got {named:?}"
            );
        }
    }

    /// RULE: a Studio host resolves, inside this emulator, to the interface the core binds its
    /// listeners on — the process that serves the landing — exactly for a domain this account
    /// HOLDS, and to nothing for a host naming a domain it does not hold or no domain at all.
    ///
    /// The domain has to be CREATED for that, so the rule is asserted end to end, over a domain
    /// this service's own `CreateDomain` wrote
    /// (`tests/all/studio_published_address.rs`); what is asserted here is that an engine with
    /// this service mounted answers nothing for a Studio host of a domain it holds none of.
    #[test]
    fn a_studio_host_of_no_stored_domain_resolves_to_nothing() {
        let engine = Arc::new(::engine::InMemoryEngine::new());
        register_published_studio_names(&engine);
        let register =
            PublishedResourceNameRegister::of(&*engine).expect("the engine vends the register");
        for (case, host) in [
            (
                "a host naming a domain this account does not hold",
                format!("d-000000000002.{STUDIO_ZONE_LABEL}.us-west-2.localhost"),
            ),
            (
                "a name in the operator's zone that is no Studio host",
                "sagemaker.localhost".to_string(),
            ),
        ] {
            let answered = register.addresses_of(&host);
            assert!(
                answered.is_empty(),
                "case {case:?}: expected {host:?} to resolve to nothing, got {answered:?}"
            );
        }
    }
}
