// SPDX-License-Identifier: CC0-1.0

//! WHAT the no-op refusal of `UpdateProvisionedLimit` is decided against, driven
//! through the router exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: `UpdateProvisionedLimit` "sets the provisioned limit for
//! a specific API category" (this service's model), so a request whose
//! `RequestedLimitValue` equals the rate the account has PROVISIONED for the
//! same `LimitDefinition` — the rate `GetProvisionedLimit` then publishes as the
//! limit's `ProvisionedLimitValue`, "the rate that Amazon Cognito currently
//! enforces for your account" (`LimitType` in the same model) — sets nothing and
//! is refused `InvalidParameterException` with the one sentence that states that
//! relation, leaving the published rate in force. The comparison is made against
//! the rate the ACCOUNT holds and nothing else: a limit no adjustment has moved
//! publishes a rate the account has provisioned nothing at, so the request for
//! that rate provisions it, and from then on the published rate is the rate
//! every further request for it is refused on — whatever rate an adjustment
//! moves the limit to next.
//!
//! What this suite adds to the ones beside it is that the refusal FOLLOWS the
//! published value: every row reads the limit over the wire and sends that very
//! value back rather than naming an integer of its own, so a gate decided on a
//! rate the service does not publish, or one that keeps refusing a rate an
//! adjustment has since moved, answers these rows differently.
//!
//! The rows span what the rule generalises over: the limit (every API category
//! this account holds, whose published rates differ), where the published rate
//! came from (the account's first adjustment, at the rate the category includes,
//! and each of three rates a later adjustment put in force), and how many times
//! the published value is sent back. The control, which keeps the rule from
//! being satisfied by refusing everything, is in every row: a rate inside the
//! account's range the account has not provisioned is accepted, and is then the
//! value the next refusal is decided against.
//!
//! The harness — the router that holds the account's quota state, the two calls,
//! the rendering of a limit and the granted Service Quotas increase — is the one
//! `provisioned_limit_reapply.rs` already builds for these operations, and the
//! refusal sentence is the one `provisioned_limits.rs` words, both reached
//! through the test crate root rather than copied.

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

use super::provisioned_limit_reapply::{
    assert_refused_as_no_op, assert_stored, granted_increase, provisioned_at_its_included_rate,
    rate_in_force, read_back, rendered, router_and_engine, unprovisioned, GRANTED_INCREASE,
};

/// How many times the published value is sent back: more than once, so the
/// refusal is asserted beyond the first attempt — none of which writes anything,
/// so the state the next attempt is decided against is the same one.
const ATTEMPTS: usize = 3;

#[tokio::test]
async fn the_published_rate_is_refused_once_the_account_has_provisioned_it() {
    // The flow of a reconciler, a console apply or an IaC convergence loop that
    // has made no call of its own yet: read the limit, then ask for exactly the
    // rate the read published. The account has provisioned nothing, so that
    // request PROVISIONS the published rate rather than repeating it — and from
    // then on every request for that rate is refused, as often as it is sent,
    // with the limit publishing exactly what it published before. One account
    // per row, each freshly mounted.
    for category in cognito_idp::state::API_CATEGORIES {
        let (router, _engine) = router_and_engine();
        let case = format!("{} on an account no write has touched", category.name);

        let published = read_back(&router, &case, category.name).await;
        assert_eq!(
            published,
            unprovisioned(category),
            "case {case:?}: a limit nothing has adjusted publishes the rate the category \
             includes, got {published}"
        );
        let in_force = rate_in_force(&case, &published);

        // The first request for the published rate is the adjustment that
        // provisions it, and it leaves the limit publishing that same rate.
        provisioned_at_its_included_rate(&router, &case, category).await;
        let after = read_back(&router, &format!("{case} (after the apply)"), category.name).await;
        assert_eq!(
            after, published,
            "case {case:?}: provisioning the published rate must leave the limit publishing it, \
             got {after}"
        );

        for attempt in 1..=ATTEMPTS {
            assert_refused_as_no_op(
                &router,
                &format!("{case} (attempt {attempt} of {ATTEMPTS})"),
                category,
                in_force,
                &published,
            )
            .await;
        }
    }
}

#[tokio::test]
async fn the_gate_follows_the_published_rate_as_adjustments_move_it() {
    // The same rule measured against every rate the published value can take:
    // each step reads the limit, is refused the rate the read published, and
    // then moves the limit to the next rate — which the step after it is refused
    // on instead. The rate a step moves the limit to is the control: it is
    // inside the account's range and the limit does not stand there, so it is
    // accepted with the whole limit at that rate, which is what keeps the
    // refusal above about the published value rather than about every write.
    for category in cognito_idp::state::API_CATEGORIES {
        let (router, engine) = router_and_engine();
        // A granted Service Quotas increase is the only thing that opens room
        // above the rate the category includes, so it is what gives these rows
        // a rate to move the limit to.
        let ceiling = granted_increase(&engine, category, category.free_rate + GRANTED_INCREASE);
        // The rows below are all about a rate the account holds, so the limit is
        // first provisioned at the rate it includes — which leaves it publishing
        // exactly that rate.
        provisioned_at_its_included_rate(
            &router,
            &format!("{} before the steps", category.name),
            category,
        )
        .await;

        // Where each step moves the limit after being refused: one step above
        // the rate the category includes, the midpoint of the account's range,
        // the account's ceiling, and back down to the included rate.
        let moves = [
            ("one step above the included rate", category.free_rate + 1),
            ("the midpoint of the range", (category.free_rate + ceiling) / 2),
            ("the account's ceiling", ceiling),
            ("back down to the included rate", category.free_rate),
        ];

        for (position, next) in moves {
            let case = format!(
                "{} published, then moved to {next} ({position}, ceiling {ceiling})",
                category.name
            );

            // The rate in force is read off the service rather than tracked
            // here, so the refusal is decided against the very value a client
            // sees.
            let published = read_back(&router, &case, category.name).await;
            let in_force = rate_in_force(&case, &published);
            assert_eq!(
                published,
                rendered(category, in_force),
                "case {case:?}: the read must publish the whole limit at the rate in force, got \
                 {published}"
            );
            assert_refused_as_no_op(
                &router,
                &format!("{case} (the published rate sent back)"),
                category,
                in_force,
                &published,
            )
            .await;
            assert_ne!(
                in_force, next,
                "case {case:?}: the rate this step moves the limit to must not be the one \
                 already in force, got {in_force}"
            );

            // The control: the rate the limit does NOT stand at is an
            // adjustment, so it is stored and published afterwards.
            assert_stored(&router, &format!("{case} (the adjustment)"), category, next).await;
        }
    }
}
