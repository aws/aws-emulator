Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: b40e3645eed4ca00e415ff903a3274f4c78c96c8

# An environment created without serviceAccessSecurityGroups reports none, although the member's own documentation says the VPC's default security group is used

_Filed: 2026-12-09T21:08:30Z_
_Operation: GetEnvironment | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b40e3645eed4ca00e415ff903a3274f4c78c96c8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`serviceAccessSecurityGroups` is an OPTIONAL input of `CreateEnvironment` with a documented SERVER-APPLIED DEFAULT: when the request names no group, Amazon EVS uses the account's default security group for service access, and `Environment$serviceAccessSecurityGroups` reports it.

The crate never resolves that default. `CreateEnvironment` stores the request's member verbatim (`service_access_security_groups: input.service_access_security_groups`), so an environment created without it holds `None` forever, and `StoredEnvironment::to_wire` clones that `None` straight into the `Environment` every reader answers with. The result is that `GetEnvironment` (and the `Environment` bodies of `CreateEnvironment` and `DeleteEnvironment`) omit the member entirely for such an environment, instead of naming the default group the service is documented to have used. A caller that reads the member to learn which security group guards the control-plane connection — the whole point of the member, whose doc warns "You should avoid modifying the security group rules after deployment" — is told the environment has no service-access group at all.

This is not behaviour the crate has no way to produce: the crate ALREADY reads the VPC's default security group out of the account's own Amazon EC2 store, through EC2's published helper, when it launches a host's network interfaces (`state/ec2_resources.rs`), and it ALREADY applies the sibling documented default of this same operation — the default ESX version for the environment's VCF version — through `crate::state::default_esx_version`. Only this default is dropped.

The resolution should populate the stored record (and therefore every `Environment` projection) with the default group when the request names none, exactly as the host launch resolves it; a request that names groups keeps naming them.

## Evidence

The model states the behaviour three times.

`smithy_query(query="doc", shape="Environment", member="serviceAccessSecurityGroups")`:
> "The security groups that allow traffic between the Amazon EVS control plane and your VPC for service access. **If a security group is not specified, Amazon EVS uses the default security group in your account for service access.**"

`smithy_query(query="doc", shape="CreateEnvironmentRequest", member="serviceAccessSecurityGroups")`:
> "The security group that controls communication between the Amazon EVS control plane and VPC. **The default security group is used if a custom security group isn't specified.** … You should avoid modifying the security group rules after deployment…"

`smithy_query(query="shape", shape="ServiceAccessSecurityGroups")` (the structure's own doc):
> "The security groups that allow traffic between the Amazon EVS control plane and your VPC for Amazon EVS service access. **If a security group is not specified, Amazon EVS uses the default security group in your account for service access.**"

The handler's OWN module doc carries that sentence — services/service-com-amazonaws-evs-amazonelasticvmwareservice/src/ops/create_environment.rs:272-274:
```
//! * `serviceAccessSecurityGroups` (ServiceAccessSecurityGroups) — The security group that
//!   controls communication between the Amazon EVS control plane and VPC. The default
//!   security group is used if a custom security group isn't specified. The security group
```
and the code under it stores the request's value and nothing else — create_environment.rs:962-965:
```
            connectivity_info: input.connectivity_info,
            vcf_hostnames: input.vcf_hostnames,
            service_access_security_groups: input.service_access_security_groups,
            tags: input.tags.unwrap_or_default().into_iter().collect(),
```
(the stored field is `Option<ServiceAccessSecurityGroups>`, documented "The security groups guarding control-plane access, **when given**" — src/state.rs:1789-1790).

The projection GetEnvironment answers with clones that `None` — src/state.rs:2737-2739:
```
            kms_key_id: self.kms_key_id.clone(),
            service_access_security_groups: self.service_access_security_groups.clone(),
            credentials: None,
```

The same crate already reads exactly this fact from the account's EC2 store — src/state/ec2_resources.rs:923-931:
```
    // The groups are the ones EC2 itself gives an interface of a launch that named none —
    // its VPC's own default group, through EC2's one reading of that default
    // ([`ec2::ComAmazonawsEc2Amazonec2State::default_security_group_of_vpc`]) — so a host's
    // interface is in the same group as one of any other launch that named no group, and
    // nothing about it is this service's invention.
    let groups: Vec<ec2_types::GroupIdentifier> = store
        .default_security_group_of_vpc(&management_vpc_id)
        .into_iter()
        .collect();
```
and it already applies the sibling documented default of this operation — src/ops/create_environment.rs:1074 (`let esx_version = crate::state::default_esx_version(&environment.vcf_version).map(str::to_string);`, under the comment "'When Amazon EVS installs VCF, the default ESX version for the selected VCF version will be used' (this operation's doc)") and src/ops/create_environment_host.rs:413-415.

Test coverage: the omission is pinned only as an ECHO of the request, with no reason given for suppressing the default — tests/all/create_environment_network_membership.rs:399-403 drives the row
```
        GroupRow {
            case: "no serviceAccessSecurityGroups member at all",
            named: None,
            expected: &[],
        },
```
and then asserts at :503-510
```
            assert_eq!(
                got["environment"]["serviceAccessSecurityGroups"],
                request["serviceAccessSecurityGroups"],
                "case {case:?}: expected the stored groups to be the ones the request \
                 named ({}), got {}",
```
which for that row compares absent against absent — i.e. the assertion's stated reason is "what the create accepted is what the stored environment reports" (:492-493), not that the documented default does not apply. Nothing in the crate justifies dropping the default: `grep -n "default security group"` over the crate matches only the host-launch call above.

## Steps to Reproduce

1. Register a VPC and a service access subnet in the account's EC2 store (as tests/all/create_environment_network_membership.rs does with `register_vpc` / `register_subnet`), so the VPC has its default security group.
2. Call CreateEnvironment WITHOUT a `serviceAccessSecurityGroups` member (vpcId, serviceAccessSubnetId, vcfVersion, termsAccepted, initialVlans only).
3. Call GetEnvironment for the returned `environmentId`.
4. Observe `environment.serviceAccessSecurityGroups` is absent. Expected per `Environment$serviceAccessSecurityGroups` ("If a security group is not specified, Amazon EVS uses the default security group in your account for service access"): the member names the VPC's default security group — the same group the crate's own host launch puts a host's ENIs in via `default_security_group_of_vpc` (src/state/ec2_resources.rs:928).
5. Repeat with `serviceAccessSecurityGroups.securityGroups = [<a group of that VPC>]`: that path is reported correctly, so only the no-member case diverges.
