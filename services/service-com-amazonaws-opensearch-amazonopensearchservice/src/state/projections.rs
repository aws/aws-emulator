// SPDX-License-Identifier: CC0-1.0

//! Input-to-stored projections: the OUTPUT shape a record stores for each INPUT shape a
//! request carries, the ids a create mints, the endpoint names a domain publishes, the
//! JSON documents a request carries and a response reports, and the detail views a read
//! is answered with — each with ONE rendering here, so two operations reporting the same
//! record report it identically.

use super::*;

/// `AdvancedSecurityOptionsInput` as the service reports it back.
///
/// `MasterUserOptions` is deliberately dropped: it carries the master user's name
/// and PASSWORD, and `AdvancedSecurityOptions` — the shape every read path reports
/// — declares no member for either. A credential a caller sent is never echoed.
pub fn stored_advanced_security_options(
    input: AdvancedSecurityOptionsInput,
) -> AdvancedSecurityOptions {
    AdvancedSecurityOptions {
        enabled: input.enabled,
        internal_user_database_enabled: input.internal_user_database_enabled,
        saml_options: input.saml_options.map(|saml| SAMLOptionsOutput {
            enabled: saml.enabled,
            idp: saml.idp,
            subject_key: saml.subject_key,
            roles_key: saml.roles_key,
            session_timeout_minutes: saml.session_timeout_minutes,
        }),
        jwt_options: input.jwt_options.map(|jwt| JWTOptionsOutput {
            enabled: jwt.enabled,
            subject_key: jwt.subject_key,
            roles_key: jwt.roles_key,
            jwks_url: jwt.jwks_url,
            public_key: jwt.public_key,
        }),
        iam_federation_options: input
            .iam_federation_options
            .map(|federation| IAMFederationOptionsOutput {
                enabled: federation.enabled,
                subject_key: federation.subject_key,
                roles_key: federation.roles_key,
            }),
        // The date anonymous auth was disabled is set by the call that disables it,
        // which this slice does not model.
        anonymous_auth_disable_date: None,
        anonymous_auth_enabled: input.anonymous_auth_enabled,
    }
}

/// `IdentityCenterOptionsInput` as the service reports it back.
///
/// The application ARN and identity store id are minted by IAM Identity Center
/// itself, which this emulator does not model, so they stay absent rather than
/// being invented.
pub fn stored_identity_center_options(input: IdentityCenterOptionsInput) -> IdentityCenterOptions {
    IdentityCenterOptions {
        enabled_api_access: input.enabled_api_access,
        identity_center_instance_arn: input.identity_center_instance_arn,
        identity_center_instance_region: input.identity_center_instance_region,
        subject_key: input.subject_key,
        roles_key: input.roles_key,
        identity_center_application_arn: None,
        identity_store_id: None,
    }
}

/// `IamIdentityCenterOptionsInput` as the service reports it back.
///
/// The same reasoning as [`stored_identity_center_options`]: the IAM Identity Center
/// application's own ARN is minted by Identity Center itself, which this emulator does
/// not model, so it stays absent rather than being invented.
pub fn stored_iam_identity_center_options(
    input: IamIdentityCenterOptionsInput,
) -> IamIdentityCenterOptions {
    IamIdentityCenterOptions {
        enabled: input.enabled,
        iam_identity_center_instance_arn: input.iam_identity_center_instance_arn,
        iam_role_for_identity_center_application_arn: input
            .iam_role_for_identity_center_application_arn,
        iam_identity_center_application_arn: None,
    }
}

/// `IamIdentityCenterOptionsInput` as an UPDATE leaves the settings a record already
/// carries.
///
/// The same rule an update applies to the members of the request, one level down: a
/// member the request carries replaces what the record held, and a member it leaves
/// out keeps the stored value. The Identity Center application's own ARN is minted by
/// that service rather than by a caller, so an update never moves it — the same
/// reasoning as [`stored_iam_identity_center_options`].
pub fn updated_iam_identity_center_options(
    stored: Option<IamIdentityCenterOptions>,
    input: IamIdentityCenterOptionsInput,
) -> IamIdentityCenterOptions {
    let mut options = stored.unwrap_or_default();
    if input.enabled.is_some() {
        options.enabled = input.enabled;
    }
    if input.iam_identity_center_instance_arn.is_some() {
        options.iam_identity_center_instance_arn = input.iam_identity_center_instance_arn;
    }
    if input
        .iam_role_for_identity_center_application_arn
        .is_some()
    {
        options.iam_role_for_identity_center_application_arn =
            input.iam_role_for_identity_center_application_arn;
    }
    options
}

/// `VPCOptions` as the service reports it back (`VPCDerivedInfo`).
///
/// The VPC id and the availability zones are DERIVED from the subnets by EC2, which
/// this emulator does not model, so they stay absent rather than being invented.
pub fn stored_vpc_options(input: VPCOptions) -> VPCDerivedInfo {
    VPCDerivedInfo {
        vpc_id: None,
        subnet_ids: input.subnet_ids,
        availability_zones: None,
        security_group_ids: input.security_group_ids,
        egress_enabled: input.egress_enabled,
    }
}

/// `AIMLOptionsInput` as the service reports it back.
///
/// The emulator applies the change in one step, so a feature's current state is the
/// state the caller asked for.
pub fn stored_aiml_options(input: AIMLOptionsInput) -> AIMLOptionsOutput {
    AIMLOptionsOutput {
        natural_language_query_generation_options: input
            .natural_language_query_generation_options
            .map(|options| NaturalLanguageQueryGenerationOptionsOutput {
                current_state: options.desired_state.clone(),
                desired_state: options.desired_state,
            }),
        s3_vectors_engine: input.s3_vectors_engine,
        serverless_vector_acceleration: input.serverless_vector_acceleration,
    }
}

/// `AutomatedSnapshotPauseRequestOptions` as the service reports it back.
pub fn stored_automated_snapshot_pause_options(
    input: AutomatedSnapshotPauseRequestOptions,
) -> AutomatedSnapshotPauseOptions {
    AutomatedSnapshotPauseOptions {
        enabled: input.enabled,
        start_time: input.start_time,
        end_time: input.end_time,
        // The pause state is reported by the snapshot subsystem, which this slice
        // does not model.
        state: None,
    }
}

/// `AutoTuneOptionsInput` (what `CreateDomain` carries) as the `AutoTuneOptions`
/// the record stores and `DomainConfig` reports.
///
/// `RollbackOnDisable` has no member on the create input — only
/// `UpdateDomainConfig` can set it — so it stays absent.
pub fn stored_auto_tune_options(input: AutoTuneOptionsInput) -> AutoTuneOptions {
    AutoTuneOptions {
        desired_state: input.desired_state,
        rollback_on_disable: None,
        maintenance_schedules: input.maintenance_schedules,
        use_off_peak_window: input.use_off_peak_window,
    }
}

/// The GUID a configuration change is addressed by.
///
/// `GUID` is `@length(36, 36)` with pattern
/// `^\p{XDigit}{8}-\p{XDigit}{4}-\p{XDigit}{4}-\p{XDigit}{4}-\p{XDigit}{12}$` —
/// exactly a hyphenated UUID — so the id comes from the `uuid` crate's v4 generator
/// rather than from a hand-rolled layout, and no two changes share one.
pub(super) fn new_change_id() -> String {
    new_guid()
}

/// A fresh `GUID`, for whichever resource this service addresses by one; see
/// [`new_change_id`] for why that is a v4 UUID.
pub(super) fn new_guid() -> String {
    ::uuid::Uuid::new_v4().to_string()
}

/// The `ReservedInstanceId` a purchase mints: the unique identifier for the
/// reservation, a `GUID` like every other id this service hands out
/// ([`new_guid`]).
pub fn new_reserved_instance_id() -> String {
    new_guid()
}

/// `UpgradeDomainResponse$UpgradeId`: "the unique identifier of the domain upgrade",
/// a `GUID` like every other id this service hands out ([`new_guid`]), so no two
/// runs share one.
pub fn new_upgrade_id() -> String {
    new_guid()
}

/// `DryRunProgressStatus$DryRunId`: "the unique identifier of the dry run", a `GUID`
/// like every other id this service hands out ([`new_guid`]), so no two runs share
/// one.
pub(super) fn new_dry_run_id() -> String {
    new_guid()
}

/// `DomainStatus$DomainId`: the account the domain belongs to and its name.
pub fn domain_id(domain_name: &str) -> String {
    format!("{}/{domain_name}", ::engine::emulator_account_id())
}

/// A domain's ARN: `arn:aws:es:<region>:<account-id>:domain/<domain-name>`.
pub fn domain_arn(domain_name: &str, region: &str) -> String {
    ::engine::emulator_arn(ARN_NAMESPACE, region, &format!("domain/{domain_name}"))
}

/// A schema document mirroring the JSON value a REST request carried.
///
/// An index's schema is stored as the modelled document `CreateIndex` carries
/// ([`Index::schema`]), while the domain's own REST data plane reads and writes JSON, so
/// the two meet here — one index record whichever path created it, rather than two stores
/// that could report the same index differently.
///
/// Iterative rather than recursive, like every other walk over a document here
/// ([`index_schema_depth`], [`index_schema_values`], [`merged_index_schema`]): the
/// nesting of the value handed over is the CALLER's, and a stack this process overruns
/// takes the whole process down rather than failing the one request, so the walk holds
/// its state on the heap, where the size of the value already bounds it. A container is
/// assembled out of its converted children, so it is pushed BEHIND them.
#[must_use]
pub fn document_from_json(value: &::serde_json::Value) -> ::aws_smithy_types::Document {
    use ::aws_smithy_types::{Document, Number};

    let mut pending = vec![Step::Convert(value)];
    // The children converted so far whose container has yet to be assembled, in the
    // order they were converted.
    let mut converted: Vec<Document> = Vec::new();
    while let Some(step) = pending.pop() {
        match step {
            Step::Convert(::serde_json::Value::Null) => converted.push(Document::Null),
            Step::Convert(::serde_json::Value::Bool(flag)) => {
                converted.push(Document::Bool(*flag));
            }
            Step::Convert(::serde_json::Value::String(text)) => {
                converted.push(Document::String(text.clone()));
            }
            Step::Convert(::serde_json::Value::Number(number)) => {
                converted.push(Document::Number(
                    number
                        .as_i64()
                        .map(Number::NegInt)
                        .unwrap_or_else(|| Number::Float(number.as_f64().unwrap_or_default())),
                ));
            }
            Step::Convert(::serde_json::Value::Array(elements)) => {
                pending.push(Step::Array(elements.len()));
                // Pushed in reverse, so the elements come off the stack in order.
                pending.extend(elements.iter().rev().map(Step::Convert));
            }
            Step::Convert(::serde_json::Value::Object(members)) => {
                // The names and the children are taken from ONE walk of the members, so
                // a name cannot be paired with another member's value.
                let (names, children): (Vec<String>, Vec<&::serde_json::Value>) = members
                    .iter()
                    .map(|(name, child)| (name.clone(), child))
                    .unzip();
                pending.push(Step::Object(names));
                pending.extend(children.into_iter().rev().map(Step::Convert));
            }
            Step::Array(len) => {
                let elements = converted.split_off(converted.len().saturating_sub(len));
                converted.push(Document::Array(elements));
            }
            Step::Object(names) => {
                let values = converted.split_off(converted.len().saturating_sub(names.len()));
                converted.push(Document::Object(names.into_iter().zip(values).collect()));
            }
        }
    }
    // The walk started with ONE value, so what it leaves behind is that value's document.
    converted.pop().unwrap_or(Document::Null)
}

/// One step of a conversion walk: a value still to convert, or the container to assemble
/// out of the converted children that follow it — a list of that many elements, or a set
/// of members under those names.
///
/// Shared by both directions ([`document_from_json`] and [`json_from_document`]), so the
/// two cannot drift into different walks of the same tree.
pub(super) enum Step<'a, T> {
    Convert(&'a T),
    Array(usize),
    Object(Vec<String>),
}

/// [`document_from_json`] the other way: the JSON value a stored schema document is
/// reported as on the REST data plane.
///
/// Iterative for the same reason, and by the same walk: a document this service stored is
/// as deeply nested as the value a caller handed it.
#[must_use]
pub fn json_from_document(document: &::aws_smithy_types::Document) -> ::serde_json::Value {
    use ::aws_smithy_types::{Document, Number};
    use ::serde_json::Value;

    let mut pending = vec![Step::Convert(document)];
    let mut converted: Vec<Value> = Vec::new();
    while let Some(step) = pending.pop() {
        match step {
            Step::Convert(Document::Null) => converted.push(Value::Null),
            Step::Convert(Document::Bool(flag)) => converted.push(Value::Bool(*flag)),
            Step::Convert(Document::String(text)) => converted.push(Value::String(text.clone())),
            Step::Convert(Document::Number(Number::PosInt(value))) => {
                converted.push(Value::from(*value));
            }
            Step::Convert(Document::Number(Number::NegInt(value))) => {
                converted.push(Value::from(*value));
            }
            Step::Convert(Document::Number(Number::Float(value))) => {
                converted.push(
                    ::serde_json::Number::from_f64(*value)
                        .map(Value::Number)
                        .unwrap_or(Value::Null),
                );
            }
            Step::Convert(Document::Array(elements)) => {
                pending.push(Step::Array(elements.len()));
                pending.extend(elements.iter().rev().map(Step::Convert));
            }
            Step::Convert(Document::Object(members)) => {
                let (names, children): (Vec<String>, Vec<&Document>) = members
                    .iter()
                    .map(|(name, child)| (name.clone(), child))
                    .unzip();
                pending.push(Step::Object(names));
                pending.extend(children.into_iter().rev().map(Step::Convert));
            }
            Step::Array(len) => {
                let elements = converted.split_off(converted.len().saturating_sub(len));
                converted.push(Value::Array(elements));
            }
            Step::Object(names) => {
                let values = converted.split_off(converted.len().saturating_sub(names.len()));
                converted.push(Value::Object(names.into_iter().zip(values).collect()));
            }
        }
    }
    converted.pop().unwrap_or(Value::Null)
}

/// The label every name of one domain's endpoint begins with, in front of the domain's own
/// name: the prefix `ServiceUrl`'s own example carries
/// (`search-imdb-movies-oopcnjfn6ugo.eu-west-1.es.amazonaws.com`).
pub const DOMAIN_ENDPOINT_LABEL: &str = "search";

/// The domain-specific endpoint index, search and data-upload requests go to, as AWS NAMES
/// it.
///
/// The shape is `ServiceUrl`'s own example,
/// `search-imdb-movies-oopcnjfn6ugo.eu-west-1.es.amazonaws.com`: the [`DOMAIN_ENDPOINT_LABEL`]
/// prefix, the domain name, an opaque per-domain suffix, then the Region and this
/// service's endpoint prefix.
///
/// This is the NAME AWS gives that endpoint, and the data plane serves it for a client
/// that resolves AWS's own hosts — the HOST-STYLE claim of
/// [`crate::service::domain_rest`] resolves a request to the domain whose host it carries,
/// whatever address it was dialled at. It is NOT what the control plane publishes: that name
/// sits in a zone AWS serves, so a client of this emulator handed it would resolve it nowhere
/// near this process or, worse, at genuine OpenSearch Service infrastructure. What is
/// published is the same labels over the zone this emulator answers in
/// ([`published_domain_host`]).
pub fn domain_endpoint(domain_name: &str, suffix: &str, region: &str) -> String {
    format!("{DOMAIN_ENDPOINT_LABEL}-{domain_name}-{suffix}.{region}.{ARN_NAMESPACE}.amazonaws.com")
}

/// The HOST this emulator ALSO answers a domain at, host-style: AWS's own labels for that
/// endpoint — `endpoint_label`, which is the first label of [`domain_endpoint`], and the
/// Region — written over `zone`, the zone this emulator may announce a name of its own in.
///
/// It is a NAME and nothing else — no port, no path — and it is NOT what the control plane
/// publishes: a name resolves to nothing this process listens on for a client that was handed
/// it, so what `DomainStatus$Endpoint` carries is the address this emulator serves the domain
/// at ([`published_domain_address`]). This name is answered beside that address, for a client
/// that does resolve it to the interface the core bound ([`crate::service::domain_rest`] takes
/// the host-style claim), and it is the name recorded as answered by this service for an
/// in-process caller handed it ([`crate::state::domain_plane`]).
///
/// The ZONE is this emulator's own ([`service_common::data_plane_addressing::\
/// announced_zone_of_authority`], the tree's one reading of which zone a service may announce
/// a name in), so the name leads back to this process: the name of the host this emulator was
/// reached at, or the zone RFC 6761 reserves for the loopback interface the core binds on —
/// never a zone AWS serves, which would lead a client out of the emulated environment
/// carrying the credentials it holds.
///
/// Both parts are folded to DNS labels, so no stored value can make the announced name carry
/// an authority or a path.
pub fn published_domain_host(endpoint_label: &str, region: &str, zone: &str) -> String {
    use ::service_common::data_plane_addressing::dns_label;

    format!(
        "{}.{}.{ARN_NAMESPACE}.{zone}",
        dns_label(endpoint_label),
        dns_label(region)
    )
}

/// The ADDRESS `DomainStatus$Endpoint` publishes for a domain's data plane: the endpoint THIS
/// emulator answers its whole surface at, with the reserved path that names this service's
/// data plane and the domain behind it (`<host>:<port>/_aws/es/<domain-name>`).
///
/// The member is "the domain-specific endpoint used to submit index, search, and data upload
/// requests to the domain", so a CLIENT builds its requests on the value it was handed and
/// opens a connection to it. A name — AWS's own host for the endpoint
/// ([`domain_endpoint`]), or the same labels over the zone this emulator announces its own
/// names in ([`published_domain_host`]) — resolves to nothing this process listens on: no
/// resolver on the machine a client runs on answers it with a port this emulator bound, so a
/// client that does exactly what the API tells it to cannot reach the domain at all. What a
/// client can reach is the endpoint this process serves, which is why the domain is named in
/// the PATH — the addressing `service_common::data_plane_addressing` states for every data
/// plane of this emulator and [`crate::service::domain_rest`] resolves, and the one the
/// sibling front door for this same plane publishes
/// (`service_com_amazonaws_elasticsearchservice_amazonelasticsearchservice2015::state::\
/// published_domain_address`).
///
/// `emulator_endpoint` is that endpoint's `host[:port]`
/// (`service_common::data_plane_addressing::emulator_endpoint_authority`). The names this
/// emulator ALSO answers the domain at — AWS's own host and the announced one — stay served
/// host-style beside it ([`crate::service::domain_rest`]), for a client that resolves them.
pub fn published_domain_address(emulator_endpoint: &str, domain_name: &str) -> String {
    format!(
        "{emulator_endpoint}/{}/{ARN_NAMESPACE}/{domain_name}",
        ::service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE
    )
}

/// The DNS ZONE this emulator may announce a domain's own names in, for the request in `ctx`
/// — the zone the name a domain is served at is written over ([`published_domain_host`]).
///
/// The tree's one reading of that question
/// (`service_common::data_plane_addressing::announced_zone_of_authority`), applied to the
/// address this request reached this emulator at: the reached name itself for a request that
/// reached one of this emulator's own names, the zone RFC 6761 reserves for the loopback
/// interface the core binds its listeners on for a request that reached an address, and never
/// a zone AWS publishes its own endpoints in — a name under that one resolves nowhere near
/// this process or, worse, at genuine OpenSearch Service infrastructure, so a client handed it
/// leaves the emulated environment carrying the credentials it holds.
///
/// An emulator reached on no endpoint of its own — a host driving it in process — has no
/// address to read a zone off and binds every listener it opens on the loopback interface, so
/// that zone is the one such a domain's name sits in.
///
/// Resolved ONCE, by the create that mints the domain, and stored
/// ([`Domain::announced_zone`]): the endpoint is a name a client keeps, so every later reader
/// reports the one name rather than re-deriving a different one per request.
pub fn announced_zone(ctx: &::smithy_server_runtime::OperationContext<'_>) -> String {
    use ::service_common::data_plane_addressing as addressing;

    let base = ctx.endpoint();
    let reached = addressing::reached_emulator_endpoint_of_parts(ctx.parts())
        .or_else(|| addressing::served_endpoint_authority(base.as_str()));
    match reached {
        Some(authority) => addressing::announced_zone_of_authority(&authority),
        None => addressing::LOOPBACK_ZONE.to_string(),
    }
}

/// The host a VPC-access domain is reached on over IPv4 — what
/// `DomainStatus$Endpoints` publishes under [`ENDPOINTS_KEY_VPC`].
///
/// The shape is that member's own example,
/// `vpc-endpoint-h2dsd34efgyghrtguk5gt6j2foh4.us-east-1.es.amazonaws.com`: the
/// `vpc-endpoint-` prefix, an opaque per-domain id, then the Region and this service's
/// endpoint prefix. Unlike [`domain_endpoint`] it carries no domain name: the host is
/// reached from inside the VPC and names only the endpoint.
pub fn vpc_access_endpoint(suffix: &str, region: &str) -> String {
    format!("vpc-endpoint-{suffix}.{region}.{ARN_NAMESPACE}.amazonaws.com")
}

/// The host a dual-stack VPC-access domain is reached on over IPv4 *or* IPv6 — what
/// `DomainStatus$Endpoints` publishes under [`ENDPOINTS_KEY_VPC_DUALSTACK`], beside
/// the IPv4 host of [`vpc_access_endpoint`].
///
/// The shape is that member's own example,
/// `vpc-endpoint-h2dsd34efgyghrtguk5gt6j2foh4.aos.us-east-1.on.aws`: the SAME opaque
/// id as the IPv4 host, under the service's dual-stack domain.
pub fn vpc_access_endpoint_v2(suffix: &str, region: &str) -> String {
    dual_stack_host(&format!("vpc-endpoint-{suffix}"), region)
}

/// One host of this service's DUAL-STACK domain: the label a domain is reached under over
/// IPv4, under `aos.<region>.on.aws` instead of the Region's `es` endpoint prefix.
///
/// The dual-stack domain is the one `DomainStatus$Endpoints`' own `vpcv2` example names
/// (`vpc-endpoint-<opaque-id>.aos.<region>.on.aws`), and the label is the IPv4 host's
/// because the version 2 endpoint IS that endpoint: "it functions like a normal endpoint,
/// except that it works with both IPv4 and IPv6 IP addresses"
/// (`DomainStatus$EndpointV2`). The one place that knows that domain, so the host a
/// VPC-access domain publishes in its map and the one a public domain publishes as its
/// `EndpointV2` cannot be built differently.
pub(super) fn dual_stack_host(label: &str, region: &str) -> String {
    format!("{label}.aos.{region}.on.aws")
}

/// The connection endpoint a service-managed VPC endpoint is reached on.
///
/// The same host shape as [`domain_endpoint`] — the domain, an opaque per-endpoint
/// suffix, the Region and this service's endpoint prefix — behind the `vpc-` prefix
/// the service gives an endpoint that proxies into a VPC rather than the `search-`
/// one a domain's own endpoint carries, so the two are never mistaken for each other.
pub fn vpc_endpoint_host(domain_name: &str, suffix: &str, region: &str) -> String {
    format!("vpc-{domain_name}-{suffix}.{region}.{ARN_NAMESPACE}.amazonaws.com")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the host this emulator ANNOUNCES for a domain's endpoint, beside the address its
    /// control plane publishes, is a DNS host name — dotted labels, no port, no path, no
    /// address literal — carrying the labels AWS gives that endpoint over the zone this
    /// emulator announces its own names in, and never a zone AWS serves.
    ///
    /// The rows span what the composition generalises over: the zone this emulator announces
    /// in (the loopback zone RFC 6761 reserves for the interface the core binds on, and the
    /// name of an emulator reached at one of its own), the Region, and an endpoint label or a
    /// Region carrying characters no DNS label does.
    #[test]
    fn an_announced_endpoint_host_is_a_name_in_the_zone_this_emulator_announces_in() {
        let loopback = ::service_common::data_plane_addressing::LOOPBACK_ZONE;
        // (case, the endpoint label, the Region, the zone, the host)
        let rows: &[(&str, &str, &str, &str, &str)] = &[
            (
                "an emulator reached at an address",
                "search-imdb-movies-oopcnjfn6ugo",
                "eu-west-1",
                loopback,
                "search-imdb-movies-oopcnjfn6ugo.eu-west-1.es.localhost",
            ),
            (
                "another Region",
                "search-orders-a1b2c3d4e5f6",
                "us-east-2",
                loopback,
                "search-orders-a1b2c3d4e5f6.us-east-2.es.localhost",
            ),
            (
                "an emulator reached at a name of its own",
                "search-orders-a1b2c3d4e5f6",
                "us-east-1",
                "emulator.example.test",
                "search-orders-a1b2c3d4e5f6.us-east-1.es.emulator.example.test",
            ),
            (
                "a label carrying a character no DNS label does",
                "search-orders/1:2",
                "us-west-2",
                loopback,
                "search-orders-1-2.us-west-2.es.localhost",
            ),
        ];
        for (case, label, region, zone, expected) in rows {
            let host = published_domain_host(label, region, zone);
            assert_eq!(
                host, *expected,
                "case {case:?}: expected {expected:?}, got {host:?}"
            );
            assert!(
                !host.contains(':') && !host.contains('/'),
                "case {case:?}: an announced endpoint host carries no port and no path, got \
                 {host:?}"
            );
            assert!(
                host.parse::<::std::net::IpAddr>().is_err(),
                "case {case:?}: an announced endpoint host is no address literal, got {host:?}"
            );
            assert!(
                !::service_common::data_plane_addressing::addresses_an_aws_endpoint(&host),
                "case {case:?}: a zone Amazon Web Services serves is never announced, got \
                 {host:?}"
            );
        }
    }

    /// RULE: the address published for a domain's data plane is the endpoint THIS emulator
    /// answers at, with the reserved path that names this service's data plane and the domain
    /// behind it — an address a client opens a connection to, never a name nothing on the
    /// client's machine resolves to a port this process bound.
    ///
    /// The rows span what the composition generalises over: the authority this emulator was
    /// reached at (a loopback address with a port, the loopback name with a port, a host an
    /// operator serves this emulator at, and one carrying no port at all) and the domain name
    /// across its modelled length (`DomainName`, 3..28).
    #[test]
    fn the_published_address_is_this_emulators_endpoint_with_the_domain_in_its_path() {
        let namespace = ::service_common::data_plane_addressing::EMULATOR_PATH_NAMESPACE;
        // (case, the emulator's own authority, the domain name)
        let rows: &[(&str, &str, &str)] = &[
            ("the loopback address with a port", "127.0.0.1:9297", "imdb-movies"),
            ("the loopback name with a port", "localhost:41509", "ord"),
            (
                "a host an operator serves this emulator at",
                "emulator.example.test:8443",
                "orders-search-domain-abcde",
            ),
            ("an authority carrying no port", "emulator.example.test", "orders"),
        ];
        for (case, authority, domain) in rows {
            let address = published_domain_address(authority, domain);
            assert_eq!(
                address,
                format!("{authority}/{namespace}/{ARN_NAMESPACE}/{domain}"),
                "case {case:?}: expected this emulator's endpoint with {domain:?} in its path, \
                 got {address:?}"
            );
            // The AUTHORITY a client opens its connection to is this emulator's own, and the
            // domain is named in the PATH behind it — so splitting the value the way a client
            // splits a base address it appends a path to gives this emulator back.
            let (dialled, path) = address
                .split_once('/')
                .unwrap_or_else(|| panic!("case {case:?}: expected a path, got {address:?}"));
            assert_eq!(
                dialled, *authority,
                "case {case:?}: expected the authority {authority:?}, got {dialled:?}"
            );
            assert!(
                path.ends_with(domain),
                "case {case:?}: expected the domain at the end of the path, got {path:?}"
            );
            assert!(
                !::service_common::data_plane_addressing::addresses_an_aws_endpoint(dialled),
                "case {case:?}: a host Amazon Web Services serves is never published, got \
                 {address:?}"
            );
        }
    }

    /// RULE: the zone the published host sits in is read off the endpoint this emulator was
    /// reached at — its own name where it has one, and the loopback zone where it was reached
    /// at an address, at nothing, or at a host AWS publishes its own endpoints at.
    ///
    /// The rows are the shapes the authority a request reached this emulator at takes: the
    /// tree's one reading
    /// (`service_common::data_plane_addressing::announced_zone_of_authority`) is what decides
    /// them, and this pins the values [`announced_zone`] feeds it.
    #[test]
    fn the_published_zone_is_read_off_the_endpoint_this_emulator_was_reached_at() {
        let loopback = ::service_common::data_plane_addressing::LOOPBACK_ZONE;
        let rows: &[(&str, &str, &str)] = &[
            ("an emulator reached at a loopback address", "127.0.0.1:9297", loopback),
            ("an emulator reached at an IPv6 address", "[::1]:9297", loopback),
            ("an emulator reached at the loopback name", "localhost:9297", loopback),
            ("an emulator reached at no endpoint at all", "", loopback),
            (
                "an emulator reached at a name of its own",
                "emulator.example.test:8443",
                "emulator.example.test",
            ),
            (
                "a request that addressed this service's own AWS host",
                "es.us-east-1.amazonaws.com",
                loopback,
            ),
        ];
        for (case, published_at, expected) in rows {
            let zone =
                ::service_common::data_plane_addressing::announced_zone_of_authority(published_at);
            assert_eq!(
                zone, *expected,
                "case {case:?}: expected the zone {expected:?}, got {zone:?}"
            );
        }
    }
}
