// SPDX-License-Identifier: CC0-1.0

//! The catalogue of prefix lists Amazon Web Services MANAGES, driven over the wire this
//! service speaks (`ec2Query`: an `application/x-www-form-urlencoded` POST answered with XML;
//! README.md / OPERATIONS.md "Wire protocol").
//!
//! The rule under test: a prefix list AWS manages stands for ONE SERVICE'S published address
//! space in one scope, so it reports the SET of IP address ranges AWS publishes for that
//! service — one entry per block, several per list, never a single range — and the three
//! reads that reach a list agree about them: `DescribeManagedPrefixLists` reports the list and
//! the address family those blocks are in, `DescribePrefixLists` reports the same blocks as
//! the `cidrSet` of the gateway-endpoint lists it carries, and
//! `GetManagedPrefixListEntries` reports one entry per block. The list's ID is in the form AWS
//! publishes that class of list under: the short eight-digit form for the gateway-endpoint
//! family, which was published before EC2 moved to the long resource id, and the long
//! seventeen-digit form for every other list AWS manages.
//!
//! The rows below span what that generalises over rather than one recorded list: a gateway
//! list whose published ranges this crate records and one it does not, a list AWS manages for
//! another service, the same list in a second Region, a list published globally rather than
//! per Region, and an IPv6 list of each — so neither the id form, nor the address family, nor
//! the "several blocks" rule is asserted on one row alone.
//!
//! Reading is a read: every row is read twice and must answer identically, the catalogue
//! being a fact of the Region rather than stored state.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, filters};
use super::wire;

/// The Region most rows are read in.
const REGION: &str = "us-west-2";

/// A second Region, so a list AWS publishes per Region can be read in two of them and a list
/// it publishes globally shown to be the same list from either.
const OTHER_REGION: &str = "eu-west-1";

/// "The ID of the owner of the prefix list" (`ManagedPrefixList$OwnerId`) for a list AWS
/// manages rather than an account.
const OWNER_AWS: &str = "AWS";

/// The settled state such a list is in (`ManagedPrefixList$State`).
const STATE_CREATE_COMPLETE: &str = "create-complete";

/// `ManagedPrefixList$AddressFamily` for a list of IPv4 ranges.
const FAMILY_IPV4: &str = "IPv4";

/// The same for IPv6.
const FAMILY_IPV6: &str = "IPv6";

/// How many hexadecimal digits the short, legacy prefix list id form carries.
const SHORT_ID_DIGITS: usize = 8;

/// How many the long form carries — the form EC2 mints a resource id in now.
const LONG_ID_DIGITS: usize = 17;

/// The ranges Amazon DynamoDB publishes in the US West (Oregon) Region, which that Region's
/// gateway-endpoint list for the service carries.
///
/// Published data: the service's blocks for that Region in AWS's public IP-range feed, which
/// is what a client resolving the service's space by prefix list id is given. In lexicographic
/// block order, the order an entry set is reported in.
const DYNAMODB_US_WEST_2_RANGES: [&str; 3] = ["35.71.64.0/22", "52.94.10.0/24", "52.94.28.0/23"];

/// The ranges of the Amazon Route 53 HEALTH CHECKERS, which the `route53-healthchecks` list of
/// every Region carries.
///
/// Published data: the health-checker addresses AWS publishes (the Amazon Route 53 Developer
/// Guide's "IP address ranges of Amazon Route 53 servers"). They are the checkers' whole
/// estate rather than one Region's, so every Region's list reports the same set — which is the
/// contrast the two Region rows below are about. In lexicographic block order.
const ROUTE53_HEALTH_CHECKER_RANGES: [&str; 17] = [
    "107.23.255.0/26",
    "15.177.0.0/18",
    "176.34.159.192/26",
    "177.71.207.128/26",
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
    "54.252.254.192/26",
    "54.252.79.128/26",
    "54.255.254.192/26",
];

/// What one row expects of the ranges a list reports.
#[derive(Debug, Clone, Copy)]
enum Ranges {
    /// Exactly these blocks, in this order: a list whose published ranges this crate records.
    Published(&'static [&'static str]),
    /// Several blocks of the list's own address family: a list with no published ranges, whose
    /// blocks are derived. The COUNT and the blocks are not the rule; that there is more than
    /// one of them, each a well-formed block of the right family, is.
    Several,
}

/// One row of the table: a prefix list of the catalogue and what the three reads must say
/// about it.
struct Row {
    /// What this row is a case of, named in every assertion of it.
    case: &'static str,
    /// The Region the calls are signed for.
    region: &'static str,
    /// `ManagedPrefixList$PrefixListName`.
    name: &'static str,
    /// The address family the list's blocks are in.
    family: &'static str,
    /// How many hexadecimal digits its id carries.
    id_digits: usize,
    /// Whether the legacy `DescribePrefixLists` report carries the list as well.
    legacy: bool,
    /// The ranges it must report.
    ranges: Ranges,
}

/// The table: one row per class the rule generalises over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a gateway list whose published ranges are recorded",
            region: REGION,
            name: "com.amazonaws.us-west-2.dynamodb",
            family: FAMILY_IPV4,
            id_digits: SHORT_ID_DIGITS,
            legacy: true,
            ranges: Ranges::Published(&DYNAMODB_US_WEST_2_RANGES),
        },
        Row {
            case: "a gateway list with no recorded ranges",
            region: REGION,
            name: "com.amazonaws.us-west-2.s3",
            family: FAMILY_IPV4,
            id_digits: SHORT_ID_DIGITS,
            legacy: true,
            ranges: Ranges::Several,
        },
        Row {
            case: "a gateway list of IPv6 ranges",
            region: REGION,
            name: "com.amazonaws.us-west-2.ipv6.s3",
            family: FAMILY_IPV6,
            id_digits: SHORT_ID_DIGITS,
            legacy: true,
            ranges: Ranges::Several,
        },
        Row {
            case: "a list AWS manages for another service",
            region: REGION,
            name: "com.amazonaws.us-west-2.route53-healthchecks",
            family: FAMILY_IPV4,
            id_digits: LONG_ID_DIGITS,
            legacy: false,
            ranges: Ranges::Published(&ROUTE53_HEALTH_CHECKER_RANGES),
        },
        Row {
            case: "the same service's list in another Region",
            region: OTHER_REGION,
            name: "com.amazonaws.eu-west-1.route53-healthchecks",
            family: FAMILY_IPV4,
            id_digits: LONG_ID_DIGITS,
            legacy: false,
            ranges: Ranges::Published(&ROUTE53_HEALTH_CHECKER_RANGES),
        },
        Row {
            case: "an IPv6 list AWS manages for another service",
            region: REGION,
            name: "com.amazonaws.us-west-2.ipv6.route53-healthchecks",
            family: FAMILY_IPV6,
            id_digits: LONG_ID_DIGITS,
            legacy: false,
            ranges: Ranges::Several,
        },
        Row {
            case: "a list published globally rather than per Region",
            region: REGION,
            name: "com.amazonaws.global.cloudfront.origin-facing",
            family: FAMILY_IPV4,
            id_digits: LONG_ID_DIGITS,
            legacy: false,
            ranges: Ranges::Several,
        },
        Row {
            case: "a globally published IPv6 list",
            region: OTHER_REGION,
            name: "com.amazonaws.global.ipv6.groundstation",
            family: FAMILY_IPV6,
            id_digits: LONG_ID_DIGITS,
            legacy: false,
            ranges: Ranges::Several,
        },
    ]
}

/// One `(key, value)` request parameter.
fn p(key: &str, value: &str) -> (String, String) {
    (key.to_string(), value.to_string())
}

/// The one list named `name` as `DescribeManagedPrefixLists` reports it, as the `(member,
/// text)` pairs of its scalar members plus whether it carried a `tagSet`.
async fn managed_list(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    name: &str,
) -> Vec<(String, String)> {
    let params = filters(&[("prefix-list-name", &[name])]);
    let (status, body) = call(router, region, "DescribeManagedPrefixLists", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeManagedPrefixLists must succeed, got {status} with body {body}"
    );
    let document = wire::document(case, &body);
    let items = wire::set_items(document.root_element(), "prefixListSet");
    assert_eq!(
        items.len(),
        1,
        "case {case:?}: the name {name:?} must select exactly one list, got {body}"
    );
    items[0]
        .children()
        .filter(roxmltree::Node::is_element)
        .map(|node| {
            (
                node.tag_name().name().to_string(),
                node.text().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// The text one reported list carries for `member`.
fn member_of(case: &str, list: &[(String, String)], member: &str) -> String {
    list.iter()
        .find(|(name, _)| name == member)
        .map(|(_, text)| text.clone())
        .unwrap_or_else(|| panic!("case {case:?}: the list carries no <{member}>: {list:?}"))
}

/// Every CIDR block `GetManagedPrefixListEntries` reports for `prefix_list_id`, in the order
/// it reported them.
async fn entries(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    prefix_list_id: &str,
) -> Vec<String> {
    let (status, body) = call(
        router,
        region,
        "GetManagedPrefixListEntries",
        &[p("PrefixListId", prefix_list_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetManagedPrefixListEntries must succeed for {prefix_list_id}, got \
         {status} with body {body}"
    );
    let document = wire::document(case, &body);
    wire::set_items(document.root_element(), "entrySet")
        .into_iter()
        .map(|item| {
            wire::child_text(item, "cidr")
                .unwrap_or_else(|| panic!("case {case:?}: an entry carries no <cidr>: {body}"))
        })
        .collect()
}

/// The `cidrSet` the legacy `DescribePrefixLists` report carries for the list named `name`, in
/// the order it reported it.
async fn legacy_cidrs(
    case: &str,
    router: &MultiServiceRouter,
    region: &str,
    name: &str,
) -> Vec<String> {
    let params = filters(&[("prefix-list-name", &[name])]);
    let (status, body) = call(router, region, "DescribePrefixLists", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribePrefixLists must succeed, got {status} with body {body}"
    );
    let document = wire::document(case, &body);
    let items = wire::set_items(document.root_element(), "prefixListSet");
    assert_eq!(
        items.len(),
        1,
        "case {case:?}: the name {name:?} must select exactly one legacy list, got {body}"
    );
    wire::set_items(items[0], "cidrSet")
        .into_iter()
        .map(|item| item.text().unwrap_or_default().to_string())
        .collect()
}

/// Is `cidr` a well-formed block of the address family `family` names?
///
/// Read through the crate's one reading of a CIDR block
/// ([`super::wire::cidr_block_family`]), so this suite and the sibling that asserts on the
/// legacy report's ranges cannot come to disagree about what a block is.
fn is_block_of(cidr: &str, family: &str) -> bool {
    wire::cidr_block_family(cidr) == Some(family == FAMILY_IPV6)
}

/// Rule: every list of the catalogue reports the SET of ranges its service publishes, the
/// same set through each of the three reads, under an id in the form its class is published
/// with — and reading it changes nothing.
#[tokio::test]
async fn a_managed_prefix_list_reports_the_published_ranges_of_its_service() {
    let (router, _engine) = super::ec2_query::emulator();

    for row in rows() {
        let case = row.case;
        let list = managed_list(case, &router, row.region, row.name).await;

        let prefix_list_id = member_of(case, &list, "prefixListId");
        assert!(
            wire::is_hex_id("pl", &prefix_list_id, row.id_digits),
            "case {case:?}: expected pl- and {digits} hexadecimal digits, got \
             {prefix_list_id:?}",
            digits = row.id_digits
        );
        assert_eq!(
            member_of(case, &list, "addressFamily"),
            row.family,
            "case {case:?}: expected the address family the list's name declares, got {list:?}"
        );
        assert_eq!(
            member_of(case, &list, "ownerId"),
            OWNER_AWS,
            "case {case:?}: a list AWS manages is owned by AWS, got {list:?}"
        );
        assert_eq!(
            member_of(case, &list, "state"),
            STATE_CREATE_COMPLETE,
            "case {case:?}: a published list is settled, got {list:?}"
        );
        assert_eq!(
            member_of(case, &list, "prefixListArn"),
            format!(
                "arn:aws:ec2:{region}:aws:prefix-list/{prefix_list_id}",
                region = row.region
            ),
            "case {case:?}: expected the ARN of a service-owned list, got {list:?}"
        );

        // The entries of the list: one per published block, several of them, and the same
        // blocks the list's own address family declares.
        let reported = entries(case, &router, row.region, &prefix_list_id).await;
        match row.ranges {
            Ranges::Published(expected) => assert_eq!(
                reported, expected,
                "case {case:?}: expected the ranges the service publishes, got {reported:?}"
            ),
            Ranges::Several => assert!(
                reported.len() > 1,
                "case {case:?}: a service's address space is a SET of blocks, got {reported:?}"
            ),
        }
        for cidr in &reported {
            assert!(
                is_block_of(cidr, row.family),
                "case {case:?}: expected a {family} block, got {cidr:?} in {reported:?}",
                family = row.family
            );
        }

        // The legacy report of the same list carries the same blocks, so a client that reads
        // a service's ranges through either report builds the same routes.
        if row.legacy {
            let legacy = legacy_cidrs(case, &router, row.region, row.name).await;
            assert_eq!(
                legacy, reported,
                "case {case:?}: the legacy report must carry the entries of the same list, \
                 got {legacy:?}"
            );
        }

        // A read: asking again answers the same list, the same id and the same blocks.
        let again = managed_list(case, &router, row.region, row.name).await;
        let again_entries = entries(case, &router, row.region, &prefix_list_id).await;
        assert_eq!(
            (&again, &again_entries),
            (&list, &reported),
            "case {case:?}: a second read must answer exactly the same"
        );
    }
}

/// Rule, the other half: a list AWS publishes GLOBALLY is one list — the same id and the same
/// blocks from every Region's endpoint — while a list it publishes per Region is a different
/// list in each, so the two scopes cannot be told apart by name alone.
#[tokio::test]
async fn a_globally_published_list_is_one_list_from_every_region() {
    let (router, _engine) = super::ec2_query::emulator();

    let global = "com.amazonaws.global.cloudfront.origin-facing";
    let here = managed_list("global, here", &router, REGION, global).await;
    let there = managed_list("global, there", &router, OTHER_REGION, global).await;
    let here_id = member_of("global, here", &here, "prefixListId");
    let there_id = member_of("global, there", &there, "prefixListId");
    assert_eq!(
        here_id, there_id,
        "a globally published list must carry one id from every Region, got {here_id} and \
         {there_id}"
    );
    assert_eq!(
        entries("global, here", &router, REGION, &here_id).await,
        entries("global, there", &router, OTHER_REGION, &there_id).await,
        "a globally published list must carry one set of blocks from every Region"
    );

    // Per-Region lists of one service are different lists: different names and different ids.
    let per_region_here = managed_list(
        "per Region, here",
        &router,
        REGION,
        "com.amazonaws.us-west-2.route53-healthchecks",
    )
    .await;
    let per_region_there = managed_list(
        "per Region, there",
        &router,
        OTHER_REGION,
        "com.amazonaws.eu-west-1.route53-healthchecks",
    )
    .await;
    assert_ne!(
        member_of("per Region, here", &per_region_here, "prefixListId"),
        member_of("per Region, there", &per_region_there, "prefixListId"),
        "two Regions' own lists of one service are two lists, so their ids differ"
    );
}
