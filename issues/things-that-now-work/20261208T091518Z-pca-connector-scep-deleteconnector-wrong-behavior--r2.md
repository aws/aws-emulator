Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Commit: 7b47b075edf4dbac2671622b59d771e63de3d52d

# SCEP enrolment authenticates a challenge password without re-checking that the connector is still serving

_Filed: 2026-12-08T09:15:18Z_
_Operation: DeleteConnector | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `7b47b075edf4dbac2671622b59d771e63de3d52d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::service::scep::enrolment::authenticated` takes this service's store lock afresh, settles the clock, resolves the addressed connector and then matches the presented challenge password against that connector's stored passwords — but it never checks the connector's `ConnectorStatus`. Its own `Authentication::Refused` doc states the opposite rule ("including ... one whose record says it is not serving"), and the sibling control-plane reader `GetChallengePassword` enforces exactly that rule before handing a password out.

The only status check on this path is made earlier, in `ScepDataPlane::serve`, and the lock is released before `pki_operation` awaits Amazon Web Services Private CA for the CA certificate. A `DeleteConnector` accepted during that await puts the connector into `DELETING` (`DeleteConnector`'s handler calls `begin_deletion`, which sets `STATUS_DELETING` and schedules removal `TRANSITION_SPAN` later). When `authenticated` then re-reads the record under its own lock, the record is still there in `DELETING`, the password matches, and the enrolment proceeds to have the private CA issue a certificate — i.e. an accepted delete is not honored by the one path that consumes the connector's secrets, turning what the module's own rule says is a refusal into a success.

## Evidence

The documented rule and the code that does not implement it are in the same file:

services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/service/scep/enrolment.rs:293-295
```
    /// None of them is — including a connector that holds none at all, and one whose record
    /// says it is not serving.
    Refused,
```
services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/service/scep/enrolment.rs:314-327
```
    let mut store = store.lock();
    // The connector's record, up to date with the clock, exactly as every other reader of it
    // sees it.
    store.settle(now);
    let Some(connector) = store.connector_addressed(addressed) else {
        return Authentication::Refused;
    };
    let matched = connector.challenges.values().any(|challenge| {
        ::aws_lc_rs::constant_time::verify_slices_are_equal(
            challenge.password.as_bytes(),
            password.as_bytes(),
        )
        .is_ok()
    });
```
(no `is_active()` / `is_deleting()` test anywhere in this function)

The sibling reader in the same crate applies the rule the enrolment skips:
services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/ops/get_challenge_password.rs:177-183
```
        let serving = store
            .owning_connector(&region, &input.challenge_arn)
            .is_some_and(crate::state::StoredConnector::is_active);
        let stored = store
            .challenge(&region, &input.challenge_arn)
            .filter(|_| serving)
            .ok_or_else(|| not_found(&input.challenge_arn))?;
```
and its test states the same rule as a crate-wide one:
services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/tests/all/challenge_password_connector_state.rs:13-15
```
//! the response carries no password. That is the SAME precondition the sibling that MINTS a
//! password holds a caller to, so the password cannot be reached through the reader after the
//! create has begun refusing it.
```

The window exists because the status read and the password check are separated by an await, with the lock released in between:
services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/service/scep.rs:222-234 (status read under the lock, then the guard is dropped) and src/service/scep/enrolment.rs:120-137 (`authority_certificate(...).await` before `enrol(...)`, which calls `authenticated`).

The delete that is not honored:
services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/ops/delete_connector.rs:189-191
```
        if let Some(stored) = store.connector_mut(&region, &input.connector_arn) {
            stored.begin_deletion(now);
        }
```
services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/state.rs:450-461 (`begin_deletion` sets `STATUS_DELETING` and schedules `PendingOutcome::Removed` at `now + TRANSITION_SPAN`).

Test coverage: `tests/all/challenge_password_connector_state.rs` pins the control-plane half of the rule; `tests/all/connector_scep_enrolment.rs` exercises the enrolment but (per the code above) no case covers an enrolment whose connector moved to `DELETING` after the plane's status read.

## Steps to Reproduce

1. Create a connector (`POST /connectors`) and let its `CREATING -> ACTIVE` transition come due; create a challenge for it (`POST /challenges`) and keep the returned `Password`.
2. Issue a `PKIOperation` to the connector's published `Endpoint` with a well-formed `PKCSReq` carrying that password.
3. While that request is awaiting the private CA's `GetCertificateAuthorityCertificate` answer, call `DELETE /connectors/{ConnectorArn}` for the same connector: the record moves to `DELETING` (confirm with `GET /connectors/{ConnectorArn}`).
4. Observe that the in-flight enrolment still reaches `enrolment::authenticated`, which resolves the `DELETING` record via `connector_addressed` and matches the password, so the certificate is issued — while `GET /challengePasswords/{ChallengeArn}` for the same challenge now answers 404 because the connector is not serving.
