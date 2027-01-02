// SPDX-License-Identifier: CC0-1.0

//! The registry ADDRESS this service REPORTS for a repository — the one a container client
//! dials — and the reading of a registry host a client wrote a reference in.
//!
//! # What a repository's own URI has to be
//!
//! `Repository$repositoryUri` is "The URI for the repository. You can use this URI for
//! container image `push` and `pull` operations": the value is read by splitting it on the
//! first `/` — a container client takes the authority ahead of that `/` as the REGISTRY, READS
//! which registry it is off its labels, OPENS A CONNECTION to it and asks it for the repository
//! the path names. Amazon ECR
//! publishes the registry's own DNS name there (the registry URL format
//! `AuthorizationData$proxyEndpoint` documents,
//! `aws_account_id.dkr.ecr.region.amazonaws.com`): the owning account's registry id, the two
//! fixed labels `dkr` and `ecr` ([`REGISTRY_HOST_LABELS`]), the registry's Region and then
//! the zone that registry is SERVED in, with the path after the first `/`
//! exactly the repository's own name. The labels ahead of the zone are what a client READS:
//! they say which account's and which Region's registry holds the repository, which is what a
//! client joining a container reference to a registry decides on.
//!
//! What is published is those very labels over the ZONE this emulator
//! answers that registry's registry API in
//! (the socket the core
//! opened for that registry, or the endpoint the publishing call
//! reached this emulator on where that registry was given no socket of its own), keeping that
//! address's own port, then one `/` and
//! exactly the repository's own name ([`repository_uri`]). The member's own purpose asks for both
//! halves: a client READS the registry out of the labels and DIALS the host, and the zone those
//! labels stand over is one a resolver answers with the interface the core binds its listeners on
//! — RFC 6761 reserves `localhost` and every name under it for that interface — so the value is
//! reachable as it stands. The zone is never one AWS serves its
//! OWN registries in
//! ([`registry_host`]), which
//! is answered with genuine Amazon ECR, and would send the next push out of the emulated
//! environment carrying the credential its `docker login` was issued with. The bare `host:port`
//! of that socket is SERVED beside
//! the published name
//! (`super::registry_socket::addresses_a_published_registry`), for a client holding it instead.
//! Nothing is
//! written BETWEEN the authority and the name: the
//! path a registry is asked for is the repository's name as AWS publishes it, which is what a
//! client appending a tag, a digest or a `/v2` path to the value sends.
//!
//! That published value is SERVED as it stands
//! (`super::registry_socket::addresses_a_published_registry`,
//! [`::service_common::dialable_data_planes`]), so a client holding nothing but it — and a
//! reference a client wrote by hand in the spelling AWS publishes — reaches this registry.
//!
//! Which registry holds the repository is read off the published value by its own labels and by
//! the address it stands over: each
//! registry answers at a socket of its OWN, so a request arriving at one is answered for that
//! registry
//! (`super::ComAmazonawsEcrAmazonec2containerregistryV20150921State::region_served_at`), and a
//! service that holds a reference written on a published value resolves it in the registry that
//! address serves (`super::registry_socket::registry_region_served_at`, which the compute
//! services' `reference_into_this_registry` asks). A request addressed to
//! `<account>.dkr.ecr.<region>.<zone>` addresses the registry those labels name
//! ([`registry_host_parts`], [`dialled_registry_region`]), which is how a
//! reference a client
//! wrote by hand reads back, and
//! a path a client wrote the registry's own labels into ahead of the repository name names that
//! registry too ([`registry_qualified_path`]). A reference a client composes on the value it was
//! handed — a tag, a digest or a `/v2` path — therefore reaches the very repository it names
//! (`super::registry_pull::parse_reference`).
//!
//! Which registry HOLDS the repository is reported BESIDE the address on the very response
//! that carries it — `Repository$registryId` is the owning account and
//! `Repository$repositoryArn` names the Region — both off the same stored record, so no
//! reader's own endpoint moves either.
//!
//! The sibling public registry
//! (`service-com-amazonaws-ecrpublic-spencerfrontendservice`'s `state::registry_address`)
//! differs deliberately: a public-registry URI is read by clients that have to tell a global
//! public registry from a private one, so it carries the fixed `public.ecr.` labels and the
//! registry's alias instead of an account and a Region.
//!
//! A reference a client brings IN is the other side of this. It may be written on the value this
//! registry published, whose AUTHORITY serves one registry (`region_served_at` above), or by hand
//! on the registry host AWS publishes, whose HOST names one ([`registry_host_parts`]) — the
//! account, the fixed labels and the Region, whatever zone follows them — or with those same
//! labels written as a path segment ahead of the repository ([`registry_qualified_path`]). A bare
//! ADDRESS of this process carrying no such labels at all names no registry by its labels, and
//! then the address it arrived at says which registry it addresses (`region_served_at` above)
//! or, for an address serving every registry, the credential the request presents does
//! (`super::registry_v2::RegistryCredential::region`). This registry's `/v2` data plane claims
//! a request whatever host it arrived on (`crate::service::registry_v2`), so either way the
//! client reaches the very repository the reference names.
//!
//! # Which address a client reaches the registry by
//!
//! TWO values, each answering its own question, and each minted by ONE reading. A repository's
//! URI is the authority the registry holding it is published at
//! (`super::registry_socket::published_registry_authority`, that registry's own name over the
//! socket serving it), followed by the
//! repository's own name
//! ([`repository_uri`]), because a client READS that authority and then DIALS it to ask it
//! for that name. The
//! URL a
//! `docker login` is pointed at is THAT SAME authority, behind a scheme
//! ([`registry_login_url`] over `super::registry_socket::published_registry_authority`),
//! because that one is read and dialled the same way — a client logs in there and then pushes to
//! the URI it was handed. The same `/v2` plane answers at either, for the same
//! credential, for every repository every registry this emulator serves holds.
//!
//! # What a `docker login` is pointed at
//!
//! `AuthorizationData$proxyEndpoint` ("The registry URL to use for this authorization token
//! in a `docker login` command. The Amazon ECR registry URL format is
//! `https://aws_account_id.dkr.ecr.region.amazonaws.com`") names the REGISTRY the token was
//! issued for: a client hands it to `docker login` and also reads the registry id and the
//! Region out of it, and joins its authority to a repository name to address an image. So it
//! is the registry's own documented labels over an ADDRESS this emulator answers that registry's
//! `/v2` plane at, behind a scheme
//! ([`registry_login_url`] over `super::registry_socket::published_registry_authority`): the
//! same registry authority [`repository_uri`] carries, because the value is read and DIALLED as it
//! stands — a resolver off this process answers `localhost` and every name RFC 6761 reserves
//! under it with the loopback interface the core binds on, while a name in the zone AWS serves its
//! own registries in resolves
//! at genuine Amazon ECR. The socket's own bare address is SERVED
//! beside it (`super::registry_socket::RegistrySocket::address`), for a client holding it instead.
//! The credential it was issued with is honoured whichever address a client
//! then addresses: the `/v2` plane claims the request whatever host it arrived on.
//!
//! An Amazon ECR registry is one account's in ONE Region, which is why a repository is keyed
//! by Region (`super::repository_key`) and why its ARN names that Region: a `/v2` request
//! names the repository in the path and the registry through the address it was sent to —
//! the authority that registry is published at, or the host AWS publishes, both read back by
//! ([`dialled_registry_region`]) — or, for an address naming no one registry, the credential it
//! presents (`super::registry_v2::RegistryCredential::region`), which is the registry the
//! token was issued for.
//!
//! # Reading a registry host a client wrote
//!
//! A reference a client brings IN is read the same way wherever it came from: a pull through
//! cache rule's upstream URL, an in-process pull's image reference and the host a `/v2`
//! request was addressed to all go through the one reading of that layout
//! ([`registry_host_parts`]) — the owning account's id, the two fixed labels, the Region, then
//! the zone the registry is served in. That reading is what says which Region's registry a
//! client dialled ([`dialled_registry_region`]), and this registry's `/v2` data plane claims a
//! request whatever host it arrived on (`crate::service::registry_v2`), so both a reference
//! written on AWS's own spelling and one written on the authority this service reports
//! ([`repository_uri`]) reach the very repository they name.

/// The endpoint this emulator answers THIS caller's registry requests at: the address the
/// registry URL a `docker login` of that caller is pointed at is built on
/// ([`registry_login_url`]) — its host and its port — and the address a repository's registry
/// name is written over where that registry has no socket of its own
/// (`super::registry_socket::published_registry_authority`).
///
/// Two endpoints can satisfy that:
///
/// - the endpoint the CALLER reached this emulator on, whenever this registry answers a
///   `/v2` request addressed there for every registry it serves
///   ([`answers_registry_requests_at`]) — the emulator's own socket, a loopback name, and
///   this service's own endpoint host, because a request routed to THIS service by its host
///   is served by this service's registry plane (`crate::service`'s
///   `override_routing_error`). Such a caller is reported the address it is already talking
///   to, which is the one address it is known to reach;
/// - otherwise the address this emulator is served at: a caller that came in on ANOTHER
///   service's endpoint host would be handed an address a registry client cannot use,
///   because that host routes to that service and no registry request addressed to it
///   reaches this plane; so would a caller that came in on a host inside a zone AWS
///   publishes its OWN endpoints in (`addresses_an_aws_endpoint`), which resolves nowhere
///   near this process; and so would a caller that came in on a host naming ONE registry,
///   which answers for that Region alone. Taking the served address WHOLE, host and port
///   together, is what keeps the reported address dialable — a `/v2` request presenting a
///   `docker login` credential is this registry's whatever host it arrived on
///   (`crate::service`'s registry claim).
pub fn announced_registry_endpoint(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> String {
    let parts = ctx.parts();
    ::service_common::data_plane_addressing::addressed_host(
        &parts.uri.to_string(),
        parts
            .headers
            .get(::http::header::HOST)
            .and_then(|value| value.to_str().ok()),
    )
    .filter(|reached| answers_registry_requests_at(reached, ctx.identity().signing_name()))
    .unwrap_or_else(|| {
        ::service_common::data_plane_addressing::emulator_endpoint_authority(ctx)
    })
}

/// Whether a `/v2` request addressed to `reached` — the `host[:port]` a caller stated — is
/// one THIS registry answers for every registry it serves, which is what makes that authority
/// reportable as the address a `docker login` is pointed at
/// ([`announced_registry_endpoint`]).
///
/// Four readings, each the tree's own:
///
/// - it has to be an ADDRESS at all
///   (`service_common::data_plane_addressing::is_host_shaped`), so nothing a caller wrote
///   that is not a `host[:port]` reaches a URL this service announces;
/// - it must not be a host AWS publishes its OWN endpoints at
///   (`addresses_an_aws_endpoint`): such a name resolves nowhere near this process or, worse,
///   at genuine AWS infrastructure, which sends the next client out of the emulated
///   environment carrying the credential it is holding;
/// - it must name no REGISTRY ([`registry_host_parts`]): such a host pins ONE account and ONE
///   Region, and a request addressed there is answered for that Region's registry
///   ([`dialled_registry_region`]) — so reporting it would point every `docker login` of this
///   caller, whichever registry it is for, at one Region's registry address. The address
///   this emulator is served at names no registry and answers for all of them, the presented
///   credential saying which (`super::registry_v2::RegistryCredential::region`), so that is
///   what such a caller is reported;
/// - it must name no OTHER service than `this_service`
///   (`service_common::data_plane_addressing::service_named_by_host`, the reading written
///   for exactly this question — "for a plane that has to tell its OWN service's endpoint
///   from another service's"): a host the front door resolves to another service routes
///   there, so no registry request addressed to it reaches this plane, while a host that
///   resolves to THIS service reaches it (`crate::service`), as does one that names no
///   service at all.
fn answers_registry_requests_at(reached: &str, this_service: &str) -> bool {
    use ::service_common::data_plane_addressing as addressing;

    if !addressing::is_host_shaped(reached)
        || addressing::addresses_an_aws_endpoint(reached)
        || registry_host_parts(reached).is_some()
    {
        return false;
    }
    addressing::service_named_by_host(reached).is_none_or(|named| named == this_service)
}

/// The Region of the registry a request to one of this registry's own DATA-PLANE endpoints
/// DIALLED: the Region named by the registry host it was addressed to, read through the one
/// reading of that host this service states ([`registry_host_parts`], held to the account
/// this registry serves by `super::registry_pull::host_region`), and `None` for an endpoint
/// that names no registry — this emulator's own socket, which serves every Region's
/// registry.
///
/// A data-plane request carries no SigV4 credential scope of its own — a registry client
/// presents the `docker login` credential as HTTP Basic authorization — so the endpoint it
/// dialled is what says which Region's registry it addresses, exactly as an image reference
/// does for an in-process pull (`super::registry_pull::parse_reference`). Where the endpoint
/// names none, the credential presented does: a `docker login` credential is obtained per
/// registry (`super::registry_v2::RegistryCredential::region`).
///
/// `authority` is the endpoint the request arrived on, host and optional port.
pub fn dialled_registry_region(authority: &str) -> Option<String> {
    super::registry_pull::host_region(authority)
}

/// `<authority>/<name>` — `Repository$repositoryUri`, the URI a client pushes the repository
/// `name` to and pulls it from: the authority that repository's registry is published at
/// followed by the repository's own name, and nothing else — no scheme, as the form AWS
/// publishes the member in carries none, and no segment between the two, as AWS's own
/// `<registry>/<repositoryName>` layout has none.
///
/// `authority` is the AUTHORITY this emulator publishes the repository's own registry at
/// (`super::registry_socket::published_registry_authority`, passed in by
/// `super::Repo::to_repository`) — that registry's own documented host, written over the zone of
/// an address this emulator answers it at and carrying that address's port. So the
/// value a client splits on the first `/` names the registry holding the repository and is
/// dialled as it stands, reaching
/// the registry that holds it
/// (`super::registry_socket::registry_region_served_at`).
///
/// The path is EXACTLY the repository name, so a client composes a tag, a digest or a
/// `/v2` path on what it was handed and the reference reads back as the repository it names
/// (`super::registry_pull::parse_reference`, which reads a reference written on a published
/// address and one written on the registry host AWS publishes alike).
pub fn repository_uri(authority: &str, name: &str) -> String {
    format!("{}/{name}", authority.trim_end_matches('/'))
}

/// The host of the Amazon ECR registry `registry_id` owns in `region`, in the spelling AWS
/// PUBLISHES: the owning account's id, the two fixed labels ([`REGISTRY_HOST_LABELS`]), the
/// Region, and the DNS suffix that Region's partition is served under
/// ([`registry_dns_suffix`]).
///
/// The registry URL format the model states, `aws_account_id.dkr.ecr.region.amazonaws.com`
/// (`AuthorizationData$proxyEndpoint`), with the partition's own suffix in place of the
/// commercial one — so a registry of any partition's Region is named the way that partition
/// publishes it. It is the inverse of the one reading of such a host
/// ([`registry_host_parts`]), so a reference written in that spelling reads back as the
/// registry it names.
///
/// It is the layout this registry SERVES a name under, over AWS's OWN zone: what this emulator
/// serves beside a published address
/// writes the same labels over the zone of an address it ANSWERS that registry at
/// (`super::registry_socket::published_registry_name`), because a name in AWS's own zone
/// resolves at genuine Amazon ECR rather than anywhere near this process.
pub fn registry_host(registry_id: &str, region: &str) -> String {
    registry_host_in_zone(registry_id, region, registry_dns_suffix(region))
}

/// `<registry id>.dkr.ecr.<region>.<zone>` — an Amazon ECR registry host in `zone`: the
/// layout AWS publishes for a registry ([`registry_host`] is its case for the zone AWS serves
/// a Region's registries in), with the zone left open because a client may have been pointed
/// at one registry host of that layout in a zone of an operator's own.
///
/// The ONE composer of such a host, so no reader of one spells its labels or their order a
/// second way, and the one reading of such a host ([`registry_host_parts`]) reads either
/// back.
pub fn registry_host_in_zone(registry_id: &str, region: &str, zone: &str) -> String {
    let [dkr, ecr] = REGISTRY_HOST_LABELS;
    format!("{registry_id}.{dkr}.{ecr}.{region}.{zone}")
}

/// The two fixed labels every Amazon ECR registry host carries between the owning account's
/// id and the registry's Region, as the registry URL format
/// `AuthorizationData$proxyEndpoint` documents spells them
/// (`https://aws_account_id.dkr.ecr.region.amazonaws.com`).
///
/// The one reading of such a host ([`registry_host_parts`]) is written on them, so a
/// reference a client wrote in AWS's spelling parses back as a reference to the registry it
/// names.
pub const REGISTRY_HOST_LABELS: [&str; 2] = ["dkr", "ecr"];

/// What a registry host NAMES, read off an authority ([`registry_host_parts`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegistryHostParts<'host> {
    /// The account whose registry the host names — its first label, a 12-digit account id.
    pub registry_id: &'host str,
    /// The Region that registry serves.
    pub region: &'host str,
    /// The zone the registry is served in: AWS's own partition suffix for the host AWS
    /// publishes, and a zone of its own for a host an operator points a client at.
    pub zone: &'host str,
}

/// `<registry id>.dkr.ecr.<region>` — a registry's own IDENTITY written as ONE PATH SEGMENT,
/// which is a spelling a client that composed a reference BY HAND may have written ahead of the
/// repository's own name ([`registry_qualified_path`] reads it back).
///
/// The labels are the registry URL format `AuthorizationData$proxyEndpoint` documents
/// (`https://aws_account_id.dkr.ecr.region.amazonaws.com`) — the owning account's registry id,
/// the fixed `dkr` and `ecr` labels ([`REGISTRY_HOST_LABELS`]) and the registry's Region, in
/// that order — with no zone after the Region, because nothing is resolved at a path segment.
///
/// It is NOT the AUTHORITY this service publishes: a published URI is the registry's own host
/// over an address this emulator answers it at, followed by exactly the repository's own name
/// ([`repository_uri`]), which is AWS's own layout. This is the composer the one reading of such
/// a segment is written against ([`registry_namespace_parts`]), so a reference a client wrote in
/// either spelling resolves in the registry its labels name
/// (`super::registry_pull::parse_registry_reference`).
pub fn registry_namespace(registry_id: &str, region: &str) -> String {
    let [dkr, ecr] = REGISTRY_HOST_LABELS;
    format!("{registry_id}.{dkr}.{ecr}.{region}")
}

/// What a registry-identity path segment NAMES, read off it ([`registry_namespace_parts`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegistryNamespace<'segment> {
    /// The account whose registry the segment names — its first label, a 12-digit account id.
    pub registry_id: &'segment str,
    /// The Region that registry serves.
    pub region: &'segment str,
}

/// The account and the Region the registry-identity segment `segment` names, and `None` for
/// every segment of another shape — a repository's own first name component among them.
///
/// The ONE reading of such a segment: the account label, the two fixed labels
/// ([`REGISTRY_HOST_LABELS`]) and the Region label, as [`registry_namespace`] writes them.
/// A segment carrying a ZONE after the Region is the registry host AWS publishes written as a
/// path segment, which a client that composed its reference by hand may have written, so it is
/// read back by the one reading of that layout ([`registry_host_parts`]) and names the same
/// registry; nothing deeper than a zone is a registry's identity at all.
///
/// The fixed labels are compared without regard to case, as every reading of a registry's
/// labels in this service is; the Region is reported as written, and a caller keying state by
/// it lower-cases it the way `super::registry_pull::host_region` does.
pub fn registry_namespace_parts(segment: &str) -> Option<RegistryNamespace<'_>> {
    if let Some(parts) = registry_host_parts(segment) {
        return Some(RegistryNamespace {
            registry_id: parts.registry_id,
            region: parts.region,
        });
    }
    let mut labels = segment.split('.');
    let registry_id = labels
        .next()
        .filter(|label| ::service_common::arn::is_account_id(label))?;
    for fixed in REGISTRY_HOST_LABELS {
        if !labels
            .next()
            .is_some_and(|label| label.eq_ignore_ascii_case(fixed))
        {
            return None;
        }
    }
    let region = labels.next().filter(|region| !region.is_empty())?;
    labels.next().is_none().then_some(RegistryNamespace {
        registry_id,
        region,
    })
}

/// The registry a repository PATH a client wrote names and the repository's own name inside it,
/// and `None` for a path naming no registry at all — which is every path whose first component
/// is a repository name component, the shape of the path this service PUBLISHES
/// ([`repository_uri`]).
///
/// The reading for a reference a client composed BY HAND with the registry's own labels ahead of
/// the repository (the inverse of [`registry_namespace`]): what it sends after the address it
/// dialled is `<registry identity>/<repository name>`, so this is the reading that says WHICH
/// registry such a request addresses and WHICH repository of it — the question the host answers
/// for a reference written on the registry host AWS publishes ([`registry_host_parts`]) and the
/// address answers for one written on what this service published
/// (`super::registry_socket::registry_region_served_at`).
pub fn registry_qualified_path(path: &str) -> Option<(RegistryNamespace<'_>, &str)> {
    let (segment, repository) = path.split_once('/')?;
    let namespace = registry_namespace_parts(segment)?;
    (!repository.is_empty()).then_some((namespace, repository))
}

/// Whether `authority` is an ADDRESS this emulator answers on, which is what the authority of
/// a published value is: the interface the core binds its listeners on, however it is spelled.
///
/// The reading that says a reference was composed on something this registry PUBLISHED
/// ([`repository_uri`]) rather than written on a registry of somebody else's: the
/// labels in the PATH of a reference into another registry name what THAT registry holds, so
/// they are read as this registry's only when the address ahead of them is one of this
/// emulator's (`super::registry_pull::parse_registry_reference`).
///
/// Two spellings answer here, and both are addresses rather than names a client would have to
/// resolve through somebody else's zone: the loopback interface the core binds by default,
/// including the names RFC 6761 reserves under it
/// (`service_common::data_plane_addressing::names_the_loopback_interface`), and an IP ADDRESS
/// LITERAL, which is what the core reports for a listener bound on any other interface of this
/// machine. A DNS NAME outside the loopback zone is some other party's to serve, so it is not
/// admitted: a host this emulator is operated under is recognised by the address the core
/// recorded for the socket instead (`super::registry_socket::published_registry_authorities`,
/// which a service holding the engine reads).
pub fn addresses_this_emulator(authority: &str) -> bool {
    use ::service_common::data_plane_addressing as addressing;

    if addressing::names_the_loopback_interface(authority) {
        return true;
    }
    addressing::host_only(authority)
        .trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<::std::net::IpAddr>()
        .is_ok()
}

/// The account, the Region and the zone the registry host `authority` names, and `None` for
/// every authority of another shape.
///
/// The ONE reading of a registry host's layout: what makes a host a registry's is the account
/// label, the two fixed labels ([`REGISTRY_HOST_LABELS`]) and the Region label — the zone
/// that follows is wherever the registry is SERVED, AWS's own partition suffix for the host
/// AWS publishes and a zone of its own for a host an operator points a client at, so every
/// spelling of one registry reads back as that registry. A pull asks which Region and
/// account the reference it carries addresses
/// (`super::registry_pull::parse_registry_reference`) and the data plane which Region the
/// client dialled ([`dialled_registry_region`]), so neither walks the labels itself.
///
/// A zone AWS publishes its OWN endpoints in, other than the Region's own partition suffix,
/// names no registry: AWS serves a Region's registries only under that suffix
/// ([`registry_dns_suffix`]), so `<account>.dkr.ecr.<a commercial Region>.amazonaws.com.cn`
/// and a deeper name in such a zone ([`names_an_aws_endpoint_zone`]) are hosts nothing
/// answers on. Every other zone is one a client may have been pointed at — the loopback zone,
/// or the name an operator serves this emulator at — which no static list can enumerate.
///
/// Any userinfo and `:port` belong to the address rather than to the name and are removed
/// first; the fixed labels are compared without regard to case, as a host is.
///
/// What this does NOT answer is whether a URL names Amazon ECR as the PUBLIC registry a pull
/// through cache rule can mirror: that is the host AWS publishes, its own partition's suffix
/// included (`super::ecr_registry_host_parts`).
pub fn registry_host_parts(authority: &str) -> Option<RegistryHostParts<'_>> {
    let host = ::service_common::data_plane_addressing::host_only(authority);
    // The zone is the remainder: it carries labels of its own (`amazonaws.com` has two), so
    // only the labels ahead of it are split off.
    let mut labels = host.splitn(5, '.');
    // The account label is read by the tree's own reading of an account id
    // (`service_common::arn::is_account_id`, "for a member that carries an account id on its
    // own — … a registry or owner id"), so this reading and every other reader of one cannot
    // disagree.
    let registry_id = labels
        .next()
        .filter(|label| ::service_common::arn::is_account_id(label))?;
    for fixed in REGISTRY_HOST_LABELS {
        if !labels
            .next()
            .is_some_and(|label| label.eq_ignore_ascii_case(fixed))
        {
            return None;
        }
    }
    let region = labels.next().filter(|region| !region.is_empty())?;
    let zone = labels.next().filter(|zone| !zone.is_empty())?;
    let serves_the_region = zone.eq_ignore_ascii_case(registry_dns_suffix(region))
        || !names_an_aws_endpoint_zone(zone);
    serves_the_region.then_some(RegistryHostParts {
        registry_id,
        region,
        zone,
    })
}

/// Whether `zone` is one AWS publishes its OWN endpoints in: a DNS suffix a partition
/// declares ([`COMMERCIAL_DNS_SUFFIX`], [`PARTITION_DNS_SUFFIXES`]), or a deeper name inside
/// one (`service_common::data_plane_addressing::addresses_an_aws_endpoint`, which reads the
/// same suffixes with a label in front of them).
fn names_an_aws_endpoint_zone(zone: &str) -> bool {
    ::std::iter::once(COMMERCIAL_DNS_SUFFIX)
        .chain(PARTITION_DNS_SUFFIXES.iter().map(|(_, suffix)| *suffix))
        .any(|suffix| zone.eq_ignore_ascii_case(suffix))
        || ::service_common::data_plane_addressing::addresses_an_aws_endpoint(zone)
}

/// The DNS suffix the registries of `region`'s partition are served under: the `dnsSuffix`
/// that partition publishes in the AWS SDK partition metadata, which every regional
/// endpoint of the partition is built from.
///
/// A Region outside [`PARTITION_DNS_SUFFIXES`] is of the commercial partition, whose suffix
/// is the one the registry URL format above spells out.
pub fn registry_dns_suffix(region: &str) -> &'static str {
    PARTITION_DNS_SUFFIXES
        .iter()
        .find(|(prefix, _)| region.starts_with(prefix))
        .map_or(COMMERCIAL_DNS_SUFFIX, |(_, suffix)| *suffix)
}

/// The DNS suffix of the commercial partition, which the registry URL format
/// `AuthorizationData$proxyEndpoint` documents is written with.
pub const COMMERCIAL_DNS_SUFFIX: &str = "amazonaws.com";

/// The Region prefix of each partition whose endpoints are NOT under
/// [`COMMERCIAL_DNS_SUFFIX`], with the `dnsSuffix` that partition publishes in the AWS SDK
/// partition metadata (`endpoints.json`): `aws-cn` `amazonaws.com.cn`, `aws-eusc`
/// `amazonaws.eu`, `aws-iso` `c2s.ic.gov`, `aws-iso-b` `sc2s.sgov.gov`, `aws-iso-e`
/// `cloud.adc-e.uk`, `aws-iso-f` `csp.hci.ic.gov` — the same suffix set the core's own
/// reading of a partition host carries (`smithy_server_runtime::virtual_host`). GovCloud
/// (`us-gov-`) publishes `amazonaws.com`, so it needs no entry.
///
/// Every prefix ends in a hyphen, so `us-iso-` cannot swallow `us-isob-` and the order of
/// the entries carries no meaning.
pub const PARTITION_DNS_SUFFIXES: [(&str, &str); 6] = [
    ("cn-", "amazonaws.com.cn"),
    ("eusc-", "amazonaws.eu"),
    ("us-iso-", "c2s.ic.gov"),
    ("us-isob-", "sc2s.sgov.gov"),
    ("us-isof-", "csp.hci.ic.gov"),
    ("eu-isoe-", "cloud.adc-e.uk"),
];

/// `https://<registry>` — the registry URL a `docker login` is pointed at: the registry the
/// token was issued for, behind a scheme.
///
/// `AuthorizationData$proxyEndpoint` states the shape — "The registry URL to use for this
/// authorization token in a `docker login` command. The Amazon ECR registry URL format is
/// `https://aws_account_id.dkr.ecr.region.amazonaws.com`" — a scheme followed by the REGISTRY,
/// which is why `registry` is the AUTHORITY that registry is PUBLISHED at
/// (`super::registry_socket::published_registry_authority`), the very authority
/// `Repository$repositoryUri` carries ahead of the repository's own name: a `docker login`
/// here authenticates against the registry those URIs name, and a push that follows goes to
/// the same address.
///
/// It carries the registry's own documented labels over an ADDRESS this emulator answers that
/// registry's registry API at, and never a name in a zone AWS serves its own registries in, where
/// a name resolves at genuine Amazon ECR instead ([`registry_host`]): the holder of a published
/// URL reads the registry id and the Region off those labels and DIALS the host, which a resolver
/// answers with the interface the core binds its listeners on — RFC 6761 reserves `localhost` and
/// every name under it for that interface. The socket's
/// own bare address is SERVED beside it
/// (`super::registry_socket::RegistrySocket::address`,
/// `super::registry_socket::addresses_a_published_registry`), for a client holding it instead.
///
/// The credential the URL was issued with is honoured whichever spelling of that registry a
/// client then addresses, because this registry's `/v2` plane claims a request whatever host
/// it arrived on (`crate::service::registry_v2`), and the registry a request is answered for
/// is read off the address it arrived at — a registry host this service publishes or AWS does
/// ([`dialled_registry_region`]), one registry's own socket
/// (`super::ComAmazonawsEcrAmazonec2containerregistryV20150921State::region_served_at`) — or,
/// for an address serving every registry, off the credential presented.
pub fn registry_login_url(registry: &str) -> String {
    format!("https://{registry}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The account every registry of this emulator belongs to, which is the first label of
    /// the host AWS publishes for a registry.
    fn registry_id() -> String {
        ::engine::emulator_account_id().to_string()
    }

    #[test]
    fn a_repository_uri_is_its_registrys_name_followed_by_the_repository_name() {
        // RULE: a repository's URI is the authority its registry is PUBLISHED at, exactly as
        // that authority was reported, followed by `/` and exactly the repository's own name —
        // so a client splits the value on the first `/`, reads which registry the labels name
        // and asks it for the name the path carries. The rows cross the authorities a registry
        // of this account is named by (the form this service publishes — the registry's own
        // labels over the loopback zone and the port of the socket serving it — the same labels
        // with no port, over an operator's own zone, another Region, another partition's Region,
        // and one written with a trailing `/`) with the repository-name forms `RepositoryName`'s
        // pattern admits, namespaced names among them.
        let registry_id = registry_id();
        let loopback = ::service_common::data_plane_addressing::LOOPBACK_ZONE;
        let in_loopback_zone = registry_host_in_zone(&registry_id, "us-east-1", loopback);
        let over_a_socket = format!("{in_loopback_zone}:38189");
        let in_operator_zone =
            registry_host_in_zone(&registry_id, "us-east-1", "emulator.internal");
        let another_region = registry_host_in_zone(&registry_id, "eu-west-1", loopback);
        let another_partition = registry_host_in_zone(&registry_id, "cn-north-1", loopback);
        let authorities = [
            ("over the socket serving it", over_a_socket.clone(), over_a_socket),
            ("the loopback zone", in_loopback_zone.clone(), in_loopback_zone.clone()),
            ("an operator's own zone", in_operator_zone.clone(), in_operator_zone),
            ("another Region", another_region.clone(), another_region),
            ("another partition's Region", another_partition.clone(), another_partition),
            (
                "a name written with a trailing slash",
                format!("{in_loopback_zone}/"),
                in_loopback_zone.clone(),
            ),
        ];
        let names = ["ab", "app", "team/app", "a.b_c--d", "project-a/nginx-web-app"];
        for (case, reported, authority) in authorities {
            for name in names {
                let case = format!("{case} ({reported}), repository {name}");
                let uri = repository_uri(&reported, name);
                assert_eq!(
                    uri,
                    format!("{authority}/{name}"),
                    "case {case:?}: expected the registry's authority and the repository's \
                     name, got {uri:?}"
                );
                // What a container client reads off the value: the authority it resolves, and
                // the repository name it asks that registry for.
                let (split, path) = uri.split_once('/').unwrap_or_else(|| {
                    panic!("case {case:?}: expected an authority and a path in {uri:?}")
                });
                assert_eq!(
                    (split, path),
                    (authority.as_str(), name),
                    "case {case:?}: expected {authority:?} to be addressed for {name:?}, got \
                     {uri:?}"
                );
                // The authority a client reads names this account's registry in its Region, and
                // never sits in a zone AWS serves its own registries in.
                let parts = registry_host_parts(split).unwrap_or_else(|| {
                    panic!("case {case:?}: expected {split:?} to name a registry")
                });
                assert_eq!(
                    parts.registry_id, registry_id,
                    "case {case:?}: expected this account's registry id in {split:?}"
                );
                assert!(
                    ::service_common::data_plane_addressing::is_host_shaped(split)
                        && !::service_common::data_plane_addressing::addresses_an_aws_endpoint(
                            split
                        ),
                    "case {case:?}: expected an authority this emulator answers at, got \
                     {split:?}"
                );
            }
        }
    }

    #[test]
    fn an_address_of_this_emulator_names_no_registry_while_awss_own_host_reads_back() {
        // RULE: the one reading of a registry host reads the host AWS publishes back as the
        // registry its labels name, and reads no registry out of a bare ADDRESS — which is what
        // makes the Region such a request addresses come from the address it arrived at
        // (`region_served_at`) or from the credential it presents. The rows span the bare
        // address forms a socket of this emulator is bound at, and the AWS-published hosts of
        // Regions of several partitions.
        let addresses = [
            "127.0.0.1:38189",
            "127.0.0.1",
            "localhost:39355",
            "[::1]:38190",
            "10.4.1.9:8443",
        ];
        for address in addresses {
            assert!(
                registry_host_parts(address).is_none()
                    && dialled_registry_region(address).is_none(),
                "case {address:?}: an address of this emulator names no registry by its labels"
            );
        }
        let registry_id = registry_id();
        for region in ["us-east-1", "eu-west-1", "cn-north-1", "us-iso-east-1"] {
            let host = registry_host(&registry_id, region);
            let parts = registry_host_parts(&host).unwrap_or_else(|| {
                panic!("case {region:?}: expected {host:?} to read back as a registry host")
            });
            assert_eq!(
                (parts.registry_id, parts.region, parts.zone),
                (registry_id.as_str(), region, registry_dns_suffix(region)),
                "case {region:?}: expected the account, the Region and the partition suffix to \
                 read back off {host:?}"
            );
        }
    }

    #[test]
    fn a_published_uri_is_an_address_followed_by_the_repository_name_alone() {
        // RULE: a URI is composed as the AUTHORITY handed in, then `/`, then EXACTLY the
        // repository's own name — AWS's own
        // `<registry>/<repositoryName>` layout, with nothing written between the two — while a
        // path a client composed BY HAND with the registry's own labels ahead of the name still
        // reads back as that registry's. The rows span the BARE address forms a core listener is
        // bound at (an IPv4 literal, a bracketed IPv6 one, a name with and without a port,
        // one written with a trailing slash) crossed with Regions of several partitions; what a
        // registry PUBLISHES writes its own labels over such an address
        // (`super::registry_socket::published_registry_name`), which the row above holds.
        let registry_id = registry_id();
        let addresses = [
            ("an IPv4 socket", "127.0.0.1:38189", "127.0.0.1:38189"),
            ("a bracketed IPv6 socket", "[::1]:38190", "[::1]:38190"),
            ("a name with a port", "localhost:39355", "localhost:39355"),
            ("a name with no port", "emulator.internal", "emulator.internal"),
            (
                "an address written with a trailing slash",
                "127.0.0.1:38189/",
                "127.0.0.1:38189",
            ),
        ];
        for (case, authority, dialled) in addresses {
            for region in ["us-east-1", "eu-west-1", "cn-north-1", "us-iso-east-1"] {
                let case = format!("{case} ({authority}), {region}");
                for name in ["ab", "app", "team/app", "org/team/app", "a.b_c--d"] {
                    let case = format!("{case}, repository {name}");
                    let uri = repository_uri(authority, name);
                    assert_eq!(
                        uri,
                        format!("{dialled}/{name}"),
                        "case {case:?}: expected the address and the repository's own name, got \
                         {uri:?}"
                    );
                    // What a client splits off a published URI: the address it dials, then the
                    // repository it asks that registry for — and nothing in between, so the path
                    // names no registry of its own.
                    let (split, path) = uri.split_once('/').unwrap_or_else(|| {
                        panic!("case {case:?}: expected an authority and a path in {uri:?}")
                    });
                    assert_eq!(
                        (split, path),
                        (dialled, name),
                        "case {case:?}: expected {dialled:?} to be asked for {name:?}, got \
                         {uri:?}"
                    );
                    assert!(
                        registry_host_parts(split).is_none()
                            && registry_qualified_path(path).is_none(),
                        "case {case:?}: a bare address names its registry by the address it \
                         carries, not by a label, got {uri:?}"
                    );
                    // A path a client wrote the registry's own labels into ahead of the name is
                    // the other spelling, and it reads back as that registry's.
                    let qualified =
                        format!("{}/{name}", registry_namespace(&registry_id, region));
                    let (namespace, repository) = registry_qualified_path(&qualified)
                        .unwrap_or_else(|| {
                            panic!("case {case:?}: expected {qualified:?} to name the registry")
                        });
                    assert_eq!(
                        (namespace.registry_id, namespace.region, repository),
                        (registry_id.as_str(), region, name),
                        "case {case:?}: expected the account, the Region and the repository to \
                         read back off {qualified:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_login_url_is_the_address_this_emulator_answers_its_registry_at() {
        // RULE: the registry URL a `docker login` is pointed at
        // (`AuthorizationData$proxyEndpoint`, "The registry URL to use for this authorization
        // token in a `docker login` command") is `https://` followed by the AUTHORITY the
        // registry the token was issued for is PUBLISHED at, as it stands — the same authority
        // `Repository$repositoryUri` carries ahead of the repository's own name — because the
        // holder of the value READS the registry off its labels and DIALS its host. The rows
        // cross the authorities this emulator publishes a registry at (its own name over the
        // socket forms the core binds, over an address carrying no port, and over the loopback
        // zone itself) with Regions of several partitions, none of them a recorded one.
        let registry_id = registry_id();
        let addresses = [
            ("an IPv4 loopback socket", "127.0.0.1:38189"),
            ("an IPv6 loopback socket", "[::1]:38190"),
            ("the loopback name with a port", "localhost:39355"),
            ("an address carrying no port", "127.0.0.1"),
        ];
        for (case, served_at) in addresses {
            for region in ["us-east-1", "eu-west-1", "cn-north-1", "us-iso-east-1"] {
                let case = format!("{case} ({served_at}), {region}");
                // What that registry is published at: its own documented labels over the zone of
                // the address this emulator answers it at, which is what the login URL carries.
                let authority = super::super::published_registry_name(served_at, region);
                let url = registry_login_url(&authority);
                let named = url.strip_prefix("https://").unwrap_or_else(|| {
                    panic!("case {case:?}: expected a scheme ahead of the registry, got {url:?}")
                });
                assert_eq!(
                    named, authority,
                    "case {case:?}: expected the published authority itself behind the scheme, \
                     got {url:?}"
                );
                assert!(
                    !named.contains('/'),
                    "case {case:?}: expected a bare registry a client dials as given, got {url:?}"
                );
                // It NAMES the registry the token was issued for: the owning account's id, the
                // fixed labels and that registry's Region, which is what a client reads off it.
                let host = ::service_common::data_plane_addressing::host_only(named);
                let parts = registry_host_parts(host).unwrap_or_else(|| {
                    panic!(
                        "case {case:?}: expected the registry the token was issued for to be \
                         named by {url:?}"
                    )
                });
                assert_eq!(
                    (parts.registry_id, parts.region),
                    (registry_id.as_str(), region),
                    "case {case:?}: expected {url:?} to name this account's registry in {region:?}"
                );
                // The zone is never one AWS publishes its own endpoints in — a name there
                // resolves at genuine Amazon ECR.
                assert!(
                    !host.ends_with(registry_dns_suffix(region))
                        && !::service_common::data_plane_addressing::addresses_an_aws_endpoint(
                            host,
                        ),
                    "case {case:?}: expected an address this emulator serves, got {url:?}"
                );
            }
        }
    }

    #[test]
    fn a_registry_identity_segment_reads_back_with_a_zone_or_without_one() {
        // RULE: the one reading of a registry-identity segment takes the account label, the two
        // fixed labels and the Region, with a zone after them or none at all, and takes nothing
        // else — so a reference composed on a published URI and one a client wrote by hand in
        // AWS's own spelling name the same registry, while a repository's own first name
        // component names no registry. The rows span both spellings, the case a host is written
        // in, and the segments that name no registry at all.
        let registry_id = registry_id();
        let named: &[(&str, String, &str, &str)] = &[
            (
                "the identity a published URI carries",
                registry_namespace(&registry_id, "eu-west-1"),
                registry_id.as_str(),
                "eu-west-1",
            ),
            (
                "the registry host AWS publishes",
                registry_host(&registry_id, "us-east-1"),
                registry_id.as_str(),
                "us-east-1",
            ),
            (
                "another partition's registry host",
                registry_host(&registry_id, "cn-north-1"),
                registry_id.as_str(),
                "cn-north-1",
            ),
            (
                "the fixed labels in another case",
                registry_namespace(&registry_id, "ap-south-1").to_uppercase(),
                registry_id.as_str(),
                "AP-SOUTH-1",
            ),
            (
                "a registry host in a zone of an operator's own",
                registry_host_in_zone(&registry_id, "us-west-2", "emulator.internal"),
                registry_id.as_str(),
                "us-west-2",
            ),
        ];
        for (case, segment, account, region) in named {
            let parts = registry_namespace_parts(segment).unwrap_or_else(|| {
                panic!("case {case:?}: expected {segment:?} to name a registry")
            });
            assert_eq!(
                (parts.registry_id, parts.region),
                (*account, *region),
                "case {case:?}: expected the account and the Region of {segment:?}"
            );
        }
        // Segments that name NO registry: a repository name component, an account label that is
        // no account id, the fixed labels missing or in the wrong order, and nothing at all.
        let unnamed = [
            "app",
            "team",
            "docker",
            "a.b_c--d",
            "00000000000.dkr.ecr.us-east-1",
            "000000000000.ecr.dkr.us-east-1",
            "000000000000.dkr.us-east-1",
            "000000000000.dkr.ecr.",
            "",
        ];
        for segment in unnamed {
            assert!(
                registry_namespace_parts(segment).is_none(),
                "case {segment:?}: expected a segment naming no registry"
            );
        }
        // A PATH names a registry only when its first segment does, and only when a repository
        // name follows it.
        let paths: &[(&str, String, bool)] = &[
            (
                "a registry identity and a repository",
                format!("{}/app", registry_namespace(&registry_id, "eu-west-1")),
                true,
            ),
            (
                "a registry identity and a namespaced repository",
                format!("{}/team/app", registry_namespace(&registry_id, "eu-west-1")),
                true,
            ),
            (
                "a registry identity and nothing else",
                registry_namespace(&registry_id, "eu-west-1"),
                false,
            ),
            (
                "a registry identity and an empty repository",
                format!("{}/", registry_namespace(&registry_id, "eu-west-1")),
                false,
            ),
            ("a repository name of its own", "team/app".to_string(), false),
            ("one name", "app".to_string(), false),
        ];
        for (case, path, names_a_registry) in paths {
            assert_eq!(
                registry_qualified_path(path).is_some(),
                *names_a_registry,
                "case {case:?}: expected {path:?} to name a registry: {names_a_registry}"
            );
        }
    }
}
