// SPDX-License-Identifier: CC0-1.0

//! The ONE reading of how a client ADDRESSES an emulated service's DATA plane, for every
//! service that serves one.
//!
//! A data plane is reached at a host the OWNING RESOURCE names, not at the service's
//! endpoint: a load balancer's `DNSName`, a REST API's
//! `{api-id}.execute-api.{region}.amazonaws.com`, a distribution's domain name. The first
//! label of such a host names no service, so the emulator's front door can resolve no
//! target service from the request and answers `404 UnknownService` — for an address the
//! service itself told the caller to use. Each plane therefore claims its own traffic in
//! `Service::can_handle`, and a client on the machine this emulator runs on, which resolves
//! none of those hosts, reaches the emulator's own endpoint and carries in the PATH what it
//! cannot carry in the host.
//!
//! What every one of them needs to read that addressing is the same, and is here so the
//! planes cannot drift on which requests they claim: the reserved path segment that names a
//! plane ([`EMULATOR_PATH_NAMESPACE`]), the first path segment and the rest
//! ([`first_segment`]), the authority a request ADDRESSED ([`addressed_authority`]), the host
//! without its userinfo or port ([`host_only`]), the port a
//! client addressed ([`addressed_port`]), whether a host names a SERVICE at all
//! ([`names_a_service`]) — which is what separates the emulator's own endpoint from
//! another service's — whether a host is one AWS itself publishes an endpoint at
//! ([`addresses_an_aws_endpoint`]), which is what separates an endpoint of AWS's from an
//! ordinary hostname an operator points a client at, and the address of the endpoint this
//! emulator answers on, which is what a DISCOVERY operation publishes for a plane served at
//! the front door ([`emulator_endpoint_authority`]), or the one a service ANNOUNCES to a
//! caller that resolves AWS's own hosts ([`served_endpoint_authority`]) — and, for a request
//! that reached this process through a front end rather than from the client directly, the
//! address that front end states the client dialled ([`forwarded_emulator_endpoint`],
//! [`forwarded_scheme`]), which is the only statement of it that survives the hop, and for a
//! client that resolves one of AWS's own hostnames onto this deployment, the PORT of this
//! emulator's front door it dialled that host at ([`dialled_emulator_port`]).
//!
//! Services still carrying their own copy of these: this module postdates them, and
//! `grep -rln 'EMULATOR_PATH_NAMESPACE' services/*/src` lists them (today the API Gateway,
//! API Gateway V2 and CloudFront planes). Those copies are to be MIGRATED onto this module;
//! they are left in place only because a change does not own those services' issues.
//! Nothing new inlines the rule again — call this module.

/// The reserved path segment that names a DATA plane on the one endpoint this emulator
/// serves its whole surface at, ahead of the segment naming WHICH plane:
/// `/_aws/{plane}/{resource}/{path}`.
///
/// It begins with `_`, which no modelled path segment of any service does, so the prefix
/// collides with no control-plane route however a resource is named — and a path under it
/// that names ANOTHER plane is that plane's, never this one's.
pub const EMULATOR_PATH_NAMESPACE: &str = "_aws";

/// The first path segment and the path that follows it, with the leading `/` kept on the
/// remainder so it stays a path (`/a/b` -> `("a", "/b")`, `/a` -> `("a", "/")`).
///
/// `None` for a path that is not absolute, which is no addressing at all.
#[must_use]
pub fn first_segment(path: &str) -> Option<(&str, &str)> {
    let trimmed = path.strip_prefix('/')?;
    match trimmed.find('/') {
        Some(end) => Some((&trimmed[..end], &trimmed[end..])),
        None => Some((trimmed, "/")),
    }
}

/// A host with any userinfo and `:port` removed, which is the name a resource publishes.
/// An IPv6 literal keeps its brackets, which is where its own colons live.
#[must_use]
pub fn host_only(host: &str) -> &str {
    let without_userinfo = host.rsplit('@').next().unwrap_or(host);
    if let Some(end) = without_userinfo.find(']') {
        return &without_userinfo[..=end];
    }
    without_userinfo
        .split(':')
        .next()
        .unwrap_or(without_userinfo)
}

/// The port a host names, when it names one: the port the client addressed, which is what
/// decides which of a resource's listeners or stages the request reached.
#[must_use]
pub fn addressed_port(host: Option<&str>) -> Option<i32> {
    let authority = host?.rsplit('@').next()?;
    let after_host = match authority.find(']') {
        Some(end) => &authority[end + 1..],
        None => authority,
    };
    after_host.rsplit_once(':')?.1.parse::<i32>().ok()
}

/// The host a request NAMED, as an owned value: the `Host` header it carries, and the
/// authority of an absolute-form request target for a request that carries its endpoint
/// there (HTTP/2, or an SDK-built request) and no header.
///
/// The host the CLIENT STATED, which is the subject of everything a service REPORTS about
/// where a request arrived — the endpoint a URL it announces has to lead back to
/// ([`reached_endpoint_host`], [`reached_emulator_endpoint`]), and the host a signature was
/// computed over. WHICH RESOURCE a request addresses is the other question, and
/// [`addressed_authority`] is the reading for it: the two differ only for a request another
/// service RELAYED, where the target names the next hop and the header names the host that
/// relay's own client addressed.
///
/// Both parts of the request are passed in rather than a whole request, because the
/// framework hands `Service::can_handle` the request's PARTS and the other seams a
/// runtime-API request: each has these two things and no common type.
///
/// `None` when the request names no host at all, which addresses nothing.
#[must_use]
pub fn addressed_host(uri: &str, host_header: Option<&str>) -> Option<String> {
    addressed_host_of(absolute_form_authority(uri), host_header).map(str::to_string)
}

/// [`addressed_host`] over an ALREADY PARSED request target, borrowed from the request it was
/// read off: the same rule, for a caller holding the request's parts (whose `uri` is an
/// [`::http::Uri`] rather than a string) or one that needs the host without copying it.
///
/// The companion of [`addressed_authority_of`] for the OTHER question — the host the client
/// STATED rather than the authority the request was sent to — so the two readings a plane
/// takes of one request come from this one module and cannot drift apart.
///
/// `None` when the request names no host at all, which states nothing.
#[must_use]
pub fn addressed_host_of<'a>(
    uri_authority: Option<&'a str>,
    host_header: Option<&'a str>,
) -> Option<&'a str> {
    host_header
        .filter(|host| !host.is_empty())
        .or_else(|| uri_authority.filter(|authority| !authority.is_empty()))
}

/// The authority a request was SENT TO, borrowed from the request it was read off: the
/// authority of an ABSOLUTE-FORM request target when the request carries one, and the `Host`
/// header otherwise.
///
/// The reading a plane resolves ITS OWN RESOURCE from — which load balancer, api,
/// distribution or domain a request addresses — as opposed to the host the client stated
/// ([`addressed_host`]). Which of the two names the server the request was sent to is
/// RFC 9112's rule rather than a preference: a request target in absolute form carries the
/// authority of the server it addresses, and "when an origin server receives a request with
/// an absolute-form of request-target, the server MUST ignore the received Host header field
/// (if any) and instead use the host information of the request-target" (RFC 9112 section
/// 3.2.2). A request a service RELAYS is where the two differ — the relay addresses the next
/// hop in the request target and passes the client's own `Host` along for the server at that
/// hop to read — so a plane resolving its resource from the header alone would resolve the
/// host the relay's own client addressed instead of the one the request was sent to. A
/// request a client sent on the wire carries an origin-form target and no authority at all,
/// which is the `Host` header's case.
///
/// `None` when the request names no host at all, which addresses nothing.
#[must_use]
pub fn addressed_authority<'a>(uri: &'a str, host_header: Option<&'a str>) -> Option<&'a str> {
    addressed_authority_of(absolute_form_authority(uri), host_header)
}

/// The authority of an ABSOLUTE-FORM request target, or `None` for a target that is not one.
///
/// A target is in absolute form only when it BEGINS with a scheme — RFC 3986's
/// `ALPHA *( ALPHA / DIGIT / "+" / "-" / "." )` — followed by `://`. So an origin-form target
/// whose path or query carries `://` of its own (a callback or redirect parameter is the
/// ordinary case) names no authority at all, and the request's `Host` is what it addressed:
/// a value a caller wrote inside its own path cannot become the host a plane resolves.
pub(crate) fn absolute_form_authority(uri: &str) -> Option<&str> {
    absolute_form_authority_and_rest(uri)
        .map(|(authority, _rest)| authority)
        .filter(|authority| !authority.is_empty())
}

/// [`absolute_form_authority`] with what FOLLOWS the authority in the target — its path, query
/// and fragment, empty for a target that states none — beside it.
///
/// The ONE statement of what an absolute-form target is, so the host a target addressed and
/// the PATH a routing seam reads off it ([`crate::uri_path`], the other caller) cannot come to
/// disagree about which `://` delimits an authority. An authority the target states as EMPTY
/// (`https:///path`) is one here and none to [`absolute_form_authority`], which answers the
/// host a request addressed: such a target names no host, and still states its path.
pub(crate) fn absolute_form_authority_and_rest(uri: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = uri.split_once("://")?;
    let mut characters = scheme.chars();
    let names_a_scheme = characters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && characters.all(|next| next.is_ascii_alphanumeric() || matches!(next, '+' | '-' | '.'));
    if !names_a_scheme {
        return None;
    }
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    Some(rest.split_at(authority_end))
}

/// [`addressed_authority`] over an ALREADY PARSED request target, for a caller holding the
/// request's parts (whose `uri` is an [`::http::Uri`] rather than a string): the same rule,
/// so the two shapes a plane reads a request in cannot disagree about which host it
/// addressed.
#[must_use]
pub fn addressed_authority_of<'a>(
    uri_authority: Option<&'a str>,
    host_header: Option<&'a str>,
) -> Option<&'a str> {
    uri_authority
        .filter(|authority| !authority.is_empty())
        .or_else(|| host_header.filter(|host| !host.is_empty()))
}

/// The endpoint host a request REACHED this emulator on, as a URL the service hands
/// back has to name: the host the request addressed when it is shaped like one, and the
/// service's published endpoint for `region` otherwise.
///
/// A URL an operation announces — an upload destination, a published document, a site —
/// has to resolve back to where the caller is already talking, or it names a host this
/// emulator does not serve. Only a value SHAPED like a host is taken ([`is_host_shaped`]),
/// so a caller cannot get an arbitrary string of its own into a URL a service reports.
///
/// Services still carrying their own copy of this reading, to be MIGRATED onto it (they
/// predate this function):
/// `services/service-com-amazonaws-wisdom-wisdomservice/src/state.rs` and
/// `services/service-com-amazonaws-qconnect-wisdomservice/src/state.rs`. Nothing new
/// inlines it again — call this module.
#[must_use]
pub fn reached_endpoint_host(
    uri: &str,
    host_header: Option<&str>,
    endpoint_prefix: &str,
    region: &str,
) -> String {
    addressed_host(uri, host_header)
        .filter(|host| is_host_shaped(host))
        .unwrap_or_else(|| service_endpoint_host(endpoint_prefix, region))
}

/// The DNS name of a service's REGIONAL endpoint: the service's own `endpointPrefix`, the
/// region, and the zone AWS publishes its endpoints in (`AWS_ENDPOINT_DNS_SUFFIXES`' first
/// entry, the commercial partition's `dnsSuffix` — the partition every ARN this emulator
/// mints names).
///
/// The ENDPOINT IDENTITY of a service in a region, which is what a service states when it
/// names the endpoint a request addressed (a health report about that endpoint) or
/// advertises the endpoint of a region to a client that discovers it: both carry the
/// service and the region, which is what lets a caller tell one region's endpoint from
/// another's. It is NOT a reading of where this emulator is reached — that is
/// [`emulator_endpoint_authority`] and [`reached_endpoint_host`], and an address a caller
/// must dial is built from those.
#[must_use]
pub fn service_endpoint_host(endpoint_prefix: &str, region: &str) -> String {
    format!("{endpoint_prefix}.{region}.amazonaws.com")
}

/// Every AWS partition that is not the commercial one: the prefix every Region code of that
/// partition starts with, and the DNS suffix its service endpoints carry.
///
/// The suffix of each is the `dnsSuffix` that partition publishes in the AWS SDK partition
/// metadata (`endpoints.json`), which is what every regional endpoint of the partition is built
/// from: `aws-cn` `amazonaws.com.cn`, `aws-eusc` `amazonaws.eu`, `aws-us-gov` `amazonaws.com`,
/// `aws-iso` `c2s.ic.gov`, `aws-iso-b` `sc2s.sgov.gov`, `aws-iso-e` `cloud.adc-e.uk`,
/// `aws-iso-f` `csp.hci.ic.gov` — the same suffix set the core's own reading of a partition host
/// carries (`smithy_server_runtime::virtual_host`). GovCloud is listed even though its suffix is
/// the commercial one, so the table answers "which partition" and "which zone" from one lookup.
///
/// Every prefix ends in a hyphen, so `us-iso-` cannot swallow `us-isob-` and the order of the
/// entries carries no meaning.
///
/// Services still carrying their own copy of this table, to be MIGRATED onto this one (they
/// predate it):
/// `services/service-com-amazonaws-ec2-amazonec2/src/state/local_gateways_and_filter_patterns.rs`
/// (`NON_COMMERCIAL_PARTITIONS`) and
/// `services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/src/state/registry_address.rs`
/// (`PARTITION_DNS_SUFFIXES`). Nothing new writes the table again — call this module.
pub const NON_COMMERCIAL_PARTITION_DNS_SUFFIXES: [(&str, &str); 7] = [
    ("cn-", "amazonaws.com.cn"),
    ("eusc-", "amazonaws.eu"),
    ("us-gov-", "amazonaws.com"),
    ("us-iso-", "c2s.ic.gov"),
    ("us-isob-", "sc2s.sgov.gov"),
    ("us-isof-", "csp.hci.ic.gov"),
    ("eu-isoe-", "cloud.adc-e.uk"),
];

/// The DNS suffix the service endpoints of `region`'s partition carry: its partition's own
/// ([`NON_COMMERCIAL_PARTITION_DNS_SUFFIXES`]), and the commercial partition's `amazonaws.com`
/// for a Region code that names no other partition.
///
/// Matching is case-insensitive, as a Region name read off a credential scope is.
#[must_use]
pub fn partition_endpoint_dns_suffix(region: &str) -> &'static str {
    let folded = region.to_ascii_lowercase();
    NON_COMMERCIAL_PARTITION_DNS_SUFFIXES
        .iter()
        .find(|(prefix, _)| folded.starts_with(prefix))
        .map_or("amazonaws.com", |(_, suffix)| *suffix)
}

/// [`service_endpoint_host`] for a Region of ANY partition: the service's `endpointPrefix`, the
/// region, and the zone that REGION'S partition publishes its endpoints in
/// ([`partition_endpoint_dns_suffix`]) — `rds.cn-north-1.amazonaws.com.cn` for a Region of the
/// China partition.
///
/// The same ENDPOINT IDENTITY [`service_endpoint_host`] states, for a service that names the
/// endpoint of a Region outside the one the request addressed — a report that advertises every
/// Region a cross-Region feature can reach, say. Where a service only ever names its own
/// Region's endpoint, [`service_endpoint_host`] says the same thing for the partition this
/// emulator's ARNs name.
#[must_use]
pub fn partition_service_endpoint_host(endpoint_prefix: &str, region: &str) -> String {
    format!(
        "{endpoint_prefix}.{region}.{}",
        partition_endpoint_dns_suffix(region)
    )
}

/// The `host:port` a URL addresses one of the EMULATOR'S OWN listeners by — the address
/// a service PUBLISHES for a resource it opened a core listener for
/// (`engine.listeners()`), which is the one address a client on this machine can reach
/// that resource at.
///
/// The core's own reading of that question
/// ([`::emulator_server::ResourceListener::authority`], "the `host:port` a client dials…
/// Use it for a field an AWS API returns without a scheme"), so a published address is the
/// one the core says the listener is dialable at: a WILDCARD bind (`0.0.0.0`, `::`) has no
/// single address to dial and is published as loopback, and an IPv6 bind is bracketed, so
/// the URL parses wherever the operator bound it.
///
/// Services still carrying their own copy of this reading, to be MIGRATED onto this function
/// (they predate it):
/// `services/service-com-amazonaws-pricing-awspricelistservice/src/state.rs` and
/// `services/service-com-amazonaws-lambdamicrovms-lambdamicrovms/src/state/microvm_endpoint.rs`.
/// Nothing new inlines it again — call this module.
#[must_use]
pub fn listener_authority(listener: &::emulator_server::ResourceListener) -> String {
    listener.authority()
}

/// The core's verdict on the browser-set fields of a handshake made to one of this emulator's
/// OWN data-plane sockets, read against the address that handshake was addressed to.
///
/// An RFC 6455 handshake is one of the few requests a page can make to a port on the
/// developer's own machine with no CORS preflight to stop it, and the frames it then carries
/// are frames that page may read — so the fields a browser sets are read by the CORE's own
/// reading of them ([`::emulator_server::classify_browser_request`]) rather than by a second
/// rule written per plane.
///
/// What such an address admits is its OWN origin. A client library states, as the `Origin` of
/// its handshake, the very address it dialled — `https://<authority>` for a `wss://` URI,
/// `http://<authority>` for a `ws://` one — and a page served from that address states the
/// same, so both spellings of `authority` are the self-origin the reading is made against. A
/// page of ANOTHER site states that site's origin and cannot forge one, so it is refused; so
/// is the `null` origin of a sandboxed document. A request carrying neither field is no
/// browser's and is admitted, which is what lets an SDK, a CLI and a test harness reach the
/// plane at all.
///
/// `authority` is the `host:port` the request was ADDRESSED to (its `Host`), which every plane
/// of this emulator holds to its own bind.
#[must_use]
pub fn self_origin_handshake_verdict(
    origin: Option<&str>,
    sec_fetch_site: Option<&str>,
    authority: &str,
) -> ::emulator_server::BrowserVerdict {
    ::emulator_server::classify_browser_request(
        origin,
        sec_fetch_site,
        &::emulator_server::RemoteOrigins::Exact(vec![
            format!("https://{authority}"),
            format!("http://{authority}"),
        ]),
        true,
    )
}

/// The `host:port` a service PUBLISHES for a resource whose data plane is served on a core
/// listener of its OWN, to the caller whose request `parts` provisioned it.
///
/// A published address is dialled as given, so it has to be BOTH an address that socket
/// accepts a connection at and an address that caller can route to. Which of the two readings
/// of this machine says so depends on the bind the core made:
///
/// * a socket bound on ONE address accepts a connection at that address alone, so that
///   address — the core's own reading of it ([`listener_authority`]) — is what is published,
///   whatever address the caller reached this emulator at;
/// * a bind that took EVERY address of the machine (`0.0.0.0`, `::`) accepts a connection at
///   each of them, and names none, so the one of them to publish is the address the caller
///   reached this emulator at ([`reached_emulator_endpoint_of_parts`], the address a front end
///   states the client dialled included), with this listener's own port. The core's reading
///   calls such a bind loopback, which is the right answer for a caller that reached this
///   emulator over loopback and the caller's OWN loopback — reaching nothing of this emulator
///   — for one that reached it from anywhere else.
///
/// The PORT is this listener's either way: the plane answers on a socket of its own, never on
/// the port the caller reached the control plane at. A caller that reached this emulator at no
/// address of its own — one addressed to a host of AWS's own, an in-process call that dialled
/// nothing — is published the core's reading, the address of this machine such a caller is
/// handed everywhere else.
#[must_use]
pub fn published_listener_authority(
    listener: &::emulator_server::ResourceListener,
    parts: &::http::request::Parts,
) -> String {
    published_listener_authority_reached_at(
        listener,
        reached_emulator_endpoint_of_parts(parts).as_deref(),
    )
}

/// [`published_listener_authority`] for a service that reads the address the provisioning
/// caller reached this emulator at ([`reached_emulator_endpoint_of_parts`]) where it holds the
/// request, and carries that reading — rather than the request itself — to where the listener
/// is opened.
///
/// The same reading, stated the same way: `reached` is that address, and `None` is the caller
/// that reached this emulator at no address of its own.
#[must_use]
pub fn published_listener_authority_reached_at(
    listener: &::emulator_server::ResourceListener,
    reached: Option<&str>,
) -> String {
    published_authority_of(
        &listener_authority(listener),
        &listener.host(),
        listener.port(),
        reached,
    )
}

/// [`published_listener_authority`] over the readings it composes, so the composition is
/// stated once and can be read on its own: `dialable_authority` is what the core says the
/// listener is dialable at, `bind_host` the address it bound, `port` the port it assigned, and
/// `reached` the address the provisioning request reached this emulator at, where it reached
/// one.
fn published_authority_of(
    dialable_authority: &str,
    bind_host: &str,
    port: u16,
    reached: Option<&str>,
) -> String {
    let answers_at_every_address = bind_host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<std::net::IpAddr>()
        .is_ok_and(|bound| bound.is_unspecified());
    if !answers_at_every_address {
        return dialable_authority.to_string();
    }
    reached
        .map(host_only)
        .filter(|host| !host.is_empty())
        .map_or_else(
            || dialable_authority.to_string(),
            |host| host_port_authority(host, port),
        )
}

/// The `host[:port]` of the ONE endpoint this emulator serves its whole surface at — what
/// a DISCOVERY operation publishes for a plane the client then DIALS, when that plane is
/// served at the emulator's own front door rather than on a listener of its own.
///
/// [`::smithy_server_runtime::OperationContext::endpoint`] is "the base URL a later request
/// addresses… Callers send normally signed requests to it"; this is that base without its
/// scheme ([`url_authority`]), because what such an operation publishes is an address a
/// client appends a path to, not a URL.
///
/// It is the data port's own published base, so it does not depend on which host the
/// request that read it carried: an endpoint discovered through an in-process call is
/// published at the same address as one a client discovered itself.
#[must_use]
pub fn emulator_endpoint_authority(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
) -> String {
    url_authority(ctx.endpoint().as_str()).to_string()
}

/// The DNS zone a resolver answers with the LOOPBACK interface — the interface the core
/// binds its listeners on unless the operator names another address — which RFC 6761
/// reserves `localhost` and every name under it for.
///
/// The zone a service names an endpoint of its own in when the address this emulator is
/// reached at names no zone ([`announced_zone_of_authority`]).
pub const LOOPBACK_ZONE: &str = "localhost";

/// The address every plane this emulator opens is SERVED at: this machine's loopback, which is
/// where the core binds its listeners unless the operator names another address.
///
/// THE address half of [`names_the_loopback_interface`], whose predicate half says which hosts
/// name that interface: a host naming it resolves here, and what a control plane publishes for
/// a resource of its own is an authority of this interface. Held once so the name service of an
/// execution environment and the resolvers of a VPC cannot disagree about which address that is
/// ([`loopback_address_of`], the one reading of what such a host resolves to).
pub const SERVED_LOOPBACK_ADDRESS: ::std::net::Ipv4Addr = ::std::net::Ipv4Addr::LOCALHOST;

/// The address a host naming this machine's loopback interface resolves to, and `None` for
/// every other host.
///
/// Which hosts those are is [`names_the_loopback_interface`]'s reading. What each resolves to
/// is this one: a host that IS an IPv4 address of that interface resolves to the address it
/// names — resolving an address literal is a conversion rather than a lookup — and every other
/// spelling of the interface to the address this emulator serves on
/// ([`SERVED_LOOPBACK_ADDRESS`]).
///
/// THE reading for a resolver of this emulator, so a client that resolves an endpoint's host
/// through its language's own calls and one that asks the resolver of its VPC for it are
/// answered the same address.
#[must_use]
pub fn loopback_address_of(host: &str) -> Option<::std::net::Ipv4Addr> {
    if !names_the_loopback_interface(host) {
        return None;
    }
    let named = host_only(host.trim()).trim_end_matches('.');
    Some(
        named
            .parse::<::std::net::Ipv4Addr>()
            .unwrap_or(SERVED_LOOPBACK_ADDRESS),
    )
}

/// The address the interface this emulator serves its endpoints on is reached at from INSIDE A
/// VPC.
///
/// The loopback interface the core binds on ([`SERVED_LOOPBACK_ADDRESS`]) is reachable from the
/// machine this process runs on and from nowhere else: for a client in a VPC, every address of
/// that interface is that CLIENT's own machine, so an answer carrying one sends it to itself
/// rather than to this emulator. A client in a VPC reaches an endpoint of AWS's own at a
/// GLOBALLY ROUTABLE UNICAST address, and it reads the class of the answer as well as its value
/// — it connects to it, writes it into a record or an allow list of its own, or simply asks
/// whether the name is published at all — so an address out of a block IANA reserves for a
/// special purpose (loopback, private use, link-local, documentation) is one such a client
/// rejects or routes to itself.
///
/// The address is CHOSEN, like the public addresses this emulator's Amazon EC2 store hands out
/// and for the same reason: `3.0.0.0/8` is registered to Amazon and carries no special purpose,
/// so an address out of it is public address space by this tree's one reading of that question
/// (`service_com_amazonaws_ec2_amazonec2::state::cidr_block_is_public`), and its host part is
/// neither `.0` nor `.255`, which no interface is given. ONE address, because ONE interface is
/// what every plane this emulator opens is served on: the PORT is what tells those planes apart,
/// exactly as it does on the loopback address they are bound at.
pub const IN_VPC_SERVED_ADDRESS: ::std::net::Ipv4Addr = ::std::net::Ipv4Addr::new(3, 0, 0, 7);

/// The IPv6 counterpart of [`IN_VPC_SERVED_ADDRESS`], for an endpoint published at an IPv6
/// address of that same interface — out of `2600:1f00::/24`, the block this emulator's Amazon
/// EC2 store hands Amazon-provided IPv6 ranges out of, which is global unicast space.
pub const IN_VPC_SERVED_ADDRESS_V6: ::std::net::Ipv6Addr =
    ::std::net::Ipv6Addr::new(0x2600, 0x1f00, 0, 0, 0, 0, 0, 7);

/// The address a host naming the interface this emulator serves its endpoints on resolves to
/// for a client INSIDE A VPC, and `None` for every other host.
///
/// The in-VPC half of [`loopback_address_of`]: which hosts name that interface is
/// [`names_the_loopback_interface`]'s reading, and what one stands for THERE is this one —
/// the address that interface is reached at from inside a VPC ([`IN_VPC_SERVED_ADDRESS`]),
/// whichever of its addresses or names the host spells, in the family the host was written in.
///
/// THE reading for a resolver answering a query a client sent from inside a VPC, so the VPC's
/// own Resolver and the resolver of a function attached to a VPC cannot disagree about the
/// address such a host stands for there.
#[must_use]
pub fn in_vpc_served_address_of(host: &str) -> Option<::std::net::IpAddr> {
    if !names_the_loopback_interface(host) {
        return None;
    }
    Some(match address_literal_of(host) {
        Some(::std::net::IpAddr::V6(_)) => ::std::net::IpAddr::V6(IN_VPC_SERVED_ADDRESS_V6),
        _named_or_ipv4 => ::std::net::IpAddr::V4(IN_VPC_SERVED_ADDRESS),
    })
}

/// Whether `host` IS the address this emulator's own interface is reached at from inside a VPC
/// ([`in_vpc_served_address_of`]), in either family — the address a client in a VPC was answered
/// for one of this emulator's endpoints and then dials.
#[must_use]
pub fn names_the_in_vpc_served_address(host: &str) -> bool {
    match address_literal_of(host) {
        Some(::std::net::IpAddr::V4(address)) => address == IN_VPC_SERVED_ADDRESS,
        Some(::std::net::IpAddr::V6(address)) => address == IN_VPC_SERVED_ADDRESS_V6,
        None => false,
    }
}

/// The ADDRESS `host` spells, for a host that is an address literal rather than a name — read
/// as written (a bracketed IPv6 literal carrying no port), and then without its userinfo, port
/// and the trailing dot of a fully qualified form.
fn address_literal_of(host: &str) -> Option<::std::net::IpAddr> {
    let host = host.trim();
    let bare = |literal: &str| {
        literal
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<::std::net::IpAddr>()
            .ok()
    };
    bare(host).or_else(|| bare(host_only(host).trim_end_matches('.')))
}

/// The most octets ONE DNS label may hold (RFC 1035).
pub const MAX_DNS_LABEL_LENGTH: usize = 63;

/// `value` as ONE DNS LABEL: lower-cased, every character outside the letters, digits and
/// hyphens a label is written with folded to a hyphen, with no hyphen at either end and no
/// more than the [`MAX_DNS_LABEL_LENGTH`] octets a label may hold.
///
/// The reading for a value a service publishes a NAME from — a resource's own identifier, or
/// a caller-supplied name that becomes one label of a host the service announces. A model
/// often bounds such a name's LENGTH and nothing else, so folding it here is what keeps a
/// value carrying a host or path delimiter from making the announced address name an
/// authority the caller chose: a `:` would move the port and a `/` a path.
///
/// Nothing inlines it again — call this module.
#[must_use]
pub fn dns_label(value: &str) -> String {
    dns_label_as_written(&value.to_ascii_lowercase())
}

/// [`dns_label`] for a name a service ECHOES as the caller wrote it: the same folding and the
/// same bound, with the LETTERS left in the case they were submitted in.
///
/// A DNS name is compared without regard to case (RFC 4343), so the case of a label carries
/// nothing for resolution — which is why a service that builds a name out of a resource's own
/// `Name` hands back that name AS GIVEN rather than a case-folded copy of it, and every reader
/// of the published name compares it case-insensitively.
///
/// Nothing inlines it again — call this module.
#[must_use]
pub fn dns_label_as_written(value: &str) -> String {
    let folded: String = value
        .chars()
        .map(|character| {
            match character.is_ascii_alphanumeric() || character == '-' {
                true => character,
                false => '-',
            }
        })
        .collect();
    folded
        .trim_matches('-')
        .chars()
        .take(MAX_DNS_LABEL_LENGTH)
        .collect::<String>()
        .trim_end_matches('-')
        .to_string()
}

/// The DNS zone this emulator may ANNOUNCE a name of its own in, read off the `host[:port]`
/// it is reached at: that host's own name, or [`LOOPBACK_ZONE`] when the host is an IP
/// ADDRESS (which names no zone, and names the interface that zone resolves to), names no
/// labels at all, or is a host AWS publishes its OWN endpoints at
/// ([`addresses_an_aws_endpoint`]) — which is not this emulator's zone to announce in.
///
/// A name a service hands a client is a name the client RESOLVES and then dials, so it has
/// to lead back to this emulator: a name in a zone AWS serves resolves nowhere near this
/// process or, worse, to genuine AWS infrastructure, so announcing one sends the client out
/// of the emulated environment carrying the credentials it is holding.
///
/// Nothing inlines it again — call this module.
#[must_use]
pub fn announced_zone_of_authority(authority: &str) -> String {
    let host = host_only(authority)
        .trim_start_matches('[')
        .trim_end_matches(']')
        // An IPv6 host may carry a zone id, which is part of no DNS name.
        .split('%')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if host.is_empty()
        || host.parse::<std::net::IpAddr>().is_ok()
        || addresses_an_aws_endpoint(&host)
    {
        return LOOPBACK_ZONE.to_string();
    }
    host
}

/// Whether `host` names the LOOPBACK interface this emulator's listeners are bound on — the
/// one interface whose spellings all name the same socket.
///
/// The core's own reading of a loopback address (`127.0.0.0/8`, `::1`, `localhost`), widened by
/// the names UNDER the loopback zone: RFC 6761 reserves `localhost` AND "any names falling
/// within '.localhost.'" for the loopback interface, so a resolver answers such a name with the
/// address the core bound, and a service that ANNOUNCES a name of its own in that zone
/// ([`announced_zone_of_authority`]) is naming this interface.
///
/// The reading for an ADDRESS — one a client dials, or one a plane is published at
/// (`crate::dialable_data_planes`): an IP literal is a spelling of the interface here, and a
/// bracketed IPv6 literal or a trailing root dot is read as written. A reading of a MODELLED
/// member that must admit NAMES ONLY, because an address literal is judged as an address
/// elsewhere, is a different question and keeps its own predicate — the SPEKE key-provider URL
/// of `service-com-amazonaws-mediapackagev2-mediapackagev2` and the alternate-domain-name check
/// of `service-com-amazonaws-cloudfront-cloudfront2020-05-31`, both of which reject every IP
/// literal on their own line.
#[must_use]
pub fn names_the_loopback_interface(host: &str) -> bool {
    let host = host.trim();
    // The address as written, which is the form an IPv6 literal carrying no port is in, and
    // then the host without its userinfo or port.
    if ::emulator_server::is_loopback_host(host) {
        return true;
    }
    let named = host_only(host).trim_end_matches('.');
    if ::emulator_server::is_loopback_host(named) {
        return true;
    }
    named
        .to_ascii_lowercase()
        .ends_with(&format!(".{LOOPBACK_ZONE}"))
}

/// The `host[:port]` this emulator is SERVED at, read off the base URL
/// [`::smithy_server_runtime::OperationContext::endpoint`] reports ("the base URL a later
/// request addresses… Callers send normally signed requests to it"), or `None` for an
/// emulator that is served on no port at all — which is what its unserved base names
/// ([`::smithy_server_runtime::UNSERVED_URL_BASE`], a host RFC 6761 reserves so that
/// nothing resolves it).
///
/// The address a service announces for a resource whose plane is served at the front door,
/// for a request that addressed one of AWS's own hosts: an in-process call of another
/// service is announced the one address this process answers on, so the caller of that
/// service can reach the resource too. WHICH of the two readings leads depends on WHO will
/// dial the announced address:
///
/// * the REQUESTING caller, which resolves nothing but the endpoint it is already talking to:
///   [`reached_emulator_endpoint`] leads and this one is the fallback behind it;
/// * a LATER, DIFFERENT client, handed the address inside a document this emulator delivers or
///   publishes for it to fetch or follow: this reading leads, because that holder stated no
///   address of its own, a request may state any `host[:port]` it likes, and only this
///   process's own listener answers — the reading
///   [`emulator_endpoint_authority`] states for an address a discovery
///   operation publishes, and the one `service-com-amazonaws-sns-amazonsimplenotificationservice`'s
///   `state::notification_signature::announced_authority` reads for the URL members of a
///   delivered notification.
///
/// Only a value SHAPED like a host is taken ([`is_host_shaped`]), so nothing that is not an
/// address reaches a URL a service announces.
///
/// Services still carrying their own copy of this reading, to be MIGRATED onto it (they
/// predate this function):
/// `services/service-com-amazonaws-apigatewayv2-apigatewayv2/src/state.rs` and
/// `services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs`. Nothing
/// new inlines it again — call this module.
#[must_use]
pub fn served_endpoint_authority(served_base: &str) -> Option<String> {
    if served_base == ::smithy_server_runtime::UNSERVED_URL_BASE {
        return None;
    }
    let authority = url_authority(served_base).trim_end_matches('/');
    is_host_shaped(authority).then(|| authority.to_string())
}

/// The HOST this emulator announces as a NAME of its own, read off the endpoint it is served
/// at: the host of that endpoint with no port ([`host_only`]), or the zone RFC 6761 reserves
/// for the loopback interface ([`LOOPBACK_ZONE`]) for a process served on no endpoint at all
/// or reached at an address no client can dial a name at ([`is_announceable_host`]).
///
/// The reading for a MODELLED member that carries a bare hostname a client resolves and then
/// dials — a resource's DNS name, a database or licence endpoint's host — where the port is
/// the protocol's own and no member of the reply can carry one. The host has to be one this
/// process answers on: a name in a zone AWS publishes its own endpoints in resolves nowhere
/// near this process or, worse, at genuine infrastructure, and a name MINTED under the
/// loopback zone is no better, because a resolver answers the single label that zone reserves
/// and not labels prepended to it — so the host itself is what is published.
///
/// Read off the SERVED base and not off the host a request STATED, because where this emulator
/// answers is a property of the PROCESS: a caller-written host would otherwise decide the
/// address this service publishes. [`announced_emulator_authority`] is the reading for a value
/// that carries the authority WHOLE, port included, which is what a URL a client fetches
/// needs; [`announced_zone_of_authority`] is the reading for the ZONE a service composes a
/// name of its own in, for a plane that is served under such a name.
///
/// Nothing inlines it again — call this module.
#[must_use]
pub fn announced_dns_host(served_base: &str) -> String {
    let served = served_endpoint_authority(served_base).unwrap_or_default();
    let host = host_only(&served);
    match is_announceable_host(host) {
        true => host.to_string(),
        false => LOOPBACK_ZONE.to_string(),
    }
}

/// The `host[:port]` a plane reached at `authority` is ANNOUNCED at to the client that DIALS
/// it with its own wire protocol — an encoder, a media publisher, a database or broker client:
/// a caller OTHER than the one reading the control plane, which resolves the host itself.
///
/// The SAME socket, spelled so that resolver answers it:
///
/// * an authority whose host is a LOOPBACK ADDRESS LITERAL is announced under the name RFC 6761
///   reserves for that interface ([`LOOPBACK_ZONE`]) — the two are spellings of one interface,
///   every resolver answers that name with it, and a client that validates a host field or
///   presents one in a TLS `server_name` extension can use a name where it cannot use a
///   literal;
/// * so is a host AWS publishes its OWN endpoints at ([`addresses_an_aws_endpoint`]), which is
///   no address of this deployment to announce at all: a client that resolved one would leave
///   the emulated environment carrying the credentials it holds;
/// * every other authority is announced AS REACHED — a name an operator serves this emulator
///   under is already a name, and an address literal of another interface is the one spelling
///   of that interface a client off this machine can reach, so folding it would send that
///   client to its own machine instead.
///
/// The PORT travels, because it is the port that socket really answers on and a name is only
/// half of an address: an authority naming none is announced without one (the scheme's own),
/// and one naming a port no socket can carry is left exactly as it stands rather than becoming
/// an address nothing answers on. NO label is ever prefixed to the host — a resolver answers
/// the names a zone reserves and not labels somebody prepended to them, so a composed name is
/// resolvable only inside this process.
///
/// [`announced_dns_host`] is the reading for a member carrying a BARE hostname, where the port
/// is the protocol's own; [`announced_emulator_authority`] the one for the authority this
/// emulator is reached at, which is what this reading is applied to for a plane served at the
/// front door.
///
/// Nothing inlines it again — call this module.
#[must_use]
pub fn announced_dialable_authority(authority: &str) -> String {
    let host = host_only(authority);
    let named = host.trim_start_matches('[').trim_end_matches(']');
    let names_the_loopback_literal = named
        .parse::<std::net::IpAddr>()
        .is_ok_and(|address| address.is_loopback());
    if !names_the_loopback_literal && !addresses_an_aws_endpoint(host) {
        return authority.to_string();
    }
    match addressed_port(Some(authority)) {
        // A port this socket really answers on: the reserved name carries it.
        Some(port) => match u16::try_from(port).ok() {
            Some(port) => host_port_authority(LOOPBACK_ZONE, port),
            // A port no socket can carry names no address of this deployment, so the authority
            // stands as it is rather than becoming a name without the port it was reached at.
            None => authority.to_string(),
        },
        // No port at all: the plane is reached at its scheme's own.
        None => LOOPBACK_ZONE.to_string(),
    }
}

/// Whether `host` is an address this emulator can ANNOUNCE as a bare hostname for a client to
/// resolve and dial: a name or address literal and nothing else — no port, no brackets, no
/// userinfo — naming neither an endpoint of AWS's own ([`addresses_an_aws_endpoint`]) nor
/// every interface at once.
///
/// A wildcard bind (`0.0.0.0`, `::`) is the address of no single interface, so it is the one
/// address a listener reports that names nowhere to connect to; a bracketed IPv6 literal is no
/// hostname at all, and no modelled hostname member can carry one.
#[must_use]
pub fn is_announceable_host(host: &str) -> bool {
    !host.is_empty()
        && host
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '.' | '-'))
        && !addresses_an_aws_endpoint(host)
        && !host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|address| address.is_unspecified())
}

/// The authority of `url`: what follows its `scheme://`, or the whole value when it names
/// no scheme — which is an authority already.
///
/// The reading for a URL whose authority follows the `//` marker, which is every `http`/`https`
/// address this emulator publishes. A URI whose scheme fixes the OTHER form — the authority
/// directly after the scheme's colon — is read with [`announced_uri_authority`], which composes
/// over this one.
#[must_use]
pub fn url_authority(url: &str) -> &str {
    url.split_once("://")
        .map_or(url, |(_scheme, authority)| authority)
}

/// The `host[:port]` an announced URI NAMES, for either of the two forms a URI writes an
/// authority in — the question "which address does this value send a client to", asked of an
/// announced address whatever its member's own URI spec is.
///
/// Two forms, because the schemes this emulator announces addresses under do not agree on one:
///
/// * `scheme://host[:port]/…` — the authority after the `//` marker RFC 3986 section 3.2
///   fixes, which is what an `http`, `https` or `wss` address carries ([`url_authority`]);
/// * `scheme:host[:port][?parameters]` — the authority directly after the scheme's colon, the
///   form RFC 7065 fixes for the `turn:`/`turns:` URIs an ICE answer hands a client (and the
///   one `IceServer$Uris` of `com.amazonaws.kinesisvideosignaling` documents).
///
/// Reading only the first form leaves the second UNREADABLE rather than wrong: the whole value
/// comes back as if it were an authority, so [`host_only`] reports a "host" that is the scheme,
/// and every judgement made on it ([`host_names_the_bound_interface`],
/// [`addresses_an_aws_endpoint`], [`names_the_loopback_interface`]) answers about a value that
/// names no host at all. This reading is what those judgements are made over for such a value.
///
/// What follows the authority — a path, a query, a fragment — is not part of it, and a value
/// that names no scheme is an authority already. A scheme is read as RFC 3986 section 3.1
/// defines one ("ALPHA *( ALPHA / DIGIT / "+" / "-" / "." )"), and a `host:port` is told from a
/// `scheme:authority` by what follows the colon: a PORT is digits alone, so `localhost:443` is
/// read as the authority it is rather than as a scheme naming `443`.
#[must_use]
pub fn announced_uri_authority(uri: &str) -> &str {
    let uri = uri.trim();
    let after_scheme = match uri.split_once("://") {
        Some((_scheme, rest)) => rest,
        None => authority_after_scheme_colon(uri).unwrap_or(uri),
    };
    let end = after_scheme
        .find(['/', '?', '#'])
        .unwrap_or(after_scheme.len());
    &after_scheme[..end]
}

/// What follows the scheme's colon in a URI that writes its authority there, and `None` for a
/// value that is not one: a value naming no scheme, a bracketed IPv6 literal (whose own colons
/// precede no scheme), and a `host:port`, whose colon is followed by the port alone.
fn authority_after_scheme_colon(uri: &str) -> Option<&str> {
    let (scheme, rest) = uri.split_once(':')?;
    let names_a_scheme = scheme.starts_with(|first: char| first.is_ascii_alphabetic())
        && scheme
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'));
    if !names_a_scheme || rest.is_empty() {
        return None;
    }
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let addressed = &rest[..authority_end];
    // `host:port`, not `scheme:authority`: what follows a port's colon is the port alone.
    if !addressed.is_empty() && addressed.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(rest)
}

/// The authority a request STATES for the endpoint `url` names — the value its `Host` field
/// carries — or `None` for a URL naming no authority at all, which addresses nothing.
///
/// "The 'Host' header field … provides the host and port information from the target URI,
/// enabling the origin server to distinguish among resources" (RFC 9110 section 7.2), and the
/// target URI's authority carries two things that value does not: the USERINFO, which the
/// field excludes, and a PORT that is the scheme's own default
/// ([`default_port_of_scheme`]) — the authority a URL with one is equivalent to the same URL
/// without it (RFC 9110 section 4.2.3), so a client dialling it writes the host alone. A port
/// the scheme does not fix a default for is part of the address and travels.
///
/// The reading for a caller that holds a URL rather than a request: a service making a hop to
/// an endpoint of its own configuration states that endpoint's authority, and the value it
/// writes is the one a client of the same URL would — so no plane needs a second rule for
/// which authority a forwarded request names.
#[must_use]
pub fn stated_authority_of_url(url: &str) -> Option<String> {
    let authority = addressed_authority(url, None)?;
    let addressed = authority.rsplit('@').next().unwrap_or(authority);
    if addressed.is_empty() {
        return None;
    }
    let scheme = url.split_once("://").map_or("", |(scheme, _rest)| scheme);
    let names_the_default = addressed_port(Some(addressed))
        .zip(default_port_of_scheme(scheme))
        .is_some_and(|(named, default)| named == i32::from(default));
    if names_the_default {
        return Some(host_only(addressed).to_string());
    }
    Some(addressed.to_string())
}

/// The port a scheme's own default fixes, for the two schemes an HTTP endpoint is named with:
/// "the default port is 80" for `http` and "the default port is 443" for `https` (RFC 9110
/// sections 4.2.1 and 4.2.2). `None` for every other scheme, whose default this module does
/// not fix.
#[must_use]
pub fn default_port_of_scheme(scheme: &str) -> Option<u16> {
    if scheme.eq_ignore_ascii_case("https") {
        return Some(IMPLICIT_HTTPS_PORT);
    }
    if scheme.eq_ignore_ascii_case("http") {
        return Some(IMPLICIT_HTTP_PORT);
    }
    None
}

/// The port an authority that names none is dialled on over `http`, which RFC 9110 section
/// 4.2.1 fixes at 80 — the `http` counterpart of [`IMPLICIT_HTTPS_PORT`].
pub const IMPLICIT_HTTP_PORT: u16 = 80;

/// A `host:port` authority, with an IPv6 host bracketed as RFC 3986 requires
/// (`[::1]:8443`) and any host already written in brackets left as it is.
#[must_use]
pub fn host_port_authority(host: &str, port: u16) -> String {
    if host.starts_with('[') || host.parse::<std::net::Ipv4Addr>().is_ok() {
        return format!("{host}:{port}");
    }
    if host.parse::<std::net::Ipv6Addr>().is_ok() {
        return format!("[{host}]:{port}");
    }
    format!("{host}:{port}")
}

/// The EMULATOR's OWN endpoint a request reached, or `None` for a request addressed to a
/// host that names some service — which is a caller that resolves AWS's own hostnames.
///
/// The counterpart of [`reached_endpoint_host`] for a URL whose whole point is that the
/// client DIALS it as given (an ACME directory handed to certbot, a data-plane endpoint a
/// stock client is configured with): such a caller resolves nothing but the endpoint it is
/// already talking to, so `Some(endpoint)` is the address to publish — with the resource's
/// identity in the PATH, under [`EMULATOR_PATH_NAMESPACE`] — and `None` is the caller that
/// is told the service's own published host instead.
///
/// Composed from the two readings above, so no service writes a second rule for which
/// host a request addressed or which host names a service.
#[must_use]
pub fn reached_emulator_endpoint(uri: &str, host_header: Option<&str>) -> Option<String> {
    let host = addressed_host(uri, host_header)?;
    (is_host_shaped(&host) && !names_a_service(&host)).then_some(host)
}

/// [`reached_emulator_endpoint`] for the request PARTS a handler is given, which is the
/// form a service reads it in: the places a request carries the address it was dialled at —
/// the address a forwarding front end STATES the client dialled
/// ([`forwarded_emulator_endpoint`]), then the `Host` header and an absolute-form URI — are
/// read off `parts` here, so no service repeats that extraction beside its own call of the
/// reading above.
///
/// The forwarded statement comes FIRST because it is the only one of the three that survives
/// a hop: a front end that re-addresses a request to the socket this process is served on
/// replaces the `Host` the client wrote with its own upstream, and the address the client
/// actually dialled is then carried in that statement alone.
///
/// Services still carrying their own copy of this extraction, to be MIGRATED onto this
/// function (they predate it):
/// `services/service-com-amazonaws-mediapackagevod-mediapackagevod/src/state/egress_addressing.rs`
/// and `services/service-com-amazonaws-acm-certificatemanager/src/state.rs`. Nothing new
/// inlines it again — call this module.
#[must_use]
pub fn reached_emulator_endpoint_of_parts(parts: &::http::request::Parts) -> Option<String> {
    forwarded_emulator_endpoint(&parts.headers).or_else(|| stated_emulator_endpoint(parts))
}

/// The emulator's own endpoint the request STATES ITSELF: the `Host` header and an
/// absolute-form request target, read through [`reached_emulator_endpoint`].
///
/// Kept apart from the statement a forwarding FRONT END makes
/// ([`forwarded_emulator_endpoint`]) because the two do not rank equally: a front end that
/// re-addresses a request to the socket this process is served on REPLACES the `Host` the
/// client wrote with its own upstream, so what a request states about itself is the last thing
/// read about where the client dialled — after everything that front end states, the PORT
/// included ([`forwarded_emulator_port`]).
#[must_use]
pub fn stated_emulator_endpoint(parts: &::http::request::Parts) -> Option<String> {
    reached_emulator_endpoint(&parts.uri.to_string(), host_header_of(parts))
}

/// The `Host` header of `parts`, for the readings that take the address a request states about
/// itself.
fn host_header_of(parts: &::http::request::Parts) -> Option<&str> {
    parts
        .headers
        .get(::http::header::HOST)
        .and_then(|value| value.to_str().ok())
}

/// The header a forwarding front end states the HOST a client dialled it at in: the de-facto
/// field every such front end writes when it re-addresses a request to its upstream, which is
/// the one this tree already reads for that question
/// (`services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/src/service/data_plane.rs`).
pub const FORWARDED_HOST_HEADER: &str = "x-forwarded-host";

/// The header it states the PORT in, for a forwarded host that names none.
pub const FORWARDED_PORT_HEADER: &str = "x-forwarded-port";

/// The header it states the SCHEME the client dialled over in, which is the scheme an address
/// published for that client is dialled over too.
pub const FORWARDED_PROTO_HEADER: &str = "x-forwarded-proto";

/// The `host[:port]` a forwarding front end states the client reached this emulator at:
/// [`FORWARDED_HOST_HEADER`]'s first entry, with [`FORWARDED_PORT_HEADER`] appended when that
/// entry names no port of its own.
///
/// The FIRST entry, because a chain of front ends appends to the field and the client's own
/// address is at its head. Only a value SHAPED like a host is taken ([`is_host_shaped`]), as
/// for every other address this module reads.
#[must_use]
pub fn forwarded_authority(headers: &::http::HeaderMap) -> Option<String> {
    let host = first_forwarded_entry(headers, FORWARDED_HOST_HEADER)
        .filter(|host| is_host_shaped(host))?;
    if addressed_port(Some(&host)).is_some() {
        return Some(host);
    }
    match first_forwarded_entry(headers, FORWARDED_PORT_HEADER)
        .and_then(|port| port.parse::<u16>().ok())
    {
        Some(port) => Some(host_port_authority(host_only(&host), port)),
        None => Some(host),
    }
}

/// [`forwarded_authority`] where it names the EMULATOR's own endpoint rather than some
/// service's, which is the same reading [`reached_emulator_endpoint`] applies to the address
/// a request states itself: a front end pointed at one of AWS's own hostnames is a caller
/// that resolves those, and is answered the service's published host instead.
#[must_use]
pub fn forwarded_emulator_endpoint(headers: &::http::HeaderMap) -> Option<String> {
    forwarded_authority(headers).filter(|authority| !names_a_service(authority))
}

/// The scheme a forwarding front end states the client dialled it over, when it states one of
/// the two a URL this emulator publishes can be dialled over; `None` otherwise, which leaves
/// the publishing service's own scheme standing.
#[must_use]
pub fn forwarded_scheme(headers: &::http::HeaderMap) -> Option<&'static str> {
    let stated = first_forwarded_entry(headers, FORWARDED_PROTO_HEADER)?;
    // Compared in place rather than folded to a new string, so no value a request carries is
    // copied to decide which of the two schemes it names.
    ["https", "http"]
        .into_iter()
        .find(|scheme| stated.eq_ignore_ascii_case(scheme))
}

/// The first non-empty, comma-separated entry of the header `name`, which is how every one of
/// the fields above carries a chain of hops.
fn first_forwarded_entry(headers: &::http::HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)?
        .to_str()
        .ok()?
        .split(',')
        .map(str::trim)
        .find(|entry| !entry.is_empty())
        .map(str::to_string)
}

/// Whether `host` is a non-empty `host[:port]` written with the characters a hostname, an
/// IP literal and a port carry, and no longer than a DNS name may be.
#[must_use]
pub fn is_host_shaped(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 255
        && host.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b':' | b'[' | b']')
        })
}

/// Whether `host` names some SERVICE: a service's own endpoint, control plane or data
/// plane. Such a host keeps answering as the service it names, so an addressing that reads
/// the EMULATOR's own endpoint is read only when it names none.
///
/// The front door's OWN host reader decides it for a named host
/// (`emulator_server::service_from_host`), so a plane reads a host exactly as the router
/// does. An ADDRESS names no service whatever that reader makes of it: it is the only
/// endpoint a client on this machine can reach, and a bracketed IPv6 literal carries its
/// own colons, which that reader's `:port` split does not expect.
#[must_use]
pub fn names_a_service(host: &str) -> bool {
    service_named_by_host(host).is_some()
}

/// Whether `authority` is an ADDRESS of THIS emulator — a `host[:port]` and nothing else —
/// rather than a name that resolves to a service or to a provider somewhere.
///
/// The reading behind [`reached_emulator_endpoint`] applied to an authority a service already
/// holds (one it PUBLISHED, or one it reads back out of a value a caller presents): a value
/// SHAPED like a host ([`is_host_shaped`]) that NAMES no service ([`names_a_service`]). A host
/// of AWS's own resolves to the service it names and the issuer of a real identity provider is
/// a name of that provider, so neither is an address of this emulator; what is left is the
/// loopback and IP-literal addresses a client on this machine dials this process at.
///
/// A LOCATOR is no address: a value carrying a path, a query or a fragment is not a
/// `host[:port]`, so it names no address of this emulator however its authority reads.
///
/// Nothing inlines it again — call this module.
#[must_use]
pub fn names_an_emulator_address(authority: &str) -> bool {
    !authority.contains(['/', '?', '#']) && is_host_shaped(authority) && !names_a_service(authority)
}

/// Whether `issuer` is an issuer URL rooted at an ADDRESS of this emulator with no path of
/// its own: `<scheme>://<host[:port]>` where the authority is one of this process's
/// ([`names_an_emulator_address`]).
///
/// An OpenID Connect issuer this emulator SERVES announces the address a client reached it
/// at, because a verifier dereferences the issuer to find the key that signed the token it
/// holds (OpenID Connect Discovery 1.0 §4) and only an address of this process leads back
/// here. So a service that MINTS such a token and a service that is handed one back read the
/// same thing off the `iss` claim: whether the issuer it names is one hosted in this process
/// at all. A trailing slash is not part of an issuer URL and an issuer carrying a PATH names a
/// resource-scoped issuer (a user pool's, an account's) rather than a bare one.
///
/// Nothing inlines it again — call this module.
#[must_use]
pub fn issuer_at_an_emulator_address(issuer: &str) -> bool {
    issuer
        .trim()
        .trim_end_matches('/')
        .split_once("://")
        .is_some_and(|(_, authority)| names_an_emulator_address(authority))
}

/// WHICH service `host` names, by the same reading [`names_a_service`] answers from — for a
/// plane that has to tell its OWN service's endpoint from another service's, where "names a
/// service" alone would reject the host its own control plane answers on.
///
/// `None` for a host that names none: the emulator's own endpoint, an IP literal (a
/// bracketed IPv6 one included, whose colons that reader's `:port` split does not expect),
/// and a value no host header can carry.
#[must_use]
pub fn service_named_by_host(host: &str) -> Option<String> {
    let host = host_only(host);
    if host.starts_with('[') || host.parse::<std::net::IpAddr>().is_ok() {
        return None;
    }
    let value = ::http::HeaderValue::from_str(host).ok()?;
    let mut headers = ::http::HeaderMap::new();
    headers.insert("host", value);
    ::emulator_server::service_from_host(&headers)
}

/// The DNS zones AWS publishes its OWN service endpoints in: the `dnsSuffix` its
/// partitions declare (`amazonaws.com`, and `amazonaws.com.cn` for China) and the
/// suffixes it serves dual-stack and short-form endpoints under (`api.aws`, `on.aws`).
///
/// A host under one of them is an endpoint AWS itself publishes, so its first label names
/// the SERVICE that answers there — which is the only thing about a host that names a
/// service. [`names_a_service`] asks the front door's own host reader, and that reader
/// takes the first label of ANY host: it answers `Some` for an ordinary hostname an
/// operator points a client at (a compose service name, a reverse proxy, a corporate DNS
/// name) as well, and such a key names nothing. A service that has to tell "somebody
/// else's endpoint" from "a host naming no service at all" reads this.
///
/// A domain a SERVICE assigns a resource (a distribution's `cloudfront.net` name, say) is
/// not here: this is the list of endpoint zones, and a service that also excludes its own
/// assigned-domain zone adds it where that question is asked.
///
/// Services still carrying their own copy of this list, to be MIGRATED onto this one (they
/// predate it): the two readers in
/// `services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/src/service/`. Nothing
/// new writes the list again — call this module.
pub const AWS_ENDPOINT_DNS_SUFFIXES: [&str; 4] = [
    ".amazonaws.com",
    ".amazonaws.com.cn",
    ".api.aws",
    ".on.aws",
];

/// Whether `host` is an endpoint AWS itself publishes: a host under one of
/// [`AWS_ENDPOINT_DNS_SUFFIXES`].
///
/// Any userinfo and `:port` are removed first ([`host_only`]) and the comparison ignores
/// case, since a `Host` header carries whatever case the client wrote.
#[must_use]
pub fn addresses_an_aws_endpoint(host: &str) -> bool {
    let host = host_only(host).to_ascii_lowercase();
    AWS_ENDPOINT_DNS_SUFFIXES
        .iter()
        .any(|suffix| host.ends_with(suffix))
}

/// Whether `host` names the interface this emulator's listeners are BOUND on — the check a
/// data plane served on a socket of its own applies to a request's `Host`, by the rule a core
/// HTTP listener applies to its own.
///
/// A loopback host passes on the default loopback bind, which is what guards a browser against
/// DNS rebinding; the operator's own address passes when they bound a routable one; and any
/// host passes on a wildcard bind (`0.0.0.0`, `::`), where the operator exposed the port
/// deliberately and no single address names it. A bind this emulator cannot read at all admits
/// nothing but loopback, so the guard fails CLOSED.
///
/// Any userinfo and `:port` are removed first ([`host_only`]), so a request that addressed the
/// socket's own `host:port` is judged by its host.
///
/// Services still carrying their own copy of this reading, to be MIGRATED onto this function
/// (they predate it): the CodeCommit git endpoint, the CloudFront edge endpoint, the Lambda
/// endpoint plane, the API Gateway V2 WebSocket endpoint, the AppSync Event API and the Kinesis
/// Video data plane. Nothing new inlines it again — call this module.
#[must_use]
pub fn host_names_the_bound_interface(host: &str) -> bool {
    let host = host_only(host);
    if ::emulator_server::is_loopback_host(host) {
        return true;
    }
    let Ok(bound) = ::emulator_server::bind_address_from_env() else {
        return false;
    };
    bound.is_unspecified()
        || host
            .trim_start_matches('[')
            .trim_end_matches(']')
            .parse::<std::net::IpAddr>()
            .is_ok_and(|named| named == bound)
}

/// Whether `authority` is a `host:port` of the interface this emulator's listeners are BOUND
/// on — the reading for an ADDRESS a service PUBLISHED for a plane it serves on a core
/// listener of its own ([`published_listener_authority`]), which is what makes such a value
/// dialable by the client that was handed it.
///
/// Both halves of the address are read, which is what a client needs to open the connection:
///
/// * a PORT, parsed off the authority ([`addressed_port`]) and within the range a TCP port is
///   numbered in — a plane served on a socket of its own answers on that socket's port, and a
///   value carrying none would be dialled on the scheme's default, which is not the port the
///   core bound for the resource;
/// * a HOST naming the bound interface ([`host_names_the_bound_interface`]) — the loopback
///   interface by any of its spellings, the address an operator bound this emulator on, or any
///   host under a wildcard bind — which is the only interface a listener of this process is
///   reached at, so any other host names somewhere this emulator is not.
///
/// The composition of the two, stated once: a published address is judged by the same reading
/// wherever it is read back, including by a test of another service that follows such a value
/// (`service-com-amazonaws-ecr-amazonec2containerregistry-v20150921`'s `state` re-exports it
/// for the suites that read a published registry authority). Nothing writes the pair of
/// readings out a second time — call this module.
#[must_use]
pub fn authority_names_a_bound_socket(authority: &str) -> bool {
    addressed_port(Some(authority)).is_some_and(|port| (1..=i32::from(u16::MAX)).contains(&port))
        && host_names_the_bound_interface(authority)
}

/// Whether a request target carries a DOT SEGMENT — `.` or `..`, in the clear or
/// percent-encoded, read through the one decoding of a request path
/// ([`::smithy_server_runtime::percent_decode`]) so an encoded separator cannot hide one.
///
/// The guard a plane served on a RESERVED PATH needs: such a target resolves, for anything
/// that resolves it, to a path that need not stay under the prefix naming the resource whose
/// plane must answer — and that prefix is the only thing that says whose configuration the
/// request is served from. A socket that forwards a client's path under such a prefix
/// therefore refuses the request itself rather than forwarding it.
///
/// Services still carrying their own copy of this reading, to be MIGRATED onto this function
/// (they predate it): the ELBv2 and API Gateway custom-domain sockets, and the CloudFront
/// edge endpoint. Nothing new inlines it again — call this module.
#[must_use]
pub fn carries_a_dot_segment(request_path: &str) -> bool {
    ::smithy_server_runtime::percent_decode(request_path)
        .split('/')
        .any(|segment| segment == "." || segment == "..")
}

/// The `host` and the `port` of the address this emulator is REACHED at, for a resource that
/// publishes the two as SEPARATE members — a database cluster's `Endpoint` beside its `Port`,
/// where the host member carries no port of its own, so `host + ":" + port` is the address a
/// client dials.
///
/// Composed from the two readings above, so no service writes a third rule for which address
/// is this emulator's own: the endpoint a request ADDRESSED when the caller resolves nothing
/// else ([`reached_emulator_endpoint_of_parts`]), else this process's own host carrying the port
/// the request was dialled at on one of AWS's own endpoint hosts ([`dialled_emulator_port`]),
/// else the one this process is SERVED at
/// ([`served_endpoint_authority`], the base `OperationContext::endpoint` reports). `None` for
/// an emulator served on no port that no request addressed directly — an in-process call with
/// no socket behind it, where there is no address of this process to publish.
///
/// An authority that names no port is reported with [`IMPLICIT_HTTPS_PORT`]: this emulator
/// serves TLS, and an `https` URL without a port is dialled there.
#[must_use]
pub fn reached_emulator_host_and_port(
    parts: &::http::request::Parts,
    served_base: &str,
) -> Option<(String, u16)> {
    // The same precedence the announced authority is composed under
    // ([`announced_authority_over`]): everything a forwarding front end states about where the
    // client dialled outranks everything the request states about itself.
    let authority = forwarded_emulator_endpoint(&parts.headers)
        .or_else(|| served_at_forwarded_port(&parts.headers, served_base))
        .or_else(|| stated_emulator_endpoint(parts))
        .or_else(|| served_at_dialled_port(parts, served_base))
        .or_else(|| served_endpoint_authority(served_base))?;
    let host = host_only(&authority).to_string();
    if host.is_empty() {
        return None;
    }
    let port = addressed_port(Some(authority.as_str()))
        .and_then(|port| u16::try_from(port).ok())
        .unwrap_or(IMPLICIT_HTTPS_PORT);
    Some((host, port))
}

/// The port an authority that names none is dialled on over `https`, which RFC 9110 fixes at
/// 443 — what [`reached_emulator_host_and_port`] reports for such an address.
pub const IMPLICIT_HTTPS_PORT: u16 = 443;

/// The PORT of THIS emulator a request was dialled at, read off an address it states whose HOST
/// is one AWS publishes its own endpoints at ([`addresses_an_aws_endpoint`]).
///
/// AWS serves every endpoint of its own at the DEFAULT port of the scheme it is dialled over
/// ([`default_port_of_scheme`]), so such a host carrying ANY OTHER port names no endpoint of
/// AWS's: the client's own resolution maps that name onto this deployment — an entry in its hosts
/// file, a front end answering for those names, a published port forwarded to this process — and
/// the port it dialled is the port of this emulator's front door it reached. It is the one half of
/// that address an announcement may carry: the HOST is not, because a client that resolves it
/// anywhere else leaves the emulated environment, so an announcement spells the port with a host
/// this process answers on.
///
/// Read from the places a request carries the address it was dialled at, in the order
/// [`reached_emulator_endpoint_of_parts`] reads them: what a forwarding front end states the
/// client dialled IT at ([`forwarded_emulator_port`]), then the `Host` header and an
/// absolute-form request target ([`stated_emulator_port`]).
///
/// `None` for every other request — one that states an address of this emulator (whose whole
/// authority that reading takes), one that names an endpoint of AWS's at its scheme's own port,
/// and one that states no port at all, which says nothing about this process's front door.
#[must_use]
pub fn dialled_emulator_port(parts: &::http::request::Parts) -> Option<u16> {
    forwarded_emulator_port(&parts.headers).or_else(|| stated_emulator_port(parts))
}

/// The PORT of THIS emulator a forwarding FRONT END states the client dialled it at: the
/// reading above over the address that front end states ([`forwarded_authority`]), which is the
/// only statement of the client's own address that survives a hop.
#[must_use]
pub fn forwarded_emulator_port(headers: &::http::HeaderMap) -> Option<u16> {
    emulator_port_of(forwarded_authority(headers))
}

/// The PORT of THIS emulator the request states ITSELF, in its `Host` header or its
/// absolute-form target: the same reading over the address those carry.
#[must_use]
pub fn stated_emulator_port(parts: &::http::request::Parts) -> Option<u16> {
    emulator_port_of(addressed_host(&parts.uri.to_string(), host_header_of(parts)))
}

/// The port of this emulator's front door `authority` names: the reading both sources above
/// share — a host of AWS's own ([`addresses_an_aws_endpoint`]) carrying a port that is not the
/// default of the scheme it is dialled over ([`dialled_port_of`]).
fn emulator_port_of(authority: Option<String>) -> Option<u16> {
    authority
        .filter(|authority| is_host_shaped(authority) && addresses_an_aws_endpoint(authority))
        .and_then(|authority| dialled_port_of(&authority))
}

/// The port `authority` names where it is not one the scheme an HTTP endpoint is named with
/// serves on by default ([`default_port_of_scheme`]) — the reading behind
/// [`dialled_emulator_port`], for an authority already known to name an endpoint host of AWS's.
fn dialled_port_of(authority: &str) -> Option<u16> {
    let port = u16::try_from(addressed_port(Some(authority))?).ok()?;
    let names_a_default = [IMPLICIT_HTTPS_PORT, IMPLICIT_HTTP_PORT].contains(&port);
    (port != 0 && !names_a_default).then_some(port)
}

/// The address this process is SERVED at carrying the PORT a request was dialled at on one of
/// AWS's own endpoint hosts ([`dialled_emulator_port`]): the front door that caller reached,
/// spelled with a host this emulator answers on.
///
/// `None` where the request states no such port, and where this process is served at no address
/// at all — an emulator served on no port has no front door to spell.
fn served_at_dialled_port(parts: &::http::request::Parts, served_base: &str) -> Option<String> {
    served_at_port(served_base, dialled_emulator_port(parts))
}

/// [`served_at_dialled_port`] for the port a forwarding FRONT END states alone
/// ([`forwarded_emulator_port`]), which outranks everything the request states about itself.
fn served_at_forwarded_port(
    headers: &::http::HeaderMap,
    served_base: &str,
) -> Option<String> {
    served_at_port(served_base, forwarded_emulator_port(headers))
}

/// The address this process is served at carrying `port`, which both readings above compose.
fn served_at_port(served_base: &str, port: Option<u16>) -> Option<String> {
    let port = port?;
    let served = served_endpoint_authority(served_base)?;
    let host = host_only(&served);
    (!host.is_empty()).then(|| host_port_authority(host, port))
}

/// The `host[:port]` this emulator ANNOUNCES an address of its own at, for the request
/// `parts` on a process served at `served_base` — the whole of the reading a plane served at
/// this emulator's FRONT DOOR announces an address by, so no service writes the chain out a
/// second time:
///
/// * the EMULATOR'S OWN endpoint this request addressed, port included
///   ([`reached_emulator_endpoint_of_parts`]) — a client configured with one local endpoint
///   resolves nothing else, so it is handed back the very address it is already talking to,
///   with the address a forwarding front end states the client dialled IT at read ahead of the
///   address the request states about itself, because a front end that re-addresses a request
///   to this process replaces the client's `Host` with its own upstream;
/// * else this process's own host carrying the PORT the request was dialled at on one of AWS's
///   own endpoint hosts ([`dialled_emulator_port`]) — AWS answers those hosts at the default
///   port of the scheme they are dialled over, so any other port is the front door of THIS
///   emulator the client reached through its own resolution of that name, and the announcement
///   is rooted there rather than at the port this process reports for itself. The port a FRONT
///   END states ([`forwarded_emulator_port`]) is read before the endpoint the request states
///   about itself, for the same reason: it is the only statement of the client's own address
///   that survives the hop, while the `Host` of a forwarded request names this process's
///   upstream socket;
/// * else the address this process is SERVED at ([`served_endpoint_authority`]) for a request
///   that addressed one of AWS's own hosts and stated no port of this emulator's, an in-process
///   call of another service included, so that caller is announced the one address this process
///   answers on;
/// * else the base an emulator served on no port at all reports
///   ([`emulator_endpoint_authority`]'s reading of it, applied to `served_base`) — a host
///   nothing resolves, which is the truth about such a deployment rather than a name of
///   AWS's own.
///
/// [`reached_emulator_host_and_port`] is the same reading for a resource that publishes the
/// host and the port as SEPARATE members; this one is for a value that carries the authority
/// whole — a bare `host[:port]` member, or the authority of a URL a client fetches. For an
/// address that is STORED and read back by later callers,
/// [`announced_bound_emulator_authority`] is the reading: there a stated endpoint is taken only
/// where this process answers on it.
///
/// Services still carrying their own copy of this composition, to be MIGRATED onto it (they
/// predate it):
/// `services/service-com-amazonaws-grafana-awsgrafanacontrolplane/src/state/announced_endpoint.rs`
/// and
/// `services/service-com-amazonaws-ivsrealtime-amazoninteractivevideoservicerealtime/src/state/stage_endpoints.rs`.
/// Nothing new inlines it again — call this module.
#[must_use]
pub fn announced_emulator_authority(
    parts: &::http::request::Parts,
    served_base: &str,
) -> String {
    announced_authority_over(
        forwarded_emulator_endpoint(&parts.headers),
        stated_emulator_endpoint(parts),
        parts,
        served_base,
    )
}

/// [`announced_emulator_authority`] for an address that is PERSISTED and handed to LATER
/// callers — a resource's stored endpoint, read back by callers that did not create it — where
/// the endpoint the request STATED is taken only when its host names the interface this
/// emulator's listeners are bound on ([`host_names_the_bound_interface`]).
///
/// The same composition, over a narrower reading of its first leg. A stated endpoint is the
/// caller's own claim about where it dialled, and an address that OUTLIVES the request it was
/// minted by is dialled by somebody else: a host this process does not answer on would send that
/// later caller somewhere this emulator is not, carrying the credential it holds. So a stored
/// address takes a stated host only where this process answers on it — the loopback interface,
/// the address an operator bound, or any host under the wildcard bind an operator sets
/// deliberately — and otherwise leaves the address this process is SERVED at standing.
///
/// [`announced_emulator_authority`] is the reading for an address composed FOR the request being
/// served and not stored, where the caller is the one that dials it.
///
/// The service still carrying its own copy of THIS narrowed composition, to be MIGRATED onto it
/// (it predates this function):
/// `services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/src/state/announced_channel_endpoint.rs`,
/// whose signalling endpoint applies the same first-leg narrowing to a stored channel address.
/// Nothing new inlines it again — call this module.
#[must_use]
pub fn announced_bound_emulator_authority(
    parts: &::http::request::Parts,
    served_base: &str,
) -> String {
    let answers_on_it = |authority: &String| host_names_the_bound_interface(authority);
    announced_authority_over(
        forwarded_emulator_endpoint(&parts.headers).filter(answers_on_it),
        stated_emulator_endpoint(parts).filter(answers_on_it),
        parts,
        served_base,
    )
}

/// [`announced_emulator_authority`] for an address a client OPENS A CONNECTION ON — a session
/// endpoint a media, signalling or streaming client dials — where what the request states about
/// where it was dialled is taken only when this process ACCEPTS A CONNECTION there
/// ([`accepts_a_connection_at`]), and otherwise the address this process is SERVED at stands.
///
/// The reading above takes the address the request states about itself ahead of the served one,
/// because a client configured with one local endpoint resolves nothing else. That is the right
/// answer for a value such a client merely READS — a URL it fetches over the connection it
/// already has — and the wrong one for a value it DIALS: a `Host` is a string the client wrote,
/// while the connection that carried it arrived on the port this process bound, so a stated
/// address naming any other port names a socket nothing here accepts on, and every session
/// opened on it fails at the transport instead of anywhere this emulator can answer. A
/// forwarded or replayed request is where the two diverge, and it is exactly the request whose
/// stated address is stale.
///
/// So this reading keeps the served address unless the stated one is an address this process
/// answers at — its own port, on a host its listeners are bound on — which is what lets a client
/// that reached a WILDCARD bind from another machine, or that dialled the loopback interface by
/// name, be announced the address it is already talking to rather than a spelling of it that
/// resolves somewhere else. An emulator served on no port at all ACCEPTS NOWHERE, so the base it
/// reports for itself is what stands, a host nothing resolves.
///
/// [`announced_bound_emulator_authority`] narrows the same first leg by HOST alone, for a stored
/// address handed to a later caller; this reading narrows it by the whole address, because what
/// it composes is dialled.
#[must_use]
pub fn announced_accepting_emulator_authority(
    parts: &::http::request::Parts,
    served_base: &str,
) -> String {
    let served = served_endpoint_authority(served_base);
    let reached = reached_emulator_endpoint_of_parts(parts).filter(|reached| {
        served
            .as_deref()
            .is_some_and(|served| accepts_a_connection_at(reached, served))
    });
    reached
        .or(served)
        .unwrap_or_else(|| url_authority(served_base).trim_end_matches('/').to_string())
}

/// Whether this process ACCEPTS A CONNECTION at `authority`, given the address it is SERVED at
/// (`served`, the authority [`served_endpoint_authority`] reads) — the reading behind
/// [`announced_accepting_emulator_authority`], and the one to ask of any address this emulator
/// is about to announce for a client to dial.
///
/// Both halves of the address have to hold, because both are dialled:
///
/// * the PORT is the one this process is served at, since a socket answers on the port it bound
///   and on no other — an authority naming another port, or naming none where this process is
///   served at one, names a socket nothing here accepts on;
/// * the HOST is one this process answers to: the host it is served at itself, or any host
///   naming the interface its listeners are bound on ([`host_names_the_bound_interface`]) —
///   the loopback interface by any of its spellings, the address an operator bound, or any host
///   at all under a wildcard bind, where the operator exposed the port deliberately.
#[must_use]
pub fn accepts_a_connection_at(authority: &str, served: &str) -> bool {
    addressed_port(Some(authority)) == addressed_port(Some(served))
        && (host_only(authority).eq_ignore_ascii_case(host_only(served))
            || host_names_the_bound_interface(authority))
}

/// The two readings above over what a request says about where the client reached this
/// emulator, so the composition behind both is stated once: `forwarded` is the endpoint a
/// forwarding FRONT END states the client dialled, `stated` the one the request states about
/// ITSELF, each where the reading takes it, and `served_base` the base this process reports for
/// itself.
///
/// Everything a front end states outranks everything the request states about itself, because a
/// front end that re-addresses a request to this process replaces the client's `Host` with its
/// own upstream: between the two endpoints stands the PORT of this emulator's front door that
/// front end states on a host of AWS's own ([`served_at_forwarded_port`]), and behind the
/// stated endpoint the same port read off the request's own address
/// ([`served_at_dialled_port`]). Behind all four stands the address this process is served at,
/// for a caller that stated nothing about where it dialled.
fn announced_authority_over(
    forwarded: Option<String>,
    stated: Option<String>,
    parts: &::http::request::Parts,
    served_base: &str,
) -> String {
    forwarded
        .or_else(|| served_at_forwarded_port(&parts.headers, served_base))
        .or(stated)
        .or_else(|| served_at_dialled_port(parts, served_base))
        .or_else(|| served_endpoint_authority(served_base))
        .unwrap_or_else(|| url_authority(served_base).trim_end_matches('/').to_string())
}

/// The scheme every address of THIS PROCESS is dialled over: each of its listeners presents a
/// certificate for it, which is why the base
/// [`::smithy_server_runtime::OperationContext::endpoint`] reports is always written with it.
pub const ANNOUNCED_SCHEME: &str = "https";

/// The BASE URL — `scheme://host[:port]`, no path — this emulator announces an address of its
/// own at, for the request `parts` on a process served at `served_base`: the authority
/// [`announced_emulator_authority`] reads, over the scheme that authority is dialled over, so
/// no service writes the composition out a second time.
///
/// The scheme is [`ANNOUNCED_SCHEME`] for every address of this process itself. For the ONE
/// address that is not — the one a forwarding FRONT END states the client dialled IT at
/// ([`forwarded_authority`]) — it is the scheme that front end states
/// ([`forwarded_scheme`]): the client reaches this process through it, so the scheme it
/// presents is the scheme that address is dialled over, and this process's own has nothing to
/// say about it. A front end that states no scheme, or one no address of this emulator is
/// dialled over, leaves [`ANNOUNCED_SCHEME`] standing.
///
/// Append the resource's own path to it. [`announced_emulator_authority`] is the same reading
/// for a member that carries the authority alone, without a scheme.
///
/// Services still carrying their own copy of this composition, to be MIGRATED onto it (they
/// predate it):
/// `services/service-com-amazonaws-marketplacediscovery-awsmarketplacediscovery/src/state/announced_address.rs`
/// and `services/service-com-amazonaws-geomaps-mapsservice/src/state/assets.rs`.
/// Nothing new inlines it again — call this module.
#[must_use]
pub fn announced_emulator_base(parts: &::http::request::Parts, served_base: &str) -> String {
    let authority = announced_emulator_authority(parts, served_base);
    let stated_by_the_front_end =
        forwarded_authority(&parts.headers).is_some_and(|forwarded| forwarded == authority);
    let scheme = match stated_by_the_front_end {
        true => forwarded_scheme(&parts.headers).unwrap_or(ANNOUNCED_SCHEME),
        false => ANNOUNCED_SCHEME,
    };
    format!("{scheme}://{authority}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the host announced as a name of this emulator's own is the host of the endpoint
    /// it is served at, with no port — and the loopback zone for a process served on no
    /// endpoint at all or reached at an address no client can dial a name at.
    ///
    /// The rows span the forms a served base takes: a loopback literal with a port, a name
    /// with another port, a name with no port, a routable address, both wildcard binds (which
    /// name no one interface), a bracketed IPv6 literal (which no hostname member can carry),
    /// the base of an emulator served on no port, and a base in a zone AWS serves.
    #[test]
    fn the_announced_dns_host_is_the_host_this_emulator_is_served_at() {
        let rows: &[(&str, &str, &str)] = &[
            ("a loopback literal", "https://127.0.0.1:9297", "127.0.0.1"),
            ("a name with a port", "https://localhost:39355", "localhost"),
            ("a name with no port", "https://emulator-host", "emulator-host"),
            (
                "a routable address",
                "https://198.51.100.7:8443",
                "198.51.100.7",
            ),
            ("the IPv4 wildcard bind", "https://0.0.0.0:9297", LOOPBACK_ZONE),
            ("the IPv6 wildcard bind", "https://[::]:9297", LOOPBACK_ZONE),
            ("a bracketed IPv6 literal", "https://[::1]:8443", LOOPBACK_ZONE),
            (
                "an emulator served on no port",
                ::smithy_server_runtime::UNSERVED_URL_BASE,
                LOOPBACK_ZONE,
            ),
            (
                "a base in a zone AWS serves",
                "https://dsql.us-west-2.on.aws",
                LOOPBACK_ZONE,
            ),
        ];
        for (case, base, want) in rows {
            let announced = announced_dns_host(base);
            assert_eq!(
                announced, *want,
                "case {case:?}: expected {want:?}, got {announced:?}"
            );
            assert!(
                is_announceable_host(&announced),
                "case {case:?}: expected a host a client can resolve and dial, got \
                 {announced:?}"
            );
        }
    }

    /// RULE: a value folded into one DNS label carries only the letters, digits and hyphens
    /// a label is written with, no hyphen at either end, at most the octets a label may
    /// hold, and no address delimiter — whatever the value it was folded from.
    #[test]
    fn a_value_folded_into_a_dns_label_carries_only_what_a_label_may() {
        // The rows span what the folding generalises over: a value that is already a label,
        // mixed case, the delimiters that would move a port or a path, characters no label
        // admits, hyphens at the ends, a value of nothing but such characters, and a value
        // longer than a label may be.
        let rows: &[(&str, &str, &str)] = &[
            ("a value that is already a label", "demo-1", "demo-1"),
            ("mixed case", "Demo-Cluster", "demo-cluster"),
            ("a port delimiter", "demo:9999", "demo-9999"),
            ("a path delimiter", "demo/../other", "demo----other"),
            ("characters no label admits", "my_demo cluster", "my-demo-cluster"),
            ("hyphens at the ends", "-demo-", "demo"),
            ("nothing a label admits", "__", ""),
            ("an empty value", "", ""),
        ];
        for (case, value, expected) in rows {
            let folded = dns_label(value);
            assert_eq!(
                &folded, expected,
                "case {case:?}: expected the label {expected:?}, got {folded:?}"
            );
            assert!(
                folded.len() <= MAX_DNS_LABEL_LENGTH
                    && !folded.starts_with('-')
                    && !folded.ends_with('-')
                    && folded
                        .bytes()
                        .all(|byte| byte.is_ascii_lowercase()
                            || byte.is_ascii_digit()
                            || byte == b'-'),
                "case {case:?}: expected a well-formed label, got {folded:?}"
            );
        }
        // A value longer than a label may be is clamped to the length one holds.
        let long = dns_label(&"a".repeat(MAX_DNS_LABEL_LENGTH * 2));
        assert_eq!(
            long.len(),
            MAX_DNS_LABEL_LENGTH,
            "case \"a value longer than a label\": expected {MAX_DNS_LABEL_LENGTH} octets, got \
             {long:?}"
        );
    }

    #[test]
    fn only_a_host_naming_the_bound_interface_is_admitted() {
        // The rows span what the reading generalises over, on the DEFAULT bind every test
        // runs under (loopback): the loopback literal with and without a port, the loopback
        // name, a bracketed IPv6 loopback literal, a userinfo-carrying authority, and the
        // routable hosts a browser could be made to address.
        let cases: &[(&str, bool)] = &[
            ("127.0.0.1", true),
            ("127.0.0.1:9297", true),
            ("localhost", true),
            ("localhost:9297", true),
            ("[::1]:9297", true),
            ("user@127.0.0.1:9297", true),
            ("attacker.example.com", false),
            ("10.0.0.7:9297", false),
            ("", false),
        ];
        for (host, expected) in cases {
            let admitted = host_names_the_bound_interface(host);
            assert_eq!(
                admitted, *expected,
                "case {host:?}: expected host_names_the_bound_interface {expected}, got \
                 {admitted}"
            );
        }
    }

    #[test]
    fn only_an_authority_carrying_a_port_of_the_bound_interface_is_a_bound_socket() {
        // The rows span what the composed reading generalises over, on the DEFAULT bind every
        // test runs under (loopback): the host's spelling (the loopback literal, the loopback
        // name, a bracketed IPv6 loopback literal, another address of the `127.0.0.0/8`
        // block), the port (present, absent, out of the range a TCP port is numbered in, not a
        // number at all), and a host this emulator answers nothing for with and without a
        // port.
        let cases: &[(&str, bool)] = &[
            ("127.0.0.1:9297", true),
            ("localhost:9297", true),
            ("LOCALHOST:9297", true),
            ("[::1]:9297", true),
            ("127.2.3.4:1", true),
            ("127.0.0.1:65535", true),
            ("127.0.0.1", false),
            ("localhost", false),
            ("127.0.0.1:0", false),
            ("127.0.0.1:65536", false),
            ("127.0.0.1:https", false),
            ("127.0.0.1:", false),
            ("example.com:9297", false),
            ("10.0.0.7:9297", false),
            ("123456789012.dkr.ecr.us-east-1.amazonaws.com:443", false),
            ("", false),
        ];
        for (authority, expected) in cases {
            let read = authority_names_a_bound_socket(authority);
            assert_eq!(
                read, *expected,
                "case {authority:?}: expected authority_names_a_bound_socket {expected}, got \
                 {read}"
            );
        }
    }

    #[test]
    fn a_request_target_carries_a_dot_segment_however_it_is_spelled() {
        // The rows span what the reading generalises over: ordinary paths, a dot and a
        // double-dot segment in the clear, their percent-encoded spellings in either case,
        // and a segment that merely contains a dot.
        let cases: &[(&str, bool)] = &[
            ("/", false),
            ("/a/b", false),
            ("/index.html", false),
            ("/a/./b", true),
            ("/../b", true),
            ("/a/%2e%2e/b", true),
            ("/a/%2E/b", true),
        ];
        for (path, expected) in cases {
            let read = carries_a_dot_segment(path);
            assert_eq!(
                read, *expected,
                "case {path:?}: expected {expected}, got {read}"
            );
        }
    }

    #[test]
    fn a_path_splits_into_its_first_segment_and_the_rest() {
        let cases: &[(&str, Option<(&str, &str)>)] = &[
            ("/a/b", Some(("a", "/b"))),
            ("/a", Some(("a", "/"))),
            ("/", Some(("", "/"))),
            ("/_aws/execute-api/x", Some(("_aws", "/execute-api/x"))),
            ("a/b", None),
        ];
        for (path, expected) in cases {
            let split = first_segment(path);
            assert_eq!(
                split, *expected,
                "case {path:?}: expected {expected:?}, got {split:?}"
            );
        }
    }

    #[test]
    fn a_request_reaches_an_endpoint_host_or_the_published_one() {
        // The rows span what the reading generalises over: the host a caller addressed,
        // a loopback endpoint with a port, a host-shaped value on the URI, a value no
        // host is shaped like, and a request naming no host at all.
        let published = "amplify.us-east-1.amazonaws.com";
        let cases: &[(&str, Option<&str>, &str)] = &[
            ("/apps", Some("amplify.us-east-1.amazonaws.com"), published),
            ("/apps", Some("127.0.0.1:9297"), "127.0.0.1:9297"),
            ("https://localhost:9297/apps", None, "localhost:9297"),
            ("/apps", Some("host with spaces"), published),
            ("/apps", None, published),
        ];
        for (uri, header, expected) in cases {
            let answered = reached_endpoint_host(uri, *header, "amplify", "us-east-1");
            assert_eq!(
                answered, *expected,
                "case ({uri:?}, {header:?}): expected {expected:?}, got {answered:?}"
            );
        }
    }

    #[test]
    fn a_request_reaches_the_emulator_endpoint_only_when_the_host_names_no_service() {
        // The rows span what the reading generalises over: every shape of address the
        // emulator's own endpoint takes (an IPv4 literal with and without a port, a
        // loopback name, a bracketed IPv6 literal), a host that names a service's own
        // endpoint, a host-shaped value on an absolute URI, a value no host is shaped
        // like, and a request naming no host at all.
        let cases: &[(&str, Option<&str>, Option<&str>)] = &[
            ("/apps", Some("127.0.0.1:9297"), Some("127.0.0.1:9297")),
            ("/apps", Some("127.0.0.1"), Some("127.0.0.1")),
            ("/apps", Some("localhost:9297"), Some("localhost:9297")),
            ("/apps", Some("[::1]:9297"), Some("[::1]:9297")),
            ("/apps", Some("s3.us-west-2.amazonaws.com"), None),
            ("https://localhost:9297/apps", None, Some("localhost:9297")),
            ("/apps", Some("host with spaces"), None),
            ("/apps", None, None),
        ];
        for (uri, header, expected) in cases {
            let answered = reached_emulator_endpoint(uri, *header);
            assert_eq!(
                answered.as_deref(),
                *expected,
                "case ({uri:?}, {header:?}): expected {expected:?}, got {answered:?}"
            );
            // The same reading off the request PARTS a handler is given, which is where
            // the two places a request carries its host are read from.
            let mut request = ::http::Request::builder().uri(*uri);
            if let Some(header) = header {
                request = request.header(::http::header::HOST, *header);
            }
            let parts = request
                .body(())
                .expect("the row is a well-formed request")
                .into_parts()
                .0;
            let from_parts = reached_emulator_endpoint_of_parts(&parts);
            assert_eq!(
                from_parts.as_deref(),
                *expected,
                "case ({uri:?}, {header:?}) off the parts: expected {expected:?}, got \
                 {from_parts:?}"
            );
        }
    }

    #[test]
    fn an_announced_authority_is_the_address_this_emulator_answers_the_caller_on() {
        // The rows span what the composition generalises over: the address a client reached
        // this emulator at (an IPv4 literal with a port, a loopback name, a bracketed IPv6
        // literal), what a forwarding front end states about that address, a caller that
        // addressed one of AWS's own hosts on a served emulator and on an unserved one, the
        // PORT such a caller dialled that host at (which is this emulator's front door, and
        // is nothing of the sort when it is the port that host's scheme serves), and a caller
        // that named no host at all in either case.
        type Row = (
            &'static str,
            &'static str,
            Option<&'static str>,
            &'static [(&'static str, &'static str)],
            &'static str,
        );
        let rows: &[Row] = &[
            (
                "a client on the loopback address",
                "https://127.0.0.1:9297",
                Some("127.0.0.1:9297"),
                &[],
                "127.0.0.1:9297",
            ),
            (
                "a client naming the loopback by name, on another port",
                "https://127.0.0.1:9297",
                Some("localhost:40305"),
                &[],
                "localhost:40305",
            ),
            (
                "a client on a bracketed IPv6 literal",
                "https://127.0.0.1:9297",
                Some("[::1]:8443"),
                &[],
                "[::1]:8443",
            ),
            (
                "a front end stating the address its client dialled",
                "https://127.0.0.1:9297",
                Some("127.0.0.1:9297"),
                &[
                    ("x-forwarded-host", "198.51.100.7"),
                    ("x-forwarded-port", "8443"),
                ],
                "198.51.100.7:8443",
            ),
            (
                "a caller that resolves AWS's own hosts, on a served emulator",
                "https://127.0.0.1:40305",
                Some("s3.us-west-2.amazonaws.com"),
                &[],
                "127.0.0.1:40305",
            ),
            (
                "a caller that dialled one of AWS's own hosts at this emulator's front door",
                "https://127.0.0.1:40305",
                Some("s3.us-west-2.amazonaws.com:43379"),
                &[],
                "127.0.0.1:43379",
            ),
            (
                "a front end that states the client dialled one of AWS's own hosts at a port",
                "https://emulator.test:8443",
                Some("polly.eu-west-1.amazonaws.com"),
                &[("x-forwarded-host", "polly.eu-west-1.amazonaws.com:33385")],
                "emulator.test:33385",
            ),
            (
                // The front end re-addressed the request to the socket this process is served
                // on, so the `Host` the client wrote is GONE and the one here is this
                // process's own upstream: the port the client dialled survives only in what
                // the front end states, and that is where the announcement is rooted.
                "a front end re-addressing to this process's socket, stating an AWS host and \
                 the port its client dialled",
                "https://127.0.0.1:40305",
                Some("127.0.0.1:40305"),
                &[
                    ("x-forwarded-host", "polly.eu-west-1.amazonaws.com"),
                    ("x-forwarded-port", "33385"),
                ],
                "127.0.0.1:33385",
            ),
            (
                "the same front end stating that port in the forwarded host itself",
                "https://127.0.0.1:40305",
                Some("127.0.0.1:40305"),
                &[("x-forwarded-host", "polly.eu-west-1.amazonaws.com:33385")],
                "127.0.0.1:33385",
            ),
            (
                // Nothing of this emulator's front door is stated: AWS serves its own hosts at
                // the default port of their scheme, so the upstream address stands.
                "a front end stating an AWS host at the port its scheme serves",
                "https://127.0.0.1:40305",
                Some("127.0.0.1:40305"),
                &[
                    ("x-forwarded-host", "polly.eu-west-1.amazonaws.com"),
                    ("x-forwarded-port", "443"),
                ],
                "127.0.0.1:40305",
            ),
            (
                "a caller that dialled one of AWS's own hosts at the port its scheme serves",
                "https://127.0.0.1:40305",
                Some("s3.us-west-2.amazonaws.com:443"),
                &[],
                "127.0.0.1:40305",
            ),
            (
                "a caller naming no host, on an emulator served at a name",
                "https://emulator.test:8443",
                None,
                &[],
                "emulator.test:8443",
            ),
            (
                "a caller that resolves AWS's own hosts, on an unserved emulator",
                ::smithy_server_runtime::UNSERVED_URL_BASE,
                Some("s3.us-west-2.amazonaws.com"),
                &[],
                "emulator.invalid",
            ),
            (
                "a port dialled on one of AWS's own hosts, on an unserved emulator",
                ::smithy_server_runtime::UNSERVED_URL_BASE,
                Some("s3.us-west-2.amazonaws.com:43379"),
                &[],
                "emulator.invalid",
            ),
            (
                "a caller naming no host, on an unserved emulator",
                ::smithy_server_runtime::UNSERVED_URL_BASE,
                None,
                &[],
                "emulator.invalid",
            ),
        ];
        for (case, served_base, header, stated, expected) in rows {
            let mut request = ::http::Request::builder().uri("/CreateChannel");
            if let Some(header) = header {
                request = request.header(::http::header::HOST, *header);
            }
            for (name, value) in *stated {
                request = request.header(*name, *value);
            }
            let parts = request
                .body(())
                .expect("the row is a well-formed request")
                .into_parts()
                .0;
            let announced = announced_emulator_authority(&parts, served_base);
            assert_eq!(
                &announced, expected,
                "case {case:?}: expected {expected:?}, got {announced:?}"
            );
            assert!(
                !announced.contains("://") && !announced.contains('/'),
                "case {case:?}: an announced authority carries no scheme and no path, got \
                 {announced:?}"
            );
        }
    }

    /// RULE: the address published for a resource's own core listener is an address that
    /// socket accepts a connection at and the caller can route to — the single address the
    /// core bound it on, and, where that bind took every address of the machine, the host the
    /// provisioning request reached this emulator at — always on that listener's own port.
    #[test]
    fn a_published_listener_address_is_one_the_socket_answers_at_and_the_caller_reaches() {
        // The rows span what the composition generalises over: the bind forms the core makes
        // (the loopback default, a routable address the operator exposed, an IPv6 bind, and
        // the IPv4 and IPv6 binds that take every address of the machine) crossed with the
        // address the caller reached this emulator at (loopback, the loopback by name, another
        // of the machine's addresses, one stated by a front end, and none at all).
        type Row = (&'static str, &'static str, &'static str, u16, Option<&'static str>, &'static str);
        let rows: &[Row] = &[
            (
                "the interface the core binds by default, reached over loopback",
                "127.0.0.1:40305",
                "127.0.0.1",
                40305,
                Some("127.0.0.1:9297"),
                "127.0.0.1:40305",
            ),
            (
                "a socket bound on one address, reached at another",
                "10.0.147.117:40305",
                "10.0.147.117",
                40305,
                Some("127.0.0.1:9297"),
                "10.0.147.117:40305",
            ),
            (
                "a socket bound on one address, reached at that address",
                "10.0.147.117:40305",
                "10.0.147.117",
                40305,
                Some("10.0.147.117:9297"),
                "10.0.147.117:40305",
            ),
            (
                "an IPv6 bind on one address",
                "[::1]:40305",
                "::1",
                40305,
                Some("[::1]:9297"),
                "[::1]:40305",
            ),
            (
                "every address of the machine, reached over loopback",
                "127.0.0.1:40305",
                "0.0.0.0",
                40305,
                Some("127.0.0.1:9297"),
                "127.0.0.1:40305",
            ),
            (
                "every address of the machine, reached by the loopback name",
                "127.0.0.1:40305",
                "0.0.0.0",
                40305,
                Some("localhost:9297"),
                "localhost:40305",
            ),
            (
                "every address of the machine, reached at a routable address of it",
                "127.0.0.1:40305",
                "0.0.0.0",
                40305,
                Some("198.51.100.7:9297"),
                "198.51.100.7:40305",
            ),
            (
                "every IPv6 address of the machine, reached at one of them",
                "[::1]:40305",
                "::",
                40305,
                Some("[2001:db8::7]:9297"),
                "[2001:db8::7]:40305",
            ),
            (
                "every address of the machine, reached at no address of its own",
                "127.0.0.1:40305",
                "0.0.0.0",
                40305,
                None,
                "127.0.0.1:40305",
            ),
        ];
        for (case, dialable, bind_host, port, reached, expected) in rows {
            let published = published_authority_of(dialable, bind_host, *port, *reached);
            assert_eq!(
                &published, expected,
                "case {case:?}: expected {expected:?}, got {published:?}"
            );
            assert_eq!(
                addressed_port(Some(published.as_str())),
                Some(i32::from(*port)),
                "case {case:?}: a published address carries the port the listener answers on, \
                 got {published:?}"
            );
        }
    }

    #[test]
    fn an_endpoint_base_reads_as_the_authority_a_client_dials() {
        // The rows span the bases `OperationContext::endpoint` reports: the unserved
        // base, a loopback bind with a port, a bracketed IPv6 bind, a name, and a value
        // that is an authority already.
        let cases: &[(&str, &str)] = &[
            ("https://emulator.invalid", "emulator.invalid"),
            ("https://127.0.0.1:39355", "127.0.0.1:39355"),
            ("https://[::1]:9297", "[::1]:9297"),
            ("http://localhost:9297", "localhost:9297"),
            ("127.0.0.1:9297", "127.0.0.1:9297"),
        ];
        for (base, expected) in cases {
            let authority = url_authority(base);
            assert_eq!(
                authority, *expected,
                "case {base:?}: expected {expected:?}, got {authority:?}"
            );
        }
    }

    #[test]
    fn an_announced_uri_reads_as_the_authority_it_names_in_either_uri_form() {
        // The rows span both forms a URI writes an authority in and what can follow it: an
        // authority after the `//` marker (with and without a path, a query or a trailing
        // slash), an authority directly after the scheme's colon (the `turn:`/`turns:` form
        // RFC 7065 fixes, with and without a port, with a bracketed IPv6 literal and with a
        // transport parameter), a bare authority that names no scheme at all (whose own colon
        // precedes a port, not a scheme), and a value that names nothing.
        let cases: &[(&str, &str)] = &[
            ("https://127.0.0.1:9297", "127.0.0.1:9297"),
            ("https://127.0.0.1:9297/", "127.0.0.1:9297"),
            ("https://[::1]:9443/a/b?q=1", "[::1]:9443"),
            ("wss://localhost:39355", "localhost:39355"),
            ("turn:127.0.0.1:9297?transport=udp", "127.0.0.1:9297"),
            ("turns:127.0.0.1:9297?transport=tcp", "127.0.0.1:9297"),
            ("turn:[::1]:9297?transport=udp", "[::1]:9297"),
            ("turn:localhost?transport=udp", "localhost"),
            ("stun:stun.example.localhost:3478", "stun.example.localhost:3478"),
            ("127.0.0.1:9297", "127.0.0.1:9297"),
            ("localhost:443", "localhost:443"),
            ("[::1]:9297", "[::1]:9297"),
            ("localhost", "localhost"),
            ("", ""),
        ];
        for (uri, expected) in cases {
            let authority = announced_uri_authority(uri);
            assert_eq!(
                authority, *expected,
                "case {uri:?}: expected the announced authority {expected:?}, got {authority:?}"
            );
        }
    }

    #[test]
    fn an_announced_uri_is_judged_by_the_host_its_authority_names() {
        // The judgements an announced address is made by read the HOST of the authority this
        // reading returns, so the rows pair a URI in each form with the host it names and
        // whether that host is this machine's loopback interface.
        let cases: &[(&str, &str, bool)] = &[
            ("turn:127.0.0.1:9297?transport=udp", "127.0.0.1", true),
            ("turns:localhost:9297?transport=tcp", "localhost", true),
            ("turn:[::1]:9297?transport=udp", "[::1]", true),
            (
                "turn:3-14-15-92.t-abcdef12.kinesisvideo.us-west-2.amazonaws.com:443?transport=udp",
                "3-14-15-92.t-abcdef12.kinesisvideo.us-west-2.amazonaws.com",
                false,
            ),
            ("https://127.0.0.1:9297", "127.0.0.1", true),
            ("wss://10.0.0.7:8443", "10.0.0.7", false),
        ];
        for (uri, expected_host, loopback) in cases {
            let host = host_only(announced_uri_authority(uri));
            assert_eq!(
                host, *expected_host,
                "case {uri:?}: expected the host {expected_host:?}, got {host:?}"
            );
            assert_eq!(
                names_the_loopback_interface(host),
                *loopback,
                "case {uri:?}: expected names_the_loopback_interface({host:?}) to be {loopback}"
            );
            assert_eq!(
                addresses_an_aws_endpoint(host),
                host.ends_with("amazonaws.com"),
                "case {uri:?}: an AWS endpoint host must be read as one, got {host:?}"
            );
        }
    }

    #[test]
    fn a_served_base_reads_as_the_authority_only_when_the_emulator_is_served() {
        // The rows span the bases `OperationContext::endpoint` reports: the unserved base
        // (served on no port at all), a loopback bind with a port, a bracketed IPv6 bind, a
        // name, a base carrying a trailing slash, and a value no host is shaped like.
        let cases: &[(&str, Option<&str>)] = &[
            (::smithy_server_runtime::UNSERVED_URL_BASE, None),
            ("https://127.0.0.1:39355", Some("127.0.0.1:39355")),
            ("https://[::1]:9297", Some("[::1]:9297")),
            ("http://localhost:9297", Some("localhost:9297")),
            ("https://127.0.0.1:9297/", Some("127.0.0.1:9297")),
            ("https://host with spaces", None),
        ];
        for (base, expected) in cases {
            let authority = served_endpoint_authority(base);
            assert_eq!(
                authority.as_deref(),
                *expected,
                "case {base:?}: expected {expected:?}, got {authority:?}"
            );
        }
    }

    #[test]
    fn a_services_regional_endpoint_names_the_service_and_the_region() {
        // The rows span what the reading generalises over: the endpoint prefixes of
        // services whose prefix is their name, one that is not (`logs`), one carrying a
        // hyphen, and the regions of several partitions — the name is the service's own
        // prefix, the region, and the zone AWS publishes its endpoints in.
        let cases: &[(&str, &str, &str)] = &[
            ("dynamodb", "us-west-2", "dynamodb.us-west-2.amazonaws.com"),
            ("dynamodb", "us-east-1", "dynamodb.us-east-1.amazonaws.com"),
            ("logs", "eu-central-1", "logs.eu-central-1.amazonaws.com"),
            (
                "elasticbeanstalk",
                "ap-southeast-2",
                "elasticbeanstalk.ap-southeast-2.amazonaws.com",
            ),
            (
                "api.ecr",
                "us-gov-west-1",
                "api.ecr.us-gov-west-1.amazonaws.com",
            ),
        ];
        for (prefix, region, expected) in cases {
            let host = service_endpoint_host(prefix, region);
            assert_eq!(
                host, *expected,
                "case ({prefix:?}, {region:?}): expected {expected:?}, got {host:?}"
            );
            assert!(
                addresses_an_aws_endpoint(&host),
                "case ({prefix:?}, {region:?}): a regional endpoint name sits in a zone AWS \
                 publishes endpoints in, got {host:?}"
            );
        }
    }

    #[test]
    fn an_endpoint_named_for_another_partitions_region_sits_in_that_partitions_zone() {
        // The rows span the partitions a Region code names: the commercial one (which no
        // prefix names), China, GovCloud — whose endpoints sit in the commercial zone — and
        // each of the four isolated partitions, plus a Region read off a credential scope in
        // another case. The suffixes are the `dnsSuffix` each partition publishes in the AWS
        // SDK partition metadata (`endpoints.json`).
        let cases: &[(&str, &str)] = &[
            ("us-west-2", "rds.us-west-2.amazonaws.com"),
            ("eu-central-1", "rds.eu-central-1.amazonaws.com"),
            ("cn-north-1", "rds.cn-north-1.amazonaws.com.cn"),
            ("cn-northwest-1", "rds.cn-northwest-1.amazonaws.com.cn"),
            ("eusc-de-east-1", "rds.eusc-de-east-1.amazonaws.eu"),
            ("us-gov-west-1", "rds.us-gov-west-1.amazonaws.com"),
            ("us-iso-east-1", "rds.us-iso-east-1.c2s.ic.gov"),
            ("us-isob-east-1", "rds.us-isob-east-1.sc2s.sgov.gov"),
            ("us-isof-south-1", "rds.us-isof-south-1.csp.hci.ic.gov"),
            ("eu-isoe-west-1", "rds.eu-isoe-west-1.cloud.adc-e.uk"),
            ("CN-NORTH-1", "rds.CN-NORTH-1.amazonaws.com.cn"),
        ];
        for (region, expected) in cases {
            let host = partition_service_endpoint_host("rds", region);
            assert_eq!(
                host, *expected,
                "case {region:?}: expected {expected:?}, got {host:?}"
            );
        }
        // A Region of the commercial partition is named exactly as the one-partition reading
        // names it, so the two cannot disagree where both apply.
        for region in ["us-west-2", "ap-southeast-4", "us-gov-east-1"] {
            assert_eq!(
                partition_service_endpoint_host("dynamodb", region),
                service_endpoint_host("dynamodb", region),
                "case {region:?}: a Region whose partition publishes the commercial zone is \
                 named the same by both readings"
            );
        }
    }

    #[test]
    fn an_announced_zone_is_one_this_emulator_answers_in() {
        // The rows span what the reading generalises over: the addresses this emulator is
        // reached at (an IPv4 literal with and without a port, an IPv6 literal, bracketed
        // and carrying a zone id, the loopback name), the names an operator serves it at
        // (one label and several, in either case), a host AWS publishes its own endpoints
        // at — which is never this emulator's zone — and an authority naming no host.
        let cases: &[(&str, &str)] = &[
            ("127.0.0.1:9297", "localhost"),
            ("127.0.0.1", "localhost"),
            ("[::1]:9297", "localhost"),
            ("[fe80::1%eth0]:9297", "localhost"),
            ("localhost:9297", "localhost"),
            ("emulator.internal:8443", "emulator.internal"),
            ("Emulator.Internal", "emulator.internal"),
            ("emulator", "emulator"),
            ("dynamodb.us-west-2.amazonaws.com", "localhost"),
            ("s3.cn-north-1.amazonaws.com.cn:443", "localhost"),
            ("lambda.us-east-1.api.aws", "localhost"),
            ("", "localhost"),
        ];
        for (authority, expected) in cases {
            let zone = announced_zone_of_authority(authority);
            assert_eq!(
                zone, *expected,
                "case {authority:?}: expected the zone {expected:?}, got {zone:?}"
            );
        }
    }

    /// RULE: the authority a plane is announced at to the client that DIALS it is the authority
    /// of the socket answering it, with a loopback literal (and a host AWS publishes its own
    /// endpoints at) spelled as the name RFC 6761 reserves for the interface this emulator's
    /// listeners are bound on, the port kept, and no label ever prefixed.
    #[test]
    fn an_announced_dialable_authority_is_the_answering_sockets_in_a_spelling_a_resolver_answers()
    {
        // The rows span what the reading generalises over: both loopback literals, a bracketed
        // IPv6 loopback literal, a loopback authority naming no port, the reserved name itself,
        // a name an operator serves this emulator under, an address literal of another
        // interface, a host AWS publishes its own endpoints at, and an authority naming a port
        // no socket can carry.
        let cases: &[(&str, &str)] = &[
            ("127.0.0.1:36119", "localhost:36119"),
            ("127.0.0.53:9297", "localhost:9297"),
            ("[::1]:34947", "localhost:34947"),
            ("127.0.0.1", "localhost"),
            ("localhost:40305", "localhost:40305"),
            ("emulator.internal:8443", "emulator.internal:8443"),
            ("198.51.100.7:8443", "198.51.100.7:8443"),
            ("ivs.us-east-1.amazonaws.com", "localhost"),
            ("ivs.us-east-1.amazonaws.com:1935", "localhost:1935"),
            ("127.0.0.1:99999", "127.0.0.1:99999"),
        ];
        for (authority, expected) in cases {
            let announced = announced_dialable_authority(authority);
            assert_eq!(
                announced, *expected,
                "case {authority:?}: expected the announced authority {expected:?}, got \
                 {announced:?}"
            );
            let host = host_only(&announced);
            assert!(
                !addresses_an_aws_endpoint(host),
                "case {authority:?}: an announced authority names no endpoint of AWS's own, got \
                 {announced:?}"
            );
            assert!(
                !host.to_ascii_lowercase().ends_with(&format!(".{LOOPBACK_ZONE}")),
                "case {authority:?}: an announced authority prefixes no label to the reserved \
                 name, got {announced:?}"
            );
        }
    }

    /// RULE: the authority a request states for the endpoint a URL names — its `Host` — is
    /// that URL's host and port, without the userinfo the field excludes and without a port
    /// that is the scheme's own default.
    #[test]
    fn the_stated_authority_of_a_url_is_its_host_and_a_port_the_scheme_does_not_default() {
        // The rows span what the rule generalises over: whether the URL names a port at all,
        // whether the port it names is the scheme's default (over each of the two schemes
        // that fix one, and a scheme that fixes none), the FORM of the host (a name, an IPv4
        // literal, a bracketed IPv6 literal), a URL carrying userinfo beside each of those,
        // and the values naming no authority at all.
        let cases: &[(&str, Option<&str>)] = &[
            ("https://backend.example.test/x", Some("backend.example.test")),
            (
                "https://backend.example.test:8443/x",
                Some("backend.example.test:8443"),
            ),
            ("https://backend.example.test:443/x", Some("backend.example.test")),
            ("http://backend.example.test:80/x", Some("backend.example.test")),
            (
                "http://backend.example.test:443/x",
                Some("backend.example.test:443"),
            ),
            (
                "https://backend.example.test:80/x",
                Some("backend.example.test:80"),
            ),
            // A scheme with no default of its own: every port it names is part of the address.
            ("ws://backend.example.test:443/x", Some("backend.example.test:443")),
            ("https://127.0.0.1:36731/x", Some("127.0.0.1:36731")),
            ("https://127.0.0.1:443/x", Some("127.0.0.1")),
            ("https://[::1]:40127/x", Some("[::1]:40127")),
            ("https://[::1]:443/x", Some("[::1]")),
            // The userinfo a `Host` field excludes, with and without a port beside it.
            ("https://user:secret@backend.example.test/x", Some("backend.example.test")),
            (
                "https://user:secret@backend.example.test:8443/x",
                Some("backend.example.test:8443"),
            ),
            (
                "https://user:secret@backend.example.test:443/x",
                Some("backend.example.test"),
            ),
            // The case of a scheme is not part of it.
            ("HTTPS://backend.example.test:443/x", Some("backend.example.test")),
            // Nothing to state: no authority, and a userinfo with no host after it.
            ("https:///x", None),
            ("/x", None),
            ("https://user@/x", None),
            ("", None),
        ];
        for (url, expected) in cases {
            let stated = stated_authority_of_url(url);
            assert_eq!(
                stated.as_deref(),
                *expected,
                "case {url:?}: expected the stated authority {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a host naming this machine's loopback interface resolves to the address it names
    /// where it IS one of that interface's addresses, and to the address this emulator serves
    /// on for every other spelling of it; every other host resolves to nothing here.
    ///
    /// The rows span what the rule generalises over: the served address itself, another
    /// address of the interface, a literal carrying a port and a rooted one, the reserved name
    /// and names under its zone, and the hosts outside the class — a routable address and a
    /// name of another zone.
    #[test]
    fn a_host_of_the_loopback_interface_resolves_to_the_address_it_stands_for() {
        // (the host, the address it resolves to)
        let cases: &[(&str, Option<::std::net::Ipv4Addr>)] = &[
            ("127.0.0.1", Some(SERVED_LOOPBACK_ADDRESS)),
            ("127.0.0.2", Some(::std::net::Ipv4Addr::new(127, 0, 0, 2))),
            (
                "127.0.0.53:9297",
                Some(::std::net::Ipv4Addr::new(127, 0, 0, 53)),
            ),
            ("127.0.0.9.", Some(::std::net::Ipv4Addr::new(127, 0, 0, 9))),
            ("localhost", Some(SERVED_LOOPBACK_ADDRESS)),
            ("LOCALHOST:8443", Some(SERVED_LOOPBACK_ADDRESS)),
            ("db.localhost", Some(SERVED_LOOPBACK_ADDRESS)),
            ("::1", Some(SERVED_LOOPBACK_ADDRESS)),
            ("10.0.0.1", None),
            ("rds.us-west-2.amazonaws.com", None),
            ("", None),
        ];
        for (host, expected) in cases {
            let answered = loopback_address_of(host);
            assert_eq!(
                answered, *expected,
                "case {host:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }

    /// RULE: a host naming the interface this emulator serves its endpoints on resolves, for a
    /// client INSIDE a VPC, to the globally routable address that interface is reached at there
    /// — never to an address of the loopback interface, which from any VPC is the querying
    /// client's own machine — and that address is read back as this emulator's own; every other
    /// host resolves to nothing here.
    ///
    /// The rows span what the reading generalises over: the served address itself, another
    /// address of the same interface, a literal carrying a port and a rooted one, the reserved
    /// name and names under its zone, an IPv6 literal bracketed and bare (answered in its own
    /// family), and the hosts outside the class — a routable address and a name of another zone.
    #[test]
    fn a_host_of_the_served_interface_resolves_to_a_routable_address_inside_a_vpc() {
        let v4 = ::std::net::IpAddr::V4(IN_VPC_SERVED_ADDRESS);
        let v6 = ::std::net::IpAddr::V6(IN_VPC_SERVED_ADDRESS_V6);
        // (case, the host, the address a client inside a VPC is answered)
        let rows: &[(&str, &str, Option<::std::net::IpAddr>)] = &[
            ("the served address itself", "127.0.0.1", Some(v4)),
            ("another address of the interface", "127.0.0.2", Some(v4)),
            ("a literal carrying a port", "127.0.0.53:9297", Some(v4)),
            ("a rooted literal", "127.0.0.9.", Some(v4)),
            ("the reserved name", "localhost", Some(v4)),
            ("the reserved name in another case", "LOCALHOST:8443", Some(v4)),
            ("a name under the reserved zone", "db.localhost", Some(v4)),
            (
                "a name a service announced an endpoint under",
                "a1b2c3.lambda-url.us-west-2.localhost",
                Some(v4),
            ),
            ("a bare IPv6 literal", "::1", Some(v6)),
            ("a bracketed IPv6 literal with a port", "[::1]:9297", Some(v6)),
            ("a routable address of another host", "10.0.0.1", None),
            ("a name of another zone", "rds.us-west-2.amazonaws.com", None),
            ("no host at all", "", None),
        ];
        for (case, host, expected) in rows {
            let answered = in_vpc_served_address_of(host);
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected {expected:?} for {host:?}, got {answered:?}"
            );
            // Every address answered here is read back as this emulator's own, which is what
            // lets a client that dials what it resolved reach the plane it was answered for.
            let dialled = answered
                .map(|address| names_the_in_vpc_served_address(&address.to_string()))
                .unwrap_or_default();
            assert_eq!(
                dialled,
                expected.is_some(),
                "case {case:?}: expected the answer to be read back as this emulator's, got \
                 {answered:?}"
            );
        }
        // The addresses OUTSIDE the class are not read back as this emulator's: a client
        // dialling one of them is dialling somebody else's host.
        for (case, host) in [
            ("the loopback address", "127.0.0.1"),
            ("the IPv6 loopback address", "[::1]"),
            ("a routable address of another host", "3.0.0.8"),
        ] {
            assert!(
                !names_the_in_vpc_served_address(host),
                "case {case:?}: expected {host:?} not to name this emulator's in-VPC address"
            );
        }
    }

    #[test]
    fn a_host_names_this_machines_loopback_interface_when_it_is_a_spelling_of_it() {
        // The rows span what the reading generalises over: the loopback literals and the
        // loopback name the core answers for, the names a service ANNOUNCES under the
        // loopback zone (one label and several, in either case, rooted, and carrying a
        // port), and the hosts that name another interface — a routable address, an
        // operator's own name, a zone AWS serves, and a name that only CONTAINS the zone
        // without being under it.
        let cases: &[(&str, bool)] = &[
            ("127.0.0.1", true),
            ("127.0.0.1:9297", true),
            ("127.0.0.53", true),
            ("::1", true),
            ("[::1]:9297", true),
            ("localhost", true),
            ("LOCALHOST:8443", true),
            ("db.localhost", true),
            ("emu-x.cluster-ro-abcdefghijkl.us-west-2.rds.localhost", true),
            ("emu-x.cluster-abcdefghijkl.us-west-2.rds.localhost:5432", true),
            ("Deviceadvisor.IOT.us-west-2.localhost.", true),
            ("10.0.0.1", false),
            ("192.168.1.10:9297", false),
            ("emulator.internal", false),
            ("rds.us-west-2.amazonaws.com", false),
            ("localhost.example.com", false),
            ("notlocalhost", false),
            ("", false),
        ];
        for (host, expected) in cases {
            let answered = names_the_loopback_interface(host);
            assert_eq!(
                answered, *expected,
                "case {host:?}: expected names_the_loopback_interface {expected}, got \
                 {answered}"
            );
        }
    }

    #[test]
    fn a_listeners_address_is_written_as_a_url_parses_it() {
        // The rows span the bind addresses a core listener reports: an IPv4 literal, an
        // IPv6 literal (bracketed here), one already bracketed, and a name.
        let cases: &[(&str, u16, &str)] = &[
            ("127.0.0.1", 9297, "127.0.0.1:9297"),
            ("::1", 9297, "[::1]:9297"),
            ("[::1]", 8443, "[::1]:8443"),
            ("localhost", 443, "localhost:443"),
        ];
        for (host, port, expected) in cases {
            let authority = host_port_authority(host, *port);
            assert_eq!(
                authority, *expected,
                "case ({host:?}, {port}): expected {expected:?}, got {authority:?}"
            );
        }
    }

    #[test]
    fn a_request_names_the_host_its_client_stated_and_addresses_the_one_it_was_sent_to() {
        // The rows span where a host can travel and what each of the two readings answers
        // for it: the header, an absolute-form target with and without a path or query, an
        // empty header falling back to the target, a request naming no host at all, the
        // RELAYED request where the two disagree (the target names the next hop, the header
        // the host the relay's own client addressed), and an origin-form target carrying
        // `://` of its own, which names no authority at all.
        // (the target, the `Host` header, the host NAMED, the authority SENT TO)
        type Row = (&'static str, Option<&'static str>, Option<&'static str>, Option<&'static str>);
        let cases: &[Row] = &[
            (
                "/apps/d1",
                Some("main.d1.amplifyapp.com"),
                Some("main.d1.amplifyapp.com"),
                Some("main.d1.amplifyapp.com"),
            ),
            (
                "https://main.d1.amplifyapp.com/index.html",
                None,
                Some("main.d1.amplifyapp.com"),
                Some("main.d1.amplifyapp.com"),
            ),
            ("https://127.0.0.1:9297", None, Some("127.0.0.1:9297"), Some("127.0.0.1:9297")),
            (
                "https://host.example/p?q=a://b",
                None,
                Some("host.example"),
                Some("host.example"),
            ),
            (
                "https://host.example/p",
                Some(""),
                Some("host.example"),
                Some("host.example"),
            ),
            ("/apps/d1", None, None, None),
            (
                "http://origin.example:8080/object.txt",
                Some("d111111abcdef8.cloudfront.net"),
                Some("d111111abcdef8.cloudfront.net"),
                Some("origin.example:8080"),
            ),
            (
                "https://origin.example",
                Some("127.0.0.1:34567"),
                Some("127.0.0.1:34567"),
                Some("origin.example"),
            ),
            (
                "/redirect?to=https://attacker.example/x",
                Some("cdn.example.com"),
                Some("cdn.example.com"),
                Some("cdn.example.com"),
            ),
            ("/redirect?to=https://attacker.example/x", None, None, None),
            (
                "1http://host.example/p",
                Some("cdn.example.com"),
                Some("cdn.example.com"),
                Some("cdn.example.com"),
            ),
        ];
        for (uri, header, named, sent_to) in cases {
            let answered = addressed_host(uri, *header);
            assert_eq!(
                answered.as_deref(),
                *named,
                "case ({uri:?}, {header:?}): expected the host named {named:?}, got \
                 {answered:?}"
            );
            let answered = addressed_authority(uri, *header);
            assert_eq!(
                answered, *sent_to,
                "case ({uri:?}, {header:?}): expected the authority addressed {sent_to:?}, \
                 got {answered:?}"
            );
        }
    }

    #[test]
    fn a_host_is_an_aws_endpoint_only_inside_a_zone_aws_publishes_endpoints_in() {
        // The rows span every suffix the list carries, each with and without a port or a
        // deeper label, against the hosts that are NOT AWS's: an ordinary operator
        // hostname, a single-label name, a loopback address, a bracketed IPv6 literal, a
        // host that merely CONTAINS a suffix without ending in it, and a host whose name
        // is the suffix itself with no service label in front of it.
        let cases: &[(&str, bool)] = &[
            ("iam.amazonaws.com", true),
            ("s3.us-west-2.amazonaws.com", true),
            ("S3.US-WEST-2.AMAZONAWS.COM", true),
            ("portal.sso.us-east-1.amazonaws.com:443", true),
            ("dynamodb.cn-north-1.amazonaws.com.cn", true),
            ("lambda.us-east-1.api.aws", true),
            ("console.us-east-1.on.aws", true),
            ("user@s3.us-west-2.amazonaws.com:8443", true),
            ("emulator.corp.local", false),
            ("host.docker.internal:9297", false),
            ("aws:9297", false),
            ("localhost:9297", false),
            ("127.0.0.1:9297", false),
            ("[::1]:9297", false),
            ("amazonaws.com.evil.example", false),
            ("amazonaws.com", false),
            ("", false),
        ];
        for (host, expected) in cases {
            let answered = addresses_an_aws_endpoint(host);
            assert_eq!(
                answered, *expected,
                "case {host:?}: expected addresses_an_aws_endpoint {expected}, got {answered}"
            );
        }
    }

    #[test]
    fn a_host_reads_as_a_name_a_port_and_whether_it_names_a_service() {
        // The rows span what the reading generalises over: a published resource host, a
        // service endpoint, every shape of loopback address, and userinfo.
        let cases: &[(&str, &str, Option<i32>, bool)] = &[
            (
                "my-alb-123.us-west-2.elb.amazonaws.com",
                "my-alb-123.us-west-2.elb.amazonaws.com",
                None,
                true,
            ),
            (
                "my-alb-123.us-west-2.elb.amazonaws.com:8080",
                "my-alb-123.us-west-2.elb.amazonaws.com",
                Some(8080),
                true,
            ),
            ("127.0.0.1:9297", "127.0.0.1", Some(9297), false),
            ("localhost:9297", "localhost", Some(9297), false),
            ("[::1]:9297", "[::1]", Some(9297), false),
            ("[::1]", "[::1]", None, false),
            ("user@s3.us-west-2.amazonaws.com", "s3.us-west-2.amazonaws.com", None, true),
        ];
        for (host, name, port, service) in cases {
            assert_eq!(
                host_only(host),
                *name,
                "case {host:?}: expected the name {name:?}, got {:?}",
                host_only(host)
            );
            assert_eq!(
                addressed_port(Some(host)),
                *port,
                "case {host:?}: expected the port {port:?}, got {:?}",
                addressed_port(Some(host))
            );
            assert_eq!(
                names_a_service(host),
                *service,
                "case {host:?}: expected names_a_service {service}, got {}",
                names_a_service(host)
            );
        }
    }

    /// The base URL a router that is served on no port at all reports.
    const UNSERVED: &str = ::smithy_server_runtime::UNSERVED_URL_BASE;

    /// One row of the own-address table: the `Host` the request carried, the base the
    /// router is served at, and the host and port the reading must answer.
    type OwnAddressRow = (&'static str, &'static str, Option<(&'static str, u16)>);

    #[test]
    fn the_emulators_own_address_is_read_as_a_host_and_a_port() {
        // The rows span what the reading generalises over: the loopback literal with and
        // without a port, the loopback NAME, a bracketed IPv6 literal (whose own colons live
        // inside its brackets), and a request that addressed one of AWS's own hosts — the
        // caller that resolves them, so the SERVED base answers instead, or nothing does, and
        // the one that dialled such a host at this emulator's own front door, whose PORT is
        // what it reached and is reported with the host this process is served at.
        let cases: &[OwnAddressRow] = &[
            ("127.0.0.1:9297", UNSERVED, Some(("127.0.0.1", 9297))),
            ("127.0.0.1", UNSERVED, Some(("127.0.0.1", IMPLICIT_HTTPS_PORT))),
            ("localhost:41509", UNSERVED, Some(("localhost", 41509))),
            ("[::1]:38001", UNSERVED, Some(("[::1]", 38001))),
            (
                "rds.us-east-1.amazonaws.com",
                "https://127.0.0.1:35117",
                Some(("127.0.0.1", 35117)),
            ),
            (
                "rds.us-east-1.amazonaws.com:43379",
                "https://127.0.0.1:35117",
                Some(("127.0.0.1", 43379)),
            ),
            ("rds.us-east-1.amazonaws.com", UNSERVED, None),
            ("rds.us-east-1.amazonaws.com:43379", UNSERVED, None),
        ];

        for (host, served_base, expected) in cases {
            let request = ::http::Request::builder()
                .uri("/")
                .header(::http::header::HOST, *host)
                .body(())
                .expect("the request builds");
            let (parts, ()) = request.into_parts();
            let answered = reached_emulator_host_and_port(&parts, served_base);
            let expected = expected.map(|(host, port)| (host.to_string(), port));
            assert_eq!(
                answered, expected,
                "case {host:?} served at {served_base:?}: expected {expected:?}, got \
                 {answered:?}"
            );
        }
    }

    /// One row of the forwarded-address table: the headers a request carries, the authority
    /// the reading must answer, the scheme it must answer, and the endpoint a request with
    /// those headers reached this emulator at.
    type ForwardedRow = (
        &'static str,
        &'static [(&'static str, &'static str)],
        Option<&'static str>,
        Option<&'static str>,
        Option<&'static str>,
    );

    /// RULE: the address a request reached this emulator at is the one a forwarding front end
    /// states the client dialled, where it states one that names no service, and the address
    /// the request states itself otherwise.
    ///
    /// The rows differ along what the reading generalises over: whether the forwarded host
    /// names a port of its own, states it in the port field, or names none at all; how many
    /// hops the fields carry; the case and shape of the stated scheme; a forwarded host that
    /// names a service or is not an address at all; and a request that states no forwarding
    /// at all, which is the ordinary direct dial.
    #[test]
    fn a_forwarded_request_reached_this_emulator_at_the_address_the_front_end_states() {
        let rows: &[ForwardedRow] = &[
            (
                "no forwarding stated at all",
                &[("host", "127.0.0.1:9297")],
                None,
                None,
                Some("127.0.0.1:9297"),
            ),
            (
                "a forwarded host naming its own port",
                &[("host", "127.0.0.1:9297"), ("x-forwarded-host", "127.0.0.1:38377")],
                Some("127.0.0.1:38377"),
                None,
                Some("127.0.0.1:38377"),
            ),
            (
                "a forwarded host whose port is stated in the port field",
                &[
                    ("host", "127.0.0.1:9297"),
                    ("x-forwarded-host", "localhost"),
                    ("x-forwarded-port", "38377"),
                ],
                Some("localhost:38377"),
                None,
                Some("localhost:38377"),
            ),
            (
                "a forwarded host naming no port anywhere",
                &[("host", "127.0.0.1:9297"), ("x-forwarded-host", "localhost")],
                Some("localhost"),
                None,
                Some("localhost"),
            ),
            (
                "a chain of hops, the client's own address at its head",
                &[
                    ("host", "127.0.0.1:9297"),
                    ("x-forwarded-host", "localhost:38377, 127.0.0.1:9297"),
                    ("x-forwarded-port", "38377, 9297"),
                ],
                Some("localhost:38377"),
                None,
                Some("localhost:38377"),
            ),
            (
                "an IPv6 literal with the port in the port field",
                &[
                    ("host", "127.0.0.1:9297"),
                    ("x-forwarded-host", "[::1]"),
                    ("x-forwarded-port", "8443"),
                ],
                Some("[::1]:8443"),
                None,
                Some("[::1]:8443"),
            ),
            (
                "the scheme the client dialled over, stated in mixed case",
                &[
                    ("host", "127.0.0.1:9297"),
                    ("x-forwarded-host", "127.0.0.1:38377"),
                    ("x-forwarded-proto", "HTTP"),
                ],
                Some("127.0.0.1:38377"),
                Some("http"),
                Some("127.0.0.1:38377"),
            ),
            (
                "a scheme no published address is dialled over",
                &[
                    ("host", "127.0.0.1:9297"),
                    ("x-forwarded-host", "127.0.0.1:38377"),
                    ("x-forwarded-proto", "ws"),
                ],
                Some("127.0.0.1:38377"),
                None,
                Some("127.0.0.1:38377"),
            ),
            (
                "a forwarded host naming one of AWS's own endpoints",
                &[
                    ("host", "127.0.0.1:9297"),
                    ("x-forwarded-host", "discovery-marketplace.us-east-1.amazonaws.com"),
                ],
                Some("discovery-marketplace.us-east-1.amazonaws.com"),
                None,
                Some("127.0.0.1:9297"),
            ),
            (
                "a forwarded host that is not an address",
                &[("host", "127.0.0.1:9297"), ("x-forwarded-host", "a host/../elsewhere")],
                None,
                None,
                Some("127.0.0.1:9297"),
            ),
            (
                "an empty forwarded field",
                &[("host", "127.0.0.1:9297"), ("x-forwarded-host", "")],
                None,
                None,
                Some("127.0.0.1:9297"),
            ),
        ];

        for (case, headers, authority, scheme, reached) in rows {
            let mut builder = ::http::Request::builder().uri("/_aws/plane/resource");
            for (name, value) in *headers {
                builder = builder.header(*name, *value);
            }
            let (parts, ()) = builder
                .body(())
                .expect("the row is a well-formed request")
                .into_parts();

            let answered = forwarded_authority(&parts.headers);
            assert_eq!(
                answered.as_deref(),
                *authority,
                "case {case:?}: expected the forwarded authority {authority:?}, got {answered:?}"
            );
            let answered = forwarded_scheme(&parts.headers);
            assert_eq!(
                answered, *scheme,
                "case {case:?}: expected the forwarded scheme {scheme:?}, got {answered:?}"
            );
            let answered = reached_emulator_endpoint_of_parts(&parts);
            assert_eq!(
                answered.as_deref(),
                *reached,
                "case {case:?}: expected the endpoint reached {reached:?}, got {answered:?}"
            );
        }
    }

    /// RULE: the base this emulator announces an address of its own at names the authority the
    /// answering request arrived on (else the one this process is served at), over the scheme
    /// that authority is dialled over — the scheme a forwarding front end states for the one
    /// address that is not this process's own, and [`ANNOUNCED_SCHEME`] for every other.
    #[test]
    fn an_announced_base_carries_the_scheme_its_authority_is_dialled_over() {
        /// The base the rows' process is served at.
        const SERVED: &str = "https://127.0.0.1:46365";
        /// What a front end re-addressing a request to that socket writes as the `Host`.
        const UPSTREAM: &str = "127.0.0.1:46365";

        // The rows differ along what the composition generalises over: what the request states
        // about where it arrived (nothing, the served socket, another port, one of AWS's own
        // hosts, one of AWS's own hosts dialled at a port of this emulator), what a front end
        // states ahead of it, and which scheme that front end states
        // (none, each of the two an address of this emulator is dialled over in either case, and
        // one no address of it is dialled over).
        /// One row of the announced-base table: what the row is about, the headers the request
        /// carries, and the base the composition must answer.
        type BaseRow = (&'static str, &'static [(&'static str, &'static str)], &'static str);

        let rows: &[BaseRow] = &[
            ("no address of this emulator stated", &[], SERVED),
            (
                "a caller that addressed one of AWS's own hosts",
                &[("host", "s3.us-east-1.amazonaws.com")],
                SERVED,
            ),
            (
                "one of AWS's own hosts, dialled at the front door of this emulator",
                &[("host", "s3.us-east-1.amazonaws.com:37623")],
                "https://127.0.0.1:37623",
            ),
            (
                "the emulator's own endpoint, as the client dialled it",
                &[("host", "127.0.0.1:37623")],
                "https://127.0.0.1:37623",
            ),
            (
                "a front end that states no scheme",
                &[("host", UPSTREAM), ("x-forwarded-host", "127.0.0.1:37623")],
                "https://127.0.0.1:37623",
            ),
            (
                "a front end the client dialled over plain HTTP",
                &[
                    ("host", UPSTREAM),
                    ("x-forwarded-host", "127.0.0.1:37623"),
                    ("x-forwarded-proto", "http"),
                ],
                "http://127.0.0.1:37623",
            ),
            (
                "a front end the client dialled over TLS, stated in any case",
                &[
                    ("host", UPSTREAM),
                    ("x-forwarded-host", "localhost"),
                    ("x-forwarded-port", "37623"),
                    ("x-forwarded-proto", "HTTPS"),
                ],
                "https://localhost:37623",
            ),
            (
                "a scheme no address of this emulator is dialled over",
                &[
                    ("host", UPSTREAM),
                    ("x-forwarded-host", "127.0.0.1:37623"),
                    ("x-forwarded-proto", "gopher"),
                ],
                "https://127.0.0.1:37623",
            ),
            (
                "a scheme stated for an address this process answers on itself",
                &[("host", UPSTREAM), ("x-forwarded-proto", "http")],
                SERVED,
            ),
            (
                "a process served on no port at all",
                &[("host", "s3.us-east-1.amazonaws.com")],
                ::smithy_server_runtime::UNSERVED_URL_BASE,
            ),
        ];
        for (case, headers, expected) in rows {
            let served = match *expected == ::smithy_server_runtime::UNSERVED_URL_BASE {
                true => ::smithy_server_runtime::UNSERVED_URL_BASE,
                false => SERVED,
            };
            let mut builder = ::http::Request::builder().uri("/v1/resource");
            for (name, value) in *headers {
                builder = builder.header(*name, *value);
            }
            let (parts, ()) = builder
                .body(())
                .expect("the row is a well-formed request")
                .into_parts();
            let announced = announced_emulator_base(&parts, served);
            assert_eq!(
                announced.as_str(),
                *expected,
                "case {case:?} (served at {served:?}, carrying {headers:?}): expected \
                 {expected:?}, got {announced:?}"
            );
        }
    }

    /// RULE: a STORED address this emulator announces carries the endpoint the request reached
    /// only where this process answers on that host (the bound interface); every other request
    /// leaves the address this process is served at standing, and a process served at no address
    /// announces the base it reports for itself.
    #[test]
    fn a_stored_announced_authority_takes_a_stated_endpoint_only_on_the_bound_interface() {
        /// The base the rows' process is served at.
        const SERVED: &str = "https://127.0.0.1:46365";

        // The rows differ along what the request states about where it arrived: nothing, the
        // loopback interface this process is bound on (as a literal, as the name RFC 6761
        // reserves for it, bracketed IPv6, and stated by a forwarding front end), one of AWS's
        // own hosts (and one of them dialled at a port of this emulator's front door), another
        // service's host, an address of a host this process does not answer
        // on, and a value that is no host — crossed with a process served at no address at all.
        /// One row: what it is about, the headers the request carries, whether the row's process
        /// is served at [`SERVED`], and the authority a stored address carries.
        type StoredRow = (
            &'static str,
            &'static [(&'static str, &'static str)],
            bool,
            &'static str,
        );

        let rows: &[StoredRow] = &[
            ("no address of this emulator stated", &[], true, "127.0.0.1:46365"),
            (
                "the loopback socket the client dialled",
                &[("host", "127.0.0.1:37623")],
                true,
                "127.0.0.1:37623",
            ),
            (
                "the name RFC 6761 reserves for that interface",
                &[("host", "localhost:37623")],
                true,
                "localhost:37623",
            ),
            (
                "the bracketed IPv6 loopback socket",
                &[("host", "[::1]:37623")],
                true,
                "[::1]:37623",
            ),
            (
                "a front end stating the loopback socket the client dialled it at",
                &[("host", "127.0.0.1:46365"), ("x-forwarded-host", "127.0.0.1:37623")],
                true,
                "127.0.0.1:37623",
            ),
            (
                "one of AWS's own hosts",
                &[("host", "bedrock-agentcore.us-west-2.amazonaws.com")],
                true,
                "127.0.0.1:46365",
            ),
            (
                "another service's endpoint host",
                &[("host", "s3.us-east-1.amazonaws.com")],
                true,
                "127.0.0.1:46365",
            ),
            (
                "one of AWS's own hosts, dialled at the front door of this emulator",
                &[("host", "bedrock-agentcore.us-west-2.amazonaws.com:37623")],
                true,
                "127.0.0.1:37623",
            ),
            (
                // The front end re-addressed the request to the socket this process is served
                // on, so the `Host` here is this process's own upstream and not the address
                // the client dialled: that address survives only in what the front end states.
                "a front end re-addressing to this process's socket, stating one of AWS's own \
                 hosts and the port its client dialled",
                &[
                    ("host", "127.0.0.1:46365"),
                    ("x-forwarded-host", "bedrock-agentcore.us-west-2.amazonaws.com"),
                    ("x-forwarded-port", "37623"),
                ],
                true,
                "127.0.0.1:37623",
            ),
            (
                "the same front end stating that port in the forwarded host itself",
                &[
                    ("host", "127.0.0.1:46365"),
                    ("x-forwarded-host", "bedrock-agentcore.us-west-2.amazonaws.com:37623"),
                ],
                true,
                "127.0.0.1:37623",
            ),
            (
                // Another service's name resolved onto this deployment states the same thing
                // about this emulator's front door: which name the client resolved says
                // nothing about which port it reached.
                "a front end stating another service's endpoint host and that port",
                &[
                    ("host", "127.0.0.1:46365"),
                    ("x-forwarded-host", "s3.us-east-1.amazonaws.com:37623"),
                ],
                true,
                "127.0.0.1:37623",
            ),
            (
                // Nothing of this emulator's front door is stated: AWS serves its own hosts at
                // the default port of their scheme, so the upstream address stands.
                "a front end stating one of AWS's own hosts at the port its scheme serves",
                &[
                    ("host", "127.0.0.1:46365"),
                    ("x-forwarded-host", "bedrock-agentcore.us-west-2.amazonaws.com"),
                    ("x-forwarded-port", "443"),
                ],
                true,
                "127.0.0.1:46365",
            ),
            (
                "a front end stating one of AWS's own hosts and no port at all",
                &[
                    ("host", "127.0.0.1:46365"),
                    ("x-forwarded-host", "bedrock-agentcore.us-west-2.amazonaws.com"),
                ],
                true,
                "127.0.0.1:46365",
            ),
            (
                // The address a caller would have a later reader of the stored resource dial:
                // host-shaped, naming no service, and no interface this process answers on.
                "an address this process does not answer on",
                &[("host", "203.0.113.5")],
                true,
                "127.0.0.1:46365",
            ),
            (
                "a routable address with a port",
                &[("host", "10.0.0.7:37623")],
                true,
                "127.0.0.1:46365",
            ),
            (
                "a stated value that is no host",
                &[("host", "not a host")],
                true,
                "127.0.0.1:46365",
            ),
            (
                "a process served at no address, stating one of AWS's own hosts",
                &[("host", "bedrock-agentcore.us-west-2.amazonaws.com")],
                false,
                "emulator.invalid",
            ),
            (
                "a process served at no address, stating the socket the client dialled",
                &[("host", "127.0.0.1:37623")],
                false,
                "127.0.0.1:37623",
            ),
        ];
        for (case, headers, is_served, expected) in rows {
            let served = match *is_served {
                true => SERVED,
                false => ::smithy_server_runtime::UNSERVED_URL_BASE,
            };
            let mut builder = ::http::Request::builder().uri("/v1/resource");
            for (name, value) in *headers {
                builder = builder.header(*name, *value);
            }
            let (parts, ()) = builder
                .body(())
                .expect("the row is a well-formed request")
                .into_parts();
            let announced = announced_bound_emulator_authority(&parts, served);
            assert_eq!(
                announced.as_str(),
                *expected,
                "case {case:?} (served at {served:?}, carrying {headers:?}): expected \
                 {expected:?}, got {announced:?}"
            );
        }
    }

    /// RULE: an address announced for a client to OPEN A CONNECTION on carries an address this
    /// process accepts a connection at — the port it is served at, on a host its listeners
    /// answer — so what a request states about where it was dialled is taken only where this
    /// process answers there, and the served address stands for every other request.
    #[test]
    fn an_accepting_announced_authority_is_one_this_process_answers_on() {
        /// The base the rows' process is served at, and so the only port it accepts on.
        const SERVED: &str = "https://127.0.0.1:46365";

        /// One row: what it is about, the headers the request carries, whether the row's
        /// process is served at [`SERVED`], and the authority an announced session address
        /// carries.
        type AcceptingRow = (
            &'static str,
            &'static [(&'static str, &'static str)],
            bool,
            &'static str,
        );

        // The rows differ along what the request states about where it arrived: nothing, the
        // very socket this process accepts on (as a literal, as the name RFC 6761 reserves for
        // that interface, and bracketed IPv6), a port nothing here binds (the replayed or
        // proxied request, stated about itself and stated by a front end), the socket stated by
        // a front end, one of AWS's own hosts (plain and dialled at another port), an address
        // of an interface this process does not answer on, a value that is no host — crossed
        // with a process served at no address at all, which accepts nowhere.
        let rows: &[AcceptingRow] = &[
            ("no address of this emulator stated", &[], true, "127.0.0.1:46365"),
            (
                "the socket the client dialled",
                &[("host", "127.0.0.1:46365")],
                true,
                "127.0.0.1:46365",
            ),
            (
                "the name RFC 6761 reserves for that interface, at that port",
                &[("host", "localhost:46365")],
                true,
                "localhost:46365",
            ),
            (
                "the bracketed IPv6 loopback at that port",
                &[("host", "[::1]:46365")],
                true,
                "[::1]:46365",
            ),
            (
                // The replayed or proxied request: the address it states about itself is one
                // nothing of this process accepts on, so a session opened there opens nothing.
                "a port nothing of this process binds",
                &[("host", "127.0.0.1:37623")],
                true,
                "127.0.0.1:46365",
            ),
            (
                "the loopback name at a port nothing of this process binds",
                &[("host", "localhost:37623")],
                true,
                "127.0.0.1:46365",
            ),
            (
                "no port at all, where this process is served at one",
                &[("host", "localhost")],
                true,
                "127.0.0.1:46365",
            ),
            (
                "a front end stating a front door nothing of this process accepts on",
                &[("host", "127.0.0.1:46365"), ("x-forwarded-host", "localhost:8443")],
                true,
                "127.0.0.1:46365",
            ),
            (
                "a front end stating the very socket this process accepts on",
                &[("host", "127.0.0.1:46365"), ("x-forwarded-host", "localhost:46365")],
                true,
                "localhost:46365",
            ),
            (
                "one of AWS's own hosts",
                &[("host", "chime.us-east-1.amazonaws.com")],
                true,
                "127.0.0.1:46365",
            ),
            (
                "one of AWS's own hosts dialled at a port nothing of this process binds",
                &[("host", "chime.us-east-1.amazonaws.com:37623")],
                true,
                "127.0.0.1:46365",
            ),
            (
                "an address of an interface this process does not answer on",
                &[("host", "10.0.0.7:46365")],
                true,
                "127.0.0.1:46365",
            ),
            (
                "a stated value that is no host",
                &[("host", "not a host")],
                true,
                "127.0.0.1:46365",
            ),
            (
                "a process served at no address, stating a socket of its own",
                &[("host", "127.0.0.1:37623")],
                false,
                "emulator.invalid",
            ),
            (
                "a process served at no address, stating one of AWS's own hosts",
                &[("host", "chime.us-east-1.amazonaws.com")],
                false,
                "emulator.invalid",
            ),
        ];
        for (case, headers, is_served, expected) in rows {
            let served = match *is_served {
                true => SERVED,
                false => ::smithy_server_runtime::UNSERVED_URL_BASE,
            };
            let mut builder = ::http::Request::builder().uri("/v1/resource");
            for (name, value) in *headers {
                builder = builder.header(*name, *value);
            }
            let (parts, ()) = builder
                .body(())
                .expect("the row is a well-formed request")
                .into_parts();
            let announced = announced_accepting_emulator_authority(&parts, served);
            assert_eq!(
                announced.as_str(),
                *expected,
                "case {case:?} (served at {served:?}, carrying {headers:?}): expected \
                 {expected:?}, got {announced:?}"
            );
            // The invariant behind every row: an announced session address is one this process
            // accepts a connection at, which for a served process means its own port.
            if *is_served {
                assert!(
                    accepts_a_connection_at(&announced, url_authority(served)),
                    "case {case:?}: expected the announced {announced:?} to be an address this \
                     process accepts a connection at (served at {served:?})"
                );
            }
        }
    }

    /// RULE: an address of this emulator is a bare `host[:port]` that names no service, and an
    /// issuer URL rooted at one carries that authority and no path.
    ///
    /// The rows differ along the forms an authority and an issuer URL take: the addresses a
    /// client on this machine dials, the endpoint hosts of AWS's own services, the issuers of
    /// real identity providers, and locators that are no bare address at all.
    #[test]
    fn only_a_bare_address_of_this_process_is_one_of_its_own() {
        // (the case, the value, whether it is an address, whether it is an issuer URL of one)
        let rows: &[(&str, &str, bool, bool)] = &[
            ("a loopback address with a port", "127.0.0.1:9297", true, false),
            ("a bracketed IPv6 literal", "[::1]:9297", true, false),
            ("a name under the loopback zone", "localhost.localdomain:9297", true, false),
            (
                "an issuer URL on a loopback address",
                "https://127.0.0.1:41701",
                false,
                true,
            ),
            (
                "the same issuer with a trailing slash",
                "https://127.0.0.1:41701/",
                false,
                true,
            ),
            ("the same over plain http", "http://localhost:9297", false, true),
            (
                "a service's own endpoint host",
                "cognito-identity.us-east-1.amazonaws.com",
                false,
                false,
            ),
            (
                "an issuer URL on a service's own endpoint host",
                "https://cognito-identity.amazonaws.com",
                false,
                false,
            ),
            (
                "a public provider's issuer",
                "https://accounts.google.com",
                false,
                false,
            ),
            (
                "a path under an address of this emulator",
                "https://127.0.0.1:41701/us-east-1_abc",
                false,
                false,
            ),
            ("a value that is no host at all", "not a host", false, false),
            ("nothing at all", "", false, false),
        ];
        for (case, value, is_address, is_issuer) in rows {
            let address = names_an_emulator_address(value);
            assert_eq!(
                address, *is_address,
                "case {case:?}: expected names_an_emulator_address == {is_address}, got \
                 {address} for {value:?}"
            );
            let issuer = issuer_at_an_emulator_address(value);
            assert_eq!(
                issuer, *is_issuer,
                "case {case:?}: expected issuer_at_an_emulator_address == {is_issuer}, got \
                 {issuer} for {value:?}"
            );
        }
    }
}
