// SPDX-License-Identifier: CC0-1.0

//! How the NO-OP refusal of `UpdateProvisionedLimit` reaches the caller over the
//! wire — the whole error envelope, not just the body — driven through the router
//! exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.UpdateProvisionedLimit`).
//!
//! The rule under test: `UpdateProvisionedLimit` "sets the provisioned limit for
//! a specific API category" (this service's model,
//! `smithy_query(query="operation",operation="UpdateProvisionedLimit")`), so a
//! request that asks for the rate the account has ALREADY PROVISIONED for the
//! identified limit sets nothing and is refused as a bad parameter: HTTP 400,
//! `InvalidParameterException` in the body's `__type` AND in the
//! `x-amzn-errortype` response header an AWS SDK resolves the exception type from
//! (as the shape's simple name followed by a colon), carrying the one sentence
//! that states the relation and interpolates no category, no rate and no bound —
//! and the limit stands where it stood. Each of the other two answers the same
//! operation gives names its OWN class in both places: an accepted adjustment
//! names no error shape at all, a rate past the account's Service Quotas ceiling
//! names `ServiceQuotaExceededException`, and a rate under the rate the limit
//! includes names `InvalidParameterException` with its own sentence — so the
//! three answers stay distinguishable rather than collapsing into one.
//!
//! The rows span what the rule generalises over, so no row is the rule: every API
//! category this account holds (whose included rates differ), and every position
//! of the account's range the re-applied rate can sit at (the floor, which is the
//! rate the limit includes, one step above it, the midpoint and the account's
//! ceiling). Each row brings the limit to that rate over the wire first — so the
//! standing the refusal is measured against is one this API really produced,
//! the floor among them, because a limit no adjustment has moved has no
//! provisioned rate at all and the first request for the rate it stands at
//! provisions it — and only then sends it.
//!
//! The harness is the one the sibling suites already build for these operations,
//! reached through the test crate root rather than copied: the router that holds
//! the account's quota state and the rendering of a limit from
//! `provisioned_limit_reapply.rs`, the call that reports the `x-amzn-errortype`
//! header from `error_wire.rs`, and the refusal sentences from
//! `provisioned_limits.rs`.

use serde_json::{json, Value};
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;
use smithy_server_runtime::MultiServiceRouter;

use super::error_wire::{call as call_reporting_errortype, error_code, Answered, ERRORTYPE, REFUSED};
use super::log_delivery_configuration::error_message;
use super::provisioned_limit_reapply::{
    definition, granted_increase, read_back, rendered, router_and_engine, GRANTED_INCREASE,
};
use super::provisioned_limits::{
    above_ceiling_message, below_included_message, SAME_AS_PROVISIONED_MESSAGE,
};

/// Ask for `requested` requests per second on `category`'s limit, reporting the
/// status, the `x-amzn-errortype` header and the body.
async fn update(router: &MultiServiceRouter, category: &str, requested: i32) -> Answered {
    call_reporting_errortype(
        router,
        "UpdateProvisionedLimit",
        &json!({
            "LimitDefinition": definition(category),
            "RequestedLimitValue": requested,
        }),
    )
    .await
}

/// How the `x-amzn-errortype` header names the error class `class`: the shape's
/// simple name followed by a colon, which is the form every refusal of this
/// service carries it in (`error_wire.rs`).
fn errortype_of(class: &str) -> String {
    format!("{class}:")
}

/// Assert that `answered` is a refusal of the caller naming `class` in the
/// body's `__type`, in the `x-amzn-errortype` header, and carrying `message`.
fn assert_refusal_envelope(case: &str, answered: &Answered, class: &str, message: &str) {
    assert_eq!(
        answered.status, REFUSED,
        "case {case:?}: expected HTTP {REFUSED}, got {} with {}",
        answered.status, answered.payload
    );
    assert_eq!(
        error_code(&answered.payload),
        class,
        "case {case:?}: expected the body to name {class}, got {}",
        answered.payload
    );
    assert_eq!(
        error_message(&answered.payload),
        message,
        "case {case:?}: expected the message {message:?}, got {}",
        answered.payload
    );
    let expected = errortype_of(class);
    assert_eq!(
        answered.errortype.as_deref(),
        Some(expected.as_str()),
        "case {case:?}: expected {ERRORTYPE} {expected:?}, got {:?}",
        answered.errortype
    );
}

/// Assert that `answered` accepted the adjustment: the limit at `requested`, and
/// no error shape named anywhere.
fn assert_accepted(
    case: &str,
    answered: &Answered,
    category: &cognito_idp::state::ApiCategory,
    requested: i32,
) {
    assert_eq!(
        answered.status, 200,
        "case {case:?}: an adjustment inside the account's range is stored, got {} with {}",
        answered.status, answered.payload
    );
    let expected = rendered(category, requested);
    assert_eq!(
        answered.payload.get("Limit"),
        Some(&expected),
        "case {case:?}: expected the stored limit {expected}, got {}",
        answered.payload
    );
    assert_eq!(
        answered.errortype, None,
        "case {case:?}: a served call names no error shape, got {:?}",
        answered.errortype
    );
}

/// The positions of the account's range for a limit whose included rate is
/// `included` and whose ceiling is `ceiling`, each named by the position it
/// occupies.
fn positions(included: i32, ceiling: i32) -> Vec<(&'static str, i32)> {
    vec![
        ("the floor of the range (the included rate)", included),
        ("one step above the floor", included + 1),
        ("the midpoint of the range", (included + ceiling) / 2),
        ("the account's ceiling", ceiling),
    ]
}

#[tokio::test]
async fn asking_for_the_rate_in_force_names_invalid_parameter_in_the_body_and_the_header() {
    for category in cognito_idp::state::API_CATEGORIES {
        // A granted Service Quotas increase — the only thing that moves this
        // ceiling — opens the account's range, so positions strictly inside it
        // exist for every limit.
        let ceiling = category.free_rate + GRANTED_INCREASE;

        for (position, requested) in positions(category.free_rate, ceiling) {
            let (router, engine) = router_and_engine();
            let granted = granted_increase(&engine, category, ceiling);
            assert_eq!(
                granted, ceiling,
                "case {:?}: the granted increase must be the ceiling in force, got {granted}",
                category.name
            );
            let case = format!(
                "{} provisioned at {requested} ({position}, ceiling {ceiling})",
                category.name
            );

            // The write that brings the limit to the rate the refusal below is
            // measured against, so that standing is one this API itself
            // produced. The floor of the range needs one too: a limit no
            // adjustment has moved holds no rate of the account's, so the first
            // request for the rate it includes provisions it.
            let answered = update(&router, category.name, requested).await;
            assert_accepted(
                &format!("{case} (the write that provisions it)"),
                &answered,
                category,
                requested,
            );

            // The rule: sending the rate the account holds adjusts nothing and
            // is refused, with the class named in the body and in the header
            // alike.
            let answered = update(&router, category.name, requested).await;
            assert_refusal_envelope(
                &format!("{case} (asked for the rate the account holds)"),
                &answered,
                "InvalidParameterException",
                SAME_AS_PROVISIONED_MESSAGE,
            );

            // And the refusal stored nothing, so the limit stands where it
            // stood.
            let in_force = rendered(category, requested);
            let reported = read_back(&router, &case, category.name).await;
            assert_eq!(
                reported, in_force,
                "case {case:?}: expected the limit to stand at {in_force}, got {reported}"
            );
        }
    }
}

#[tokio::test]
async fn the_other_answers_of_the_operation_name_their_own_class_in_both_places() {
    // The control for the rule above: the three answers this operation gives are
    // told apart by their envelopes, so the no-op refusal is about the value
    // repeating the rate in force rather than about the operation refusing
    // or accepting everything. The rows run over every limit this account holds.
    for category in cognito_idp::state::API_CATEGORIES {
        let (router, engine) = router_and_engine();
        let ceiling = granted_increase(&engine, category, category.free_rate + GRANTED_INCREASE);
        let in_force = category.free_rate + 1;
        let case = format!("{} provisioned at {in_force}", category.name);

        let answered = update(&router, category.name, in_force).await;
        assert_accepted(&case, &answered, category, in_force);

        // An adjustment to a rate the account does not hold is accepted and
        // names no error shape, however many times the limit has been written.
        let raised = (category.free_rate + ceiling) / 2;
        let answered = update(&router, category.name, raised).await;
        assert_accepted(
            &format!("{case}, adjusted to {raised}"),
            &answered,
            category,
            raised,
        );
        let standing = rendered(category, raised);

        // A rate past the account's ceiling needs a quota increase, which is a
        // different class in both places.
        let rows = [
            ("the first rate past the ceiling", ceiling + 1),
            // A rate no account's quota reaches, as a client asking for an
            // absurd rate sends it.
            ("a rate far past the ceiling", 2_000_000_000),
        ];
        for (position, requested) in rows {
            let answered = update(&router, category.name, requested).await;
            assert_refusal_envelope(
                &format!("{case}, asked for {requested} ({position}, ceiling {ceiling})"),
                &answered,
                "ServiceQuotaExceededException",
                &above_ceiling_message(i64::from(requested), i64::from(ceiling)),
            );
        }

        // A rate under the rate the limit includes is a bad parameter like the
        // no-op is, but it carries its OWN sentence: the no-op sentence is not
        // the wording of every bad parameter this operation refuses.
        let below = category.free_rate - 1;
        let answered = update(&router, category.name, below).await;
        assert_refusal_envelope(
            &format!("{case}, asked for {below} (one step below the included rate)"),
            &answered,
            "InvalidParameterException",
            &below_included_message(i64::from(below), i64::from(category.free_rate)),
        );

        // None of the refusals stored anything, so the limit still reports the
        // rate the last accepted adjustment put in force — and re-sending THAT
        // rate is the one the no-op refusal answers.
        let reported = read_back(&router, &case, category.name).await;
        assert_eq!(
            reported, standing,
            "case {case:?}: expected the limit to stand at {standing}, got {reported}"
        );
        let answered = update(&router, category.name, raised).await;
        assert_refusal_envelope(
            &format!("{case}, {raised} re-applied after the refusals"),
            &answered,
            "InvalidParameterException",
            SAME_AS_PROVISIONED_MESSAGE,
        );
    }
}

#[tokio::test]
async fn an_unknown_category_is_refused_on_the_definition_rather_than_as_a_no_op() {
    // The limits this service publishes are the same for every account, so a
    // definition naming a category none of them is is a bad PARAMETER — and it
    // is refused on the definition it carried, not with the no-op sentence,
    // whatever rate it asks for.
    let (router, _engine) = router_and_engine();
    // A category value this account holds no limit of: the catalogue of the ones
    // it does hold is `cognito_idp::state::API_CATEGORIES`.
    let unknown = "UserTelepathy";
    assert!(
        !cognito_idp::state::API_CATEGORIES
            .iter()
            .any(|category| category.name == unknown),
        "case {unknown:?}: the row needs a category this account holds no limit of"
    );

    for requested in [0, 1, 50, 2_000_000_000] {
        let answered = update(&router, unknown, requested).await;
        let case = format!("{unknown} asked for {requested}");
        assert_eq!(
            answered.status, REFUSED,
            "case {case:?}: expected HTTP {REFUSED}, got {} with {}",
            answered.status, answered.payload
        );
        assert_eq!(
            error_code(&answered.payload),
            "InvalidParameterException",
            "case {case:?}: expected the body to name InvalidParameterException, got {}",
            answered.payload
        );
        assert_eq!(
            answered.errortype.as_deref(),
            Some(errortype_of("InvalidParameterException").as_str()),
            "case {case:?}: expected {ERRORTYPE} to name InvalidParameterException, got {:?}",
            answered.errortype
        );
        let message = error_message(&answered.payload);
        assert_ne!(
            message, SAME_AS_PROVISIONED_MESSAGE,
            "case {case:?}: a definition that identifies no limit is not refused as a \
             request that adjusts nothing, got {message:?}"
        );
        assert!(
            message.contains(unknown),
            "case {case:?}: the refusal must name the value the caller has to change, got \
             {message:?}"
        );
    }

    // The control: the refusals above left no limit of this account provisioned,
    // so every published limit still reports the rate it includes.
    for category in cognito_idp::state::API_CATEGORIES {
        let expected: Value = rendered(category, category.free_rate);
        let reported = read_back(&router, "after an unknown category", category.name).await;
        assert_eq!(
            reported, expected,
            "case {:?}: a refused update must store nothing, got {reported}",
            category.name
        );
    }
}
