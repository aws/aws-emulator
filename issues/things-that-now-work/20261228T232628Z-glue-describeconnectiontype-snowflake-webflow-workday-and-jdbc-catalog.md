Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-04
Issue-Step: task#16
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-04
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ComputeEnvironmentConfigurations.ATHENA.SupportedAuthenticationTypes[*]
Issue-Related: 20261221T213845Z-glue-describeconnectiontype-set-c-quickbooks-adyen-urban-airship.md
Issue-Related: 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md
Issue-Related: 20261225T234145Z-glue-describeconnectiontype-snowflake-stripe-woocommerce-and-polaris-catalogs-diverge.md
Issue-Related: 20261226T055430Z-glue-describeconnectiontype-set-l-salesforce-through-zendesk-connector.md
Issue-Related: 20261227T170335Z-glue-describeconnectiontype-serves-a-generic-template-for-the.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-athena-spark-and-capabilities-metadata-diverge.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-authentication-metadata-is-a-shared-template.md
Issue-Related: 20261228T085354Z-glue-describeconnectiontype-omits-restconfiguration-and-rewrites-the-rest.md
Issue-Related: 20261228T112612Z-glue-describeconnectiontype-set-n-jdbc-connectors-omit-athenaconnectionproperties.md
Issue-Related: 20261228T112612Z-glue-describeconnectiontype-set-n-oauth2-saas-connectors-answered.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-jdbc-connectors-misreport-athenaconnectionproperties-and-compute.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-set-01-saas-connectors-return-generic.md
Issue-Related: 20261228T130852Z-glue-describeconnectiontype-set-04-oauth2-connector-properties-diverge.md
Issue-Related: 20261228T182657Z-glue-describeconnectiontype-connection-property-athena-spark-and-entity.md
Issue-Related: 20261228T232628Z-glue-describeconnectiontype-jdbc-and-athena-connector-property-metadata.md
Issue-Related: 20261228T232628Z-glue-describeconnectiontype-rest-connectors-a-d-omit-restconfiguration.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 2b23a5692ae6dedc27ec4538746421a159300b9c

# glue DescribeConnectionType Snowflake, Webflow, Workday and JDBC catalog entries diverge structurally

> _Note: this issue was identified against the code base at commit `2b23a5692ae6dedc27ec4538746421a159300b9c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
4 net-new causes on DescribeConnectionType 200 responses, each omitting whole modelled members rather than only rewording them. The two open DescribeConnectionType issues (20261228T182657Z-glue-describeconnectiontype-connection-property-athena-spark-and-entity.md, 20261228T182657Z-glue-describeconnectiontype-oauth2-and-custom-auth-property-metadata.md) carry none of these replay keys.

Shared model context — Smithy: DescribeConnectionType returns Capabilities, ConnectionProperties/ConnectionOptions/PhysicalConnectionRequirements/AthenaConnectionProperties/PythonConnectionProperties/SparkConnectionProperties (PropertiesMap), AuthenticationConfiguration (AuthConfiguration), ComputeEnvironmentConfigurations and RestConfiguration. The per-connector contents are not modelled, so the recorded AWS body is the requirement (recorded behavior only).

Cause 1 of 4 — Webflow (REST). AWS: AuthenticationConfiguration.CustomAuthenticationProperties.accessToken (Format 'Bearer {value}', KeyOverride 'Authorization', PropertyLocation HEADER, PropertyType SECRET, Required true) and the same parameter under ConnectorAuthenticationConfiguration; ConnectionProperties.URL.DefaultValue 'https://api.webflow.com/v2' with PropertyType READ_ONLY, Description 'Url to be used for connecting to the REST Connection type.' and DisplayName 'Url'; SecretArn.Validations[0].Description 'Entry must be in IAM ARN format'; no ConnectionOptions.ENTITY_NAME validation; a connector-specific Description and a RestConfiguration. Emulator: accessToken absent and replaced by a generic {'Name':'api_key','PropertyLocation':'HEADER','PropertyType':'SECRET','Required':true}, URL USER_INPUT with no DefaultValue and the 'baseUrl ...'/'URL' wording, 'Entry must be in SecretsManager ARN format', an extra ENTITY_NAME REGEX validation, a generic Description and no RestConfiguration. Why: no Webflow entity is discoverable and the credential header is unknown. Fix: the DescribeConnectionType handler's per-connector catalog data and its RestConfiguration/ConnectorAuthenticationConfiguration serializer. Traces: glue-catalog-describe-connection-type-04#task#16.

Cause 2 of 4 — Snowflake. AWS: AuthenticationType.AllowedValues lead with KEY_PAIR ('KEY_PAIR Authentication', Value 'CUSTOM') and include a BASIC entry, with Capabilities.SupportedAuthenticationTypes carrying the third entry; OAuth2Properties publish AuthorizationCodeUrl (Phase AUTHENTICATION with its validation), a single AUTHORIZATION_CODE grant type, OAuthScopes, TokenUrl (with ConditionallyRequired entries) and USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET as recorded; AthenaConnectionProperties publish database_version and default_scale and keep disable_spill_encryption.DisplayName 'Disable Spill Encrpyiton' with no spill_bucket validation; the Spark environment publishes sfDatabase/sfSchema/autopushdown/dbtable/query options, ConnectionOptionNameOverrides.sfTimezone, ConnectionPropertyExclusions and the sfUrl/sfWarehouse name overrides; ConnectionProperties publish CATALOG_CASING_FILTER, CREDENTIAL_VENDING_MODE, JDBC_PARAMS, ROLE_ARN, SCHEMA, TABLE_DEPTH and WAREHOUSE, and the response carries ResourceTypes and Vendor. Emulator: BASIC is advertised first, KEY_PAIR is absent, CustomAuthenticationProperties is replaced, four generic OAuth2 grant types are offered, the Athena properties are missing (and the spelling 'corrected'), the Spark option/override set diverges, CATALOG_CASING_FILTER / CREDENTIAL_VENDING_MODE / JDBC_PARAMS / ROLE_ARN / ResourceTypes / Vendor are absent, and Capabilities.SupportsResourceRetrieval diverges. Why: a Snowflake connection cannot be created with the key-pair scheme AWS advertises. Fix: same connector catalog data plus the AuthConfiguration and ComputeEnvironmentConfigurations builders. Traces: glue-catalog-describe-connection-type-04#task#33.

Cause 3 of 4 — the JDBC connector at 04#task#35. AWS: AthenaConnectionProperties is returned in full (spill_prefix, spill_kms_key_id with its KMS-key REGEX, database_version, default_scale, disable_spill_encryption with its true/false AllowedValues) and ComputeEnvironmentConfigurations contains an ATHENA entry; Capabilities.SupportedComputeEnvironments[1] and the published DATABASE/ENFORCE_SSL/HOST/PORT/JDBC_PARAMS/ROLE_ARN/CATALOG_CASING_FILTER metadata and PythonConnectionProperties as recorded. Emulator: AthenaConnectionProperties and ComputeEnvironmentConfigurations.ATHENA are absent entirely, ENFORCE_SSL / JDBC_PARAMS / ROLE_ARN / CATALOG_CASING_FILTER / PythonConnectionProperties are missing, and the surviving properties are reworded. Why: the connector appears not to support the Athena compute environment at all. Fix: same connector catalog data and the AthenaConnectionProperties/ComputeEnvironmentConfigurations serializer. Traces: glue-catalog-describe-connection-type-04#task#35.

Cause 4 of 4 — the Workday Iceberg REST catalog (Polaris) at 04#task#45. AWS: OAuth2Properties.Authorization is a READ_ONLY, AUTHENTICATION-phase property with DefaultValue 'PLACE_HOLDER_FOR_NOW', Description 'Authorization header for Polaris token endpoint' and Updatable false; Polaris-Realm is published likewise; the grant-type list is the single published entry; USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.Description is 'OAuth2.0 client_secret of your Workday Tenant, used with the refresh token to obtain an access token.' with DisplayName 'User Managed Client Application Client Secret'; PRIVATE_KEY_PEM, USERNAME, REFRESH_TOKEN, CREDENTIAL_VENDING_MODE, CUSTOM_CERT_S3_LOCATION, PROXY_HOST/PROXY_PORT/PROXY_PROTOCOL, SOURCE_CATALOG_LIST, TENANT_ID, ROLE_ARN, Categories, Vendor and the Capabilities federation/data-operation flags are as recorded; Scope.Description uses AWS's typographic apostrophe ('they’re'). Emulator: Authorization is a CONNECTION_CREATION SECRET with no DefaultValue and a rewritten description, Polaris-Realm metadata diverges, the client-secret text and DisplayName are rewritten, the proxy/credential-vending/catalog-list properties and Vendor/Categories diverge, and Scope.Description uses a straight apostrophe. Why: the token exchange this catalog requires cannot be configured from the emulator's metadata. Fix: same connector catalog data and the OAuth2Properties builder. Traces: glue-catalog-describe-connection-type-04#task#45.

## Evidence
All four steps answer 200 with a diverging body.
Cause 1 (glue-catalog-describe-connection-type-04#task#16): $.AuthenticationConfiguration.CustomAuthenticationProperties.accessToken expected {'Format':'Bearer {value}','KeyOverride':'Authorization','PropertyLocation':'HEADER','PropertyType':'SECRET','Required':True,...}, got None; $.ConnectionProperties.URL.DefaultValue expected 'https://api.webflow.com/v2', got None; $.ConnectionProperties.URL.PropertyType expected 'READ_ONLY', got 'USER_INPUT'; $.RestConfiguration expected present, got None.
Cause 2 (task#33): $.AuthenticationConfiguration.AuthenticationType.AllowedValues[0].DisplayName expected 'KEY_PAIR', got 'Basic'; AllowedValues[0].Value expected 'CUSTOM', got 'BASIC'; AllowedValues[2] expected {'Description':'BASIC Authentication','DisplayName':'BASIC','Value':'BASIC'}, got None; $.AthenaConnectionProperties.database_version and .default_scale expected present, got None; $.AthenaConnectionProperties.disable_spill_encryption.DisplayName expected 'Disable Spill Encrpyiton', got 'Disable Spill Encryption'.
Cause 3 (task#35): $.AthenaConnectionProperties expected the full published map (spill_prefix, spill_kms_key_id, database_version, default_scale, disable_spill_encryption), got None; $.ComputeEnvironmentConfigurations.ATHENA expected present, got None.
Cause 4 (task#45): $.AuthenticationConfiguration.OAuth2Properties.Authorization.DefaultValue expected 'PLACE_HOLDER_FOR_NOW', got None; .Authorization.Phase expected 'AUTHENTICATION', got 'CONNECTION_CREATION'; .Authorization.PropertyType expected 'READ_ONLY', got 'SECRET'; .USER_MANAGED_CLIENT_APPLICATION_CLIENT_SECRET.DisplayName expected 'User Managed Client Application Client Secret', got 'User Managed Client Secret'.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay glue-catalog-describe-connection-type-04 step task#16 and the three steps in trace_ids; each issues POST / with X-Amz-Target AWSGlue.DescribeConnectionType and {"ConnectionType":"<that connector>"}.
3. Diff each 200 body against the recorded response: RestConfiguration, AthenaConnectionProperties, ComputeEnvironmentConfigurations.ATHENA, the connector's authentication parameters and the OAuth2 Authorization/Polaris-Realm properties are absent or re-authored.
