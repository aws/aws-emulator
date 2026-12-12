// SPDX-License-Identifier: CC0-1.0

//! WHEN the configured-account refusal of `DisassociateAccounts` is judged,
//! relative to the client-token ledger — over the SEQUENCES in which an
//! organization enrollment configuration can come to apply after the removal
//! was served, and over repeated retries of the very same request.
//!
//! The rule under test: a request whose client token the ledger already holds
//! for the same parameters is a RETRY of a call the service performed, so it is
//! answered from what that call left in the store and nothing is performed again
//! — "A unique identifier to ensure idempotency of the request"
//! (`smithy_query(query="doc",shape="DisassociateAccountsInput",member="clientToken")`).
//! A gate that only governs PERFORMING the call — here the organization
//! enrollment configuration that supplies an account's organization rule mode
//! ahead of the per-account setting the removal writes, which is why "Requests
//! that include an account to which an organization enrollment configuration
//! applies are rejected" (`smithy_query(query="doc",shape="DisassociateAccounts")`)
//! — is therefore judged AFTER the ledger: a retry removes nothing again, so
//! there is no setting left for a configuration to take precedence over.
//!
//! [`crate::configured_account_membership_refusal`] owns the rows about WHICH
//! requests that refusal covers, and
//! [`crate::served_membership_replays_after_a_configuration`] the rows about
//! where the configured account sits in `accountIds` for either membership
//! operation. The rows here span the other thing the ordering rule generalises
//! over: the HISTORY the retry meets — a configuration stored once, stored and
//! then replaced with the other `OrganizationRuleMode`, stored on one named
//! account or on all of them and then replaced, and stored and then deleted
//! again — and how many times the served request is retried.
//!
//! Each case also drives what the ordering does NOT change: the same body under
//! a token the ledger does not hold is judged by the gate against the
//! configurations in place right then, so it is refused while one applies to an
//! account it names and served once none does.
//!
//! Every call goes over the wire — an awsJson1_0 `POST /` through the same
//! router the emulator binary mounts — through the harness
//! `automation_rule_lifecycle` owns; what a call did or did not store is read
//! where the handler writes it, through the reader `account_association` owns.

use serde_json::json;

use super::automation_rule_lifecycle::{assert_refused, call, call_ok, emulator_with_engine};
use super::configured_account_membership_refusal::{
    associate, delete_configuration, message_of, put_configuration, reported_account_ids, snapshot,
    MEMBER_A, MEMBER_B, MEMBER_C, RULE_MODES,
};
use super::served_membership_replays_after_a_configuration::{distinct_sorted, reported_errors};

/// The operation whose ordering this suite is about.
const DISASSOCIATE: &str = "DisassociateAccounts";

/// How many times each case retries the request the service served: more than
/// once, because a replay performs nothing and so every retry has to answer the
/// same.
const RETRIES: u32 = 3;

/// How the configuration comes to apply to the accounts a case configures,
/// AFTER the removal naming them was served.
#[derive(Debug, Clone, Copy)]
enum Arrival {
    /// Stored on each configured account, once.
    Stored,
    /// Stored on each configured account and then stored again with the other
    /// `OrganizationRuleMode`, so the configuration the retry meets is not the
    /// one the first put installed.
    StoredThenTheOtherMode,
    /// Stored on each configured account and then deleted again, so by the time
    /// the retry arrives no configuration applies to any account the request
    /// names at all.
    StoredThenDeleted,
}

impl Arrival {
    /// Does a configuration still apply to a configured account once this
    /// arrival has played out? That is what the gate answers for a request the
    /// ledger does NOT recognise.
    fn still_applies(self) -> bool {
        !matches!(self, Arrival::StoredThenDeleted)
    }
}

/// One row: its case name, the ids the request names, the accounts a
/// configuration comes to apply to, and how it arrives.
type Row<'a> = (&'static str, Vec<&'a str>, Vec<&'a str>, Arrival);

/// The retry of a removal this service already served is replayed — answered
/// from the store, storing nothing again — however an organization enrollment
/// configuration came to apply to the accounts it named since, and however many
/// times it is retried. The gate still refuses the same body under a token the
/// ledger does not hold, for as long as a configuration applies to an account
/// that body names.
#[tokio::test]
async fn a_served_removal_replays_however_a_configuration_arrives_afterwards() {
    let rows: Vec<Row<'_>> = vec![
        (
            "stored-on-one-of-three-named-accounts",
            vec![MEMBER_A, MEMBER_B, MEMBER_C],
            vec![MEMBER_B],
            Arrival::Stored,
        ),
        (
            "stored-then-replaced-with-the-other-mode",
            vec![MEMBER_A, MEMBER_B],
            vec![MEMBER_A],
            Arrival::StoredThenTheOtherMode,
        ),
        (
            "stored-on-every-named-account-then-replaced",
            vec![MEMBER_A, MEMBER_B],
            vec![MEMBER_A, MEMBER_B],
            Arrival::StoredThenTheOtherMode,
        ),
        (
            "stored-then-deleted-again",
            vec![MEMBER_A, MEMBER_B],
            vec![MEMBER_A],
            Arrival::StoredThenDeleted,
        ),
    ];

    for mode in RULE_MODES {
        let other_mode = RULE_MODES
            .iter()
            .copied()
            .find(|candidate| *candidate != mode)
            .expect("the enum carries two modes");
        for (row, requested, configured, arrival) in &rows {
            let case = format!("{mode}/{row}");
            // One fresh store per case, so each is judged on the state its own
            // calls put there.
            let (router, engine) = emulator_with_engine();

            // A removal acts on an association, so the accounts it names carry
            // one first — which is also the only order in which an association
            // can be recorded at all.
            associate(&router, requested, &case).await;

            // The call the service SERVES, and the token the ledger records for
            // it.
            let token = format!("{row}-token");
            let request = json!({"accountIds": requested.clone(), "clientToken": token});
            let served = call_ok(&router, DISASSOCIATE, &request, &case).await;
            assert_eq!(
                reported_account_ids(&served),
                distinct_sorted(requested),
                "case {case:?}: the served removal must report every account it names, got {served}"
            );

            // The configuration arrives only AFTER that call was served, so the
            // retries below are the first requests the gate could refuse.
            for account_id in configured {
                put_configuration(&router, account_id, mode, &case).await;
            }
            match arrival {
                Arrival::Stored => {}
                Arrival::StoredThenTheOtherMode => {
                    for account_id in configured {
                        put_configuration(&router, account_id, other_mode, &case).await;
                    }
                }
                Arrival::StoredThenDeleted => {
                    for account_id in configured {
                        delete_configuration(&router, account_id, &case).await;
                    }
                }
            }

            let before = snapshot(&engine, requested);
            for attempt in 1..=RETRIES {
                let retry_case = format!("{case}: retry {attempt}");
                let (status, replayed) = call(&router, DISASSOCIATE, &request).await;
                assert_eq!(
                    status, 200,
                    "case {retry_case:?}: the retry of a served removal must be replayed, got \
                     {status} and {replayed}"
                );
                assert_eq!(
                    reported_account_ids(&replayed),
                    distinct_sorted(requested),
                    "case {retry_case:?}: the replay must answer from the store, where every \
                     named account carries no association, got {replayed}"
                );
                assert_eq!(
                    reported_errors(&replayed),
                    Vec::<String>::new(),
                    "case {retry_case:?}: no account fails on a replay, got {replayed}"
                );
                assert_eq!(
                    snapshot(&engine, requested),
                    before,
                    "case {retry_case:?}: the replay must store nothing again for any account it \
                     names"
                );
            }

            // The gate is still the gate, judged on the configurations in place
            // right then: the same body under a token the ledger does not hold
            // asks the service to write a setting a configuration supplies, and
            // is refused while one applies to an account it names — and served
            // once none does. Either way it stores nothing, because the accounts
            // it names already carry no association.
            let fresh_case = format!("{case}: under a fresh token");
            let fresh = json!({
                "accountIds": requested.clone(),
                "clientToken": format!("{token}-fresh"),
            });
            let answer = call(&router, DISASSOCIATE, &fresh).await;
            if arrival.still_applies() {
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
            } else {
                let (status, body) = answer;
                assert_eq!(
                    status, 200,
                    "case {fresh_case:?}: with the configuration gone the request is served, got \
                     {status} and {body}"
                );
                assert_eq!(
                    reported_account_ids(&body),
                    distinct_sorted(requested),
                    "case {fresh_case:?}: the served removal must report every account it names, \
                     got {body}"
                );
            }
            assert_eq!(
                snapshot(&engine, requested),
                before,
                "case {fresh_case:?}: the call under a fresh token must store nothing for any \
                 account it names"
            );
        }
    }
}

/// The replayed answer is RECOMPUTED from the store rather than handed back from
/// the served call: an account that carries an association again when the retry
/// arrives is not among the accounts the removal reports, and the replay leaves
/// that association exactly where it is. Once a configuration comes to apply to
/// that account — dropping the per-account setting the re-association wrote —
/// the very same retry is still replayed, while the same body under a fresh
/// token is refused.
#[tokio::test]
async fn a_replayed_removal_is_recomputed_from_the_store() {
    let case = "recomputed-from-the-store";
    let (router, engine) = emulator_with_engine();
    let requested = vec![MEMBER_A, MEMBER_B];

    associate(&router, &requested, case).await;
    let token = "recomputed-removal-token";
    let request = json!({"accountIds": requested.clone(), "clientToken": token});
    let served = call_ok(&router, DISASSOCIATE, &request, case).await;
    assert_eq!(
        reported_account_ids(&served),
        distinct_sorted(&requested),
        "case {case:?}: the served removal must report every account it names, got {served}"
    );

    // One of the accounts is associated again, before any configuration exists
    // to refuse that association.
    associate(&router, &[MEMBER_A], case).await;

    let before = snapshot(&engine, &requested);
    let (status, replayed) = call(&router, DISASSOCIATE, &request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the retry of a served removal must be replayed, got {status} and {replayed}"
    );
    assert_eq!(
        reported_account_ids(&replayed),
        vec![MEMBER_B.to_string()],
        "case {case:?}: the replay reports only the accounts the store holds as not associated, \
         got {replayed}"
    );
    assert_eq!(
        snapshot(&engine, &requested),
        before,
        "case {case:?}: the replay must remove nothing again, so the re-association stands"
    );

    // A configuration now applies to the re-associated account, which drops the
    // per-account setting that association wrote. The retry is still a retry.
    put_configuration(&router, MEMBER_A, RULE_MODES[0], case).await;

    let before = snapshot(&engine, &requested);
    let (status, replayed) = call(&router, DISASSOCIATE, &request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the retry stays a retry once a configuration applies, got {status} and \
         {replayed}"
    );
    assert_eq!(
        reported_account_ids(&replayed),
        distinct_sorted(&requested),
        "case {case:?}: the configuration supplies the account's mode, so the store holds no \
         association for either account, got {replayed}"
    );
    assert_eq!(
        snapshot(&engine, &requested),
        before,
        "case {case:?}: the replay must store nothing again for any account it names"
    );

    // The same body under a token the ledger does not hold is the request the
    // gate judges, and it is refused.
    let fresh_case = format!("{case}: under a fresh token");
    let answer = call(
        &router,
        DISASSOCIATE,
        &json!({"accountIds": requested.clone(), "clientToken": format!("{token}-fresh")}),
    )
    .await;
    let message = message_of(&answer.1);
    assert_refused(answer, 400, "InvalidParameterValueException", &fresh_case);
    assert!(
        message.contains(MEMBER_A),
        "case {fresh_case:?}: the refusal must name the configured account ({MEMBER_A}), got \
         {message:?}"
    );
    assert_eq!(
        snapshot(&engine, &requested),
        before,
        "case {fresh_case:?}: the refused call must store nothing for any account it names"
    );
}
