Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.appconfigdata#AppConfigData
Issue-Commit: 734a58ea07a543ae8b82997cfb21046938ef66ce

# Name bindings are resolved from a copy taken BEFORE the control-plane read and written back unconditionally, so an overlapping session re-points a bound name at the record that claimed it

_Filed: 2026-12-10T07:32:45Z_
_Operation: StartConfigurationSession | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `734a58ea07a543ae8b82997cfb21046938ef66ce`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

StartConfigurationSession takes this service's store lock once to read an owned COPY of the name bindings (and mint the rollout bucket), releases it to resolve the triple against the AppConfig control plane, and re-takes it to write `bind_names(binding.learned_names, now)`. Both halves of the name rule are therefore decided from a value read before the guard was released, and the write is an unconditional `HashMap::insert`.

Two consequences, one defect:

1. A name another StartConfigurationSession bound while this call was reading the control plane is NOT seen: `resolve_identifier` consults the stale copy, finds the name unbound, and falls through to the live `by_name` lookup — so the session is resolved against whatever record carries the name NOW, i.e. handed to the record that claimed the freed name. That is exactly the outcome `NameBindings` exists to prevent ("A rename therefore neither breaks the consumers configured with the old name nor re-points that name at whatever record claims it next", src/state.rs:48-50).

2. The binding that live resolution learned is then inserted over the binding the other call recorded in between, even though the record THAT binding named still exists — which `NameBindings::bind`'s own doc says is the only case a live re-resolution/replacement can arise from (src/state.rs:393-395). Every later session naming that name is served the re-pointed record.

The crate already applies the needed discipline on the only other read-release-write in this pair of handlers: `withdraw_chain` deliberately reads the value it writes OFF THE STORE under the same borrow the write is made under, and its doc states the general rule — "Deciding that from the store rather than from a value a caller read earlier is what holds the invariant while polls OVERLAP: a poll reads the control plane with no guard of this store held, so a value read before that release may already have been superseded" (src/state.rs:543-546). The name binding is the remaining write that still decides from the earlier copy. The fix is local: re-consult the bindings (and skip or re-resolve a name already bound to a record the control plane still holds) under the guard the binding and the session are written under, exactly as `withdraw_chain` does.

## Evidence

CODE — the copy, the guard-free resolution, and the unconditional write, services/service-com-amazonaws-appconfigdata-appconfigdata/src/ops/start_configuration_session.rs:365-379:
```
        let now = std::time::SystemTime::now();
        let (bindings, rollout_bucket) = {
            let store = state.lock();
            (store.name_bindings(), store.mint_rollout_bucket(now))
        };
        let Some(resolution) = crate::state::resolve_deployed_triple(
            &*self.engine,
            &bindings,
```
and src/ops/start_configuration_session.rs:419-424:
```
        // The names this call resolved for the first time are bound here, under the same
        // guard the session is stored under — only a call that MINTS a session records
        // anything, so a refused session still persists nothing.
        let token = {
            let mut store = state.lock();
            store.bind_names(binding.learned_names, now);
```
The handler's own comment acknowledges the copy without the staleness, src/ops/start_configuration_session.rs:329-331:
```
        // of a name is what it keeps resolving to (`crate::state::NameBindings`). The
        // bindings are read out as an owned copy, so the control plane below is read with
        // no guard of this store held.
```

CODE — the resolution falls through to a LIVE lookup whenever the (stale) copy holds no binding, src/state.rs:1576-1592:
```
    if holds_id(identifier) {
        return Some(identifier.to_string());
    }
    if let Some(bound) = bindings.bound_id(level, scope, identifier) {
        if holds_id(bound) {
            return Some(bound.to_string());
        }
    }
    let id = by_name(identifier)?;
    learned.push(LearnedName {
```

CODE — the write is an unconditional overwrite, src/state.rs:393-399:
```
    /// A name resolved live is bound to the id it resolved to, replacing a binding whose
    /// record the control plane no longer holds (that is the only way a name is resolved
    /// live again once it has been bound).
    fn bind(&mut self, learned: Vec<LearnedName>, now: SystemTime) {
        for LearnedName { key, id } in learned {
            self.bound.insert(key, (id, now));
        }
```

REPO SELF-CONTRADICTION — the invariant the stale read breaks, src/state.rs:45-50:
```
//! the old name for another record to take. So the data plane binds a name the first
//! time it resolves one — to the id it resolved to — and answers that name from the
//! binding afterwards ([`NameBindings`]), instead of asking the control plane again
//! what currently carries it. A rename therefore neither breaks the consumers
//! configured with the old name nor re-points that name at whatever record claims it
//! next.
```

SIBLING DISCIPLINE THIS PATH SKIPS — src/state.rs:539-549 (`withdraw_chain`), the crate's own statement of the rule for the identical read-release-write shape:
```
    /// The instant recorded is the one the chain ALREADY carries, read here — off the entry
    /// `token` resolves to, which carries what the chain was last written with — under the
    /// same borrow of the store the write is made under, and only a poll that finds none,
    /// the first of its chain to find the triple withdrawn, makes a fresh one one
    /// [`WITHDRAWAL_SPAN`] out. Deciding that from the store rather than from a value a
    /// caller read earlier is what holds the invariant while polls OVERLAP: a poll reads
    /// the control plane with no guard of this store held, so a value read before that
    /// release may already have been superseded by another poll of the same chain
```
and the accessor that hands out the copy, src/state.rs:470-476:
```
    /// Handed out as an owned COPY so the resolution — which takes the AppConfig control
    /// plane's own lock — runs with no guard of this store held: the two stores are
    /// taken one at a time, never nested.
    pub fn name_bindings(&self) -> NameBindings {
        self.name_bindings.clone()
    }
```

TEST COVERAGE — the name rule is pinned only for SEQUENTIAL calls: tests/all/name_bindings_survive_renames.rs:5-12 ("a session identifier spelled as a NAME is bound, the first time the data plane resolves it, to the id of the record it resolved to, and that binding is what answers the name afterwards ... nor hands it to the record that claims it next") drives one start at a time (tests/all/name_bindings_survive_renames.rs:334-335 "Start a session over a triple and report what it answered"). The overlap technique that would exercise this exists in the crate but only for POLLS — tests/all/deletion_does_not_break_a_bound_session.rs:1306-1314 ("Park one poll of the chain exactly where the overlap this rule is about happens: the control-plane read, which takes THAT store's lock and which a poll makes with no guard of the session store held."). No test parks a StartConfigurationSession on that read.

## Steps to Reproduce

1. Boot the emulator with AppConfigData and the AppConfig control plane over one shared engine (as tests/all/configuration_session_poll.rs::Emulator does) and, through AppConfig's own operations, create application name "MyApp" (id A) with an environment and a configuration profile, write a hosted configuration version and deploy it.
2. Park a StartConfigurationSession over the triple spelled BY NAME ("MyApp", ...) on the control-plane read, using the technique of tests/all/deletion_does_not_break_a_bound_session.rs:1306-1345: take the control-plane store guard (`emulator.control_plane().lock()`) on the test thread, dispatch the start on its own thread, and confirm it is still in flight. At this point the call has read the empty bindings copy (src/ops/start_configuration_session.rs:366-369) and is blocked inside `crate::state::resolve_deployed_triple` (src/state.rs:1057), with no guard of the session store held.
3. Simulate the overlapping call's write the way that test simulates the overlapping poll's (tests/all/deletion_does_not_break_a_bound_session.rs:1354-1363): on the session store, bind the same application name to a DIFFERENT id — the write `store.bind_names(...)` a second StartConfigurationSession performs at src/ops/start_configuration_session.rs:424 after resolving "MyApp" to the record that now carries it (id B, e.g. after AppConfig renamed A and a new application claimed the freed name).
4. Release the control-plane guard and let the parked start finish.
5. Observed: the parked call's `bind_names` inserts (application, "MyApp") -> A over the (application, "MyApp") -> B binding recorded in step 3 (src/state.rs:396-399 inserts unconditionally), and — in the mirror interleaving, where the parked call is the one resolving after a rename — the parked call resolves "MyApp" LIVE because its stale copy showed no binding (src/state.rs:1579-1584), minting a session over the record that claimed the freed name.
6. Expected, per src/state.rs:48-50 and src/state.rs:393-395: the name keeps answering for the record it was first bound to, and a binding is replaced only when the record it named is gone — which means the binding consulted and the binding written must be read from the store under the guard the write is made under, exactly as src/state.rs:539-546 states for the withdrawal deadline.
7. Controls that must keep passing: every sequential row of tests/all/name_bindings_survive_renames.rs and tests/all/sibling_applications_do_not_cross_deliver.rs, where one call at a time reads the binding the previous one wrote.
