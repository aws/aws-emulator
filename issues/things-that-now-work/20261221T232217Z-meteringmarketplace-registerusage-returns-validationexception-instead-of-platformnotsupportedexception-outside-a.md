Issue-Source: trace-sweep-divergence
Issue-Trace: meteringmarketplace-register-usage-outside-container-rejected
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: meteringmarketplace-register-usage-outside-container-rejected
Issue-Shape-Id: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Key: meteringmarketplace|RegisterUsage|4xx->4xx|$.__type
Issue-Key: meteringmarketplace|RegisterUsage|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Trace-Services: com.amazonaws.marketplacemetering#AWSMPMeteringService
Issue-Commit: 7c7b524d46f7f905e75570c238221b0ac1e62f76

# RegisterUsage returns ValidationException instead of PlatformNotSupportedException outside a container platform

> _Note: this issue was identified against the code base at commit `7c7b524d46f7f905e75570c238221b0ac1e62f76`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterUsage

## Description
Cause 1 of 1: RegisterUsage, called from a caller that is not an Amazon ECS task / Amazon EKS pod / Fargate task, is rejected by the emulator with the wrong error type and message, and is rejected by a ProductCode length check the model does not impose.

AWS: RegisterUsage is only usable from a supported container platform. Smithy: AWSMPMeteringService#RegisterUsage binds the modeled error PlatformNotSupportedException (errorKind client, httpError 400), documented as "Amazon Web Services Marketplace does not support metering usage from the underlying platform. Currently, Amazon ECS, Amazon EKS, and Fargate are supported." So a call made from outside such a platform must fail with HTTP 400 and the awsJson error type PlatformNotSupportedException. The recorded response carries the message "This operation can only be called from within an ECS task or an EKS pod" - that whole string is FIXED text for this error class (it has no variable parts substituted from the request or from emulator state). Note also that Smithy: RegisterUsage.ProductCode is @required with @length(min:0, max:255) and @pattern ^[-a-zA-Z0-9/=:_.@]*$ - both admit the empty string - so the emulator must NOT reject ProductCode purely for being zero-length; the platform check is what rejects this request.

Emulator: replies HTTP 400 but with $.__type = "ValidationException" and $.message = "Value '' at 'productCode' failed to satisfy constraint: Member must have length greater than or equal to 1" - i.e. it applies a min-length-1 constraint to ProductCode that the model does not declare, and never reaches (or does not model) the platform-support check, so PlatformNotSupportedException is never produced.

Why: a client that branches on the modeled PlatformNotSupportedException (the documented way for a seller's container entrypoint to detect that it is not running on a metering-capable platform) never sees it; the SDK surfaces an unmodeled ValidationException instead, so the error is uncatchable by type and the retry/abort logic built around it is dead. Independently, the bogus min-length-1 rule on ProductCode makes any otherwise legal request with a zero-length ProductCode fail validation on the emulator where AWS would accept it into the platform/entitlement checks.

Fix: the RegisterUsage handler and its input validation in the meteringmarketplace service crate - drop the unmodeled min-length-1 constraint on ProductCode (the model's @length min is 0) and add the platform-support gate that raises the modeled PlatformNotSupportedException, serialized as the awsJson error type PlatformNotSupportedException with HTTP 400 and the fixed message text above.

Traces: fixture meteringmarketplace-register-usage-outside-container-rejected, step task#3 (cluster of 1).

## Evidence
Step meteringmarketplace-register-usage-outside-container-rejected#task#3, verdict=mismatch, expected_status=400, actual_status=400.
Expected (recorded AWS response body):
  $.__type  = "PlatformNotSupportedException"
  $.message = "This operation can only be called from within an ECS task or an EKS pod"
Actual (emulator response body):
  $.__type  = "ValidationException"
  $.message = "Value '' at 'productCode' failed to satisfy constraint: Member must have length greater than or equal to 1"
Model evidence: RegisterUsage errors include PlatformNotSupportedException (client, httpError 400); RegisterUsageRequest.ProductCode @required, @length(min 0, max 255), @pattern ^[-a-zA-Z0-9/=:_.@]*$.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Replay fixture meteringmarketplace-register-usage-outside-container-rejected, step task#3: POST an AWSMPMeteringService.RegisterUsage awsJson1_1 request from a caller that is not an ECS task / EKS pod / Fargate task.
3. Observe the 400 body carries __type "ValidationException" with the productCode min-length message instead of __type "PlatformNotSupportedException" with message "This operation can only be called from within an ECS task or an EKS pod".
