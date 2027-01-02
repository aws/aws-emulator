// SPDX-License-Identifier: CC0-1.0

//! The wire harness the Cognito suites of this test target share, and nothing else.
//!
//! The suite that lived here — a user pool's groups putting their roles into the identity
//! token a sign-in issues, and an identity pool's `Token` role mapping resolving the vended
//! role from exactly those claims — needed only this crate's own four Cognito-federated
//! services (`cognito-idp`, `cognito-identity`, `iam`, `sts`), every one of them a dependency
//! of the Amazon Cognito Identity crate, so it was RELOCATED, in full and row for row, into
//! that crate's own test target as
//! `services/service-com-amazonaws-cognitoidentity-awscognitoidentityservice/tests/all/user_pool_group_role_mapping.rs`.
//! Nothing it asserted is unasserted now, and this crate's one integration-test target —
//! which links every service crate of the workspace and has to stay inside the link budget —
//! no longer compiles its rows.
//!
//! What stays is the harness below, because the sibling suites of this target that DO need
//! services from several crates read it from here rather than holding a second copy: the JWS
//! claim reader and the session-ARN helper, beside the constants they read. The role SEEDING
//! helpers went with the suite, because the relocated crate's own suites are the only readers
//! left for them; the dispatch helpers, the awsQuery and awsJson callers and the boot stack
//! size went the same way once the last sibling reading them was retired, since the
//! workspace's `dead_code` lint refuses a helper nothing calls and an uncalled helper is link
//! budget spent on nothing. Whatever needs them next takes them back from that crate's copy,
//! or — for the stack size — states its own beside the thread it sizes, as the suites of this
//! directory that run the assembled router do.

use serde_json::Value;

/// The `RoleSessionName` every session an identity pool vends carries, as AWS publishes it
/// in the caller ARN of such a session.
pub(crate) const VENDED_ROLE_SESSION_NAME: &str = "CognitoIdentityCredentials";

/// A password satisfying a default user pool's password policy.
pub(crate) const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// A base64url JWS segment's bytes (RFC 7515 §2).
pub(crate) fn decode_base64url(segment: &str) -> Vec<u8> {
    let mut standard = segment.replace('-', "+").replace('_', "/");
    while !standard.len().is_multiple_of(4) {
        standard.push('=');
    }
    aws_smithy_types::base64::decode(&standard)
        .unwrap_or_else(|error| panic!("{segment:?} must be base64url ({error})"))
}

/// The claim set of a compact-serialized JWS.
pub(crate) fn claims_of(token: &str) -> Value {
    let segments: Vec<&str> = token.split('.').collect();
    assert_eq!(
        segments.len(),
        3,
        "a JWS compact serialization has three segments, got {token}"
    );
    serde_json::from_slice(&decode_base64url(segments[1]))
        .unwrap_or_else(|error| panic!("the claims must be JSON ({error}): {token}"))
}

/// The assumed-role ARN a session of `role_name` speaks for.
pub(crate) fn session_arn(role_name: &str) -> String {
    format!(
        "arn:aws:sts::{}:assumed-role/{role_name}/{VENDED_ROLE_SESSION_NAME}",
        engine::emulator_account_id()
    )
}
