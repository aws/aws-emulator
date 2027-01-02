Issue-Source: trace-sweep-divergence
Issue-Trace: delete-key-waiting-period-bounds
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: delete-key-waiting-period-bounds keyless-alias-key-operations-refused
Issue-Shape-Id: com.amazonaws.paymentcryptography#PaymentCryptographyControlPlane
Issue-Key: payment-cryptography|DeleteKey|4xx->4xx|$.Message
Issue-Key: payment-cryptography|DeleteKey|4xx->4xx|$.__type
Issue-Key: payment-cryptography|GetKey|4xx->4xx|$.Message
Issue-Key: payment-cryptography|GetKey|4xx->4xx|$.__type
Issue-Key: payment-cryptography|StopKeyUsage|4xx->4xx|$.Message
Issue-Key: payment-cryptography|StopKeyUsage|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.paymentcryptography#PaymentCryptographyControlPlane
Issue-Trace-Services: com.amazonaws.paymentcryptography#PaymentCryptographyControlPlane
Issue-Commit: ce71630a42863ef7fb35c0ab3c10948aa446eb00

# payment-cryptography control plane: key operations through an existing keyless alias answer ResourceNotFoundException instead of ValidationException

> _Note: this issue was identified against the code base at commit `ce71630a42863ef7fb35c0ab3c10948aa446eb00`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteKey

## Description
Three causes, one shared root: the control plane's key-identifier resolution cannot tell an alias that EXISTS but is bound to no key from an identifier that names nothing, so every key operation addressed through a keyless alias is refused as a missing resource instead of as an invalid request. Each cause below is one operation that must be closed, each with its own fixture and step.

Root cause (shared by all three): `ComAmazonawsPaymentcryptographyPaymentcryptographycontrolplaneState::resolve_key_arn` (services/service-com-amazonaws-paymentcryptography-paymentcryptographycontrolplane/src/state.rs:939-946) returns `self.aliases.get(&name).cloned().flatten()`, so an alias row present with a `None` binding collapses into exactly the same `None` an absent name yields; `key`/`key_mut` inherit it. The store already carries the predicate that distinguishes the two states — `names_an_unbound_alias` (same file, lines 964-969, documented as "The one state resolve_key_arn cannot tell apart from an identifier that names nothing at all, and the two are different refusals") — and none of the three handlers consults it.

--- Cause 1 of 3: DeleteKey through a keyless alias ---
AWS: Smithy (services/service-com-amazonaws-paymentcryptography-paymentcryptographycontrolplane/smithy-model/com-amazonaws-paymentcryptography-paymentcryptographycontrolplane.json) — DeleteKey.KeyIdentifier targets KeyArnOrKeyAliasType (len 7..322, pattern `^arn:aws:payment-cryptography:[a-z]{2}-[a-z]{1,16}-[0-9]+:[0-9]{12}:(key/[0-9a-zA-Z]{16,64}|alias/[a-zA-Z0-9/_-]+)$|^alias/[a-zA-Z0-9/_-]+$`), and DeleteKey models BOTH ResourceNotFoundException (httpError 404) and ValidationException (httpError 400). Recorded behavior: an alias that exists in the account and carries no KeyArn is refused with `__type` `com.amazonaws.paymentcryptography.exception#ValidationException` and Message `Alias <aliasName> does not have a KeyArn assigned to it.` — fixed text `Alias ` + ` does not have a KeyArn assigned to it.` with the alias name taken verbatim from the request's KeyIdentifier (the recording's `alias/sim2real-probe-pcwait-35f0003f` is a per-run request value, not part of the requirement). ResourceNotFoundException is reserved for an identifier that resolves to no alias and no key.
Emulator: answers `__type` `ResourceNotFoundException` with NO Message member at all. Two further defects are visible in the same answer: the code is the wrong class, and the `__type` is rendered as the bare shape name where the recording (and this service's own pre-handler refusal path, which matched on the CreateKey fixtures) renders the namespace-qualified `com.amazonaws.paymentcryptography.exception#<Shape>`; a handler-built modelled error must carry the same qualified form.
Why: binding an alias after creating it is a normal CreateAlias -> UpdateAlias flow, so a keyless alias is a reachable configuration. A client that gets "resource not found" concludes the alias does not exist and re-creates a name that is already taken (earning a ConflictException) instead of binding it, and it has no Message at all to surface; it also cannot distinguish an unbound alias from a deleted one, since both answers are byte-identical.
Fix: the identifier-resolution branch of the DeleteKey handler — the `not_found` closure and the `resolve_key_arn(...).ok_or_else(not_found)?` resolution in src/ops/delete_key.rs — must ask `store.names_an_unbound_alias(&input.key_identifier)` before declaring the identifier absent, and on a true answer return the modelled ValidationException worded as above instead of ResourceNotFoundException.
Traces: delete-key-waiting-period-bounds#task#4 (representative), delete-key-waiting-period-bounds#task#5.

--- Cause 2 of 3: GetKey through a keyless alias ---
AWS: Smithy — GetKey is `readonly`, KeyIdentifier targets the same KeyArnOrKeyAliasType, and GetKey models ResourceNotFoundException (404) and ValidationException (400). Recorded behavior: the keyless-alias case is refused with `com.amazonaws.paymentcryptography.exception#ValidationException` and the same Message template `Alias <aliasName> does not have a KeyArn assigned to it.`
Emulator: `__type` `ResourceNotFoundException`, no Message.
Why: the same as Cause 1 — GetKey is how a client inspects what an alias points at, so collapsing "unbound" into "absent" removes the only signal that the alias needs binding.
Fix: the resolution step of the GetKey handler — `store.key(&input.key_identifier).ok_or_else(|| ...ResourceNotFoundException...)` in src/ops/get_key.rs — gains the same unbound-alias branch.
Traces: keyless-alias-key-operations-refused#task#3.

--- Cause 3 of 3: StopKeyUsage through a keyless alias ---
AWS: Smithy — StopKeyUsage.KeyIdentifier is the same target; errors include ResourceNotFoundException (404) and ValidationException (400). Recorded behavior: the same ValidationException and the same Message template as Causes 1 and 2.
Emulator: `__type` `ResourceNotFoundException`, no Message.
Why: the same as Cause 1; a caller disabling a key through an alias it has not yet bound is told the alias does not exist.
Fix: the resolution step of the StopKeyUsage handler — `store.key_mut(&input.key_identifier).ok_or_else(|| ...ResourceNotFoundException...)` in src/ops/stop_key_usage.rs — gains the same unbound-alias branch. Because all three handlers need the identical branch, the right shape is one shared resolution helper on the store (next to `names_an_unbound_alias`) that returns either the key ARN, the unbound-alias refusal or the not-found refusal, with each handler lifting it into its own modelled error enum.
Traces: keyless-alias-key-operations-refused#task#4.

Related, NOT a duplicate: the open issue 20261230T040621Z-payment-cryptography-data-plane-a-request-through-an.md reports the same collapse on the DATA plane (EncryptData/GenerateMac, where AWS words it `Invalid request for operation <OperationName>`). It is a behavioral issue on the data-plane crate's `with_key`/`resolve_key` and carries no replay key for these control-plane steps, so none of the three causes above is covered by it; the control plane has its own wording and its own resolution path.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against the emulator (emulator_up=true, 88 steps, 82 passed, 6 mismatched, score 93.2%).

[mismatch] fixture delete-key-waiting-period-bounds step task#4, operation DeleteKey, service payment-cryptography (also task#5):
  expected HTTP 400 with $.__type = 'com.amazonaws.paymentcryptography.exception#ValidationException' and $.Message = 'Alias alias/sim2real-probe-pcwait-35f0003f does not have a KeyArn assigned to it.'
  got HTTP 400 with $.__type = 'ResourceNotFoundException' and $.Message missing (None)

[mismatch] fixture keyless-alias-key-operations-refused step task#3, operation GetKey:
  expected $.__type = 'com.amazonaws.paymentcryptography.exception#ValidationException', $.Message = 'Alias alias/sim2real-probe-pcloose-5c9f7f80 does not have a KeyArn assigned to it.'
  got $.__type = 'ResourceNotFoundException', $.Message missing (None)

[mismatch] fixture keyless-alias-key-operations-refused step task#4, operation StopKeyUsage:
  expected $.__type = 'com.amazonaws.paymentcryptography.exception#ValidationException', $.Message = 'Alias alias/sim2real-probe-pcloose-5c9f7f80 does not have a KeyArn assigned to it.'
  got $.__type = 'ResourceNotFoundException', $.Message missing (None)

In every quoted message the FIXED text is `Alias ` and ` does not have a KeyArn assigned to it.`; the only variable part is the alias name, echoed from the request's KeyIdentifier. The alias names `alias/sim2real-probe-pcwait-35f0003f` and `alias/sim2real-probe-pcloose-5c9f7f80` are per-run values and are not themselves a requirement. The requirement is: HTTP 400, error code ValidationException (rendered `com.amazonaws.paymentcryptography.exception#ValidationException`), and that message with the submitted alias name.

Earlier steps of both fixtures PASS — including CreateAlias/GetAlias of the keyless alias and the DeleteKeyInDays range refusals — which is what shows the defect is confined to resolving an existing-but-unbound alias in a key operation.

Code: state.rs:939-946 `resolve_key_arn` flattens the `Option<String>` binding, so `Some(None)` (alias exists, no key) is indistinguishable from `None` (nothing there); state.rs:964-969 `names_an_unbound_alias` exists for exactly this distinction and is not consulted by delete_key.rs, get_key.rs or stop_key_usage.rs.

## Steps to Reproduce
Against the emulator's payment-cryptography control-plane endpoint (awsJson1_0, X-Amz-Target: PaymentCryptographyControlPlane.<Operation>):
1. `aws payment-cryptography create-alias --alias-name alias/sim2real-keyless` with NO --key-arn -> 200 {"Alias":{"AliasName":"alias/sim2real-keyless"}} (already correct: the alias now exists and is bound to nothing).
2. `aws payment-cryptography get-alias --alias-name alias/sim2real-keyless` -> 200, no KeyArn member (already correct).
3. `aws payment-cryptography get-key --key-identifier alias/sim2real-keyless`
   Emulator: __type `ResourceNotFoundException`, no Message.
   AWS: 400, __type `com.amazonaws.paymentcryptography.exception#ValidationException`, Message `Alias alias/sim2real-keyless does not have a KeyArn assigned to it.`
4. `aws payment-cryptography stop-key-usage --key-identifier alias/sim2real-keyless` -> same expected ValidationException and message.
5. `aws payment-cryptography delete-key --key-identifier alias/sim2real-keyless` (and again with `--delete-key-in-days 7`) -> same expected ValidationException and message; today both answer ResourceNotFoundException with no Message.
6. Repeat step 3 with the alias ARN form `arn:aws:payment-cryptography:<region>:<account>:alias/sim2real-keyless` — the model admits it, and the same ValidationException is expected.
7. Control (must keep working): `aws payment-cryptography get-key --key-identifier alias/never-created` -> ResourceNotFoundException, because that name resolves to no alias and no key.
8. Control (must keep working): bind the alias (`update-alias --alias-name alias/sim2real-keyless --key-arn <arn>`) and repeat step 3 -> 200 with the key.
