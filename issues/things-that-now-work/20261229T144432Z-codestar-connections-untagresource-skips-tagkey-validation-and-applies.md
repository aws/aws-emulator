Issue-Source: trace-sweep-divergence
Issue-Trace: codestar-connections-untag-resource-tag-key-line-break
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codestar-connections-untag-resource-tag-key-line-break
Issue-Shape-Id: com.amazonaws.codestarconnections#CodeStar_connections_20191201
Issue-Key: codestar-connections|UntagResource|4xx->2xx|$
Issue-Key: codestar-connections|UntagResource|4xx->2xx|status
Issue-Key: codestar-connections|ListTagsForResource|2xx->2xx|$.Tags[Key="retire-me"]
Issue-Finder-Service: com.amazonaws.codestarconnections#CodeStar_connections_20191201
Issue-Trace-Services: com.amazonaws.codestarconnections#CodeStar_connections_20191201
Issue-Commit: 802a735f9ea5356795610566be8cc80e3c5cc5c4

# codestar-connections UntagResource skips TagKey validation and applies the batch anyway

> _Note: this issue was identified against the code base at commit `802a735f9ea5356795610566be8cc80e3c5cc5c4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UntagResource

## Description
UntagResource does not validate the members of TagKeys, so a request carrying a tag key that violates the TagKey constraints is accepted with HTTP 200 instead of being refused, and - because the request is executed rather than rejected - the valid keys travelling in the same batch are deleted from the resource. This bundle has TWO causes: the missing refusal and the state mutation it leaves behind; both must be fixed.

Cause 1 of 2 - UntagResource accepts a TagKeys member that violates the TagKey constraints (fixture codestar-connections-untag-resource-tag-key-line-break, step task#2).
AWS: TagKeys members are validated before the untag is applied. Smithy: UntagResource.TagKeys is required, targets TagKeyList @length 0..200 whose member targets TagKey @length 1..128, pattern '.*'; that pattern does not match a line break, so a key containing a newline is invalid. A violating member is refused with HTTP 400 and the Coral envelope __type com.amazon.coral.validate#ValidationException, message "1 validation error detected: Value '[<tagKeys, comma separated>]' at 'tagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: .*]". Fixed text: the whole template including the bracketed clause list, which enumerates the member's modeled length-max, length-min and pattern constraints in that order. Variable parts: the submitted key list rendered '[k1, k2]' and the member name 'tagKeys'.
Emulator: HTTP 200 with an EMPTY body - no validation is performed on the list's members at all, so the request succeeds.
Why: a client gets a success for a request AWS rejects, so a typo or an unsanitised key (one carrying an embedded newline) silently reaches the tag store instead of surfacing as a ValidationException; nothing in the client's error path is exercised, and the untag is applied with keys AWS would never have accepted.
Fix: UntagResource's input validation in the codestar-connections crate - validate each TagKeys member against TagKey's @length and pattern (and emit the whole-list Coral ValidationException above) BEFORE the handler touches state.
Traces: codestar-connections-untag-resource-tag-key-line-break#task#2.

Cause 2 of 2 - the rejected batch is applied, removing the valid keys (fixture codestar-connections-untag-resource-tag-key-line-break, step task#3).
AWS: because the request above is refused in full, UntagResource is atomic with respect to that batch - no key in it is removed, so a following ListTagsForResource on the same ResourceArn still reports every tag that existed before the call, including the valid key that shared the batch with the invalid one. Smithy: ListTagsForResource returns Tags (TagList, @length 0..200) of Key/Value pairs; its only modeled error is ResourceNotFoundException 404.
Emulator: having answered 200, it has already deleted the valid key, so the subsequent ListTagsForResource omits it - the Tags list no longer contains the entry whose Key was the valid member of the rejected batch.
Why: this is lost data, not just a wrong message. A client whose UntagResource request AWS would have rejected finds tags irreversibly removed from the resource, and any state the client reconstructs from ListTagsForResource diverges from what the same call sequence produces on AWS.
Fix: the UntagResource handler in the codestar-connections crate - the tag-store mutation must happen only after the whole TagKeys list validates, so a rejected batch leaves the resource's tags untouched. Fixing cause 1 ahead of the mutation should make this step pass, but it must be confirmed by replaying task#3.
Traces: codestar-connections-untag-resource-tag-key-line-break#task#3.

No open issue covers these steps: the existing codestar-connections issues cover error wording on DeleteHost/GetRepositoryLink/CreateRepositoryLink, two unimplemented-operation stubs (CreateSyncConfiguration, UpdateRepositoryLink) and the split codeconnections/codestar-connections connection store - none touches UntagResource validation or tag state.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, 144 steps, 131 passed, 13 mismatched, score 91.0%.

Cause 1 - codestar-connections-untag-resource-tag-key-line-break#task#2, UntagResource, expected 400 / actual 200:
  status: expected 400, got 200
  $: empty_body - expected body {'__type': 'com.amazon.coral.validate#ValidationException', 'message': "1 validation error detected: Value '[retire-me, line\nbreak]' at 'tagKeys' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: .*]"}, got {}.
  The submitted keys were the valid 'retire-me' and an invalid key containing a line break; those strings are the recording's values filling the template's '[...]' list.

Cause 2 - codestar-connections-untag-resource-tag-key-line-break#task#3, ListTagsForResource, expected 200 / actual 200:
  $.Tags[Key="retire-me"]: missing - expected {'Key': 'retire-me', 'Value': 'alpha'}, got None. The valid key that shared the rejected batch was deleted by the 200 the emulator returned at task#2.

Model references used (smithy_query on services/service-com-amazonaws-codestarconnections-codestar-connections-20191201/smithy-model/com-amazonaws-codestarconnections-codestar-connections-20191201.json): UntagResource (ResourceArn required @length 1..1011; TagKeys required -> TagKeyList @length 0..200, errors ResourceNotFoundException 404); shape TagKey (string, @length 1..128, pattern '.*'); ListTagsForResource (output Tags -> TagList @length 0..200).

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay fixture codestar-connections-untag-resource-tag-key-line-break. Its setup tags a connection with the key 'retire-me'.
3. Cause 1: at task#2, call UntagResource on that ResourceArn with TagKeys containing both the valid key and a key whose value contains a line break (so it fails TagKey's '.*' pattern). Assert HTTP 400 with __type com.amazon.coral.validate#ValidationException and the message template naming 'tagKeys' and the TagKey length-max/length-min/pattern clause list - not a 200 with an empty body.
4. Cause 2: at task#3, call ListTagsForResource on the same ResourceArn and assert the valid key that shared the rejected batch is STILL present with its original value, i.e. the rejected UntagResource mutated nothing.
5. Both steps must pass; the key names and values in the message are filled from the request and the emulator's tag state.
