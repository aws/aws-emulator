Issue-Source: trace-sweep-divergence
Issue-Trace: cloudcontrol-create-client-token-length-bounds
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudcontrol-create-client-token-length-bounds cloudcontrol-create-desired-state-length-floor cloudcontrol-create-desired-state-over-modelled-length-accepted cloudcontrol-create-resource-type-name-and-version-length-edges cloudcontrol-create-resource-type-name-and-version-pattern-edges cloudcontrol-delete-identifier-pattern cloudcontrol-delete-resource-type-name-and-version-length-edges cloudcontrol-delete-resource-type-name-and-version-pattern-edges cloudcontrol-update-patch-document-length-floor update-resource-patch-document-length-bounds
Issue-Shape-Id: com.amazonaws.cloudcontrol#CloudApiService
Issue-Key: cloudcontrolapi|GetResource|2xx->2xx|$.ResourceDescription.Properties
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService
Issue-Commit: 783b18203db32d74abe2b856166ab83770b38df1

# cloudcontrolapi GetResource read projection for AWS::Logs::LogGroup omits the schema-declared read-only property LogGroupArn

> _Note: this issue was identified against the code base at commit `783b18203db32d74abe2b856166ab83770b38df1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResource

## Description
This issue carries 1 net-new root cause found by the wire corpus, clustered from 12 failing fixture steps that all share one divergence key (service=cloudcontrolapi|GetResource|status=200->200|keys=$.ResourceDescription.Properties). The cluster is neither blocked by an unimplemented operation nor owned by an open issue.

Cause 1 of 1: GetResource on an AWS::Logs::LogGroup resource answers 200 with a resource model that is missing the schema-declared read-only property LogGroupArn.

AWS: Cloud Control API returns ResourceDescription.Properties as a JSON document of the resource type's schema-typed properties, including every property the type's schema lists under readOnlyProperties. The AWS::Logs::LogGroup resource type schema declares BOTH /properties/Arn and /properties/LogGroupArn as read-only, and they are deliberately different values: Arn is the log-group ARN with the trailing wildcard qualifier (arn:aws:logs:<region>:<account>:log-group:<log-group-name>:*), while LogGroupArn is the same ARN WITHOUT that qualifier (arn:aws:logs:<region>:<account>:log-group:<log-group-name>). A GetResource on a log group therefore reports both members, so a consumer can read either form directly. Smithy (services/service-com-amazonaws-cloudcontrol-cloudapiservice/smithy-model/com-amazonaws-cloudcontrol-cloudapiservice.json, GetResource): the model types ResourceDescription$Properties as an opaque string and carries no per-type property typing, so the member set is recorded behavior only plus the AWS::Logs::LogGroup resource type schema. The region, account id and log-group name in the recording are values from the request and from state, not part of the requirement.

Emulator: the same call answers 200 but the Properties document carries only eight members — LogGroupName, Arn, LogGroupClass, RetentionInDays, DataProtectionPolicy, FieldIndexPolicies, DeletionProtectionEnabled, BearerTokenAuthenticationEnabled — with LogGroupArn absent entirely. Arn is emitted correctly, with the ':*' qualifier; the unqualified LogGroupArn is simply never projected. (The remaining textual difference between expected and actual is only the order of keys inside the JSON object, which is not a requirement and is not what this issue is about.)

Why: LogGroupArn is the attribute CloudFormation/CDK templates read with Fn::GetAtt on AWS::Logs::LogGroup, and it is the form every consumer that needs an unqualified log-group ARN (subscription filters, metric/alarm wiring, resource policies, cross-service ARN references) uses, precisely because it is NOT the ':*' form. Against the emulator that key is missing, so a client that reads properties["LogGroupArn"] gets a missing-key error or a null ARN, a strict schema deserialiser rejects the model as incomplete, and a drift/diff or IaC-generation tool reports the property as removed on a log group that has it. A client cannot work around it by reusing Arn, since Arn carries the wildcard qualifier that the unqualified form must not have.

Fix: the AWS::Logs::LogGroup read projection in the Cloud Control resource-model serializer — the per-type property projection behind crate::state::resource_description / crate::state::owning_api that builds ResourceDescription.Properties (services/service-com-amazonaws-cloudcontrol-cloudapiservice/src/ops/get_resource.rs lines 363-433) must emit LogGroupArn, derived as the log group's ARN without the trailing ':*' qualifier, alongside the Arn it already emits. The other eight properties and the 200 status are already correct, as is the same projection's use by the create/update/delete fixtures that read the resource back.

Traces: cloudcontrol-create-client-token-length-bounds#task#5 (representative) and the 11 other steps of the same cluster: cloudcontrol-create-desired-state-length-floor#task#4, cloudcontrol-create-desired-state-over-modelled-length-accepted#task#3, cloudcontrol-create-resource-type-name-and-version-length-edges#task#6, cloudcontrol-create-resource-type-name-and-version-pattern-edges#task#6, cloudcontrol-delete-identifier-pattern#task#3, cloudcontrol-delete-resource-type-name-and-version-length-edges#task#5, cloudcontrol-delete-resource-type-name-and-version-pattern-edges#task#5, cloudcontrol-update-patch-document-length-floor#task#3, cloudcontrol-update-patch-document-length-floor#task#6, update-resource-patch-document-length-bounds#task#4, update-resource-patch-document-length-bounds#task#7.

Related but NOT covering: open issue 20261231T024957Z-cloudcontrol-cloudformation-4-net-new-causes-a-guard.md describes other Cloud Control read-projection defects (ElasticLoadBalancingV2::Listener mistyping Port and emptying DefaultActions, EC2::Route leaking describe-only members); it does not mention AWS::Logs::LogGroup or a missing read-only property. Open issue 20261231T024957Z-cloudcontrol-cloudformation-getresource-on-a-resource-type-whose.md concerns GetResource being refused for a type with no read handler, a different failure mode (this log group reads successfully).

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the emulator booted from this checkout: 53 fixtures replayed, 261 steps, 249 passed, 12 mismatched, 0 errored, 0 blocked, score 95.4%, bootstrap_signal false, emulator_up true (/__admin/health answered 200 and the :38749 data listener accepts). Exactly 1 divergence cluster, covering all 12 mismatched steps.

[mismatch] cloudcontrolapi GetResource — fixture cloudcontrol-create-client-token-length-bounds, step task#5 (divergence_key service=cloudcontrolapi|GetResource|status=200->200|keys=$.ResourceDescription.Properties, affected_count 12, stub_path empty, owned_by empty)
  Status: expected 200, actual 200 — the status and the error channel are correct; the divergence is in the body.
  Diverging path: $.ResourceDescription.Properties (value_mismatch)
  Expected Properties: {"FieldIndexPolicies":[],"RetentionInDays":1,"BearerTokenAuthenticationEnabled":false,"LogGroupClass":"STANDARD","LogGroupName":"<log-group-name>","Arn":"arn:aws:logs:<region>:<account>:log-group:<log-group-name>:*","LogGroupArn":"arn:aws:logs:<region>:<account>:log-group:<log-group-name>","DeletionProtectionEnabled":false,"DataProtectionPolicy":{}}
  Actual Properties:   {"LogGroupName":"<log-group-name>","Arn":"arn:aws:logs:<region>:<account>:log-group:<log-group-name>:*","LogGroupClass":"STANDARD","RetentionInDays":1,"DataProtectionPolicy":{},"FieldIndexPolicies":[],"DeletionProtectionEnabled":false,"BearerTokenAuthenticationEnabled":false}
  (In the recording the log-group name is a per-run generated name and the region/account are environment values; the requirement is the MEMBER SET, specifically the presence of LogGroupArn as the unqualified ARN. Nine members expected, eight returned; the only member-set difference is the absent LogGroupArn. The residual difference in key order is not a requirement.)

The other 11 affected steps are the identical projection read back after create/update/delete in their respective fixtures; each diverges on the same $.ResourceDescription.Properties path with the same missing member.

Model: smithy_query(query="operation", operation="GetResource", model_path="services/service-com-amazonaws-cloudcontrol-cloudapiservice/smithy-model/com-amazonaws-cloudcontrol-cloudapiservice.json") — GetResource output is {TypeName, ResourceDescription}; ResourceDescription$Properties is an opaque string, so the per-type member set comes from the AWS::Logs::LogGroup resource type schema and the recording, not from Smithy.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus simparity-wire-aws-v1.
2. Replay fixture cloudcontrol-create-client-token-length-bounds and inspect step task#5 — GetResource(TypeName="AWS::Logs::LogGroup", Identifier=<the log group name the fixture created>). The response is 200 and $.ResourceDescription.Properties is missing the LogGroupArn member.
3. By hand: cloudcontrol CreateResource(TypeName="AWS::Logs::LogGroup", DesiredState={"LogGroupName":"<name>","RetentionInDays":1}), wait for the request to succeed, then cloudcontrol GetResource(TypeName="AWS::Logs::LogGroup", Identifier="<name>") and parse ResourceDescription.Properties. AWS reports both Arn (ending in ':*') and LogGroupArn (the same ARN without ':*'); the emulator reports only Arn.
4. After the fix, confirm LogGroupArn is present, equals the log-group ARN WITHOUT the trailing ':*', and that Arn still carries the ':*' qualifier — the two must not be collapsed into the same value.
5. Re-replay every fixture#step listed in the issue's Traces before closing: cloudcontrol-create-client-token-length-bounds#task#5, cloudcontrol-create-desired-state-length-floor#task#4, cloudcontrol-create-desired-state-over-modelled-length-accepted#task#3, cloudcontrol-create-resource-type-name-and-version-length-edges#task#6, cloudcontrol-create-resource-type-name-and-version-pattern-edges#task#6, cloudcontrol-delete-identifier-pattern#task#3, cloudcontrol-delete-resource-type-name-and-version-length-edges#task#5, cloudcontrol-delete-resource-type-name-and-version-pattern-edges#task#5, cloudcontrol-update-patch-document-length-floor#task#3, cloudcontrol-update-patch-document-length-floor#task#6, update-resource-patch-document-length-bounds#task#4, update-resource-patch-document-length-bounds#task#7.
