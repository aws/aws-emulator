// SPDX-License-Identifier: CC0-1.0

//! The SESSION a workflow run's workers make their own AWS calls in: a session of the
//! execution role the run's version froze.
//!
//! `CreateWorkflow`'s `RoleArn` is "the Amazon Resource Name (ARN) of the IAM role that
//! Amazon Managed Workflows for Apache Airflow Serverless assumes to execute your workflow"
//! (`smithy_query(query="doc", shape="CreateWorkflowRequest", member="RoleArn")`), so a call
//! a run makes while it executes — the secrets backend's own lookups
//! ([`super::airflow_variables`]) above all — is a call of THAT role and not of the client
//! that started the run. Two things follow from that, and a session is what serves both:
//!
//! * WHETHER the call is allowed is the called service's decision over the documents in
//!   force on the role, so the request has to present a credential that speaks for it; and
//! * the account's event history attributes the call to the role's session, which is what an
//!   operator auditing which secrets a workflow requested reads it by.
//!
//! The session is minted by the token service's own mint
//! (`service_com_amazonaws_sts_awssecuritytokenservicev20110615::state::mint_role_session`),
//! which is the one path every session of this emulator is minted through, and it is
//! FORGOTTEN again as soon as the calls it was minted for are made ([`close`]): a credential
//! nothing presents any more is valid nowhere.
//!
//! Where nothing can be shown about the role — this emulator holds no IAM record of it,
//! there is no token service to mint a session with, or the mint is refused — no session is
//! opened and the caller makes its ordinary in-process call instead, signed with the
//! credential the framework hands this emulator's handlers. Refusing a run's lookups on a
//! role this emulator knows nothing about would deny calls AWS permits.
//!
//! Nothing here constructs an access key id, a secret or a session token, and none of them is
//! ever reported to a caller, written to a file or logged.

use ::std::ops::RangeInclusive;
use ::std::time::SystemTime;

use ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state as sts_store;
use ::smithy_server_runtime::OperationContext;

/// The name of the session a run opens of its execution role.
///
/// A FIXED name, so the session component of the principal a called service resolves says
/// that the call came from the execution of a workflow run rather than from anything else
/// that role is assumed for — which is what a policy condition and a refusal of such a call
/// are read against.
pub const ROLE_SESSION_NAME: &str = "mwaa-serverless-workflow-run";

/// How long the session a run's calls are made in lasts. `sts:AssumeRole` documents 3600
/// seconds as the default duration of a role session ("`DurationSeconds` … Default: 3600
/// seconds"); the calls of one run are made well inside it.
const SESSION_SECONDS: i32 = 3600;

/// The range `Role$MaxSessionDuration` may carry: "Minimum value of 3600. Maximum value of
/// 43200" (`UpdateRole`). A stored value outside it is not a maximum AWS could have
/// recorded, so it caps nothing and the default duration stands.
const MAX_SESSION_DURATION_RANGE: RangeInclusive<i32> = 3600..=43_200;

/// The credential the calls of ONE run are signed with, and the session it speaks for.
///
/// Its `Debug` form carries no secret: the id names the credential, which is what the
/// account's event history reports the call under.
#[derive(Clone)]
pub struct ExecutionRoleSession {
    /// The access key id the calls present.
    pub access_key_id: String,
    /// The secret that key signs with. It travels in a call's `Authorization` and nowhere
    /// else — never in a response, a log or a file.
    pub secret_access_key: String,
    /// The session token that credential carries.
    pub session_token: String,
}

impl ::std::fmt::Debug for ExecutionRoleSession {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("ExecutionRoleSession")
            .field("access_key_id", &self.access_key_id)
            .finish_non_exhaustive()
    }
}

/// Open a session of the execution role `role_arn`, for the calls one run makes while it
/// executes.
///
/// `None` where nothing can be shown about that role (see the module docs), which leaves the
/// run's calls signed with the credential the framework hands this emulator's handlers.
#[must_use]
pub fn open<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    role_arn: Option<&str>,
) -> Option<ExecutionRoleSession> {
    let role_arn = role_arn?;
    let parsed = ::service_common::arn::parse(role_arn)?;
    let account = parsed.account.to_string();
    // What this account's IAM holds about the role: a role it holds no record of is one
    // nothing can be shown about, so no session is opened of it.
    let (role_arn, role_id, max_session_duration) = {
        let iam = ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state::service_state(
            engine,
        )?;
        let held = iam.lock();
        let role = held.roles.values().find(|role| role.arn == role_arn)?;
        (
            role.arn.clone(),
            role.role_id.clone(),
            role.max_session_duration
                .filter(|duration| MAX_SESSION_DURATION_RANGE.contains(duration))
                .unwrap_or(SESSION_SECONDS),
        )
    };
    let registry = sts_store::service_state(engine)?;
    let identity = sts_store::Identity {
        user_id: format!("{role_id}:{ROLE_SESSION_NAME}"),
        account,
        // The session ARN the called service resolves and a refusal of the call names,
        // shaped by the tree's one reading of an assumed-role session's principal.
        arn: ::service_common::iam_role::assumed_role_session_arn(&role_arn, ROLE_SESSION_NAME),
    };
    let request = sts_store::NewSession {
        role_arn: Some(role_arn),
        role_id: Some(role_id),
        ..sts_store::NewSession::new(
            identity,
            sts_store::SessionKind::AssumedRole,
            SESSION_SECONDS.min(max_session_duration),
        )
    };
    let minted = sts_store::mint_role_session(
        engine,
        ctx.credential_store(),
        &registry,
        SystemTime::now(),
        request,
    )
    .ok()?;
    Some(ExecutionRoleSession {
        access_key_id: minted.credentials.access_key_id,
        secret_access_key: minted.credentials.secret_access_key,
        session_token: minted.credentials.session_token,
    })
}

/// Forget the session the run's calls were made in, in both stores that held it: the
/// credential store (so a request presenting it no longer verifies) and the token service's
/// own registry (so it names no identity either).
pub fn close<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &OperationContext<'_>,
    session: &ExecutionRoleSession,
) {
    sts_store::forget_audited_session(engine, &session.access_key_id);
    match sts_store::service_state(engine) {
        Some(registry) => registry
            .lock()
            .discard(&session.access_key_id, ctx.credential_store()),
        None => {
            let _ = ctx.credential_store().delete(&session.access_key_id);
        }
    }
}
