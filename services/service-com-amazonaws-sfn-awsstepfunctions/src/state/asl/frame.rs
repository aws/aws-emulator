// SPDX-License-Identifier: CC0-1.0

//! The `Parallel` state's own walk: how one state runs the branches it declares, and what
//! their outcomes make of the state.
//!
//! One concern of the interpreter, held in one file. A `Parallel` state is the one state
//! whose work is SEVERAL walks — "the branches run concurrently" — so what it owes is its
//! own: the input every branch is handed, the instant a failing branch stops its siblings
//! at, the frame a suspended branch records for the continuation that re-enters the state,
//! and the task a sibling's failure aborted after a worker had already been handed it.
//! Every other state's turn is walked beside this ([`super::walk`]), and the frame all of
//! them share is declared with the interpretation itself ([`super`]).

use super::*;

impl Interpreter<'_> {
    /// Whether this walk has SUSPENDED at work one of its states handed over: the job a
    /// run-a-job task started, or the task a worker's reply or an answered token
    /// finishes.
    ///
    /// The ONE statement of it, because a `Parallel` state answers for either the same
    /// way: a branch that suspended leaves the state with no result, and the frame the
    /// suspension records is what the continuation re-enters the state through.
    pub(super) fn suspended_in_a_branch(&self) -> bool {
        self.parked.is_some() || !self.waiting.is_empty() || !self.refreshed.is_empty()
    }

    /// What this walk has handed over so far, as a baseline a later
    /// [`Interpreter::suspended_since`] is read against.
    ///
    /// An execution waits at ONE unit of work per concurrent unit that reached some, so
    /// the question "did THIS state suspend" is about what the state itself added: a
    /// `Parallel` whose first branch is still waiting at a task does not make the second
    /// branch's completed `Task` state a suspended one.
    pub(super) fn handed_over(&self) -> (usize, usize, bool) {
        (
            self.waiting.len(),
            self.refreshed.len(),
            self.parked.is_some(),
        )
    }

    /// Whether this walk has suspended at work handed over SINCE `baseline`
    /// ([`Interpreter::handed_over`]).
    pub(super) fn suspended_since(&self, baseline: (usize, usize, bool)) -> bool {
        let (waiting, refreshed, parked) = baseline;
        self.waiting.len() > waiting
            || self.refreshed.len() > refreshed
            || (!parked && self.parked.is_some())
    }

    /// The work this execution has already handed over that sits inside `branch` of the
    /// `Parallel` state `state_name`, which the walk is about to consider entering.
    ///
    /// A walk that continues an execution REPLAYS its definition, so it reaches the
    /// concurrent units whose work is still outstanding: such a unit is not run again and
    /// its work is not handed over twice, so this is what the walk reports in its place.
    /// The frames each outstanding record carries name the branch it is in at every level
    /// ([`ParkedFrame`]), so what is matched is the whole path to this branch — the units
    /// the walk is already inside ([`Interpreter::inside`]) and then this one — which is
    /// what tells two `Parallel` states of the same name in different branches apart.
    ///
    /// Each record answers with the frames INSIDE this branch alone: the frame for this
    /// level is the one this state contributes as the walk leaves it, built from what its
    /// branches have produced BY NOW.
    pub(super) fn outstanding_in_branch(
        &self,
        state_name: &str,
        branch: usize,
    ) -> Vec<OutstandingWork> {
        let depth = self.inside.len();
        self.outstanding
            .iter()
            .filter(|work| {
                work.frames.len() > depth
                    && work
                        .frames
                        .iter()
                        .zip(self.inside.iter())
                        .all(|(frame, (name, index))| {
                            frame.state_name == *name && frame.branch == *index
                        })
                    && work.frames[depth].state_name == state_name
                    && work.frames[depth].branch == branch
            })
            .map(|work| OutstandingWork {
                token: work.token.clone(),
                state_name: work.state_name.clone(),
                frames: work.frames[depth + 1..].to_vec(),
            })
            .collect()
    }

    // -----------------------------------------------------------------------
    // Parallel
    // -----------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    pub(super) fn parallel_state(
        &mut self,
        name: &str,
        state: &Map<String, Value>,
        language: &'static str,
        raw: Value,
        effective: Value,
        context: &Value,
        at: Duration,
    ) -> Result<StateStep, Fault> {
        self.push_entered("ParallelStateEntered", name, at, &raw);
        let branches = state
            .get("Branches")
            .and_then(Value::as_array)
            .filter(|branches| !branches.is_empty())
            .ok_or_else(|| {
                runtime(format!(
                    "the 'Parallel' state '{name}' must carry a non-empty 'Branches' array"
                ))
                .at(at)
            })?;
        // Every branch is run on every visit to this state, so the branch count
        // multiplies that visit's work exactly as a `Choice`'s rule count does.
        if branches.len() > MAX_CHOICE_RULES {
            return Err(runtime(format!(
                "the 'Parallel' state '{name}' declares {} branches, more than the \
                 {MAX_CHOICE_RULES} this service runs",
                branches.len()
            ))
            .at(at));
        }
        let mut plan = ParallelPlan {
            branches: Vec::with_capacity(branches.len()),
        };
        for (index, branch) in branches.iter().enumerate() {
            let label = format!("branch {index} of the 'Parallel' state '{name}'");
            plan.branches
                .push(states_of(branch, &label).map_err(|failure| failure.at(at))?);
        }
        // The frame of the parked record this state's own name: a walk CONTINUING an
        // execution whose job has ended re-enters the `Parallel` the task was parked
        // inside, and this is where it picks up what that record kept. It is taken
        // once, by the first attempt: a later RETRY of this state starts its branches
        // again, exactly as the service re-runs every branch of a retried `Parallel`.
        let mut resume = match self.resume_frames.first() {
            Some(frame) if frame.state_name == name => Some(self.resume_frames.remove(0)),
            _ => None,
        };
        // What this walk had handed over BEFORE this state: a branch of a `Parallel`
        // enclosing this one can already be waiting at work of its own, which is no
        // suspension of THIS state ([`Interpreter::suspended_since`]).
        let handed_over = self.handed_over();
        let (outcome, end) = self.with_retries(state, at, &mut |me, at| {
            // "Parameters ... The effective input each branch receives" —
            // `Arguments` in JSONata. The branches are handed that document, so it is
            // built BEFORE they start: a state whose own members could not be
            // evaluated starts no branch, and records no event for having started
            // any. It is re-evaluated per attempt, because this attempt's own members
            // read `$$.State.RetryCount`.
            let context = with_retry_count(context, me.retry_count);
            let branch_input = match me.task_request(state, language, &effective, &context) {
                Ok(value) => value,
                Err(failure) => return (Err(failure), at),
            };
            // Every attempt at this state starts its branches, so every attempt
            // writes its own `ParallelStateStarted`.
            me.push(super::super::EVENT_PARALLEL_STATE_STARTED, name, at);
            let (outcome, end) =
                me.run_branches(&plan, name, &raw, &branch_input, at, resume.take());
            // A branch that SUSPENDED leaves the state with no outcome at all, so the
            // state records neither of the events an outcome is reported by: what
            // happens next is the job finishing, or the task being answered.
            if me.suspended_since(handed_over) {
                return (outcome, end);
            }
            // An attempt that SUCCEEDED is the state's outcome, so it records the event
            // the state succeeded by. A FAILED attempt is not: a `Retry` re-runs every
            // branch of the state, and the state fails once — after the last attempt —
            // so no event is recorded here for a failure.
            if outcome.is_ok() {
                me.push(super::super::EVENT_PARALLEL_STATE_SUCCEEDED, name, end);
            }
            (outcome, end)
        });
        // The state has FAILED, which it records once: here, after the last attempt its
        // `Retry` made. A state one of whose branches SUSPENDED has reached no outcome
        // at all and records neither event, and a document past the payload quota is no
        // outcome of this state either: that limit is the service's own and ends the
        // execution where it was breached ([`Failure::is_payload_quota_breach`]).
        if outcome
            .as_ref()
            .err()
            .is_some_and(|failure| !failure.is_payload_quota_breach())
            && !self.suspended_since(handed_over)
        {
            self.push(super::super::EVENT_PARALLEL_STATE_FAILED, name, end);
        }
        match outcome {
            // One of the branches is suspended at the work one of its own states handed
            // over — the job a run-a-job task started, or the task a worker or a token
            // answers: the walk stops here and the execution waits for it, exactly as it
            // does for a task at the top level of the definition.
            Ok(value) if self.suspended_since(handed_over) => Ok(StateStep {
                value,
                at: end,
                next: Next::Suspended,
            }),
            Ok(results) => {
                let value = self
                    .produced(state, language, &raw, &effective, Some(results), context, true)
                    .map_err(|failure| failure.at(end))?;
                self.push_exited("ParallelStateExited", name, end, &value);
                Ok(StateStep {
                    value,
                    at: end,
                    next: self.next_of(state).map_err(|failure| failure.at(end))?,
                })
            }
            Err(failure) => self.catch_or_fail(
                (name, "ParallelStateExited"),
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

    /// Run every branch of a `Parallel` state with the same input, and collect their
    /// outputs in branch order. The branches run concurrently on the real service, so
    /// the state's span is the longest branch's.
    ///
    /// The array the branches are building is a document this state will put out, so
    /// it is bounded as it GROWS rather than only once it is whole: a definition that
    /// declares many branches cannot hold more than a state's output may carry while
    /// it runs.
    ///
    /// "If any branch fails ... the entire Parallel state is considered to have
    /// failed", and it failed at the instant that branch did: the branches that were
    /// still running are STOPPED there, so no state of a surviving branch is ENTERED
    /// from that instant on ([`Interpreter::stopped_by_a_sibling`]) — a call such a
    /// state would have made is not made, and the events of what a stopped branch had
    /// already run are cut back to that instant ([`Interpreter::abort_units`]). A
    /// branch that had PARKED at a job when that happened is stopped too, which is
    /// what [`Interpreter::abandoned`] carries.
    ///
    /// The branches run CONCURRENTLY, so where the failing one sits in the `Branches`
    /// list does not decide the outcome; this walk runs them one after another, in the
    /// order the definition lists them.
    ///
    /// Branches may SUSPEND, each at the work one of its own states handed over: the
    /// state has no result then, so the walk reports every such suspension by way of
    /// [`Interpreter::waiting`] or [`Interpreter::parked`] and records, on each of them,
    /// the frame that lets the continuation re-enter this state ([`ParkedFrame`]). "The
    /// branches run concurrently", so EVERY branch that reaches work somebody else
    /// answers hands that work over — a worker polling the activity of one branch's `Task`
    /// state is handed its task whatever the other branches are doing — and the state has
    /// a result only once every one of them has been answered.
    ///
    /// `resume` is this state's frame, for the walk that is continuing: the branches it
    /// names as finished are not walked again, and neither is a branch whose own work this
    /// execution is still waiting at ([`Interpreter::outstanding_in_branch`]) — what the
    /// walk reports for that branch is the work the store already holds.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn run_branches(
        &mut self,
        plan: &ParallelPlan<'_>,
        state_name: &str,
        state_input: &Value,
        input: &Value,
        at: Duration,
        resume: Option<ParkedFrame>,
    ) -> Attempt {
        let count = plan.branches.len();
        // What each branch produced, in branch order: a continuation starts from the
        // results the parked record carries, so a branch that had already finished is
        // not walked a second time and nothing it did happens twice.
        let mut done: Vec<Option<Value>> = match &resume {
            Some(frame) if frame.done.len() == count => frame.done.clone(),
            _ => vec![None; count],
        };
        // The array the branches are building is bounded as it GROWS, so a
        // continuation starts the count at what the branches it is NOT walking again
        // already produced: the ceiling then covers the whole of this state's result
        // and not only the branch that resumed.
        let mut results_bytes = 0usize;
        for value in done.iter().flatten() {
            match measure_payload(value, UNNAMED_PRODUCER) {
                Ok(bytes) => results_bytes = results_bytes.saturating_add(bytes),
                Err(failure) => return (Err(failure), at),
            }
        }
        let mut end = at;
        // Where each branch's own events begin in this walk's list, so a branch the
        // state's failure aborted can be cut back to the instant it failed.
        let mut units: Vec<Unit> = Vec::with_capacity(count);
        let mut failed: Option<(Failure, Duration)> = None;
        // Which branch each suspension THIS state's branches produced belongs to, as a
        // span of each of the two lists the walk reports them through: the frame this
        // state contributes names the branch the record is in, so the records of two
        // branches that both suspended get two different frames.
        let mut suspended: Vec<(usize, std::ops::Range<usize>, std::ops::Range<usize>)> =
            Vec::new();
        // And which branch PARKED at a job, for the one record a walk parks at.
        let mut parked_branch: Option<usize> = None;
        let parked_before = self.parked.is_some();
        // Where this state's own suspensions begin, so what a failure of it aborts is its
        // own branches' work and never an enclosing state's.
        let waiting_before = self.waiting.len();
        let refreshed_before = self.refreshed.len();
        // What stops the branches still to be walked, for the branches of a state
        // ENCLOSING this one that has already failed: this state's own branches are
        // stopped by its own failure below, and the enclosing bound is put back once
        // they have run.
        let enclosing_cancel = self.cancel_after;
        for (index, (states, start_at)) in plan.branches.iter().enumerate() {
            if done.get(index).is_some_and(Option::is_some) {
                continue;
            }
            // The branch that PARKED carries on from the state that parked it, with
            // the data that state was entered with: the states before it already ran,
            // and their events are already in the execution's history.
            let resumed = resume
                .as_ref()
                .filter(|frame| frame.branch == index)
                .and_then(|_| self.resume_entry());
            // A branch whose own work this execution is STILL waiting at is not walked
            // again: it did not get past the state that handed that work over, so
            // nothing of it has happened since and none of its events is recorded a
            // second time. What the walk reports for it is the work the store already
            // holds, with the frame this state is about to contribute
            // ([`OutstandingWork`]).
            let outstanding = match resumed.is_some() {
                true => Vec::new(),
                false => self.outstanding_in_branch(state_name, index),
            };
            if !outstanding.is_empty() {
                let from = self.refreshed.len();
                self.refreshed.extend(outstanding);
                suspended.push((index, 0..0, from..self.refreshed.len()));
                continue;
            }
            let (start_state, branch_input) = match resumed {
                Some((state, state_input)) => (state, state_input),
                None => ((*start_at).to_string(), input.clone()),
            };
            let from = self.steps.len();
            let map_runs_from = self.map_runs.len();
            let waiting_from = self.waiting.len();
            let refreshed_from = self.refreshed.len();
            // Which concurrent unit the walk is inside while this branch runs, so work
            // the branch hands over can be told from a sibling's
            // ([`Interpreter::inside`]).
            self.inside.push((state_name.to_string(), index));
            // A branch may itself declare `Parallel` states, so this re-enters the walk one
            // level deeper. Two bounds of the walk itself dominate that nesting and the
            // PRODUCT the levels multiply, so neither is counted again here: the walk refuses
            // a definition nesting past [`MAX_NESTING_DEPTH`] levels
            // ([`Interpreter::too_deeply_nested`], checked by `nested_walk` before it
            // descends), and every transition any level makes charges the interpretation's
            // own allowance ([`MAX_INTERPRET_WORK`], spent per transition in
            // [`Interpreter::walk_one`]) — which is what bounds how many transitions ONE
            // interpretation makes however cheap each of them is, and so what a product of
            // branch counts can ask for.
            let branch = self.nested_walk(
                states,
                &start_state,
                branch_input,
                at,
                &Scope::default(),
                false,
            );
            self.inside.pop();
            let handed_over = (
                waiting_from..self.waiting.len(),
                refreshed_from..self.refreshed.len(),
            );
            if !handed_over.0.is_empty() || !handed_over.1.is_empty() {
                suspended.push((index, handed_over.0, handed_over.1));
            }
            if parked_branch.is_none() && !parked_before && self.parked.is_some() {
                parked_branch = Some(index);
            }
            units.push(Unit {
                steps: (from..self.steps.len()).collect(),
                map_runs_from,
            });
            if branch.suspended {
                // The branch is waiting at the work one of its states handed over: it
                // has produced nothing yet, and the state cannot have a result until
                // every branch has.
                end = end.max(branch.end);
                continue;
            }
            match branch.outcome {
                Ok(value) => {
                    match measure_payload(&value, UNNAMED_PRODUCER) {
                        Ok(bytes) => results_bytes = results_bytes.saturating_add(bytes),
                        Err(failure) => {
                            // Leaving by any path puts back the bound the state was
                            // entered under: what stops a branch belongs to the state
                            // whose branch failed, not to the walk that goes on after
                            // it.
                            self.cancel_after = enclosing_cancel;
                            return (Err(failure), end.max(branch.end));
                        }
                    }
                    if results_bytes > MAX_PAYLOAD_BYTES {
                        self.cancel_after = enclosing_cancel;
                        return (
                            Err(named(DATA_LIMIT_ERROR, result_too_large(UNNAMED_PRODUCER))),
                            end.max(branch.end),
                        );
                    }
                    end = end.max(branch.end);
                    if let Some(slot) = done.get_mut(index) {
                        *slot = Some(value);
                    }
                }
                // The state failed with the error of the branch that failed FIRST,
                // which is the one whose failure stopped the others.
                Err(failure) => {
                    if failed.as_ref().is_none_or(|(_, when)| branch.end < *when) {
                        failed = Some((failure, branch.end));
                    }
                    // "If any branch fails … all the branches are stopped": from this
                    // instant on the state has failed, so the branches still to be
                    // walked do not enter a state that begins at or after it — and no
                    // call such a state would have made is made
                    // ([`Interpreter::stopped_by_a_sibling`]).
                    let stop = failed.as_ref().map_or(branch.end, |(_, when)| *when);
                    self.cancel_after = Some(match enclosing_cancel {
                        Some(enclosing) => enclosing.min(stop),
                        None => stop,
                    });
                }
            }
        }
        self.cancel_after = enclosing_cancel;
        // The branches ran CONCURRENTLY, so the events they recorded are interleaved in
        // the history rather than blocked one branch at a time.
        if let Some(moved) = self.interleave_branch_events(&mut units) {
            // The merge MOVED the ids of the events it reordered, so every diagnosis one
            // of these branches worded is worded again from the id the history now holds
            // its event under ([`super::Renumbered`]) — the one a failing branch is
            // carrying out of this state included.
            let carried = failed.as_mut().map(|(failure, _)| failure);
            self.reword_diagnoses(&moved, carried);
        }
        if let Some((mut failure, when)) = failed {
            // A branch of this state failed, so the state has failed — and a sibling
            // suspended at work of its own is not waited for any longer: the job it
            // started is ABANDONED, which is what stops it.
            if let Some(parked) = self.parked.take() {
                self.abandoned.push(parked);
            }
            self.abort_units(when, &units, Some(&mut failure));
            // And the work its branches had handed over is STOPPED: a task one of them
            // scheduled, and one a worker took in an earlier call, each recording the
            // aborted event of the state that was holding it
            // ([`Interpreter::abort_handed_over`], which the `Map` state's iterations are
            // torn down by too).
            let stopped = self.abort_handed_over(waiting_before, refreshed_before, when);
            return (Err(failure), stopped);
        }
        if !suspended.is_empty() || parked_branch.is_some() {
            // The frame this state contributes to each suspended record: which branch
            // the record is in, and what the others produced, so the continuation
            // re-enters this state without re-running any of them. The frame is the
            // same shape whichever record carries it — a job a branch parked at, a task
            // a branch is waiting at, or a task a branch was ALREADY waiting at.
            let frame = |branch: usize| ParkedFrame {
                state_name: state_name.to_string(),
                state_type: PARALLEL_STATE_TYPE,
                state_input: state_input.clone(),
                branch,
                done: done.clone(),
            };
            for (branch, waiting, refreshed) in suspended {
                for slot in waiting {
                    if let Some(record) = self.waiting.get_mut(slot) {
                        record.frames.insert(0, frame(branch));
                    }
                }
                for slot in refreshed {
                    if let Some(record) = self.refreshed.get_mut(slot) {
                        record.frames.insert(0, frame(branch));
                    }
                }
            }
            if let Some(branch) = parked_branch {
                if let Some(parked) = self.parked.as_mut() {
                    parked.frames.insert(0, frame(branch));
                }
            }
            // The state has no result: `parallel_state` reads the suspended records and
            // suspends there, so this value is never placed.
            return (Ok(Value::Null), end);
        }
        let results: Vec<Value> = done.into_iter().map(Option::unwrap_or_default).collect();
        (Ok(Value::Array(results)), end)
    }

    /// Put the events the branches of one `Parallel` state recorded in the order the
    /// execution's history reports them: the branches "run concurrently", so one branch's
    /// events are not a block of their own — they are INTERLEAVED with its siblings', by
    /// the instant each event happened and, where two are due at the same instant, by how
    /// far each branch has progressed.
    ///
    /// Entering the state starts every branch, so every branch's first state is entered,
    /// and the work of every branch handed over, before any branch's work completes: the
    /// fan-out a client reads out of the history is the one the definition asked for. It
    /// also puts the list in CLOCK order across the branches, so a branch that waits does
    /// not record events of its own ahead of a sibling's earlier ones. This is the
    /// ordering a `Map` state's chunk already records, where the iteration that runs is
    /// the one whose own clock is earliest and the position of the unit breaks a tie
    /// ([`super::map_items`]) — one rule for both of the language's concurrent states.
    ///
    /// [`Interpreter::run_branches`] walks the branches one after another, so each
    /// records its events in ONE run of this walk's list and the merge is what makes the
    /// list read as the concurrent run it reports. Each unit's own positions move with
    /// its events ([`Unit::steps`]), so a failure that cuts the branches back at the
    /// instant one of them failed still names this branch's own events
    /// ([`Interpreter::abort_units`]).
    ///
    /// NOTHING is reordered for a walk that applied a reply: such a walk reports only the
    /// steps that FOLLOW the point the reply was applied at, which is a position in this
    /// very list, and the events before it are already numbered in the history the call
    /// that suspended the execution wrote. Nor is anything reordered where the branches
    /// did not each record one run of the list, which is what makes this a merge of their
    /// runs rather than a sort of the walk's.
    ///
    /// The merge MOVES the ids the events it reordered are numbered by, which is what the
    /// answer reports ([`super::Renumbered`]): a sentence worded around one of those ids
    /// while the branch was being walked has to be worded again from the id the history
    /// now holds that event under. `None` where nothing was reordered.
    fn interleave_branch_events(&mut self, units: &mut [Unit]) -> Option<Renumbered> {
        if self.resumed.is_some() {
            return None;
        }
        // The run of the list each branch recorded into: the unit it belongs to, and
        // where it begins and ends. A branch that recorded nothing has no run and is
        // skipped; one whose events are not a single run of the list leaves the whole of
        // this state's record exactly as it stands.
        let mut runs: Vec<(usize, usize, usize)> = Vec::with_capacity(units.len());
        for (unit, recorded) in units.iter().enumerate() {
            let (Some(&first), Some(&last)) = (recorded.steps.first(), recorded.steps.last())
            else {
                continue;
            };
            if last + 1 - first != recorded.steps.len() {
                return None;
            }
            runs.push((unit, first, last + 1));
        }
        let &(_, start, _) = runs.first()?;
        let end = self.steps.len();
        // The runs are merged only where they are what this state recorded and all of
        // it: adjacent, in the order the branches were walked, and reaching the end of
        // the list — nothing else has recorded an event since the first branch began.
        let covered: usize = runs.iter().map(|(_, from, to)| to - from).sum();
        let adjacent = runs.windows(2).all(|pair| pair[0].2 == pair[1].1);
        if runs.len() < 2 || !adjacent || covered != end - start {
            return None;
        }
        // The merge itself: the next event of each branch, in turn, taking the one due
        // earliest and — where two are due together — the one of the branch that has
        // progressed least, so the branches advance side by side. Taking each branch's
        // events from the FRONT is what keeps the order within a branch the order it
        // recorded them in.
        let mut heads: Vec<usize> = runs.iter().map(|(_, from, _)| *from).collect();
        let mut order: Vec<usize> = Vec::with_capacity(covered);
        loop {
            let mut taken: Option<usize> = None;
            let mut earliest: Option<(Duration, usize)> = None;
            for (slot, head) in heads.iter().copied().enumerate() {
                let Some(&(_, from, to)) = runs.get(slot) else {
                    continue;
                };
                if head >= to {
                    continue;
                }
                let Some(step) = self.steps.get(head) else {
                    continue;
                };
                let due = (step.after, head - from);
                if earliest.is_none_or(|sibling| due < sibling) {
                    earliest = Some(due);
                    taken = Some(slot);
                }
            }
            let Some(slot) = taken else {
                break;
            };
            order.push(heads[slot]);
            heads[slot] += 1;
        }
        if order.iter().copied().eq(start..end) {
            return None;
        }
        // Where the merge puts each event of the span, as the id it is numbered by: the
        // events are numbered in list order, so an event the merge moved is numbered by
        // its new place ([`super::Renumbered`]).
        let mut now: Vec<i64> = (start..end).map(|index| self.event_id_at(index)).collect();
        for (position, old) in order.iter().enumerate() {
            if let Some(slot) = now.get_mut(old - start) {
                *slot = self.event_id_at(start + position);
            }
        }
        let moved = Renumbered::of(self.event_id_at(start), now);
        let mut recorded: Vec<Option<Step>> = self
            .steps
            .split_off(start)
            .into_iter()
            .map(Some)
            .collect();
        for index in &order {
            if let Some(step) = recorded.get_mut(index - start).and_then(Option::take) {
                self.steps.push(step);
            }
        }
        // And where each branch's events now sit, which is what a cut of this unit names.
        for (unit, from, to) in runs {
            units[unit].steps = order
                .iter()
                .enumerate()
                .filter_map(|(position, old)| {
                    (from..to).contains(old).then_some(start + position)
                })
                .collect();
        }
        Some(moved)
    }
}
