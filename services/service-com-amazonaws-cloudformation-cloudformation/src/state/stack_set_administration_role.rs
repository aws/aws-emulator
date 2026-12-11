// SPDX-License-Identifier: CC0-1.0

//! The ADMINISTRATION ROLE a stack-set operation runs as: the role in force, and what a
//! deployment reports when the administrator account holds no such role.
//!
//! ## The rule this module implements
//!
//! `StackSet$AdministrationRoleARN` is "the Amazon Resource Name (ARN) of the IAM role used
//! to create or update the StackSet", and with self-managed permissions that role is the one
//! CloudFormation assumes in the administrator account to deploy every stack instance: "if
//! you don't specify an administration role, CloudFormation uses the
//! `AWSCloudFormationStackSetAdministrationRole`". So a self-managed stack set HAS an
//! administration role whether or not the call that created it named one
//! ([`in_force`]), which is what every read of the stack set and of its operations reports.
//!
//! A deployment can only run as a role the administrator account really holds. When the
//! account's own IAM records show the role the request NAMED is not there, the deployment of
//! each target fails rather than reporting a success nothing ran: the stack instance is
//! "OUTDATED: the stack isn't currently up to date with the StackSet because the associated
//! stack failed during a CreateStackSet or UpdateStackSet operation" with the detailed status
//! FAILED, and its `StatusReason` names the account that should hold the role and the role it
//! should hold ([`missing_role_reason`]).
//!
//! ## What counts as evidence
//!
//! The roles are resolved against the SAME IAM store `CreateRole` writes
//! ([`super::iam_state`]), by ARN. Evidence of absence is only ever read for a role the
//! request itself named in THIS account: an ARN naming another account is one this emulator
//! holds no records for, and the DEFAULT role is a convention this service fills in rather
//! than something the caller asserted exists — so neither is reported missing, and neither is
//! a request that spelled the default role's own ARN, which asserts no more than one that
//! left the member out. What a role the store DOES hold grants is a different question, and
//! the one [`super::role_trust_refusal`] answers: a trust policy that withholds the grant
//! refuses the call outright, and a policy this emulator cannot read is no evidence either
//! way.

/// The administration role a self-managed stack set uses when the request names none.
///
/// `CreateStackSetInput$AdministrationRoleARN`: "if you don't specify an administration role,
/// CloudFormation uses the `AWSCloudFormationStackSetAdministrationRole` role for the
/// StackSet operation".
pub const DEFAULT_ADMINISTRATION_ROLE_NAME: &str = "AWSCloudFormationStackSetAdministrationRole";

/// The ARN of [`DEFAULT_ADMINISTRATION_ROLE_NAME`] in this emulator's account, built by the
/// emulator-wide ARN helper every other identifier of this service goes through (an IAM role
/// ARN carries no Region).
pub fn default_administration_role_arn() -> String {
    ::emulator_server::emulator_arn(
        "iam",
        "",
        &format!("role/{DEFAULT_ADMINISTRATION_ROLE_NAME}"),
    )
}

/// The administration role in force for a stack set created under `permission_model` whose
/// request named `administration_role_arn`.
///
/// The role the request named, or — for the self-managed model, where the administrator
/// account provides the roles — the documented default. With service-managed permissions
/// "StackSets automatically creates the IAM roles required", so a request that named none
/// leaves the member absent rather than claiming a role the account never made.
pub fn in_force(administration_role_arn: Option<&str>, permission_model: &str) -> Option<String> {
    if let Some(named) = administration_role_arn {
        return Some(named.to_string());
    }
    (permission_model == super::stack_sets::permission_model::SELF_MANAGED)
        .then(default_administration_role_arn)
}

/// The role NAME an IAM role ARN carries: everything after its `role/` path, which is what a
/// refusal about the role names.
pub fn role_name_of(role_arn: &str) -> Option<&str> {
    role_arn
        .split_once(":role/")
        .map(|(_, path)| path)
        .filter(|name| !name.is_empty())
}

/// The account segment of an ARN.
fn account_of(arn: &str) -> Option<&str> {
    arn.split(':').nth(4).filter(|account| !account.is_empty())
}

/// Why a deployment under `administration_role_arn` cannot run at all, or `None` when this
/// emulator has no reason to think it could not.
///
/// `Some` only for a role the request NAMED, in this emulator's own account, that the IAM
/// store holds no record of: that account should hold it and does not, so no stack instance
/// of the stack set can be deployed and the reason is the one CloudFormation gives.
///
/// The DEFAULT administration role is never reported missing, however the stack set came to
/// run as it: it is this service's own convention ("if you don't specify an administration
/// role, CloudFormation uses the `AWSCloudFormationStackSetAdministrationRole`"), so a caller
/// that spelled that very ARN asserted no more about the account's records than one that left
/// the member out — and neither is evidence of absence.
pub fn missing_role_reason<Eng: Send + Sync + 'static>(
    engine: &Eng,
    administration_role_arn: Option<&str>,
) -> Option<String> {
    let role_arn = administration_role_arn?;
    if role_arn == default_administration_role_arn() {
        return None;
    }
    let account = account_of(role_arn)?;
    if account != ::emulator_server::emulator_account_id() {
        return None;
    }
    let role_name = role_name_of(role_arn)?;
    let iam = super::iam_state(engine)?;
    let held = iam
        .lock()
        .roles
        .values()
        .any(|role| role.arn.as_str() == role_arn);
    if held {
        return None;
    }
    Some(missing_role_message(account, role_name))
}

/// The `StatusReason` a stack instance carries when the administrator account holds no
/// administration role: fixed text around the account that should hold the role and the name
/// of the role it should hold.
pub fn missing_role_message(account: &str, role_name: &str) -> String {
    format!(
        "Account {account} should have '{role_name}' role with trust relationship to \
         CloudFormation service."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The role in force is the one the request named, and the documented default only for
    /// the permission model whose roles the administrator account provides.
    #[test]
    fn the_role_in_force_falls_back_to_the_default_for_self_managed_permissions() {
        let named = "arn:aws:iam::000000000000:role/Fleet";
        let default = default_administration_role_arn();
        let cases: [(&str, Option<&str>, &str, Option<String>); 4] = [
            (
                "a named role under self-managed permissions",
                Some(named),
                super::super::stack_sets::permission_model::SELF_MANAGED,
                Some(named.to_string()),
            ),
            (
                "a named role under service-managed permissions",
                Some(named),
                super::super::stack_sets::permission_model::SERVICE_MANAGED,
                Some(named.to_string()),
            ),
            (
                "no role named under self-managed permissions",
                None,
                super::super::stack_sets::permission_model::SELF_MANAGED,
                Some(default.clone()),
            ),
            (
                "no role named under service-managed permissions",
                None,
                super::super::stack_sets::permission_model::SERVICE_MANAGED,
                None,
            ),
        ];
        for (case, named, model, expected) in cases {
            let answered = in_force(named, model);
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }

    /// The default ARN is an IAM role ARN of this account, carrying the documented role name.
    #[test]
    fn the_default_role_arn_names_the_documented_role_in_this_account() {
        let arn = default_administration_role_arn();
        let expected = format!(
            "arn:aws:iam::{}:role/{DEFAULT_ADMINISTRATION_ROLE_NAME}",
            ::emulator_server::emulator_account_id()
        );
        assert_eq!(arn, expected, "expected {expected:?}, got {arn:?}");
        let name = role_name_of(&arn);
        assert_eq!(
            name,
            Some(DEFAULT_ADMINISTRATION_ROLE_NAME),
            "expected the role name back, got {name:?}"
        );
    }

    /// The role name is read off the ARN's `role/` path, however deep that path is, and an
    /// ARN carrying no role path names no role.
    #[test]
    fn the_role_name_is_the_arns_role_path() {
        let cases: [(&str, &str, Option<&str>); 4] = [
            (
                "a role at the root path",
                "arn:aws:iam::000000000000:role/Fleet",
                Some("Fleet"),
            ),
            (
                "a role under a path",
                "arn:aws:iam::000000000000:role/service-role/Fleet",
                Some("service-role/Fleet"),
            ),
            (
                "a role with an empty path",
                "arn:aws:iam::000000000000:role/",
                None,
            ),
            (
                "an ARN naming no role at all",
                "arn:aws:iam::000000000000:user/Someone",
                None,
            ),
        ];
        for (case, arn, expected) in cases {
            let answered = role_name_of(arn);
            assert_eq!(
                answered, expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }

    /// The reason is fixed text around the account and the role name, both taken from the
    /// ARN in force.
    #[test]
    fn the_reason_names_the_account_and_the_role_it_should_hold() {
        let cases: [(&str, &str, &str); 2] = [
            ("the default role", "000000000000", "AWSCloudFormationStackSetAdministrationRole"),
            ("a role of the caller's own", "123456789012", "Fleet-admin"),
        ];
        for (case, account, role_name) in cases {
            let message = missing_role_message(account, role_name);
            let expected = format!(
                "Account {account} should have '{role_name}' role with trust relationship to \
                 CloudFormation service."
            );
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }
}
