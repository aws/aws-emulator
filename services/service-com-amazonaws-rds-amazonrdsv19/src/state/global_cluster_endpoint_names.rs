// SPDX-License-Identifier: CC0-1.0

//! The DNS HOST NAME an Aurora GLOBAL DATABASE MINTS for its writer endpoint.
//!
//! `GlobalCluster$Endpoint` is "the writer endpoint for the new global database cluster. This
//! endpoint always points to the writer DB instance in the current primary cluster"
//! (`smithy_query(query="shape",shape="GlobalCluster")`), and it is a HOST and nothing else —
//! the shape carries no port of its own, so a client composes the address it dials from this
//! name and the `Port` the global database's primary member cluster publishes.
//!
//! A name composed here is minted by the GLOBAL DATABASE, from the identifier the request
//! supplied and the global database's own server-assigned label:
//!
//! * `<identifier>.global-<label>.global.<suffix>`
//!
//! so the identifier a client knows the global database by is the name's LEADING LABEL. That
//! derivation is the point of the member: a client that built a connection string out of
//! `DescribeGlobalClusters`, or failover tooling that matches an endpoint back to the resource
//! that owns it, tells one global database's endpoint from another's by that label alone. It is
//! minted from the RECORD, so it exists whatever the global database's membership is — "you can
//! create a global database that is initially empty" and it still publishes the endpoint its
//! writer will be reached at — and a rename moves it, the identifier being the record's.
//!
//! The SUFFIX is the zone this emulator may announce a name of its own in, read off the address
//! the global database's control plane was reached at
//! ([`::service_common::data_plane_addressing::announced_zone_of_authority`], the workspace's one
//! reading of that question): a name a client is handed is one it RESOLVES and then dials, so it
//! has to lead back to this process. For the interface the core binds by default that zone is the
//! one RFC 6761 reserves for the loopback interface, so `<name>` beside the primary cluster's own
//! `Port` reaches the plane this emulator answers that cluster's writer sessions on — the very
//! plane the primary's own endpoint reaches ([`super::DbClusterRecord::endpoint`], which mints the
//! cluster's two names the same way).

/// The label a global database's WRITER endpoint carries in front of its server-assigned one:
/// `<identifier>.global-<label>.…`, the published form of "the writer endpoint for the … global
/// database cluster".
pub const GLOBAL_CLUSTER_WRITER_LABEL: &str = "global-";

/// The label every global database's endpoint name carries between its server-assigned label and
/// the suffix: a global database spans Regions — "a single database that spans multiple Amazon Web
/// Services Regions" — so where a REGIONAL resource's endpoint names the Region it was created in
/// ([`super::cluster_endpoint_host`]), a global database's names none and sits under this one
/// instead.
pub const GLOBAL_DATABASE_LABEL: &str = "global";

/// The writer endpoint host name of one global database: its `identifier`, the writer label with
/// the global database's own server-assigned `label` behind it, the label every global database's
/// name sits under, and the DNS `suffix` that zone resolves in
/// ([`global_cluster_endpoint_suffix`]).
///
/// A HOST and nothing else: no port, no scheme.
#[must_use]
pub fn global_cluster_endpoint_host(identifier: &str, label: &str, suffix: &str) -> String {
    format!("{identifier}.{GLOBAL_CLUSTER_WRITER_LABEL}{label}.{GLOBAL_DATABASE_LABEL}.{suffix}")
}

/// The server-assigned LABEL the name of the global database whose `GlobalClusterResourceId` is
/// `resource_id` carries: that id's own opaque token, the part behind the `cluster-` prefix
/// [`super::mint_global_cluster_resource_id`] writes it under.
///
/// Read off the id the create minted rather than minted again here, so the label is immutable for
/// the life of the global database — a rename moves the leading label and nothing else — and no
/// two global databases of one store can carry the same one.
#[must_use]
pub fn global_cluster_endpoint_label(resource_id: &str) -> &str {
    resource_id
        .split_once('-')
        .map_or(resource_id, |(_prefix, token)| token)
}

/// The DNS SUFFIX the name a global database mints sits under: the control plane's own endpoint
/// label — the first label of `engine_domain` ([`super::endpoint_domain`]), `rds` for an Amazon
/// RDS global database — under the zone this emulator may announce a name in, read off
/// `reached_host`, the address this global database's control plane was reached at.
///
/// `None` for a global database created through a call that reached this emulator at no address of
/// its own — an in-process call that dialled nothing, and one addressed to a host of AWS's own —
/// whose name sits in the zone RFC 6761 reserves for the interface the core binds on, that being
/// where this process answers.
#[must_use]
pub fn global_cluster_endpoint_suffix(engine_domain: &str, reached_host: Option<&str>) -> String {
    let zone = reached_host.map_or_else(
        || ::service_common::data_plane_addressing::LOOPBACK_ZONE.to_string(),
        ::service_common::data_plane_addressing::announced_zone_of_authority,
    );
    served_endpoint_suffix(engine_domain, &zone)
}

/// The suffix a name THIS emulator announces sits under: the control plane's own endpoint
/// LABEL — the first label of `engine_domain`, `rds` for Amazon RDS — under `zone`, the zone
/// this emulator may announce a name of its own in.
///
/// The label is kept so that the name still says which control plane published it, while the
/// rest of the AWS domain is dropped: a name a client is handed has to RESOLVE on the machine
/// that client runs on, and `<…>.rds.amazonaws.com` resolves to AWS. `engine_domain` with no
/// label separator at all is its own label, so a suffix is composed whatever it carries.
fn served_endpoint_suffix(engine_domain: &str, zone: &str) -> String {
    let label = engine_domain
        .split_once('.')
        .map_or(engine_domain, |(label, _rest)| label);
    format!("{label}.{zone}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the name a global database mints LEADS with the identifier the request supplied,
    /// carries the global database's own server-assigned label behind it, and ends in the suffix
    /// the zone this emulator announces names in composes — never an address, and never a name a
    /// resolver answers outside this machine.
    #[test]
    fn the_writer_endpoint_name_leads_with_the_global_cluster_identifier() {
        // The rows span what the composition generalises over: the identifier (short, long,
        // hyphenated, digit-carrying), the minted resource id behind it, and the address the
        // create reached this emulator at (none at all, the loopback literal with a port, the
        // loopback by name, a host of AWS's own, and a host an operator serves this emulator at).
        let rows: &[(&str, &str, &str, Option<&str>, &str)] = &[
            (
                "an in-process create",
                "sim2real-cfnrds-gc-1757",
                "cluster-0123456789abcdef",
                None,
                "emu-gc.global-0123456789abcdef.global.rds.localhost",
            ),
            (
                "the loopback literal with a port",
                "g",
                "cluster-fedcba9876543210",
                Some("127.0.0.1:9297"),
                "emu-gc.global-fedcba9876543210.global.rds.localhost",
            ),
            (
                "the loopback by name",
                "emu-global-pg16",
                "cluster-00112233445566aa",
                Some("localhost:41509"),
                "emu-gc.global-00112233445566aa.global.rds.localhost",
            ),
            (
                "a host of AWS's own",
                "emu-global-mysql",
                "cluster-a0b1c2d3e4f50617",
                Some("rds.us-west-2.amazonaws.com"),
                "emu-gc.global-a0b1c2d3e4f50617.global.rds.localhost",
            ),
            (
                "a host an operator serves this emulator at",
                "emu-global-uncatalogued",
                "cluster-99887766554433aa",
                Some("emulator.internal:9297"),
                "emu-gc.global-99887766554433aa.global.rds.emulator.internal",
            ),
        ];
        for (case, identifier, resource_id, reached, expected_for_emu_gc) in rows {
            let suffix = global_cluster_endpoint_suffix(super::super::RDS_ENDPOINT_DOMAIN, *reached);
            let label = global_cluster_endpoint_label(resource_id);
            let name = global_cluster_endpoint_host(identifier, label, &suffix);
            // The identifier leads the name: the one thing a client ties an endpoint back to the
            // resource that owns it by.
            assert_eq!(
                name.split('.').next(),
                Some(*identifier),
                "case {case:?}: expected the identifier {identifier:?} as the leading label, got \
                 {name:?}"
            );
            assert!(
                name.contains(&format!(".{GLOBAL_CLUSTER_WRITER_LABEL}{label}.")),
                "case {case:?}: expected the global database's own label {label:?} behind the \
                 writer label, got {name:?}"
            );
            assert!(
                !name.contains(':'),
                "case {case:?}: an endpoint member carries no port, got {name:?}"
            );
            assert!(
                !::service_common::data_plane_addressing::addresses_an_aws_endpoint(&name),
                "case {case:?}: a global database of this process announces no name in a zone AWS \
                 serves, got {name:?}"
            );
            // The composition is the identifier's alone: the same row under another identifier
            // differs in the leading label and in nothing else.
            let sibling = global_cluster_endpoint_host("emu-gc", label, &suffix);
            assert_eq!(
                &sibling, expected_for_emu_gc,
                "case {case:?}: expected {expected_for_emu_gc:?}, got {sibling:?}"
            );
        }
    }

    /// RULE: the name a global database whose control plane this emulator answers on the loopback
    /// interface mints resolves to that interface, so the pair it forms with the primary cluster's
    /// `Port` is an address a session opens on.
    #[test]
    fn a_name_minted_for_this_process_names_the_interface_the_core_binds() {
        // The rows span the addresses a create arrives at that name no zone of their own, which
        // is every address the core binds by default: both loopback literals, the reserved
        // loopback name, and no address at all.
        let rows: &[(&str, Option<&str>)] = &[
            ("no address of its own", None),
            ("the IPv4 loopback", Some("127.0.0.1:9297")),
            ("the IPv6 loopback", Some("[::1]:9297")),
            ("the reserved loopback name", Some("localhost:9297")),
        ];
        for (case, reached) in rows {
            let suffix = global_cluster_endpoint_suffix(super::super::RDS_ENDPOINT_DOMAIN, *reached);
            let name = global_cluster_endpoint_host(
                "emu-gcen-served",
                global_cluster_endpoint_label("cluster-0123456789abcdef"),
                &suffix,
            );
            assert!(
                ::service_common::data_plane_addressing::names_the_loopback_interface(&name),
                "case {case:?}: expected a name of the interface this emulator answers on, got \
                 {name:?}"
            );
        }
    }

    /// RULE: the suffix a global database's name ends in sits the LABEL of the control plane
    /// that owns its engine under the zone this emulator may announce a name in — never the
    /// whole domain AWS publishes, which resolves nowhere near this process.
    #[test]
    fn the_suffix_carries_the_control_planes_label_under_the_announced_zone() {
        // The rows span what the composition generalises over: the endpoint domain of each
        // control plane an engine of this family belongs to
        // (`super::super::endpoint_domain`), and the zones a name is announced in — none at
        // all, an address literal, and a host an operator serves this emulator at.
        let rows: &[(&str, &str, Option<&str>, &str)] = &[
            (
                "the relational control plane, reached in process",
                super::super::RDS_ENDPOINT_DOMAIN,
                None,
                "rds.localhost",
            ),
            (
                "the document control plane, reached on the loopback",
                super::super::DOCDB_ENDPOINT_DOMAIN,
                Some("127.0.0.1:9297"),
                "docdb.localhost",
            ),
            (
                "the graph control plane, served by an operator",
                super::super::NEPTUNE_ENDPOINT_DOMAIN,
                Some("emulator.internal:9297"),
                "neptune.emulator.internal",
            ),
        ];
        for (case, engine_domain, reached, expected) in rows {
            let suffix = global_cluster_endpoint_suffix(engine_domain, *reached);
            assert_eq!(
                &suffix, expected,
                "case {case:?}: expected the suffix {expected:?}, got {suffix:?}"
            );
        }
    }

    /// RULE: the label the name carries is the resource id's own opaque token, whatever prefix the
    /// id was minted under.
    #[test]
    fn the_minted_label_is_the_resource_ids_own_token() {
        // The rows span the forms the stored id takes: the minted `cluster-<token>` form, a token
        // carrying hyphens of its own, and a value with no prefix at all.
        let rows: &[(&str, &str, &str)] = &[
            ("the minted form", "cluster-0123456789abcdef", "0123456789abcdef"),
            ("a token with a hyphen", "cluster-0123-456789ab", "0123-456789ab"),
            ("no prefix at all", "0123456789abcdef", "0123456789abcdef"),
        ];
        for (case, resource_id, expected) in rows {
            let label = global_cluster_endpoint_label(resource_id);
            assert_eq!(
                label, *expected,
                "case {case:?}: expected the label {expected:?} of {resource_id:?}, got {label:?}"
            );
        }
    }
}
