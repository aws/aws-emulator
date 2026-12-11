// SPDX-License-Identifier: CC0-1.0

//! The INITIAL provisioning of an account-level API rate limit — the first
//! adjustment of a limit no adjustment has moved — driven through the router
//! exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: `UpdateProvisionedLimit` "sets the provisioned limit for
//! a specific API category. The value must be between the default limit and your
//! account-level maximum limit in Service Quotas" (this service's model), so
//! what the no-adjustment refusal is decided against is a rate the ACCOUNT has
//! PROVISIONED for the limit, not the rate the limit happens to be enforced at:
//! a limit no adjustment has moved stands at the rate its category includes
//! because that is the rate Amazon Cognito enforces until the account provisions
//! more — `LimitType.FreeLimitValue` is "the default (free) limit value … the
//! rate included at no additional cost" (the same model) — so every rate inside
//! the range, the included rate the read publishes among them, is an adjustment:
//! the first request for one PROVISIONS it, answers the whole limit at that rate
//! and is published by the next read, and only a request repeating the rate the
//! account then holds adjusts nothing and is refused `InvalidParameterException`.
//! After that first apply the limit stands at the rate the read published, so
//! the quota refusal — a rate above the account's Service Quotas ceiling,
//! `ServiceQuotaExceededException` — is reachable behind it and leaves the rate
//! in force untouched.
//!
//! What this suite adds to the ones beside it is the FIRST request of an
//! account, on a limit nothing has written: the rows span what the rule
//! generalises over — the limit (every API category this account holds, whose
//! included rates differ), where the first rate asked for sits in the account's
//! range (its floor, the rate the limit includes, one step above it, the
//! midpoint and the account's ceiling), the width of that range (the account's
//! own, where the included rate is the only rate it holds, and one a granted
//! Service Quotas increase opened), and how far past the ceiling the refused
//! rate reaches. Every expectation is the rule's, read off neither the service's
//! catalogue nor any state of the emulator: the first in-range request of an
//! account is stored for every limit, and nothing in these rows is conditional.
//!
//! The harness — the router that holds the account's quota state, the two calls,
//! the rendering of a limit and the granted Service Quotas increase — is the one
//! `provisioned_limit_reapply.rs` already builds for these operations, and the
//! refusal sentences are the ones `provisioned_limits.rs` words, both reached
//! through the test crate root rather than copied.

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

use super::log_delivery_configuration::{error_code, error_message};
use super::provisioned_limit_reapply::{
    assert_refused_as_no_op, granted_increase, provision, rate_in_force, read_back, rendered,
    router_and_engine, unprovisioned, FAR_PAST_ANY_CEILING, GRANTED_INCREASE,
};
use super::provisioned_limits::above_ceiling_message;

#[tokio::test]
async fn the_rate_a_read_publishes_is_provisioned_by_the_first_request_for_it() {
    // The apply a client makes when it provisions a category for the first
    // time: read the limit and ask for the rate the read published. Nothing has
    // provisioned that rate, so the request PROVISIONS it, answers the whole
    // limit at it and is published by the next read; the account now holds it,
    // so asking again is refused and the limit stands where the read found it.
    // One account per row, each freshly mounted, so the request really is this
    // account's first for the limit.
    for category in cognito_idp::state::API_CATEGORIES {
        let (router, _engine) = router_and_engine();
        let case = format!("{} provisioned for the first time", category.name);

        let published = read_back(&router, &case, category.name).await;
        assert_eq!(
            published,
            unprovisioned(category),
            "case {case:?}: a limit no adjustment has moved publishes the rate the category \
             includes, got {published}"
        );
        let current = rate_in_force(&case, &published);

        let (status, answered) = provision(&router, category.name, current).await;
        assert_eq!(
            (status, answered.get("Limit")),
            (200, Some(&rendered(category, current))),
            "case {case:?}: the first request for the rate the read published must provision it \
             and answer the whole limit at it, got {status} with {answered}"
        );

        // The rate is in force and the whole limit reads back at it.
        let in_force = read_back(&router, &format!("{case} (after the apply)"), category.name).await;
        assert_eq!(
            in_force, published,
            "case {case:?}: the limit must stand at the rate the read published, got {in_force}"
        );
        assert_refused_as_no_op(
            &router,
            &format!("{case} (the rate the account now holds, asked for again)"),
            category,
            current,
            &published,
        )
        .await;
    }
}

#[tokio::test]
async fn the_quota_refusal_is_reachable_after_the_first_apply_and_leaves_the_rate_in_force() {
    // What the apply above makes reachable: with the rate the read published
    // applied, a rate above the account's Service Quotas ceiling is the quota
    // refusal — and it stores nothing, so the rate in force is still the one
    // the apply left. The rows differ along how far past the ceiling the
    // request reaches, and the ceiling is the account's own (no increase
    // granted), which is where a client reconciling a category starts.
    for category in cognito_idp::state::API_CATEGORIES {
        let (router, _engine) = router_and_engine();
        let case = format!("{} after its first apply", category.name);
        let ceiling = category.free_rate;

        let published = read_back(&router, &case, category.name).await;
        let current = rate_in_force(&case, &published);
        let (status, answered) = provision(&router, category.name, current).await;
        assert_eq!(
            (status, answered.get("Limit")),
            (200, Some(&rendered(category, current))),
            "case {case:?}: the apply of the published rate must be served, got {status} \
             with {answered}"
        );

        for (reach, requested) in [
            ("the first rate past the ceiling", ceiling + 1),
            ("ten times the ceiling", ceiling * 10),
            ("a rate no account's quota reaches", FAR_PAST_ANY_CEILING),
        ] {
            let case = format!("{case}, asked for {requested} ({reach}, ceiling {ceiling})");
            let (status, payload) = provision(&router, category.name, requested).await;
            assert_eq!(
                (
                    status,
                    error_code(&payload),
                    error_message(&payload).to_string()
                ),
                (
                    400,
                    "ServiceQuotaExceededException",
                    above_ceiling_message(i64::from(requested), i64::from(ceiling))
                ),
                "case {case:?}: a rate past the account's ceiling needs a quota increase, got \
                 {status} with {payload}"
            );
            let unchanged = read_back(&router, &case, category.name).await;
            assert_eq!(
                unchanged, published,
                "case {case:?}: the refusal must leave the rate in force at {current}, got \
                 {unchanged}"
            );
        }
    }
}

#[tokio::test]
async fn the_first_rate_a_limit_is_provisioned_at_is_stored_wherever_in_the_range_it_sits() {
    // The same rule over every position the first request can ask for: each
    // position inside the account's range is stored by that first request,
    // answered as the whole limit, read back, and refused when it is repeated.
    // The rows vary the width of the range as well — the account's own, where
    // the included rate is the only rate the range holds, and one a granted
    // Service Quotas increase opened.
    for increase in [0, GRANTED_INCREASE] {
        for category in cognito_idp::state::API_CATEGORIES {
            let ceiling = category.free_rate + increase;
            let mut rows = vec![(
                "the floor of the range (the included rate)",
                category.free_rate,
            )];
            if increase > 0 {
                rows.push(("one step above the floor", category.free_rate + 1));
                rows.push((
                    "the midpoint of the range",
                    (category.free_rate + ceiling) / 2,
                ));
                rows.push(("the account's ceiling", ceiling));
            }

            for (position, requested) in rows {
                // One account per row, so every row's request is a first one.
                let (router, engine) = router_and_engine();
                if increase > 0 {
                    let granted = granted_increase(&engine, category, ceiling);
                    assert_eq!(
                        granted, ceiling,
                        "case {:?}: the granted increase must be the ceiling in force, got \
                         {granted}",
                        category.name
                    );
                }
                let case = format!(
                    "{} first provisioned at {requested} ({position}, ceiling {ceiling})",
                    category.name
                );

                let stored = rendered(category, requested);
                let (status, answered) = provision(&router, category.name, requested).await;
                assert_eq!(
                    (status, answered.get("Limit")),
                    (200, Some(&stored)),
                    "case {case:?}: the first request for a rate inside the account's range \
                     must provision it, got {status} with {answered}"
                );
                let reported = read_back(&router, &case, category.name).await;
                assert_eq!(
                    reported, stored,
                    "case {case:?}: the read must render the provisioned limit, got {reported}"
                );

                // And now the account holds that rate, so asking for it again
                // adjusts nothing.
                assert_refused_as_no_op(
                    &router,
                    &format!("{case}, asked for again"),
                    category,
                    requested,
                    &stored,
                )
                .await;
            }
        }
    }
}
