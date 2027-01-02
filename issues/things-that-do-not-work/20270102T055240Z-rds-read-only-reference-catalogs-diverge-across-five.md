Issue-Source: trace-sweep-divergence
Issue-Trace: rds-catalog-describe-db-major-engine-versions
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: rds-catalog-describe-db-major-engine-versions rds-catalog-describe-engine-default-parameters rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge rds-catalog-describe-orderable-db-instance-options-db-r5d-8xlarge-db-x2iedn-xlarge rds-catalog-describe-reserved-db-instances-offerings rds-catalog-describe-serverless-v2-platform-versions rds-option-group-mutation-envelopes
Issue-Shape-Id: com.amazonaws.rds#AmazonRDSv19
Issue-Key: rds|DescribeDBMajorEngineVersions|2xx->2xx|$.DescribeDBMajorEngineVersionsResponse.DescribeDBMajorEngineVersionsResult.DBMajorEngineVersions.DBMajorEngineVersion[*]
Issue-Key: rds|DescribeEngineDefaultParameters|2xx->2xx|$.DescribeEngineDefaultParametersResponse.DescribeEngineDefaultParametersResult.EngineDefaults.Parameters.Parameter[*]
Issue-Key: rds|DescribeOrderableDBInstanceOptions|2xx->2xx|$.DescribeOrderableDBInstanceOptionsResponse.DescribeOrderableDBInstanceOptionsResult.OrderableDBInstanceOptions.OrderableDBInstanceOption[*]
Issue-Key: rds|DescribeReservedDBInstancesOfferings|2xx->2xx|$.DescribeReservedDBInstancesOfferingsResponse.DescribeReservedDBInstancesOfferingsResult.ReservedDBInstancesOfferings.ReservedDBInstancesOffering[*]
Issue-Key: rds|DescribeServerlessV2PlatformVersions|2xx->2xx|$.DescribeServerlessV2PlatformVersionsResponse.DescribeServerlessV2PlatformVersionsResult.ServerlessV2PlatformVersions.member[*]
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].Description
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].MinimumRequiredMinorEngineVersion
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].AllowedValues
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].ApplyType
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].DefaultValue
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].IsModifiable
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].SettingDescription
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].OptionGroupOptionSettings.OptionGroupOptionSetting[*].SettingName
Issue-Key: rds|DescribeOptionGroupOptions|2xx->2xx|$.DescribeOptionGroupOptionsResponse.DescribeOptionGroupOptionsResult.OptionGroupOptions.OptionGroupOption[*].RebootType
Issue-Finder-Service: com.amazonaws.rds#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.rds#AmazonRDSv19
Issue-Commit: 5d7aa91277d427f19c800c86c17cacf6e3c92933

# rds read-only reference catalogs diverge across five describes (9 causes)

> _Note: this issue was identified against the code base at commit `5d7aa91277d427f19c800c86c17cacf6e3c92933`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDBMajorEngineVersions

## Description
NINE net-new root causes in the rds crate's published READ-ONLY reference catalogs. Every one of them is a 200-vs-200 body divergence: the emulator answers the describe, but the rows it serves are emulator-authored instead of the catalog AWS publishes. All nine were reported by the wire replay as neither ALREADY FILED nor OWNED by an open issue. A fixer MUST close all NINE causes below before submitting; each names its own fixture and step.

Cause 1 of 9: DescribeDBMajorEngineVersions serves the wrong engine set and drops every lifecycle record.
AWS: Smithy (services/service-com-amazonaws-rds-amazonrdsv19/smithy-model/com-amazonaws-rds-amazonrdsv19.json) DescribeDBMajorEngineVersions -> DescribeDBMajorEngineVersionsResponse{DBMajorEngineVersions: DBMajorEngineVersionsList, Marker}, no modeled errors, paginated (Marker/MaxRecords @range 20..100). Recorded behavior: the response lists one DBMajorEngineVersion per (Engine, MajorEngineVersion) pair of the real RDS catalog — e.g. aurora-postgresql major versions 11, 12 and 13 — and each entry carries a populated SupportedEngineLifecycles list whose SupportedEngineLifecycle members name LifecycleSupportName 'open-source-rds-standard-support' and 'open-source-rds-extended-support' with their LifecycleSupportStartDate/LifecycleSupportEndDate.
Emulator: at those positions it serves entirely different engines (custom-sqlserver-se 16.00, custom-sqlserver-web 15.00, ...) and every served entry has SupportedEngineLifecycles serialized as the empty string, i.e. no lifecycle rows at all.
Why: a client that reads the major-engine-version catalog to decide which major version to target, or to surface standard- vs extended-support windows, sees engines that are not in the catalog it asked about and no support dates at all, so support-window logic silently has nothing to evaluate.
Fix: the rds crate's static DBMajorEngineVersions catalog table and the DescribeDBMajorEngineVersions handler that serializes SupportedEngineLifecycles.
Traces: rds-catalog-describe-db-major-engine-versions#task#1.

Cause 2 of 9: DescribeEngineDefaultParameters serves an emulator-authored default-parameter table.
AWS: Smithy binds DescribeEngineDefaultParameters to an EngineDefaults envelope whose Parameters.Parameter members carry ParameterName, ParameterValue, Description, Source, ApplyType, DataType, AllowedValues, IsModifiable and (only where the engine sets one) MinimumEngineVersion. Recorded behavior: for the recorded parameter-group family the engine-default rows carry the engine's own metadata — e.g. allow_alter_system with ParameterValue '0', IsModifiable 'false' and NO MinimumEngineVersion; archive_library with ApplyType 'dynamic', Source 'system', ParameterValue 'rds_archive', Description 'sets the location of the archive library'; archive_mode with ApplyType 'dynamic', Source 'system', ParameterValue 'on', Description 'enables archiving; off, on, or always'.
Emulator: the same rows carry different values and different metadata — allow_alter_system ParameterValue '1', IsModifiable 'true', MinimumEngineVersion '17'; archive_library ApplyType 'static', no ParameterValue, MinimumEngineVersion '15', Description 'Sets the library that will be called to archive a WAL file.'; archive_mode ApplyType 'static', AllowedValues 'always,on,off', Description 'Allows archiving of WAL files using archive_command.'. The divergence spans several hundred Parameter indexes in the one response.
Why: a client that reads engine defaults to compute a drift report, to decide whether a parameter is modifiable, or to pick a value inside AllowedValues, gets the wrong default, the wrong modifiability and the wrong apply semantics — so a parameter-group it builds from the defaults does not match what the engine would actually accept.
Fix: the rds crate's engine-default parameter catalog data backing the DescribeEngineDefaultParameters handler.
Traces: rds-catalog-describe-engine-default-parameters#task#1.

Cause 3 of 9: DescribeOrderableDBInstanceOptions rows omit the modeled capability members (gp2 rows).
AWS: OrderableDBInstanceOption members include OutpostCapable, SupportsAdditionalStorageVolumes, SupportsGlobalDatabases, SupportsClusters, SupportsHttpEndpoint, SupportedActivityStreamModes, SupportsOptimizedReads, SupportsOptimizedWrites, SupportsKerberosAuthentication, SupportsStorageAutoscaling, SupportedNetworkTypes, AvailableProcessorFeatures, RequiresCustomProcessorFeatures and SupportsDedicatedLogVolume alongside the class/engine/storage members. Recorded behavior: every returned option row carries that full member set (for the recorded mysql gp2 rows: OutpostCapable, SupportsOptimizedWrites 'true', SupportsKerberosAuthentication 'true', SupportsStorageAutoscaling 'true', SupportedNetworkTypes member list ['IPV4','DUAL'], RequiresCustomProcessorFeatures 'false', SupportsDedicatedLogVolume 'false', SupportsClusters/SupportsGlobalDatabases/SupportsHttpEndpoint/SupportsOptimizedReads/SupportsAdditionalStorageVolumes).
Emulator: the row stops after the legacy subset (Engine, EngineVersion, DBInstanceClass, LicenseModel, AvailabilityZones, MultiAZCapable, ReadReplicaCapable, Vpc, SupportsStorageEncryption, StorageType, SupportsIops, SupportsStorageThroughput, SupportsEnhancedMonitoring, SupportsIAMDatabaseAuthentication, SupportsPerformanceInsights, Min/MaxStorageSize, AvailableProcessorFeatures) and omits the capability members above. 104 replayed steps share this cluster.
Why: a client that filters orderable options on SupportedNetworkTypes, SupportsOptimizedWrites, SupportsDedicatedLogVolume or OutpostCapable before calling CreateDBInstance reads an absent member as 'unsupported' and rejects a class AWS would accept.
Fix: the OrderableDBInstanceOption serializer/row builder in the rds crate's orderable-options catalog.
Traces: rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge#task#17.

Cause 4 of 9: the same omission on the Outpost-capable rows.
AWS: as Cause 3; the recorded rows for these classes additionally report OutpostCapable 'true'.
Emulator: the member set is again truncated to the legacy subset, so OutpostCapable is absent entirely and no row can be recognized as Outpost-capable. 18 replayed steps share this cluster.
Why: an Outpost-targeting client finds no orderable class at all, because the member that marks a class Outpost-capable is never serialized.
Fix: same component as Cause 3 — the OrderableDBInstanceOption row builder, for the Outpost-capable class rows.
Traces: rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge#task#82.

Cause 5 of 9: provisioned-IOPS (io1) orderable rows omit the IOPS-ratio members.
AWS: an io1 OrderableDBInstanceOption row reports MinIopsPerDbInstance, MaxIopsPerDbInstance, MinIopsPerGib and MaxIopsPerGib in addition to the capability members of Cause 3 (recorded: SupportsIops 'true', StorageType 'io1', MinStorageSize '100').
Emulator: the io1 row carries StorageType 'io1' and SupportsIops 'true' but none of the four IOPS-ratio members, and again none of the capability members. 27 replayed steps share this cluster.
Why: a client sizing provisioned IOPS cannot validate its requested Iops against the class's per-instance or per-GiB bounds, so it submits a CreateDBInstance that AWS would have let it pre-check.
Fix: same component as Cause 3, for io1/provisioned-IOPS rows.
Traces: rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge#task#91.

Cause 6 of 9: ReservedDBInstancesOfferingId is minted per boot instead of being a stable catalog identifier.
AWS: ReservedDBInstancesOffering.ReservedDBInstancesOfferingId identifies a row of the published reserved-instance offering catalog; the recording asserts it literally (unstable values in this corpus are recorded as '<shaped-not-asserted>', this one is not), i.e. the identifier is part of the catalog, not of the run.
Emulator: every offering row carries a freshly generated UUID (the aurora-mysql db.r5.large 'Partial Upfront' row answered with a different id than the recorded catalog id while Duration, FixedPrice, UsagePrice, CurrencyCode, ProductDescription, OfferingType, MultiAZ and RecurringCharges all matched), so the id changes on every boot.
Why: a client that reads an offering id from the catalog and later passes it to PurchaseReservedDBInstancesOffering, or that caches offering ids, cannot resolve the same offering twice.
Fix: the reserved-DB-instance offering catalog table in the rds crate — offering ids must be fixed catalog data, not generated in the DescribeReservedDBInstancesOfferings handler.
Traces: rds-catalog-describe-reserved-db-instances-offerings#task#1.

Cause 7 of 9: the reserved-offering catalog omits the three-year duration rows.
AWS: for each (DBInstanceClass, ProductDescription, OfferingType) the catalog publishes both the 1-year (Duration 31536000) and the 3-year (Duration 94608000) offerings, each with its own FixedPrice (recorded mariadb db.r5.large 'All Upfront' 3-year: Duration '94608000', FixedPrice '2287.0', UsagePrice '0.0', RecurringChargeAmount '0.0').
Emulator: at that position it serves a 1-year row instead (Duration '31536000', FixedPrice '1132.0'), so the 3-year offerings are absent from the list entirely.
Why: a client comparing 1-year against 3-year reservations, or purchasing a 3-year term, finds no such offering and prices the reservation wrongly.
Fix: the reserved-DB-instance offering catalog rows (duration/price matrix) in the rds crate.
Traces: rds-catalog-describe-reserved-db-instances-offerings#task#3.

Cause 8 of 9: DescribeServerlessV2PlatformVersions omits the neptune platform versions and duplicates docdb rows in their place.
AWS: Smithy DescribeServerlessV2PlatformVersions -> ServerlessV2PlatformVersionsMessage{ServerlessV2PlatformVersions, Marker}, no modeled errors. Recorded behavior: the list carries a member per (Engine, ServerlessV2PlatformVersion) pair, including neptune rows whose ServerlessV2FeaturesSupport is MinCapacity '1.0' / MaxCapacity '128.0' and whose ServerlessV2PlatformVersionDescription is phrased in NCUs (e.g. 'Version 4 offering scaling up to 128 NCUs', IsDefault 'true' on the default version).
Emulator: those positions hold docdb rows instead ('Version 2 offering scaling up to 256 DCUs', MinCapacity '0.5' / MaxCapacity '256.0', IsDefault 'false'); the replay reports the neptune members as both missing and the docdb members as extra at the same indexes, so no neptune platform version is served at all.
Why: a client choosing a Serverless v2 platform version for a neptune cluster, or reading the engine's capacity bounds, gets docdb's DCU bounds or nothing, and cannot identify the default version for its engine.
Fix: the serverless-v2 platform-version catalog table in the rds crate (per-engine rows and the IsDefault flag) behind the DescribeServerlessV2PlatformVersions handler.
Traces: rds-catalog-describe-serverless-v2-platform-versions#task#1.

Cause 9 of 9: DescribeOptionGroupOptions serves emulator-authored option settings.
AWS: each OptionGroupOption reports MinimumRequiredMinorEngineVersion, RebootType and an OptionGroupOptionSettings list in which every OptionGroupOptionSetting carries SettingName, SettingDescription, ApplyType, DefaultValue, AllowedValues and IsModifiable as the engine publishes them. Recorded behavior for the audit-plugin option: setting index 2 is SettingName 'SERVER_AUDIT_EXCL_USERS', ApplyType 'DYNAMIC', IsModifiable 'true', SettingDescription 'Exclude specified users'; index 3 is 'SERVER_AUDIT_FILE_ROTATE_SIZE' with AllowedValues '1-1000000000' and SettingDescription 'Size limit of a log file before rotating'.
Emulator: index 2 is 'SERVER_AUDIT' (ApplyType 'STATIC', IsModifiable 'false', SettingDescription 'This setting is enabled for security and ensures that the plugin cannot be uninstalled at runtime') and index 3 is 'SERVER_AUDIT_QUERY_LOG_LIMIT' with AllowedValues '0-2147483647'; the divergence continues across settings 4-13 of options [0] and [1] and also covers MinimumRequiredMinorEngineVersion and RebootType.
Why: a client that reads the option catalog to build an OptionGroup (which settings exist, which are modifiable, which values are allowed, whether applying the option needs a reboot) composes a ModifyOptionGroup request against settings AWS does not have, and never sees the settings it does have.
Fix: the option-group-option catalog table (per-option settings, MinimumRequiredMinorEngineVersion, RebootType) backing the DescribeOptionGroupOptions handler in the rds crate.
Traces: rds-option-group-mutation-envelopes#task#4.

Not already covered: the resolved issue 20261224T085654Z-rds-published-read-only-catalogs-serve-emulator-authored.md covered an earlier round of these catalogs and is in the resolved folder, so it covers none of these failures; the open catalog issues for other front doors (20261227T101914Z-neptune-reference-catalogs-diverge-from-the-rds-front.md, 20261230T211035Z-docdb-catalogue-reports-diverge-from-the-rds-front.md) are filed against the neptune and docdb services and their replay keys do not carry any of the nine fixtures/steps above.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 1609 steps, 207 mismatched). All nine clusters are verdict=mismatch, service=rds, stub_path empty, owned_by empty.

1) rds-catalog-describe-db-major-engine-versions#task#1 — status 200 expected, 200 got. $.DescribeDBMajorEngineVersionsResponse.DescribeDBMajorEngineVersionsResult.DBMajorEngineVersions.DBMajorEngineVersion[13]: expected {'Engine': 'aurora-postgresql', 'MajorEngineVersion': '11', 'SupportedEngineLifecycles': {'SupportedEngineLifecycle': [{'LifecycleSupportName': 'open-source-rds-standard-support', ...}, {'LifecycleSupportName': 'open-source-rds-extended-support', ...}]}}, got {'Engine': 'custom-sqlserver-se', 'MajorEngineVersion': '16.00', 'SupportedEngineLifecycles': ''}; same shape of divergence at indexes 3..57 (40 keys).

2) rds-catalog-describe-engine-default-parameters#task#1 — Parameter[0] allow_alter_system: expected ParameterValue '0', IsModifiable 'false' (no MinimumEngineVersion), got ParameterValue '1', IsModifiable 'true', MinimumEngineVersion '17'. Parameter[2] archive_library: expected ApplyType 'dynamic', ParameterValue 'rds_archive', Description 'sets the location of the archive library', got ApplyType 'static', no ParameterValue, MinimumEngineVersion '15'. Parameter[3] archive_mode: expected ApplyType 'dynamic', Description 'enables archiving; off, on, or always', got ApplyType 'static', AllowedValues 'always,on,off'. Several hundred Parameter indexes diverge in the one response.

3) rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge#task#17 (104 affected steps) — OrderableDBInstanceOption[0] (mysql 8.4.9, gp2): expected row carries OutpostCapable, SupportsAdditionalStorageVolumes, SupportsGlobalDatabases, SupportsClusters, SupportsHttpEndpoint, SupportedActivityStreamModes, SupportsOptimizedReads, SupportsOptimizedWrites, SupportsKerberosAuthentication, SupportsStorageAutoscaling, SupportedNetworkTypes {member: [IPV4, DUAL]}, RequiresCustomProcessorFeatures, SupportsDedicatedLogVolume; the served row ends after the legacy subset and omits all of them.

4) ...#task#82 (18 affected steps) — same omission on rows the recording reports with OutpostCapable 'true'.

5) ...#task#91 (27 affected steps) — io1 row: expected MinIopsPerDbInstance '1000', MaxIopsPerDbInstance '80000', MinIopsPerGib '0.5', MaxIopsPerGib '50.0', SupportsDedicatedLogVolume 'true'; served row has none of these.

6) rds-catalog-describe-reserved-db-instances-offerings#task#1 (4 affected steps) — ReservedDBInstancesOffering[0]: every field matches except ReservedDBInstancesOfferingId, which the emulator mints fresh (recorded catalog id vs a per-boot UUID); same for [1]..[23].

7) rds-catalog-describe-reserved-db-instances-offerings#task#3 (3 affected steps) — ReservedDBInstancesOffering[1] (mariadb db.r5.large, All Upfront): expected Duration '94608000' / FixedPrice '2287.0', got Duration '31536000' / FixedPrice '1132.0'.

8) rds-catalog-describe-serverless-v2-platform-versions#task#1 — ServerlessV2PlatformVersions.member[10]: expected {'Engine': 'neptune', 'ServerlessV2PlatformVersion': '4', 'IsDefault': 'true', 'ServerlessV2PlatformVersionDescription': 'Version 4 offering scaling up to 128 NCUs', 'ServerlessV2FeaturesSupport': {'MinCapacity': '1.0', 'MaxCapacity': '128.0'}}, got {'Engine': 'docdb', 'ServerlessV2PlatformVersion': '2', 'ServerlessV2PlatformVersionDescription': 'Version 2 offering scaling up to 256 DCUs', 'ServerlessV2FeaturesSupport': {'MinCapacity': '0.5', 'MaxCapacity': '256.0'}, 'IsDefault': 'false'}; reported as both missing and extra at members[10]..[15].

9) rds-option-group-mutation-envelopes#task#4 — OptionGroupOption[0].OptionGroupOptionSettings.OptionGroupOptionSetting[2].SettingName: expected 'SERVER_AUDIT_EXCL_USERS', got 'SERVER_AUDIT'; .ApplyType expected 'DYNAMIC', got 'STATIC'; .IsModifiable expected 'true', got 'false'; .SettingDescription expected 'Exclude specified users', got 'This setting is enabled for security and ensures that the plugin cannot be uninstalled at runtime'. Setting[3].SettingName expected 'SERVER_AUDIT_FILE_ROTATE_SIZE', got 'SERVER_AUDIT_QUERY_LOG_LIMIT'; .AllowedValues expected '1-1000000000', got '0-2147483647'. Plus MinimumRequiredMinorEngineVersion and RebootType on options [0] and [1].

Note: engine/class/version names and prices quoted above are the recorded catalog's contents used as examples; the requirement is that the emulator serve the engine's published catalog rows and the full modeled member set, not these particular literals.

## Steps to Reproduce
1. git clone the repo, build and boot the emulator from this checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus), or replay the individual fixtures named below.
3. rds-catalog-describe-db-major-engine-versions step task#1: call DescribeDBMajorEngineVersions and compare each DBMajorEngineVersion's Engine/MajorEngineVersion pair and its SupportedEngineLifecycles list against the recorded response.
4. rds-catalog-describe-engine-default-parameters step task#1: call DescribeEngineDefaultParameters for the recorded DBParameterGroupFamily and compare ParameterValue/ApplyType/IsModifiable/Description/MinimumEngineVersion per ParameterName.
5. rds-catalog-describe-orderable-db-instance-options-db-c6gd-12xlarge-db-r5d-4xlarge steps task#17, task#82 and task#91: call DescribeOrderableDBInstanceOptions for the recorded engine/class filters and check that each row carries the modeled capability members (OutpostCapable, SupportsOptimizedWrites, SupportsKerberosAuthentication, SupportsStorageAutoscaling, SupportedNetworkTypes, RequiresCustomProcessorFeatures, SupportsDedicatedLogVolume, SupportsClusters, SupportsGlobalDatabases, SupportsHttpEndpoint, SupportsOptimizedReads, SupportsAdditionalStorageVolumes, SupportedActivityStreamModes) and, on io1 rows, the four IOPS-ratio members.
6. rds-catalog-describe-reserved-db-instances-offerings steps task#1 and task#3: call DescribeReservedDBInstancesOfferings twice across a reboot — the ReservedDBInstancesOfferingId values must be identical and must match the catalog — and check that both Duration 31536000 and Duration 94608000 offerings are present for each class/product/offering-type.
7. rds-catalog-describe-serverless-v2-platform-versions step task#1: call DescribeServerlessV2PlatformVersions and check that every engine's platform versions (including neptune, with its NCU capacity bounds and its IsDefault row) are present exactly once.
8. rds-option-group-mutation-envelopes step task#4: call DescribeOptionGroupOptions for the recorded engine/major version and compare each OptionGroupOptionSetting's SettingName/SettingDescription/ApplyType/DefaultValue/AllowedValues/IsModifiable, plus MinimumRequiredMinorEngineVersion and RebootType.
