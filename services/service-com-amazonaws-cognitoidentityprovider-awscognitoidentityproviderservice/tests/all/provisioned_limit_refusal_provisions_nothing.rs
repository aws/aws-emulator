// SPDX-License-Identifier: CC0-1.0

//! What a REFUSED `UpdateProvisionedLimit` leaves behind, driven through the
//! router exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: `UpdateProvisionedLimit` "sets the provisioned limit for
//! a specific API category. The value must be between the default limit and your
//! account-level maximum limit in Service Quotas" (this service's model), so a
//! request that is REFUSED sets nothing — it provisions no rate for the limit,
//! just as it stores none. What the no-adjustment refusal is decided against is
//! the rate the ACCOUNT has PROVISIONED for the limit, so on a limit whose only
//! earlier requests were refused the account still holds no rate: the first
//! request for a rate inside the range — the rate a read publishes as
//! `ProvisionedLimitValue`, "the rate that Amazon Cognito currently enforces for
//! your account" (`LimitType` in the same model), among them — is that limit's
//! initial provisioning and is accepted with the whole limit at that rate. Only
//! after it does repeating that rate adjust nothing, and the quota refusal — a
//! rate above the account's Service Quotas ceiling,
//! `ServiceQuotaExceededException` — is reachable behind it and leaves the rate
//! in force untouched.
//!
//! What this suite adds to the ones beside it is the state a REFUSAL leaves: a
//! read cannot tell a limit the account has provisioned at the rate its category
//! includes from one the account has provisioned nothing on, because both
//! publish that same rate, so the only way to observe that a refused request
//! fabricated no provisioning is to ask for the published rate afterwards and
//! see it accepted. Every row here puts one or two refused requests BEFORE the
//! apply; the control row puts none, which is what keeps the rule from being
//! satisfied by accepting everything.
//!
//! The rows span what the rule generalises over: the limit (every API category
//! this account holds, whose included rates differ), which bound the refused
//! request missed and how far past it it reached, how many refusals precede the
//! apply, and the width of the account's range (its own, where the included rate
//! is the only rate it holds, and one a granted Service Quotas increase opened).
//!
//! The harness — the router that holds the account's quota state, the two calls,
//! the rendering of a limit and the granted Service Quotas increase — is the one
//! `provisioned_limit_reapply.rs` already builds for these operations, and the
//! refusal sentences are the ones `provisioned_limits.rs` words, both reached
//! through the test crate root rather than copied.

use serde_json::Value;
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;
use smithy_server_runtime::MultiServiceRouter;

use super::log_delivery_configuration::{error_code, error_message};
use super::provisioned_limit_reapply::{
    assert_refused_as_no_op, granted_increase, provision, rate_in_force, read_back, rendered,
    router_and_engine, unprovisioned, FAR_PAST_ANY_CEILING, GRANTED_INCREASE,
};
use super::provisioned_limits::{above_ceiling_message, below_included_message};

/// One refused request a row makes before it provisions the limit: the rate it
/// asks for, and the refusal the rule says that rate gets.
struct RefusedFirst {
    requested: i32,
    code: &'static str,
    message: String,
}

/// The refusal a rate ABOVE the account's ceiling gets: it needs a quota
/// increase first.
fn past_the_ceiling(requested: i32, ceiling: i32) -> RefusedFirst {
    RefusedFirst {
        requested,
        code: "ServiceQuotaExceededException",
        message: above_ceiling_message(i64::from(requested), i64::from(ceiling)),
    }
}

/// The refusal a rate BELOW the rate the limit includes gets: it is under the
/// floor of the range, so the value the request carried is the bad parameter.
fn under_the_included_rate(requested: i32, included: i32) -> RefusedFirst {
    RefusedFirst {
        requested,
        code: "InvalidParameterException",
        message: below_included_message(i64::from(requested), i64::from(included)),
    }
}

/// Assert that each of `refused` is refused as the rule says, and that the limit
/// still publishes `published` after every one of them.
async fn assert_each_refused(
    router: &MultiServiceRouter,
    case: &str,
    category: &cognito_idp::state::ApiCategory,
    refused: &[RefusedFirst],
    published: &Value,
) {
    for attempt in refused {
        let case = format!("{case} (the refused request for {})", attempt.requested);
        let (status, payload) = provision(router, category.name, attempt.requested).await;
        assert_eq!(
            (
                status,
                error_code(&payload),
                error_message(&payload).to_string()
            ),
            (400, attempt.code, attempt.message.clone()),
            "case {case:?}: expected a 400 {} {:?}, got {status} with {payload}",
            attempt.code,
            attempt.message
        );
        let after = read_back(router, &case, category.name).await;
        assert_eq!(
            &after, published,
            "case {case:?}: a refused request must leave the limit publishing {published}, got \
             {after}"
        );
    }
}

/// The whole invariant for one freshly mounted account: the refused requests of
/// `refused` provision nothing, so the rate the read publishes is still provisioned
/// by the first request for it, repeating it is then refused as no adjustment, and
/// the quota refusal behind it leaves the rate in force alone.
async fn assert_refusals_provision_nothing(
    router: &MultiServiceRouter,
    case: &str,
    category: &cognito_idp::state::ApiCategory,
    ceiling: i32,
    refused: &[RefusedFirst],
) {
    // The limit as a client finds it: the account has provisioned nothing, so
    // the rate it publishes in force is the rate the category includes.
    let published = read_back(router, case, category.name).await;
    assert_eq!(
        published,
        unprovisioned(category),
        "case {case:?}: a limit no adjustment has moved publishes the rate the category \
         includes, got {published}"
    );
    let current = rate_in_force(case, &published);

    assert_each_refused(router, case, category, refused, &published).await;

    // The apply a reconciler makes: ask for exactly the rate the read published.
    // The refusals above provisioned nothing, so this is still the account's
    // FIRST adjustment of the limit and provisions that rate.
    let (status, answered) = provision(router, category.name, current).await;
    assert_eq!(
        (status, answered.get("Limit")),
        (200, Some(&rendered(category, current))),
        "case {case:?}: the first request for the rate the read published must provision it and \
         answer the whole limit at it, got {status} with {answered}"
    );
    let after = read_back(router, &format!("{case} (after the apply)"), category.name).await;
    assert_eq!(
        after, published,
        "case {case:?}: provisioning the published rate must leave the limit publishing it, got \
         {after}"
    );

    // And only now does the account hold that rate, so asking for it again
    // adjusts nothing.
    assert_refused_as_no_op(
        router,
        &format!("{case} (the rate the account now holds, asked for again)"),
        category,
        current,
        &published,
    )
    .await;

    // What the accepted apply makes reachable: a rate past the account's
    // ceiling is the quota refusal, and it leaves the rate in force alone.
    let (status, payload) = provision(router, category.name, FAR_PAST_ANY_CEILING).await;
    assert_eq!(
        (
            status,
            error_code(&payload),
            error_message(&payload).to_string()
        ),
        (
            400,
            "ServiceQuotaExceededException",
            above_ceiling_message(i64::from(FAR_PAST_ANY_CEILING), i64::from(ceiling))
        ),
        "case {case:?}: a rate past the account's ceiling needs a quota increase, got {status} \
         with {payload}"
    );
    let unchanged = read_back(
        router,
        &format!("{case} (after the quota refusal)"),
        category.name,
    )
    .await;
    assert_eq!(
        unchanged, published,
        "case {case:?}: the quota refusal must leave the rate in force at {current}, got \
         {unchanged}"
    );
}

#[tokio::test]
async fn a_refused_request_provisions_nothing_so_the_published_rate_is_still_accepted() {
    // The account's own range, where no increase has been granted: the ceiling
    // is the rate the limit includes, so that rate is the only one the range
    // holds and every rate above or below it is refused. The rows differ along
    // which bound the refused requests miss, how far past it they reach, and how
    // many of them precede the apply; the first row has none, so the apply is
    // asserted accepted with and without a refusal before it.
    for category in cognito_idp::state::API_CATEGORIES {
        let included = category.free_rate;
        // With no increase recorded, the account's ceiling for the limit is the
        // rate the category includes.
        let ceiling = included;
        let rows: Vec<(&str, Vec<RefusedFirst>)> = vec![
            ("no earlier request at all", vec![]),
            (
                "one step past the ceiling, refused",
                vec![past_the_ceiling(ceiling + 1, ceiling)],
            ),
            (
                "a rate no account's quota reaches, refused",
                vec![past_the_ceiling(FAR_PAST_ANY_CEILING, ceiling)],
            ),
            (
                "one step under the included rate, refused",
                vec![under_the_included_rate(included - 1, included)],
            ),
            (
                "no rate at all, refused",
                vec![under_the_included_rate(0, included)],
            ),
            (
                "both bounds missed in turn, refused twice",
                vec![
                    under_the_included_rate(0, included),
                    past_the_ceiling(FAR_PAST_ANY_CEILING, ceiling),
                ],
            ),
        ];

        for (position, refused) in rows {
            // One account per row, so the apply really is this account's first
            // accepted request for the limit.
            let (router, _engine) = router_and_engine();
            let case = format!("{} with {position} (ceiling {ceiling})", category.name);
            assert_refusals_provision_nothing(&router, &case, category, ceiling, &refused).await;
        }
    }
}

#[tokio::test]
async fn a_granted_increase_does_not_change_what_a_refused_request_leaves_behind() {
    // The same invariant on a range a granted Service Quotas increase opened,
    // where the refused rates sit past the RAISED ceiling and below the included
    // rate: the apply of the published rate is still the account's first
    // adjustment, so it is accepted whatever headroom the account has.
    for category in cognito_idp::state::API_CATEGORIES {
        let included = category.free_rate;
        let ceiling = included + GRANTED_INCREASE;
        let rows: Vec<(&str, Vec<RefusedFirst>)> = vec![
            (
                "one step past the raised ceiling, refused",
                vec![past_the_ceiling(ceiling + 1, ceiling)],
            ),
            (
                "a rate no account's quota reaches, refused",
                vec![past_the_ceiling(FAR_PAST_ANY_CEILING, ceiling)],
            ),
            (
                "the raised ceiling missed and then the floor, refused twice",
                vec![
                    past_the_ceiling(ceiling + 1, ceiling),
                    under_the_included_rate(included - 1, included),
                ],
            ),
        ];

        for (position, refused) in rows {
            let (router, engine) = router_and_engine();
            let granted = granted_increase(&engine, category, ceiling);
            assert_eq!(
                granted, ceiling,
                "case {:?}: the granted increase must be the ceiling in force, got {granted}",
                category.name
            );
            let case = format!("{} with {position} (ceiling {ceiling})", category.name);
            assert_refusals_provision_nothing(&router, &case, category, ceiling, &refused).await;
        }
    }
}
