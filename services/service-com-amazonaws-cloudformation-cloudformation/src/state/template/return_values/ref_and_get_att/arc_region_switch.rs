// SPDX-License-Identifier: CC0-1.0

//! What `Ref` returns for an ARC Region Switch PLAN and what `Fn::GetAtt` reads off it — one
//! concern of [`super`], carried here so that file stays inside the line bound this project
//! holds a file to.
//!
//! The plan's identity is the ARN ARC Region Switch MINTS: `CreatePlan` takes the plan's `name`
//! and no identifier at all, and answers the `arn` it drew, whose resource field is
//! `plan/<name>:<suffix>` with a six-character suffix drawn from `[a-z0-9]` (`PlanArn`:
//! `^arn:aws[a-zA-Z-]*:arc-region-switch::[0-9]{12}:plan/(…):([a-z0-9]{6})$`, and the Region
//! field is EMPTY — a plan is global). That ARN is what the type's `Ref` returns, what its own
//! `Arn` attribute carries and the `arn` every later call on a plan takes, so the value here is
//! a STAND-IN of that form which the deployment re-points at the ARN the create really answered
//! ([`crate::state::provisioner::arc_region_switch_plans`]).
//!
//! The plan's `Owner` and `Version` are the other two read-only members of its record. The
//! OWNER is the account that service holds the plan for, which is the one account this emulator
//! mints — a value these naming rules compute, exactly as the account half of a zonal autoshift
//! notification setting's identity is. The VERSION is the revision that service holds the plan
//! at, which only it can produce, so it stands in ([`service_assigned_document`]) until the
//! create's own answer re-points it.

use super::*;

/// What `Ref` returns for a Region switch plan before the create has answered, and what
/// `Fn::GetAtt` reads off it: the ARN under both `Ref` and the type's own `Arn`, so the two
/// readers of a plan's identity cannot disagree, beside the account that owns it and a stand-in
/// for the version that service holds it at.
///
/// `attributes` is the map the caller is building for the resource, so this adds to the one map
/// every row of the table adds to.
pub(super) fn plan_return_values(
    name: &str,
    mut attributes: BTreeMap<String, String>,
) -> (String, BTreeMap<String, String>) {
    let arn = ::emulator_server::emulator_arn(
        ARC_REGION_SWITCH_ARN_NAMESPACE,
        // A plan is GLOBAL: `PlanArn`'s pattern spells an empty Region field.
        "",
        &format!(
            "{ARC_REGION_SWITCH_PLAN_PATH}/{name}:{}",
            derived_digits(
                crate::state::provisioner::arc_region_switch_plans::ARC_REGION_SWITCH_PLAN,
                name,
                ARC_REGION_SWITCH_PLAN_SUFFIX_DIGITS,
                Alphabet::Lower,
            )
        ),
    );
    attributes.insert(
        crate::state::provisioner::arc_region_switch_plans::PLAN_ARN_ATTRIBUTE.to_string(),
        arn.clone(),
    );
    attributes.insert(
        crate::state::provisioner::arc_region_switch_plans::PLAN_OWNER_ATTRIBUTE.to_string(),
        ::emulator_server::emulator_account_id().to_string(),
    );
    attributes.insert(
        crate::state::provisioner::arc_region_switch_plans::PLAN_VERSION_ATTRIBUTE.to_string(),
        service_assigned_document(
            name,
            crate::state::provisioner::arc_region_switch_plans::PLAN_VERSION_ATTRIBUTE,
        ),
    );
    (arn, attributes)
}

/// ARC Region Switch's ARN namespace, which is the namespace a plan's ARN carries (that model's
/// own `awsService.arnNamespace`, which is also its `sigv4Name`), and the resource path such an
/// ARN carries before the plan's name.
const ARC_REGION_SWITCH_ARN_NAMESPACE: &str = "arc-region-switch";
const ARC_REGION_SWITCH_PLAN_PATH: &str = "plan";

/// How many characters the suffix after a plan's name carries: six, which is the width
/// `PlanArn`'s `([a-z0-9]{6})` fixes — so a stand-in is exactly that many, drawn from an
/// alphabet that pattern admits.
const ARC_REGION_SWITCH_PLAN_SUFFIX_DIGITS: usize = 6;
