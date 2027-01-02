Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#12
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01 glue-catalog-describe-connection-type-04
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.Capabilities.SupportsCatalogFederation
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.Vendor
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.LogoUrl
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SUBDOMAIN.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SUBDOMAIN.Validations[*].Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.SUBDOMAIN.Validations[*].Patterns[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.Scope.DefaultValue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.PropertyType
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.PropertyTypes[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Required
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.UserManagedClientApplicationClientId.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.INSTANCE_URL
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.TokenUrl.Validations[*]
Issue-Related: 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md
Issue-Related: 20261226T055430Z-glue-describeconnectiontype-set-k-adobe-analytics-through-bugsnag.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-athena-spark-and-capabilities-metadata-diverge.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md
Issue-Related: 20261228T112612Z-glue-describeconnectiontype-set-n-jdbc-connectors-omit-athenaconnectionproperties.md
Issue-Related: 20261228T112612Z-glue-describeconnectiontype-set-n-oauth2-saas-connectors-answered.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-set-01-saas-connectors-return-generic.md
Issue-Related: 20261228T182657Z-glue-describeconnectiontype-oauth2-and-custom-auth-property-metadata.md
Issue-Related: 20261229T151307Z-glue-describeconnectiontype-returns-placeholder-metadata-for-datadog-salesforce-snowflake.md
Issue-Related: 20261231T032204Z-glue-describeconnectiontype-generic-template-replaces-per-connector-property.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: e2b10e6756d5e42485d6bf5b38c0295e56a1c1de

# Glue DescribeConnectionType omits AthenaConnectionProperties, PythonConnectionProperties and per-region OAuth2 allowed values (5 causes)

> _Note: this issue was identified against the code base at commit `e2b10e6756d5e42485d6bf5b38c0295e56a1c1de`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
For the Athena-federated and the OAuth2 SaaS connection types, DescribeConnectionType drops whole top-level members that AWS always returns (AthenaConnectionProperties, PythonConnectionProperties, SparkConnectionProperties, ComputeEnvironmentConfigurations.ATHENA, Vendor) and collapses multi-valued OAuth2 endpoint catalogs to a single invented value. Status is 200 in every case; only the body diverges. These five clusters are reported with owned_by empty, so no filed issue carries their replay keys; the nearest open issues are 20261230T100120Z-glue-describeconnectiontype-connection-type-03-04-catalogs-omit.md and 20261228T130852Z-glue-describeconnectiontype-set-04-oauth2-connector-properties-diverge.md, which do not name these steps.

Cause 1 of 5 - fixture glue-catalog-describe-connection-type-01, step task#12.
AWS: DescribeConnectionTypeResponse declares AthenaConnectionProperties, PythonConnectionProperties and SparkConnectionProperties as PropertiesMap members (Smithy: DescribeConnectionType -> DescribeConnectionTypeResponse.AthenaConnectionProperties/.PythonConnectionProperties/.SparkConnectionProperties : PropertiesMap). Recorded behavior: for this federated type AthenaConnectionProperties carries spill_bucket (Required true, Order 3), spill_prefix (Order 4), spill_kms_key_id (Order 1, with the KMS-key REGEX validation) and disable_spill_encryption (AllowedValues true/false, DefaultValue 'false'); AuthenticationType.AllowedValues[0] is IAM; Capabilities.SupportedAuthenticationTypes, SupportedComputeEnvironments and SupportsCatalogFederation, plus Categories, Vendor, Description, DisplayName and DocumentationUrl are the connector's published values.
Emulator: returns no AthenaConnectionProperties, no PythonConnectionProperties, no SparkConnectionProperties, a different AuthenticationType allowed-value set, and its own Capabilities/Categories/Vendor/DisplayName/Description/DocumentationUrl.
Why: an Athena federated connector cannot be configured - the spill bucket, prefix and encryption switch are not discoverable - and code that iterates the always-present property maps dereferences a null.
Fix: the glue connection-type catalog data behind DescribeConnectionType.

Cause 2 of 5 - fixture glue-catalog-describe-connection-type-04, step task#46 (JDBC/Athena-federated type).
AWS: recorded behavior only - the response carries the full AthenaConnectionProperties map (spill_* plus database_version and default_scale), ComputeEnvironmentConfigurations.ATHENA, ConnectionProperties HOST, PORT, JDBC_PARAMS and ENFORCE_SSL, Vendor, LogoUrl and the connector's DisplayName/Description, and SecretArn.Validations[0].Description 'Entry must be in IAM ARN format'.
Emulator: omits AthenaConnectionProperties, ComputeEnvironmentConfigurations.ATHENA, HOST, PORT, JDBC_PARAMS, ENFORCE_SSL, Python/SparkConnectionProperties and Vendor, reports SupportsCatalogFederation and the compute-environment list differently, and returns 'Entry must be in SecretsManager ARN format'.
Why: the connector advertises neither its JDBC endpoint properties nor Athena federation support, so a client configures it as a Spark-only REST connector.
Fix: same catalog data, JDBC/Athena connector entries.

Cause 3 of 5 - fixture glue-catalog-describe-connection-type-04, step task#47 (Zendesk).
AWS: recorded behavior only - SecretArn.Required true with DisplayName 'AWS Secret'; ConnectionOptions.API_VERSION.AllowedValues[0].Description 'Zendesk v2 API version.' and DataOperationScopes ['READ','WRITE']; ENTITY_NAME has no REGEX validation and Description 'Select your Zendesk entity.'; INSTANCE_URL and SUBDOMAIN carry connector-specific descriptions, defaults and patterns.
Emulator: marks SecretArn optional and renames it, omits the API_VERSION allowed-value description and the 'WRITE' scope, injects an invented REGEX validation on ENTITY_NAME, and rewrites INSTANCE_URL/SUBDOMAIN prose, patterns and LogoUrl.
Why: a client validating the subdomain or entity name against the emulator's rules builds requests the real service rejects, and believes write operations are unavailable.
Fix: same catalog data, OAuth2 SaaS connector entries.

Cause 4 of 5 - fixture glue-catalog-describe-connection-type-04, step task#48 (Zoho).
AWS: recorded behavior only - OAuth2Properties.AuthorizationCodeUrl and TokenUrl each expose the five regional endpoints as AllowedValues (US, EUROPE, INDIA, AUSTRALIA, JAPAN - e.g. 'https://accounts.zoho.eu/oauth/v2/auth?access_type=offline') with PropertyType 'USER_INPUT', and the connector's own Scope.DefaultValue and UserManagedClientApplication* descriptions.
Emulator: returns only one AllowedValue, marks AuthorizationCodeUrl/TokenUrl 'READ_ONLY', and substitutes generic descriptions and a different Scope default.
Why: a customer outside the US region cannot select their authorization endpoint - the only offered value is wrong for them and the field is reported non-editable.
Fix: same catalog data, OAuth2Properties allowed-value lists.

Cause 5 of 5 - fixture glue-catalog-describe-connection-type-04, step task#49 (Zoom).
AWS: recorded behavior only - OAuth2Properties.AuthorizationCodeUrl carries a REGEX validation ('^https:\\/\\/zoom\\.us\\/oauth\\/authorize$') and TokenUrl carries '^https:\\/\\/zoom\\.us\\/oauth\\/token$' with PropertyType 'USER_INPUT' and Required true, while Scope is 'READ_ONLY'.
Emulator: drops both Validations blocks, inverts the property types (AuthorizationCodeUrl/TokenUrl 'READ_ONLY', Scope 'USER_INPUT'), marks TokenUrl optional, and rewrites the descriptions.
Why: the endpoint fields a client must fill are reported read-only and unvalidated, so a wrong token URL is accepted locally and fails at the service.
Fix: same catalog data, OAuth2Properties validations and property types.

Traces: glue-catalog-describe-connection-type-01#task#12; glue-catalog-describe-connection-type-04#task#46, #task#47, #task#48, #task#49.

## Evidence
Every step answered 200; the divergences are body members that are missing or rewritten:
- 01#task#12: $.AthenaConnectionProperties missing (expected the spill_bucket/spill_prefix/spill_kms_key_id/disable_spill_encryption map); $.PythonConnectionProperties missing; $.SparkConnectionProperties missing; $.Capabilities.SupportsCatalogFederation, $.Categories[0], $.Vendor, $.DisplayName, $.Description, $.DocumentationUrl all mismatched.
- 04#task#46: $.AthenaConnectionProperties missing; $.ComputeEnvironmentConfigurations.ATHENA missing; $.ConnectionProperties.HOST / .PORT / .JDBC_PARAMS / .ENFORCE_SSL missing; $.Vendor, $.LogoUrl, $.DisplayName mismatched; $.AuthenticationConfiguration.SecretArn.Validations[0].Description expected 'Entry must be in IAM ARN format', got 'Entry must be in SecretsManager ARN format'.
- 04#task#47: $.AuthenticationConfiguration.SecretArn.Required expected True, got False; $.ConnectionOptions.API_VERSION.AllowedValues[0].Description missing (expected 'Zendesk v2 API version.'); $.ConnectionOptions.ENTITY_NAME.Validations[0] extra (emulator added {'ValidationType': 'REGEX', 'Patterns': ['^[A-Za-z0-9_][A-Za-z0-9_./-]*$']}).
- 04#task#48: $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.AllowedValues[1..4] missing (expected the EUROPE/INDIA/AUSTRALIA/JAPAN endpoints); .AuthorizationCodeUrl.PropertyType expected 'USER_INPUT', got 'READ_ONLY'; the same for TokenUrl.
- 04#task#49: $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Validations[0] missing (expected the '^https:\\/\\/zoom\\.us\\/oauth\\/authorize$' REGEX); .TokenUrl.Required expected True, got False; .Scope.PropertyType expected 'READ_ONLY', got 'USER_INPUT'.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay glue-catalog-describe-connection-type-01 step task#12 and glue-catalog-describe-connection-type-04 steps task#46, task#47, task#48 and task#49.
3. Diff each 200 DescribeConnectionType body against the recording: AthenaConnectionProperties / PythonConnectionProperties / SparkConnectionProperties / ComputeEnvironmentConfigurations.ATHENA are absent and the OAuth2 endpoint catalogs are collapsed to one invented value.
