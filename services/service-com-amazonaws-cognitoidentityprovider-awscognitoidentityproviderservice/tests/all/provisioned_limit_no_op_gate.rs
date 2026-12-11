// SPDX-License-Identifier: CC0-1.0

//! The NO-OP gate of `UpdateProvisionedLimit` — the request it refuses for
//! asking for the rate the limit is already enforced at — driven through the
//! router exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: `UpdateProvisionedLimit` "sets the provisioned limit for
//! a specific API category" (this service's model), so a request that asks for
//! the rate the account has ALREADY PROVISIONED for the identified limit sets
//! nothing and is refused `InvalidParameterException` with the one sentence that
//! states that relation and carries no category, no rate and no bound; the rate
//! it is compared against is the one `GetProvisionedLimit` publishes — so a
//! limit the account holds a rate for refuses that rate from the first write of
//! it, however long ago the account came to hold it. Every other rate of the
//! account's range is an adjustment and is stored, including the rate a limit
//! the account has provisioned nothing on merely includes.//!
//! The suite asserts that as a MATRIX, so the whole range of the predicate is
//! pinned in one place: the rows are every state the limit can be in before the
//! write (nothing provisioned, and each position of the range above its floor
//! provisioned) crossed with every rate the write can ask for (each position of
//! the range), over every API category this account holds — whose default rates
//! differ.
//! A cell whose requested rate is the rate the account holds for the limit is
//! refused and
//! moves nothing; every other cell is stored, answers the limit at the rate it
//! asked for and is read back.
//!
//! The harness — the router that holds the account's quota state, the two calls,
//! the rendering of a limit, the granted Service Quotas increase and the two
//! assertions — is the one `provisioned_limit_reapply.rs` already builds for
//! these operations, reached through the test crate root rather than copied.

use serde_json::Value;
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

use super::provisioned_limit_reapply::{
    assert_refused_as_no_op, assert_stored, granted_increase, provisioned_at_its_included_rate,
    read_back, rendered, router_and_engine, unprovisioned, GRANTED_INCREASE,
};

/// What this account has put in force for a limit before the write runs.
#[derive(Debug, Clone, Copy)]
enum Standing {
    /// Nothing: the account has not adjusted this limit at all, so the limit is
    /// enforced at — and reports — the category's default rate, which the
    /// account never asked for.
    Unadjusted,
    /// A rate this account provisioned, which the limit now reports in force.
    Provisioned(i32),
}

impl Standing {
    /// The limit a read reports in this state: the rate the account provisioned
    /// where it set one, and the rate the category includes where it set none.
    fn reported(self, category: &cognito_idp::state::ApiCategory) -> Value {
        match self {
            Self::Unadjusted => unprovisioned(category),
            Self::Provisioned(rate) => rendered(category, rate),
        }
    }

    /// The rate this account itself set, if any — the write a row makes to bring
    /// the limit into this state, and the rate the ACCOUNT then holds for the
    /// limit: a limit no adjustment has moved holds none, standing at the rate
    /// its category includes because that is what Amazon Cognito enforces until
    /// the account provisions more.
    fn provisioned(self) -> Option<i32> {
        match self {
            Self::Unadjusted => None,
            Self::Provisioned(rate) => Some(rate),
        }
    }
}

/// The positions of the account's range for a limit whose default rate is
/// `default_rate` and whose ceiling is `ceiling`, each named by the position it
/// occupies: the two bounds, one step inside the floor and the midpoint.
fn positions(default_rate: i32, ceiling: i32) -> Vec<(&'static str, i32)> {
    vec![
        ("the floor of the range (the default rate)", default_rate),
        ("one step above the floor", default_rate + 1),
        ("the midpoint of the range", (default_rate + ceiling) / 2),
        ("the account's ceiling", ceiling),
    ]
}

#[tokio::test]
async fn a_request_is_refused_exactly_when_it_repeats_the_rate_the_limit_stands_at() {
    for category in cognito_idp::state::API_CATEGORIES {
        // The account's range is opened by a granted Service Quotas increase —
        // the only thing that moves that ceiling — so that positions strictly
        // inside the range exist for every limit.
        let ceiling = category.free_rate + GRANTED_INCREASE;
        let range = positions(category.free_rate, ceiling);

        let mut standings = vec![Standing::Unadjusted];
        // Every position of the range ABOVE its floor is a rate this account can
        // really provision, so every one of them is a standing a row measures
        // the write against. The floor is the rate a fresh limit already stands
        // at, which no write can store — that state is `Unadjusted` itself.
        standings.extend(
            range
                .iter()
                .filter(|(_, rate)| *rate != category.free_rate)
                .map(|(_, rate)| Standing::Provisioned(*rate)),
        );

        for standing in standings {
            for (position, requested) in &range {
                let (router, engine) = router_and_engine();
                let granted = granted_increase(&engine, category, ceiling);
                assert_eq!(
                    granted, ceiling,
                    "case {:?}: the granted increase must be the ceiling in force, got {granted}",
                    category.name
                );

                let case = format!(
                    "{} standing at {standing:?} asked for {requested} ({position}, ceiling \
                     {ceiling})",
                    category.name
                );

                // Bring the limit into the state this row measures the write
                // against: the account provisions that rate over the wire, so
                // the state the write sees is one this API really produced.
                if let Some(rate) = standing.provisioned() {
                    assert_stored(&router, &format!("{case} (standing set up)"), category, rate)
                        .await;
                }

                let standing_reports = standing.reported(category);
                let reported = read_back(&router, &case, category.name).await;
                assert_eq!(
                    reported, standing_reports,
                    "case {case:?}: the limit before the write must report \
                     {standing_reports}, got {reported}"
                );

                // The predicate itself: the write is refused when and only when
                // the rate asked for is the rate the ACCOUNT holds for the limit
                // — a rate an adjustment of this account stored. Every other
                // rate of the range moves the limit and is stored, the rate a
                // limit the account holds nothing for merely includes among
                // them.
                if standing.provisioned() == Some(*requested) {
                    assert_refused_as_no_op(
                        &router,
                        &format!("{case} (repeats the rate the account holds)"),
                        category,
                        *requested,
                        &standing_reports,
                    )
                    .await;
                } else {
                    assert_stored(
                        &router,
                        &format!("{case} (an adjustment of the rate in force)"),
                        category,
                        *requested,
                    )
                    .await;
                }
            }
        }
    }
}

#[tokio::test]
async fn reading_the_limit_never_moves_the_rate_it_reports() {
    // A read does not move the limit: reading it — any number of times — leaves
    // the rate it publishes exactly where it was, so a write of that rate is
    // refused after the reads just as it is before them, and the rate above it
    // is still the adjustment the operation takes.
    const READS: usize = 3;

    for category in cognito_idp::state::API_CATEGORIES {
        let (router, engine) = router_and_engine();
        let case = format!("{} read {READS} times before the write", category.name);
        // A granted increase opens the range, so there is a rate above the one
        // in force for the row below.
        granted_increase(&engine, category, category.free_rate + GRANTED_INCREASE);
        // The rows below are about the rate the account holds, so the limit is
        // provisioned at the rate it includes first — the one adjustment such a
        // request makes, which leaves it publishing exactly that rate, as the
        // reads below assert.
        provisioned_at_its_included_rate(&router, &case, category).await;

        let unadjusted = unprovisioned(category);
        for read in 1..=READS {
            let reported = read_back(&router, &format!("{case} (read {read})"), category.name).await;
            assert_eq!(
                reported, unadjusted,
                "case {case:?}: read {read} must report the included rate in force, got {reported}"
            );
        }

        // The reads moved nothing, so a write of the included rate asks for the
        // rate the account already holds and is refused.
        assert_refused_as_no_op(
            &router,
            &format!("{case}, the rate in force"),
            category,
            category.free_rate,
            &unadjusted,
        )
        .await;
        // And reading again after the refusal leaves it there too, so the next
        // write of that rate is refused the same way.
        let reported = read_back(&router, &format!("{case} (after the refusal)"), category.name)
            .await;
        assert_eq!(
            reported, unadjusted,
            "case {case:?}: the refused write must leave the limit where it stood, got {reported}"
        );
        assert_refused_as_no_op(
            &router,
            &format!("{case}, the rate in force repeated"),
            category,
            category.free_rate,
            &unadjusted,
        )
        .await;
        assert_stored(
            &router,
            &format!("{case}, one step above the rate in force"),
            category,
            category.free_rate + 1,
        )
        .await;
        // And the rate the write put in force is refused when it is re-applied.
        assert_refused_as_no_op(
            &router,
            &format!("{case}, the raised rate re-applied"),
            category,
            category.free_rate + 1,
            &rendered(category, category.free_rate + 1),
        )
        .await;
    }
}
