Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: bffd182568111dd0e9cfa90568480905824d6020

# The application-association store's doc denies that any operation writes it, while DeleteApplication removes from it on every call (and a test pins that removal)

_Filed: 2026-12-29T07:17:58Z_
_Operation: DeleteApplication | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `bffd182568111dd0e9cfa90568480905824d6020`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`state.rs` documents the `application_associations` store with the flat claim that NO operation of this API writes it, and that sentence is the crate's stated justification for the store having no ceiling of its own. `DeleteApplication` writes it on EVERY call: `handle` unconditionally calls `state.remove_application_associations_of(&id)`, which runs `self.application_associations.retain(..)` on the map. The crate contradicts its own census in three further places: (1) the helper's own doc says plainly that dropping those records is "what a `DeleteApplication` carrying `Force` does with them"; (2) the record type's doc states the correct, narrower claim — "Nothing in THIS API *creates* one" — which is what the field doc should have said; (3) an existing test asserts the write happens and reaches into the store to do it, because no wire read can.

A second, smaller symptom sits in the same pair of comments: both `remove_application_associations_of`'s doc and the inline comment above its call site scope the removal to "a forced delete", while the call is made on every `DeleteApplication` (it is a no-op for an unforced delete only because the guard above it already refused an associated application). So the crate states the removal happens on forced deletes while the code performs it unconditionally.

The sibling field `event_integration_associations` carries the IDENTICAL sentence and there it is true — `DeleteEventIntegration` refuses an associated integration and removes nothing — so the two field docs read as one rule while only one of them holds. A reader (or a future handler author) who trusts the `application_associations` doc concludes the map is only ever grown/shrunk from outside this API and that no request path mutates it, which is exactly the opposite of what `DeleteApplication` does.

## Evidence

The claim, `src/state.rs:1339-1349`:
```
    /// Every stored application association, keyed by its id. One map for every
    /// application's associations rather than one per application, so an association is
    /// stored exactly once and [`Self::application_associations_of`] is the one way to
    /// find the ones a given application has. A `BTreeMap` so list order, and therefore
    /// pagination, is deterministic.
    ///
    /// No operation of this API writes it — see [`ApplicationAssociationRecord`] — so no
    /// request path grows it and it needs no stored-resource ceiling of its own: an
    /// application this service created has no associations until the client side
    /// associates it, and `ListApplicationAssociations` reports whatever is stored here.
    pub application_associations: BTreeMap<String, ApplicationAssociationRecord>,
```

The operation that writes it, `src/ops/delete_application.rs:202-205` — unconditional, not gated on `Force`:
```
        // An association exists only as part of the application it belongs to, so a
        // forced delete takes its associations with it rather than leaving records
        // pointing at an application no read resolves.
        let dropped_associations = state.remove_application_associations_of(&id);
```

The write itself, and its own doc scoping it to `Force`, `src/state.rs:1566-1574`:
```
    /// Drop every association of the application `application_id` and answer how many
    /// were dropped: what a `DeleteApplication` carrying `Force` does with them, since
    /// an association exists only as part of the application it belongs to.
    pub fn remove_application_associations_of(&mut self, application_id: &str) -> usize {
        let before = self.application_associations.len();
        self.application_associations
            .retain(|_, record| record.application_id != application_id);
        before - self.application_associations.len()
    }
```

The record type's correct, narrower claim — "creates", not "writes" — `src/state.rs:842-845`:
```
/// Nothing in THIS API creates one: AppIntegrations publishes no create for an
/// application association (`smithy_query(query="digest")` binds a create for every
/// other resource of this service and none for this one). The association comes into
/// being on the side of the client that associates the application, ...
```

The sibling field carrying the same sentence where it IS true, `src/state.rs:1356-1360`:
```
    /// No operation of this API writes it — see [`EventIntegrationAssociationRecord`] —
    /// so no request path grows it and it needs no stored-resource ceiling of its own: ...
```
(`src/ops/delete_event_integration.rs:167-177` refuses an associated integration instead of removing anything, so nothing writes `event_integration_associations`.)

Test coverage proving the write exists, `tests/all/application_deletion.rs:502-510`:
```
            // The associations the application held went with it: no wire read can reach
            // them once the application is gone, so the store is where this is checked.
            assert_eq!(
                stored_association_count(&emulator, &id),
                0,
                "case {label:?}: expected the application's associations to be dropped \
                 with it, got {}",
                stored_association_count(&emulator, &id)
            );
```
and its reader, `tests/all/application_deletion.rs:92-96`, which locks the store and counts `guard.application_associations_of(application_id)`. No test pins the field doc's "no operation writes it" sentence, so nothing justifies it.

## Steps to Reproduce

1. Read `src/state.rs:1345`: "No operation of this API writes it — see [`ApplicationAssociationRecord`] — so no request path grows it", documenting the `application_associations` store.
2. Read `src/ops/delete_application.rs:205`: `let dropped_associations = state.remove_application_associations_of(&id);` — reached on every `DeleteApplication`, with no `Force` guard.
3. Read `src/state.rs:1569-1573`: that helper runs `self.application_associations.retain(..)`, i.e. it writes the map the doc says no operation writes — and its own doc scopes the removal to "a `DeleteApplication` carrying `Force`", which the unconditional call site contradicts.
4. Confirm the write is observable and already pinned: `tests/all/application_deletion.rs:504-510` asserts `stored_association_count(&emulator, &id) == 0` after the delete, reading the store because no wire read can.
5. Compare the sibling at `src/state.rs:1356`, which carries the identical sentence and IS true, since `src/ops/delete_event_integration.rs:167-177` refuses an associated event integration rather than removing its association records.
