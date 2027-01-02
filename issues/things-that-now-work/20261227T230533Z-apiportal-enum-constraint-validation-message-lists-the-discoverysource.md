Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apiportal.discovery-calls-refused-without-a-configuration
Issue-Shape-Id: com.amazonaws.apiportal#APIPortalControlService
Issue-Key: apiportal.discovery-calls-refused-without-a-configuration|_expect#21|AssertionError|assert got == want, f"{what} answered {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.apiportal#APIPortalControlService
Issue-Trace-Services: com.amazonaws.apiportal#APIPortalControlService
Issue-Commit: d1e4c401783d9288244e2eca6857788d5639c180

# apiportal enum-constraint validation message lists the DiscoverySource value set in the wrong order

> _Note: this issue was identified against the code base at commit `d1e4c401783d9288244e2eca6857788d5639c180`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutDiscoveryConfiguration

## Description
Cause 1 of 1: the BadRequestException message the emulator raises for an unmodelled `discoverySources` member renders the allowed enum value set in a different order than AWS does, so the error message text diverges even though the status and error code match. Failing check: apiportal.discovery-calls-refused-without-a-configuration.

AWS: PutDiscoveryConfiguration takes `discoverySources` (Smithy: NonEmptyDiscoverySourceList, @length min 1, member target com.amazonaws.apiportal#DiscoverySource, an enum whose declared values are API_GATEWAY, ELB, CLOUDFRONT) and models BadRequestException (HTTP 400). Recorded behavior only for the message: AWS refuses a put carrying an unmodelled source with HTTP 400 / BadRequestException and the standard constraint-violation message
  "1 validation error detected: Value '[<bad values>]' at 'discoverySources' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [CLOUDFRONT, ELB, API_GATEWAY]]"
Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [", "]]". Variable parts: the rejected value list (taken verbatim from the request) and the member path (`discoverySources`). The enum value set itself is NOT variable per request — AWS always renders it in the order CLOUDFRONT, ELB, API_GATEWAY, which is the REVERSE of the model's declaration order; the emulator must not derive this ordering from the model's declaration order.

Emulator: for the same request the emulator answers HTTP 400 / BadRequestException with
  "1 validation error detected: Value '[NOT_A_SOURCE]' at 'discoverySources' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [API_GATEWAY, ELB, CLOUDFRONT]]"
i.e. the enum value set is emitted in model-declaration order (API_GATEWAY, ELB, CLOUDFRONT) instead of AWS's order (CLOUDFRONT, ELB, API_GATEWAY). Everything else in the refusal — status, code, the fixed prefix/suffix and the echoed bad value — matches. The rest of the check (the 404 ResourceNotFoundException default-state reads for get/delete/start/stop discovery, the port-65536 range violation, the not-found inventory item message, and the read after the refused put showing no configuration was created) passes, so this is the sole divergence.

Why: a client that matches on or displays the refusal message sees a different allowed-value list ordering than real AWS, so message assertions, golden-output comparisons and any parsing of the enum value set out of the message disagree between the emulator and AWS. Callers cannot rely on the refusal text being byte-identical to AWS's, which is the entire point of an emulated refusal.

Fix: the shared input-constraint validation / error-message rendering that produces the `Member must satisfy enum value set: [...]` text for this service's enum members (reached on the centralized deserialize → validate path before PutDiscoveryConfiguration::handle, which never runs for this request). The value-set ordering used in that message must be AWS's, not the Smithy enum declaration order. Also confirm the ordering is deterministic and not an artefact of iterating an unordered collection.

Traces: apiportal.discovery-calls-refused-without-a-configuration (mismatch at check line 96, `_expect("a put with an unknown source", got, want)`).

## Evidence
Expected (recorded AWS): (400, 'BadRequestException', "1 validation error detected: Value '[NOT_A_SOURCE]' at 'discoverySources' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [CLOUDFRONT, ELB, API_GATEWAY]]")

Actual (emulator): (400, 'BadRequestException', "1 validation error detected: Value '[NOT_A_SOURCE]' at 'discoverySources' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [API_GATEWAY, ELB, CLOUDFRONT]]")

Delta: the bracketed enum value set only — emulator uses model declaration order, AWS uses CLOUDFRONT, ELB, API_GATEWAY. Status (400) and error code (BadRequestException) agree. Smithy reference: com.amazonaws.apiportal#DiscoverySource values = [API_GATEWAY, ELB, CLOUDFRONT]; PutDiscoveryConfiguration errors include BadRequestException (httpError 400); input member discoverySources -> NonEmptyDiscoverySourceList (@length min 1).

## Steps to Reproduce
1. Boot the emulator and point a botocore `apiportal` client at it (no discovery configuration exists for the account — the default state).
2. Call put_discovery_configuration(discoverySources=["NOT_A_SOURCE"]).
3. Catch the ClientError and read ResponseMetadata.HTTPStatusCode, Error.Code and Error.Message.
4. Observe the message renders the enum value set as [API_GATEWAY, ELB, CLOUDFRONT]; AWS renders it as [CLOUDFRONT, ELB, API_GATEWAY].
5. Equivalent: re-replay behavioral check apiportal.discovery-calls-refused-without-a-configuration.
