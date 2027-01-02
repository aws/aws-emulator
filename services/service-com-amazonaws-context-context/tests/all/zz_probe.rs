// SPDX-License-Identifier: CC0-1.0

//! A probe for the stub census: `UpdateChangeSet` is implemented, so it no longer answers
//! the scaffold's HTTP 501 `NotImplemented` to any request.
//!
//! The suite beside this one pins what the operation DOES with a change set it can reach;
//! this is the narrower check that the operation is written at all — a request naming no
//! change set of this account is answered by the operation's own modelled 404 rather than
//! by the channel a stub answers through.

use service_com_amazonaws_context_context as context;

use context::ops::types::{UpdateChangeSetInput, UPDATE_CHANGE_SET_INPUT_SCHEMA};

use crate::context_wire::Wire;

/// The scaffold's error code, which an implemented operation never answers.
const SCAFFOLD_SIGNAL: &str = "NotImplemented";

/// An `AgentContextIdentifier` and a `ChangeSetId` satisfying their members' patterns that
/// name nothing this account holds, so the answer turns only on whether the operation is
/// written.
const ABSENT_AGENT_CONTEXT: &str = "ac-11111111111111111111111111111111";
const ABSENT_CHANGE_SET: &str = "cs-11111111111111111111111111111111";

#[tokio::test]
async fn update_change_set_no_longer_answers_the_scaffold_501() {
    let wire = Wire::new();
    let (status, body) = wire
        .call(
            "UpdateChangeSet",
            UPDATE_CHANGE_SET_INPUT_SCHEMA,
            &UpdateChangeSetInput {
                agent_context_id: ABSENT_AGENT_CONTEXT.to_string(),
                change_set_id: ABSENT_CHANGE_SET.to_string(),
                change_set_version: 1,
                client_token: None,
                operations_to_remove: Vec::new(),
            },
        )
        .await;
    let answered = String::from_utf8_lossy(&body).to_string();
    assert_eq!(
        status, 404,
        "case \"a change set this account does not hold\": expected the operation's own \
         modelled 404, got {status}: {answered:?}"
    );
    assert!(
        !answered.contains(SCAFFOLD_SIGNAL),
        "case \"a change set this account does not hold\": an implemented operation must not \
         answer the scaffold signal, got {answered:?}"
    );
}
