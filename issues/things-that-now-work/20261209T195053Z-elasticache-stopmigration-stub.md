Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: elasticache.stop-migration-on-idle-serverless-cache-rejected
Issue-Shape-Id: com.amazonaws.elasticache#AmazonElastiCacheV9
Issue-Key: elasticache.stop-migration-on-idle-serverless-cache-rejected|run#11|AssertionError|assert refused == (
Issue-Commit: 3af908dbdabb8d6365f130de9a8c9dcadd634cc4

# Implement elasticache StopMigration: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `3af908dbdabb8d6365f130de9a8c9dcadd634cc4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StopMigration

## Description
`StopMigration` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-elasticache-amazonelasticachev9/src/ops/stop_migration.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `StopMigration` call, so each one unblocks only when `StopMigration` works: `elasticache.stop-migration-on-idle-serverless-cache-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-elasticache-amazonelasticachev9/src/ops/stop_migration.rs`. Replaying the corpus, the emulator refused the `StopMigration` call: File "run.py", line 461, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_elasticache_stop_migration_on_idle_serverless_cache_rejected.py", line 109, in run
    assert refused == (
           ^^^^^^^^^^^^
AssertionError: StopMigration on an idle cache answered ('NotImplemented', 'operation StopMigration is scaffolded but not implemented in this emulator')

## Steps to Reproduce
Boot the elasticache emulator
Call StopMigration and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
