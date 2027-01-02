Issue-Source: trace-sweep-divergence
Issue-Trace: mailmanager-public-auth-ingress-point-tls-policy-is-fixed
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mailmanager-public-auth-ingress-point-tls-policy-is-fixed
Issue-Shape-Id: com.amazonaws.mailmanager#MailManagerSvc
Issue-Key: mailmanager|GetIngressPoint|2xx->2xx|$.IngressPointAuthConfiguration.IngressPointPasswordConfiguration.SmtpPasswordVersion
Issue-Key: mailmanager|UpdateIngressPoint|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.mailmanager#MailManagerSvc
Issue-Trace-Services: com.amazonaws.mailmanager#MailManagerSvc
Issue-Commit: e45e29df9d8977c1ac8ea9d30f877aba15cbeb4a

# mailmanager ingress endpoint responses diverge: SmtpPasswordVersion form and the FIPS TlsPolicy refusal message

> _Note: this issue was identified against the code base at commit `e45e29df9d8977c1ac8ea9d30f877aba15cbeb4a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIngressPoint

## Description
Two independent defects in the mailmanager ingress-endpoint surface, both surfaced by the fixture `mailmanager-public-auth-ingress-point-tls-policy-is-fixed`. Both must be closed before this issue is submitted.

Cause 1 of 2: GetIngressPoint reports IngressPointAuthConfiguration.IngressPointPasswordConfiguration.SmtpPasswordVersion as an RFC 3339 date-time instead of a password-generation version token.
  AWS: Smithy: IngressPointPasswordConfiguration$SmtpPasswordVersion targets `String` (no @pattern, no @timestampFormat, NOT a `Timestamp` member), documented as "The current password expiry timestamp of the ingress endpoint resource". The sibling member that IS a timestamp, PreviousSmtpPasswordExpiryTimestamp, targets `Timestamp`. Recorded behavior only for the exact lexical form: every recorded GetIngressPoint response for a password-authenticated endpoint carries an SmtpPasswordVersion whose shape class is NOT an RFC 3339 date-time string — it is an opaque version token that changes when the password generation behind the endpoint is rotated. The value itself is per-run and is not asserted literally by the fixture; only its SHAPE is a requirement.
  Emulator: GetIngressPoint answers 200 with `SmtpPasswordVersion` rendered as an RFC 3339 date-time, e.g. the replay reports `$.IngressPointAuthConfiguration.IngressPointPasswordConfiguration.SmtpPasswordVersion: value_mismatch (expected '<shaped-not-asserted>', got '2027-01-02T11:48:37.121Z')`. The value is derived straight from the instant the generation was recorded and formatted with `aws_smithy_types::date_time::Format::DateTime`, so it is indistinguishable from a modelled Timestamp member. The same wrong-shaped value is served on every read of the endpoint (three GetIngressPoint steps in this fixture: task#4, task#6, task#8).
  Why: a client that persists SmtpPasswordVersion to detect rotation, or that round-trips it into storage typed for a version token rather than a timestamp, gets a value of the wrong lexical class — and a client that parses the member as a date-time against real AWS (where it is not one) silently behaves differently against the emulator, so a rotation test that passes here fails on AWS. It also conflates the version marker with PreviousSmtpPasswordExpiryTimestamp, the member that genuinely is a timestamp.
  Fix: the state projection that builds the password configuration — `IngressPointRecord::auth_configuration` and the `smtp_password_version` helper it calls — must mint an opaque generation token (one that still changes on every rotation and still orders with the generations) rather than re-rendering the recorded instant as an RFC 3339 date-time. PreviousSmtpPasswordVersion, built from the same helper, must change with it.
  Traces: mailmanager-public-auth-ingress-point-tls-policy-is-fixed#task#4 (representative), and the same cluster's task#6 and task#8.

Cause 2 of 2: UpdateIngressPoint refuses a TlsPolicy change involving FIPS with the wrong ValidationException message.
  AWS: Smithy: UpdateIngressPoint models ValidationException (HTTP 400, "The request validation has failed. For details, see the accompanying error message."); UpdateIngressPointRequest$TlsPolicy is a `TlsPolicy` enum whose values are REQUIRED | OPTIONAL | FIPS and whose documentation states "Valid values are REQUIRED, OPTIONAL. Only ingress endpoints using REQUIRED or OPTIONAL as TlsPolicy can be updated." Recorded behavior for the MESSAGE: AWS answers HTTP 400 with `__type` `com.amazon.pancetta#ValidationException` and the fixed message text `TlsPolicy cannot be updated from or to FIPS value` — one message covering BOTH directions (a request naming FIPS, and an endpoint already on FIPS). That message is entirely fixed text: it quotes no id, no value from the request and nothing from state.
  Emulator: the status (400) and the error code (ValidationException) match, but the message is `Only ingress endpoints using REQUIRED or OPTIONAL as TlsPolicy can be updated.` — the emulator has lifted the two sentences of the Smithy member documentation into two distinct refusal messages (`Valid values are REQUIRED, OPTIONAL.` for a request that NAMES FIPS, and the above for an endpoint that already CARRIES FIPS) instead of the single sentence AWS actually returns. Replay: `$.Message: value_mismatch (expected 'TlsPolicy cannot be updated from or to FIPS value', got 'Only ingress endpoints using REQUIRED or OPTIONAL as TlsPolicy can be updated.')`.
  Why: the error message is part of the contract. A client that branches on the refusal text, or an operator reading the failure, cannot tell from the emulator's wording that FIPS is the thing being refused; and a test fixture asserting AWS's wording fails against the emulator even though the call was refused for the right reason.
  Fix: UpdateIngressPoint's TlsPolicy validation — the two refusal branches in the operation handler and the two message constants in the service's state module that they draw from — must collapse to AWS's single fixed sentence for both the request-names-FIPS and the endpoint-is-on-FIPS cases. The unrelated public-AUTH/OPTIONAL refusal is a different rule and is not part of this cause.
  Traces: mailmanager-public-auth-ingress-point-tls-policy-is-fixed#task#5.

Neither cause is covered by an existing open issue. The open stub issues `20261229T143122Z-mailmanager-updateingresspoint-stub.md` and `20261229T143510Z-mailmanager-updateingresspoint-stub.md` describe UpdateIngressPoint as an unimplemented 501 scaffold; that is stale — the operation is implemented and now answers a modelled 400, so those issues do not cover Cause 2's wrong message text. `20261231T165628Z-mailmanager-createingresspoint-refuses-a-public-auth-ingress-endpoint.md` concerns CreateIngressPoint's public-AUTH TlsPolicy refusal, a different operation and a different rule. The replay report marked both clusters with an empty `owned_by` and an empty `stub_path`.

## Evidence
Replay of trace set simparity-wire-aws-v1 (emulator up, /__admin/health 200; 262 steps, 235 passed, score 89.7%).

Cause 1 — fixture `mailmanager-public-auth-ingress-point-tls-policy-is-fixed`, step `task#4` (cluster also covers task#6 and task#8), operation GetIngressPoint, verdict mismatch, expected_status 200 / actual_status 200:
  $.IngressPointAuthConfiguration.IngressPointPasswordConfiguration.SmtpPasswordVersion: value_mismatch (expected '<shaped-not-asserted>', got '2027-01-02T11:48:37.121Z')
Expected: a value of the shape class AWS records for SmtpPasswordVersion (an opaque per-generation version token; the literal value is per-run and not asserted). Actual: an RFC 3339 date-time. Emulator source: `services/service-com-amazonaws-mailmanager-mailmanagersvc/src/state.rs` — `smtp_password_version()` at line 1308 formats the recorded instant with `Format::DateTime`, and `IngressPointRecord::auth_configuration()` sets `smtp_password_version` from it at line 1473 (and `previous_smtp_password_version` at lines 1479-1480).

Cause 2 — fixture `mailmanager-public-auth-ingress-point-tls-policy-is-fixed`, step `task#5`, operation UpdateIngressPoint, verdict mismatch, expected_status 400 / actual_status 400:
  $.Message: value_mismatch (expected 'TlsPolicy cannot be updated from or to FIPS value', got 'Only ingress endpoints using REQUIRED or OPTIONAL as TlsPolicy can be updated.')
Status (400) and error code (ValidationException) agree; only the message diverges. Fixed text required: `TlsPolicy cannot be updated from or to FIPS value` — no variable parts. Emulator source: `services/service-com-amazonaws-mailmanager-mailmanagersvc/src/ops/update_ingress_point.rs` lines 277-295 (the two FIPS branches) drawing on `state.rs` line 1223 (`UPDATABLE_TLS_POLICY_VALUES`) and lines 1233-1234 (`TLS_POLICY_NOT_UPDATABLE`).

## Steps to Reproduce
1. Boot the mailmanager emulator from this checkout.
2. Replay fixture `mailmanager-public-auth-ingress-point-tls-policy-is-fixed` from trace set simparity-wire-aws-v1.
3. Cause 1: at step task#4 (and again at task#6 and task#8) call GetIngressPoint on the password-authenticated public ingress endpoint created earlier in the fixture and inspect IngressPointAuthConfiguration.IngressPointPasswordConfiguration.SmtpPasswordVersion — the emulator returns an RFC 3339 date-time where AWS returns an opaque version token.
4. Cause 2: at step task#5 call UpdateIngressPoint on that endpoint with TlsPolicy=FIPS (and likewise update an endpoint already on FIPS to REQUIRED/OPTIONAL). The emulator answers HTTP 400 ValidationException with Message 'Only ingress endpoints using REQUIRED or OPTIONAL as TlsPolicy can be updated.' where AWS answers HTTP 400 ValidationException with Message 'TlsPolicy cannot be updated from or to FIPS value'.
