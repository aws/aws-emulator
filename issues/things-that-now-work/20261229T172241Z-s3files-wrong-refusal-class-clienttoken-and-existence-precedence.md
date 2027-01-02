Issue-Source: trace-sweep-divergence
Issue-Trace: s3files-untag-resource-tag-keys-count-bounds
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: s3files-untag-resource-tag-keys-count-bounds s3files-create-access-point-posix-uid-range s3files-create-mount-session-network-origin-values
Issue-Shape-Id: com.amazonaws.s3files#S3Files
Issue-Key: s3files|UntagResource|4xx->5xx|$.errorCode
Issue-Key: s3files|UntagResource|4xx->5xx|$.message
Issue-Key: s3files|UntagResource|4xx->5xx|$headers.x-amzn-errortype
Issue-Key: s3files|UntagResource|4xx->5xx|status
Issue-Key: s3files|CreateAccessPoint|4xx->4xx|$.message
Issue-Key: s3files|CreateAccessPoint|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: s3files|CreateAccessPoint|4xx->4xx|status
Issue-Key: s3files|CreateMountSession|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: s3files|CreateMountSession|4xx->4xx|status
Issue-Related: 20261229T172241Z-s3files-validation-errors-omit-required-errorcode-and-misrender.md
Issue-Finder-Service: com.amazonaws.s3files#S3Files
Issue-Trace-Services: com.amazonaws.s3files#S3Files
Issue-Commit: 51dcd0b02877e7886f67790bd19ef9fc0ebfa8ea

# s3files: wrong refusal class — clientToken and existence precedence, plus a 501 for UntagResource without tagKeys

> _Note: this issue was identified against the code base at commit `51dcd0b02877e7886f67790bd19ef9fc0ebfa8ea`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UntagResource, CreateAccessPoint, CreateMountSession

## Description
THREE distinct net-new root causes in which the s3files emulator answers a request with the WRONG error class and HTTP status, not merely different wording: a shaped request is refused as unimplemented, and two operations run their checks in an order AWS does not use, so the caller is told about the wrong problem. Each must be closed before submitting. All three clusters are service=s3files with empty stub_path and empty owned_by (no unimplemented-operation issue covers them).

--- Cause 1 of 3: UntagResource with NO tagKeys query parameter is answered 501 NotImplemented instead of 400 ValidationException ---
AWS: Smithy: UntagResource is bound to DELETE /resource-tags/{resourceId} (success 200, @idempotent) with resourceId as an httpLabel and tagKeys (TagKeys, @length 1..50) @required and bound as httpQuery "tagKeys"; it models ValidationException (client, httpError 400), ResourceNotFoundException (404) and InternalServerException (500) — it does not model, and AWS never returns, a 501 for this route. Recorded behavior: omitting the required tagKeys parameter is a constraint violation on that member: HTTP 400, errorCode "ValidationException", message "1 validation error detected: Value null at 'tagKeys' failed to satisfy constraint: Member must not be null" — all fixed text except the member path (tagKeys).
Emulator: HTTP 501 with x-amzn-errortype "NotImplemented", no errorCode member, and the message "operation DELETE /resource-tags/<resourceId> is not implemented in this emulator". The operation IS implemented (services/service-com-amazonaws-s3files-s3files/src/ops/untag_resource.rs has a full handler, and the SAME route answers a modeled 400 when tagKeys IS supplied — see s3files-untag-resource-tag-keys-count-bounds#task#2), so the request is failing to resolve to the operation at all: route resolution evidently requires the httpQuery-bound tagKeys to be present before it will name UntagResource, and the unmatched request falls through to the framework's not-implemented answer. Hypothesis: the generated routing table keys DELETE /resource-tags/{resourceId} on the presence of the required query member.
Why: 501 is a server-side "this does not exist here" signal — it is not retried, not reported as a caller error, and is not in the operation's modeled error set, so an SDK surfaces an unmodeled failure for a request whose only problem is a missing required parameter; worse, it makes a fully implemented operation look absent and masks the required-member check for every caller that omits tagKeys.
Fix: route resolution for this service must match DELETE /resource-tags/{resourceId} on method and path alone and let the input binding/validation layer refuse the missing required httpQuery member — i.e. the generated routing table reached through services/service-com-amazonaws-s3files-s3files/src/service.rs (its `override_operation` seam, documented at lines 23-25, is where this service can claim the route) together with the required-member validation in front of ops/untag_resource.rs.
Traces: s3files-untag-resource-tag-keys-count-bounds#task#1.

--- Cause 2 of 3: CreateAccessPoint does not require clientToken and resolves the file system BEFORE validating input, so a missing clientToken answers 404 ResourceNotFoundException ---
AWS: Smithy: CreateAccessPointRequest.clientToken targets ClientToken with @idempotencyToken, @length 1..64, @pattern ^(.+)$; the operation models ValidationException (client, 400) and ResourceNotFoundException (client, 404). Recorded behavior (the model marks clientToken optional, so this is recorded behavior only): a CreateAccessPoint that omits clientToken is refused with HTTP 400, errorCode "ValidationException" and the message "ClientToken is required." — the whole sentence is fixed text, it embeds nothing from the request — and that refusal is returned BEFORE the fileSystemId is looked up, so it wins even when the named file system does not exist.
Emulator: HTTP 404 with errorCode "ResourceNotFoundException", x-amzn-errortype "ResourceNotFoundException" and the message "File system does not exist." — it accepts the absent clientToken and reports the existence failure instead. Nothing in the response mentions the missing token.
Why: the caller is told the wrong thing about its request: a client retrying a create sees "file system does not exist" and goes looking for a resource problem (or recreates the file system) when the real fault is a missing idempotency token, and a client that branches on 400-vs-404 takes the not-found path for a malformed request. Where AWS's fixed precedence is input validation first, the emulator's is existence first, so the two disagree on status, error class and message at once.
Fix: CreateAccessPoint's handler must enforce clientToken as required and emit that refusal in its input-validation stage, before the file-system lookup, in services/service-com-amazonaws-s3files-s3files/src/ops/create_access_point.rs.
Traces: s3files-create-access-point-posix-uid-range#task#5.

--- Cause 3 of 3: CreateMountSession runs its networkOrigin support check BEFORE resolving the file system, so a request against a nonexistent file system answers 400 ValidationException ---
AWS: Smithy: CreateMountSession is bound to POST /file-systems/{fileSystemId}/mount-sessions with fileSystemId as an httpLabel and networkOrigin targeting the NetworkOrigin enum [AWS_NETWORK, EXTERNAL_NETWORK] (whose doc states external-network connections are not supported); it models ResourceNotFoundException (client, 404) and ValidationException (client, 400). Recorded behavior: when the file system the path names does not exist, the refusal is HTTP 404 with errorCode "ResourceNotFoundException" and the message "File system does not exist." (entirely fixed text) EVEN WHEN networkOrigin is the unsupported EXTERNAL_NETWORK — the resource is resolved before the operation-semantic check on networkOrigin.
Emulator: HTTP 400 with errorCode "ValidationException", x-amzn-errortype "ValidationException" and the message "networkOrigin EXTERNAL_NETWORK is not supported. Connect to the file system from within the Amazon Web Services Cloud (AWS_NETWORK), and then try again." — the semantic check short-circuits the existence lookup.
Why: a client probing whether a file system exists, or handling a 404 by (re)creating it, gets a 400 that says nothing about the missing resource, and conversely a client that treats the EXTERNAL_NETWORK refusal as "this file system rejects external mounts" concludes the file system exists when it does not. The status, the error class and the message all diverge from AWS for the same request.
Fix: CreateMountSession's handler must resolve the file system named by the httpLabel and return ResourceNotFoundException before evaluating the networkOrigin support rule, in services/service-com-amazonaws-s3files-s3files/src/ops/create_mount_session.rs.
Traces: s3files-create-mount-session-network-origin-values#task#4.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator built from this checkout: 108/127 steps passed (85.0%), 19 mismatched, 13 divergence clusters; the three below are service=s3files, verdict=mismatch, stub_path empty, owned_by empty.

Cause 1 — s3files-untag-resource-tag-keys-count-bounds#task#1 (UntagResource):
  Expected: status 400, $.errorCode 'ValidationException', $.message "1 validation error detected: Value null at 'tagKeys' failed to satisfy constraint: Member must not be null"
  Actual: status 501, $.errorCode missing, $.message "operation DELETE /resource-tags/fs-5bc75773ce0c74771cb4 is not implemented in this emulator", $headers.x-amzn-errortype 'NotImplemented'
  (the fs- id in that message is a per-run value; the requirement is the 400/ValidationException and the null-member sentence.) Control: task#2 of the same fixture, the same DELETE route WITH tagKeys supplied, is served by the handler and answers a modeled 400 — so the operation is implemented and only the no-tagKeys form fails to route.

Cause 2 — s3files-create-access-point-posix-uid-range#task#5 (CreateAccessPoint):
  Expected: status 400, $.errorCode 'ValidationException', $.message 'ClientToken is required.'
  Actual: status 404, $.errorCode 'ResourceNotFoundException', $.message 'File system does not exist.', $headers.x-amzn-errortype 'ResourceNotFoundException'

Cause 3 — s3files-create-mount-session-network-origin-values#task#4 (CreateMountSession):
  Expected: status 404, $.errorCode 'ResourceNotFoundException', $.message 'File system does not exist.'
  Actual: status 400, $.errorCode 'ValidationException', $.message 'networkOrigin EXTERNAL_NETWORK is not supported. Connect to the file system from within the Amazon Web Services Cloud (AWS_NETWORK), and then try again.', $headers.x-amzn-errortype 'ValidationException'

Model consulted: smithy_query query=operation on services/service-com-amazonaws-s3files-s3files/smithy-model/com-amazonaws-s3files-s3files.json — UntagResource DELETE /resource-tags/{resourceId}, tagKeys @required httpQuery, errors [InternalServerException 500, ResourceNotFoundException 404, ValidationException 400] (no 501); CreateAccessPoint clientToken @idempotencyToken @length 1..64, errors include ValidationException 400 and ResourceNotFoundException 404; CreateMountSession POST /file-systems/{fileSystemId}/mount-sessions, networkOrigin -> NetworkOrigin enum, errors include ResourceNotFoundException 404 and ValidationException 400. Source read: services/service-com-amazonaws-s3files-s3files/src/ops/untag_resource.rs (handler present, lines 141-192) and src/service.rs (routing seams, lines 23-28).

## Steps to Reproduce
Boot the emulator from this checkout and replay the three fixtures/steps named in Issue-Trace/Issue-Step and Issue-Trace-Ids, or drive them directly:

Cause 1: create a file system and poll it to 'available', then send DELETE /resource-tags/<fileSystemId> with NO tagKeys query parameter -> observe 501 NotImplemented with the 'is not implemented in this emulator' message; expect 400 ValidationException {"errorCode":"ValidationException","message":"1 validation error detected: Value null at 'tagKeys' failed to satisfy constraint: Member must not be null"}. Control: the same DELETE with tagKeys=<one key> is served normally.

Cause 2: PUT /access-points with a body naming a fileSystemId that does not exist (well-formed fs-<hex>) and NO clientToken, plus a valid posixUser/rootDirectory -> observe 404 ResourceNotFoundException 'File system does not exist.'; expect 400 ValidationException 'ClientToken is required.'

Cause 3: POST /file-systems/<a well-formed but nonexistent fs-<hex>>/mount-sessions with networkOrigin='EXTERNAL_NETWORK' -> observe 400 ValidationException with the EXTERNAL_NETWORK-unsupported sentence; expect 404 ResourceNotFoundException 'File system does not exist.' Control: the same request against an EXISTING file system with networkOrigin='EXTERNAL_NETWORK' legitimately yields the 400 unsupported refusal.
