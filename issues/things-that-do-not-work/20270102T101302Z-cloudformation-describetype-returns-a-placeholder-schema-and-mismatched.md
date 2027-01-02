Issue-Source: trace-sweep-divergence
Issue-Trace: cloudformation-catalog-describe-type-aws-acmpca-certificate
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudformation-catalog-describe-type-aws-acmpca-certificate cloudformation-catalog-describe-type-aws-acmpca-certificateauthority cloudformation-catalog-describe-type-aws-acmpca-certificateauthorityactivation cloudformation-catalog-describe-type-aws-acmpca-permission cloudformation-catalog-describe-type-aws-apigateway-restapi cloudformation-catalog-describe-type-aws-appconfig-configurationprofile cloudformation-catalog-describe-type-aws-appconfig-deployment cloudformation-catalog-describe-type-aws-ec2-keypair cloudformation-catalog-describe-type-aws-lakeformation-datacellsfilter cloudformation-catalog-describe-type-aws-lakeformation-principalpermissions cloudformation-catalog-describe-type-aws-lakeformation-tagassociation cloudformation-catalog-describe-type-aws-logs-subscriptionfilter cloudformation-catalog-describe-type-aws-mediatailor-livesource cloudformation-catalog-describe-type-aws-mediatailor-vodsource cloudformation-catalog-describe-type-aws-appconfig-application cloudformation-catalog-describe-type-aws-appconfig-environment cloudformation-catalog-describe-type-aws-appconfig-hostedconfigurationversion cloudformation-catalog-describe-type-aws-apprunner-vpcconnector cloudformation-catalog-describe-type-aws-bedrock-guardrail cloudformation-catalog-describe-type-aws-bedrock-guardrailversion cloudformation-catalog-describe-type-aws-iot-thing cloudformation-catalog-describe-type-aws-kinesis-resourcepolicy cloudformation-catalog-describe-type-aws-kinesis-streamconsumer cloudformation-catalog-describe-type-aws-lambda-layerversionpermission cloudformation-catalog-describe-type-aws-logs-destination cloudformation-catalog-describe-type-aws-logs-loggroup cloudformation-catalog-describe-type-aws-logs-logstream cloudformation-catalog-describe-type-aws-logs-metricfilter cloudformation-catalog-describe-type-aws-logs-querydefinition cloudformation-catalog-describe-type-aws-logs-resourcepolicy cloudformation-catalog-describe-type-aws-mediatailor-channel cloudformation-catalog-describe-type-aws-mediatailor-channelpolicy cloudformation-catalog-describe-type-aws-mediatailor-playbackconfiguration cloudformation-catalog-describe-type-aws-mediatailor-sourcelocation cloudformation-catalog-describe-type-aws-appstream-appblock cloudformation-catalog-describe-type-aws-scheduler-schedulegroup cloudformation-catalog-describe-type-aws-iot-jobtemplate
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|DescribeType|2xx->2xx|$.DescribeTypeResponse.DescribeTypeResult.SchemaHandlerPermissions
Issue-Related: 20261225T091433Z-cloudformation-10-causes-describetype-serves-a-synthesized-placeholder.md
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 0790260f2b3e8d55d6f4b455b53d6266ca08134c

# CloudFormation DescribeType returns a placeholder schema and mismatched derived members for registry catalog types

> _Note: this issue was identified against the code base at commit `0790260f2b3e8d55d6f4b455b53d6266ca08134c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeType

## Description
FOUR net-new root causes, all in CloudFormation's type-registry catalog behind DescribeType. All four must be closed before submitting.

The general divergence: for a public type the registry holds, DescribeType must return that type's REAL stored provider schema document, and must project every member it derives from that document (Description, SourceUrl, DocumentationUrl, ProvisioningType, SchemaHandlerPermissions). The emulator answers 200 but serves a document that is not the registered schema, so every derived member disagrees too. The type names, schema texts and URLs quoted below are the recorded examples; the requirement is 'the stored schema, and the members projected from it', not these particular strings.

Cause 1 of 4 - Schema, Description, SourceUrl and SchemaHandlerPermissions diverge for types whose schema declares a sourceUrl.
AWS: recorded behavior only (the registry's published provider schemas are not in the Smithy model; Smithy only models the carriers - DescribeType output members Schema (TypeSchema, @length 1..16777216), Description (@length 1..1024), SourceUrl/DocumentationUrl (OptionalSecureUrl, @length 0..4096), ProvisioningType (enum), with errors CFNRegistryException (400) and TypeNotFoundException (404)). For AWS::ACMPCA::Certificate the recorded 200 carries the full provider definition - typeName, a prose description, "sourceUrl" : "https://docs.aws.amazon.com/AWSCloudFormation/latest/UserGuide/AWS_ACMPCA.html", a definitions block (ApiPassthrough, Arn, CertificatePolicyList, ...) and a populated properties block - and Description/SourceUrl/SchemaHandlerPermissions are projected from it. Note SchemaHandlerPermissions is NOT a member of the checked-in Smithy DescribeTypeOutput, so for that member this is recorded behavior only.
Emulator: 200, but $.DescribeTypeResponse.DescribeTypeResult.Schema is not the registered document, and Description, SourceUrl and SchemaHandlerPermissions all diverge with it. Hypothesis: the catalog still synthesizes a provider.definition.schema.v1.json-shaped stub with an empty `properties` block for these type names instead of returning the stored schema, which is why every member projected from the document is wrong at once.
Why: a schema-driven client (Cloud Control, drift detection, an IaC validator, a console type view) sees a type with no properties, no definitions, no required/createOnly/readOnly sets and a wrong provider URL, so every property it would validate or patch is unknown and no create-only/read-only distinction survives.
Fix: the CloudFormation type-registry catalog that backs DescribeType - it must store and return each registered type's real schema document - plus the derived-member projection in DescribeType's handler (Description, SourceUrl, SchemaHandlerPermissions read off that document).
Traces: cloudformation-catalog-describe-type-aws-acmpca-certificate#task#1 (14 steps in cluster, incl. cloudformation-catalog-describe-type-aws-apigateway-restapi#task#1, cloudformation-catalog-describe-type-aws-ec2-keypair#task#1, cloudformation-catalog-describe-type-aws-logs-subscriptionfilter#task#1).

Cause 2 of 4 - Schema, Description and SchemaHandlerPermissions diverge for types whose schema carries its own description and a github sourceUrl.
AWS: recorded behavior only. For AWS::AppConfig::Application the recorded schema is {"typeName": "AWS::AppConfig::Application", "description": "Resource Type definition for AWS::AppConfig::Application", "sourceUrl": "https://github.com/aws-cloudformation/aws-cloudformation-resource-providers-appconfig.git", "definitions": {"Tags": {... Key minLength 1 maxLength 128, Value minLength 0 maxLength 256, required [Key, Value]}}, "properties": {Description, ApplicationId, Tags, ...}}, and DescribeType's Description member is that schema's description while SchemaHandlerPermissions lists the handler permission set recorded for the type.
Emulator: 200 with a Schema that is not that document; Description and SchemaHandlerPermissions diverge because there is nothing to project them from.
Why: the registry's description of the type is wrong, the per-member length constraints a schema-driven validator enforces (Tag Key 1..128, Value 0..256) are absent, and the caller cannot tell which IAM actions the type's handlers need.
Fix: same registry catalog; Description and SchemaHandlerPermissions must be projected from the stored schema document rather than synthesized.
Traces: cloudformation-catalog-describe-type-aws-appconfig-application#task#1 (20 steps in cluster, incl. cloudformation-catalog-describe-type-aws-bedrock-guardrail#task#1, cloudformation-catalog-describe-type-aws-logs-loggroup#task#1, cloudformation-catalog-describe-type-aws-mediatailor-channel#task#1).

Cause 3 of 4 - ProvisioningType diverges as well, on top of Schema, Description and SchemaHandlerPermissions.
AWS: recorded behavior only. For AWS::AppStream::AppBlock the recorded schema declares definitions S3Location (required [S3Bucket]), ScriptDetails (required [ScriptS3Location, ExecutablePath, TimeoutInSeconds]), Arn and a oneOf-form Tag, and DescribeType reports the ProvisioningType consistent with that document's handler set.
Emulator: 200 with a Schema that is not that document AND a ProvisioningType that does not match the recorded one, plus diverging Description and SchemaHandlerPermissions.
Why: ProvisioningType is how a client decides whether a type is fully mutable, immutable or non-provisionable; reporting the wrong one makes an update path look available (or unavailable) when it is not.
Fix: same registry catalog, plus DescribeType's handler where it computes ProvisioningType from the stored document instead of defaulting it.
Traces: cloudformation-catalog-describe-type-aws-appstream-appblock#task#1 (2 steps in cluster, also cloudformation-catalog-describe-type-aws-scheduler-schedulegroup#task#1).

Cause 4 of 4 - DocumentationUrl diverges, on top of Schema, Description and SchemaHandlerPermissions.
AWS: recorded behavior only. For AWS::IoT::JobTemplate the recorded schema declares "sourceUrl": "https://github.com/aws-cloudformation/aws-cloudformation-resource-providers-iot.git", "documentationUrl": "https://docs.aws.amazon.com/iot/latest/developerguide/job-templates.html", and numeric-constrained definitions (BaseRatePerMinute minimum 1, IncrementFactor minimum 1 maximum 5, RateIncreaseCriteria); DescribeType publishes that documentationUrl in its DocumentationUrl member (OptionalSecureUrl, @length 0..4096).
Emulator: 200 with a Schema that is not that document; DocumentationUrl, Description and SchemaHandlerPermissions diverge with it.
Why: a client that follows DocumentationUrl to the type's documentation gets the wrong URL or none, and the declared numeric ranges it would validate against are missing.
Fix: same registry catalog; DocumentationUrl must be projected from the stored schema's documentationUrl.
Traces: cloudformation-catalog-describe-type-aws-iot-jobtemplate#task#1 (1 step in cluster).

Related but NOT covering these: open issue 20261225T091433Z-cloudformation-10-causes-describetype-serves-a-synthesized-placeholder.md reports the same catalog fault for a much larger set of types, and lists some of these fixture ids in its Issue-Trace-Ids - but it lists them as bare fixture ids with no #step half, so they bind to nothing and the replay report marks all four clusters below UNOWNED (owned_by empty). Also related and not covering: 20261220T045021Z-cloudcontrol-cloudformation-lambda-describetype-for-aws-lambda-layerversion.md (DescribeType omitting Schema entirely for one type) and 20261217T123328Z-cloudformation-8-net-new-causes-describeevents-refusals-and.md (module DescribeType reporting an ExecutionRoleArn). Neither covers the SchemaHandlerPermissions/derived-member divergence recorded here.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 4 unowned DescribeType divergence clusters (37 affected steps in total), all service=cloudformation, all verdict=mismatch, all step_key task#1, all expected 200 / actual 200 (stub_path empty, owned_by empty).

Cause 1 - cloudformation-catalog-describe-type-aws-acmpca-certificate#task#1, expected 200 / got 200, affected_count 14.
  divergence_key: service=cloudformation|DescribeType|status=200->200|keys=$.DescribeTypeResponse.DescribeTypeResult.Description,$.DescribeTypeResponse.DescribeTypeResult.Schema,$.DescribeTypeResponse.DescribeTypeResult.SchemaHandlerPermissions,$.DescribeTypeResponse.DescribeTypeResult.SourceUrl
  Schema expected (abridged, verbatim from the recording): '{\n  "typeName" : "AWS::ACMPCA::Certificate",\n  "description" : "The ``AWS::ACMPCA::Certificate`` resource is used to issue a certificate using your private certificate authority. ...",\n  "sourceUrl" : "https://docs.aws.amazon.com/AWSCloudFormation/latest/UserGuide/AWS_ACMPCA.html",\n  "definitions" : { "ApiPassthrough" : {...}, "Arn" : {"type":"string"}, "CertificatePolicyList" : {...} }, ... }'
  Emulator value for Schema does not equal that document, and Description / SourceUrl / SchemaHandlerPermissions diverge with it.

Cause 2 - cloudformation-catalog-describe-type-aws-appconfig-application#task#1, 200 / 200, affected_count 20.
  keys: $...Description, $...Schema, $...SchemaHandlerPermissions.
  Schema expected (abridged): '{\n    "typeName": "AWS::AppConfig::Application",\n    "description": "Resource Type definition for AWS::AppConfig::Application",\n    "sourceUrl": "https://github.com/aws-cloudformation/aws-cloudformation-resource-providers-appconfig.git",\n    "definitions": {"Tags": { "properties": {"Key": {minLength 1, maxLength 128}, "Value": {minLength 0, maxLength 256}}, "required": ["Key","Value"] }},\n    "properties": {"Description": {...}, "ApplicationId": {...}, "Tags": {"uniqueItems": true, ...}} }'

Cause 3 - cloudformation-catalog-describe-type-aws-appstream-appblock#task#1, 200 / 200, affected_count 2.
  keys: $...Description, $...ProvisioningType, $...Schema, $...SchemaHandlerPermissions.
  Schema expected (abridged): '{\n    "typeName": "AWS::AppStream::AppBlock",\n    "description": "Resource Type definition for AWS::AppStream::AppBlock",\n    "sourceUrl": "https://github.com/aws-cloudformation/aws-cloudformation-resource-providers-appstream.git",\n    "definitions": {"S3Location": {required ["S3Bucket"]}, "ScriptDetails": {required ["ScriptS3Location","ExecutablePath","TimeoutInSeconds"]}, "Arn": {...}, "Tag": {"oneOf": [...]}} }'
  ProvisioningType additionally differs from the recorded value.

Cause 4 - cloudformation-catalog-describe-type-aws-iot-jobtemplate#task#1, 200 / 200, affected_count 1.
  keys: $...Description, $...DocumentationUrl, $...Schema, $...SchemaHandlerPermissions.
  Schema expected (abridged): '{\n  "typeName": "AWS::IoT::JobTemplate",\n  "description": "Resource Type definition for AWS::IoT::JobTemplate. Job templates enable you to preconfigure jobs ...",\n  "sourceUrl": "https://github.com/aws-cloudformation/aws-cloudformation-resource-providers-iot.git",\n  "documentationUrl": "https://docs.aws.amazon.com/iot/latest/developerguide/job-templates.html",\n  "definitions": {"ExponentialRolloutRate": {...}, "BaseRatePerMinute": {"type":"integer","minimum":1}, "IncrementFactor": {"type":"number","minimum":1,"maximum":5}, "RateIncreaseCriteria": {...}} }'

Smithy (services/service-com-amazonaws-cloudformation-cloudformation/smithy-model/com-amazonaws-cloudformation-cloudformation.json): DescribeType output members Schema (TypeSchema @length 1..16777216), Description (@length 1..1024), SourceUrl and DocumentationUrl (OptionalSecureUrl @length 0..4096), ProvisioningType (enum), Visibility (enum); errors CFNRegistryException (httpError 400) and TypeNotFoundException (httpError 404). SchemaHandlerPermissions is absent from DescribeTypeOutput in this model, so that member is grounded in the recording only.

Status and error code are unchanged by this defect (200 in both), so this is a body-fidelity divergence, not a refusal divergence. Per-run values in the recordings (account 000000000000, region us-west-2, generated uuids, timestamps) are not part of the requirement.

## Steps to Reproduce
1. Boot the emulator from this checkout (the data listener answered on /__admin/health during replay).
2. Replay trace set simparity-wire-aws-v1, fixture cloudformation-catalog-describe-type-aws-acmpca-certificate, step task#1. Equivalently: aws cloudformation describe-type --type RESOURCE --type-name AWS::ACMPCA::Certificate.
3. Compare DescribeTypeResult.Schema with the registered provider schema for that type, and DescribeTypeResult.Description / SourceUrl / SchemaHandlerPermissions with the values projected from it. The emulator answers 200 but the schema document is not the registered one and all three derived members disagree.
4. Repeat for the other three causes: --type-name AWS::AppConfig::Application (Description, Schema, SchemaHandlerPermissions), --type-name AWS::AppStream::AppBlock (adds ProvisioningType), --type-name AWS::IoT::JobTemplate (adds DocumentationUrl).
5. Re-replay all four fixture#step bindings listed in Traces to confirm a fix; a fix to the catalog alone will not close the causes whose derived members are computed in the handler.
