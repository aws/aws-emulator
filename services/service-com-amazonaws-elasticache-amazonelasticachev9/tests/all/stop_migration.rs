// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `StopMigration`.
//!
//! The rules under test:
//!
//! * "Stops an ongoing data sync between the source and the serverless cache" — the sync
//!   it stops is the one recorded on the ONE stored copy of the cache the request names, so
//!   a later read of that cache reports the stopped phase;
//! * "The migration remains open and the data sync can be restarted" — the record is NOT
//!   closed, so the cache still carries its migration and a `StartMigration` syncs it
//!   again;
//! * "This operation is valid only while the migration is syncing; during cutover it
//!   returns `InvalidServerlessCacheStateFault`" — a cache carrying no migration at all is
//!   refused with its own not-under-migration fault, and one whose migration is in any
//!   other phase with the state fault, both of which leave the record exactly as it was;
//! * a cache the account does not hold is that resource's own not-found, and a request
//!   that names no cache at all is the modelled parameter refusal.
//!
//! The tests are tables: the rows span every phase an open migration can be in, each way a
//! request can name no cache, and the case the name is sent in — so no single recorded
//! request is what makes them pass.
//!
//! Every assertion goes over the wire through the same router the production emulator
//! mounts. The one exception is the migration the stop acts on: it is opened by
//! `PrepareMigration`, which is still a scaffolded 501 with its own gap issue
//! (`20261209T195053Z-elasticache-preparemigration-stub.md`), so the suite seeds the
//! migration through [`crate::harness::Emulator::with_state`] — the same store the
//! handlers read — and then asserts over the wire that every answer is computed FROM it.

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::harness::{params, poll_until, Emulator, Reply, REGION};

/// One row of the name table: the case, the pairs the request carries, and the status plus
/// wire code it must be answered with.
type NameCase = (&'static str, Vec<(&'static str, &'static str)>, u16, &'static str);

/// Create one serverless cache and read it back until the clock has settled it at
/// `available` — the state a cache whose data is being migrated is in.
async fn create_settled_cache(emulator: &Emulator, case: &str, name: &str) {
    let created = emulator
        .call(
            "CreateServerlessCache",
            &params(&[("ServerlessCacheName", name), ("Engine", "valkey")]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: the create must answer 200, got {} {}",
        created.status, created.body
    );
    poll_until(
        emulator,
        REGION,
        case,
        "the new cache settling at available",
        "DescribeServerlessCaches",
        &params(&[("ServerlessCacheName", name)]),
        |reply| reply.text("Status") == Some(state::SERVERLESS_STATUS_AVAILABLE),
    )
    .await;
}

/// Open a migration on the stored serverless cache `name`, in `phase`.
///
/// `PrepareMigration` is still a scaffolded 501, so the record is seeded into the store the
/// handlers read rather than through the wire.
fn open_cache_migration(emulator: &Emulator, name: &str, phase: &str) {
    emulator.with_state(|store| {
        let cache = store
            .serverless_caches
            .get_mut(name)
            .unwrap_or_else(|| panic!("case {name:?}: the cache just created must be stored"));
        let mut migration = state::MigrationRecord::prepared(vec![state::SourceEndpointRecord {
            address: format!("{name}-source.example.internal"),
            port: 6379,
        }]);
        migration.status = phase.to_string();
        cache.migration = Some(migration);
    });
}

/// `StopMigration` with the pairs a row sends.
async fn stop(emulator: &Emulator, extra: &[(&str, &str)]) -> Reply {
    emulator.call("StopMigration", &params(extra)).await
}

/// `DescribeServerlessCaches` for one cache by name.
async fn describe_cache(emulator: &Emulator, name: &str) -> Reply {
    emulator
        .call(
            "DescribeServerlessCaches",
            &params(&[("ServerlessCacheName", name)]),
        )
        .await
}

/// A stop is served only while the data sync is RUNNING: the rows span every phase an open
/// migration can be in, plus a cache carrying none at all.
#[tokio::test]
async fn a_stop_is_served_only_while_the_data_sync_is_syncing() {
    // Each row: the case, the phase seeded on the cache (`None` for a cache carrying no
    // migration at all), the status, and the wire code the stop is answered with (`None`
    // when it must succeed).
    let rows: [(&str, Option<&str>, u16, Option<&str>); 5] = [
        (
            "a cache under no migration",
            None,
            400,
            Some("ServerlessCacheNotUnderMigrationFault"),
        ),
        (
            "a migration only prepared",
            Some(state::MIGRATION_STATUS_PREPARED),
            400,
            Some("InvalidServerlessCacheStateFault"),
        ),
        (
            "a migration an earlier stop left stopped",
            Some(state::MIGRATION_STATUS_STOPPED),
            400,
            Some("InvalidServerlessCacheStateFault"),
        ),
        (
            "a migration already cutting over",
            Some(state::MIGRATION_STATUS_CUTOVER),
            400,
            Some("InvalidServerlessCacheStateFault"),
        ),
        (
            "a migration whose data sync is running",
            Some(state::MIGRATION_STATUS_SYNCING),
            200,
            None,
        ),
    ];

    for (case, phase, status, code) in rows {
        let emulator = Emulator::new();
        create_settled_cache(&emulator, case, "migrated-cache").await;
        if let Some(phase) = phase {
            open_cache_migration(&emulator, "migrated-cache", phase);
        }

        let reply = stop(&emulator, &[("ServerlessCacheName", "migrated-cache")]).await;
        assert_eq!(
            reply.status, status,
            "case {case:?}: expected HTTP {status}, got {} {}",
            reply.status, reply.body
        );
        match code {
            Some(code) => {
                assert_eq!(
                    reply.error_code(),
                    code,
                    "case {case:?}: expected the wire code {code:?}, got {}",
                    reply.body
                );
                match phase {
                    // The not-under-migration fault states that error class in the
                    // sentence the model states for it, with nothing of the request
                    // in it.
                    None => assert_eq!(
                        reply.error_message(),
                        state::SERVERLESS_NOT_UNDER_MIGRATION_MESSAGE,
                        "case {case:?}: expected the not-under-migration sentence, got {:?}",
                        reply.error_message()
                    ),
                    // The state fault reports the phase the migration IS in, which is what
                    // tells a client whether to wait for the sync or to stop asking.
                    Some(phase) => assert!(
                        reply.error_message().contains(phase)
                            && reply.error_message().contains("migrated-cache"),
                        "case {case:?}: expected a sentence naming the cache and the phase \
                         {phase:?}, got {:?}",
                        reply.error_message()
                    ),
                }
                // A refusal is not a change: the cache still carries the migration it had,
                // in the phase it was in.
                let described = describe_cache(&emulator, "migrated-cache").await;
                assert_eq!(
                    described.text("Migration/Status").map(str::to_string),
                    phase.map(str::to_string),
                    "case {case:?}: the refused cache must still carry the migration it had, \
                     got {}",
                    described.body
                );
            }
            None => {
                assert_eq!(
                    reply.text("ServerlessCacheName"),
                    Some("migrated-cache"),
                    "case {case:?}: the answer must report the cache it stopped, got {}",
                    reply.body
                );
                // "The migration remains open": the record is still there and only its
                // phase changed, in the answer and in a later read alike.
                assert_eq!(
                    reply.text("Migration/Status"),
                    Some(state::MIGRATION_STATUS_STOPPED),
                    "case {case:?}: expected the stopped phase in the answer, got {}",
                    reply.body
                );
                let described = describe_cache(&emulator, "migrated-cache").await;
                assert_eq!(
                    described.text("Migration/Status"),
                    Some(state::MIGRATION_STATUS_STOPPED),
                    "case {case:?}: expected the stored migration stopped, got {}",
                    described.body
                );
                // The cache itself is untouched: clients read and write through its
                // endpoint across a stop.
                assert_eq!(
                    described.text("Status"),
                    Some(state::SERVERLESS_STATUS_AVAILABLE),
                    "case {case:?}: the cache must stay available, got {:?}",
                    described.text("Status")
                );
                // A second stop has no running sync to stop, which is what proves the
                // phase was written rather than the answer made up.
                let again = stop(&emulator, &[("ServerlessCacheName", "migrated-cache")]).await;
                assert_eq!(
                    (again.status, again.error_code()),
                    (400, "InvalidServerlessCacheStateFault"),
                    "case {case:?}: a second stop must be refused, got {} {}",
                    again.status,
                    again.body
                );
            }
        }
    }
}

/// "The migration remains open and the data sync can be restarted": the stop leaves the
/// record on the cache, a restart is refused until it says the stopped sync's data may go,
/// and the restarted sync can be stopped again.
#[tokio::test]
async fn a_stopped_data_sync_is_restarted_from_the_open_migration() {
    let emulator = Emulator::new();
    create_settled_cache(&emulator, "the restarted cache", "restarted-cache").await;
    open_cache_migration(
        &emulator,
        "restarted-cache",
        state::MIGRATION_STATUS_SYNCING,
    );

    let stopped = stop(&emulator, &[("ServerlessCacheName", "restarted-cache")]).await;
    assert_eq!(
        stopped.status, 200,
        "the stop must answer 200, got {} {}",
        stopped.status, stopped.body
    );

    // "After StopMigration, StartMigration requires this option to restart the data sync":
    // a restart that does not say the stopped sync's data may go is refused, and the
    // migration is still open and still stopped afterwards.
    let restarted_without = emulator
        .call(
            "StartMigration",
            &params(&[("ServerlessCacheName", "restarted-cache")]),
        )
        .await;
    assert_eq!(
        (restarted_without.status, restarted_without.error_code()),
        (400, "InvalidParameterValue"),
        "a restart without ClearTargetCacheData must be refused, got {} {}",
        restarted_without.status,
        restarted_without.body
    );
    let described = describe_cache(&emulator, "restarted-cache").await;
    assert_eq!(
        described.text("Migration/Status"),
        Some(state::MIGRATION_STATUS_STOPPED),
        "the refused restart must leave the migration stopped, got {}",
        described.body
    );

    // Restarted properly, the SAME record is syncing again — so a stop is served again.
    let restarted = emulator
        .call(
            "StartMigration",
            &params(&[
                ("ServerlessCacheName", "restarted-cache"),
                ("ClearTargetCacheData", "true"),
            ]),
        )
        .await;
    assert_eq!(
        restarted.status, 200,
        "the restart must answer 200, got {} {}",
        restarted.status, restarted.body
    );
    assert_eq!(
        restarted.text("Migration/Status"),
        Some(state::MIGRATION_STATUS_SYNCING),
        "the restarted migration must report the syncing phase, got {}",
        restarted.body
    );
    let stopped_again = stop(&emulator, &[("ServerlessCacheName", "restarted-cache")]).await;
    assert_eq!(
        stopped_again.status, 200,
        "the restarted sync must be stoppable, got {} {}",
        stopped_again.status, stopped_again.body
    );
    assert_eq!(
        stopped_again.text("Migration/Status"),
        Some(state::MIGRATION_STATUS_STOPPED),
        "the second stop must report the stopped phase, got {}",
        stopped_again.body
    );
}

/// A stop names a cache the account holds: the rows span a request that names none, one
/// that names a cache nobody created, and the stored identity a name in any case resolves.
#[tokio::test]
async fn a_stop_names_one_cache_the_account_holds() {
    let emulator = Emulator::new();
    create_settled_cache(&emulator, "a cache that exists", "held-cache").await;
    open_cache_migration(&emulator, "held-cache", state::MIGRATION_STATUS_SYNCING);

    let rows: Vec<NameCase> = vec![
        (
            "no cache named at all",
            vec![],
            400,
            "InvalidParameterValue",
        ),
        (
            "a blank cache name",
            vec![("ServerlessCacheName", "   ")],
            400,
            "InvalidParameterValue",
        ),
        (
            "a cache this account does not hold",
            vec![("ServerlessCacheName", "never-created-cache")],
            404,
            "ServerlessCacheNotFoundFault",
        ),
    ];

    for (case, pairs, status, code) in rows {
        let refused = stop(&emulator, &pairs).await;
        assert_eq!(
            refused.status, status,
            "case {case:?}: expected HTTP {status}, got {} {}",
            refused.status, refused.body
        );
        assert_eq!(
            refused.error_code(),
            code,
            "case {case:?}: expected the wire code {code:?}, got {}",
            refused.body
        );
    }
    // The not-found names the cache the request asked for, which is all the service knows
    // about one it does not hold.
    let absent = stop(&emulator, &[("ServerlessCacheName", "never-created-cache")]).await;
    assert_eq!(
        absent.error_message(),
        "Serverless cache with name never-created-cache not found.",
        "expected the not-found sentence naming the requested cache, got {:?}",
        absent.error_message()
    );
    // A cache is stored under its lowercased name, so a stop that spells the name in
    // another case stops the SAME cache's data sync.
    let served = stop(&emulator, &[("ServerlessCacheName", "Held-Cache")]).await;
    assert_eq!(
        (served.status, served.text("ServerlessCacheName")),
        (200, Some("held-cache")),
        "a name in another case must resolve the stored cache, got {} {}",
        served.status,
        served.body
    );
}

/// The stop is recorded as an event of the cache — the other place a state change of this
/// service shows up.
#[tokio::test]
async fn a_stop_is_recorded_as_an_event() {
    let emulator = Emulator::new();
    create_settled_cache(&emulator, "the logged cache", "logged-stop").await;
    open_cache_migration(&emulator, "logged-stop", state::MIGRATION_STATUS_SYNCING);

    let stopped = stop(&emulator, &[("ServerlessCacheName", "logged-stop")]).await;
    assert_eq!(
        stopped.status, 200,
        "the stop must answer 200, got {} {}",
        stopped.status, stopped.body
    );

    let events = emulator
        .call(
            "DescribeEvents",
            &params(&[
                ("SourceType", state::SOURCE_TYPE_SERVERLESS_CACHE),
                ("SourceIdentifier", "logged-stop"),
            ]),
        )
        .await;
    assert_eq!(
        events.status, 200,
        "the event read must answer 200, got {} {}",
        events.status, events.body
    );
    let messages = events.all("Event/Message");
    assert!(
        messages
            .iter()
            .any(|message| message.to_ascii_lowercase().contains("migration")
                && message.to_ascii_lowercase().contains("stopped")),
        "expected an event recording the stop, got {messages:?} from {}",
        events.body
    );
}
