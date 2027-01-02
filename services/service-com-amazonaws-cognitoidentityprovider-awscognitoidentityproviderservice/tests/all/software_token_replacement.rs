// SPDX-License-Identifier: CC0-1.0

//! Replacing an already-enrolled TOTP authenticator: a second
//! `AssociateSoftwareToken` for the same user mints a NEW private key, and the
//! `VerifySoftwareToken` of a code from that key puts it in force in place of the
//! one it replaces.
//!
//! The rule under test: **the authenticator a `SOFTWARE_TOKEN_MFA` challenge is
//! answered against is the key of the LAST verification, and a verification of an
//! already-activated factor leaves that factor in service** — "begins setup of
//! time-based one-time password (TOTP) multi-factor authentication (MFA) for a
//! user, with a unique private key that Amazon Cognito generates"
//! (`AssociateSoftwareToken`) and `VerifySoftwareToken` "marks the user's software
//! token MFA status as verified" (this service's model) — so a code from the
//! replaced key is refused at that challenge while a code from the new key, of any
//! time step the sign-in has not spent, completes the sign-in. The rule holds for
//! every round of the enrolment, not just the second: each association mints a key
//! of its own and each verification retires whatever key it replaces, whatever the
//! user has already retired.
//!
//! The one-time passwords are computed here from the keys the associations
//! answered with ([`super::software_token_setup::one_time_password`]), over the
//! time steps the test names, so no row waits for a step boundary to pass: the
//! service accepts a code of one step either side of the current one, which is
//! what lets a later step's code stand for "a step this sign-in has not spent".

use std::time::SystemTime;

use serde_json::{json, Value};

use super::software_token_setup::{
    app_client, current_step, dispatch, emulator, error_code, error_message, ok, ok_self_service,
    one_time_password, pool, Emulator, GOOD_PASSWORD,
};

/// How many times [`every_retired_authenticator_is_refused_and_only_the_last_one_signs_in`]
/// replaces the authenticator after the first enrolment.
///
/// The rows differ along the one thing the rule generalises over — HOW MANY
/// authenticators the user has retired — because the key a challenge is answered
/// against is the one the LAST verification put in force whatever went before it,
/// and every key before that one is retired alike.
const REPLACEMENT_ROUNDS: [usize; 3] = [1, 2, 3];

/// The user every fixture of this suite enrols an authenticator for.
const USERNAME: &str = "ada";

/// The challenge a user whose preferred factor is the software token owes.
const SOFTWARE_TOKEN_MFA: &str = "SOFTWARE_TOKEN_MFA";

/// The sentence a code that is none the user's authenticator emits earns at the
/// `SOFTWARE_TOKEN_MFA` challenge.
const INVALID_CODE: &str = "Invalid code received for user";

/// A pool whose MFA is optional with TOTP activated, one app client and one user
/// signed in with a permanent password.
struct Enrolled {
    user_pool_id: String,
    client_id: String,
    access_token: String,
}

/// Build [`Enrolled`] in a pool named `name`.
async fn enrolled_fixture(emulator: &Emulator, name: &str) -> Enrolled {
    let user_pool_id = pool(emulator, name, json!({})).await;
    ok(
        emulator,
        "SetUserPoolMfaConfig",
        &json!({
            "UserPoolId": &user_pool_id,
            "MfaConfiguration": "OPTIONAL",
            "SoftwareTokenMfaConfiguration": { "Enabled": true },
        }),
    )
    .await;
    let client_id = app_client(emulator, &user_pool_id, "totp-client", json!({})).await;
    ok(
        emulator,
        "AdminCreateUser",
        &json!({ "UserPoolId": &user_pool_id, "Username": USERNAME }),
    )
    .await;
    ok(
        emulator,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": &user_pool_id,
            "Username": USERNAME,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    let signed_in = ok_self_service(
        emulator,
        "InitiateAuth",
        &json!({
            "ClientId": &client_id,
            "AuthFlow": "USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await;
    let access_token = signed_in["AuthenticationResult"]["AccessToken"]
        .as_str()
        .unwrap_or_else(|| panic!("the first sign-in issues an access token, got {signed_in}"))
        .to_string();
    Enrolled {
        user_pool_id,
        client_id,
        access_token,
    }
}

/// Begin a setup for the signed-in user and return the key it minted.
async fn associate(emulator: &Emulator, access_token: &str, case: &str) -> String {
    let answered = ok_self_service(
        emulator,
        "AssociateSoftwareToken",
        &json!({ "AccessToken": access_token }),
    )
    .await;
    answered["SecretCode"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: an association reports a key, got {answered}"))
        .to_string()
}

/// Present `user_code` as the proof the user's authenticator holds the key the
/// last association minted, and return the status and body of the answer.
async fn verify(emulator: &Emulator, access_token: &str, user_code: &str) -> (u16, Value) {
    dispatch(
        emulator,
        "VerifySoftwareToken",
        &json!({ "AccessToken": access_token, "UserCode": user_code }),
        false,
    )
    .await
}

/// Start an administrative sign-in and return the challenge it answers with and
/// the session that challenge is answered on.
async fn challenge(emulator: &Emulator, fixture: &Enrolled, case: &str) -> (String, String) {
    let started = ok(
        emulator,
        "AdminInitiateAuth",
        &json!({
            "UserPoolId": &fixture.user_pool_id,
            "ClientId": &fixture.client_id,
            "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await;
    let name = started["ChallengeName"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the sign-in owes a factor, got {started}"))
        .to_string();
    let session = started["Session"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the challenge carries a session, got {started}"))
        .to_string();
    (name, session)
}

/// Answer the `SOFTWARE_TOKEN_MFA` challenge `session` with `user_code`.
async fn answer_challenge(
    emulator: &Emulator,
    fixture: &Enrolled,
    session: &str,
    user_code: &str,
) -> (u16, Value) {
    dispatch(
        emulator,
        "AdminRespondToAuthChallenge",
        &json!({
            "UserPoolId": &fixture.user_pool_id,
            "ClientId": &fixture.client_id,
            "ChallengeName": SOFTWARE_TOKEN_MFA,
            "Session": session,
            "ChallengeResponses": {
                "USERNAME": USERNAME,
                "SOFTWARE_TOKEN_MFA_CODE": user_code,
            },
        }),
        true,
    )
    .await
}

/// What the user `access_token` names reads as to itself: its name, the MFA
/// settings it has activated and the one it prefers.
///
/// The name is what the token a completed challenge issued has to resolve to,
/// and the two MFA members are what a replacement must leave exactly as it found
/// them: the enrolment the user completed once is not re-run by registering
/// another key.
async fn self_read(emulator: &Emulator, access_token: &str) -> (String, Vec<String>, Option<String>) {
    let payload = ok_self_service(
        emulator,
        "GetUser",
        &json!({ "AccessToken": access_token }),
    )
    .await;
    let settings = payload["UserMFASettingList"]
        .as_array()
        .map(|list| {
            list.iter()
                .map(|value| value.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default();
    let preferred = payload
        .get("PreferredMfaSetting")
        .and_then(Value::as_str)
        .map(ToString::to_string);
    (
        payload["Username"].as_str().unwrap_or_default().to_string(),
        settings,
        preferred,
    )
}

/// Activate the software token as the user's preferred factor.
async fn prefer_software_token(emulator: &Emulator, access_token: &str) {
    ok_self_service(
        emulator,
        "SetUserMFAPreference",
        &json!({
            "AccessToken": access_token,
            "SoftwareTokenMfaSettings": { "Enabled": true, "PreferredMfa": true },
        }),
    )
    .await;
}

#[tokio::test]
async fn a_second_association_replaces_the_authenticator_the_first_one_enrolled() {
    let emulator = emulator();
    let fixture = enrolled_fixture(&emulator, "totp-replacement-pool").await;
    let step = current_step(SystemTime::now());

    // The first enrolment: a key, a code from it, and the factor activated for
    // the user — the state a replacement starts from.
    let first = associate(&emulator, &fixture.access_token, "the first setup").await;
    let (status, answered) = verify(
        &emulator,
        &fixture.access_token,
        &one_time_password(&first, step),
    )
    .await;
    assert_eq!(
        (status, answered["Status"].as_str()),
        (200, Some("SUCCESS")),
        "case {:?}: expected a verified authenticator, got {status} with {answered}",
        "the first verification"
    );
    prefer_software_token(&emulator, &fixture.access_token).await;

    // The REPLACEMENT: a fresh key, which is a different one, verified with a
    // code of its own.
    let second = associate(&emulator, &fixture.access_token, "the second setup").await;
    assert_ne!(
        second, first,
        "case {:?}: a second association must mint a key of its own, got the first one again",
        "the replacement key"
    );
    let (status, answered) = verify(
        &emulator,
        &fixture.access_token,
        &one_time_password(&second, step),
    )
    .await;
    assert_eq!(
        (status, answered["Status"].as_str()),
        (200, Some("SUCCESS")),
        "case {:?}: expected the replacement to be verified, got {status} with {answered}",
        "the second verification"
    );

    // The factor is still in service, and it is the REPLACEMENT the challenge is
    // answered against: a code from the key that was replaced authenticates
    // nobody, and one from the new key completes the sign-in.
    let (name, session) = challenge(&emulator, &fixture, "the sign-in after the replacement").await;
    assert_eq!(
        name, SOFTWARE_TOKEN_MFA,
        "case {:?}: expected the software-token challenge, got {name:?}",
        "the sign-in after the replacement"
    );
    let (status, refused) = answer_challenge(
        &emulator,
        &fixture,
        &session,
        &one_time_password(&first, step + 1),
    )
    .await;
    assert_eq!(
        (
            status,
            error_code(&refused).rsplit('#').next().unwrap_or_default(),
            error_message(&refused)
        ),
        (400, "CodeMismatchException", INVALID_CODE),
        "case {:?}: expected the replaced key's code to be refused, got {status} with {refused}",
        "the replaced key's code"
    );
    let (status, signed_in) = answer_challenge(
        &emulator,
        &fixture,
        &session,
        &one_time_password(&second, step + 1),
    )
    .await;
    assert!(
        status == 200
            && signed_in["AuthenticationResult"]["AccessToken"]
                .as_str()
                .is_some_and(|token| !token.is_empty()),
        "case {:?}: expected tokens for the replacement key's code, got {status} with {signed_in}",
        "the replacement key's code"
    );
}

#[tokio::test]
async fn every_retired_authenticator_is_refused_and_only_the_last_one_signs_in() {
    for rounds in REPLACEMENT_ROUNDS {
        let case = format!("{rounds} replacement round(s) after the first enrolment");
        let emulator = emulator();
        let fixture = enrolled_fixture(&emulator, &format!("totp-re-enrolment-{rounds}")).await;
        // The passwords of the rounds come from one step and the ones the
        // sign-ins present from the step after it, which the service accepts as
        // the step either side of the current one: no row waits for a boundary
        // to pass (see the module docs).
        let step = current_step(SystemTime::now());

        // The first enrolment and then `rounds` replacements of it. Every
        // association mints a key of its own, and every verification registers
        // the key the association before it handed out.
        let mut keys: Vec<String> = Vec::new();
        for round in 0..=rounds {
            let secret = associate(&emulator, &fixture.access_token, &case).await;
            assert!(
                !keys.contains(&secret),
                "case {case:?}: association {round} must mint a key of its own, got one this user \
                 was already handed"
            );
            let (status, answered) = verify(
                &emulator,
                &fixture.access_token,
                &one_time_password(&secret, step),
            )
            .await;
            assert_eq!(
                (status, answered["Status"].as_str()),
                (200, Some("SUCCESS")),
                "case {case:?}: verification {round} must register its key, got {status} with \
                 {answered}"
            );
            keys.push(secret);
            // The factor is activated ONCE, by the first enrolment: from there
            // on the user is already enrolled, which is the state a replacement
            // starts from.
            if round == 0 {
                prefer_software_token(&emulator, &fixture.access_token).await;
            }
        }
        let (in_force, retired) = keys
            .split_last()
            .unwrap_or_else(|| panic!("case {case:?}: the rounds registered at least one key"));

        // What the user holds as an MFA configuration is what the first
        // enrolment activated: registering another key neither re-enrols the
        // user nor drops the preference it expressed.
        let held = self_read(&emulator, &fixture.access_token).await;
        assert_eq!(
            held,
            (
                USERNAME.to_string(),
                vec![SOFTWARE_TOKEN_MFA.to_string()],
                Some(SOFTWARE_TOKEN_MFA.to_string())
            ),
            "case {case:?}: the replacements must leave the activated factor and the preference \
             as they were, got {held:?}"
        );

        // Every key the replacements retired authenticates nobody: each one is
        // presented to a sign-in of its own, exactly as a client that still
        // holds the old authenticator app would present it.
        for (round, key) in retired.iter().enumerate() {
            let (name, session) = challenge(&emulator, &fixture, &case).await;
            assert_eq!(
                name, SOFTWARE_TOKEN_MFA,
                "case {case:?}: the enrolled factor must be challenged, got {name:?}"
            );
            let (status, refused) =
                answer_challenge(&emulator, &fixture, &session, &one_time_password(key, step + 1))
                    .await;
            assert_eq!(
                (
                    status,
                    error_code(&refused).rsplit('#').next().unwrap_or_default(),
                    error_message(&refused)
                ),
                (400, "CodeMismatchException", INVALID_CODE),
                "case {case:?}: the key of round {round} is retired and must be refused, got \
                 {status} with {refused}"
            );
            assert!(
                refused.get("AuthenticationResult").is_none(),
                "case {case:?}: the refusal of round {round}'s key issues no tokens, got {refused}"
            );
        }

        // The key the LAST verification put in force completes a sign-in of its
        // own, and the tokens it issues are the signed-in user's.
        let (name, session) = challenge(&emulator, &fixture, &case).await;
        assert_eq!(
            name, SOFTWARE_TOKEN_MFA,
            "case {case:?}: the enrolled factor must be challenged, got {name:?}"
        );
        let (status, signed_in) = answer_challenge(
            &emulator,
            &fixture,
            &session,
            &one_time_password(in_force, step + 1),
        )
        .await;
        let issued = signed_in["AuthenticationResult"]["AccessToken"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            status == 200 && !issued.is_empty(),
            "case {case:?}: the key in force must complete the sign-in, got {status} with \
             {signed_in}"
        );
        let (name, settings, preferred) = self_read(&emulator, &issued).await;
        assert_eq!(
            (name.as_str(), settings.as_slice(), preferred.as_deref()),
            (
                USERNAME,
                [SOFTWARE_TOKEN_MFA.to_string()].as_slice(),
                Some(SOFTWARE_TOKEN_MFA)
            ),
            "case {case:?}: the issued token must resolve the enrolled user, got {name:?} with \
             {settings:?} and {preferred:?}"
        );
    }
}
