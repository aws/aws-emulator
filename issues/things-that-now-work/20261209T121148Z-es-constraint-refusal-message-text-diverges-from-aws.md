Issue-Source: trace-sweep-divergence
Issue-Trace: associate-packages-prerequisite-id-pattern
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: associate-packages-prerequisite-id-pattern describe-inbound-connections-filter-name-length-bounds es-authorize-vpc-endpoint-access-supported-regions-grammar opensearch-deregister-capability-application-id-charset opensearch-put-default-application-setting-arn-pattern-edge opensearch-list-domain-maintenances-enum-edges start-domain-maintenance-action-enum-edge
Issue-Shape-Id: com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Key: es|AssociatePackages|4xx->4xx|$.message
Issue-Key: es|DescribeInboundConnections|4xx->4xx|$.message
Issue-Key: es|AuthorizeVpcEndpointAccess|4xx->4xx|$.message
Issue-Key: es|DeregisterCapability|4xx->4xx|$.message
Issue-Key: es|PutDefaultApplicationSetting|4xx->4xx|$.message
Issue-Key: es|ListDomainMaintenances|4xx->4xx|$.message
Issue-Key: es|StartDomainMaintenance|4xx->4xx|$.message
Issue-Commit: dd178cfefd033fb2abfbb5e5385601d1d190e8a2

# es: constraint-refusal message text diverges from AWS across seven validation paths

> _Note: this issue was identified against the code base at commit `dd178cfefd033fb2abfbb5e5385601d1d190e8a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssociatePackages

## Description
Seven es validation paths answer the right status (400) and the right error code (ValidationException) but render the `message` differently from AWS. AWS's ValidationException message is a template: the fixed text is "<N> validation error(s) detected: Value '<value>' at '<member path>' failed to satisfy constraint: " followed by the constraint clause(s); the variable parts are the offending value and the member path, both taken from the request, and the limits/pattern/enum set, which come from the model. The emulator reproduces the frame but gets the clause content wrong in six distinguishable ways. 7 causes.

Cause 1 of 7 — AssociatePackages, prerequisite package id list.
AWS: Smithy: AssociatePackages input PackageList -> PackageDetailsForAssociation.PrerequisitePackageIDList, member target PackageID @pattern ^([FG][0-9]+)$|^(pkg-[a-f0-9]+)$; the recorded refusal additionally reports the member's length bounds (recorded behavior only: @length 1..70). AWS answers 400 ValidationException whose clause list is the WHOLE set of violated-and-declared member constraints, in the order [Member must have length less than or equal to 70, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: <pattern>].
Emulator: same status and code, but the bracketed clause list contains ONLY the pattern clause; both length clauses are dropped.
Why: a client that parses the clause list to tell the caller which bound was breached sees no length rule at all, so it reports a pattern problem for an id that is also out of length range.
Fix: the shared constraint-violation message builder used by the es request-validation layer — it must emit every declared member constraint for the list-member shape, not only the clause that tripped.
Traces: associate-packages-prerequisite-id-pattern#task#1 (and #task#2).

Cause 2 of 7 — DescribeInboundConnections, filter name.
AWS: Smithy: DescribeInboundConnections.Filters -> Filter.Name @length min 1 @pattern [a-zA-Z0-9\-\_\.]+. For an empty filter name AWS answers 400 with TWO errors, each quoting the offending value, pattern clause FIRST then the length clause: "2 validation errors detected: Value '' at 'filters.1.member.name' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9\-\_\.]+; Value '' at 'filters.1.member.name' failed to satisfy constraint: Member must have length greater than or equal to 1".
Emulator: omits the quoted value entirely ("Value at 'filters.1.member.name'" with no ''), and emits the length clause before the pattern clause.
Why: the value is the part of the message that identifies WHICH input was rejected; dropping it makes a multi-element refusal unattributable, and the swapped order breaks any consumer matching on the first reported error.
Fix: the same message builder — an empty string must still be rendered as '' and the clause order must follow AWS's (pattern before length).
Traces: describe-inbound-connections-filter-name-length-bounds#task#4.

Cause 3 of 7 — AuthorizeVpcEndpointAccess, serviceOptions.supportedRegions.
AWS: Smithy: the supported-region list member carries @length 5..30 and @pattern [a-z][a-z0-9\-]+. AWS's clause list is [Member must have length less than or equal to 30, Member must have length greater than or equal to 5, Member must satisfy regular expression pattern: [a-z][a-z0-9\-]+].
Emulator: emits only the pattern clause.
Why: same consequence as cause 1 on a different member — the reported constraint set is incomplete.
Fix: the same message builder, list-member path.
Traces: es-authorize-vpc-endpoint-access-supported-regions-grammar#task#1 (and #task#2).

Cause 4 of 7 — DeregisterCapability, applicationId pattern text.
AWS: the refusal quotes the pattern AWS itself reports for that member, "Member must satisfy regular expression pattern: [a-z0-9]+" (recorded behavior only — the reported pattern is the service's, not the crate's own validator expression).
Emulator: quotes its own validator expression instead, "Member must satisfy regular expression pattern: [a-z0-9-]{3,30}".
Why: the pattern in the message is a contract a client can compile and pre-validate against; publishing a different expression makes client-side pre-validation reject inputs AWS accepts (and vice versa).
Fix: the applicationId validator in the DeregisterCapability handler's validation — carry the service's reported pattern string separately from the internal check.
Traces: opensearch-deregister-capability-application-id-charset#task#2.

Cause 5 of 7 — PutDefaultApplicationSetting, applicationArn pattern text.
AWS: Smithy: the applicationArn member's @pattern is ".*"; the recorded refusal quotes exactly "Member must satisfy regular expression pattern: .*".
Emulator: substitutes a hand-written ARN grammar, "Member must satisfy regular expression pattern: arn:aws[a-z\-]*:[a-z0-9-]+:[a-z0-9-]*:[0-9]+:[a-z0-9-]*/(.+)".
Why: as cause 4 — the published pattern is not the modeled one, so a client cannot reproduce the refusal.
Fix: PutDefaultApplicationSetting validation — report the modeled @pattern, keep the stricter ARN shape check as a separate rule with its own AWS message.
Traces: opensearch-put-default-application-setting-arn-pattern-edge#task#2.

Cause 6 of 7 — ListDomainMaintenances, action enum value set.
AWS: the recorded enum-value-set refusal lists four values: "Member must satisfy enum value set: [RESTART_DASHBOARD, RESTART_SEARCH_PROCESS, REPLACE_NODE, REBOOT_NODE]". Smithy: MaintenanceType on disk carries only [REBOOT_NODE, RESTART_SEARCH_PROCESS, RESTART_DASHBOARD], so REPLACE_NODE is recorded behavior only — the live service accepts and reports it.
Emulator: omits REPLACE_NODE from the published set.
Why: a client that reads the advertised set to build a picker never offers REPLACE_NODE, and a caller that sends it is refused by the emulator although AWS accepts it.
Fix: the MaintenanceType enum the es crate validates against (and the enum-set renderer), which must include REPLACE_NODE.
Traces: opensearch-list-domain-maintenances-enum-edges#task#1.

Cause 7 of 7 — StartDomainMaintenance, action enum value set.
AWS: same four-value set as cause 6, on StartDomainMaintenance.Action.
Emulator: same three-value set, REPLACE_NODE missing.
Why: as cause 6, on the write path — REPLACE_NODE maintenance cannot be started at all.
Fix: same enum source as cause 6; both the list and start handlers read it.
Traces: start-domain-maintenance-action-enum-edge#task#1 (and #task#2).

## Evidence
Cause 1: expected message clause list [Member must have length less than or equal to 70, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ^([FG][0-9]+)$|^(pkg-[a-f0-9]+)$]; actual [Member must satisfy regular expression pattern: ^([FG][0-9]+)$|^(pkg-[a-f0-9]+)$]. Status 400 both sides.
Cause 2: expected "2 validation errors detected: Value '' at 'filters.1.member.name' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9\-\_\.]+; Value '' at 'filters.1.member.name' failed to satisfy constraint: Member must have length greater than or equal to 1"; actual "2 validation errors detected: Value at 'filters.1.member.name' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'filters.1.member.name' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9\-\_\.]+".
Cause 3: expected clause list [Member must have length less than or equal to 30, Member must have length greater than or equal to 5, Member must satisfy regular expression pattern: [a-z][a-z0-9\-]+]; actual only the pattern clause.
Cause 4: expected "...Member must satisfy regular expression pattern: [a-z0-9]+"; actual "...Member must satisfy regular expression pattern: [a-z0-9-]{3,30}".
Cause 5: expected "...Member must satisfy regular expression pattern: .*"; actual "...Member must satisfy regular expression pattern: arn:aws[a-z\-]*:[a-z0-9-]+:[a-z0-9-]*:[0-9]+:[a-z0-9-]*/(.+)".
Cause 6/7: expected "Member must satisfy enum value set: [RESTART_DASHBOARD, RESTART_SEARCH_PROCESS, REPLACE_NODE, REBOOT_NODE]"; actual "[RESTART_DASHBOARD, RESTART_SEARCH_PROCESS, REBOOT_NODE]".

## Steps to Reproduce
Replay the wire corpus against the emulator and inspect the $.message of the 400 ValidationException on each listed step:
1. associate-packages-prerequisite-id-pattern#task#1 — AssociatePackages with prerequisitePackageIDList=["pkg-0A1B2C3D"].
2. describe-inbound-connections-filter-name-length-bounds#task#4 — DescribeInboundConnections with filters[0].name="".
3. es-authorize-vpc-endpoint-access-supported-regions-grammar#task#1 — AuthorizeVpcEndpointAccess with serviceOptions.supportedRegions=["9us-west-2"].
4. opensearch-deregister-capability-application-id-charset#task#2 — DeregisterCapability with applicationId="sim2real-appa048f55f94a".
5. opensearch-put-default-application-setting-arn-pattern-edge#task#2 — PutDefaultApplicationSetting with an applicationArn containing a newline.
6. opensearch-list-domain-maintenances-enum-edges#task#1 — ListDomainMaintenances with action="REBOOT_CLUSTER".
7. start-domain-maintenance-action-enum-edge#task#1 — StartDomainMaintenance with action="REBOOT_DOMAIN".
