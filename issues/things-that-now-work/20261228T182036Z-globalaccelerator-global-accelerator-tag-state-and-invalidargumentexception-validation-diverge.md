Issue-Source: trace-sweep-divergence
Issue-Trace: globalaccelerator-accelerator-tagging
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: globalaccelerator-accelerator-tagging globalaccelerator-cross-account-attachment-lifecycle
Issue-Shape-Id: com.amazonaws.globalaccelerator#GlobalAccelerator_V20180706
Issue-Key: globalaccelerator|ListTagsForResource|2xx->2xx|$.Tags[*]
Issue-Key: globalaccelerator|ListTagsForResource|4xx->4xx|$.Message
Issue-Key: globalaccelerator|ListTagsForResource|4xx->4xx|$.__type
Issue-Key: globalaccelerator|CreateCrossAccountAttachment|4xx->2xx|$.Message
Issue-Key: globalaccelerator|CreateCrossAccountAttachment|4xx->2xx|$.__type
Issue-Key: globalaccelerator|CreateCrossAccountAttachment|4xx->2xx|status
Issue-Key: globalaccelerator|DescribeCrossAccountAttachment|4xx->4xx|$.Message
Issue-Key: globalaccelerator|DescribeCrossAccountAttachment|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.globalaccelerator#GlobalAccelerator_V20180706
Issue-Trace-Services: com.amazonaws.globalaccelerator#GlobalAccelerator_V20180706
Issue-Commit: 1eb4ed3eba6503fcbcef5cbd5c466aac5aec4429

# Global Accelerator tag state and InvalidArgumentException validation diverge

> _Note: this issue was identified against the code base at commit `1eb4ed3eba6503fcbcef5cbd5c466aac5aec4429`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListTagsForResource

## Description
Replay of the Global Accelerator wire fixtures surfaced FOUR distinct emulator defects: tag mutations are not reflected in resource state, and three request-validation paths that AWS answers with InvalidArgumentException are answered with the wrong error class or with no error at all. All four must be closed before this issue is submitted.

Cause 1 of 4 - TagResource mutations are not reflected by ListTagsForResource (fixture globalaccelerator-accelerator-tagging, step task#4).
AWS: Smithy: TagResource input {ResourceArn @required @length 1..1011, Tags @required (list of Tag{Key,Value})}, output empty; ListTagsForResource output {Tags: Tags}. TagResource adds the supplied tags to the resource (replacing the value of any key already present) and ListTagsForResource then returns the FULL current tag set of the resource, i.e. the union of tags supplied at create time and every tag added by a later TagResource, with removals applied by UntagResource. The recorded response shows the post-TagResource tag set with HTTP 200.
Emulator: ListTagsForResource answers 200 but returns only the tag set the accelerator was created with; the tags added by the preceding TagResource call in the same fixture are absent. Replay detail: "$.Tags[0]: missing (expected {'Key': 'owner', 'Value': 'sim2real-probe'}, got {'Key': 'sim2real', 'Value': 'probe-accelerator-tagging'})" and "$.Tags[1]: missing (expected {'Key': 'phase', 'Value': 'task'}, got None)". (The literal keys/values are this recording's fill-in; the requirement is that whatever keys TagResource was called with appear, with those values, alongside the pre-existing ones.)
Why: a client that tags a resource and then reads its tags back - the standard tag-then-verify and cost-allocation/ownership-lookup flow, and the basis of tag-based access control and tag-filtered listings - sees its write silently lost. TagResource returned success, so the client has no way to detect the loss; downstream logic keyed on the tag behaves as if the resource were untagged.
Fix: the accelerator/resource tag state and the TagResource handler - TagResource must merge the requested tags into the stored resource's tag map (upsert by Key) rather than discarding them, and ListTagsForResource must read that same stored map.
Traces: globalaccelerator-accelerator-tagging#task#4.

Cause 2 of 4 - ListTagsForResource on a malformed resource ARN returns AcceleratorNotFoundException instead of InvalidArgumentException (fixture globalaccelerator-accelerator-tagging, step task#11).
AWS: Smithy: ListTagsForResource.ResourceArn @required @length 1..1011; modeled errors include InvalidArgumentException (client, 400) and AcceleratorNotFoundException (client). AWS distinguishes a syntactically UNPARSEABLE resource ARN from a well-formed ARN naming a resource that does not exist: an ARN it cannot resolve to a resource type is rejected as InvalidArgumentException with HTTP 400 and the message "Unable to identify resource: <resourceArn>" - fixed text "Unable to identify resource: " followed by the caller-supplied ResourceArn verbatim. The recorded response is status 400, __type InvalidArgumentException with exactly that message.
Emulator: status 400, but "$.__type: value_mismatch (expected 'InvalidArgumentException', got 'AcceleratorNotFoundException')" and "$.Message: value_mismatch (expected 'Unable to identify resource: <arn>', got 'Accelerator <arn> not found.')" - i.e. it assumes every unresolvable ARN is a missing accelerator and emits the not-found message template "Accelerator <arn> not found." instead.
Why: clients branch on __type, not on the message. Code that retries or provisions on AcceleratorNotFoundException will loop or create resources in response to what is actually an unfixable malformed-input bug, and code that surfaces InvalidArgumentException as a 4xx caller error never fires. The emulator also mislabels the error class for any resource type other than accelerator (listener, endpoint group, attachment).
Fix: the ListTagsForResource handler's ARN resolution/validation step - parse the ResourceArn first and emit InvalidArgumentException "Unable to identify resource: <resourceArn>" when it does not parse to a known Global Accelerator resource type, reserving the *NotFoundException family for well-formed ARNs whose resource is absent.
Traces: globalaccelerator-accelerator-tagging#task#11.

Cause 3 of 4 - CreateCrossAccountAttachment accepts a Principal belonging to the attachment owner's own account (fixture globalaccelerator-cross-account-attachment-lifecycle, step task#1).
AWS: Smithy: CreateCrossAccountAttachment input {Name @required, Principals, Resources, IdempotencyToken @required, Tags}; modeled error InvalidArgumentException (client, 400). A cross-account attachment grants OTHER accounts access to the owner's resources, so the Principals list may not contain the attachment owner's own account id; such a request is rejected with HTTP 400 InvalidArgumentException and the message "Principal list must include only principals from other accounts, not the attachment owner's account. The following principal is from the attachment owner's account: <principal>" - everything up to and including "account: " is fixed text, and the trailing value is the offending principal taken from the request (in the recording, the caller's own account id). The recorded response is status 400 with that __type and message.
Emulator: status 200 with a successfully created attachment - "status: expected 400, got 200", "$.__type: missing (expected 'InvalidArgumentException', got None)", "$.Message: missing". No principal validation is performed at all.
Why: the invalid attachment is persisted, so a client's subsequent Describe/List calls disagree with AWS about what exists, and a caller testing its own error handling for self-principal rejection never receives the error. A caller relying on the emulator to validate sharing configuration ships a configuration real AWS refuses.
Fix: CreateCrossAccountAttachment input validation in its handler - before persisting, reject any entry of Principals equal to the attachment owner's account id with InvalidArgumentException and the message above (the same check belongs on UpdateCrossAccountAttachment's AddPrincipals).
Traces: globalaccelerator-cross-account-attachment-lifecycle#task#1.

Cause 4 of 4 - DescribeCrossAccountAttachment on an unresolvable attachment ARN returns AttachmentNotFoundException instead of InvalidArgumentException (fixture globalaccelerator-cross-account-attachment-lifecycle, step task#6).
AWS: Smithy: DescribeCrossAccountAttachment.AttachmentArn @required @length 0..255; modeled errors AttachmentNotFoundException and InvalidArgumentException (client, 400). AWS rejects an attachment ARN it cannot validate with HTTP 400 InvalidArgumentException and the message "Invalid Attachment Arn <attachmentArn>" - fixed text "Invalid Attachment Arn " followed by the AttachmentArn verbatim from the request. The recorded response is status 400 with that __type and message.
Emulator: status 400, but "$.__type: value_mismatch (expected 'InvalidArgumentException', got 'AttachmentNotFoundException')" and "$.Message: value_mismatch (expected 'Invalid Attachment Arn <arn>', got 'Attachment <arn> not found')" - it falls through to a generic not-found path with the template "Attachment <arn> not found".
Why: as in cause 2, clients dispatch on __type. An SDK caller catching InvalidArgumentException to report a bad caller-supplied ARN gets an unhandled AttachmentNotFoundException instead, and retry/backfill logic written for not-found retries forever on input that can never resolve. The two messages also differ in fixed text, so log/message assertions diverge.
Why these are bundled: all four are Global Accelerator fidelity defects on the same emulator service; causes 2, 3 and 4 are the same root shape - missing or misclassified InvalidArgumentException validation - and cause 1 is the tag-state write loss found in the same sweep.
Fix: the DescribeCrossAccountAttachment handler's ARN validation step - validate the AttachmentArn shape before lookup and emit InvalidArgumentException "Invalid Attachment Arn <attachmentArn>" for an ARN that does not validate as an attachment ARN.
Traces: globalaccelerator-cross-account-attachment-lifecycle#task#6.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator_up=true, 96 steps, 79 passed, score 82.3%) produced 4 divergence clusters, all service=globalaccelerator, none carrying stub_path or owned_by.

1) globalaccelerator-accelerator-tagging#task#4 - ListTagsForResource, verdict=mismatch, expected_status 200, actual_status 200.
   Expected Tags: [{'Key': 'owner', 'Value': 'sim2real-probe'}, {'Key': 'phase', 'Value': 'task'}]
   Actual Tags:   [{'Key': 'sim2real', 'Value': 'probe-accelerator-tagging'}] (the create-time tag only)
   detail: "$.Tags[0]: missing (expected {'Key': 'owner', 'Value': 'sim2real-probe'}, got {'Key': 'sim2real', 'Value': 'probe-accelerator-tagging'})" / "$.Tags[1]: missing (expected {'Key': 'phase', 'Value': 'task'}, got None)"
   => tags written by the preceding TagResource are absent from state.

2) globalaccelerator-accelerator-tagging#task#11 - ListTagsForResource, verdict=mismatch, expected_status 400, actual_status 400.
   Expected: __type 'InvalidArgumentException', Message 'Unable to identify resource: arn:aws:globalaccelerator::not-an-arn'
   Actual:   __type 'AcceleratorNotFoundException', Message 'Accelerator arn:aws:globalaccelerator::not-an-arn not found.'

3) globalaccelerator-cross-account-attachment-lifecycle#task#1 - CreateCrossAccountAttachment, verdict=mismatch, expected_status 400, actual_status 200.
   Expected: status 400, __type 'InvalidArgumentException', Message "Principal list must include only principals from other accounts, not the attachment owner's account. The following principal is from the attachment owner's account: 000000000000"
   Actual:   status 200, no __type, no Message (attachment created).

4) globalaccelerator-cross-account-attachment-lifecycle#task#6 - DescribeCrossAccountAttachment, verdict=mismatch, expected_status 400, actual_status 400.
   Expected: __type 'InvalidArgumentException', Message 'Invalid Attachment Arn arn:aws:globalaccelerator::000000000000:attachment/sim2real-probe-ga-missing-99cc1128'
   Actual:   __type 'AttachmentNotFoundException', Message 'Attachment arn:aws:globalaccelerator::000000000000:attachment/sim2real-probe-ga-missing-99cc1128 not found'

Model grounding (services/service-com-amazonaws-globalaccelerator-globalaccelerator-v20180706/smithy-model/com-amazonaws-globalaccelerator-globalaccelerator-v20180706.json): ListTagsForResource errors include InvalidArgumentException (client/400) and AcceleratorNotFoundException; DescribeCrossAccountAttachment errors include InvalidArgumentException (client/400) and AttachmentNotFoundException; CreateCrossAccountAttachment errors include InvalidArgumentException (client/400); TagResource input Tags is @required and ListTagsForResource output is the resource's Tags list. ARNs, account ids and attachment names above are this recording's values; the requirements are the status, the __type and the message's fixed text with request/state-derived variable parts.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay trace set simparity-wire-aws-v1 (replay_wire_corpus) and inspect the globalaccelerator clusters.

Per cause:
Cause 1: replay fixture globalaccelerator-accelerator-tagging to step task#4 - CreateAccelerator with a tag, TagResource the accelerator ARN with additional tags (e.g. owner/phase), then ListTagsForResource on that ARN. Expect the union of create-time and TagResource tags; the emulator returns only the create-time tag.
Cause 2: fixture globalaccelerator-accelerator-tagging step task#11 - call ListTagsForResource with a malformed ResourceArn (e.g. arn:aws:globalaccelerator::not-an-arn). Expect 400 InvalidArgumentException "Unable to identify resource: <arn>"; the emulator returns 400 AcceleratorNotFoundException "Accelerator <arn> not found.".
Cause 3: fixture globalaccelerator-cross-account-attachment-lifecycle step task#1 - call CreateCrossAccountAttachment with Name, IdempotencyToken and Principals containing the CALLER's own account id. Expect 400 InvalidArgumentException with the owner's-account principal message; the emulator returns 200 and creates the attachment.
Cause 4: fixture globalaccelerator-cross-account-attachment-lifecycle step task#6 - call DescribeCrossAccountAttachment with an attachment ARN that does not resolve. Expect 400 InvalidArgumentException "Invalid Attachment Arn <arn>"; the emulator returns 400 AttachmentNotFoundException "Attachment <arn> not found".
