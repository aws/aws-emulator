// SPDX-License-Identifier: CC0-1.0

//! The CIDR block associations of a VPC: the ranges an association may be made out of, the
//! writer that makes one, and the move the clock owes a block on its way IN.
//!
//! "Associates a CIDR block with your VPC" (`AssociateVpcCidrBlock`): an association is a
//! record on the VPC, and `VpcCidrBlockState$State` says where in its life that record is —
//! the `VpcCidrBlockStateCode` catalogue
//! (`smithy_query(query="shape",shape="VpcCidrBlockStateCode")`) spells the way in
//! `associating` -> `associated` and the way out `disassociating` -> `disassociated`. So a
//! block a caller has just asked for is recorded [`CIDR_BLOCK_STATE_ASSOCIATING`], which is
//! what that caller is answered, and the terminal [`CIDR_BLOCK_STATE_ASSOCIATED`] is owed to
//! the clock one [`TRANSITION_DELAY`] out ([`ComAmazonawsEc2Amazonec2State::vpc_cidr_associated_at`])
//! — the arrangement the way out already has
//! ([`ComAmazonawsEc2Amazonec2State::begin_vpc_cidr_disassociation`]) and the one a SUBNET's
//! IPv6 association has ([`ComAmazonawsEc2Amazonec2State::associate_subnet_ipv6_cidr_block`]),
//! so a client that waits for `associating` -> `associated` has the move to watch and nothing
//! is slept for.
//!
//! WHICH ranges may be associated at all is the other half: Amazon VPC User Guide, "VPC CIDR
//! blocks", restricts a secondary IPv4 block to the private range the VPC's PRIMARY block came
//! from — a VPC whose primary block is from one of the three private ranges of RFC 1918 may
//! not be given a block from a different one ([`RFC_1918_RANGES`]) — so such a request is
//! refused rather than answered with an association.
//!
//! Split out of the [`crate::state`] module root so each file holds one concern, and
//! re-exported from it, so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.

use super::*;
use crate::ops::types::VpcIpv6CidrBlockAssociation;

/// The id prefix every VPC CIDR block association carries, the one
/// [`ComAmazonawsEc2Amazonec2State::insert_vpc`] gives the association of a VPC's primary
/// block and the one the writers below mint a secondary association's id from — so every
/// association of either family is named the same way, which is what lets ONE
/// `AssociationId` be looked up across both sets.
pub const VPC_CIDR_ASSOCIATION_ID_PREFIX: &str = "vpc-cidr-assoc";

/// The three private IPv4 ranges of RFC 1918, "Address Allocation for Private Internets":
/// `10.0.0.0/8`, `172.16.0.0/12` and `192.168.0.0/16`.
pub const RFC_1918_RANGES: [&str; 3] = ["10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16"];

/// The RFC 1918 range `cidr_block` sits inside, or `None` for a block that is not inside one
/// of them (public space, or a value this emulator cannot read as a block).
///
/// Read through the one containment reader of this crate ([`cidr_block_contains_block`]), so a
/// block belongs to a private range here exactly when it does everywhere else.
pub fn rfc_1918_range_of(cidr_block: &str) -> Option<&'static str> {
    RFC_1918_RANGES
        .into_iter()
        .find(|range| cidr_block_contains_block(range, cidr_block))
}

/// Would associating `requested` with a VPC whose primary block is `primary` cross from one
/// private range into another?
///
/// Amazon VPC User Guide, "VPC CIDR blocks": the CIDR block associations a VPC may be given
/// are restricted by the range its primary block came from — a primary block from one of the
/// three RFC 1918 ranges admits no secondary block from either of the other two. A block
/// outside private space, and a primary block outside it, are not restricted by this rule:
/// the restriction is between the private ranges.
pub fn vpc_cidr_block_crosses_a_private_range(primary: &str, requested: &str) -> bool {
    match (rfc_1918_range_of(primary), rfc_1918_range_of(requested)) {
        (Some(held), Some(asked)) => held != asked,
        _ => false,
    }
}

/// Refuse the block `cidr_block` as one this VPC may not be given: HTTP 400
/// [`INVALID_VPC_RANGE`], the code EC2 answers a range it does not admit for a VPC with.
///
/// The message is the fixed sentence this refusal carries around the block the REQUEST asked
/// for: it names the restriction that was crossed and where the rest of the restrictions are
/// published, which is what tells this refusal apart from the one a block of an unusable SIZE
/// earns ([`invalid_vpc_range`]). ONE wording site for it, so every caller of the restriction
/// above refuses a block the same way.
pub fn vpc_cidr_block_restricted<E>(cidr_block: &str) -> Scaffolded<E> {
    Scaffolded::service_error(
        INVALID_VPC_RANGE,
        400,
        format!(
            "The CIDR '{cidr_block}' is restricted. Use a CIDR from the same private address \
             range as the current VPC CIDR, or use a publicly-routable CIDR. For additional \
             restrictions, see https://docs.aws.amazon.com/vpc/latest/userguide/vpc-cidr-blocks.html"
        ),
    )
}

impl ComAmazonawsEc2Amazonec2State {
    /// Associate the IPv4 block `cidr_block` with the VPC `vpc_id` and answer the association
    /// as it was stored — or `None` when this store holds no such VPC and nothing was written.
    ///
    /// The one writer of a SECONDARY IPv4 association of a VPC, so `AssociateVpcCidrBlock` and
    /// `DescribeVpcs` cannot report one differently. The id is minted from the store's own
    /// counter and the record starts [`CIDR_BLOCK_STATE_ASSOCIATING`] with the move to
    /// [`CIDR_BLOCK_STATE_ASSOCIATED`] owed one [`TRANSITION_DELAY`] out, as this module's
    /// header lays out. The ceilings and the overlap rules are the CALLER's to ask about
    /// first, exactly as they are for the subnet counterpart.
    pub fn associate_vpc_ipv4_cidr_block(
        &mut self,
        vpc_id: &str,
        cidr_block: String,
    ) -> Option<VpcCidrBlockAssociation> {
        if !self.vpcs.contains_key(vpc_id) {
            return None;
        }
        let association_id = self.next_id(VPC_CIDR_ASSOCIATION_ID_PREFIX);
        let association = VpcCidrBlockAssociation {
            association_id: Some(association_id.clone()),
            cidr_block: Some(cidr_block),
            cidr_block_state: Some(VpcCidrBlockState {
                state: Some(CIDR_BLOCK_STATE_ASSOCIATING.to_string()),
                status_message: None,
            }),
        };
        let vpc = self.vpcs.get_mut(vpc_id)?;
        vpc.cidr_block_association_set
            .get_or_insert_with(Vec::new)
            .push(association.clone());
        self.owe_vpc_cidr_association(&association_id);
        Some(association)
    }

    /// The same for an IPv6 block: associate `ipv6_cidr_block` with the VPC `vpc_id` and
    /// answer the association as it was stored, `None` for a VPC this store does not hold.
    ///
    /// `network_border_group` and `ipv6_pool` are what the REQUEST decided about where the
    /// block is advertised from and where it came from
    /// (`AssociateVpcCidrBlockRequest$Ipv6CidrBlockNetworkBorderGroup`, `$Ipv6Pool`), so they
    /// are carried through rather than derived here.
    pub fn associate_vpc_ipv6_cidr_block(
        &mut self,
        vpc_id: &str,
        ipv6_cidr_block: String,
        network_border_group: Option<String>,
        ipv6_pool: Option<String>,
    ) -> Option<VpcIpv6CidrBlockAssociation> {
        if !self.vpcs.contains_key(vpc_id) {
            return None;
        }
        let association_id = self.next_id(VPC_CIDR_ASSOCIATION_ID_PREFIX);
        let association = VpcIpv6CidrBlockAssociation {
            association_id: Some(association_id.clone()),
            ipv6_cidr_block: Some(ipv6_cidr_block),
            ipv6_cidr_block_state: Some(VpcCidrBlockState {
                state: Some(CIDR_BLOCK_STATE_ASSOCIATING.to_string()),
                status_message: None,
            }),
            network_border_group,
            ipv6_pool,
            ipv6_address_attribute: None,
            ip_source: None,
        };
        let vpc = self.vpcs.get_mut(vpc_id)?;
        vpc.ipv6_cidr_block_association_set
            .get_or_insert_with(Vec::new)
            .push(association.clone());
        self.owe_vpc_cidr_association(&association_id);
        Some(association)
    }

    /// Record that the clock owes the association `association_id` the terminal
    /// [`CIDR_BLOCK_STATE_ASSOCIATED`], one [`TRANSITION_DELAY`] from now.
    ///
    /// The one place that instant is written, so both families' writers above owe the move on
    /// the same terms.
    fn owe_vpc_cidr_association(&mut self, association_id: &str) {
        self.vpc_cidr_associated_at
            .insert(association_id.to_string(), Instant::now() + TRANSITION_DELAY);
    }

    /// Apply the `associating` -> [`CIDR_BLOCK_STATE_ASSOCIATED`] move every VPC CIDR block
    /// association whose due instant `now` has passed is owed.
    ///
    /// Called from [`Self::materialize_due_transitions`], the one sweep every reader of the
    /// store runs first: the move was owed at the instant the writer above recorded for it
    /// whether or not anybody called again, so it is applied here rather than slept for — the
    /// arrangement [`Self::materialize_due_vpc_cidr_disassociations`] has for the way out.
    pub(super) fn materialize_due_vpc_cidr_associations(&mut self, now: Instant) {
        let vpcs = &mut self.vpcs;
        self.vpc_cidr_associated_at.retain(|association_id, due_at| {
            if now < *due_at {
                return true;
            }
            for vpc in vpcs.values_mut() {
                let ipv4 = vpc
                    .cidr_block_association_set
                    .iter_mut()
                    .flatten()
                    .find(|association| {
                        association.association_id.as_deref() == Some(association_id.as_str())
                    })
                    .map(|association| &mut association.cidr_block_state);
                let found = match ipv4 {
                    Some(state) => Some(state),
                    None => vpc
                        .ipv6_cidr_block_association_set
                        .iter_mut()
                        .flatten()
                        .find(|association| {
                            association.association_id.as_deref() == Some(association_id.as_str())
                        })
                        .map(|association| &mut association.ipv6_cidr_block_state),
                };
                let Some(block_state) = found else {
                    continue;
                };
                if let Some(state) = block_state.as_mut() {
                    if state.state.as_deref() == Some(CIDR_BLOCK_STATE_ASSOCIATING) {
                        state.state = Some(CIDR_BLOCK_STATE_ASSOCIATED.to_string());
                    }
                }
                // An association id names ONE association of ONE VPC (it is minted from the
                // store's own counter), so the walk stops at the one it found.
                break;
            }
            // The transition is applied once; nothing is owed on this association any more.
            false
        });
    }
}
