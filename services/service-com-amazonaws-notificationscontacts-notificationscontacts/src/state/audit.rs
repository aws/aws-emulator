// SPDX-License-Identifier: CC0-1.0

//! The attribution trail this service's state-changing calls leave.
//!
//! Every call of this service that CHANGES stored state records exactly one event for
//! attribution, on the dedicated [`AUDIT_TARGET`] a consumer can select without reading
//! the rest of the emulator's traces. The record is metadata about the CALL — which
//! operation ran, which identity the request presented, how the call ended, and how many
//! channel associations it dropped from the sibling store — and never the contact's own
//! data: no contact ARN, no email address, no tag key or value, and no activation code.
//! None of it reaches the answer or the store, so a record cannot change what a later
//! caller sees.
//!
//! The rule is about the CLASS of call rather than about any one operation: a handler
//! that changes stored state records, a handler that only reports does not. So the record
//! is opened by [`AuditedCall`] rather than written at each `return`, which is what makes
//! "exactly one record per state-changing call" hold on every path out of a handler —
//! the early returns and the ones `?` takes included.

use crate::ops::types::InternalServerException;

/// The target every audit record this service emits carries.
pub const AUDIT_TARGET: &str = "emulator::audit";

/// The outcome of a call that ended in a modelled error: the change it was asked for was
/// REFUSED.
///
/// It says how the call ended, not that nothing moved — a refusal may still have spent
/// something the attempt itself consumes (an activation attempt against an outstanding
/// token, say) before the error was answered.
///
/// Also what a record carries for a handler that returned without naming an outcome,
/// because the only paths that do are the refusals: an ATTEMPTED change is recorded like
/// any other, so a refused call is attributable too. What holds that premise up is that a
/// STATE-CHANGING handler of this service — the class of call this module is about, and
/// the only class that opens a record — cannot word a server error without attributing
/// it: every one of theirs is worded by [`AuditedCall::store_unavailable`] or
/// [`AuditedCall::failed_to_serve`], each of which names its own outcome.
///
/// A handler that only REPORTS is outside that scope, and is not an omission from it: it
/// opens no record at all, so the server error it answers is worded by
/// [`crate::state::store_unavailable`] instead, with the same sentence and no outcome —
/// there being no attempted change to attribute.
pub const OUTCOME_REFUSED: &str = "refused";

/// The outcome of a call that could not reach this service's store at all.
pub const OUTCOME_UNAVAILABLE: &str = "unavailable";

/// The outcome of a call this service FAILED to serve for any other reason: the answer
/// is a server error, so the emulator could not do what was asked rather than the change
/// having been refused.
pub const OUTCOME_FAILED: &str = "failed";

/// `CreateEmailContact` minted a contact.
pub const OUTCOME_CREATED: &str = "created";

/// `DeleteEmailContact` removed a contact.
pub const OUTCOME_DELETED: &str = "deleted";

/// `ActivateEmailContact` moved a contact's status to active.
pub const OUTCOME_ACTIVATED: &str = "activated";

/// `ActivateEmailContact` was the no-op repeat of the call that had already activated
/// the contact: a success that changed nothing.
pub const OUTCOME_ALREADY_ACTIVE: &str = "already-active";

/// `SendActivationCode` persisted a new activation code on a contact.
pub const OUTCOME_CODE_ISSUED: &str = "code-issued";

/// `TagResource` wrote a contact's tag set.
pub const OUTCOME_TAGGED: &str = "tagged";

/// `UntagResource` removed keys from a contact's tag set.
pub const OUTCOME_UNTAGGED: &str = "untagged";

/// The one audit record a state-changing call owes, written when the handler returns —
/// WHICHEVER way it returns.
///
/// A handler opens this before it does any work, naming the operation and the request it
/// is serving, says how the call ended ([`AuditedCall::ended`]), and the record is written
/// when the value goes out of scope.
#[derive(Debug)]
pub struct AuditedCall {
    /// The operation that ran, as the framework routed it.
    operation: &'static str,
    /// The access key id the caller presented. See [`AuditedCall::attempt`].
    akid: String,
    /// How the call ended, one of the outcomes above.
    outcome: &'static str,
    /// How many channel associations the call dropped from the sibling User
    /// Notifications store. Only a delete of a contact drops any, so every other
    /// state-changing call of this service records zero.
    associations_removed: usize,
}

impl AuditedCall {
    /// Open the record of an ATTEMPT to change state through `operation`.
    ///
    /// The identity is the access key id in the request's credential scope — a public
    /// identifier that NAMES a caller, never a secret: no signature, no secret key and no
    /// session token is read here, and the emulator's own credentials are not touched.
    /// A request that carries no scope is attributed to the fallback
    /// `::emulator_server::extract_akid` answers.
    pub fn attempt(operation: &'static str, parts: &::http::request::Parts) -> Self {
        Self {
            operation,
            akid: ::emulator_server::extract_akid(&parts.headers),
            outcome: OUTCOME_REFUSED,
            associations_removed: 0,
        }
    }

    /// How the call ended: the change it made, or the no-op it turned out to be.
    pub fn ended(&mut self, outcome: &'static str) {
        self.outcome = outcome;
    }

    /// How many channel associations this call dropped from the sibling store.
    pub fn removed_associations(&mut self, count: usize) {
        self.associations_removed = count;
    }

    /// The ONE step that words the modelled server error a state-changing call of this
    /// service answers and attributes the record it is closing: `why` is the sentence the
    /// answer carries, `outcome` the fault the record names.
    ///
    /// Wording the error and attributing it are ONE step on purpose: a server error is
    /// the emulator failing, not a refusal, so no exit that answers one can leave the
    /// outcome at the [`OUTCOME_REFUSED`] fallback. That is why it is one step HERE and
    /// nowhere else: every decision this envelope makes — that the sentence handed in is
    /// the whole of what the answer says, and that the record is marked before it is
    /// handed back — is made once, so a correction to how this service assembles or words
    /// a server error reaches every exit that answers one. What is left to each exit is
    /// the one thing that differs between them: WHICH fault it is.
    fn server_error(&mut self, outcome: &'static str, why: &str) -> InternalServerException {
        self.ended(outcome);
        InternalServerException {
            message: why.to_string(),
        }
    }

    /// The modelled server error for a call that could not reach this service's store at
    /// all, worded `why` and attributed [`OUTCOME_UNAVAILABLE`].
    ///
    /// Only a state-changing call has a record to attribute it on; a reporting call words
    /// the same error through [`crate::state::store_unavailable`].
    pub fn store_unavailable(&mut self, why: &str) -> InternalServerException {
        self.server_error(OUTCOME_UNAVAILABLE, why)
    }

    /// The modelled server error for a call this service could not serve for any other
    /// reason, worded `why` and attributed [`OUTCOME_FAILED`].
    pub fn failed_to_serve(&mut self, why: &str) -> InternalServerException {
        self.server_error(OUTCOME_FAILED, why)
    }
}

impl Drop for AuditedCall {
    fn drop(&mut self) {
        // The identity comes from the request, so it is written through `Debug`: a value a
        // caller chose is escaped rather than able to end the line and forge a second
        // record. Everything else is this handler's own.
        ::tracing::info!(
            target: AUDIT_TARGET,
            operation = %self.operation,
            akid = ?self.akid,
            outcome = %self.outcome,
            associations_removed = self.associations_removed,
            "state-changing operation"
        );
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use ::smithy_server_runtime::{
        EmbeddedEmulator, MultiServiceRouter, Operation, OperationContext, Service,
    };

    use super::*;
    use crate::ops::create_email_contact::{CreateEmailContact, CreateEmailContactErrorModeled};
    use crate::ops::send_activation_code::{SendActivationCode, SendActivationCodeErrorModeled};
    use crate::ops::types::{CreateEmailContactInput, SendActivationCodeInput};
    use crate::scaffolded::Scaffolded;

    /// The request metadata an opened record is built from. The identity is not what
    /// these cases are about, so the request presents no credential scope.
    fn parts() -> ::http::request::Parts {
        ::http::Request::builder()
            .method("POST")
            .uri("/emailcontacts")
            .body(())
            .expect("a well-formed request")
            .into_parts()
            .0
    }

    /// The outcome a record carries once a call ended the way `end` ends it.
    fn attributed(end: impl FnOnce(&mut AuditedCall)) -> &'static str {
        let parts = parts();
        let mut audited = AuditedCall::attempt("SendActivationCode", &parts);
        end(&mut audited);
        audited.outcome
    }

    /// RULE: the outcome a record carries says how the call ended, and a call that ended
    /// in a SERVER ERROR is attributed as the fault it is — never as the refusal the
    /// fallback stands for.
    ///
    /// The rows span what the rule generalises over: a handler that named nothing, each
    /// way a server error can end a call, and the successes beside them.
    #[test]
    fn a_server_error_is_never_attributed_as_a_refusal() {
        /// How a call ended, applied to the record it is attributed on.
        type Ending = Box<dyn FnOnce(&mut AuditedCall)>;

        // (case, how the call ended, the outcome the record carries)
        let rows: Vec<(&str, Ending, &str)> = vec![
            (
                "a handler that returned without naming an outcome",
                Box::new(|_: &mut AuditedCall| {}),
                OUTCOME_REFUSED,
            ),
            (
                "a store the call could not reach",
                Box::new(|audited: &mut AuditedCall| {
                    let _ = audited.store_unavailable("the email contact store is unavailable");
                }),
                OUTCOME_UNAVAILABLE,
            ),
            (
                "a value the call could not draw",
                Box::new(|audited: &mut AuditedCall| {
                    let _ = audited.failed_to_serve("the activation code could not be generated");
                }),
                OUTCOME_FAILED,
            ),
            (
                "a code this call persisted",
                Box::new(|audited: &mut AuditedCall| audited.ended(OUTCOME_CODE_ISSUED)),
                OUTCOME_CODE_ISSUED,
            ),
            (
                "a contact this call minted",
                Box::new(|audited: &mut AuditedCall| audited.ended(OUTCOME_CREATED)),
                OUTCOME_CREATED,
            ),
        ];

        for (case, end, expected) in rows {
            let outcome = attributed(end);
            assert_eq!(
                outcome, expected,
                "case {case:?}: expected the outcome {expected:?}, got {outcome:?}"
            );
        }
    }

    /// RULE: a server error this service answers is worded by the same call that
    /// attributes it, so the sentence the caller reads is the one the handler stated —
    /// whichever of the two faults it was.
    #[test]
    fn a_server_error_is_worded_with_the_reason_it_was_handed() {
        let parts = parts();
        for (case, why) in [
            (
                "an unreachable store",
                "the email contact store is unavailable",
            ),
            (
                "a code that could not be drawn",
                "the activation code could not be generated",
            ),
        ] {
            let mut audited = AuditedCall::attempt("SendActivationCode", &parts);
            let unavailable = audited.store_unavailable(why);
            assert_eq!(
                unavailable.message, why,
                "case {case:?}: expected the message {why:?}, got {:?}",
                unavailable.message
            );
            let failed = audited.failed_to_serve(why);
            assert_eq!(
                failed.message, why,
                "case {case:?}: expected the message {why:?}, got {:?}",
                failed.message
            );
        }
    }

    /// An engine that is NOT the one this service's store lives in, so
    /// [`crate::state::service_state`] answers `None` for it and a handler driven over it
    /// takes its store-unavailable exit. The router mounts this service on the engine its
    /// store lives in, so that exit is reached by handing a handler another engine rather
    /// than over the wire.
    #[derive(Debug)]
    struct StorelessEngine;

    /// One emulator a handler of this service can be driven over: the engine its store
    /// lives in, the router that mounts it, and the request a driven call is handed.
    struct Driven {
        engine: Arc<::engine::InMemoryEngine>,
        service: crate::EmulatedService<::engine::InMemoryEngine>,
        router: MultiServiceRouter,
        parts: ::http::request::Parts,
    }

    impl Driven {
        fn new() -> Self {
            let engine = Arc::new(::engine::InMemoryEngine::new());
            let mut router = MultiServiceRouter::new();
            router.set_request_authentication(false);
            router.register_service(crate::EmulatedService::new(Arc::clone(&engine)));
            Self {
                service: crate::EmulatedService::new(Arc::clone(&engine)),
                engine,
                router,
                parts: parts(),
            }
        }

        /// The context a handler driven directly reads its request through, built the way
        /// the framework's dispatch builds one.
        fn ctx(&self) -> OperationContext<'_> {
            OperationContext::new(
                &self.parts,
                self.service.definition().identity(),
                EmbeddedEmulator::from_router(self.router.clone()),
            )
        }
    }

    /// A code source that cannot be read — the fault `SendActivationCode` answers when the
    /// system's random generator is unreadable.
    fn no_code() -> Option<String> {
        None
    }

    /// The sentence a driven call's modelled server error carries, or — for any other
    /// answer — a rendering of what came back instead, so an assertion names it.
    type Answered = Result<String, String>;

    /// How ONE server-error exit of a state-changing call of this service is reached.
    ///
    /// Each variant names the operation that takes the exit and the seam that makes it
    /// fail; both exits of the one handler that has two are here, beside the same exit
    /// taken by another operation.
    #[derive(Debug)]
    enum Exit {
        /// `SendActivationCode` over an engine holding no store.
        SendOverAStorelessStore,
        /// `CreateEmailContact` over an engine holding no store: the other operation
        /// reaching the same exit, so the rows are not about one handler.
        CreateOverAStorelessStore,
        /// `SendActivationCode` over the store it writes to, with a generator that reads
        /// nothing.
        SendWithAnUnreadableCodeSource,
    }

    /// Drive `exit` and report what the call answered.
    async fn answered(
        exit: &Exit,
        driven: &Driven,
        arn: &str,
        ctx: &OperationContext<'_>,
    ) -> Answered {
        match exit {
            Exit::SendOverAStorelessStore => {
                match SendActivationCode::new(Arc::new(StorelessEngine))
                    .handle(
                        SendActivationCodeInput {
                            arn: arn.to_string(),
                        },
                        ctx,
                    )
                    .await
                {
                    Err(Scaffolded::Modeled(
                        SendActivationCodeErrorModeled::InternalServerException(error),
                    )) => Ok(error.message),
                    other => Err(format!("{other:?}")),
                }
            }
            Exit::SendWithAnUnreadableCodeSource => {
                match SendActivationCode::with_code_source(
                    Arc::clone(&driven.engine),
                    no_code as crate::ops::send_activation_code::ActivationCodeSource,
                )
                .handle(
                    SendActivationCodeInput {
                        arn: arn.to_string(),
                    },
                    ctx,
                )
                .await
                {
                    Err(Scaffolded::Modeled(
                        SendActivationCodeErrorModeled::InternalServerException(error),
                    )) => Ok(error.message),
                    other => Err(format!("{other:?}")),
                }
            }
            Exit::CreateOverAStorelessStore => {
                match CreateEmailContact::new(Arc::new(StorelessEngine))
                    .handle(create_input("storeless"), ctx)
                    .await
                {
                    Err(Scaffolded::Modeled(
                        CreateEmailContactErrorModeled::InternalServerException(error),
                    )) => Ok(error.message),
                    other => Err(format!("{other:?}")),
                }
            }
        }
    }

    /// A create of one contact every constraint of the input admits.
    fn create_input(label: &str) -> CreateEmailContactInput {
        CreateEmailContactInput {
            name: format!("audited-{label}"),
            email_address: format!("audited-{label}@example.com"),
            tags: None,
        }
    }

    /// RULE: every modelled server error a state-changing call of this service answers is
    /// assembled by ONE step that both words it and attributes the record it closes, so
    /// the sentence a caller reads and the fault the record names are decided in one place
    /// whichever exit was taken.
    ///
    /// The rows span what the rule generalises over: each of the two server-error exits a
    /// write of this service can take — a store it could not reach and a value it could
    /// not draw, the two former copies of this step — and, for the first of them, two
    /// different operations taking it. Each row drives a real handler and reads its
    /// answer, then drives the same exit's assembler over a record and reads the outcome
    /// it left, because wording and attributing are the one step under test.
    #[tokio::test]
    async fn one_step_words_and_attributes_every_server_error_a_write_answers() {
        let driven = Driven::new();
        let ctx = driven.ctx();
        // The undrawable-code exit sits past the send's lookup, so the send driven into it
        // has to address a contact this store holds.
        let arn = match CreateEmailContact::new(Arc::clone(&driven.engine))
            .handle(create_input("send"), &ctx)
            .await
        {
            Ok(created) => created.arn,
            Err(error) => panic!("the create that sets the rows up must be served, got {error:?}"),
        };

        /// The assembler an exit reaches, applied to the record it is closing.
        type Assembler = fn(&mut AuditedCall, &str) -> InternalServerException;

        // (case, the exit driven, the sentence it states, the assembler it reaches, the
        //  outcome that assembler attributes)
        let rows: Vec<(&str, Exit, &str, Assembler, &str)> = vec![
            (
                "a send over a store it could not reach",
                Exit::SendOverAStorelessStore,
                crate::state::STORE_UNAVAILABLE,
                AuditedCall::store_unavailable,
                OUTCOME_UNAVAILABLE,
            ),
            (
                "a create over a store it could not reach",
                Exit::CreateOverAStorelessStore,
                crate::state::STORE_UNAVAILABLE,
                AuditedCall::store_unavailable,
                OUTCOME_UNAVAILABLE,
            ),
            (
                "a send whose code could not be drawn",
                Exit::SendWithAnUnreadableCodeSource,
                "the activation code could not be generated",
                AuditedCall::failed_to_serve,
                OUTCOME_FAILED,
            ),
        ];

        for (case, exit, sentence, assemble, outcome) in rows {
            let answer = answered(&exit, &driven, &arn, &ctx).await;
            assert_eq!(
                answer.as_deref(),
                Ok(sentence),
                "case {case:?}: expected the modelled InternalServerException worded \
                 {sentence:?}, got {answer:?}"
            );

            let mut audited = AuditedCall::attempt("SendActivationCode", &driven.parts);
            let worded = assemble(&mut audited, sentence);
            assert_eq!(
                worded.message, sentence,
                "case {case:?}: expected the message {sentence:?}, got {:?}",
                worded.message
            );
            assert_eq!(
                audited.outcome, outcome,
                "case {case:?}: expected the outcome {outcome:?}, got {:?}",
                audited.outcome
            );
        }
    }
}
