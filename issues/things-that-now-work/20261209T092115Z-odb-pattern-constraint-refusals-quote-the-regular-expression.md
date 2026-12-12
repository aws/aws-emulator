Issue-Source: trace-sweep-divergence
Issue-Trace: odb-database-and-server-lookups-reject-malformed-ids
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: odb-database-and-server-lookups-reject-malformed-ids odb-get-autonomous-database-id-constraints odb-exadata-infrastructure-requests-reject-malformed-ids odb-get-exadb-vm-cluster-invalid-id-pattern odb-get-exascale-storage-vault-invalid-id-pattern odb-network-and-peering-requests-reject-malformed-input
Issue-Shape-Id: com.amazonaws.odb#Odb
Issue-Key: odb|GetAutonomousDatabase|4xx->4xx|$.message
Issue-Key: odb|GetCloudExadataInfrastructureUnallocatedResources|4xx->4xx|$.message
Issue-Key: odb|DeleteCloudExadataInfrastructure|4xx->4xx|$.message
Issue-Key: odb|GetExadbVmCluster|4xx->4xx|$.message
Issue-Key: odb|GetExascaleDbStorageVault|4xx->4xx|$.message
Issue-Key: odb|GetOdbPeeringConnection|4xx->4xx|$.message
Issue-Commit: 2e7e466d433060585e16a01326de041d1f31e661

# odb pattern-constraint refusals quote the regular expression with the ^ and $ anchors AWS strips

> _Note: this issue was identified against the code base at commit `2e7e466d433060585e16a01326de041d1f31e661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAutonomousDatabase

## Description
6 causes. odb refuses a resource identifier that fails its @pattern with the right class and status (HTTP 400 / ValidationException), but the clause quotes the pattern in the model's anchored form. AWS renders the pattern with its leading ^ and trailing $ removed; the emulator reproduces the model string verbatim, anchors included. The same clusters also carry the two other renderer faults: the rejected value is interpolated into a clause AWS keeps value-free, and the preamble's noun is inflected.

AWS: Smithy com.amazonaws.odb#ValidationException (errorKind client, httpError 400). Constraint cited: com.amazonaws.odb#ResourceIdOrArn @length {min:6,max:2048} @pattern "^(arn:(?:aws|aws-cn|aws-us-gov|aws-iso-{0,1}[a-z]{0,1}):[a-z0-9-]+:[a-z0-9-]*:[0-9]+:[a-z0-9-]+/[a-zA-Z0-9_~.-]{6,64}|[a-zA-Z0-9_~.-]{6,64})$" — the target of GetAutonomousDatabase.autonomousDatabaseId, GetCloudExadataInfrastructureUnallocatedResources/DeleteCloudExadataInfrastructure.cloudExadataInfrastructureId, GetExadbVmCluster.exadbVmClusterId, GetExascaleDbStorageVault.exascaleDbStorageVaultId and GetOdbPeeringConnection.odbPeeringConnectionId. Recorded AWS message template: "<N> validation error(s) detected: Value at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>". Fixed text: "validation error(s) detected: ", "Value at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ". Variable parts: <N> (clause count), <member> (the member name from the request), <pattern> (the member's modelled @pattern with the ^ and $ anchors stripped). Recorded status 400, error ValidationException.
Emulator: emits "<N> validation error detected: Value '<rejected value>' at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: ^<pattern>$" — anchors retained, value interpolated, preamble inflected.
Why: a client that compares the quoted pattern against the one it holds (from the SDK model, or from an earlier AWS response) sees a different string, so the refusal is not recognised as the modelled pattern violation; and the emulator's body echoes the caller's identifier, which AWS's does not.
Fix: the shared Smithy constraint-validation message renderer the odb crate's generated input validation dispatches into. When formatting a @pattern clause, strip a leading ^ and a trailing $ from the modelled pattern before interpolating it, drop the rejected-value fragment, and emit the literal "validation error(s) detected".

Cause 1 of 6: GetAutonomousDatabase, autonomousDatabaseId fails the ResourceIdOrArn @pattern. Fixture odb-database-and-server-lookups-reject-malformed-ids, step task#1.
Cause 2 of 6: GetCloudExadataInfrastructureUnallocatedResources, cloudExadataInfrastructureId fails the @pattern. Fixture odb-exadata-infrastructure-requests-reject-malformed-ids, step task#3.
Cause 3 of 6: DeleteCloudExadataInfrastructure, cloudExadataInfrastructureId fails the @pattern. Fixture odb-exadata-infrastructure-requests-reject-malformed-ids, step task#5.
Cause 4 of 6: GetExadbVmCluster, exadbVmClusterId fails the @pattern. Fixture odb-get-exadb-vm-cluster-invalid-id-pattern, step task#1.
Cause 5 of 6: GetExascaleDbStorageVault, exascaleDbStorageVaultId fails the @pattern. Fixture odb-get-exascale-storage-vault-invalid-id-pattern, step task#1.
Cause 6 of 6: GetOdbPeeringConnection, odbPeeringConnectionId fails the @pattern. Fixture odb-network-and-peering-requests-reject-malformed-input, step task#4.

## Evidence
All six: expected status 400, actual status 400; divergence confined to $.message.

Representative (GetAutonomousDatabase, odb-database-and-server-lookups-reject-malformed-ids#task#1):
  expected: "1 validation error(s) detected: Value at 'autonomousDatabaseId' failed to satisfy constraint: Member must satisfy regular expression pattern: (arn:(?:aws|aws-cn|aws-us-gov|aws-iso-{0,1}[a-z]{0,1}):[a-z0-9-]+:[a-z0-9-]*:[0-9]+:[a-z0-9-]+/[a-zA-Z0-9_~.-]{6,64}|[a-zA-Z0-9_~.-]{6,64})"
  actual:   "1 validation error detected: Value 'adb:db:01' at 'autonomousDatabaseId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^(arn:(?:aws|aws-cn|aws-us-gov|aws-iso-{0,1}[a-z]{0,1}):[a-z0-9-]+:[a-z0-9-]*:[0-9]+:[a-z0-9-]+/[a-zA-Z0-9_~.-]{6,64}|[a-zA-Z0-9_~.-]{6,64})$"

Three edits present in every one of the six clusters: the inflected preamble, the inserted "'<rejected value>' " fragment, and the ^...$ anchors around the quoted pattern. The pattern body itself matches the model exactly. Smithy citation: com.amazonaws.odb#ResourceIdOrArn pattern (anchored in the model), ValidationException httpError 400.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the odb wire corpus.
2. Call GetAutonomousDatabase with autonomousDatabaseId set to a 6+ character value containing a character the ResourceIdOrArn pattern disallows (e.g. a colon).
3. Observe the HTTP 400 ValidationException message quotes the pattern as "^(arn:...)$" where AWS quotes "(arn:...)" without the anchors, and prefixes "Value '<the rejected id>' at" where AWS writes "Value at".
4. Repeat for the other five operations/fixtures under Traces, each with a pattern-violating identifier.
