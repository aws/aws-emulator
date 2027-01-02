// SPDX-License-Identifier: CC0-1.0

//! Whether the EXECUTION ROLE a function names is still a role this service can assume, asked
//! at the instant the function would RUN.
//!
//! "The execution role grants the function permission to use Amazon Web Services services"
//! (`FunctionConfiguration$Role`): the function runs AS that role, and it is this service that
//! assumes it to run the function and to vend the credentials the handler's own SDK signs with
//! ([`super::execution::execution_role_session`]). So the role is a PRECONDITION OF EVERY RUN
//! and not of the write that named it: a role that was there when the configuration was stored
//! and has since been taken away is one nothing can be assumed from now — which is what makes
//! deleting or replacing a function's role the documented way to withdraw everything that
//! function may do.
//!
//! What a run of such a function then comes to follows from WHAT CREDENTIAL it has, which is
//! the same split AWS has:
//!
//! * an execution environment that was already vended a session of the role keeps it, because
//!   "deleting a role … will immediately invalidate any existing temporary credentials issued
//!   for that role" rather than taking them off the environment: the handler runs, and the
//!   calls its own SDK makes present a credential that resolves to no principal, so the
//!   services serving them refuse each one and the work the handler would have done does not
//!   happen;
//! * an environment that holds no session of the role has no credential at all and cannot be
//!   built, so the invocation itself is refused ([`execution_role_vends_no_credential`]) rather
//!   than run with anything else — above all never with the credential the framework hands this
//!   emulator's own handlers, which would be access AWS has withdrawn.
//!
//! What this emulator may ground that on is what IAM ANSWERS about the role. A role the write
//! that named it was resolved against ([`crate::state::execution_role_is_unassumable`]) may be
//! taken away afterwards, and IAM keeps the record of an entity it no longer holds at an ARN it
//! once did (`DeleteRole` records the role's own unique id under the ARN it took it from, and an
//! entity created at that ARN again takes the record back), so a role this account's IAM HELD
//! and holds no longer is a role this emulator knows has been WITHDRAWN rather than one it was
//! never told about. That record is what this reading rests on: an ARN this account has no
//! record of having held a role at establishes nothing here, because the run is judged on what
//! was taken away since the configuration was stored.
//!
//! The reading is the same for every path that RUNS a function as its execution role — a
//! synchronous invocation, an event delivered off the response path, a response-streaming
//! call and a function URL request alike — so it is asked once, where the invocation is
//! assembled, and carried on it ([`super::execution::Invocation::execution_role_withdrawn`]);
//! the run then starts no execution environment at all and the calling operation answers the
//! refusal ([`super::execution::Unrunnable::ExecutionRoleUnassumable`]).
//!
//! Like every other reading of the account's roles this crate makes, it is put to the IAM
//! service's OWN store in the SAME shared engine, so it sees exactly the records IAM's handlers
//! wrote ([`super::event_source_authorization`]).

use super::event_source_authorization::{iam_state, IamState};

/// Whether this account's IAM answers that it HELD a role at `role_arn` and holds it no longer
/// — a role deleted since the configuration naming it was stored, which this service can no
/// longer assume.
///
/// `false` — establish nothing, run as before — for every other answer: a role IAM holds
/// (whatever its trust policy says, which is the question
/// [`crate::state::execution_role_is_unassumable`] answers), a value that names no IAM role of
/// this account, an ARN this account's IAM has no record of having held a role at, and an
/// engine carrying no IAM store to ask at all. A refusal has to be grounded in what IAM
/// answered about a role it once held.
#[must_use]
pub fn execution_role_was_withdrawn<Eng: Send + Sync + 'static>(
    engine: &Eng,
    role_arn: &str,
) -> bool {
    let Some(iam) = iam_state(engine) else {
        return false;
    };
    let held = iam.lock();
    role_was_withdrawn(&held, role_arn)
}

/// The reading itself, over the IAM store already held: the account holds no role at
/// `role_arn`, and it holds the record of one it took away from that ARN.
fn role_was_withdrawn(iam: &IamState, role_arn: &str) -> bool {
    // Only an IAM ROLE of this account is a role this service could assume; the record of
    // deleted entities an account keeps covers its users too, which no function runs as.
    if ::service_common::iam_role::role_name(role_arn).is_none() {
        return false;
    }
    if iam.roles.values().any(|role| role.arn == role_arn) {
        return false;
    }
    iam.deleted_entities.contains_key(role_arn)
}

/// Whether an invocation that would run as `role_arn`, in an execution environment opened
/// under `session_name`, has NO credential of that role to run with: the account's IAM held a
/// role at that ARN and holds it no longer ([`execution_role_was_withdrawn`]), and this
/// emulator holds no session of it for that environment either
/// ([`super::execution::execution_role_session::holds_a_session`]).
///
/// Such a run could only be made with a credential that is not the role's — the one the
/// framework hands this emulator's handlers — which is access AWS has withdrawn, so there is no
/// execution environment to build and the invocation is refused with nothing run and nothing
/// written. An environment that DOES hold a session of the role runs with that credential and
/// has each of its calls refused by the service serving it, so it is not refused here (see the
/// module docs).
///
/// `session_name` is what the environment's session was opened under, which for a function is
/// the function's own name.
#[must_use]
pub fn execution_role_vends_no_credential<Eng: Send + Sync + 'static>(
    engine: &Eng,
    role_arn: &str,
    session_name: &str,
) -> bool {
    execution_role_was_withdrawn(engine, role_arn)
        && !super::execution::execution_role_session::holds_a_session(
            engine,
            role_arn,
            session_name,
            ::std::time::SystemTime::now(),
        )
}

#[cfg(test)]
mod tests {
    use super::role_was_withdrawn;
    use super::IamState;

    /// The account this suite's ARNs name, which is the only account this emulator's IAM holds
    /// roles for.
    fn account() -> &'static str {
        ::engine::emulator_account_id()
    }

    /// Plant a role held at `arn` in the IAM store, through IAM's own record and key rule.
    fn hold_role(iam: &mut IamState, arn: &str) {
        use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;

        let (path, name) = arn
            .rsplit_once(":role")
            .and_then(|(_, path_and_name)| path_and_name.rsplit_once('/'))
            .map(|(path, name)| (format!("{path}/"), name))
            .expect("the row's ARN carries a role path and name");
        let role = ::service_com_amazonaws_iam_awsidentitymanagementv20100508::ops::types::Role {
            path: path.clone(),
            role_name: name.to_string(),
            role_id: format!("AROA{}", name.to_uppercase()),
            arn: arn.to_string(),
            create_date: ::aws_smithy_types::DateTime::from_secs(0),
            assume_role_policy_document: None,
            description: None,
            max_session_duration: None,
            max_signin_session_duration: None,
            permissions_boundary: None,
            tags: None,
            role_last_used: None,
            source_role_template: None,
        };
        iam.roles.insert(iam_store::name_key(name), role);
    }

    /// RULE: a role the account's IAM HELD and holds no longer is withdrawn; every other
    /// answer — a role still held, a role at an ARN the account never held one at, and a value
    /// naming no IAM role of this account — establishes nothing.
    ///
    /// The rows differ along what the account's records say about the ARN: held, held then
    /// deleted, deleted then created again at the same ARN, never held, and (two spellings) a
    /// value that names no role of this account. The role under a PATH is there because the
    /// ARN a role is held under carries it.
    #[test]
    fn only_a_role_the_account_held_and_deleted_is_withdrawn() {
        // (case, the ARN asked about, whether the account holds a role at it now, whether it
        // records having deleted one there, the answer)
        let rows: [(&str, String, bool, bool, bool); 7] = [
            (
                "a role the account holds",
                format!("arn:aws:iam::{}:role/held", account()),
                true,
                false,
                false,
            ),
            (
                "a role the account held and deleted",
                format!("arn:aws:iam::{}:role/withdrawn", account()),
                false,
                true,
                true,
            ),
            (
                "a role under a path, held and deleted",
                format!("arn:aws:iam::{}:role/service-role/under-a-path", account()),
                false,
                true,
                true,
            ),
            (
                "a role created again at the ARN it was deleted from",
                format!("arn:aws:iam::{}:role/recreated", account()),
                true,
                true,
                false,
            ),
            (
                "an ARN this account never held a role at",
                format!("arn:aws:iam::{}:role/never-held", account()),
                false,
                false,
                false,
            ),
            (
                "an IAM user of this account",
                format!("arn:aws:iam::{}:user/not-a-role", account()),
                false,
                true,
                false,
            ),
            (
                "a role of another account",
                "arn:aws:iam::210987654321:role/elsewhere".to_string(),
                false,
                true,
                false,
            ),
        ];
        for (case, arn, holds, deleted, expected) in rows {
            let mut iam = IamState::default();
            if deleted {
                // Recorded exactly as the delete that took the entity away records it: the ARN
                // it was held at, and the unique id the account held it under.
                iam.record_deleted_entity(
                    &arn,
                    "AROAGONE000000000000",
                    ::aws_smithy_types::DateTime::from_secs(1_700_000_000),
                );
            }
            if holds {
                hold_role(&mut iam, &arn);
                // An entity created at an ARN takes the record of the deleted one back, which
                // is what `CreateRole` does.
                iam.relink_recreated_entity(&arn);
            }
            let withdrawn = role_was_withdrawn(&iam, &arn);
            assert_eq!(
                withdrawn, expected,
                "case {case:?}: expected withdrawn={expected} for {arn}, got {withdrawn}"
            );
        }
    }
}
