// SPDX-License-Identifier: CC0-1.0

//! WHERE a workspace's Grafana console and native Grafana HTTP API are ANNOUNCED: the
//! value `WorkspaceDescription$endpoint` / `WorkspaceSummary$endpoint` carries, and the
//! addressings [`crate::service::workspace_api`] reads back off a request.
//!
//! # The rule this module implements
//!
//! `endpoint` is "The URL that users can use to access the Grafana console in the
//! workspace" (`smithy_query(query="shape", shape="WorkspaceDescription")`), so it is not a
//! label a client displays but an ADDRESS it dials: it splices it into a request of its own
//! (`https://<endpoint>/api/org`) to reach that workspace's Grafana HTTP API, or hands it
//! to something that takes a host and nothing else (a resolver, SNI, a `Host` header, an
//! allow-list). So it is a BARE HOST — no scheme, no path — the form the real service's own
//! value is in, and an address is worth nothing to a client that cannot open it: the value
//! announced is the `host[:port]` THIS emulator is reached at
//! ([`announced_authority`]), which is the address that client is already talking to and the
//! one this emulator answers the Grafana HTTP API on ([`crate::service::workspace_api`]).
//!
//! A name Amazon Managed Grafana publishes for a workspace — the workspace's id, the fixed
//! label [`crate::state::WORKSPACE_ENDPOINT_LABEL`] and a Region, under the DNS suffix an
//! endpoint of this provider sits beneath ([`workspace_endpoint`]) — is not such an address:
//! no resolver on the machine a client of this emulator runs on answers it with a port this
//! process bound, so a client that does exactly what the member invites would leave this
//! emulator entirely, and the workspace API keys and service-account tokens the control
//! plane mints could never be used. Writing those same labels over the zone RFC 6761 reserves
//! for the loopback interface is no better: a resolver answers the single label that zone
//! reserves and not labels somebody prepended to it, so such a name is one only this process
//! can answer, and the client that was handed it still reaches nothing. What is announced is
//! therefore an address the PLATFORM's own resolver answers with the interface the core binds
//! on — the address the reading client is already talking to — which is what the suite
//! `tests/all/announced_endpoint_is_dialable.rs` holds every projection to. That name stays
//! one this emulator ANSWERS beside the
//! announced address — a request that carries it as its `Host`, from a client whose own
//! resolver points it here, is read back to the workspace it names
//! ([`crate::state::workspace_id_at_endpoint_host`]) and served by the same plane, and the
//! resolvers of this emulator answer it with the address that plane is served at
//! ([`crate::state::register_published_names`]) — it is simply not what is published.
//!
//! # Which workspace a request addresses
//!
//! Every one of the readings below says only WHICH workspace a request names. None of them
//! authenticates it: [`crate::service::workspace_api::serve`] refuses a request to this plane
//! that presents no bearer credential, and refuses one whose credential is not a live
//! credential of the workspace it addressed, before it reports anything about any record — so
//! an address is a routing fact here and never an authority.
//!
//! The announced address is this emulator's own, which names no workspace — this process
//! answers its whole surface on one host — so WHICH workspace a request to it addresses is
//! said by the CREDENTIAL it presents, the API key or service-account token the control plane
//! minted for ONE workspace (`crate::state::workspace_holding_bearer_token`).
//!
//! Two further addressings name the workspace in the ADDRESS itself and reach the same API,
//! each still carrying a credential of that workspace: the path this emulator also answers
//! ([`workspace_endpoint_path`], read back by [`workspace_at_announced_path`]), and the host
//! the real service publishes for it, above.
//!
//! Nothing here opens a connection or resolves a name: every function reads request parts
//! or a string and returns a string.

use ::service_common::data_plane_addressing as addressing;
use ::smithy_server_runtime::OperationContext;

/// The path segment naming THIS service's data plane, under the reserved namespace every
/// plane this emulator serves on its own endpoint sits beneath
/// ([`addressing::EMULATOR_PATH_NAMESPACE`]): this service's own `arnNamespace`, so no other
/// service's plane can claim the same path.
pub const ENDPOINT_PLANE_SEGMENT: &str = crate::state::GRAFANA_ARN_NAMESPACE;

/// The `host[:port]` this emulator is reached at, for the request `ctx` is answering — the
/// value every projection of a workspace ANNOUNCES as its `endpoint`
/// ([`crate::state::Workspace::to_description`], [`crate::state::Workspace::to_summary`]), so
/// the address a create publishes and the address every later read reports cannot drift from
/// one another.
///
/// Read per request rather than stored, because WHERE this emulator answers is a property of
/// the process and the request that read it, not of the record. The three readings are the
/// shared ones, taken in the order every data plane served at the front door announces an
/// address in:
///
/// * the EMULATOR'S OWN endpoint this request addressed, port included
///   ([`addressing::reached_emulator_endpoint_of_parts`]) — a client configured with one
///   local endpoint resolves nothing else, so it is handed back the very address it is
///   already talking to;
/// * the address this process is served at ([`addressing::served_endpoint_authority`]) for
///   a request that addressed a host of the real service's instead, so an in-process call
///   of another service announces an address that service's caller can reach too;
/// * the base an emulator serving no port at all reports
///   ([`addressing::emulator_endpoint_authority`]) — a host nothing resolves, which is the
///   truth about such an emulator rather than a name of the real service's.
#[must_use]
pub fn announced_authority(ctx: &OperationContext<'_>) -> String {
    addressing::reached_emulator_endpoint_of_parts(ctx.parts())
        .or_else(|| addressing::served_endpoint_authority(ctx.endpoint().as_str()))
        .unwrap_or_else(|| addressing::emulator_endpoint_authority(ctx))
}

/// The host AMAZON MANAGED GRAFANA ITSELF publishes for the workspace `workspace_id` in
/// `region`: `<workspaceId>.grafana-workspace.<region>.amazonaws.com`.
///
/// It is NOT what the control plane announces (see the module docs): a name in a zone this
/// provider serves resolves nowhere near this process, so the value every projection carries
/// is the address this emulator is reached at ([`announced_authority`]). This name is ANSWERED
/// beside that address, for a client whose own resolver points it here: its first label names
/// WHICH workspace a request carrying it addresses
/// ([`crate::state::workspace_id_at_endpoint_host`] is the reading back), and the resolvers of
/// this emulator answer it with the address the workspace's Grafana HTTP API is served at
/// ([`crate::state::register_published_names`]).
#[must_use]
pub fn workspace_endpoint(workspace_id: &str, region: &str) -> String {
    format!(
        "{workspace_id}.{}.{region}.{}",
        crate::state::WORKSPACE_ENDPOINT_LABEL,
        crate::state::AWS_ENDPOINT_SUFFIX
    )
}

/// The path a workspace's Grafana HTTP API is also served under on this emulator's own
/// endpoint: `/_aws/grafana/<workspaceId>`.
///
/// The addressing for a client that names the workspace in the ADDRESS: it carries what the
/// provider's own host carries in its first label — WHICH workspace is named — in a path
/// beneath this emulator's own authority instead. It is not what `endpoint` announces,
/// because that member carries a bare host and nothing else.
///
/// Naming a workspace is not authority over it: a request served under this path still has to
/// present a live credential of THAT workspace, which
/// [`crate::service::workspace_api::serve`] settles before it reports anything about the
/// record.
#[must_use]
pub fn workspace_endpoint_path(workspace_id: &str) -> String {
    format!(
        "/{}/{ENDPOINT_PLANE_SEGMENT}/{workspace_id}",
        addressing::EMULATOR_PATH_NAMESPACE
    )
}

/// The workspace an endpoint path NAMES, and the Grafana route beneath it — and `None`
/// for a path that is not a workspace endpoint of this service.
///
/// The inverse of [`workspace_endpoint_path`]: the first label of the provider's own host
/// travels in a path segment here, so the segment must satisfy `WorkspaceId`
/// ([`crate::state::is_workspace_id`]) exactly as that label does. A request that named no
/// route under the endpoint addresses the Grafana API's own root (`/`).
///
/// This is ROUTING and not authentication: the id it reads is the workspace a request names,
/// which [`crate::service::workspace_api::serve`] then requires a live credential OF that
/// workspace for — a request presenting no bearer credential, or one the named workspace does
/// not hold, is refused there before any record is reported on.
#[must_use]
pub fn workspace_at_announced_path(path: &str) -> Option<(String, String)> {
    let (namespace, rest) = addressing::first_segment(path)?;
    if namespace != addressing::EMULATOR_PATH_NAMESPACE {
        return None;
    }
    let (plane, rest) = addressing::first_segment(rest)?;
    if plane != ENDPOINT_PLANE_SEGMENT {
        return None;
    }
    let (workspace_id, route) = addressing::first_segment(rest)?;
    crate::state::is_workspace_id(workspace_id)
        .then(|| (workspace_id.to_string(), route.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the host Amazon Managed Grafana itself publishes for a workspace is its id, the
    /// fixed `grafana-workspace` label and the region, under the provider's DNS suffix,
    /// carrying no scheme, no port and no path — the name this emulator ANSWERS beside the
    /// address it announces, which reads back as exactly the workspace it names.
    ///
    /// The rows span what the rule generalises over: which workspace (the lowest id, an id
    /// of hex letters, a minted one) and which region (one of each AWS region-name shape a
    /// request can be signed for).
    #[test]
    fn the_providers_own_host_is_the_workspaces_own_dns_name() {
        // (case, the workspace id, the region the request was served in)
        let rows: &[(&str, &str, &str)] = &[
            ("a minted id in a two-part region", "g-0123456789", "us-east-1"),
            ("an id of hex letters", "g-abcdef0123", "eu-west-1"),
            ("the lowest id", "g-0000000000", "ap-northeast-2"),
            ("the highest id", "g-ffffffffff", "eu-central-1"),
            ("a region with a direction and a number", "g-00000000ff", "sa-east-1"),
        ];
        for (case, workspace_id, region) in rows {
            let announced = workspace_endpoint(workspace_id, region);
            let want = format!("{workspace_id}.grafana-workspace.{region}.amazonaws.com");
            assert_eq!(
                announced, want,
                "case {case:?}: expected {want:?}, got {announced:?}"
            );
            let labels: Vec<&str> = announced.split('.').collect();
            assert_eq!(
                &labels[..3],
                &[*workspace_id, "grafana-workspace", *region],
                "case {case:?}: the first three labels name the workspace, the fixed label \
                 and the region, got {announced:?}"
            );
            assert!(
                !announced.contains('/')
                    && !announced.contains("://")
                    && !announced.contains(':'),
                "case {case:?}: the provider's own host carries no scheme, port or path, got \
                 {announced:?}"
            );
            let read_back = crate::state::workspace_id_at_endpoint_host(&announced);
            assert_eq!(
                read_back,
                Some((*workspace_id).to_string()),
                "case {case:?}: the provider's own host must read back as its own workspace, \
                 got {read_back:?}"
            );
        }
    }

    /// RULE: the path addressing names its workspace and the Grafana route beneath it, and
    /// reads back as exactly that workspace.
    #[test]
    fn the_path_addressing_reads_back_as_the_workspace_it_names() {
        let rows: &[(&str, &str)] = &[
            ("a minted id", "g-0123456789"),
            ("an id of hex letters", "g-abcdef0123"),
            ("an id ending in letters", "g-00000000ff"),
            ("the lowest id", "g-0000000000"),
        ];
        for (case, workspace_id) in rows {
            let path = workspace_endpoint_path(workspace_id);
            let want = format!("/_aws/grafana/{workspace_id}");
            assert_eq!(
                path, want,
                "case {case:?}: expected {want:?}, got {path:?}"
            );
            let read_back = workspace_at_announced_path(&format!("{path}/api/org"));
            assert_eq!(
                read_back,
                Some(((*workspace_id).to_string(), "/api/org".to_string())),
                "case {case:?}: the endpoint path must read back as its workspace and \
                 route, got {read_back:?}"
            );
        }
    }

    /// RULE: only a path under this service's own plane segment that names a `WorkspaceId`
    /// is a workspace endpoint path of this service; everything else is claimed by nothing
    /// here.
    #[test]
    fn a_path_that_is_no_workspace_endpoint_names_no_workspace() {
        /// One row: the case, the path, and the workspace and route it names.
        type Row = (&'static str, &'static str, Option<(&'static str, &'static str)>);
        let rows: &[Row] = &[
            (
                "the endpoint itself",
                "/_aws/grafana/g-0123456789",
                Some(("g-0123456789", "/")),
            ),
            (
                "a route beneath it",
                "/_aws/grafana/g-0123456789/api/org",
                Some(("g-0123456789", "/api/org")),
            ),
            (
                "a deeper route beneath it",
                "/_aws/grafana/g-0123456789/api/org/users",
                Some(("g-0123456789", "/api/org/users")),
            ),
            ("a control-plane route", "/workspaces/g-0123456789", None),
            ("another service's plane", "/_aws/athena/g-0123456789", None),
            ("no namespace segment", "/grafana/g-0123456789/api/org", None),
            (
                "an id outside WorkspaceId",
                "/_aws/grafana/not-a-workspace/api/org",
                None,
            ),
            (
                "an id in upper case, which WorkspaceId admits nowhere",
                "/_aws/grafana/G-0123456789/api/org",
                None,
            ),
            ("no workspace at all", "/_aws/grafana", None),
            ("a relative path", "_aws/grafana/g-0123456789", None),
        ];
        for (case, path, want) in rows {
            let read = workspace_at_announced_path(path);
            let expected =
                want.map(|(id, route)| (id.to_string(), route.to_string()));
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?} for {path:?}, got {read:?}"
            );
        }
    }
}
