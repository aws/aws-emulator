Issue-Source: trace-sweep-divergence
Issue-Trace: cloudtrail-put-resource-policy-length-edges
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudtrail-put-resource-policy-length-edges
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail|PutResourcePolicy|4xx->4xx|$.Message
Issue-Key: cloudtrail|PutResourcePolicy|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: 08bd3cd7bf18abb4aa3f1ef83202fa0514528300

# cloudtrail PutResourcePolicy refuses on the ResourcePolicy length constraint where AWS refuses the unresolvable resourceArn

> _Note: this issue was identified against the code base at commit `08bd3cd7bf18abb4aa3f1ef83202fa0514528300`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutResourcePolicy

## Description
One net-new root cause: PutResourcePolicy's refusal decision is taken on the wrong input, so the caller is told the wrong thing is wrong.

Cause 1 of 1: PutResourcePolicy applies the modelled ResourcePolicy @length constraint and never resolves the resourceArn, so a request naming a channel that cannot be resolved is refused as a policy-length ValidationException instead of as an invalid resource ARN.
AWS: Smithy: PutResourcePolicy.ResourceArn is required, targets ResourceArn (@length min 3 max 256, @pattern ^[a-zA-Z0-9._/\-:]+$); PutResourcePolicy.ResourcePolicy is required, targets ResourcePolicy (@length min 1 max 8192); the operation models ResourceARNNotValidException (client, HTTP 400, awsQueryError code ResourceARNNotValid), documented as "thrown when the provided resource does not exist, or the ARN format of the resource is not valid" and illustrated with the channel ARN form arn:aws:cloudtrail:<region>:<account>:channel/<id>. On this path AWS answers HTTP 400 with __type 'ResourceARNNotValidException' and Message "The ARN <resourceArn> is invalid." — the fixed text is "The ARN " + " is invalid.", and the only variable part is the resourceArn value taken verbatim from the request. The recorded response shows that this resource-ARN resolution happens BEFORE the ResourcePolicy length constraint is reported: the same request carries a resourcePolicy longer than the modelled 8192-character maximum and AWS still answers the ARN refusal, never mentioning resourcePolicy.
Emulator: HTTP 400 with __type 'ValidationException' and "1 validation error detected: Value '<policy document>' at 'resourcePolicy' failed to satisfy constraint: Member must have length less than or equal to 8192" — it reports the modelled policy-length constraint and never evaluates the resourceArn at all. (The interpolation of the rejected value into that text is a separate, already-open fault, covered by 20261217T074451Z-cloudtrail-validationexception-text-diverges-from-aws-the-rejected.md; this cause is that the wrong check fires at all.)
Why: a client branching on the error type takes the wrong branch — ResourceARNNotValidException means "the resource you named does not exist or its ARN is malformed" (create the channel / fix the ARN), while ValidationException on resourcePolicy means "shorten the policy document". A caller that trims its policy to 8192 characters and retries still fails, now with a different error, because the real defect — the unresolvable channel ARN — was never reported. The modelled ResourceARNNotValidException is therefore unreachable on this path.
Fix: PutResourcePolicy's handler — resolve and validate ResourceArn against state before applying/reporting the ResourcePolicy length constraint, and emit the modelled ResourceARNNotValidException for an ARN that names no resource or whose format is not valid.
Traces: cloudtrail-put-resource-policy-length-edges#task#3.

The neighbouring open issues 20261217T074451Z-cloudtrail-answers-the-wrong-refusal-or-none-at.md and 20261215T175507Z-cloudtrail-answers-the-recorded-wire-body-wrongly-on.md describe the same family of refusal-decision faults on other CloudTrail operations; neither carries this fixture's replay key and neither covers PutResourcePolicy.

## Evidence
Cause 1 (cloudtrail-put-resource-policy-length-edges#task#3, 1 step; expected status 400, actual status 400):
  expected $.__type = 'ResourceARNNotValidException', actual $.__type = 'ValidationException'
  expected $.Message = 'The ARN arn:aws:cloudtrail:us-west-2:000000000000:channel/sim2real-probe-ct-ch-c10cc559 is invalid.'
  actual   $.Message = '1 validation error detected: Value \'{"Version":"2012-10-17","Statement":[{"Sid":"SSSS..." [8193 bytes]\' at \'resourcePolicy\' failed to satisfy constraint: Member must have length less than or equal to 8192'
In the expected message, "The ARN " and " is invalid." are fixed text and the ARN between them is the request's resourceArn (the region, account id and channel id shown are this recording's values, not part of the requirement).

## Steps to Reproduce
Replay the simparity-wire-aws-v1 fixtures against the emulator; the divergence is fixture cloudtrail-put-resource-policy-length-edges, step task#3.
Directly: call PutResourcePolicy with ResourceArn set to a syntactically well-formed CloudTrail channel ARN that names no existing channel, and ResourcePolicy set to a policy document longer than 8192 characters. AWS answers 400 ResourceARNNotValidException / "The ARN <resourceArn> is invalid."; the emulator answers 400 ValidationException reporting the resourcePolicy length constraint.
