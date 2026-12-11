// SPDX-License-Identifier: CC0-1.0

//! What an Aurora GLOBAL DATABASE publishes for its WRITER endpoint.
//!
//! `GlobalCluster$Endpoint` is "the writer endpoint for the new global database cluster. This
//! endpoint always points to the writer DB instance in the current primary cluster"
//! (`smithy_query(query="doc",shape="GlobalCluster",member="Endpoint")`), and it is a HOST and
//! nothing else — the shape carries no port of its own, so a client composes the address it
//! dials from this value and the `Port` the global database's primary member cluster publishes
//! ([`super::DbClusterRecord::published_port`]).
//!
//! A value a client RESOLVES and then DIALS has to lead back to the process that handed it out.
//! AWS owns the DNS of its endpoint domains and answers the name it mints for a global database
//! there; this emulator owns no zone and runs no name service of its own — the core binds every
//! resource listener on the one interface the operator chose and answers nothing about names
//! (`vendor/server/src/listeners.rs`) — so a name composed HERE resolves nowhere on the machine
//! a client runs on and would be no writer endpoint at all. What this process can publish is the
//! ADDRESS it answers those writer sessions at: exactly what a DB cluster whose plane this
//! emulator serves publishes for its own two endpoints ([`super::DbClusterRecord::endpoint`]),
//! and what a resource whose plane is served at this process's front door publishes
//! ([`super::reached_emulator_host`]).
//!
//! So a global database publishes, in this order:
//!
//! * the host this emulator answers its CURRENT PRIMARY member cluster's writer plane at — the
//!   member `GlobalClusterMember$IsWriter` marks, whose writer DB instance this endpoint
//!   "always points to", so a promotion that moves the primary moves what the endpoint leads
//!   to;
//! * else the host this emulator was reached at, for a global database holding no primary
//!   cluster of this store — "you can create a global database that is initially empty" and it
//!   still publishes the endpoint its writer is reached at — that being the one address this
//!   process answers on, and the interface every listener its clusters are later given is bound
//!   on;
//! * else the name RFC 6761 reserves for that interface
//!   ([`::service_common::data_plane_addressing::LOOPBACK_ZONE`]), for a global database created
//!   through a call that reached this emulator at no address of its own — an in-process call
//!   that dialled nothing, and one addressed to a host of AWS's own.

/// The writer endpoint ONE global database publishes: the host this emulator answers the writer
/// sessions of its primary member cluster at.
///
/// `primary_writer_host` is the address its current primary cluster publishes for its own writer
/// endpoint, where this store holds that cluster and this emulator answers a plane for it
/// ([`super::ComAmazonawsRdsAmazonrdsv19State::global_cluster_primary_writer_host`]), and
/// `reached_host` the address this emulator was reached at when the global database was created
/// ([`super::reached_emulator_host`]).
///
/// A HOST and nothing else: any port either value carries is dropped
/// ([`::service_common::data_plane_addressing::host_only`]), because the port a client composes
/// this value with is the primary member cluster's own `Port` member, and a port written here
/// would appear twice in the address that client dials.
#[must_use]
pub fn global_cluster_endpoint_host(
    primary_writer_host: Option<&str>,
    reached_host: Option<&str>,
) -> String {
    let published = primary_writer_host
        .or(reached_host)
        .unwrap_or(::service_common::data_plane_addressing::LOOPBACK_ZONE);
    ::service_common::data_plane_addressing::host_only(published).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: what a global database publishes is the ADDRESS this emulator answers its primary
    /// cluster's writer plane at — that primary's own published writer host where it has one,
    /// else the address this process was reached at — and never a name composed from the
    /// resource's identifier, which no resolver on a client's machine answers.
    #[test]
    fn the_writer_endpoint_is_the_address_the_writer_plane_is_answered_at() {
        // The rows span what the derivation generalises over: a global database whose primary
        // publishes an address of its own (a loopback listener by address and by the reserved
        // name, a host an operator serves this emulator at, and one carrying a port), one
        // holding no primary at all, which falls back to the address the create was reached at
        // (both loopback literals and an operator's own host), and one created through a call
        // that reached this emulator at no address at all.
        let rows: &[(&str, Option<&str>, Option<&str>, &str)] = &[
            (
                "a primary answered on the IPv4 loopback",
                Some("127.0.0.1"),
                Some("127.0.0.1"),
                "127.0.0.1",
            ),
            (
                "a primary answered on the loopback by name",
                Some("localhost"),
                Some("127.0.0.1"),
                "localhost",
            ),
            (
                "a primary answered at a host an operator serves this emulator at",
                Some("emulator.internal"),
                Some("emulator.internal"),
                "emulator.internal",
            ),
            (
                "a primary whose published address carries a port",
                Some("127.0.0.1:41509"),
                None,
                "127.0.0.1",
            ),
            (
                "no primary, created at the loopback literal",
                None,
                Some("127.0.0.1"),
                "127.0.0.1",
            ),
            (
                "no primary, created at the IPv6 loopback",
                None,
                Some("[::1]"),
                "[::1]",
            ),
            (
                "no primary, created at an operator's own host",
                None,
                Some("emulator.internal"),
                "emulator.internal",
            ),
            (
                "no primary and no address of its own",
                None,
                None,
                ::service_common::data_plane_addressing::LOOPBACK_ZONE,
            ),
        ];
        for (case, primary, reached, expected) in rows {
            let published = global_cluster_endpoint_host(*primary, *reached);
            assert_eq!(
                &published, expected,
                "case {case:?}: expected the writer plane's address {expected:?}, got \
                 {published:?}"
            );
            assert!(
                !published.contains(':') || published.starts_with('['),
                "case {case:?}: an endpoint member carries no port, got {published:?}"
            );
            assert!(
                !::service_common::data_plane_addressing::addresses_an_aws_endpoint(&published),
                "case {case:?}: a global database of this process publishes no address in a zone \
                 AWS serves, got {published:?}"
            );
        }
    }

    /// RULE: a global database of a process reached on the loopback interface — the interface the
    /// core binds on unless the operator names another address — publishes an address of that
    /// interface, so the pair it forms with the primary cluster's `Port` is one a session opens
    /// on.
    #[test]
    fn an_address_published_for_this_process_names_the_interface_the_core_binds() {
        // The rows span the addresses a create arrives at that name no routable host of their
        // own, which is every address the core binds by default: both loopback literals, the
        // reserved loopback name, and no address at all.
        let rows: &[(&str, Option<&str>)] = &[
            ("no address of its own", None),
            ("the IPv4 loopback", Some("127.0.0.1:9297")),
            ("the IPv6 loopback", Some("[::1]:9297")),
            ("the reserved loopback name", Some("localhost:41509")),
        ];
        for (case, reached) in rows {
            let published = global_cluster_endpoint_host(None, *reached);
            assert!(
                ::service_common::data_plane_addressing::names_the_loopback_interface(&published),
                "case {case:?}: expected an address of the interface this emulator answers on, \
                 got {published:?}"
            );
        }
    }
}
