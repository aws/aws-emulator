// SPDX-License-Identifier: CC0-1.0

//! The `Task` state whose `Resource` names an ACTIVITY: the task it schedules for a
//! worker to claim, the members it reads before scheduling one, and what a member it
//! could not read answers with.
//!
//! One concern of the interpreter, held in a file of its own beside the rest of the walk
//! ([`super`]); the `Task` state whose work this emulator PERFORMS is
//! [`Interpreter::task_state`], which hands this one the states it is for.

use super::*;

/// The names this concern reads out of the state tree, which sits one level further out
/// than the walk's own module ([`crate::state`]).
use crate::state::{jsonata, names_an_activity, EventDetails, EVENT_ACTIVITY_SCHEDULED};

impl Interpreter<'_> {
    /// A `Task` state whose `Resource` names an ACTIVITY: the state SCHEDULES a task
    /// for that activity and the walk suspends, because what happens next is a
    /// worker's reply.
    ///
    /// "An activity is a worker — a program — that you host", which "polls Step
    /// Functions using the GetActivityTask API action and responds using SendTask*
    /// API actions": the task carries the state's effective input, and the state's
    /// own `TimeoutSeconds`/`HeartbeatSeconds` bound how long it may stay
    /// outstanding. A `Resource` naming any OTHER work is the service-integration
    /// call [`Interpreter::task_state`] makes, which is what hands this one the
    /// states it is for.
    ///
    /// A walk CONTINUING from a worker's reply to this state's task applies that reply
    /// here instead of suspending: the reply is the state's result, so the state's own
    /// result-side data flow places it and the walk goes on to its `Next`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn activity_task_state(
        &mut self,
        name: &str,
        state: &Map<String, Value>,
        language: &'static str,
        raw: &Value,
        effective: Value,
        context: &Value,
        at: Duration,
    ) -> Result<StateStep, Fault> {
        let resource = task_resource(state);
        if !names_an_activity(resource) {
            return Err(runtime(format!(
                "state '{name}' invokes '{}', a service integration this emulator does not make, \
                 so nothing was run for it",
                echoed(resource)
            ))
            .at(at));
        }
        // WHICH execution waits at the task is what the state's nesting decides, and this
        // is where that difference lives.
        //
        // An INLINE `Map` iteration and a `Parallel` BRANCH are concurrent units of THIS
        // execution: "GetActivityTask … retrieve a task … which has been scheduled for
        // execution by a running state machine" says nothing about where in the
        // definition the state sits, so the task is queued under its activity whichever
        // unit reached it, this execution waits at it, and the frames the suspension
        // records are what the continuation re-enters the unit through ([`ParkedFrame`]).
        // The unit is then neither finished nor failed: what happens next is the worker's
        // reply, which carries it on.
        //
        // A DISTRIBUTED `Map` is different: "Step Functions starts a child workflow
        // execution for each item", so the item's states are a CHILD EXECUTION's and the
        // task one of them schedules suspends that child
        // ([`Interpreter::suspended_item`]) rather than this execution. Such a child
        // waits at the ONE task its own item scheduled, which is what the Map Run reports
        // for the item ([`Interpreter::suspends_a_child`]); a task its item scheduled
        // deeper in — inside a `Parallel` branch or a `Map` of the child's own — is not
        // one this emulator holds that child at, so the state is not run rather than run
        // as though a worker had already answered.
        if self.unheld.is_some() && !self.suspends_a_child() {
            return Err(runtime(format!(
                "state '{name}' schedules an activity task nested inside the item of a \
                 'DISTRIBUTED' 'Map', which this emulator does not wait at, so nothing was run \
                 for it"
            ))
            .at(at));
        }
        // One execution waits at ONE unit of work PER CONCURRENT UNIT that reached some:
        // "the branches [of a `Parallel`] run concurrently", so a branch that enters this
        // state schedules its task whatever a sibling branch is doing, and a worker
        // polling that activity is handed it ([`Interpreter::run_branches`]). What is
        // bounded is how many of them one execution may hold at once
        // ([`MAX_OUTSTANDING_WORK`]), because the branch counts of nested `Parallel`
        // states multiply. A walk already PARKED at a run-a-job job is the one
        // combination left out: that job is polled through a record of the execution's
        // own, which holds one.
        if !self.suspends_a_child()
            && (self.parked.is_some()
                || self.waiting.len() + self.refreshed.len() >= MAX_OUTSTANDING_WORK)
        {
            return Err(runtime(format!(
                "state '{name}' schedules an activity task while this execution is already \
                 waiting at work this emulator cannot hold beside it, so nothing was run for it"
            ))
            .at(at));
        }
        // The attempts the state has spent so far: what the task this walk is CONTINUING
        // from reports as spent between its retriers, and none for the entry that
        // schedules the state's first attempt. The reads below SPEND one of them each
        // time a retrier answers for a member they could not read, so the budget is
        // carried forward from here rather than restarted.
        let mut spent_reading: Vec<u64> = self
            .callback_reply
            .as_ref()
            .filter(|reply| reply.state_name == name)
            .map(|reply| reply.retries_taken.clone())
            .unwrap_or_default();
        // Which ATTEMPT at this state the members below are read on: it is what they
        // read through `$$.State.RetryCount`, so the context each attempt is evaluated
        // against carries the attempts spent before it — exactly as the context of an
        // attempt a walk performs itself does ([`Interpreter::with_retries`]).
        //
        // A member that could not be read is the ATTEMPT's failure, so a retrier of the
        // state's `Retry` that names it has the next attempt read the members again,
        // after the interval it declares: the attempt that then succeeds schedules the
        // state's activity task as any first attempt does, and the error handling the
        // state declares answers for the failure only once its retriers are spent. Both
        // bounds are read from the state's effective INPUT, which is what their `*Path`
        // forms are reference paths into — not from the `Parameters` document built
        // beside them; "Parameters ... Used to create a collection of key-value pairs
        // that will be passed as input" — `Arguments` in JSONata — IS what the worker is
        // handed, and without one the state's effective input is.
        //
        // Each re-attempt is charged ONE of the execution's history events, exactly as
        // the walk's own retry loop charges one ([`Interpreter::retry_loop`]): a
        // definition cannot ask for more attempts than the execution's history carries,
        // so a `MaxAttempts` a caller writes cannot drive the evaluation of this state's
        // members for ever, and a state whose retriers reach that quota ends on the
        // quota's own failure.
        //
        // An attempt that could not READ a member records no event of its own: the state
        // is ENTERED once, below, and a member that could not be read is reported by the
        // event the state is LEFT by — which is the one event this service writes for
        // such a failure wherever it answers for one ([`Interpreter::caught_field_failure`],
        // whose catcher records the exit alone). So the entry of the attempt that read its
        // members is the state's, and the scheduling that follows is that attempt's.
        let mut at = at;
        let mut entered = with_retry_count(
            context,
            spent_reading.iter().copied().fold(0, u64::saturating_add),
        );
        let (timeout_seconds, heartbeat_seconds, input) = loop {
            let read = self
                .task_seconds(state, language, "TimeoutSeconds", &effective, &entered)
                .and_then(|timeout| {
                    let heartbeat =
                        self.task_seconds(state, language, "HeartbeatSeconds", &effective, &entered)?;
                    let input = self.task_request(state, language, &effective, &entered)?;
                    Ok((timeout, heartbeat, input))
                });
            match read {
                Ok(read) => break read,
                Err(failure) => match retrier_for(state, &failure, &spent_reading) {
                    Some((retrier, delay)) => {
                        if self.events_left == 0 {
                            return Err(history_limit_exceeded().at(at));
                        }
                        self.events_left -= 1;
                        at = at.saturating_add(delay);
                        spend_attempt(&mut spent_reading, retrier);
                        entered = with_retry_count(
                            context,
                            spent_reading.iter().copied().fold(0, u64::saturating_add),
                        );
                    }
                    None => {
                        return self.caught_field_failure(
                            name, state, language, raw, &effective, failure, &entered, at,
                        )
                    }
                },
            }
        };
        let attempts = spent_reading.iter().copied().fold(0, u64::saturating_add);
        let context = &entered;
        // The state has been ENTERED — its own members have been read and its input
        // built — so its entry is recorded here, before anything the SCHEDULING of its
        // task can fail at: a state that failed at the queue it was to be scheduled
        // under still entered, and the history of such a run holds that entry.
        self.push_entered("TaskStateEntered", name, at, raw);
        // "GetActivityTask ... used by workers to retrieve a task (with the specified
        // activity ARN) which has been scheduled for execution by a running state
        // machine": the task is queued UNDER the activity, so a `Resource` naming one
        // this emulator does not hold names no queue a worker could ever poll. Nothing
        // is scheduled for it and the state fails, rather than the execution waiting
        // for a worker that can never be handed the task. Asked once the state's own
        // members have been read, so a definition whose task could not be BUILT reports
        // that instead.
        if !self.tasks.activity(resource) {
            return Err(runtime(super::activity_does_not_exist(resource)).at(at));
        }
        self.push("ActivityScheduled", name, at);
        // Something has already CLOSED this state's task, so the walk applies that
        // outcome here instead of suspending again: a worker's `SendTaskSuccess` is the
        // task's result — "the JSON output of the task" — and a `SendTaskFailure`, or the
        // closure of a bound the state declared, is the task's failure. The steps up to
        // here are what the call that suspended the walk already recorded, which is what
        // [`Resumed::index`] marks.
        let succeeded = match &self.reply {
            Some(reply) if reply.state_name == name => self.reply.take(),
            _ => None,
        };
        let closed = match &self.callback_reply {
            Some(reply) if reply.state_name == name => self.callback_reply.take(),
            _ => None,
        };
        // What this state's retriers have already spent on the task that was answered,
        // which is what decides whether one of them has an attempt left for it.
        let spent: Vec<u64> = closed
            .as_ref()
            .map(|reply| reply.retries_taken.clone())
            .unwrap_or_default();
        let answered = succeeded
            .map(|reply| (Ok(reply.result), false))
            .or_else(|| {
                closed.map(|reply| {
                    // The names the closure this reply reports answers to travel with the
                    // failure itself, so the state's retriers and its catchers are matched
                    // against the same set ([`Failure::also_answering`]).
                    let outcome = reply
                        .outcome
                        .map_err(|failure| failure.also_answering(reply.also_answers));
                    (outcome, reply.by_the_clock)
                })
            });
        if let Some((outcome, by_the_clock)) = answered {
            self.resumed = Some(Resumed {
                index: self.steps.len(),
                at,
            });
            let result = match outcome {
                Ok(result) => result,
                // The failure is the `Task` state's own, so the state answers for it
                // exactly as it answers for a failed integration call: a retrier of its
                // `Retry` that names the error makes the next attempt, else the FIRST
                // catcher of its `Catch` that names it takes the execution on at its
                // `Next` with the error output, and with neither the failure is the
                // execution's ([`Interpreter::catch_or_fail`]).
                Err(failure) => {
                    self.push_detailed(
                        activity_closure(by_the_clock),
                        name,
                        at,
                        EventDetails::of_failure(
                            failure.error.clone(),
                            failure.cause.clone(),
                        ),
                    );
                    // "Retry […] an array of objects, called retriers": the first one
                    // that names the error and has an attempt left decides, and the
                    // interval it declares is how long after this closure the next
                    // attempt is scheduled for. That attempt is THIS state run again, so
                    // its own members are evaluated AGAIN — against the context of the
                    // attempt being made, which is what `$$.State.RetryCount` reports —
                    // and the task it schedules carries the document that evaluation
                    // built: an attempt-dependent payload therefore differs between
                    // attempts, exactly as it does for an attempt a walk performs itself.
                    if let Some((retrier, delay)) = retrier_for(state, &failure, &spent) {
                        let next = at.saturating_add(delay);
                        let mut taken = spent;
                        spend_attempt(&mut taken, retrier);
                        let making = with_retry_count(context, attempts.saturating_add(1));
                        let attempt = self
                            .task_seconds(state, language, "TimeoutSeconds", &effective, &making)
                            .and_then(|timeout| {
                                let heartbeat = self.task_seconds(
                                    state,
                                    language,
                                    "HeartbeatSeconds",
                                    &effective,
                                    &making,
                                )?;
                                let input =
                                    self.task_request(state, language, &effective, &making)?;
                                Ok((timeout, heartbeat, input))
                            });
                        let (timeout_seconds, heartbeat_seconds, input) = match attempt {
                            Ok(read) => read,
                            // A member the attempt could not read is the failure of the
                            // state that was reading it, which its own `Catch` answers
                            // for exactly as it answers for one the first attempt could
                            // not read.
                            Err(failure) => {
                                return self.caught_field_failure(
                                    name, state, language, raw, &effective, failure, context, at,
                                )
                            }
                        };
                        self.push(EVENT_ACTIVITY_SCHEDULED, name, next);
                        self.waiting.push(ScheduledActivity {
                            activity_arn: Some(resource.to_string()),
                            token: None,
                            state_name: name.to_string(),
                            input: self.echo(&input),
                            raw_input: raw.clone(),
                            at: next,
                            timeout_seconds,
                            heartbeat_seconds,
                            // The budget is the STATE's: this attempt carries what every
                            // attempt before it spent, so the retrier runs out rather
                            // than restarting at each answer.
                            retries_taken: taken,
                            // The concurrent states this task is nested inside are
                            // contributed by the states that enclose it, as the walk
                            // leaves each of them ([`Interpreter::run_branches`]).
                            frames: Vec::new(),
                            // And the scope this state reads when the reply carries the
                            // execution on ([`ScheduledActivity::variables`]).
                            variables: self.variables.clone(),
                        });
                        return Ok(StateStep {
                            value: input,
                            at: next,
                            next: Next::Suspended,
                        });
                    }
                    return self.catch_or_fail(
                        (name, "TaskStateExited"),
                        state,
                        language,
                        raw,
                        &effective,
                        failure,
                        context,
                        at,
                    );
                }
            };
            self.push("ActivitySucceeded", name, at);
            let value = self
                .produced(state, language, raw, &effective, Some(result), context, true)
                .map_err(|failure| failure.at(at))?;
            self.push_exited("TaskStateExited", name, at, &value);
            let next = self.next_of(state).map_err(|failure| failure.at(at))?;
            return Ok(StateStep { value, at, next });
        }
        let scheduled = ScheduledActivity {
            activity_arn: Some(resource.to_string()),
            // An activity's task is queued for a worker to claim, and the token that
            // names it is minted when the store queues it.
            token: None,
            state_name: name.to_string(),
            input: self.echo(&input),
            raw_input: raw.clone(),
            at,
            timeout_seconds,
            heartbeat_seconds,
            // An activity's task is answered by a worker rather than by a walk, so its
            // retriers are spent by the store ([`ActivityTask::retries_taken`]) from the
            // budget this attempt has already spent: none for a first attempt, and the
            // attempts a retrier spent on a member this state could not read.
            retries_taken: spent_reading,
            // The concurrent states this task is nested inside are contributed by the
            // states that enclose it, as the walk leaves each of them
            // ([`Interpreter::run_branches`]).
            frames: Vec::new(),
            // And the scope this state reads when the reply carries the execution on
            // ([`ScheduledActivity::variables`]).
            variables: self.variables.clone(),
        };
        // Which execution waits at it: the CHILD workflow execution, for a task a
        // Distributed Map's item scheduled — the item's states are that child's, so the
        // child is what the worker's reply carries on — and this execution for every
        // other task.
        match self.suspends_a_child() {
            true => self.suspended_item = Some(scheduled),
            false => self.waiting.push(scheduled),
        }
        Ok(StateStep {
            value: input,
            at,
            next: Next::Suspended,
        })
    }

    /// Whether the activity task the state being walked schedules suspends a CHILD
    /// workflow execution of a Distributed `Map` rather than this execution.
    ///
    /// "Step Functions starts a child workflow execution for each item": the states of
    /// such an item are that child's, which is exactly what the walk records into a
    /// history of its own ([`Interpreter::unheld`]) — so a task one of them schedules is
    /// the CHILD's to wait at. The item's own state list is walked one level inside the
    /// `Map` state, which is one level inside the definition: a task deeper than that is
    /// nested inside a `Parallel` state or another `Map` of the item's own, which this
    /// emulator does not wait at ([`Interpreter::activity_task_state`]).
    pub(crate) fn suspends_a_child(&self) -> bool {
        self.unheld.is_some() && self.map_depth == 1 && self.depth == 1
    }

    /// A `Task` state's `TimeoutSeconds` or `HeartbeatSeconds`, from the literal
    /// member or from the `<member>Path` reference path into the state's input.
    ///
    /// Both are "a positive integer" of seconds where the DEFINITION states one, so a
    /// value that is not one is a defect in the definition rather than a bound to be
    /// guessed at, and so is one above the largest window the language documents
    /// ([`MAX_WINDOW_SECONDS`]). A figure the `*Path` form RESOLVED is held to the range
    /// the service states for a resolved one instead ([`WINDOW_SECONDS_RANGE`]), whose
    /// lowest figure is zero: a window of no seconds at all is a bound the work is
    /// scheduled under — it closes as soon as the work is picked up — rather than a
    /// refusal of the state, and only a figure BELOW the range fails it. It is reported
    /// under the member the DEFINITION wrote — `HeartbeatSecondsPath` where the
    /// definition carries that — because the two forms are alternatives and naming the
    /// one it does not carry points a reader at the wrong field.
    ///
    /// A value a `*Path` member selected that is not a whole number at all cannot be
    /// read as the integer the member holds, which is a different failure from a whole
    /// number the member does not allow: it is reported as the parse failure it is,
    /// naming the reference path the definition wrote and the value that path selected
    /// ([`parameter_not_a_long`]). A whole number that WAS read and sits outside the
    /// range the language publishes for the member is told that range instead
    /// ([`outside_published_range`]).
    pub(crate) fn task_seconds(
        &self,
        state: &Map<String, Value>,
        language: &'static str,
        member: &str,
        input: &Value,
        context: &Value,
    ) -> Result<Option<u64>, Failure> {
        let path_member = format!("{member}Path");
        let (wrote, reference, declared) = match (state.get(member), state.get(path_member.as_str()))
        {
            (Some(declared), _) => (
                member.to_string(),
                None,
                self.literal(language, declared, member, input, context)?,
            ),
            (None, Some(Value::String(path))) => (
                path_member.clone(),
                Some(path.clone()),
                Some(member_path_value(&path_member, path, input, context).map_err(runtime)?),
            ),
            (None, Some(other)) => {
                return Err(runtime(format!(
                    "'{path_member}' must be a JSONPath string, not {other}"
                )))
            }
            (None, None) => return Ok(None),
        };
        let value = declared.unwrap_or(Value::Null);
        // The smallest figure the member admits, which is NOT the same for the two forms
        // the language spells it in: the member the definition STATES is documented as "a
        // positive integer" of seconds, while the `*Path` form is held to the range the
        // service states for a RESOLVED figure — `0` upwards
        // ([`WINDOW_SECONDS_RANGE`], the range the diagnosis of an out-of-range one
        // quotes) — so a window the execution's own data resolves to none at all is a
        // bound the work is scheduled under rather than a refusal of the state.
        let lowest = match reference.is_some() {
            true => WINDOW_SECONDS_RANGE.0,
            false => 1,
        };
        match value.as_u64() {
            Some(seconds) if (lowest..=MAX_WINDOW_SECONDS).contains(&seconds) => Ok(Some(seconds)),
            // Every other value is one the member cannot be READ as the bounded whole
            // number of seconds it holds: a value of another JSON type, one carrying a
            // fraction, one the form it was written in does not allow (a negative one,
            // and zero where the definition STATED it), and one ABOVE the largest window
            // the language documents ([`MAX_WINDOW_SECONDS`]),
            // which is no span this service could ever close — so a state that resolved
            // one fails for it rather than waiting at a window nothing closes.
            //
            // Which diagnosis says so follows from WHERE the value came from and from
            // whether the member could be read from it at all: a value a REFERENCE PATH
            // resolved that is no whole number could not be PARSED as the member's long,
            // which is reported naming the path and the value that path selected
            // ([`parameter_not_a_long`]); one that WAS read and sits outside the range
            // the language publishes for the member is told that range
            // ([`outside_published_range`]); and a figure the definition STATED, like a
            // resolved figure inside the range the member still does not allow, is
            // reported as the value the member cannot take.
            _ => {
                let out_of_range = outside_published_range(&wrote, &value, WINDOW_SECONDS_RANGE);
                match (reference, out_of_range) {
                    (Some(_), Some(refusal)) => Err(runtime(refusal)),
                    (Some(path), None) if !is_whole_number(&value) => {
                        Err(runtime(parameter_not_a_long(&wrote, &path, &value)))
                    }
                    _ => Err(self.invalid_field_value(
                        language,
                        state.get(wrote.as_str()),
                        &wrote,
                        POSITIVE_SECONDS,
                        &value,
                    )),
                }
            }
        }
    }

    /// What a `Task` state answers a FIELD of its own it could not read with: the
    /// state's own `Catch`, exactly as it answers a failure of its work with.
    ///
    /// A field is read while the state is being EXECUTED, so a field that could not be
    /// read is that STATE's error and the state's own error handling answers for it: an
    /// expression that misevaluated in one ([`QUERY_EVALUATION_ERROR`]) is as ordinary
    /// an error of the state as the failure of the work the field would have bounded,
    /// and only an error no catcher names ends the execution. [`RUNTIME_ERROR`] is
    /// carried through unanswered whatever the state declares, because no retrier or
    /// catcher matches it ([`errors_match`]).
    ///
    /// The state is ENTERED first, because it was: the event a catcher leaves it by
    /// pairs with the one it was entered at, which is also the event the diagnosis names.
    ///
    /// It is the `Catch` half alone that answers here, because this is the path of a task
    /// an activity's WORKER answers: such a task's retriers are spent by the store as
    /// each attempt's task closes ([`ActivityTask::retries_taken`]), so the
    /// walk runs no retry loop around it to re-run the field read in. The task whose work
    /// this emulator performs itself reads its fields INSIDE that loop
    /// ([`Interpreter::task_state`]), where a `Retry` answers for them as well.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn caught_field_failure(
        &mut self,
        name: &str,
        state: &Map<String, Value>,
        language: &'static str,
        raw: &Value,
        effective: &Value,
        failure: Failure,
        context: &Value,
        at: Duration,
    ) -> Result<StateStep, Fault> {
        self.push_entered("TaskStateEntered", name, at, raw);
        self.catch_or_fail(
            (name, "TaskStateExited"),
            state,
            language,
            raw,
            effective,
            failure,
            context,
            at,
        )
    }

    /// What a FIELD of a state whose value is of a kind the language does not accept
    /// there reports: the field, what it must carry, and the value found.
    ///
    /// A JSONata field's value is what the expression written IN it produced, so a
    /// value the field cannot take is that expression misevaluating — the language's own
    /// query-evaluation failure, diagnosed under the field it is written in, which a
    /// definition's `Retry` and `Catch` may answer for by that name
    /// ([`super::super::jsonata::invalid_value`]). A field carrying a literal, and one
    /// a JSONPath `*Path` read out of the state's data, is reported under the member the
    /// definition wrote ([`referenced_value_must_be`]).
    pub(crate) fn invalid_field_value(
        &self,
        language: &'static str,
        node: Option<&Value>,
        field: &str,
        must_be: &str,
        value: &Value,
    ) -> Failure {
        if language == JSONATA {
            if let Some(refusal) = node
                .and_then(|node| jsonata::invalid_value(node, field, must_be, value))
            {
                return jsonata_failure(refusal);
            }
        }
        runtime(referenced_value_must_be(field, must_be, value))
    }

    /// What a FIELD of a state whose value is of the kind the language accepts there
    /// but which the field could not READ reports: `diagnosis`, the service's own
    /// sentence about that field.
    ///
    /// It is the same two classes [`Interpreter::invalid_field_value`] answers in — a
    /// JSONata field's failure is the language's own query-evaluation failure, located
    /// at the field the expression is written in, and every other field's is the
    /// service's run-time failure — and the DIAGNOSIS is the one sentence either way,
    /// because what could not be read is the same thing whichever language the state is
    /// written in.
    pub(crate) fn unreadable_field_value(
        &self,
        language: &'static str,
        node: Option<&Value>,
        field: &str,
        diagnosis: String,
    ) -> Failure {
        if language == JSONATA {
            if let Some(refusal) = node.and_then(|node| {
                jsonata::unreadable_value(node, field, diagnosis.clone())
            }) {
                return jsonata_failure(refusal);
            }
        }
        runtime(diagnosis)
    }
}
