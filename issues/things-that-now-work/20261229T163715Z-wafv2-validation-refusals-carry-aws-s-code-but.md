Issue-Source: trace-sweep-divergence
Issue-Trace: create-web-acl-application-attribute-value-length
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-web-acl-application-attribute-value-length wafv2-web-acl-body-size-inspection-limit-enum wafv2-web-acl-data-protection-action-enum wafv2-web-acl-data-protection-field-key-length-bounds wafv2-web-acl-data-protection-field-key-whitespace-only wafv2-web-acl-data-protection-field-type-enum wafv2-web-acl-data-protections-count-bound check-capacity-size-constraint-pre-parse-type wafv2-web-acl-block-custom-response-header-name-pattern wafv2-web-acl-block-custom-response-header-value-line-break create-web-acl-challenge-sdk-injection-entry-count
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2|CreateWebACL|4xx->4xx|$.message
Issue-Key: wafv2|CheckCapacity|4xx->4xx|$.message
Issue-Key: wafv2|UpdateWebACL|4xx->4xx|$.Message
Issue-Related: 20261229T163715Z-wafv2-accepts-header-and-regex-values-containing-line.md
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 843c57376d7c5641864bac5ddb5a86eb3e6e104a

# wafv2 validation refusals carry AWS's code but not AWS's message text

> _Note: this issue was identified against the code base at commit `843c57376d7c5641864bac5ddb5a86eb3e6e104a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateWebACL

## Description
4 net-new causes. In each one the emulator refuses with the right HTTP status and the right error code, but the message it writes is not the sentence AWS writes for that error class. An error message is part of the wire contract, so each of these is its own text defect and a fixer must close all four before submitting.

Cause 1 of 4: a list-element length violation under ApplicationConfig is reported at the ELEMENT path with a single constraint, where AWS reports it at the LIST path with the element's constraints as a bracketed pair (CreateWebACL).
AWS: Smithy: ApplicationConfig.Attributes -> ApplicationAttribute.Values targets AttributeValues, @length min 1 max 50, whose member AttributeValue carries @length min 1 max 64. AWS reports the violation against the list member: HTTP 400, __type ValidationException, message "1 validation error detected: Value '<list rendered>' at 'applicationConfig.attributes.<i>.member.values' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 64, Member must have length greater than or equal to 1]". Fixed text: the "1 validation error detected: Value '" lead, the "' at '", "' failed to satisfy constraint: Member must satisfy constraint: [" joiner, and the bracketed pair "Member must have length less than or equal to 64, Member must have length greater than or equal to 1" in that order (both element bounds are always listed, whichever one was broken). Variable parts from the request: the whole Values list rendered as a bracketed comma-joined list (an empty string renders as '[]', a 65-character value renders as '[vvv...]') and the 1-based attribute index in the path.
Emulator: HTTP 400 with the correct __type ValidationException, but the message "1 validation error detected: Value '' at 'applicationConfig.attributes.1.member.values.1.member' failed to satisfy constraint: Member must have length greater than or equal to 1" — it descends to the element path '...values.1.member', echoes the element rather than the list, and names only the one bound it checked.
Why: a client or test that asserts WAF's message (or parses the path out of it to point the user at the offending member) sees a member path AWS never emits for this class and a constraint clause missing the paired bound; SDK-level message assertions and log scrapers do not match.
Fix: the ValidationException message builder for list members in the CreateWebACL request validator — report element length violations at the list member's path with both element bounds in AWS's bracketed form.
Traces: create-web-acl-application-attribute-value-length#task#1 (cluster of 10 steps, incl. wafv2-web-acl-data-protection-field-key-length-bounds#task#1, wafv2-web-acl-data-protection-action-enum#task#1, wafv2-web-acl-body-size-inspection-limit-enum#task#1).

Cause 2 of 4: the same list-vs-element message defect on UpdateWebACL.
AWS: same members and same message template as cause 1, rooted at the UpdateWebACL request: "1 validation error detected: Value '[<values>]' at 'applicationConfig.attributes.<i>.member.values' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 64, Member must have length greater than or equal to 1]".
Emulator: again descends to '...values.1.member' and emits only "Member must have length less than or equal to 64" for an over-long element.
Why: same as cause 1, on the update path — a client fixing its payload from the emulator's message is told the wrong member and only half the constraint.
Fix: same message builder, reached from the UpdateWebACL handler.
Traces: create-web-acl-application-attribute-value-length#task#3 (cluster of 6 steps, incl. wafv2-web-acl-data-protection-field-key-whitespace-only#task#2, wafv2-web-acl-data-protection-field-type-enum#task#2).

Cause 3 of 4: the enum-value-set clause lists the allowed values in the model's declaration order, not in AWS's order.
AWS: Smithy: SizeConstraintStatement.PreParseTextTransformations members target PreParseTextTransformationType, whose values are NONE, URL_DECODE, URL_DECODE_UNI, COMBINE_DUPLICATE_QUERY_ARGS_BY_COMMA, REPLACE_SEMICOLONS_WITH_AMPERSANDS. Recorded behavior only for the ORDER: AWS refuses an out-of-set value (e.g. a TextTransformationType token such as LOWERCASE, which is not in the pre-parse subset) with HTTP 400, __type ValidationException and "1 validation error detected: Value '<value>' at '<path>' failed to satisfy constraint: Member must satisfy enum value set: [COMBINE_DUPLICATE_QUERY_ARGS_BY_COMMA, REPLACE_SEMICOLONS_WITH_AMPERSANDS, URL_DECODE_UNI, NONE, URL_DECODE]". Fixed text: the lead, the "' failed to satisfy constraint: Member must satisfy enum value set: [" joiner and the bracketed value set in exactly that order; variable parts: the rejected value and the member path with 1-based indices, both from the request.
Emulator: correct status and __type, but the set is rendered in model declaration order: "...Member must satisfy enum value set: [NONE, URL_DECODE, URL_DECODE_UNI, COMBINE_DUPLICATE_QUERY_ARGS_BY_COMMA, REPLACE_SEMICOLONS_WITH_AMPERSANDS]".
Why: the message differs from AWS's for every out-of-set enum value on this member, so any exact-message assertion (SDK tests, golden files, support tooling) fails against the emulator even though the refusal itself is right.
Fix: the enum-value-set clause of the ValidationException message builder — the rendered order for a given enum must be AWS's fixed order for that enum, not the model's declaration order.
Traces: check-capacity-size-constraint-pre-parse-type#task#1 (cluster of 3 steps, incl. wafv2-web-acl-block-custom-response-header-name-pattern#task#2).

Cause 4 of 4: the "feature you are not allowed to use" refusal names the offending field, where AWS's sentence names nothing.
AWS: recorded behavior: when a web ACL update carries fields belonging to a feature the caller may not use (here ChallengeJavascriptSdkInjection), UpdateWebACL refuses with HTTP 400 and Message "Your request contains fields that belong to a feature you are not allowed to use." — the whole sentence is fixed text and contains no value from the request or from state. (The error code matched in the recording; only the sentence diverges.)
Emulator: HTTP 400 with the right code but Message "Your request contains fields ChallengeJavascriptSdkInjection that are not allowed to use." — it splices the field name into the sentence and re-words the rest.
Why: a client matching WAF's documented sentence (or a catalogue of its refusal strings) does not recognise the refusal, and the emulator's wording implies a per-field entitlement message AWS does not emit.
Fix: the message constant for the feature-entitlement refusal in the UpdateWebACL handler — emit AWS's fixed sentence verbatim and do not interpolate the member name.
Traces: create-web-acl-challenge-sdk-injection-entry-count#task#3.

## Evidence
Wire corpus simparity-wire-aws-v1: 196 fixtures replayed, 988/1036 steps passed, 48 mismatched. All four clusters are net-new (no stub_path, no owned_by). Status and error code matched in every one of them; only the message text diverged.

Cause 1 — create-web-acl-application-attribute-value-length#task#1 (CreateWebACL, 400 vs 400): expected $.message "1 validation error detected: Value '[]' at 'applicationConfig.attributes.1.member.values' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 64, Member must have length greater than or equal to 1]"; actual "1 validation error detected: Value '' at 'applicationConfig.attributes.1.member.values.1.member' failed to satisfy constraint: Member must have length greater than or equal to 1". 10 steps in the cluster.

Cause 2 — create-web-acl-application-attribute-value-length#task#3 (UpdateWebACL, 400 vs 400): expected "... Value '[vvvv...(65 v's)]' at 'applicationConfig.attributes.1.member.values' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 64, Member must have length greater than or equal to 1]"; actual "... Value 'vvvv...(65 v's)' at 'applicationConfig.attributes.1.member.values.1.member' failed to satisfy constraint: Member must have length less than or equal to 64". 6 steps in the cluster.

Cause 3 — check-capacity-size-constraint-pre-parse-type#task#1 (CheckCapacity, 400 vs 400): expected "... Value 'LOWERCASE' at 'rules.1.member.statement.sizeConstraintStatement.preParseTextTransformations.1.member.type' failed to satisfy constraint: Member must satisfy enum value set: [COMBINE_DUPLICATE_QUERY_ARGS_BY_COMMA, REPLACE_SEMICOLONS_WITH_AMPERSANDS, URL_DECODE_UNI, NONE, URL_DECODE]"; actual the same sentence with the set rendered "[NONE, URL_DECODE, URL_DECODE_UNI, COMBINE_DUPLICATE_QUERY_ARGS_BY_COMMA, REPLACE_SEMICOLONS_WITH_AMPERSANDS]". 3 steps in the cluster.

Cause 4 — create-web-acl-challenge-sdk-injection-entry-count#task#3 (UpdateWebACL, 400 vs 400): expected $.Message 'Your request contains fields that belong to a feature you are not allowed to use.'; actual 'Your request contains fields ChallengeJavascriptSdkInjection that are not allowed to use.'.

The quoted values ('LOWERCASE', the 65-character 'v' string, the empty string, ChallengeJavascriptSdkInjection) are the recordings' own inputs filling the message templates described above; the requirement is the template and the fixed clauses, not those values. This is the same family as open issue 20261026T120000Z-wafv2-two-refusals-carry-the-right-class-but-not-wafs-own-sentence, which names other operations and does not cover any of these four messages.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator, point a botocore wafv2 client at it (Scope=REGIONAL).
2. Cause 1: CreateWebACL(..., ApplicationConfig={'Attributes': [{'Name': 'app', 'Values': ['']}]}) and then with a 65-character value -> compare $.message against AWS's list-level sentence "... at 'applicationConfig.attributes.1.member.values' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 64, Member must have length greater than or equal to 1]".
3. Cause 2: the same ApplicationConfig on UpdateWebACL for an existing ACL -> same comparison.
4. Cause 3: CheckCapacity(Scope='REGIONAL', Rules=[... SizeConstraintStatement with PreParseTextTransformations=[{'Priority':1,'Type':'LOWERCASE'}] ...]) -> compare the order of the bracketed enum value set in $.message.
5. Cause 4: UpdateWebACL carrying ChallengeJavascriptSdkInjection entries for a caller not entitled to the feature -> compare $.Message against 'Your request contains fields that belong to a feature you are not allowed to use.'.
6. Re-replay create-web-acl-application-attribute-value-length#task#1, create-web-acl-application-attribute-value-length#task#3, check-capacity-size-constraint-pre-parse-type#task#1 and create-web-acl-challenge-sdk-injection-entry-count#task#3 to confirm.
