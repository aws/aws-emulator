Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Commit: 9e4cb6301b6c52b21860318ec58b954df0ead403

# TaggableMut states a timestamp invariant it does not hold: the "mark the record changed" branch is written twice and the tag map is a public mutable borrow

_Filed: 2026-12-29T02:01:18Z_
_Operation: TagResource | Class: maintainability_

> _Note: this issue was identified against the code base at commit `9e4cb6301b6c52b21860318ec58b954df0ead403`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`TaggableMut` is the one borrow both tagging writes land on. Its doc states the invariant that makes the type worth having: the record's change instant is reachable only through `merge_tags`, "so a tag write cannot change the record and leave the instant it reports behind". Two things in the code directly under that sentence make the statement untrue, and they are the kind of drift the type exists to prevent:

1. `remove_tags` writes `*self.updated_at = now` as well, so the timestamp is reachable through TWO methods, not the one the doc names. The rule "when the map ends up different, stamp `now`" is therefore implemented twice, as two copies of the same `if changed { *self.updated_at = now; }` branch that can drift (one already drifted out of the doc).
2. `tags` is a PUBLIC mutable borrow of the record's map, so any holder can insert or remove an entry without the private timestamp moving — which is exactly what the sentence says cannot happen. `tag_resource.rs` already reaches into `target.tags` directly (reads, today) while the ceiling is computed, so the escape hatch is in use.

The fix is confined to the type: fold the "mark changed, stamp now" branch into one private helper the two methods share, and expose the map through a read-only accessor (`len`/`contains_key`) instead of `pub tags`, so the invariant the doc asserts is the one the compiler enforces. No response and no existing test changes: `merge_tags` and `remove_tags` keep the exact same observable behaviour, including the no-op case that leaves `UpdatedAt` where it was.

## Evidence

The invariant, stated on the type — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs:748-762:
```
/// A connector and a challenge each keep their own tag map and their own `updated_at`, so one
/// borrow carries both halves of a tag write — the map the write lands on, and the timestamp
/// the write moves. The timestamp is reachable only through [`Self::merge_tags`], so a tag
/// write cannot change the record and leave the instant it reports behind.
#[derive(Debug)]
pub struct TaggableMut<'a> {
    /// The resource's own tags: the very map [`...::tags_of`]
    /// reads back.
    pub tags: &'a mut BTreeMap<String, String>,
    /// The instant the record was last changed, as the resource reports it.
    updated_at: &'a mut SystemTime,
}
```

Copy 1 of the branch — state.rs:791-794 (`merge_tags`):
```
        if changed {
            *self.updated_at = now;
        }
        changed
```

Copy 2, in the method the doc does not name — state.rs:816-819 (`remove_tags`):
```
        if changed {
            *self.updated_at = now;
        }
        changed
```

The public mutable map is already reached from outside the two methods — src/ops/tag_resource.rs:240-245:
```
        let total = target.tags.len()
            + input
                .tags
                .keys()
                .filter(|key| !target.tags.contains_key(key.as_str()))
                .count();
```

Tests that pin both copies' behaviour and must stay green unchanged: tests/all/tag_updated_at.rs:423 `tagging_moves_updated_at_exactly_when_it_changes_the_record` (merge side, including "a merge of entries the record already carried … leaves `UpdatedAt` where it was", module doc lines 5-9) and tests/all/untag_resource.rs:522 `a_removal_moves_updated_at_only_when_it_dropped_something` (removal side, assertions at :573, :579, :594).

## Steps to Reproduce

1. Read services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs:748-762 — the doc asserts the change instant is reachable only through `merge_tags`.
2. Read state.rs:791-794 and state.rs:816-819 — the same `if changed { *self.updated_at = now; }` branch appears in both `merge_tags` and `remove_tags`, so the timestamp has two writers, not one.
3. Note `pub tags: &'a mut BTreeMap<String, String>` on the same struct: a holder can mutate the record's tag map without touching the private `updated_at`, contradicting the "so a tag write cannot change the record and leave the instant it reports behind" clause.
4. Confirm the escape hatch is reachable today: src/ops/tag_resource.rs:240-245 uses `target.tags` directly.
