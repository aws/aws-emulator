// SPDX-License-Identifier: CC0-1.0

//! The SERVER-APPLIED DEFAULT of `serviceAccessSecurityGroups`.
//!
//! The rule under test: an optional member with a documented default is reported with the
//! value the SERVICE applied, not as absent — so a `CreateEnvironment` request that names
//! no service access security group leaves the environment holding the default security
//! group of the VPC it is deployed into ("If a security group is not specified, Amazon EVS
//! uses the default security group in your account for service access",
//! `ServiceAccessSecurityGroups` and `Environment$serviceAccessSecurityGroups` docs; "The
//! default security group is used if a custom security group isn't specified",
//! `CreateEnvironmentRequest$serviceAccessSecurityGroups`), and every `Environment`
//! projection of that environment names it. A request that DOES name groups keeps naming
//! exactly them.
//!
//! "Names no group" is asked of the REQUEST and not of one shape of it, so the table
//! carries each form a request can take it in — no member at all, the member stating no
//! list, and a list with no entry — beside the forms that name one and two groups (the
//! modelled maximum of `ServiceAccessSecurityGroups$securityGroups`). The group applied is
//! the VPC's own default one as Amazon EC2 reports it
//! (`ComAmazonawsEc2Amazonec2State::default_security_group_of_vpc`), which is why one row
//! gives the VPC further groups the default must not be confused with, and one gives it no
//! default group at all — nothing to apply, so nothing is named.
//!
//! Each projection of the environment is asserted — the `Environment` of the create itself,
//! of `GetEnvironment` and of `DeleteEnvironment` — because the member a caller reads to
//! learn which group guards the control-plane connection has to answer the same whichever
//! operation reports it.

use serde_json::{json, Value};
use service_com_amazonaws_ec2_amazonec2 as ec2;

use crate::create_environment_network_membership::{
    register_security_group, register_subnet, register_vpc,
};
use crate::environment_lifecycle::{call, emulator, error_type, settle, vlans_with_prefix, REGION};

/// The prefix length the VLAN blocks of these requests carry: the published minimum, so
/// the ten of them fit in the VPC with room to spare.
const VLAN_PREFIX_LEN: u8 = 28;

/// Give `vpc_id` the default security group AWS gives every VPC, through Amazon EC2's own
/// writer of it (`insert_default_security_group`), and answer its `GroupId`.
fn register_default_security_group(engine: &engine::InMemoryEngine, vpc_id: &str) -> String {
    let ec2_state = ec2::state::service_state(engine)
        .expect("the in-memory engine carries the account's EC2 store");
    let mut store = ec2_state.lock();
    store.insert_default_security_group(vpc_id, REGION)
}

/// The group Amazon EC2 itself reports as the default security group of `vpc_id` — the one
/// reading of that default, so the expectation is EC2's answer and not a repeat of what the
/// test wrote.
fn default_security_group_of(engine: &engine::InMemoryEngine, vpc_id: &str) -> Option<String> {
    let ec2_state = ec2::state::service_state(engine)
        .expect("the in-memory engine carries the account's EC2 store");
    let store = ec2_state.lock();
    store
        .default_security_group_of_vpc(vpc_id)
        .and_then(|group| group.group_id)
}

/// The `serviceAccessSecurityGroups` member a row's request carries.
#[derive(Debug, Clone, Copy)]
enum Member {
    /// No `serviceAccessSecurityGroups` member at all.
    Absent,
    /// The member, stating no `securityGroups` list.
    WithoutList,
    /// The member with a `securityGroups` list naming this many groups of the VPC — zero
    /// for the empty list.
    Groups(usize),
}

/// What the stored environment must report for the member.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The VPC's own default security group, as Amazon EC2 reports it.
    DefaultGroup,
    /// Exactly the groups the request named, in the order it named them.
    Named,
    /// Nothing: no group was named and there is no default to apply.
    NoGroups,
}

/// One row of the table.
struct Row {
    /// The case, named in every assertion.
    case: &'static str,
    /// Whether the VPC holds the default security group AWS gives it.
    has_default_group: bool,
    /// Further, NON-default groups the VPC holds, which no request of the row names.
    other_groups: usize,
    /// The member the request carries.
    member: Member,
    /// What every `Environment` projection of the created environment must report.
    expected: Expected,
}

#[tokio::test]
async fn an_unspecified_service_access_security_group_is_the_vpcs_default_group() {
    let rows: &[Row] = &[
        Row {
            case: "no serviceAccessSecurityGroups member at all",
            has_default_group: true,
            other_groups: 0,
            member: Member::Absent,
            expected: Expected::DefaultGroup,
        },
        Row {
            case: "the member stating no securityGroups list",
            has_default_group: true,
            other_groups: 0,
            member: Member::WithoutList,
            expected: Expected::DefaultGroup,
        },
        Row {
            case: "an empty securityGroups list names no group either",
            has_default_group: true,
            other_groups: 0,
            member: Member::Groups(0),
            expected: Expected::DefaultGroup,
        },
        Row {
            // The group applied is the VPC's DEFAULT one, not whichever group the account
            // happens to hold in that VPC.
            case: "a VPC holding two further groups beside its default",
            has_default_group: true,
            other_groups: 2,
            member: Member::Absent,
            expected: Expected::DefaultGroup,
        },
        Row {
            case: "one group of the environment's own VPC named",
            has_default_group: true,
            other_groups: 0,
            member: Member::Groups(1),
            expected: Expected::Named,
        },
        Row {
            // The modelled maximum of `securityGroups` (length max 2).
            case: "two groups of the environment's own VPC named",
            has_default_group: true,
            other_groups: 0,
            member: Member::Groups(2),
            expected: Expected::Named,
        },
        Row {
            // Nothing to apply: a VPC this store holds no default group for leaves the
            // member exactly as the request gave it.
            case: "no member and a VPC with no default security group",
            has_default_group: false,
            other_groups: 0,
            member: Member::Absent,
            expected: Expected::NoGroups,
        },
    ];

    for row in rows {
        let case = row.case;
        // A fresh emulator per row, so each VPC holds only the groups the row gives it.
        let router = emulator();
        let vpc_id = register_vpc(&router.engine, "10.0.0.0/16", &[]);
        let service_access_subnet_id = register_subnet(&router.engine, &vpc_id, "10.0.240.0/24");
        if row.has_default_group {
            register_default_security_group(&router.engine, &vpc_id);
        }
        for index in 0..row.other_groups {
            register_security_group(&router.engine, &vpc_id, &format!("unrelated-{index}"));
        }

        let mut request = json!({
            "vpcId": vpc_id,
            "serviceAccessSubnetId": service_access_subnet_id,
            "vcfVersion": "VCF-5.2.1",
            "termsAccepted": true,
            "initialVlans": vlans_with_prefix(VLAN_PREFIX_LEN),
        });
        let named: Vec<String> = match row.member {
            Member::Absent => Vec::new(),
            Member::WithoutList => {
                request["serviceAccessSecurityGroups"] = json!({});
                Vec::new()
            }
            Member::Groups(count) => {
                let named: Vec<String> = (0..count)
                    .map(|index| {
                        register_security_group(
                            &router.engine,
                            &vpc_id,
                            &format!("evs-access-{index}"),
                        )
                    })
                    .collect();
                request["serviceAccessSecurityGroups"] = json!({ "securityGroups": named });
                named
            }
        };

        let expected: Value = match row.expected {
            Expected::DefaultGroup => {
                let default_group = default_security_group_of(&router.engine, &vpc_id)
                    .unwrap_or_else(|| panic!("case {case:?}: the VPC holds a default group"));
                json!({ "securityGroups": [default_group] })
            }
            Expected::Named => json!({ "securityGroups": named }),
            Expected::NoGroups => Value::Null,
        };

        let (status, body) = call(&router, "CreateEnvironment", &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} ({}) {body}",
            error_type(&body)
        );
        assert_eq!(
            body["environment"]["serviceAccessSecurityGroups"], expected,
            "case {case:?}: expected the created environment to report {expected}, got {}",
            body["environment"]["serviceAccessSecurityGroups"]
        );

        let id = body["environment"]["environmentId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no environmentId in {body}"))
            .to_string();
        let (status, got) = call(&router, "GetEnvironment", &json!({ "environmentId": id })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetEnvironment expected HTTP 200, got {status} {got}"
        );
        assert_eq!(
            got["environment"]["serviceAccessSecurityGroups"], expected,
            "case {case:?}: expected the read-back environment to report {expected}, got {}",
            got["environment"]["serviceAccessSecurityGroups"]
        );

        // The third projection of the same record: the `Environment` the delete answers
        // with, once the deployment the clock owes the new environment has been settled.
        settle(&router);
        let (status, deleted) =
            call(&router, "DeleteEnvironment", &json!({ "environmentId": id })).await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteEnvironment expected HTTP 200, got {status} {deleted}"
        );
        assert_eq!(
            deleted["environment"]["serviceAccessSecurityGroups"], expected,
            "case {case:?}: expected the deleted environment to report {expected}, got {}",
            deleted["environment"]["serviceAccessSecurityGroups"]
        );
    }
}
