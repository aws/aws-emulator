// SPDX-License-Identifier: CC0-1.0

//! The two clone URLs a repository's metadata announces.
//!
//! `cloneUrlHttp` is "The URL to use for cloning the repository over HTTPS" and
//! `cloneUrlSsh` "The URL to use for cloning the repository over SSH"
//! (`smithy_query(query="shape",shape="RepositoryMetadata")`). Neither is a value a
//! caller supplies or this service stores: CodeCommit PUBLISHES the git transport of
//! every repository of a Region at one host, `git-codecommit.<region>.amazonaws.com`,
//! and addresses a repository on that host by NAME under `/v1/repos/`. So each member is
//! that one form with two variable parts — the Region the repository lives in and the
//! name it currently carries — while the scheme, the host and the path prefix are fixed
//! text, and the two members differ only in the scheme each of them documents.
//!
//! The form is what makes the value a clone URL rather than a label of this process:
//! it is the only place a `RepositoryMetadata` carries the repository's Region, which
//! is what the credential tooling documented for this transport reads out of the URL
//! to sign for, and it is the same value off this machine as on it — a URL a caller
//! stores in a pipeline, an inventory record or a `git remote` on another host.
//!
//! It is an address this emulator answers, for the same reason its API endpoint is: a
//! client reaches this emulator by pointing an AWS host at it, and a git request
//! arriving under this host's label is claimed by PATH (`crate::service`, which claims
//! it for exactly that route key) and served by [`crate::service::git_http`]. The
//! address this MACHINE holds open for the same transport is kept beside it
//! ([`super::git_endpoint`]), for a client that dials this process directly.
//!
//! The Region is the repository's OWN: a repository lives in one Region, and the Region
//! that addresses its git transport is the one that addresses the repository — the same
//! Region its ARN names. Both members are rendered on every read, so a renamed
//! repository announces its new name and nothing can go stale.

/// The first label of the host CodeCommit publishes a repository's git transport at.
///
/// It is not this service's own endpoint prefix — `codecommit` names the API endpoint —
/// so it names no emulated service, which is why a git request addressed under it is
/// this service's to claim by path ([`crate::service`]).
pub const GIT_ENDPOINT_PREFIX: &str = "git-codecommit";

/// The path a clone URL addresses a repository by name under: ONE host serves every
/// repository of a Region, and the path is what names which.
const REPOSITORY_PATH_PREFIX: &str = "/v1/repos/";

/// The host CodeCommit publishes the git transport of `region` at, rendered by the one
/// reading this workspace has of a service's regional endpoint host.
#[must_use]
pub fn git_host(region: &str) -> String {
    ::service_common::data_plane_addressing::service_endpoint_host(GIT_ENDPOINT_PREFIX, region)
}

/// "The URL to use for cloning the repository over HTTPS" for the repository `name`
/// of `region`.
#[must_use]
pub fn clone_url_http(region: &str, name: &str) -> String {
    clone_url("https", region, name)
}

/// "The URL to use for cloning the repository over SSH" for the same repository: the
/// SAME host and path, under the scheme THIS member documents.
#[must_use]
pub fn clone_url_ssh(region: &str, name: &str) -> String {
    clone_url("ssh", region, name)
}

/// The one composition behind both members, so they cannot disagree about anything but
/// their scheme.
fn clone_url(scheme: &str, region: &str, name: &str) -> String {
    format!(
        "{scheme}://{}{REPOSITORY_PATH_PREFIX}{name}",
        git_host(region)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a clone URL is the published form — the scheme the member documents, the
    /// git host CodeCommit publishes for the repository's Region, and the repository's
    /// name under `/v1/repos/` — with the Region and the name as its only variable
    /// parts, and no port.
    ///
    /// The rows span what the form varies with: the Region (several commercial ones,
    /// whose names differ in length) and the repository name across what
    /// `RepositoryName` admits — `[\w\.-]{1,100}`
    /// (`smithy_query(query="shape",shape="RepositoryName")`) — at both of its published
    /// bounds and over every character class its pattern allows.
    #[test]
    fn a_clone_url_is_the_published_form_of_its_region_and_name() {
        let regions = ["us-west-2", "eu-west-1", "ap-southeast-4"];
        let names: [(&str, String); 4] = [
            ("a one-character name", "r".to_string()),
            ("a plain name", "clone-urls".to_string()),
            (
                "every punctuation the name pattern admits",
                "Clone_urls.v2-3".to_string(),
            ),
            ("a name at the 100-character maximum", "n".repeat(100)),
        ];
        for region in regions {
            for (label, name) in &names {
                let case = format!("{label} in {region}");
                let http = clone_url_http(region, name);
                let ssh = clone_url_ssh(region, name);
                assert_eq!(
                    http,
                    format!("https://git-codecommit.{region}.amazonaws.com/v1/repos/{name}"),
                    "case {case:?}: expected the published HTTPS clone URL, got {http:?}"
                );
                assert_eq!(
                    ssh,
                    format!("ssh://git-codecommit.{region}.amazonaws.com/v1/repos/{name}"),
                    "case {case:?}: expected the published SSH clone URL, got {ssh:?}"
                );
                // The two members are one announcement: the same host and the same
                // path, differing only in the scheme each of them documents.
                assert_eq!(
                    http.strip_prefix("https"),
                    ssh.strip_prefix("ssh"),
                    "case {case:?}: both members name one address, got {http:?} and {ssh:?}"
                );
                // No port in either: the published host is reached on the default port
                // of each scheme.
                assert!(
                    !git_host(region).contains(':'),
                    "case {case:?}: the published git host carries no port, got {:?}",
                    git_host(region)
                );
            }
        }
    }
}
