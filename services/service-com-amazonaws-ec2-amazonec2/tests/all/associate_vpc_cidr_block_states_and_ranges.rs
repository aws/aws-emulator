// SPDX-License-Identifier: CC0-1.0

//! What `AssociateVpcCidrBlock` ANSWERS and what it refuses, driven over the wire the service
//! actually speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST whose body carries
//! `Action=<Operation>`, answered with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! Two rules are under test.
//!
//! * A BLOCK A CALLER HAS JUST ASKED FOR IS ON ITS WAY IN, NOT IN: the `VpcCidrBlockStateCode`
//!   catalogue (`smithy_query(query="shape",shape="VpcCidrBlockStateCode")`) spells the way in
//!   `associating` -> `associated`, so the mutation answers the transient `associating` and the
//!   terminal `associated` is reached on a later read, at the instant the clock owes it —
//!   whichever family of block it is and however the request named it. The way out
//!   (`disassociating` -> `disassociated`) is reached the same way and the record of the block
//!   the VPC let go of stays in the association set reporting that terminal state, so a client
//!   polling for either end of the life of an association has something to observe.
//! * A SECONDARY BLOCK MAY NOT CROSS FROM ONE PRIVATE RANGE INTO ANOTHER: Amazon VPC User
//!   Guide, "VPC CIDR blocks", restricts the blocks a VPC may be given by the private range its
//!   PRIMARY block came from, so a block from a different RFC 1918 range than the primary's is
//!   refused and NOTHING is stored, while a block from the primary's own range and a block
//!   outside private space altogether are associated.
//!
//! The rows of each table are distinct inputs along what those generalise over: the family of
//! the block, its size, where in the address space it sits, how the request spelled it and
//! where the address space came from; and, for the restriction, which private range the
//! primary block came from, which one the requested block comes from, and whether the requested
//! block sits inside a range, on its last address or just past it. No row is the
//! specification.

use std::time::{Duration, Instant};

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, error_code, error_message, indexed};
use super::wire::{child, child_text, document, param, set_items, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// How long a poll below may go on for before it reports that a block never finished moving —
/// generously past [`ec2::state::TRANSITION_DELAY`], so a loaded host fails nothing.
const POLL_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between reads, as a client's own waiter does.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The emulator the tests drive.
fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

/// One `action` call carrying `params`, as its HTTP status and XML body.
async fn call(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// One `action` call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// A VPC with the primary block `cidr_block`, as its id.
async fn create_vpc(case: &str, router: &MultiServiceRouter, cidr_block: &str) -> String {
    let body = ok(case, router, "CreateVpc", &[param("CidrBlock", cidr_block)]).await;
    element(&body, "vpcId").unwrap_or_else(|| panic!("case {case:?}: no <vpcId> in {body}"))
}

/// One `AssociateVpcCidrBlock` call on `vpc_id` carrying `params` beside the VPC id.
async fn associate(
    router: &MultiServiceRouter,
    vpc_id: &str,
    params: &[Param],
) -> (u16, String) {
    let mut all = vec![param("VpcId", vpc_id)];
    all.extend_from_slice(params);
    call(router, "AssociateVpcCidrBlock", &all).await
}

/// One association `DescribeVpcs` reports for a VPC: its id, the block it names and its own
/// state.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Reported {
    association_id: String,
    cidr_block: String,
    state: String,
}

/// Every CIDR block association of the one VPC in `body`, of both families, in the order the
/// response wrote them.
///
/// Read through the XML tree so a member of an association is never confused with one of the
/// VPC's own: the VPC carries a `<state>` and a `<cidrBlock>` too.
fn reported(case: &str, body: &str) -> Vec<Reported> {
    let parsed = document(case, body);
    let vpc = parsed
        .descendants()
        .find(|node| node.is_element() && child(*node, "vpcId").is_some())
        .unwrap_or_else(|| panic!("case {case:?}: no VPC (no <vpcId>) in {body}"));
    let mut found = Vec::new();
    for (set, block, state) in [
        ("cidrBlockAssociationSet", "cidrBlock", "cidrBlockState"),
        (
            "ipv6CidrBlockAssociationSet",
            "ipv6CidrBlock",
            "ipv6CidrBlockState",
        ),
    ] {
        for item in set_items(vpc, set) {
            found.push(Reported {
                association_id: child_text(item, "associationId").unwrap_or_default(),
                cidr_block: child_text(item, block).unwrap_or_default(),
                state: child(item, state)
                    .and_then(|state| child_text(state, "state"))
                    .unwrap_or_default(),
            });
        }
    }
    found
}

/// Every association `DescribeVpcs` reports for `vpc_id` now.
async fn described(case: &str, router: &MultiServiceRouter, vpc_id: &str) -> Vec<Reported> {
    let body = ok(case, router, "DescribeVpcs", &indexed("VpcId", &[vpc_id])).await;
    reported(case, &body)
}

/// Poll `DescribeVpcs` until the association `association_id` of `vpc_id` reports `wanted`,
/// as a client's own waiter does, and answer it — a panic when it never does.
///
/// The CONDITION is what the loop waits for, never a fixed span, so a slow host reads the same
/// answer a fast one does.
async fn until_the_association_reports(
    case: &str,
    router: &MultiServiceRouter,
    vpc_id: &str,
    association_id: &str,
    wanted: &str,
) -> Reported {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let found = described(case, router, vpc_id)
            .await
            .into_iter()
            .find(|association| association.association_id == association_id);
        if let Some(found) = found.clone() {
            if found.state == wanted {
                return found;
            }
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the association {association_id} never reported {wanted:?}; \
             got {found:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

// ---------------------------------------------------------------------------
// The way in, and the way out
// ---------------------------------------------------------------------------

/// One row of the lifecycle table: the request's own parameters, the member the association is
/// answered in, and the block the service stores — `None` where the service MINTS the block
/// (an Amazon-provided one), which the row then reads off the answer.
struct Row {
    case: &'static str,
    params: Vec<Param>,
    association_member: &'static str,
    block_member: &'static str,
    stored: Option<&'static str>,
}

/// The primary block of the VPC every lifecycle row associates with: from the `10.0.0.0/8`
/// private range, so the secondary IPv4 blocks below come from it too.
const LIFECYCLE_PRIMARY: &str = "10.30.0.0/16";

/// An IPv6 address pool id, for a block brought from the account's own address space ("the ID
/// of an IPv6 address pool from which to allocate the IPv6 CIDR block",
/// `AssociateVpcCidrBlockRequest$Ipv6Pool`).
const IPV6_POOL: &str = "ipv6pool-ec2-0123456789abcdef0";

/// The rows: IPv4 blocks differing in size, position and spelling, a block from outside
/// private space, and IPv6 blocks differing in where the address space came from.
fn lifecycle_rows() -> Vec<Row> {
    vec![
        Row {
            case: "a secondary IPv4 /16 from the primary's own private range",
            params: vec![param("CidrBlock", "10.31.0.0/16")],
            association_member: "cidrBlockAssociation",
            block_member: "cidrBlock",
            stored: Some("10.31.0.0/16"),
        },
        Row {
            case: "a secondary IPv4 /24",
            params: vec![param("CidrBlock", "10.32.1.0/24")],
            association_member: "cidrBlockAssociation",
            block_member: "cidrBlock",
            stored: Some("10.32.1.0/24"),
        },
        Row {
            // "We modify the specified CIDR block to its canonical form"
            // (`AssociateVpcCidrBlockRequest$CidrBlock`), so the host bits are cleared.
            case: "a secondary IPv4 /28 asked for with host bits set",
            params: vec![param("CidrBlock", "10.33.0.9/28")],
            association_member: "cidrBlockAssociation",
            block_member: "cidrBlock",
            stored: Some("10.33.0.0/28"),
        },
        Row {
            case: "a block from outside private space",
            params: vec![param("CidrBlock", "198.19.0.0/16")],
            association_member: "cidrBlockAssociation",
            block_member: "cidrBlock",
            stored: Some("198.19.0.0/16"),
        },
        Row {
            // "Requests an Amazon-provided IPv6 CIDR block with a /56 prefix length for the
            // VPC. You cannot specify the range of IPv6 addresses" (`$AmazonProvidedIpv6CidrBlock`).
            case: "an Amazon-provided IPv6 block",
            params: vec![param("AmazonProvidedIpv6CidrBlock", "true")],
            association_member: "ipv6CidrBlockAssociation",
            block_member: "ipv6CidrBlock",
            stored: None,
        },
        Row {
            case: "an IPv6 block from the account's own pool",
            params: vec![
                param("Ipv6CidrBlock", "2001:db8:b1::/56"),
                param("Ipv6Pool", IPV6_POOL),
            ],
            association_member: "ipv6CidrBlockAssociation",
            block_member: "ipv6CidrBlock",
            stored: Some("2001:db8:b1::/56"),
        },
    ]
}

/// The state and the block the association element of a mutation's answer carries.
fn answered(case: &str, body: &str, member: &str, block_member: &str) -> (String, String, String) {
    let parsed = document(case, body);
    let item = child(parsed.root_element(), member)
        .unwrap_or_else(|| panic!("case {case:?}: no <{member}> in {body}"));
    (
        child_text(item, "associationId").unwrap_or_default(),
        child_text(item, block_member).unwrap_or_default(),
        child(item, if member == "cidrBlockAssociation" {
            "cidrBlockState"
        } else {
            "ipv6CidrBlockState"
        })
        .and_then(|state| child_text(state, "state"))
        .unwrap_or_default(),
    )
}

/// The rule: the mutation answers the association on its way IN, and the terminal state is
/// reached on a later read — then the same for the way OUT, whose terminal record stays in the
/// VPC's association set.
#[tokio::test]
async fn an_association_is_answered_on_its_way_in_and_settles_on_a_later_read() {
    let router = emulator();
    let case = "the VPC the rows associate with";
    let vpc_id = create_vpc(case, &router, LIFECYCLE_PRIMARY).await;

    for row in lifecycle_rows() {
        let case = row.case;
        let (status, body) = associate(&router, &vpc_id, &row.params).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 associating the block, got {status} with body \
             {body}"
        );
        let (association_id, block, state) =
            answered(case, &body, row.association_member, row.block_member);
        let expected_block = row.stored.unwrap_or(block.as_str()).to_string();
        assert_eq!(
            block, expected_block,
            "case {case:?}: expected the block as stored ({expected_block:?}), got {block:?}"
        );
        assert_eq!(
            state,
            ec2::state::CIDR_BLOCK_STATE_ASSOCIATING,
            "case {case:?}: expected the mutation to answer a block on its way in, got {state:?}"
        );

        // The terminal state is reached at the instant the clock owes it, whether or not
        // anybody called again — so a client that waits for it has the move to watch.
        let settled = until_the_association_reports(
            case,
            &router,
            &vpc_id,
            &association_id,
            ec2::state::CIDR_BLOCK_STATE_ASSOCIATED,
        )
        .await;
        assert_eq!(
            settled.cidr_block, expected_block,
            "case {case:?}: expected the settled association to keep its block, got {settled:?}"
        );

        // A read must not change what a later caller sees: the settled state is read again.
        let again = described(case, &router, &vpc_id)
            .await
            .into_iter()
            .find(|association| association.association_id == association_id)
            .unwrap_or_else(|| panic!("case {case:?}: no association {association_id} any more"));
        assert_eq!(
            again, settled,
            "case {case:?}: a second read must report the same association, got {again:?}"
        );

        // And the way out, on the same terms: the transient state is answered and the terminal
        // one reached on a later read, with the record still reporting the block the VPC let go
        // of.
        let body = ok(
            case,
            &router,
            "DisassociateVpcCidrBlock",
            &[param("AssociationId", &association_id)],
        )
        .await;
        let (_, _, state) = answered(case, &body, row.association_member, row.block_member);
        assert_eq!(
            state,
            ec2::state::CIDR_BLOCK_STATE_DISASSOCIATING,
            "case {case:?}: expected the mutation to answer a block on its way out, got {state:?}"
        );
        let gone = until_the_association_reports(
            case,
            &router,
            &vpc_id,
            &association_id,
            ec2::state::CIDR_BLOCK_STATE_DISASSOCIATED,
        )
        .await;
        assert_eq!(
            gone.cidr_block, expected_block,
            "case {case:?}: expected the disassociated record to keep its block, got {gone:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// The private ranges a secondary block may come from
// ---------------------------------------------------------------------------

/// One row of the restriction table: the primary block of the VPC, the block the request asks
/// to associate, and whether that request is refused.
struct RangeRow {
    case: &'static str,
    primary: &'static str,
    requested: &'static str,
    refused: bool,
}

/// The rows. The three private ranges are the ones RFC 1918 publishes and the restriction is
/// stated over — `10.0.0.0/8`, `172.16.0.0/12` and `192.168.0.0/16`
/// (`ec2::state::RFC_1918_RANGES`) — so every row sits inside one of them, on its LAST
/// address, or just past its end.
fn range_rows() -> Vec<RangeRow> {
    vec![
        RangeRow {
            case: "a 192.168 block on a VPC whose primary block is from 10/8",
            primary: "10.40.0.0/16",
            requested: "192.168.0.0/16",
            refused: true,
        },
        RangeRow {
            case: "a 172.16/12 block on a VPC whose primary block is from 10/8",
            primary: "10.40.0.0/16",
            requested: "172.16.0.0/16",
            refused: true,
        },
        RangeRow {
            case: "the LAST block of 172.16/12 on a VPC whose primary block is from 10/8",
            primary: "10.40.0.0/16",
            requested: "172.31.0.0/16",
            refused: true,
        },
        RangeRow {
            case: "the block just PAST the end of 172.16/12, which is not private space",
            primary: "10.40.0.0/16",
            requested: "172.32.0.0/16",
            refused: false,
        },
        RangeRow {
            case: "the LAST block of 10/8 on a VPC whose primary block is from 10/8",
            primary: "10.40.0.0/16",
            requested: "10.255.0.0/16",
            refused: false,
        },
        RangeRow {
            case: "the block just PAST the end of 10/8, which is not private space",
            primary: "10.40.0.0/16",
            requested: "11.0.0.0/16",
            refused: false,
        },
        RangeRow {
            case: "a 10/8 block on a VPC whose primary block is from 172.16/12",
            primary: "172.20.0.0/16",
            requested: "10.50.0.0/16",
            refused: true,
        },
        RangeRow {
            case: "a 192.168 block on a VPC whose primary block is from 172.16/12",
            primary: "172.20.0.0/16",
            requested: "192.168.4.0/24",
            refused: true,
        },
        RangeRow {
            case: "another 172.16/12 block on a VPC whose primary block is from 172.16/12",
            primary: "172.20.0.0/16",
            requested: "172.21.0.0/16",
            refused: false,
        },
        RangeRow {
            case: "a 10/8 block on a VPC whose primary block is from 192.168/16",
            primary: "192.168.0.0/24",
            requested: "10.60.0.0/16",
            refused: true,
        },
        RangeRow {
            case: "the LAST block of 192.168/16 on a VPC whose primary block is from 192.168/16",
            primary: "192.168.0.0/24",
            requested: "192.168.255.0/24",
            refused: false,
        },
        RangeRow {
            case: "the block just BEFORE 192.168/16, which is not private space",
            primary: "192.168.0.0/24",
            requested: "192.167.0.0/16",
            refused: false,
        },
        RangeRow {
            case: "a private block on a VPC whose primary block is NOT from private space",
            primary: "198.18.0.0/16",
            requested: "10.70.0.0/16",
            refused: false,
        },
    ]
}

/// The rule: a secondary block from a different private range than the VPC's primary block is
/// refused and nothing is stored, while a block from the primary's own range — and one outside
/// private space altogether — is associated.
#[tokio::test]
async fn a_secondary_block_may_not_cross_from_one_private_range_into_another() {
    for row in range_rows() {
        let case = row.case;
        let router = emulator();
        let vpc_id = create_vpc(case, &router, row.primary).await;
        let before = described(case, &router, &vpc_id).await;

        let (status, body) = associate(
            &router,
            &vpc_id,
            &[param("CidrBlock", row.requested)],
        )
        .await;

        if row.refused {
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400 refusing {requested}, got {status} with body \
                 {body}",
                requested = row.requested,
            );
            let code = error_code(&body);
            assert_eq!(
                code,
                ec2::state::INVALID_VPC_RANGE,
                "case {case:?}: expected {expected} refusing {requested}, got {code:?}",
                expected = ec2::state::INVALID_VPC_RANGE,
                requested = row.requested,
            );
            // The sentence this refusal carries, written here as the suite's own expectation:
            // the fixed text around the block the REQUEST asked for.
            let message = error_message(&body);
            assert_eq!(
                message,
                format!(
                    "The CIDR '{requested}' is restricted. Use a CIDR from the same private \
                     address range as the current VPC CIDR, or use a publicly-routable CIDR. \
                     For additional restrictions, see \
                     https://docs.aws.amazon.com/vpc/latest/userguide/vpc-cidr-blocks.html",
                    requested = row.requested,
                ),
                "case {case:?}: expected the refusal to name the block the request asked for"
            );
            // Nothing is stored: a refused request leaves the VPC's association set exactly
            // as it stood, so a later read reports no association for the refused block.
            let after = described(case, &router, &vpc_id).await;
            assert_eq!(
                after, before,
                "case {case:?}: expected the refusal to store nothing, got {after:?}"
            );
            continue;
        }

        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 associating {requested}, got {status} with body \
             {body}",
            requested = row.requested,
        );
        let (association_id, block, state) =
            answered(case, &body, "cidrBlockAssociation", "cidrBlock");
        assert_eq!(
            block, row.requested,
            "case {case:?}: expected the block the request named, got {block:?}"
        );
        assert_eq!(
            state,
            ec2::state::CIDR_BLOCK_STATE_ASSOCIATING,
            "case {case:?}: expected a block on its way in, got {state:?}"
        );
        let settled = until_the_association_reports(
            case,
            &router,
            &vpc_id,
            &association_id,
            ec2::state::CIDR_BLOCK_STATE_ASSOCIATED,
        )
        .await;
        assert_eq!(
            settled.cidr_block, row.requested,
            "case {case:?}: expected the VPC to hold the block it was given, got {settled:?}"
        );
    }
}
