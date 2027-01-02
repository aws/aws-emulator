Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__wafv2.deploy-webacl-update-adding-a-rule-keeps-identity-and-orders-rules-by-priority cloudformation__wafv2.deploy-webacl-update-adding-a-rule-with-a-duplicate-name-rejected-and-rolled-back cloudformation__wafv2.deploy-regexpatternset-without-scope-rejected cloudformation__wafv2.deploy-loggingconfiguration-managedbyfirewallmanager-set-rejected
Issue-Key: cloudformation__wafv2.deploy-webacl-update-adding-a-rule-keeps-identity-and-orders-rules-by-priority|run#27|AssertionError|assert status == "UPDATE_COMPLETE", (
Issue-Key: cloudformation__wafv2.deploy-webacl-update-adding-a-rule-with-a-duplicate-name-rejected-and-rolled-back|run#18|AssertionError|assert len(reasons) == 1 and _REASON.match(reasons[0]), (
Issue-Key: cloudformation__wafv2.deploy-regexpatternset-without-scope-rejected|run#24|AssertionError|assert code == "NotFound", f"HandlerErrorCode {code!r}"
Issue-Key: cloudformation__wafv2.deploy-loggingconfiguration-managedbyfirewallmanager-set-rejected|run#7|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: e5b75d94b84fe70f5930d0a4a5fa65f80f473f5d

# cloudformation__wafv2: 4 net-new causes — AWS::WAFv2::WebACL has no update handler, the duplicate-rule refusal is never relayed, the Scope-less RegexPatternSet refusal carries the wrong HandlerErrorCode, and GetAtt ManagedByFirewallManager fails its dependent web ACL

> _Note: this issue was identified against the code base at commit `e5b75d94b84fe70f5930d0a4a5fa65f80f473f5d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
Four net-new root causes in the CloudFormation-provisioned WAFv2 surface, each grounded in failing behavioral checks of cloudformation__wafv2. Related open issue which does NOT carry these replay keys: 20261217T043256Z-cloudformation-wafv2-3-net-new-causes-aws-wafv2-6b7609.md — its Cause 1 is the AWS::WAFv2::IPSet update handler (not the WebACL one), its Cause 2 is the RegexPatternSet create path (which now succeeds: the positive-control stack of the Scope-less check reaches CREATE_COMPLETE and the remaining divergence is the refusal's classification), and its Cause 3 is the missing OutputValue member (the two WebACL-update checks now get past stack_outputs and fail later, on the update itself).

Cause 1 of 4: no update handler exists for AWS::WAFv2::WebACL, so ANY stack update that touches an existing web ACL fails and rolls back.
AWS: UpdateStack over a template whose AWS::WAFv2::WebACL changed is carried out by the resource provider through the modelled UpdateWebACL call (Smithy com.amazonaws.wafv2#AWSWAF_20190729: UpdateWebACL — Name/Scope/Id/DefaultAction/VisibilityConfig/LockToken required, Rules optional; refusals WAFInvalidParameterException, WAFDuplicateItemException, WAFOptimisticLockException, WAFNonexistentItemException, WAFLimitsExceededException, all modelled 400s). Adding a rule to a deployed web ACL is an in-place modify: the resource keeps its Id and ARN, the stack settles UPDATE_COMPLETE with the ACL's row UPDATE_COMPLETE, and GetWebACL afterwards reports the rules ordered by Priority.
Emulator: every such update fails. The web ACL row goes UPDATE_FAILED and the stack settles UPDATE_ROLLBACK_COMPLETE, and the reason states the cause verbatim: 'NotImplemented: this emulator does not change the properties of an existing AWS::WAFv2::WebACL in place; the resource was left as it is.' — emulator-authored text no AWS handler produces, and not even the shape of a CloudFormation resource-handler failure reason ('Resource handler returned message: "<message>" (RequestToken: <id>, HandlerErrorCode: <code>)').
Why: a web ACL declared as infrastructure-as-code becomes write-once. Every later deploy of the same template — adding a rule, retuning a priority, changing the default action — rolls the whole stack back, so a WAF deployment cannot be evolved at all, and the reason given names the emulator instead of a WAF error the client could act on.
Fix: the AWS::WAFv2::WebACL resource provider in the CloudFormation crate — its update handler (property mapping onto UpdateWebACL with the current lock token, with Name/Scope classified as replacement-requiring) and the reason formatting, which must carry the downstream WAF refusal rather than a NotImplemented sentence.
Traces: cloudformation__wafv2.deploy-webacl-update-adding-a-rule-keeps-identity-and-orders-rules-by-priority, cloudformation__wafv2.deploy-webacl-update-adding-a-rule-with-a-duplicate-name-rejected-and-rolled-back.

Cause 2 of 4: an update that adds a rule whose Name duplicates an existing rule is not refused by WAF, so the UPDATE_FAILED reason is not the relayed WAFv2 refusal.
AWS: UpdateWebACL with two rules of the same Name is refused WAFInvalidParameterException (modelled client error, HTTP 400) whose message is WAF's own sentence 'Error reason: You have duplicated some of the information in the parameter., field: RULE, parameter: <duplicated rule name>'; CloudFormation surfaces it on the resource's UPDATE_FAILED row as 'Resource handler returned message: "Error reason: You have duplicated some of the information in the parameter., field: RULE, parameter: <rule name> (Service: Wafv2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <id>, HandlerErrorCode: InvalidRequest)'. Fixed text: the 'Error reason: ...' sentence, the field 'RULE' and the HandlerErrorCode InvalidRequest; the rule name comes from the request and the ids/counts are per-run values.
Emulator: the only UPDATE_FAILED reason is the Cause-1 NotImplemented sentence, so the duplicate rule name is never validated and no WAF refusal is ever relayed to the stack event.
Why: a client that mistypes a rule name gets a message about an emulator limitation instead of the field and parameter WAF names, so it cannot tell a template error from an unsupported operation.
Fix: the AWS::WAFv2::WebACL update handler (once it calls UpdateWebACL) plus the WAFv2 UpdateWebACL rule-name validation and the CloudFormation handler-reason wrapper.
Traces: cloudformation__wafv2.deploy-webacl-update-adding-a-rule-with-a-duplicate-name-rejected-and-rolled-back.

Cause 3 of 4: the refusal of an AWS::WAFv2::RegexPatternSet declared without the required Scope is classified InvalidRequest instead of NotFound.
AWS: the provider forwards the template properties to CreateRegexPatternSet (Smithy: Name, Scope and RegularExpressionList all required); with Scope absent the request is refused with HTTP 403 and the message 'Critical information is missing in your request: CreateRegexPatternSetRequest(name=<name>, scope=null, description=null, regularExpressionList=[Regex(regexString=<pattern>)], tags=[<stack tags>]). (Service: Wafv2, Status Code: 403, Request ID: <id>) (SDK Attempt Count: <n>)', and CloudFormation reports the CREATE_FAILED row with HandlerErrorCode NotFound. Fixed text: the 'Critical information is missing in your request: CreateRegexPatternSetRequest(' prefix with scope=null, the Status Code 403, and HandlerErrorCode NotFound; the set name, pattern, tag list and ids are request/state values.
Emulator: the resource is refused and the stack rolls back, but the handler reason's HandlerErrorCode is 'InvalidRequest'.
Why: HandlerErrorCode is the machine-readable classification a CloudFormation client (and any registry-handler consumer) branches on; a missing-information refusal reported as InvalidRequest instead of NotFound makes retry/ignore logic built on the recorded classification behave differently against the emulator.
Fix: the AWS::WAFv2::RegexPatternSet create handler's error classification (the mapping from the WAFv2 refusal to HandlerErrorCode) and the message it relays.
Traces: cloudformation__wafv2.deploy-regexpatternset-without-scope-rejected.

Cause 4 of 4: Fn::GetAtt [<LoggingConfiguration>, 'ManagedByFirewallManager'] cannot be consumed by a dependent resource — the dependent web ACL fails to create and the whole (valid) stack rolls back.
AWS: AWS::WAFv2::LoggingConfiguration publishes ManagedByFirewallManager as a boolean attribute; a stack that feeds it into a boolean property of a second web ACL (VisibilityConfig.CloudWatchMetricsEnabled) reaches CREATE_COMPLETE, and GetWebACL on that second ACL reports CloudWatchMetricsEnabled equal to the GetLoggingConfiguration value (false for a customer-created configuration). Recorded behavior only for the attribute's type: the CloudFormation resource-type schema, not the Smithy API model, declares the attribute.
Emulator: in the positive-control stack (Sink, Acl, Logging all CREATE_COMPLETE) the dependent web ACL 'Echo' goes CREATE_FAILED, so the stack settles ROLLBACK_COMPLETE and every resource beside it is deleted; the replay does not carry that row's ResourceStatusReason. Hypothesis: the GetAtt resolves to a non-boolean (a string, or nothing) and WAFv2 CreateWebACL then refuses the VisibilityConfig, or the attribute is not published at all for that resource type.
Why: a stack that composes WAF logging with a web ACL — exactly the shape AWS's own examples use — cannot be deployed at all, and because CloudFormation rolls back, the ACL, the log destination and the logging configuration are destroyed with it.
Fix: the AWS::WAFv2::LoggingConfiguration provider's attribute publication (ManagedByFirewallManager, typed boolean) and the CloudFormation GetAtt resolution that passes a boolean attribute into a boolean property.
Traces: cloudformation__wafv2.deploy-loggingconfiguration-managedbyfirewallmanager-set-rejected.

## Evidence
Cause 1 — check cloudformation__wafv2.deploy-webacl-update-adding-a-rule-keeps-identity-and-orders-rules-by-priority, verdict [mismatch]:
  AssertionError: update ended 'UPDATE_ROLLBACK_COMPLETE': [('Acl', 'CREATE_COMPLETE'), ('<stack>', 'CREATE_COMPLETE'), ('Acl', 'UPDATE_FAILED'), ('<stack>', 'UPDATE_ROLLBACK_COMPLETE')]
Expected: UPDATE_COMPLETE with the web ACL's row UPDATE_COMPLETE and the same Id/ARN, its rules ordered by Priority on GetWebACL.
Actual: UPDATE_FAILED then UPDATE_ROLLBACK_COMPLETE. Stack and logical-id names in these rows are per-run values.

Cause 2 — check cloudformation__wafv2.deploy-webacl-update-adding-a-rule-with-a-duplicate-name-rejected-and-rolled-back, verdict [mismatch]:
  AssertionError: UPDATE_FAILED reasons ['NotImplemented: this emulator does not change the properties of an existing AWS::WAFv2::WebACL in place; the resource was left as it is.'] do not match '^Resource handler returned message: "Error reason: You have duplicated some of the information in the parameter\., field: RULE, parameter: deny-first-path \(Service: Wafv2, Status Code: 400, Request ID: [0-9a-f-]{36}\) \(SDK Attempt Count: \d+\)" \(RequestToken: [0-9a-f-]{36}, HandlerErrorCode: InvalidRequest\)$'
Expected: that relayed WAFv2 message with HandlerErrorCode InvalidRequest ('deny-first-path' is the request's rule name, a per-run value filling the template).
Actual: the NotImplemented sentence of Cause 1.

Cause 3 — check cloudformation__wafv2.deploy-regexpatternset-without-scope-rejected, verdict [mismatch]:
  AssertionError: HandlerErrorCode 'InvalidRequest'
Expected: HandlerErrorCode NotFound on the Patterns CREATE_FAILED row, with the message 'Critical information is missing in your request: CreateRegexPatternSetRequest(name=<name>, scope=null, description=null, regularExpressionList=[Regex(regexString=<pattern>)], tags=[...]). (Service: Wafv2, Status Code: 403, Request ID: <id>) (SDK Attempt Count: <n>)'.
Actual: InvalidRequest. The positive-control stack of this check now reaches CREATE_COMPLETE, so the create path itself is no longer the divergence.

Cause 4 — check cloudformation__wafv2.deploy-loggingconfiguration-managedbyfirewallmanager-set-rejected, verdict [mismatch]:
  AssertionError: control stack ended 'ROLLBACK_COMPLETE': [('Sink', 'CREATE_COMPLETE'), ('Acl', 'CREATE_COMPLETE'), ('Logging', 'CREATE_COMPLETE'), ('Echo', 'CREATE_FAILED'), ('Echo', 'DELETE_COMPLETE'), ('Logging', 'DELETE_COMPLETE'), ('Acl', 'DELETE_COMPLETE'), ('Sink', 'DELETE_COMPLETE'), ('<stack>', 'ROLLBACK_COMPLETE')]
Expected: CREATE_COMPLETE for the control stack, 'Echo' (the web ACL whose VisibilityConfig.CloudWatchMetricsEnabled is {"Fn::GetAtt": ["Logging", "ManagedByFirewallManager"]}) CREATE_COMPLETE, and GetWebACL reporting CloudWatchMetricsEnabled equal to GetLoggingConfiguration's ManagedByFirewallManager.
Actual: 'Echo' CREATE_FAILED and the whole stack rolled back.

## Steps to Reproduce
Cause 1 and 2:
1. CreateStack with an AWS::WAFv2::WebACL (Scope REGIONAL, DefaultAction Allow, VisibilityConfig, one rule at Priority 0); wait for CREATE_COMPLETE.
2. UpdateStack with the same template plus a second rule (a distinct Name at a different Priority for Cause 1; a rule whose Name duplicates the first for Cause 2).
3. The web ACL row goes UPDATE_FAILED with reason 'NotImplemented: this emulator does not change the properties of an existing AWS::WAFv2::WebACL in place; the resource was left as it is.' and the stack settles UPDATE_ROLLBACK_COMPLETE; for the duplicate-name case the reason is the same sentence instead of the relayed WAFv2 'Error reason: You have duplicated some of the information in the parameter., field: RULE, parameter: <rule name>' with HandlerErrorCode InvalidRequest.
4. Or replay checks cloudformation__wafv2.deploy-webacl-update-adding-a-rule-keeps-identity-and-orders-rules-by-priority and cloudformation__wafv2.deploy-webacl-update-adding-a-rule-with-a-duplicate-name-rejected-and-rolled-back.

Cause 3:
1. CreateStack with a template whose only resource is AWS::WAFv2::RegexPatternSet with Name and RegularExpressionList but NO Scope.
2. Wait for ROLLBACK_COMPLETE, page DescribeStackEvents and read the Patterns CREATE_FAILED ResourceStatusReason.
3. Parse its '(RequestToken: <id>, HandlerErrorCode: <code>)' suffix: the code is InvalidRequest, AWS reports NotFound.
4. Or replay check cloudformation__wafv2.deploy-regexpatternset-without-scope-rejected.

Cause 4:
1. CreateStack with: an S3 bucket log destination, an AWS::WAFv2::WebACL, an AWS::WAFv2::LoggingConfiguration on that ACL, and a second AWS::WAFv2::WebACL whose VisibilityConfig.CloudWatchMetricsEnabled is {"Fn::GetAtt": ["<LoggingConfiguration logical id>", "ManagedByFirewallManager"]}.
2. Wait for the stack to settle: the second web ACL's row is CREATE_FAILED and the stack reaches ROLLBACK_COMPLETE; read that row's ResourceStatusReason for the refusal behind it.
3. Or replay check cloudformation__wafv2.deploy-loggingconfiguration-managedbyfirewallmanager-set-rejected.
