Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: a101658d7f27c166b8c57edbb2772f897681d40f

# A replacement that changes a sharded collection's shard key VALUE is admitted outside a replayable write, where the same change written with $set is refused

_Filed: 2026-12-08T21:51:14Z_
_Operation: CreateCluster | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `a101658d7f27c166b8c57edbb2772f897681d40f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

Every elastic cluster this crate mints opens a MongoDB-wire data plane (`CreateCluster` -> `state::cluster_data_plane::open_cluster_plane`), and every `update` of a SHARDED collection on that plane is screened by `state::cluster_data_plane::sharding::statement_respects_the_shard_key`. That function states, and the crate's own test states, one rule: a statement that ALTERS a stored document's shard key is carried out only as a write the cluster can replay (a retryable write or a statement of a multi-statement transaction) and is refused outside one.

The modifier branch of `changes_the_shard_key` implements that rule: `{"$set": {"tenant": "globex"}}` on a collection sharded on `tenant` is refused with the IllegalOperation refusal on a non-retryable write. The REPLACEMENT branch does not: for a change made of plain fields it answers `query::value_at(update, field).is_none()`, i.e. it reports "this alters the key" only when the replacement OMITS the key. A replacement that carries a DIFFERENT value at the shard key — `{"tenant": "globex", "total": 2}` applied to a document stored with `tenant: "acme"` — is therefore answered "does not alter the key" and is handed straight to the document engine on a write the cluster cannot replay, so the document's shard assignment moves and the client is answered `ok: 1` instead of the refusal the module's own rule prescribes.

So one and the same change (set the shard key to a new value) is refused when expressed with a modifier and carried out when expressed as a whole-document replacement. The function's own first doc sentence — "Whether the change `update` carries would alter the value at `field` of the document it is applied to" — is false for exactly this input.

## Evidence

The rule the crate states, in the doc of the function that screens every statement:

`src/state/cluster_data_plane/sharding.rs:214-218`
```
/// * the shard a stored document belongs to is the hash of its shard key, so altering that key
///   moves the document from one shard to another: the cluster carries that out only for a
///   write it can REPLAY — a retryable write, or a statement of a multi-statement transaction,
///   which is what `retryable` says the command is — and refuses it outside one. A replacement
///   that would leave the document without the key is such a change too.
```

The gate that applies it, `src/state/cluster_data_plane/sharding.rs:233-235`:
```
    if !retryable && changes_the_shard_key(update, field) {
        return Err(shard_key_update_needs_a_retryable_write());
    }
```

The code that answers it, `src/state/cluster_data_plane/sharding.rs:251-262`:
```
/// Whether the change `update` carries would alter the value at `field` of the document it is
/// applied to.
...
fn changes_the_shard_key(update: &Document, field: &str) -> bool {
    if !update.keys().any(|modifier| modifier.starts_with('$')) {
        return query::value_at(update, field).is_none();
    }
```
A replacement carrying ANY value at `field` — including a value different from the stored one — returns `false` here, so the gate above lets it through on a non-retryable write.

The crate's own test states the same rule and pins the two outcomes that disagree, `src/state/cluster_data_plane/sharding.rs:532-534`:
```
    /// RULE: an upserting statement of a sharded collection is targeted by the shard key its
    /// FILTER pins, and a statement altering the shard key of a document the collection holds
    /// is carried out only as a write the cluster can replay.
```
with `immutable = Some(ILLEGAL_OPERATION_CODE)` (`sharding.rs:547`) and the rows
`sharding.rs:597-604` — "a change of the key itself", `{"$set": {"tenant": "globex"}}` -> `immutable` (refused), and
`sharding.rs:629-636` — "a replacement carrying the key", `{"tenant": "acme", "total": 2}` -> `None` (admitted).
The admitted row carries the SAME key value as the filter; the table has no row for a replacement carrying a DIFFERENT key value, so nothing pins the behaviour reported here.

The wiring that reaches it on the wire, `src/state/cluster_data_plane/commands.rs:196-236`:
```
        "update" => {
            ...
            let retryable = command.contains_key("txnNumber");
            ...
                    sharding::statement_respects_the_shard_key(
                        &keys,
                        &namespace,
                        statement.get("upsert").is_some_and(query::truthy),
                        retryable,
```

## Steps to Reproduce

1. CreateCluster with authType PLAIN_TEXT and read `cluster.clusterEndpoint`; connect a MongoDB driver to that host:port and authenticate as the administrator.
2. Send `shardCollection` for `shop.orders` with key `{ "tenant": "hashed" }`.
3. Insert `{ "tenant": "acme", "total": 1 }` into `shop.orders`.
4. Send a NON-retryable `update` (no `txnNumber`) with one statement `q = { "tenant": "acme" }`, `u = { "tenant": "globex", "total": 2 }` (a whole-document replacement that moves the shard key to a new value).
5. Observe the reply is `ok: 1` with the replacement applied — the shard key moved on a write the cluster cannot replay.
6. Send the equivalent change as modifiers instead: `u = { "$set": { "tenant": "globex" } }`, same non-retryable command. Observe it IS refused with code 20 and "Must run update to shard key field in a multi-statement transaction or with retryWrites: true." — the two forms of one change disagree.
