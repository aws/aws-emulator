Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.appconfigdata#AppConfigData
Issue-Commit: 12cd208a2522703ba3d4a6adcf4018f5e222eeed

# The last resolution attempt skips the bindings_still_answer guard, so a session is minted from a superseded resolution and another call's name binding is written over

_Filed: 2026-12-12T04:45:16Z_
_Operation: StartConfigurationSession | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `12cd208a2522703ba3d4a6adcf4018f5e222eeed`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StartConfigurationSession::handle` resolves its triple against the AppConfig control plane with no guard of this service's own store held, reading the name bindings out as an owned COPY first. Because that copy can be superseded while the control plane is being read, the handler is supposed to re-ask the store, under the guard it writes under, whether it still answers every name the resolution consulted as that copy answered it (`bindings_still_answer`), and to resolve again when it does not.

The condition is written `if attempts_left > 0 && !store.bindings_still_answer(...)`. On the FOURTH pass `attempts_left` has just been decremented to 0, so Rust's `&&` short-circuits and `bindings_still_answer` is never even evaluated: the handler goes straight on to `store.bind_names(binding.learned_names, now)` and `store.start_session(...)` with a resolution it made from bindings the store no longer holds. Two things follow, both of which the crate's own documentation states cannot happen:

1. The minted session's `Session::resolved` is the record the SUPERSEDED bindings copy pointed at, so two overlapping calls naming one and the same name settle on different records — while the store's module doc promises they settle on the same record as two sequential calls would.
2. `bind_names` is still called, so the binding the competing call recorded for that very name is overwritten with the id this stale resolution learned. The overwrite is persistent: every LATER call naming that name now resolves it to the record the stale resolution picked, so the data plane's "a name keeps answering for the record it was first bound to" rule is broken for sessions started afterwards, not just for this one.

The short-circuit also means the stale commit is silent: the `tracing::debug!` record that reports "another call bound a name this session resolved" sits inside the branch that is skipped, so nothing in the logs distinguishes a stale commit from a clean one.

The handler's own `RESOLUTION_ATTEMPTS` doc says the last attempt "mints from what it resolved", but that sentence is about the SESSION; neither it nor anything else in the crate permits the last attempt to also write `bind_names` against bindings that have moved, which is exactly what the quoted `bind_names` contract forbids.

## Evidence

CODE — the guard that is short-circuited away on the last pass, services/service-com-amazonaws-appconfigdata-appconfigdata/src/ops/start_configuration_session.rs:455-477:
```
            let mut store = state.lock();
            attempts_left -= 1;
            if attempts_left > 0 && !store.bindings_still_answer(&binding.consulted_names) {
                drop(store);
                tracing::debug!(
                    operation = "StartConfigurationSession",
                    outcome = "resolving again",
                    "another call bound a name this session resolved, so the triple is \
                     resolved again against the bindings as they now stand"
                );
                continue;
            }
            store.bind_names(binding.learned_names, now);
            break store.start_session(
```
(`attempts_left` starts at `RESOLUTION_ATTEMPTS = 4`, src/ops/start_configuration_session.rs:235 and :389, and is decremented at :456 before the test, so the 4th pass evaluates `0 > 0` and never calls `bindings_still_answer` at all.)

REPO SELF-CONTRADICTION 1 — the comment directly above that code, src/ops/start_configuration_session.rs:446-454:
```
            // The names this call resolved for the first time are bound here, under the same
            // guard the session is stored under — only a call that MINTS a session records
            // anything, so a refused session still persists nothing — and only while the
            // store still answers the names this resolution CONSULTED as that resolution
            // read them. Where it does not, another call bound one of them while the control
            // plane was being read, and the whole resolution is made again against the
            // bindings as they now stand: it is the store's own bindings, not a copy a
            // caller read earlier, that say which record a name answers for.
```

REPO SELF-CONTRADICTION 2 — the contract of the function the stale pass calls, src/state.rs:554-564:
```
    /// Record the names a resolution learned ([`NameBindings::bind`]).
    ///
    /// Called only by the operation that MINTS a session: ... The caller writes what a
    /// resolution learned only while this store still answers the names that resolution
    /// consulted as the resolution read them ([`Self::bindings_still_answer`]), so a
    /// binding another call recorded in between is never written over.
    pub fn bind_names(&mut self, learned: Vec<LearnedName>, now: SystemTime) {
        self.name_bindings.bind(learned, now);
    }
```
and the write it performs is an unconditional overwrite, src/state.rs:455-458:
```
    fn bind(&mut self, learned: Vec<LearnedName>, now: SystemTime) {
        for LearnedName { key, id } in learned {
            self.bound.insert(key, (id, now));
        }
```

REPO SELF-CONTRADICTION 3 — the store's module-level promise, src/state.rs:54-59:
```
//! Both halves of that rule — which record a name resolves to, and which binding is
//! recorded for it — are decided from the bindings this store holds when the session is
//! written, never from a copy read before the control plane was consulted: a resolution
//! reports the names it looked up ([`ConsultedName`]), and a mint whose bindings have
//! moved under it resolves again. So two calls naming one name that overlap settle on the
//! same record as two that follow one another.
```

TEST COVERAGE — nothing exercises the exhausted-attempts path: a repo-wide grep for `attempts` / `bindings_still_answer` / `still_answer` matches only src/state.rs and src/ops/start_configuration_session.rs; tests/all/name_bindings_survive_renames.rs covers only sequential renames (its only related comment is at :217, "The new names resolve (they are resolved against the control plane for the …"), so no test pins the behaviour of the 4th pass.

## Steps to Reproduce

1. Read src/ops/start_configuration_session.rs:456-457: `attempts_left -= 1;` followed by `if attempts_left > 0 && !store.bindings_still_answer(...)`. With `RESOLUTION_ATTEMPTS = 4` (:235), the fourth pass evaluates `0 > 0`, so `bindings_still_answer` is never asked and the code falls through to `bind_names` + `start_session` at :467-477.
2. To observe it end to end, boot the emulator with AppConfigData and the AppConfig control plane over one shared engine (as tests/all/configuration_session_poll.rs::Emulator does) and create application `MyApp` holding environment `Prod` and configuration profile `MyProfile`, with a hosted configuration deployed into (MyApp, Prod, MyProfile).
3. Pre-bind the profile NAME in the data plane's own store so a resolution consults it: through `crate::state::service_state(engine)`, call `bind_names(vec![LearnedName::new(RESOURCE_TYPE_CONFIGURATION_PROFILE, Some(application_id), "MyProfile", profile_a_id)], now)`.
4. Park a `StartConfigurationSession` for (MyApp, Prod, MyProfile) inside `resolve_deployed_triple` by holding the AppConfig control-plane store's lock on the test thread (the parking trick tests/all/token_validation_and_lifetime.rs uses for a poll), then dispatch the call on another thread.
5. While it is parked, rebind that same name to a different profile id with `bind_names(...profile_b_id...)`, then release the control-plane lock. The handler's pass sees `bindings_still_answer == false` and resolves again (tracing records "resolving again"). Repeat the park-and-rebind three more times.
6. On the fourth pass, observed: the call answers 201 with a token whose session carries the triple resolved from the SUPERSEDED bindings copy, and the store's binding for `MyProfile` has been overwritten with the id that stale pass learned — so a subsequent StartConfigurationSession naming `MyProfile` resolves to a different record than the concurrent call that bound it. Expected, per src/state.rs:554-561 and src/ops/start_configuration_session.rs:446-454: a binding another call recorded in between is never written over, and overlapping calls naming one name settle on the same record as sequential ones (src/state.rs:54-59).
