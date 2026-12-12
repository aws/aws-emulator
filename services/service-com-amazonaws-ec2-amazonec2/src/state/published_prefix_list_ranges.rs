// SPDX-License-Identifier: CC0-1.0

//! The IP address ranges Amazon Web Services publishes for the prefix lists it manages, and
//! the derivation a list this crate records no ranges for falls back to.
//!
//! A prefix list Amazon Web Services manages is "a set of one or more CIDR blocks"
//! (`CreateManagedPrefixList`) that stands for ONE SERVICE'S published address space, and a
//! service's space is many blocks rather than one: AWS publishes a service's ranges per
//! Region as a SET in its public IP-range feed, which is why
//! `GetManagedPrefixListEntries` reports an entry per block and `DescribePrefixLists` a
//! `cidrSet` of them. So every list of the catalogue carries SEVERAL ranges, whether they are
//! the published ones held here or the derived blocks below — a report of one is a repeated
//! item list in either case, never a single block.
//!
//! The ranges a service publishes are a fact of that service in that Region, not of a
//! request or of a run: AWS keeps them stable and documents them, which is what lets a
//! client pin a service's space by prefix list id. The rows below are the lists whose
//! published ranges this crate records, keyed the way the catalogue names a list — by the
//! service LABEL, and by the Region too where the ranges are a Region's own. They are the
//! same kind of recorded, account-independent fact as the ids beside them
//! ([`super::prefix_lists_and_dedicated_hosts`]'s published-id rows).
//!
//! A list no row names keeps DERIVED ranges, which claim no address AWS answers on: blocks
//! of the range IANA reserves for benchmarking (RFC 2544) and of the one reserved for
//! documentation (RFC 3849), several per list and disjoint between lists. That is what the
//! two properties a derivation can honestly claim need — every read of one list reports the
//! same ranges, and two lists of one Region never share a block — without claiming a value
//! AWS publishes.
//!
//! Nothing here writes or reads the store: these are facts of a Region, so the operations
//! that report them derive them on each call.

use super::prefix_lists_and_dedicated_hosts::{
    AwsManagedPrefixList, BENCHMARK_RANGE_BASE, BENCHMARK_RANGE_PREFIX_LENGTH,
    PREFIX_LIST_BLOCK_PREFIX_LENGTH,
};

/// How many blocks a list with no published row reports.
///
/// A published list carries several ranges, so a derived one does too: the COUNT AWS
/// publishes differs per service and per Region and is feed data this crate holds no copy
/// of, so the derivation reports a fixed small number of blocks inside the list's own
/// allocation rather than a count read off nothing. A POWER OF TWO, because the blocks are
/// the equal halves-of-halves of that allocation ([`DERIVED_RANGE_INDEX_BITS`]).
pub(super) const DERIVED_RANGES_PER_LIST: u32 = 4;

/// How many bits of a list's allocation the INDEX of one derived block takes.
///
/// The whole relation between the count above and the prefix lengths below, stated once: a
/// count changed here widens the blocks with it, so they cannot come to overlap or to reach
/// outside the list's own allocation.
const DERIVED_RANGE_INDEX_BITS: u32 = DERIVED_RANGES_PER_LIST.ilog2();

/// The prefix length of the `2001:db8::/32` block one prefix list's derived IPv6 ranges are
/// carved out of — a `/48`, one per list, as [`derived_prefix_list_ranges`] indexes them.
const IPV6_PREFIX_LIST_BLOCK_PREFIX_LENGTH: u32 = 48;

/// How many bits the subnet field of that block holds: the room an IPv6 `/48` leaves above
/// the interface identifier, which the block index takes the top of.
const IPV6_SUBNET_FIELD_BITS: u32 = 16;

/// The IP address ranges of the Amazon Route 53 HEALTH CHECKERS, which the
/// `route53-healthchecks` prefix list of every Region carries.
///
/// Published data: these are the health-checker ranges AWS publishes (the Amazon Route 53
/// Developer Guide's "IP address ranges of Amazon Route 53 servers" — the health checkers'
/// own addresses, which the guide tells a caller to allow so that a health check can reach
/// an endpoint). They are the checkers' whole estate rather than one Region's, so each
/// Region's list reports the same set; the list is per Region because the prefix list is,
/// not because the ranges are.
const ROUTE53_HEALTH_CHECKER_RANGES: &[&str] = &[
    "15.177.0.0/18",
    "54.183.255.128/26",
    "54.228.16.0/26",
    "54.232.40.64/26",
    "54.241.32.64/26",
    "54.243.31.192/26",
    "54.244.52.192/26",
    "54.245.168.0/26",
    "54.248.220.0/26",
    "54.250.253.192/26",
    "54.251.31.128/26",
    "54.252.79.128/26",
    "54.252.254.192/26",
    "54.255.254.192/26",
    "107.23.255.0/26",
    "176.34.159.192/26",
    "177.71.207.128/26",
];

/// The ranges Amazon DynamoDB publishes in the US West (Oregon) Region, which that Region's
/// `dynamodb` prefix list — the gateway-endpoint list a route table names — carries.
///
/// Published data: the service's blocks for that Region in AWS's public IP-range feed. A
/// Region's own ranges, so the row below names the Region as well as the service.
const DYNAMODB_US_WEST_2_RANGES: &[&str] = &["35.71.64.0/22", "52.94.10.0/24", "52.94.28.0/23"];

/// One row of the published-range catalogue: the ranges AWS publishes for one service, in one
/// Region or in every one.
#[derive(Debug, Clone, Copy)]
struct PublishedRanges {
    /// The service component of the list's name — the `<label>` of
    /// `com.amazonaws.<scope>.<label>`, as [`AwsManagedPrefixList::label`] spells it.
    label: &'static str,
    /// The Region whose list carries these ranges, or `None` when every Region's list of this
    /// service carries them (a service whose estate is not a Region's own).
    region: Option<&'static str>,
    /// The blocks themselves, as the list reports them.
    cidrs: &'static [&'static str],
}

/// The published ranges this crate records, one row per list.
///
/// A row per `(service, scope)` the published data is known for; every other list of the
/// catalogue is derived ([`derived_prefix_list_ranges`]). Each row's blocks are in the one
/// address family its list's name declares, which
/// [`published_prefix_list_ranges`] holds the row to.
static PUBLISHED_PREFIX_LIST_RANGES: &[PublishedRanges] = &[
    PublishedRanges {
        label: "route53-healthchecks",
        region: None,
        cidrs: ROUTE53_HEALTH_CHECKER_RANGES,
    },
    PublishedRanges {
        label: "dynamodb",
        region: Some("us-west-2"),
        cidrs: DYNAMODB_US_WEST_2_RANGES,
    },
];

/// The ranges AWS publishes for the catalogue entry `entry` in Region `region`, where this
/// crate records them.
///
/// A row naming a Region serves that Region's list alone; a row naming none serves every
/// Region's list of that service. A row whose blocks are not in the family the list's name
/// declares is no answer for it at all — an IPv6 list reporting IPv4 ranges would contradict
/// the `AddressFamily` the same catalogue entry fixes — so the family is checked here rather
/// than trusted.
pub(super) fn published_prefix_list_ranges(
    entry: &AwsManagedPrefixList,
    region: &str,
) -> Option<Vec<String>> {
    PUBLISHED_PREFIX_LIST_RANGES
        .iter()
        .find(|row| {
            row.label == entry.label
                && row.region.is_none_or(|named| named == region)
                && row
                    .cidrs
                    .iter()
                    .all(|cidr| cidr.contains(':') == entry.ipv6)
        })
        .map(|row| row.cidrs.iter().map(|cidr| (*cidr).to_string()).collect())
}

/// The ranges reported for the prefix list numbered `service_index` in the catalogue, for a
/// list this crate records no published ranges for.
///
/// [`DERIVED_RANGES_PER_LIST`] blocks carved out of the list's OWN allocation — the
/// `PREFIX_LIST_BLOCK_PREFIX_LENGTH` block of `198.18.0.0/15` that the list's position in the
/// catalogue gives it, or the `/48` of `2001:db8::/32` for a list of IPv6 ranges — so the
/// blocks of two lists can never overlap however many each reports, and every read of one
/// list reports the same blocks.
pub(super) fn derived_prefix_list_ranges(service_index: u32, ipv6: bool) -> Vec<String> {
    if ipv6 {
        // One block per index, carved out of the list's own `/48` on the TOP bits of its
        // subnet field: `::/50`, `:4000::/50`, `:8000::/50`, `:c000::/50` for four of them.
        let index_shift = IPV6_SUBNET_FIELD_BITS - DERIVED_RANGE_INDEX_BITS;
        let prefix_length = IPV6_PREFIX_LIST_BLOCK_PREFIX_LENGTH + DERIVED_RANGE_INDEX_BITS;
        return (0..DERIVED_RANGES_PER_LIST)
            .map(|index| {
                let subnet = index << index_shift;
                if subnet == 0 {
                    format!("2001:db8:{service_index:x}::/{prefix_length}")
                } else {
                    format!("2001:db8:{service_index:x}:{subnet:x}::/{prefix_length}")
                }
            })
            .collect();
    }
    // How many blocks of [`PREFIX_LIST_BLOCK_PREFIX_LENGTH`] the reserved range holds. A
    // catalog larger than that would have nothing left to stay inside, so the block number
    // wraps — a derivation that keeps answering an address in the reserved range rather than
    // a request-path panic.
    let blocks = 1u32 << (PREFIX_LIST_BLOCK_PREFIX_LENGTH - BENCHMARK_RANGE_PREFIX_LENGTH);
    let block = service_index % blocks;
    let base = BENCHMARK_RANGE_BASE + block * (1u32 << (32 - PREFIX_LIST_BLOCK_PREFIX_LENGTH));
    // The list's block, split into [`DERIVED_RANGES_PER_LIST`] equal ranges: the sub-prefix
    // is the list's own prefix length widened by the bits that number them, so the ranges
    // together are exactly the list's allocation and nothing outside it.
    let sub_prefix_length = PREFIX_LIST_BLOCK_PREFIX_LENGTH + DERIVED_RANGE_INDEX_BITS;
    let step = 1u32 << (32 - sub_prefix_length);
    (0..DERIVED_RANGES_PER_LIST)
        .map(|index| {
            format!(
                "{}/{sub_prefix_length}",
                ::std::net::Ipv4Addr::from(base + index * step)
            )
        })
        .collect()
}
