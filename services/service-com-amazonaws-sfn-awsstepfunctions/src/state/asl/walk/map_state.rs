// SPDX-License-Identifier: CC0-1.0

//! The `Map` state's own walk: how one state reads its items, runs them and reports the
//! Map Run a DISTRIBUTED one starts.
//!
//! One concern of the interpreter, held in a file of its own beside the rest of the walk
//! ([`super`]); the items themselves are run by [`crate::state::asl::map_items`].

use super::*;

impl Interpreter<'_> {
    /// Whether a Map Run THIS state starts is one the clock can hold the execution at:
    /// the entry that carries such a run on re-enters the `Map` state itself, through the
    /// concurrent states it sits inside ([`ParkedMapRun::frames`]).
    ///
    /// A state inside the ITERATION of another `Map` state is not one of those: the
    /// iteration is a unit of this walk that the clock cannot re-enter — nothing records a
    /// frame for it — so a run such a state starts is run to its outcome by the walk that
    /// started it, exactly as every Map Run was before the hold existed. What a state at
    /// the top level and a state inside a `Parallel` branch start IS held, which is what
    /// the frames a suspended record carries re-enter.
    fn holds_its_map_run(&self) -> bool {
        self.map_depth == 0
    }

    /// Whether THIS entry into the `Map` state `name` is the one the CLOCK makes to carry
    /// the Map Run that state already started on ([`ParkedMapRun`]).
    ///
    /// Such an entry re-enters the state the walk that suspended it entered: what it adds
    /// to the history begins where the run's items are known, because everything up to
    /// there is already recorded ([`Resumed`]). Every other continuation of an execution —
    /// a worker's reply, a job that ended, a redrive — is a different entry and answers
    /// `false`.
    fn continues_this_map_run(&self, name: &str) -> bool {
        self.continues_this_state(name)
    }

    /// `failure`, raised at `at`, with the event the state records for having FAILED
    /// written first.
    ///
    /// RECORDED: a `Map` state that fails on a field OF ITS OWN — one whose value it reads
    /// before it iterates anything, its `MaxConcurrency` and either form of its
    /// tolerated-failure threshold — records its own failure event, so the history
    /// attributes the failure to the state that raised it rather than leaving the
    /// execution's failure to be read as nobody's. The event the evaluation's own failure
    /// writes is placed in FRONT of it, where the evaluation happened
    /// ([`Interpreter::push_evaluation_failure`]).
    fn own_field_failure(
        &mut self,
        name: &str,
        at: Duration,
        failure: crate::state::asl::Failure,
    ) -> Fault {
        self.push(crate::state::EVENT_MAP_STATE_FAILED, name, at);
        failure.at(at)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn map_state(
        &mut self,
        name: &str,
        state: &Map<String, Value>,
        language: &'static str,
        raw: Value,
        effective: Value,
        context: &Value,
        at: Duration,
    ) -> Result<StateStep, Fault> {
        self.push_entered("MapStateEntered", name, at, &raw);
        // A `Map` state inside the turn of another `Map`'s item records a Map Run of its
        // own, reads the dataset its `ItemReader` names and runs items of its own, so
        // from here that turn may no longer hand a call over and be put down: what this
        // state has already done would be undone with it
        // ([`Interpreter::perform_call`]). The ITEMS of this state are a turn each, and
        // each of those sets its own ([`super::map_items`]).
        self.probing = None;
        let (processor, distributed) = map_processor(name, state).map_err(|failure| failure.at(at))?;
        // "ExecutionType — the execution type [...] its child workflow executions run
        // as": the children of a Distributed Map run as the type that member names, and
        // as the type of the state machine the processor is written in where it names
        // none — the same resolution `DescribeStateMachine` reports for the labeled
        // state machine ARN of this `Map` state. It is what the resource type of each
        // child's own ARN is ([`crate::state::child_execution_arn`]). The two values the
        // language defines are matched exactly, which is all a definition can carry: a
        // value outside them is refused when the definition is created
        // ([`super::diagnose`]).
        let express_children = processor
            .get("ProcessorConfig")
            .and_then(|config| config.get("ExecutionType"))
            .and_then(Value::as_str)
            .map_or(self.express, |named| {
                named == crate::state::STATE_MACHINE_TYPE_EXPRESS
            });
        let (processor_states, processor_start) =
            states_of(processor, &format!("the 'ItemProcessor' of state '{name}'"))
                .map_err(|failure| failure.at(at))?;
        // "A user-defined or an auto-generated string that identifies a Map state":
        // the field the Map Run's own ARN carries, the field the ARN of the CHILD state
        // machine the Map Run runs carries, and the field the ARN of every child
        // execution it starts carries too — so one reading
        // ([`crate::state::map_run_identity::map_state_label`]) serves them all.
        let label = crate::state::map_run_identity::map_state_label(
            &self.machine_name,
            name,
            state.get("Label").and_then(Value::as_str),
        );
        // Which DISTRIBUTED Map state of this walk this one is, in ENTRY order: the Map
        // Run it starts is recorded once its items are done, and the list it goes in is
        // read in this order rather than that one. An inline `Map` starts no Map Run, so
        // it takes no place in that list and is not counted here.
        let entered = self.map_runs_entered;
        // And WHICH entry into a state of this label it is, which is what the Map Run
        // the attempt being continued already started is matched by: a Distributed Map
        // nested inside another is entered once per outer item, and each of those
        // entries is a Map Run of its own.
        let occurrence = self
            .map_runs_entered_by_label
            .get(&label)
            .copied()
            .unwrap_or(0);
        if distributed {
            self.map_runs_entered = self.map_runs_entered.saturating_add(1);
            self.map_runs_entered_by_label
                .insert(label.clone(), occurrence.saturating_add(1));
        }
        // "ItemBatcher — specifies how to batch the items": a state that declares one
        // hands each iteration a BATCH of its items rather than one item, and the
        // `ItemSelector` is applied to each item on the way into its batch.
        let batcher = state.get("ItemBatcher");
        let mut concurrency = match self.map_concurrency(state, language, &effective, context) {
            Ok(concurrency) => concurrency,
            Err(failure) => return Err(self.own_field_failure(name, at, failure)),
        };
        // Each form of the state's tolerated-failure threshold, held to the range its
        // member publishes as the state is entered ([`Interpreter::threshold_member`]): a
        // figure outside it is no threshold the run's failures can be weighed against, so
        // the state fails for it rather than running under one of this emulator's
        // choosing.
        let read_count = self.threshold_member(
            state,
            language,
            TOLERATED_COUNT_MEMBER,
            None,
            &effective,
            context,
        );
        let mut tolerated_count = match read_count {
            Ok(counted) => counted as u64,
            Err(failure) => return Err(self.own_field_failure(name, at, failure)),
        };
        let read_percentage = self.threshold_member(
            state,
            language,
            TOLERATED_PERCENTAGE_MEMBER,
            Some(MAX_TOLERATED_PERCENTAGE),
            &effective,
            context,
        );
        let mut tolerated_percentage = match read_percentage {
            Ok(percentage) => percentage,
            Err(failure) => return Err(self.own_field_failure(name, at, failure)),
        };

        // A Distributed Map "starts a Map Run", a resource of its own, so the Map Run
        // this state runs as is resolved AS THE STATE IS ENTERED: its items' own
        // results are written under its id ([`crate::state::result_writer`]) and the
        // state's output names its ARN, so neither can wait for the store to mint one.
        // A walk CONTINUING an attempt is handed the Map Run that attempt already
        // started ([`Tasks::map_run`]), which keeps the ARN a client is holding.
        let mut resumed = match distributed {
            true => self.tasks.map_run(occurrence, &label),
            false => None,
        };
        // A Map Run a caller has RECONFIGURED goes on working under what they wrote:
        // "updates an in-progress Map Run's configuration to include changes to the
        // settings that control maximum concurrency and Map Run failure", so an entry that
        // carries such a run on reads those three settings off the RECORD rather than off
        // the definition that started it — what they govern is the items the run has still
        // to work on and the failures it has still to weigh. The definition decides them
        // for the entry that STARTS a run, which is the only entry no record answers.
        if let Some(resumed) = &resumed {
            // A figure at or below zero is `MaxConcurrency`'s own "no limit", which is how
            // the plan carries one ([`MapPlan::concurrency`]); a state that declared none
            // is reported as the largest value the member holds, which the ceiling the run
            // works under bounds just the same ([`admitted_at_once`]).
            concurrency = usize::try_from(resumed.max_concurrency).unwrap_or(0);
            tolerated_count = u64::try_from(resumed.tolerated_failure_count).unwrap_or(0);
            tolerated_percentage = f64::from(resumed.tolerated_failure_percentage);
        }
        // What the run REPORTS as its limit: the figure its own record carries for a run a
        // caller configured — "the maximum number of child workflow executions that can be
        // specified to run in parallel for the Map Run" is what they named, and the
        // read-back reports that figure — and the state's own reading of `MaxConcurrency`
        // for a run this entry starts ([`crate::state::reported_max_concurrency`]).
        let reported_concurrency = match &resumed {
            Some(resumed) => resumed.max_concurrency,
            None => crate::state::reported_max_concurrency(
                i64::try_from(concurrency).unwrap_or(i64::MAX),
            ),
        };
        let mut map_run_arn = match &resumed {
            Some(resumed) => resumed.arn.clone(),
            None => self.fresh_map_run_arn(&label),
        };
        // "ResultWriter — specifies the Amazon S3 location where Step Functions writes
        // all child workflow execution results": the results it writes are a MAP RUN's,
        // and an inline `Map` starts none — so a state that declares one without a
        // DISTRIBUTED processor describes a dataset there is no run to write, and the
        // state is not run for it rather than run as though the member were not there.
        if !distributed && state.contains_key("ResultWriter") {
            return Err(runtime(format!(
                "the 'Map' state '{name}' carries a 'ResultWriter', which writes the results of a \
                 Map Run, while its processor declares no 'DISTRIBUTED' mode and so starts no Map \
                 Run, so nothing was run for it"
            ))
            .at(at));
        }
        // A DISTRIBUTED `Map` "starts a Map Run", a resource of its own, and the parent
        // execution's history is where that run is named: its items run as CHILD
        // workflow executions with histories of their own, so what the parent records
        // about the fan-out is the RUN rather than the states inside it. ONE pair of
        // events per ATTEMPT at the state — recorded where that attempt's ITEMS are known,
        // and closed once it has reached its outcome — because each attempt of a retried
        // state is a Map Run in its own right, which is also what the records this state
        // stores report ([`StartedMapRun`]). An inline `Map` starts no Map Run and writes
        // neither event.
        //
        // Whether the attempt being made has started its run yet: the members that say
        // WHICH items the run is over are read first ([`Interpreter::map_items`], the
        // `ItemReader` and the fields of its `ReaderConfig` among them), and an attempt
        // whose own members could not be read started no run at all — so nothing of one is
        // recorded for it, neither the event nor the record `ListMapRuns` answers from.
        let mut run_recorded = false;
        // "Step Functions starts a child workflow execution for each item": those
        // executions are started BY the service, as the state machine's own execution
        // role, so a role that may not start them is a Map Run that fails having
        // started NONE of them. Asked before the state's items are read, because
        // nothing of the run happens without that grant.
        if distributed {
            if let Some(failure) = self.child_start_denial() {
                // This path records the run and then LEAVES, so nothing after it reads
                // whether the run was recorded: the event and the record go together here.
                self.push_detailed(
                    crate::state::EVENT_MAP_RUN_STARTED,
                    name,
                    at,
                    crate::state::EventDetails {
                        map_run_arn: Some(map_run_arn.clone()),
                        ..crate::state::EventDetails::default()
                    },
                );
                self.map_runs.push((
                    entered,
                    StartedMapRun {
                        arn: map_run_arn.clone(),
                        label: label.clone(),
                        status: crate::state::MAP_RUN_STATUS_FAILED,
                        started_at: at,
                        stopped_at: at,
                        max_concurrency: reported_concurrency,
                        tolerated_failure_count: i64::try_from(tolerated_count)
                            .unwrap_or(i64::MAX),
                        tolerated_failure_percentage: tolerated_percentage as f32,
                        // Nothing was iterated and nothing was started: the run failed
                        // before its first child, which is what makes a missing grant
                        // tell apart from a granted one.
                        total_items: 0,
                        total_executions: 0,
                        items: Vec::new(),
                        children: Vec::new(),
                        // A run that failed on entry is working on nothing, so no child
                        // of it waits at anything and no child of it can be continued.
                        suspended: false,
                        processor_definition: None,
                    },
                ));
                self.closed_map_run(name, &map_run_arn, Some(&failure), at);
                self.push(crate::state::EVENT_MAP_STATE_FAILED, name, at);
                return self.catch_or_fail(
                    (name, "MapStateExited"),
                    state,
                    language,
                    &raw,
                    &effective,
                    failure,
                    context,
                    at,
                );
            }
        }

        // The tally belongs to the LAST attempt: a retried `Map` state resets it, so
        // what is reported is what the attempt the state ended on did.
        let mut tally = MapTally::default();
        // The frame of the record this state's own name: a walk CONTINUING an execution
        // whose iteration was waiting at an activity task re-enters the `Map` state the
        // task was scheduled inside, and this is where it picks up what that record kept
        // ([`ParkedFrame`]). It is taken once, by the first attempt: a later RETRY of this
        // state starts its items again, exactly as the service re-runs every iteration of
        // a retried `Map`.
        let mut resume = match self.resume_frames.first() {
            Some(frame) if frame.state_name == name => Some(self.resume_frames.remove(0)),
            _ => None,
        };
        // What this walk had handed over BEFORE this state: a branch of a `Parallel`
        // enclosing it can already be waiting at work of its own, which is no suspension
        // of THIS state ([`Interpreter::suspended_since`]).
        let handed_over = self.handed_over();
        // Where this state's results are written, for a Distributed Map that declares a
        // `ResultWriter`: the destination is read, and the results written, by the
        // attempt that produced them.
        let writer = match distributed {
            true => state.get("ResultWriter"),
            false => None,
        };
        // What the attempt the state ended on WROTE: the document the state puts out
        // for having written its results, which is not the results themselves.
        let mut written: Option<Value> = None;
        // How many items the attempt the state ended on iterated, which is what the Map
        // Run reports: every attempt reads the state's item source again, so the figure
        // belongs to the attempt rather than to the state.
        let mut total_items = 0usize;
        // And how many ITERATIONS it ran, which is one per child workflow execution: a
        // state that batches its items runs one iteration per batch.
        let mut total_executions = 0usize;
        // How the attempt BEFORE the one being run ended, and when the run it was working
        // started: "each attempt of a retried Distributed Map state is its own Map Run", so
        // an attempt whose failure the state's `Retry` answered for closes the run it was
        // working — under that failure, which is the run's own — and the attempt that
        // follows it starts a run of its own. `None` while the state is on its FIRST
        // attempt, which is the one the entry itself started a run for.
        let mut retried_after: Option<(Failure, Duration)> = None;
        let mut run_started_at = at;
        // How many of this state's attempts have ENDED, which is the position the run of
        // the attempt being made holds among the runs of this state's label.
        let mut attempts_ended = 0usize;
        let (outcome, end) = self.with_retries(state, at, &mut |me, at| {
            // The attempt before this one FAILED and is being retried: its Map Run is
            // closed with it, and this attempt runs as a Map Run of its own \u2014 a fresh
            // resource, with its own ARN, its own items and its own counts, which is what
            // lets a client tell which attempt processed which items.
            if let Some((failed, ended)) = retried_after.take() {
                me.closed_map_run(name, &map_run_arn, Some(&failed), ended);
                me.map_runs.push((
                    entered,
                    StartedMapRun {
                        arn: std::mem::take(&mut map_run_arn),
                        label: label.clone(),
                        status: crate::state::MAP_RUN_STATUS_FAILED,
                        started_at: run_started_at,
                        // The run ended where ITS attempt did: the interval the retrier
                        // declares is waited out after it, so the run this attempt starts
                        // begins that much later ([`Interpreter::with_retries`]).
                        stopped_at: ended,
                        max_concurrency: reported_concurrency,
                        tolerated_failure_count: i64::try_from(tolerated_count)
                            .unwrap_or(i64::MAX),
                        tolerated_failure_percentage: tolerated_percentage as f32,
                        total_items: i64::try_from(total_items).unwrap_or(i64::MAX),
                        total_executions: i64::try_from(total_executions).unwrap_or(i64::MAX),
                        // What THAT attempt's items did, which the tally still holds: the
                        // next attempt resets it as it runs its own
                        // ([`Interpreter::walk_map_items`]).
                        items: std::mem::take(&mut tally.items),
                        children: std::mem::take(&mut tally.children),
                        // The attempt ended, so no child of it is waiting at a task and
                        // nothing of it can be continued.
                        suspended: false,
                        processor_definition: None,
                    },
                ));
                attempts_ended += 1;
                // The run THIS attempt works: the one the execution already holds at that
                // position, for a walk CONTINUING the state — such a walk re-runs the
                // attempts the state has made, and each of them carries on the run it
                // started rather than starting another
                // ([`crate::state::map_runs::resumed`], which matches a run by its state's
                // label and its position among that label's runs) — and a fresh one for an
                // attempt nothing has run yet.
                resumed = me.tasks.map_run(occurrence + attempts_ended, &label);
                map_run_arn = match &resumed {
                    Some(resumed) => resumed.arn.clone(),
                    None => me.fresh_map_run_arn(&label),
                };
                run_started_at = at;
                // The run this attempt works is recorded once ITS items are known, exactly
                // as the first attempt's is.
                run_recorded = false;
            }
            // Every attempt at this state reads its item source again — a `Retry`
            // re-runs the state, and reading the dataset an `ItemReader` names is part
            // of what the state DOES — so a read that failed is this attempt's failure
            // and the next attempt reads it afresh.
            let read = me
                .map_items(name, state, language, &effective, context)
                .and_then(|items| match batcher {
                    None => Ok(items),
                    Some(batcher) => me.batched_items(
                        name, state, language, batcher, items, &effective, context,
                    ),
                });
            let items = match read {
                Ok(items) => items,
                // The state's items are read BEFORE any iteration of this attempt runs, so
                // a read that failed is the state failing with nothing iterated for it
                // ([`MapTally::before_any_iteration`]).
                Err(failure) => {
                    tally.before_any_iteration = true;
                    // A failure of the state's own MEMBERS — the fields of its reader and
                    // its item source, which say WHICH items a run would be over — is the
                    // interpreter's own run-time failure of the state ([`RUNTIME_ERROR`]),
                    // raised before the state could start a run at all: no Map Run of it
                    // exists, so nothing of one is recorded. Every other failure belongs to
                    // work the run was already doing — reading the dataset its members
                    // named is the RUN's own work, and fails under the reader's own error —
                    // so that run STARTED and is closed under the failure below.
                    if distributed && !run_recorded && failure.name() != RUNTIME_ERROR {
                        run_recorded = true;
                        me.push_detailed(
                            crate::state::EVENT_MAP_RUN_STARTED,
                            name,
                            at,
                            crate::state::EventDetails {
                                map_run_arn: Some(map_run_arn.clone()),
                                ..crate::state::EventDetails::default()
                            },
                        );
                    }
                    return (Err(failure), at);
                }
            };
            // The items of this attempt are known, so the Map Run it works has STARTED:
            // the event naming the run precedes the `MapStateStarted` of the attempt that
            // is iterating them, as it does for every attempt at the state.
            if distributed && !run_recorded {
                run_recorded = true;
                me.push_detailed(
                    crate::state::EVENT_MAP_RUN_STARTED,
                    name,
                    at,
                    crate::state::EventDetails {
                        map_run_arn: Some(map_run_arn.clone()),
                        ..crate::state::EventDetails::default()
                    },
                );
            }
            // Every attempt iterates those items, so every attempt writes its own
            // `MapStateStarted` — carrying "the size of the array for Map state
            // iterations". The event of a FAILURE is the STATE's rather than the
            // attempt's, and is recorded once after the last attempt.
            me.push_detailed(
                crate::state::EVENT_MAP_STATE_STARTED,
                name,
                at,
                crate::state::EventDetails {
                    length: Some(i32::try_from(items.len()).unwrap_or(i32::MAX)),
                    ..crate::state::EventDetails::default()
                },
            );
            // An entry the CLOCK made to carry this state's own Map Run on reports only
            // what FOLLOWS the run's items being known: the entry of this state, the start
            // of its Map Run, the `MapStateStarted` of this attempt and the entry of every
            // concurrent state around it are events the preserved history already holds,
            // written by the call that suspended the state — so they are what this walk
            // replayed on its way here rather than events of its own ([`Resumed`], which
            // the walk continuing a worker's reply marks the same way).
            if me.continues_this_map_run(name) && me.resumed.is_none() {
                me.resumed = Some(Resumed {
                    index: me.steps.len(),
                    at,
                });
            }
            let resume = resume.take();
            let plan = MapPlan {
                items: &items,
                raw_input: &raw,
                name,
                label: &label,
                states: processor_states,
                start_at: processor_start,
                selector: match batcher {
                    // A batched state's selector was spent on the items BEFORE they
                    // were placed in their batches, so the batch an iteration is handed
                    // is already the document it runs on.
                    Some(_) => None,
                    None => state.get("ItemSelector").or_else(|| state.get("Parameters")),
                },
                language,
                distributed,
                express_children,
                batched: batcher.is_some(),
                concurrency,
                tolerated_count,
                tolerated_percentage,
                // What the attempt being CONTINUED already ran each item as, for a
                // redrive: the items whose child execution succeeded are not run again.
                resumed: resumed.as_ref().map(|resumed| resumed.items.as_slice()),
                // And the iteration an answer to a worker's task re-enters this state
                // for, with what its siblings already produced.
                resume: resume.as_ref(),
            };
            // "The total number of items processed" is a count of the state's ITEMS, which
            // a batched state holds more of than it has iterations ([`item_total`]).
            total_items = crate::state::asl::map_items::item_total(&plan);
            total_executions = plan.items.len();
            // This attempt's own members read `$$.State.RetryCount`, so they are
            // evaluated with the context of the attempt they are on.
            let context = with_retry_count(context, me.retry_count);
            let (mut outcome, end) = me.run_map_items(&plan, &effective, &context, at, &mut tally);
            // An iteration's offset into the run is this walk's LOGICAL clock, which the
            // calls its states made do not advance — so an item whose work really took
            // time finished at an instant later than its offset says. Each child
            // execution's own offset is therefore raised to the span this walk has REALLY
            // spent, read ONCE here, before anything reports a child: the records the
            // store keeps and the results a `ResultWriter` writes are both derived from
            // this offset ([`Interpreter::settle`]), so they cannot disagree, and neither
            // reports a child as having stopped at an instant inside the work it did.
            let spent = crate::state::now()
                .duration_since(me.start)
                .unwrap_or_default();
            // An iteration that SUSPENDED has not finished, so the span this walk
            // really spent says nothing about it: what it reports is where it got to,
            // which is the offset its own task was scheduled at.
            for child in &mut tally.children {
                if child.waiting.is_none() {
                    child.finished_at = child.finished_at.max(spent);
                }
            }
            // An attempt one of whose items has not finished has produced NO result: the
            // state is still working on its items — a child waiting at an activity task of
            // its own, a child whose own work the clock has still to carry it through, and
            // the items a breached failure budget is holding back — so there is nothing to
            // write for them and the state has not succeeded. What it reached is reported
            // below, where the state suspends ([`ParkedMapRun`] for a DISTRIBUTED item's
            // child workflow execution, [`ParkedFrame`] for an INLINE iteration of this
            // execution's).
            let holds_its_run = me.holds_its_map_run();
            // A run whose attempt FAILED is over: the state settles it rather than waiting
            // for the children it started ([`Interpreter::map_state`]), so what the items
            // that ran produced is written for them here.
            let waits_for_a_child = outcome.is_ok()
                && tally.children.iter().any(|child| {
                    child.waiting.is_some()
                        || (holds_its_run && child.kept.is_none() && child.finished_at > spent)
                });
            if tally.suspended || (holds_its_run && tally.holding_back) || waits_for_a_child {
                written = None;
                retried_after = next_attempts_run(distributed, &outcome, end);
                return (outcome, end);
            }
            // "ResultWriter — specifies the Amazon S3 location where Step Functions
            // writes all child workflow execution results": writing them is part of
            // what this ATTEMPT does, so it happens here — whichever status the items
            // reached, because the results of a failed run are written too — and a
            // write that could not be made is the attempt's own failure, which the
            // state's `Retry` answers for exactly as it answers for its items'. A run
            // that had already failed keeps its own failure, which happened first.
            written = None;
            if let Some(writer) = writer {
                match me.write_results(
                    name, language, writer, &map_run_arn, &tally, &effective, &context,
                ) {
                    Ok(document) => written = Some(document),
                    Err(failure) => {
                        if outcome.is_ok() {
                            outcome = Err(failure);
                        }
                    }
                }
            }
            // An attempt that SUCCEEDED is the state's outcome — of its items AND of the
            // results it wrote for them — so it records the event the state succeeded
            // by. A FAILED attempt is not: the state fails once, after the last attempt
            // its `Retry` made, which is recorded below.
            if outcome.is_ok() {
                me.push(crate::state::EVENT_MAP_STATE_SUCCEEDED, name, end);
            }
            retried_after = next_attempts_run(distributed, &outcome, end);
            (outcome, end)
        });
        // Whether this state's Map Run is HOLDING ITEMS BACK at its failure budget while a
        // child it already started has not reached its outcome: the budget is weighed when
        // each failure is COUNTED, against the thresholds the run's own record carries
        // then, and a caller may write new ones until that instant ([`UpdateMapRun`]) — so
        // such a run has not failed, it is still working on its items, and this state has
        // no result yet. It therefore suspends exactly as it does for a child waiting at an
        // activity task (below), and the entry that follows those children finishing
        // weighs the budget again: one that is still breached fails the run there, with
        // nothing left in flight to wait for, and one a caller raised starts the items this
        // attempt held back.
        let spent = crate::state::now()
            .duration_since(self.start)
            .unwrap_or_default();
        let holds_its_run = self.holds_its_map_run();
        let holding_back = holds_its_run
            && tally.holding_back
            && tally
                .children
                .iter()
                .any(|child| child.waiting.is_none() && child.finished_at > spent);
        // A Map Run whose attempt FAILED is OVER, so it waits for no child: "when a Map
        // Run fails, Step Functions stops the child workflow executions it started". A
        // child it left waiting at work of its own — an activity task a worker has not
        // answered — is therefore ABORTED with it rather than held for an answer nothing
        // bounds, and a child that already ran keeps the outcome it reached, exactly as a
        // completed child keeps its side effects. Either way the state reports its failure
        // HERE instead of suspending at items whose run is already decided.
        //
        // A run still HOLDING ITEMS BACK at its failure budget has not failed (above): its
        // children are working, a caller may raise the threshold before their failures are
        // counted ([`UpdateMapRun`]), and the entry that follows them weighs the budget
        // again.
        let run_failed = outcome.is_err() && !holding_back;
        if run_failed {
            for child in &mut tally.children {
                if child.waiting.take().is_some() {
                    child.status = crate::state::EXECUTION_STATUS_ABORTED;
                    // It was caught in flight by the run's own failure, so that is how far
                    // it got.
                    child.finished_at = child.finished_at.min(end);
                }
            }
        }
        // The state has FAILED, which it records once: here, after the last attempt its
        // `Retry` made. A document past the payload quota is not a failure of the STATE:
        // the limit is the service's own and ends the execution where it was breached
        // ([`Failure::is_payload_quota_breach`]), so the state records nothing for it.
        // Neither is a failure the state raised BEFORE any iteration of it ran — one that
        // could not read its items, or could not build the document an iteration runs on:
        // the event reports the failure of the state's iterations, and such a state
        // iterated nothing for it to report ([`MapTally::before_any_iteration`]).
        if outcome
            .as_ref()
            .err()
            .is_some_and(|failure| !failure.is_payload_quota_breach())
            && !tally.before_any_iteration
            && !self.suspended_since(handed_over)
            && !holding_back
        {
            self.push(crate::state::EVENT_MAP_STATE_FAILED, name, end);
        }
        // An INLINE iteration of this state is waiting at an activity task of THIS
        // execution's: the state has no result yet — what happens next is the worker's
        // reply, which carries that iteration on — so the walk stops here exactly as it
        // does at a `Parallel` whose branch suspended, and the frame each suspended
        // record carries is what re-enters this state ([`ParkedFrame`]). An inline `Map`
        // starts no Map Run, so there is none to report as running.
        if tally.suspended && self.suspended_since(handed_over) {
            return Ok(StateStep {
                // The state has produced nothing: what it will put out is built from what
                // its items produce, which the entry that finds them done does.
                value: Value::Null,
                at: end,
                next: Next::Suspended,
            });
        }
        // Or a child workflow execution this state started has not reached its outcome:
        // one waiting at an activity task of its own, and one whose own iteration's work
        // the clock has not carried it through yet. Either way the Map Run is still working
        // on its items and this state has no result — "a Map Run whose items have not all
        // finished yet" is RUNNING, and the status its items will produce is not a status
        // it reports before they produce it. What the state has done so far is recorded —
        // the run, the items it finished, the children it started and the task each
        // suspended child waits at — and the walk stops here: the states after this one run
        // when the Map Run has finished its items ([`ParkedMapRun`],
        // [`crate::state::map_run_clock`]) — or it is holding items back at its failure
        // budget with a child still working (`holding_back` above), which leaves the run
        // working on its items in exactly the same way. A run whose attempt FAILED waits
        // for none of them (`run_failed` above): what its children reached is what they
        // reached, and the ones it aborted have nothing still to come.
        let suspended = !run_failed
            && tally.children.iter().any(|child| {
                child.waiting.is_some()
                    || (holds_its_run && child.kept.is_none() && child.finished_at > spent)
            });
        if suspended || holding_back {
            let mut finished_items = std::mem::take(&mut tally.items);
            finished_items.sort_by_key(|item| item.finished_at);
            self.map_runs.push((
                entered,
                StartedMapRun {
                    arn: map_run_arn.clone(),
                    label: label.clone(),
                    // "A Map Run whose items have not all finished yet": the status the
                    // items will produce is not known, because they have not produced it.
                    status: crate::state::MAP_RUN_STATUS_RUNNING,
                    started_at: run_started_at,
                    stopped_at: end,
                    max_concurrency: reported_concurrency,
                    tolerated_failure_count: i64::try_from(tolerated_count).unwrap_or(i64::MAX),
                    tolerated_failure_percentage: tolerated_percentage as f32,
                    total_items: i64::try_from(total_items).unwrap_or(i64::MAX),
                    total_executions: i64::try_from(total_executions).unwrap_or(i64::MAX),
                    items: finished_items,
                    children: std::mem::take(&mut tally.children),
                    suspended: true,
                    // The walk that CONTINUES a suspended child is run against the
                    // processor this state declares, which is that child's own state
                    // machine: it travels with the run so the reply to a worker's token
                    // can be interpreted from the state it answers.
                    processor_definition: Some(
                        child_definition(processor, self.language).to_string(),
                    ),
                },
            ));
            self.parked_map_run = Some(ParkedMapRun {
                state_name: name.to_string(),
                raw_input: raw,
                map_run_arn,
                // The concurrent states this one sits inside are contributed by the states
                // that enclose it, as the walk leaves each of them
                // ([`Interpreter::run_branches`]).
                frames: Vec::new(),
                at: end,
                // And the scope the state reads when the entry the clock makes finds its
                // items done ([`ParkedMapRun::variables`]).
                variables: self.variables.clone(),
            });
            return Ok(StateStep {
                // The state has produced nothing: what it will put out is built from
                // what its items produce, which the entry that finds them done does.
                value: Value::Null,
                at: end,
                next: Next::Suspended,
            });
        }
        // A Distributed Map "starts a Map Run", a resource of its own; an INLINE Map
        // starts none, so only the distributed mode records one. An attempt that failed
        // before its ITEMS were known started none either (`run_recorded` above), so
        // there is no run of it to close and none to report.
        if distributed && run_recorded {
            // The Map Run is CLOSED where the state it belongs to reached its outcome:
            // that outcome is the run's own, so the event reports the status the run
            // ended at and the failure a run that failed ended with, exactly as the
            // record `DescribeMapRun` answers from reports them.
            self.closed_map_run(name, &map_run_arn, outcome.as_ref().err(), end);
            // Held in the order the iterations FINISHED, which is the order the Map
            // Run counts them in: items of one batch run at once, so the one that
            // finished first is not always the one that started first.
            let mut finished_items = std::mem::take(&mut tally.items);
            finished_items.sort_by_key(|item| item.finished_at);
            // Where this state's Map Run belongs in the walk's list is decided by the
            // position its state holds among the Map states ENTERED, never by a
            // position in the list captured before the items ran: the same list is
            // pruned WHILE they run, by the failure of a nested `Parallel` or `Map`
            // ([`Interpreter::abort_units`]), so a position taken at entry no longer
            // names the same place.
            self.map_runs.push((
                entered,
                StartedMapRun {
                    arn: map_run_arn,
                    label: label.clone(),
                    status: if outcome.is_ok() {
                        crate::state::MAP_RUN_STATUS_SUCCEEDED
                    } else {
                        crate::state::MAP_RUN_STATUS_FAILED
                    },
                    started_at: run_started_at,
                    stopped_at: end,
                    max_concurrency: reported_concurrency,
                    tolerated_failure_count: i64::try_from(tolerated_count).unwrap_or(i64::MAX),
                    tolerated_failure_percentage: tolerated_percentage as f32,
                    total_items: i64::try_from(total_items).unwrap_or(i64::MAX),
                    total_executions: i64::try_from(total_executions).unwrap_or(i64::MAX),
                    items: finished_items,
                    // One child execution per item of the attempt the state ended
                    // on, which is what `ListExecutions` reports for this Map Run.
                    children: std::mem::take(&mut tally.children),
                    // Every item of this run is done: the state reached its outcome,
                    // so no child of it is waiting at a task of its own \u2014 one the run's
                    // own failure caught in flight was aborted with it (above).
                    suspended: false,
                    processor_definition: None,
                },
            ));
        }
        match outcome {
            Ok(results) => {
                // What the state produced: where its results were WRITTEN for a run
                // that declared a `ResultWriter`, and the results themselves for every
                // other one. The state's own result-side data flow is applied to
                // whichever document that is.
                let produced = written.unwrap_or(results);
                let value = self
                    .produced(state, language, &raw, &effective, Some(produced), context, true)
                    .map_err(|failure| failure.at(end))?;
                self.push_exited("MapStateExited", name, end, &value);
                Ok(StateStep {
                    value,
                    at: end,
                    next: self
                        .next_of(state)
                        .map_err(|failure| failure.at(end))?,
                })
            }
            Err(failure) => self.catch_or_fail(
                (name, "MapStateExited"),
                state,
                language,
                &raw,
                &effective,
                failure,
                context,
                end,
            ),
        }
    }
}

/// What an attempt at a `Map` state leaves for the attempt AFTER it: the failure its own
/// Map Run has to be closed under and the offset that attempt ENDED at, for a DISTRIBUTED
/// state whose attempt failed.
///
/// "Each attempt of a retried Distributed Map state is its own Map Run", so the run the
/// NEXT attempt starts is a resource of its own and the one this attempt was working ends
/// with it ([`Interpreter::map_state`]). An attempt that SUCCEEDED is the state's own
/// outcome, so no attempt follows it, and an INLINE `Map` starts no Map Run to close.
fn next_attempts_run(
    distributed: bool,
    outcome: &Result<Value, Failure>,
    ended: Duration,
) -> Option<(Failure, Duration)> {
    outcome
        .as_ref()
        .err()
        .filter(|_| distributed)
        .map(|failure| (failure.clone(), ended))
}

/// The state machine definition the CHILD workflow executions of a Distributed `Map`
/// state run: the `ItemProcessor` the state declares, as a definition of its own.
///
/// "ItemProcessor ... contains the StartAt and States fields": those are what a state
/// machine definition is made of, so the processor IS the child's definition — with its
/// `ProcessorConfig` left out, because that member says how the children RUN (their mode
/// and their workflow type) rather than anything a walk of one reads, and with the query
/// language the state machine THIS state belongs to is written in stated on it, because a
/// state of the processor that declares none takes the state machine's language — never
/// the one the enclosing `Map` state declares for itself.
///
/// It is what the walk continuing a suspended child is run against
/// ([`StartedMapRun::processor_definition`]): a worker's reply is the result of one state
/// of this definition, and the states after it are this definition's own.
fn child_definition(processor: &Value, language: &'static str) -> Value {
    let Some(object) = processor.as_object() else {
        return processor.clone();
    };
    let mut definition = object.clone();
    definition.remove("ProcessorConfig");
    definition
        .entry("QueryLanguage")
        .or_insert_with(|| Value::String(language.to_string()));
    Value::Object(definition)
}
