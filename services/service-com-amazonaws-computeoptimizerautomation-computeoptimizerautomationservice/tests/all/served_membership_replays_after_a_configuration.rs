// SPDX-License-Identifier: CC0-1.0

//! WHEN the configured-account refusal of the two membership operations
//! (`AssociateAccounts`, `DisassociateAccounts`) is judged, relative to the
//! client-token ledger.
//!
//! The rule under test: a request whose client token the ledger already holds
//! for the same parameters is a RETRY of a call the service performed, so it is
//! answered from what that call left in the store and nothing is performed
//! again — "A unique identifier to ensure idempotency of the request"
//! (`smithy_query(query="doc",shape="AssociateAccountsInput",member="clientToken")`,
//! and the same member on `DisassociateAccountsInput`). A gate that only
//! governs PERFORMING the call — here the organization enrollment configuration
//! that supplies an account's organization rule mode ahead of the per-account
//! setting these operations write — is therefore judged AFTER the ledger,
//! exactly where this service's other tokened writes judge such a gate
//! (`CreateAutomationRule`, `UpdateAutomationRule`, `StartAutomationEvent`,
//! `RollbackAutomationEvent`). Only the service-wide enrollment gate, which
//! decides whether the service acts for this caller at all, stands ahead of the
//! ledger.
//!
//! [`crate::configured_account_membership_refusal`] owns the rows about WHICH
//! requests that refusal covers; the rows here span what the ordering rule
//! generalises over: both membership operations, both `OrganizationRuleMode`
//! values a configuration can carry, where the account the configuration comes
//! to apply to sits in `accountIds` (alone, first, in the middle, last, named
//! twice, all of them), how many accounts the request names (one, two, three),
//! whether the calling account is among them, and whether the configuration
//! sits on the account itself or on an OU above it.
//!
//! The replayed answer is recomputed from the store, where `accountIds` is "The
//! IDs of the member accounts that were successfully associated" (and
//! "disassociated" for the removal), so an account appears only while the store
//! reports it associated — and a configuration drops the per-account setting it
//! supplies the mode for from then on, which is why a replayed association no
//! longer reports a configured account.
//!
//! Each row also drives the two answers the ordering does NOT change: the same
//! body under a FRESH token is still refused 400 by the gate, and the same token
//! with different parameters is still answered 409.
//!
//! Every call goes over the wire — an awsJson1_0 `POST /` through the same
//! router the emulator binary mounts — through the harness
//! `automation_rule_lifecycle` owns.

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizerautomation_computeoptimizerautomationservice::state;

use super::automation_rule_lifecycle::{
    assert_refused, call, call_ok, emulator_with_engine, member,
};
use super::configured_account_membership_refusal::{
    associate, message_of, put_configuration, reported_account_ids, snapshot, MEMBERSHIP_OPERATIONS,
    MEMBER_A, MEMBER_B, MEMBER_C, RULE_MODES,
};
// The organization whose nodes a configuration can be stored on, and two of its
// member accounts, come from the suite that owns that fixture.
use super::inherited_configuration_association_refusal::{
    put_on_node, seed_organization, UNDER_INNER, UNDER_SIBLING,
};

/// A fourth member account id in the modelled `AccountId` form (`^[0-9]{12}$`),
/// for the request that carries the same client token with DIFFERENT parameters.
const MEMBER_D: &str = "444444444444";

/// The accounts a membership answer reports for a request naming `account_ids`:
/// each named account once, sorted the way [`reported_account_ids`] answers.
///
/// `pub(crate)` so the sibling suite about the SEQUENCES a configuration can
/// arrive in expects an answer the same way instead of spelling it twice.
pub(crate) fn distinct_sorted(account_ids: &[&str]) -> Vec<String> {
    let mut ids: Vec<String> = account_ids.iter().map(|id| (*id).to_string()).collect();
    ids.sort();
    ids.dedup();
    ids
}

/// What the retry of a SERVED membership call must report once a configuration
/// applies to the accounts in `configured`.
///
/// The answer is recomputed from the store: an association reports the named
/// accounts the store still reports associated, and a removal the named accounts
/// it reports not associated. A configuration supplies the covered account's
/// organization rule mode from then on, so the per-account setting the served
/// association wrote is no longer there to report.
fn expected_replay(operation: &str, requested: &[&str], configured: &[&str]) -> Vec<String> {
    if operation == "AssociateAccounts" {
        let still_associated: Vec<&str> = requested
            .iter()
            .copied()
            .filter(|account_id| !configured.contains(account_id))
            .collect();
        distinct_sorted(&still_associated)
    } else {
        distinct_sorted(requested)
    }
}

/// The `errors` a membership answer reports, read through the harness's member reader.
///
/// The member has to BE there: an answer that carries no `errors` list at all fails here rather
/// than satisfying a case that expects an empty one.
///
/// `pub(crate)` so the sibling suite about the SEQUENCES a configuration can arrive in reads that
/// member the same way instead of spelling a second reading of it.
pub(crate) fn reported_errors(body: &Value) -> Vec<String> {
    let errors = member(body, "errors")
        .as_array()
        .cloned()
        .unwrap_or_else(|| panic!("expected an errors list on the answer, got {body}"));
    errors
        .iter()
        .map(|entry| entry.as_str().unwrap_or_default().to_string())
        .collect()
}

/// One row: its case name, the accounts the configuration is stored on after the
/// call was served, and the ids the request names.
type Row<'a> = (&'static str, Vec<&'a str>, Vec<&'a str>);

/// The retry of a membership call this service already served is replayed once an
/// organization enrollment configuration comes to apply to an account it named —
/// it is not refused, it stores nothing again, and the gate still refuses the
/// same body under a token the ledger does not hold.
#[tokio::test]
async fn a_served_membership_call_replays_once_a_configuration_applies_to_its_accounts() {
    let caller = state::caller_account_id();
    let caller_id: &str = &caller;
    let rows: Vec<Row<'_>> = vec![
        ("the-configured-account-alone", vec![MEMBER_A], vec![MEMBER_A]),
        (
            "the-configured-account-first",
            vec![MEMBER_A],
            vec![MEMBER_A, MEMBER_B, MEMBER_C],
        ),
        (
            "the-configured-account-in-the-middle",
            vec![MEMBER_B],
            vec![MEMBER_A, MEMBER_B, MEMBER_C],
        ),
        (
            "the-configured-account-last",
            vec![MEMBER_C],
            vec![MEMBER_A, MEMBER_B, MEMBER_C],
        ),
        (
            "every-named-account-configured",
            vec![MEMBER_A, MEMBER_B, MEMBER_C],
            vec![MEMBER_A, MEMBER_B, MEMBER_C],
        ),
        (
            "the-configured-account-named-twice",
            vec![MEMBER_B],
            vec![MEMBER_B, MEMBER_B],
        ),
        // The calling account is the management account this emulator serves, so
        // no configuration applies to it: it rides along beside an account one
        // comes to apply to.
        (
            "the-calling-account-beside-a-configured-account",
            vec![MEMBER_A],
            vec![caller_id, MEMBER_A],
        ),
    ];

    for operation in MEMBERSHIP_OPERATIONS {
        for mode in RULE_MODES {
            for (row, configured, requested) in &rows {
                let case = format!("{operation}/{mode}/{row}");
                // One fresh store per case, so each is judged on the state its
                // own calls put there.
                let (router, engine) = emulator_with_engine();

                // A removal acts on an association, so the accounts it names
                // carry one first — which is also the only order in which an
                // association can be recorded at all.
                if operation == "DisassociateAccounts" {
                    associate(&router, requested, &case).await;
                }

                // The call the service SERVES, and the token the ledger records
                // for it.
                let token = format!("{row}-token");
                let request = json!({"accountIds": requested.clone(), "clientToken": token});
                let served = call_ok(&router, operation, &request, &case).await;
                assert_eq!(
                    reported_account_ids(&served),
                    distinct_sorted(requested),
                    "case {case:?}: the served call must report every account it names, got \
                     {served}"
                );

                // The configuration appears only AFTER that call was served, so
                // the retry below is the first request the gate could refuse.
                for account_id in configured {
                    put_configuration(&router, account_id, mode, &case).await;
                }

                let before = snapshot(&engine, requested);
                let (status, replayed) = call(&router, operation, &request).await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: the retry of a served call must be replayed, got {status} and \
                     {replayed}"
                );
                assert_eq!(
                    reported_account_ids(&replayed),
                    expected_replay(operation, requested, configured),
                    "case {case:?}: the replay must answer from the store, got {replayed}"
                );
                assert_eq!(
                    reported_errors(&replayed),
                    Vec::<String>::new(),
                    "case {case:?}: no account fails on a replay, got {replayed}"
                );
                assert_eq!(
                    snapshot(&engine, requested),
                    before,
                    "case {case:?}: the replay must store nothing again for any account it names"
                );

                // The gate is still the gate: the same body under a token the
                // ledger does not hold asks the service to write a setting the
                // configuration supplies, and is refused — storing nothing.
                let fresh_case = format!("{case}: under a fresh token");
                let fresh = json!({
                    "accountIds": requested.clone(),
                    "clientToken": format!("{token}-fresh"),
                });
                let answer = call(&router, operation, &fresh).await;
                let message = message_of(&answer.1);
                assert_refused(answer, 400, "InvalidParameterValueException", &fresh_case);
                let refused_about = requested
                    .iter()
                    .find(|account_id| configured.contains(account_id))
                    .expect("every row configures an account its request names");
                assert!(
                    message.contains(refused_about),
                    "case {fresh_case:?}: the refusal must name the account it is about \
                     ({refused_about}), got {message:?}"
                );
                assert_eq!(
                    snapshot(&engine, requested),
                    before,
                    "case {fresh_case:?}: the refused call must store nothing"
                );

                // And the ledger still judges the parameters: the same token
                // with another account list is the idempotency mismatch, not the
                // gate's refusal.
                let mut other: Vec<&str> = requested.clone();
                other.push(MEMBER_D);
                assert_refused(
                    call(
                        &router,
                        operation,
                        &json!({"accountIds": other, "clientToken": token}),
                    )
                    .await,
                    409,
                    "IdempotentParameterMismatchException",
                    &format!("{case}: under the same token with other parameters"),
                );
            }
        }
    }
}

/// The same ordering holds for a configuration that reaches the account from
/// ABOVE it: one stored on an OU two levels up applies to the account, and the
/// retry of the served call is still replayed, while the same body under a fresh
/// token is refused.
#[tokio::test]
async fn a_served_membership_call_replays_once_a_configuration_above_its_accounts_applies() {
    for operation in MEMBERSHIP_OPERATIONS {
        let case = format!("{operation}/inherited");
        let (router, engine) = emulator_with_engine();
        let organization = seed_organization(&engine);
        let requested = vec![UNDER_INNER, UNDER_SIBLING];

        if operation == "DisassociateAccounts" {
            associate(&router, &requested, &case).await;
        }

        let token = "inherited-configuration-token";
        let request = json!({"accountIds": requested.clone(), "clientToken": token});
        let served = call_ok(&router, operation, &request, &case).await;
        assert_eq!(
            reported_account_ids(&served),
            distinct_sorted(&requested),
            "case {case:?}: the served call must report every account it names, got {served}"
        );

        // A configuration on the OU two levels above one of the accounts: it
        // applies to that account and reaches the other one not at all.
        put_on_node(&router, &organization.outer, RULE_MODES[1], &case).await;

        let before = snapshot(&engine, &requested);
        let (status, replayed) = call(&router, operation, &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the retry of a served call must be replayed, got {status} and \
             {replayed}"
        );
        assert_eq!(
            reported_account_ids(&replayed),
            expected_replay(operation, &requested, &[UNDER_INNER]),
            "case {case:?}: the replay must answer from the store, got {replayed}"
        );
        assert_eq!(
            snapshot(&engine, &requested),
            before,
            "case {case:?}: the replay must store nothing again for any account it names"
        );

        let fresh_case = format!("{case}: under a fresh token");
        let answer = call(
            &router,
            operation,
            &json!({
                "accountIds": requested.clone(),
                "clientToken": format!("{token}-fresh"),
            }),
        )
        .await;
        let message = message_of(&answer.1);
        assert_refused(answer, 400, "InvalidParameterValueException", &fresh_case);
        assert!(
            message.contains(UNDER_INNER),
            "case {fresh_case:?}: the refusal must name the account the configuration above it \
             applies to ({UNDER_INNER}), got {message:?}"
        );
    }
}

/// The service-wide enrollment gate stays AHEAD of the ledger: a retry made
/// while the calling account is opted out is refused, because an account that is
/// not opted in gets no answer from this service at all — and once it is opted
/// back in the same retry is replayed, with the configured-account gate still
/// judged below the ledger.
#[tokio::test]
async fn a_membership_retry_by_an_opted_out_account_is_refused_before_the_ledger() {
    for operation in MEMBERSHIP_OPERATIONS {
        let case = format!("{operation}/opted-out-retry");
        let (router, engine) = emulator_with_engine();
        let requested = vec![MEMBER_A, MEMBER_B];

        if operation == "DisassociateAccounts" {
            associate(&router, &requested, &case).await;
        }

        let token = "opted-out-membership-token";
        let request = json!({"accountIds": requested.clone(), "clientToken": token});
        call_ok(&router, operation, &request, &case).await;

        put_configuration(&router, MEMBER_A, RULE_MODES[0], &case).await;
        call_ok(
            &router,
            "UpdateEnrollmentConfiguration",
            &json!({"status": "Inactive"}),
            &case,
        )
        .await;

        assert_refused(
            call(&router, operation, &request).await,
            403,
            "OptInRequiredException",
            &case,
        );

        call_ok(
            &router,
            "UpdateEnrollmentConfiguration",
            &json!({"status": "Active"}),
            &case,
        )
        .await;

        let before = snapshot(&engine, &requested);
        let (status, replayed) = call(&router, operation, &request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the retry is replayed once the account is opted back in, got {status} \
             and {replayed}"
        );
        assert_eq!(
            reported_account_ids(&replayed),
            expected_replay(operation, &requested, &[MEMBER_A]),
            "case {case:?}: the replay must answer from the store, got {replayed}"
        );
        assert_eq!(
            snapshot(&engine, &requested),
            before,
            "case {case:?}: the replay must store nothing again for any account it names"
        );
    }
}
