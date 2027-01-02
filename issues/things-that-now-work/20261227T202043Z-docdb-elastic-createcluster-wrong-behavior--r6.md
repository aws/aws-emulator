Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.docdbelastic#ChimeraDbLionfishServiceLambda
Issue-Commit: 15691492992fabcf7254e48c5d19c5176c92d562

# `drop`/`dropDatabase` forget the shard key outside the documents critical section, breaking the command layer's own lock-order rule and leaving a sharded namespace the volume does not hold

_Filed: 2026-12-27T20:20:43Z_
_Operation: CreateCluster | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `15691492992fabcf7254e48c5d19c5176c92d562`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The elastic data plane's command layer states its lock order once, at the top of the module, and says nothing in it takes the two storage locks the other way round. Two of its own branches do.

`shardCollection` creates the collection and records its shard key inside ONE critical section that holds `lock_shard_keys()` and then `lock_documents()` — the declared order — which is what makes "every sharded namespace is a collection the volume holds" an invariant (the crate's own lock-order suite states it in exactly those words).

The `drop` and `dropDatabase` branches undo it in the OPPOSITE order and in TWO critical sections: the collection is removed from the volume inside `delegate`, which takes and releases `lock_documents()`, and only afterwards does the branch take `lock_shard_keys()` to forget the namespace. Between the two, the shard-key map names a namespace the volume no longer holds, so any path that holds both locks at once observes the invariant broken.

`ClusterStorage::capture()` is exactly such a path, and it is the one that PERSISTS what it sees: a `CreateClusterSnapshot` whose `capture()` interleaves that window stores a `CapturedData` whose `shard_keys` names a collection its `documents` do not contain. `ClusterStorage::holding` copies both onto any cluster `RestoreClusterFromSnapshot` rebuilds from that snapshot, and there the stale entry can never be cleared: `shard_collection` refuses the namespace with `a collection '<ns>' already exists` because `keys.key_of(&namespace).is_some()`, while a `drop` of the absent collection is refused by the document engine, so `refusal::served(&reply)` is false and the `forget` the branch guards behind it never runs. The namespace is permanently unusable on the restored cluster.

The same window is observable without a snapshot too: until the branch reaches `lock_shard_keys()`, an `insert` into the just-dropped namespace is still screened against the stale key, so a document carrying no value at that field is refused `Insert for sharded collection must have shardKey` for a collection nothing shards any more.

The fix is local to the two branches — hold the shard-key lock across the delegate in the declared order, so the drop and the forget are one critical section, the way `shardCollection` makes the create and the record one.

## Evidence

The rule the module states for itself — `src/state/cluster_data_plane/commands.rs:31-32`:
```
//! LOCK ORDER inside one command: the control-plane store first (the facts), then this
//! cluster's shard keys, then its documents. Nothing here takes them the other way round.
```

The branch that holds both in that order, atomically — `src/state/cluster_data_plane/commands.rs:164-168`:
```
        "shardCollection" => {
            let mut keys = socket.storage.lock_shard_keys();
            let mut volume = socket.storage.lock_documents();
            sharding::shard_collection(&mut volume, &mut keys, command, argument)
        }
```

The two branches that take them the other way round, in two separate critical sections — `src/state/cluster_data_plane/commands.rs:247-266`:
```
        // A collection that is gone is sharded no longer, and neither is any collection of a
        // database that is gone: the keys are the cluster's record of its own namespaces.
        "drop" => {
            let collection = collection_of(argument, name)?;
            let reply = delegate(socket, session, &facts, database, command)?;
            if refusal::served(&reply) {
                socket
                    .storage
                    .lock_shard_keys()
                    .forget(&format!("{database}.{collection}"));
            }
            Ok(reply)
        }
        "dropDatabase" => {
            let reply = delegate(socket, session, &facts, database, command)?;
            if refusal::served(&reply) {
                socket.storage.lock_shard_keys().forget_database(database);
            }
            Ok(reply)
        }
```
…where `delegate` is what takes (and releases) the documents lock — `src/state/cluster_data_plane/commands.rs:286-289`:
```
    let mut volume = socket.storage.lock_documents();
    Ok(engine_commands::execute(
        served, facts, &mut volume, database, command,
    ))
```

The invariant those two branches break, stated by the crate's own lock-order suite — `tests/all/snapshot_capture_lock_order.rs:66-71`:
```
/// Shard one collection exactly as a `shardCollection` command does: the shard keys first, then
/// the documents, which is the order the command layer declares and holds.
///
/// Both the collection and its key come into being inside this ONE critical section, which is
/// what makes "every sharded namespace is a collection the volume holds" an invariant any path
/// holding both locks observes.
```

The path that holds both locks and persists what it sees — `src/state/cluster_data_plane.rs:197-209`:
```
    /// Both halves are taken at ONE instant, so what the snapshot carries is a volume and the
    /// keys the collections in it were sharded on as they stood together. The two locks are
    /// therefore held at once, and so are taken in the order every path that holds both takes
    /// them in — the shard keys first, then the documents ([`commands`]).
    #[must_use]
    pub fn capture(&self) -> SnapshotData {
        let shard_keys = self.lock_shard_keys();
        let documents = self.lock_documents();
        Arc::new(CapturedData {
            documents: documents.duplicate(),
            shard_keys: shard_keys.clone(),
        })
    }
```
called under this service's store guard by `src/ops/create_cluster_snapshot.rs:210-214`:
```
        let data = guard
            .cluster_planes
            .get(&input.cluster_arn)
            .map(|plane| plane.storage().capture())
            .unwrap_or_default();
```
and copied onto a restored cluster by `src/state/cluster_data_plane.rs:165-172`:
```
    pub fn holding(captured: Option<&CapturedData>) -> Self {
        let storage = Self::default();
        if let Some(captured) = captured {
            *storage.lock_documents() = captured.documents.duplicate();
            *storage.lock_shard_keys() = captured.shard_keys.clone();
        }
        storage
    }
```

Why a stale entry is permanent — `src/state/cluster_data_plane/sharding.rs:177-179`:
```
    if keys.key_of(&namespace).is_some() || volume.collection(&database, &collection).is_some() {
        return Err(collection_already_exists(&namespace));
    }
```
and the only site that clears one — `src/state/cluster_data_plane/sharding.rs:84-87`:
```
    /// Forget the collection `namespace`, which dropping that collection does.
    pub fn forget(&mut self, namespace: &str) {
        self.sharded.remove(namespace);
    }
```
reached only from the two branches above, and only when `refusal::served(&reply)` holds — which a `drop` of an absent collection does not satisfy.

Also quoted: the storage-wide rule at `src/state/cluster_data_plane.rs:104-109`:
```
/// LOCK ORDER: every member is behind a plain, non-reentrant lock, so a path that holds more
/// than one of them at a time takes them in ONE order and never the reverse — this service's
/// control-plane store first (the facts), then the shard keys, then the documents, the order
/// the command layer declares and holds ([`commands`]).
```

Test coverage: `tests/all/snapshot_capture_lock_order.rs` exercises `shardCollection` concurrently with `capture()` only — it never drives a `drop`; a grep of `tests/` for `dropDatabase|lock_shard_keys|forget` matches only that suite's `shard()` helper (line 74) and its collection count (line 290). `tests/all/cluster_mongo_data_plane.rs` drives `drop` single-threaded, so nothing pins the current, non-atomic ordering.

## Steps to Reproduce

1. Create an elastic cluster (`POST /cluster`) and read `cluster.clusterEndpoint` from the response.
2. Open a MongoDB session on that endpoint, authenticate as the administrator, and send `shardCollection` for `shop.orders` with `{ "tenant": "hashed" }`; insert a document carrying `tenant`.
3. Read `src/state/cluster_data_plane/commands.rs:249-259`: the `drop` branch calls `delegate(..)` — which takes and releases `lock_documents()` at line 286 — and only afterwards takes `lock_shard_keys()` to `forget("shop.orders")`. The two locks are never held together, so the collection leaves the volume before the key leaves the map.
4. From that session send `drop: "orders"`, and concurrently call `CreateClusterSnapshot` on the same `clusterArn` in a loop so that `ClusterStorage::capture()` (`src/state/cluster_data_plane.rs:202-209`) acquires `lock_shard_keys()` + `lock_documents()` inside that window.
5. Observe a snapshot whose `CapturedData.shard_keys` still names `shop.orders` while its `documents` no longer holds that collection — the exact pair `tests/all/snapshot_capture_lock_order.rs:69-71` declares impossible for any path holding both locks.
6. Call `RestoreClusterFromSnapshot` on that snapshot: `ClusterStorage::holding` (`src/state/cluster_data_plane.rs:165-172`) copies both halves onto the new cluster.
7. On the restored cluster's endpoint send `shardCollection` for `shop.orders`: it is refused `code 48, "a collection 'shop.orders' already exists"` (`sharding.rs:177-179`) although the volume holds no such collection.
8. Send `drop: "orders"` on the restored cluster to clear it: the document engine refuses it (the collection does not exist), so `refusal::served(&reply)` is false and `forget` never runs — the namespace stays permanently unshardable.
