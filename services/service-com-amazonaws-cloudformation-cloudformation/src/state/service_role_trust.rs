// SPDX-License-Identifier: CC0-1.0

//! Resolving the SERVICE ROLE a stack operation acts as, against the account's own IAM
//! records.
//!
//! `RoleARN` is "the Amazon Resource Name (ARN) of an IAM role that CloudFormation assumes"
//! — so whether a stack operation can run at all is a question about a role in IAM, and this
//! is where [`super`] asks it: the store those roles live in ([`iam_state`]), the principal
//! the role has to trust ([`SERVICE_PRINCIPAL`]), the reading of its trust policy
//! ([`role_trust_refusal`]) and the refusal every operation taking a `RoleARN` answers with
//! ([`refuse_unassumable_role`]).
//!
//! Two things make a role one CloudFormation cannot assume, and both answer the same
//! sentence: a value that is no IAM ROLE ARN at all ([`names_an_iam_role`]) — no role can
//! ever carry it, so there is nothing to assume — and a role this account holds whose trust
//! policy withholds the grant. A well-formed role ARN the account's IAM store simply has no
//! record of is neither: the role may live in another account, or in an IAM this emulator
//! was never told about.
//!
//! It lives beside the state module rather than in it because that file is at the length a
//! change to this repository may touch: the concern moved out whole, under the one name its
//! callers already reach it by ([`super`] re-exports it).
//!
//! Every path below is absolute, so this module imports nothing from its parent.

/// The IAM store a stack operation resolves its `RoleARN` against.
///
/// It is the IAM service's OWN state struct, reached through the SAME shared engine this
/// service's store lives in, so CloudFormation reads the very records `CreateRole` wrote
/// rather than a second copy of them.
pub type IamState =
    ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ComAmazonawsIamAwsidentitymanagementv20100508State;

/// The service principal CloudFormation assumes a stack's service role as.
///
/// `CreateStackInput$RoleARN`: "The Amazon Resource Name (ARN) of an IAM role that
/// CloudFormation assumes to create the stack. CloudFormation uses the role's credentials
/// to make calls on your behalf." A role it is to assume has to trust this principal for
/// `sts:AssumeRole`.
pub const SERVICE_PRINCIPAL: &str = "cloudformation.amazonaws.com";

/// The IAM store in the SAME shared engine, which is where the account's roles live.
///
/// This is the IAM service's OWN accessor, called rather than copied, so CloudFormation
/// reads the very store that service's handlers write. `None` has the same meaning as for
/// [`super::service_state`]: the engine carries no such store.
pub fn iam_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<IamState>> {
    ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::service_state(engine)
}

/// `None` when this emulator has no reason to think CloudFormation could not assume
/// `role_arn`; otherwise the `ValidationError` message that refuses the call.
///
/// A stack operation acts as the `RoleARN` it is handed, so it resolves that role up front
/// and refuses the call when the value is no role ARN at all ([`names_an_iam_role`]) or when
/// the role's trust policy does not let [`SERVICE_PRINCIPAL`] assume it. The role is resolved
/// against the account's IAM records — the same records `CreateRole` wrote — by its ARN. An
/// ARN the IAM store holds no role for is NOT evidence of a missing trust (the role may
/// belong to another account, or to a client that never told this emulator about it), so the
/// operation goes ahead; only a role this emulator holds and whose trust policy withholds the
/// grant is refused.
///
/// The message names the submitted ARN, which is the rule the real service follows: the
/// refusal is built from the request's own `RoleARN`.
pub fn role_trust_refusal(role_arn: &str, iam: &IamState) -> Option<String> {
    // A value no IAM role could carry: the account's records can say nothing about a role
    // that could not exist, so the ARN itself is what refuses the call.
    if !names_an_iam_role(role_arn) {
        return Some(unassumable_role(role_arn));
    }
    let role = iam.roles.values().find(|role| role.arn == role_arn)?;
    let document = role.assume_role_policy_document.as_deref()?;
    // The rule itself is IAM's, not this service's, so it is read through the ONE
    // evaluator every service that resolves a caller-supplied service role shares: the
    // statement must name the principal and `sts:AssumeRole`, an explicit `Deny` wins
    // over any `Allow`, and the document is percent-decoded before it is parsed. A
    // document this emulator cannot read as a policy at all is no evidence either way.
    match ::service_common::iam_trust_policy::admits_service_principal(document, SERVICE_PRINCIPAL)
    {
        None | Some(true) => None,
        Some(false) => Some(unassumable_role(role_arn)),
    }
}

/// The characters an IAM role NAME may carry besides letters and digits: `roleNameType`'s
/// `@pattern` is `^[\w+=,.@-]+$`, whose `\w` is the letters, the digits and `_`.
const ROLE_NAME_PUNCTUATION: &str = "_+=,.@-";

/// Whether `role_arn` is the ARN of an IAM ROLE — a value some role could carry.
///
/// The envelope and the path/name split are IAM's own
/// ([`::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::parse_entity_arn`]:
/// `arn:<partition>:iam::<account>:role/<path><name>`, which is the form this API's own model
/// states for a role it takes as well — `RoleARN2`'s `@pattern` is
/// `^arn:.+:iam::[0-9]{12}:role/.+$`), and the NAME is held to what IAM admits for one:
/// `roleNameType` is `@length(1..64)` over `^[\w+=,.@-]+$`, the bound the service that owns
/// roles states itself. A value outside that is one no role of any account could be named by,
/// so nothing could assume it.
pub fn names_an_iam_role(role_arn: &str) -> bool {
    use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::{
        parse_entity_arn, EntityKind, MAX_ROLE_NAME_CHARACTERS,
    };
    let Some(parts) = parse_entity_arn(role_arn) else {
        return false;
    };
    parts.kind == EntityKind::Role
        && !parts.name.is_empty()
        && parts.name.chars().count() <= MAX_ROLE_NAME_CHARACTERS
        && parts.name.chars().all(|character| {
            character.is_ascii_alphanumeric() || ROLE_NAME_PUNCTUATION.contains(character)
        })
}

/// The `ValidationError` message CloudFormation refuses an operation whose `RoleARN` it
/// cannot assume with: fixed text around the ARN the request itself submitted.
pub fn unassumable_role(role_arn: &str) -> String {
    format!("Role {role_arn} is invalid or cannot be assumed")
}

/// Refuse the call when the account's IAM records show CloudFormation cannot assume the
/// service role this request named, so nothing is written for a stack that could never
/// deploy under it.
///
/// Call it with the request's OWN `RoleARN` (`None` when it named none — "If you don't
/// specify a value, CloudFormation uses the role that was previously associated with the
/// stack", which was checked when that request named it) and with the handler's
/// `&*self.engine`, holding no store lock. Generic over the operation's error enum, so
/// every operation that takes a `RoleARN` refuses it the same way: HTTP 400 with the wire
/// code `ValidationError`.
///
/// An engine carrying no IAM store carries no CloudFormation store either, so the caller's
/// own [`super::service_state`] lookup is what answers that case; here it is simply no evidence.
///
/// Called BEFORE the store is read, so a request naming a role CloudFormation cannot assume
/// can never reach a write — which also means it is answered ahead of a stack-not-found or
/// already-exists refusal when a request earns both. Both are `ValidationError` on the wire,
/// and the model fixes no precedence between them, so the earlier refusal is the one whose
/// check needs no store.
pub fn refuse_unassumable_role<Eng: Send + Sync + 'static, E>(
    engine: &Eng,
    role_arn: Option<&str>,
) -> Result<(), crate::scaffolded::Scaffolded<E>> {
    let Some(role_arn) = role_arn else {
        return Ok(());
    };
    // A value that is no role ARN at all is refused without reading any store: nothing in
    // the account's records could make such a value assumable.
    if !names_an_iam_role(role_arn) {
        return Err(crate::scaffolded::Scaffolded::validation_error(
            unassumable_role(role_arn),
        ));
    }
    let Some(iam) = iam_state(engine) else {
        return Ok(());
    };
    let refusal = role_trust_refusal(role_arn, &iam.lock());
    match refusal {
        Some(message) => Err(crate::scaffolded::Scaffolded::validation_error(message)),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a value some IAM role could carry reaches the account's records, and a value no
    /// role could carry is one CloudFormation cannot assume — the same sentence a role whose
    /// trust withholds the grant is refused with.
    ///
    /// The rows differ along what the rule generalises over: the ARN envelope, the resource
    /// type it names, and the width and the characters of the role name.
    #[test]
    fn a_role_arn_has_to_be_one_a_role_could_carry() {
        use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::MAX_ROLE_NAME_CHARACTERS;

        let at_the_name_bound = format!(
            "arn:aws:iam::000000000000:role/{}",
            "r".repeat(MAX_ROLE_NAME_CHARACTERS)
        );
        for admitted in [
            "arn:aws:iam::000000000000:role/a-role",
            "arn:aws:iam::123456789012:role/team/a-role",
            "arn:aws-us-gov:iam::000000000000:role/remote",
            "arn:aws-cn:iam::000000000000:role/aws-service-role/x.amazonaws.com/Role",
            "arn:aws:iam::000000000000:role/Name_with+all=allowed,.@-characters",
            at_the_name_bound.as_str(),
        ] {
            assert!(
                names_an_iam_role(admitted),
                "case {admitted:?}: expected the ARN of a role"
            );
        }

        let past_the_name_bound = format!(
            "arn:aws:iam::000000000000:role/{}",
            "r".repeat(MAX_ROLE_NAME_CHARACTERS + 1)
        );
        let padded_far_past_the_bound =
            format!("arn:aws:iam::000000000000:role/{}", "p".repeat(2_000));
        for (case, refused) in [
            ("no ARN at all", "a-role-of-some-sort"),
            (
                "an ARN of another service",
                "arn:aws:sts::000000000000:role/a",
            ),
            (
                "an ARN carrying a Region",
                "arn:aws:iam:us-east-1:000000000000:role/a",
            ),
            ("an ARN carrying no account", "arn:aws:iam:::role/a"),
            ("an ARN naming a user", "arn:aws:iam::000000000000:user/a"),
            (
                "an ARN naming the account root",
                "arn:aws:iam::000000000000:root",
            ),
            ("a role ARN with no name", "arn:aws:iam::000000000000:role/"),
            ("an empty path segment", "arn:aws:iam::000000000000:role//a"),
            (
                "a name one character past the bound",
                past_the_name_bound.as_str(),
            ),
            (
                "a name padded far past the bound",
                padded_far_past_the_bound.as_str(),
            ),
            (
                "a name carrying a character IAM does not admit",
                "arn:aws:iam::000000000000:role/a role",
            ),
        ] {
            assert!(
                !names_an_iam_role(refused),
                "case {case:?}: expected {refused:?} to be no role ARN"
            );
            let refusal = role_trust_refusal(refused, &IamState::default());
            assert_eq!(
                refusal.as_deref(),
                Some(unassumable_role(refused).as_str()),
                "case {case:?}: expected the refusal to name the submitted ARN, got {refusal:?}"
            );
        }
    }
}
