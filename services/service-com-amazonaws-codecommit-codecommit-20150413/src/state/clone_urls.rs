// SPDX-License-Identifier: CC0-1.0

//! The two clone URLs a repository's metadata announces, and the ADDRESS both of them
//! are composed on.
//!
//! `cloneUrlHttp` is "The URL to use for cloning the repository over HTTPS" and
//! `cloneUrlSsh` "The URL to use for cloning the repository over SSH"
//! (`smithy_query(query="shape",shape="RepositoryMetadata")`). Neither is a value a
//! caller supplies or this service stores: both are ADDRESSES of the repository's git
//! transport, which the service composes from the endpoint it serves that transport on
//! and the name the repository currently carries, under `/v1/repos/` — the path form
//! CodeCommit addresses a repository by and the one this emulator's own transport is
//! served at ([`crate::service::git_http`]).
//!
//! The endpoint half is the address THIS EMULATOR answers on, never
//! `git-codecommit.<region>.amazonaws.com`: a clone URL exists to be handed to a git
//! client, and a client that dials AWS's published host reaches the real service or
//! nothing at all. So the announced authority is the address this machine holds open for
//! the git transport ([`super::git_endpoint`]) when one is open, and otherwise the
//! endpoint the reading request itself reached this emulator at — where the caller is
//! already talking, and where a git request is claimed by path all the same
//! ([`crate::service`]).
//!
//! Both members are rendered on every read, from the repository's current name and the
//! endpoint of the call doing the reading, so a renamed repository announces its new
//! name and nothing can go stale. The two differ only in the scheme each of them
//! documents.

/// The first label of the host CodeCommit publishes a repository's git transport at.
///
/// It is not this service's own endpoint prefix — `codecommit` names the API endpoint —
/// so it names no emulated service, which is why a git request addressed under it is
/// this service's to claim ([`crate::service`]): a client handed CodeCommit's published
/// host and pointed at this emulator reaches the transport too.
pub const GIT_ENDPOINT_PREFIX: &str = "git-codecommit";

/// The scheme the SSH member documents, which is the only thing that separates it from
/// the HTTPS one: one address, announced under each of the two schemes a clone URL is
/// documented for.
const SSH_SCHEME: &str = "ssh";

/// The scheme the HTTPS member is announced under when the address was not read off a
/// listener that reports which half of itself it answers.
const DEFAULT_HTTP_SCHEME: &str = "https";

/// The endpoint a repository's clone URLs are composed on: the authority a git client
/// dials and the scheme that authority answers over.
///
/// Built per call from the request being served ([`ServingEndpoint::from_request`]) and
/// then pointed at the address this machine holds open for the transport when there is
/// one ([`ServingEndpoint::serving_git_at`]), so every face that reports a
/// `RepositoryMetadata` announces the same address for the same emulator.
#[derive(Debug, Clone)]
pub struct ServingEndpoint {
    /// The `host[:port]` a client dials.
    authority: String,
    /// The scheme the HTTPS member names: the half of that address a git client can
    /// authenticate over, as the listener reports it.
    scheme: String,
}

impl ServingEndpoint {
    /// The endpoint the REQUEST being served reached this emulator at.
    ///
    /// A URL an operation announces has to lead back to where the caller is already
    /// talking, which is what [`::service_common::data_plane_addressing::reached_endpoint_host`]
    /// reads: the host the request addressed, and the service's published git host for a
    /// request that named none at all.
    #[must_use]
    pub fn from_request(ctx: &::smithy_server_runtime::OperationContext<'_>) -> Self {
        let parts = ctx.parts();
        let host = parts
            .headers
            .get(::http::header::HOST)
            .and_then(|value| value.to_str().ok());
        let authority = ::service_common::data_plane_addressing::reached_endpoint_host(
            &parts.uri.to_string(),
            host,
            GIT_ENDPOINT_PREFIX,
            &super::region_of(parts),
        );
        Self {
            authority,
            scheme: DEFAULT_HTTP_SCHEME.to_string(),
        }
    }

    /// The same endpoint, moved onto the address this machine holds OPEN for the git
    /// transport when `origin` names one — `<scheme>://<host>:<port>`, as
    /// [`super::git_endpoint::GitEndpoint::origin`] reports it.
    ///
    /// That address is the one a git client on this machine dials and the one whose
    /// scheme is known to be answered, so it is announced in preference to the endpoint
    /// the control-plane call arrived on. `None` — an engine that vends no listener —
    /// leaves the endpoint as it was.
    #[must_use]
    pub fn serving_git_at(self, origin: Option<&str>) -> Self {
        let Some((scheme, authority)) = origin.and_then(|origin| origin.split_once("://")) else {
            return self;
        };
        if scheme.is_empty() || authority.is_empty() {
            return self;
        }
        Self {
            authority: authority.trim_end_matches('/').to_string(),
            scheme: scheme.to_string(),
        }
    }

    /// "The URL to use for cloning the repository over HTTPS" for the repository `name`:
    /// this endpoint, with the repository named under the path the transport serves it
    /// at.
    #[must_use]
    pub fn clone_url_http(&self, name: &str) -> String {
        self.clone_url(&self.scheme, name)
    }

    /// "The URL to use for cloning the repository over SSH" for the same repository: the
    /// SAME authority and path, under the scheme THIS member documents.
    #[must_use]
    pub fn clone_url_ssh(&self, name: &str) -> String {
        self.clone_url(SSH_SCHEME, name)
    }

    /// The one composition behind both members, so they cannot disagree about anything
    /// but their scheme. The path prefix is the transport's own
    /// ([`crate::service::git_http::REPOS_PREFIX`]), so the announced URL and the route
    /// that serves it are one path.
    fn clone_url(&self, scheme: &str, name: &str) -> String {
        format!(
            "{scheme}://{}{}{name}",
            self.authority,
            crate::service::git_http::REPOS_PREFIX
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a clone URL is this emulator's own git endpoint with the repository named
    /// under the transport's path — the authority the endpoint reports, the scheme the
    /// member documents, and `/v1/repos/<name>` — and never AWS's published git host,
    /// which no client of this emulator can reach.
    ///
    /// The rows span what the composition varies with: the address forms a core listener
    /// is reported at (an IPv4 literal with a port, a bracketed IPv6 one, a name), the
    /// scheme it answers, and the repository name across what `RepositoryName` admits —
    /// `[\w\.-]{1,100}` (`smithy_query(query="shape",shape="RepositoryName")`) — at both
    /// of its published bounds and over every character class its pattern allows.
    #[test]
    fn a_clone_url_is_the_served_endpoint_with_the_repository_under_the_transport_path() {
        let origins = [
            ("a loopback listener", "https://127.0.0.1:39567"),
            ("an IPv6 listener", "https://[::1]:40127"),
            ("a listener on a name", "https://localhost:8443"),
            ("a listener serving the clear half", "http://127.0.0.1:1234"),
        ];
        let names: [(&str, String); 4] = [
            ("a one-character name", "r".to_string()),
            ("a plain name", "clone-urls".to_string()),
            (
                "every punctuation the name pattern admits",
                "Clone_urls.v2-3".to_string(),
            ),
            ("a name at the 100-character maximum", "n".repeat(100)),
        ];
        for (origin_label, origin) in origins {
            let (scheme, authority) = origin.split_once("://").expect("an origin with a scheme");
            // The endpoint a reading call arrived on, moved onto the address this
            // machine holds open for the transport.
            let endpoint = ServingEndpoint {
                authority: "codecommit.us-west-2.amazonaws.com".to_string(),
                scheme: DEFAULT_HTTP_SCHEME.to_string(),
            }
            .serving_git_at(Some(origin));
            for (name_label, name) in &names {
                let case = format!("{name_label} at {origin_label}");
                let http = endpoint.clone_url_http(name);
                let ssh = endpoint.clone_url_ssh(name);
                assert_eq!(
                    http,
                    format!("{scheme}://{authority}/v1/repos/{name}"),
                    "case {case:?}: expected the served endpoint's HTTPS clone URL, got {http:?}"
                );
                assert_eq!(
                    ssh,
                    format!("ssh://{authority}/v1/repos/{name}"),
                    "case {case:?}: expected the served endpoint's SSH clone URL, got {ssh:?}"
                );
                // The two members are one announcement: the same authority and the same
                // path, differing only in the scheme each of them documents.
                assert_eq!(
                    http.strip_prefix(scheme),
                    ssh.strip_prefix(SSH_SCHEME),
                    "case {case:?}: both members name one address, got {http:?} and {ssh:?}"
                );
                // Never AWS's own published git host: a client handed that URL reaches
                // the real service or nothing, not this emulator.
                assert!(
                    !http.contains(GIT_ENDPOINT_PREFIX) && !ssh.contains(GIT_ENDPOINT_PREFIX),
                    "case {case:?}: expected this emulator's own address, got {http:?} and \
                     {ssh:?}"
                );
            }
        }
    }

    /// An endpoint with no listener behind it keeps the address the reading call reached:
    /// an engine that vends no listener still announces a URL this emulator serves, and
    /// an origin that names no authority changes nothing.
    #[test]
    fn an_endpoint_without_a_listener_keeps_the_address_the_call_reached() {
        let reached = ServingEndpoint {
            authority: "127.0.0.1:44319".to_string(),
            scheme: DEFAULT_HTTP_SCHEME.to_string(),
        };
        let rows: [(&str, Option<&str>); 4] = [
            ("no listener at all", None),
            ("an origin naming no authority", Some("https://")),
            ("an origin naming no scheme", Some("127.0.0.1:1")),
            ("an empty origin", Some("")),
        ];
        for (case, origin) in rows {
            let announced = reached.clone().serving_git_at(origin).clone_url_http("repo");
            assert_eq!(
                announced, "https://127.0.0.1:44319/v1/repos/repo",
                "case {case:?}: expected the address the call reached, got {announced:?}"
            );
        }
    }
}
