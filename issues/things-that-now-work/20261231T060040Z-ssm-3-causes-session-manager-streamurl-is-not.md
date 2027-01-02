Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-session-resume-then-terminate-on-own-node
Issue-Step: task#15
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-session-resume-then-terminate-on-own-node ssm-catalog-list-documents
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|StartSession|2xx->2xx|$.StreamUrl
Issue-Key: ssm|ResumeSession|2xx->2xx|$.StreamUrl
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallDistributorPackageOnGcp"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallDistributorPackageOnGcp"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallDistributorPackageOnGcp-VerifyInstallation"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallDistributorPackageOnGcp-VerifyInstallation"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP-ApplyOSPolicy"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP-ApplyOSPolicy"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP-SetupAndActivation"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP-SetupAndActivation"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP-VerifyVMStatus"].Categories[*]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWS-InstallSSMAgentOnGCP-VerifyVMStatus"].CreatedDate
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSConformancePacks-SecurityAndGovernanceBestPracticesforAIMLSupportingInfrastructure"].DocumentVersion
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSConformancePacks-SecurityAndGovernanceBestPracticesforAmazonBedrock"].DocumentVersion
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSConformancePacks-SecurityAndGovernanceBestPracticesforAmazonSageMakerAI"].DocumentVersion
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSConformancePacks-SecurityAndGovernanceBestPracticesforSelfHostedAIML"].DocumentVersion
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-AWS-Managed-Microsoft-AD"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-AWS-Managed-Microsoft-AD-Existing-VPC"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-AWS-VPC"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-AmazonEKS"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-AmazonEKS-Existing-VPC"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-AD-Extend-OnPrem"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-AD-Extend-OnPrem-Existing-VPC"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-AD-SelfManaged"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-AD-SelfManaged-Existing-VPC"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-Exchange"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-IIS"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-IIS-Existing-VPC"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-RdGateway"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-RdGateway-Domain-Joined"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSQuickStarts-Microsoft-RdGateway-Existing-VPC"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSRefactorSpaces-CreateResources"]
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSSupport-CollectEKSLinuxNodeStatistics"].DocumentVersion
Issue-Key: ssm|ListDocuments|2xx->2xx|$.DocumentIdentifiers[Name="AWSSupport-TroubleshootMSKClusterConnection"].DocumentVersion
Issue-Related: 20261114T164648Z-ssm-2-net-new-causes-sendautomationsignal-stopstep-precondition.md
Issue-Related: 20261125T060148Z-ssm-seeded-patch-and-document-reference-catalogs-are.md
Issue-Related: 20261229T182053Z-ssm-reference-catalogs-and-parameter-path-pagination-diverge.md
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: d1761be237fb371a1dd5c6bdab011ef9dd3a1499

# ssm: 3 causes — Session Manager StreamUrl is not an AWS data-channel URL and the AWS-published document catalog is template-generated

> _Note: this issue was identified against the code base at commit `d1761be237fb371a1dd5c6bdab011ef9dd3a1499`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartSession

## Description
Three net-new root causes in the ssm emulator, replayed from the simparity-wire-aws-v1 wire corpus. The replay reports 23 divergence clusters for ssm; 20 are owned by open issues and are not repeated here. Exactly these three carry no owning issue (owned_by: []) and no stub (stub_path: ""), so each must be closed before this issue is submitted. In all three the emulator serves a value it authored itself where AWS's documented/published value belongs. Each cause is numbered and names its own fixture and step.

NOTE ON PRIOR ISSUES. Two RESOLVED issues describe this same family and do not cover these failures (a resolved issue never covers a failure, and the replay re-reports all three as divergent against this checkout): 20261227T161833Z-ssm-4-net-new-wire-causes-session-manager.md [fixed] and 20261222T170731Z-ssm-4-net-new-wire-divergences-listdocuments-catalog.md [fixed]. One OPEN issue, 20261229T182053Z-ssm-reference-catalogs-and-parameter-path-pagination-diverge.md, describes the ListDocuments catalog as its Cause 6, but its replay pointer names the fixture WITHOUT a step half (Issue-Trace-Ids: '... ssm-catalog-list-documents ...'), so the replay resolves no owner for this cluster and it comes back un-gated; Cause 3 below carries the fixture#step binding that issue is missing.

---

Cause 1 of 3: StartSession hands back a StreamUrl that is not in AWS's Session Manager data-channel format (fixture ssm-session-resume-then-terminate-on-own-node, step task#15, HTTP 200 vs 200).

  AWS: StartSession returns StartSessionResponse{SessionId, TokenValue, StreamUrl}. Smithy (com.amazonaws.ssm#AmazonSSM, StartSessionResponse$StreamUrl documentation) states the required template verbatim: "A URL back to SSM Agent on the managed node that the Session Manager client uses to send commands and receive output from the node. Format: wss://ssmmessages.<region>.amazonaws.com/v1/data-channel/<session-id>?stream=(input|output)", where "region represents the Region identifier for an Amazon Web Services Region supported by Amazon Web Services Systems Manager" and "session-id represents the ID of a Session Manager session, such as 1a2b3c4dEXAMPLE". The FIXED parts of that template are the wss:// scheme, the ssmmessages.<region>.amazonaws.com authority form, the /v1/data-channel/ path prefix and the ?stream=(input|output) query; the VARIABLE parts are the Region (from the request's resolved endpoint) and the session-id path segment, which is the SessionId this same response returns (Smithy: StartSessionResponse$SessionId @length 1..96). Any particular host, port, region or session id in a recording only fills that template and is not itself the requirement.

  Emulator: StreamUrl is served as wss://<emulator-host>:<port>/v1/data-channel/emulator-<uuid>?stream=input. Only the wss:// scheme, the /v1/data-channel/ prefix and the ?stream=input query survive: the authority is the emulator's own loopback host:port instead of the ssmmessages.<region>.amazonaws.com form, and the path segment where the SessionId belongs carries an emulator-internal 'emulator-<uuid>' handle. The announced authority is also not the address the emulator is reached on — the replay's own probe reports the data listener the corpus connected to, while the URL advertises a different port. Hypothesis: the session handler composes the URL from a separately bound websocket listener's address and from its internal session handle rather than from the request's resolved endpoint/Region and the SessionId it is about to return.

  Why: the Session Manager plugin/client takes StreamUrl verbatim and dials it to open the data channel. A client handed an authority it does not reach the service on cannot connect at all, and a client that reads the session id out of the URL path (or cross-checks it against the SessionId handed back beside it) gets a token that matches no session — so no interactive session, port forward or SSH-over-SSM tunnel can be established even though StartSession answered 200.

  Fix: the StartSession handler's response composition in the ssm crate — the component that builds StreamUrl. It must derive the URL from the request's resolved endpoint/Region and from the SessionId being returned, not from an internal listener address and an internal session handle.

  Traces: ssm-session-resume-then-terminate-on-own-node#task#15.

---

Cause 2 of 3: ResumeSession hands back the same non-AWS-shaped StreamUrl (fixture ssm-session-resume-then-terminate-on-own-node, step task#16, HTTP 200 vs 200).

  AWS: ResumeSession returns ResumeSessionResponse{SessionId, TokenValue, StreamUrl}, and Smithy's ResumeSessionResponse$StreamUrl documentation states the identical template: "Format: wss://ssmmessages.<region>.amazonaws.com/v1/data-channel/<session-id>?stream=(input|output)", with region the Region identifier and session-id "the ID of a Session Manager session". ResumeSession's input is SessionId (required, @length 1..96), so the session-id segment of a resumed session's URL is that same SessionId.

  Emulator: the resumed session's StreamUrl is served in the same emulator-local form as Cause 1 — wss://<emulator-host>:<port>/v1/data-channel/emulator-<uuid>?stream=input, byte-identical to the URL StartSession returned, including the internal handle rather than the SessionId the caller passed in. A resumed session is therefore as undialable as a newly started one.

  Why: reconnecting a disconnected session is the entire purpose of ResumeSession. A client that reconnects with the returned StreamUrl is pointed at an authority it does not reach the service on and at a path segment that is not the SessionId it asked to resume, so the reconnect fails and the session is unrecoverable from the client's side.

  Fix: the ResumeSession handler's response composition in the ssm crate — it must share one StreamUrl builder with StartSession (resolved endpoint/Region + the request's SessionId) instead of re-emitting the internal handle and the listener address.

  Traces: ssm-session-resume-then-terminate-on-own-node#task#16.

---

Cause 3 of 3: ListDocuments projects the AWS-published (Owner=Amazon) document catalog from one default template instead of from per-document published metadata (fixture ssm-catalog-list-documents, step task#1, HTTP 200 vs 200).

  AWS: ListDocuments returns DocumentIdentifiers, one com.amazonaws.ssm#DocumentIdentifier per visible document, and with no owner filter that set includes the AWS-published catalog. Smithy (shape DocumentIdentifier): CreatedDate -> DateTime timestamp ("The date the SSM document was created"); DocumentFormat -> enum DocumentFormat ("The document format, either JSON or YAML"); SchemaVersion -> DocumentSchemaVersion, pattern ^([0-9]+)\.([0-9]+)$; DocumentType -> enum DocumentType; TargetType -> @length 0..200, pattern ^\/[\w\.\-\:\/]*$; plus PlatformTypes, Author, DocumentVersion and ReviewStatus. The member Categories is NOT in the on-disk model, so for that member this is recorded behavior only: the recording shows AWS emitting Categories on the documents that carry them (e.g. ['InstanceManagement'] on AWS-AttachIAMToInstance, ['ApplicationManagement'] on AWS-ConfigureAWSPackage). The requirement is per-document: every row carries that document's OWN published metadata, so the catalog holds many distinct CreatedDate values, a mix of JSON and YAML DocumentFormat values, and the optional Categories/TargetType members only on the documents that have them. The individual epochs and document names in the recording fill that template; they are not the requirement.

  Emulator: every row is filled from one default template. CreatedDate is a single constant across several hundred AWS-* rows (1451606400, i.e. 2016-01-01T00:00:00Z, in this run), with a handful instead carrying the emulator's own seed instant (e.g. AWS-ConfigureAWSPackage at 1706038480.989 against a published 1509752027.349); DocumentFormat is reported 'JSON' for the many documents AWS publishes as 'YAML' (AWS-BulkResolveOpsItems, AWS-ChangeDDBRWCapacityMode, AWS-ConfigureCloudTrailLogging, AWS-ConfigureMaintenanceWindows, AWS-CreateRdsSnapshot, ... hundreds of rows); the optional Categories and TargetType members are omitted on documents that carry them (AWS-ConfigureCloudTrailLogging Categories ['ResourceManagement'], AWS-CopySnapshot TargetType) or carry a wrong element (AWS-ConfigureAWSPackage Categories[0] 'InstanceManagement' where AWS publishes 'ApplicationManagement'); and per-document SchemaVersion, DocumentType, PlatformTypes[n], Author and ReviewStatus are wrong on individual documents (AWS-ConfigureWindowsUpdate and AWS-InstallMissingWindowsUpdates SchemaVersion; AWS-InstallAmazonECSAgent and AWS-PasswordReset DocumentType and SchemaVersion; AWS-HelloWorldChangeTemplate Author/Description/ReviewStatus; PlatformTypes element lists on AWS-ConfigureKernelLivePatching, AWS-CreateDSManagementInstance, AWS-RunAnsiblePlaybook, AWS-RunSaltState, AWS-InstallSpecificWindowsUpdates). Catalog membership diverges too: the whole entry for AWS-ConfigureS3BucketPublicAccessBlock is reported divergent. One constant creation date across hundreds of documents is the giveaway that the rows are synthesised rather than served.

  Why: a client that selects or gates a runbook on catalog metadata selects wrong. Branching on DocumentFormat parses a YAML runbook as JSON; a console or deployment tool that groups runbooks by Categories or scopes them by TargetType sees neither member, so no document can be restricted to a resource type; a schema-version gate reads the wrong SchemaVersion and submits parameters the document cannot accept; a platform gate reads the wrong PlatformTypes and dispatches a Windows runbook to a Linux node; and any ordering, 'what changed since' or cache-invalidation logic built on CreatedDate is meaningless when every row shares one date.

  Fix: the bundled AWS-managed document catalog seed data in the ssm crate — the data behind ListDocuments (shared with DescribeDocument) — rather than the ListDocuments handler's filtering/paging logic. Rows must be served from per-document published metadata, including the optional Categories and TargetType members and the catalog's membership.

  Traces: ssm-catalog-list-documents#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: emulator_up=true, bootstrap_signal=false, 499 fixtures replayed, 2926 steps total, 2888 passed, 29 mismatched, 1 errored, 8 blocked, score 98.7%, 23 divergence clusters. Emulator probe: "/__admin/health answered 200 and the :39729 data listener accepts". Exactly three clusters carry neither an owning issue (owned_by: []) nor a stub (stub_path: ""); the other 20 are owned by open issues and are not re-filed.

Cause 1 — service=ssm | StartSession | status=200->200 | divergence_key ssm|StartSession|status=200->200|keys=$.StreamUrl | fixture ssm-session-resume-then-terminate-on-own-node, step task#15 (affected: ssm-session-resume-then-terminate-on-own-node#task#15)
  $.StreamUrl: value_mismatch (expected '<shaped-not-asserted>' — i.e. the recorded value's AWS shape — got 'wss://127.0.0.1:34755/v1/data-channel/emulator-f32a2e7e-feab-4132-9e0e-724fcc0c5334?stream=input')
  The replay reached this emulator on its :39729 data listener while the URL announces port 34755, i.e. the response advertises an address other than the one the emulator is reached on. The particular host, port and uuid above are this run's values; the requirement is the documented template wss://ssmmessages.<region>.amazonaws.com/v1/data-channel/<session-id>?stream=(input|output) with <session-id> equal to the response's own SessionId.

Cause 2 — service=ssm | ResumeSession | status=200->200 | divergence_key ssm|ResumeSession|status=200->200|keys=$.StreamUrl | fixture ssm-session-resume-then-terminate-on-own-node, step task#16 (affected: ssm-session-resume-then-terminate-on-own-node#task#16)
  $.StreamUrl: value_mismatch (expected '<shaped-not-asserted>', got 'wss://127.0.0.1:34755/v1/data-channel/emulator-f32a2e7e-feab-4132-9e0e-724fcc0c5334?stream=input') — the same emulator-local URL as Cause 1, so the resumed session's path segment is not the SessionId the caller passed in.

Cause 3 — service=ssm | ListDocuments | status=200->200 | fixture ssm-catalog-list-documents, step task#1 (affected: ssm-catalog-list-documents#task#1)
  $.DocumentIdentifiers[Name="AWS-AttachEBSVolume"].CreatedDate: expected 1518822218.693, got 1451606400
  $.DocumentIdentifiers[Name="AWS-AttachIAMToInstance"].CreatedDate: expected 1518661801.114, got 1451606400
  $.DocumentIdentifiers[Name="AWS-BulkResolveOpsItems"].DocumentFormat: expected 'YAML', got 'JSON'
  $.DocumentIdentifiers[Name="AWS-ChangeDDBRWCapacityMode"].DocumentFormat: expected 'YAML', got 'JSON'
  $.DocumentIdentifiers[Name="AWS-ConfigureAWSPackage"].Categories[0]: expected 'ApplicationManagement', got 'InstanceManagement'
  $.DocumentIdentifiers[Name="AWS-ConfigureAWSPackage"].CreatedDate: expected 1509752027.349, got 1706038480.989
  $.DocumentIdentifiers[Name="AWS-ConfigureCloudTrailLogging"].Categories: expected ['ResourceManagement'], got None
  $.DocumentIdentifiers[Name="AWS-ConfigureS3BucketPublicAccessBlock"]: whole entry reported divergent (catalog membership)
  ... and the same constant CreatedDate 1451606400, DocumentFormat 'JSON' where AWS publishes 'YAML', and omitted Categories/TargetType recur across several hundred AWS-* rows, alongside per-document SchemaVersion (AWS-ConfigureWindowsUpdate, AWS-InstallMissingWindowsUpdates, AWS-RunAnsiblePlaybook, AWS-RunSaltState), DocumentType (AWS-InstallAmazonECSAgent, AWS-PasswordReset), PlatformTypes[n] (AWS-ConfigureKernelLivePatching, AWS-CreateDSManagementInstance, AWS-InstallSpecificWindowsUpdates) and Author/Description/ReviewStatus (AWS-HelloWorldChangeTemplate) mismatches.
  The individual epochs, document names and the particular constant 1451606400 are this run's data; the requirement is that each row carries its own published metadata.

Model evidence (smithy_query on services/service-com-amazonaws-ssm-amazonssm/smithy-model/com-amazonaws-ssm-amazonssm.json):
  - StartSessionResponse$StreamUrl documentation: "Format: wss://ssmmessages.<region>.amazonaws.com/v1/data-channel/<session-id>?stream=(input|output)"; region = the Region identifier; session-id = "the ID of a Session Manager session, such as 1a2b3c4dEXAMPLE". SessionId @length 1..96. ResumeSessionResponse$StreamUrl carries the identical template; ResumeSession input SessionId is required.
  - DocumentIdentifier: CreatedDate (DateTime timestamp), DocumentFormat (enum, "either JSON or YAML"), SchemaVersion (pattern ^([0-9]+)\.([0-9]+)$), DocumentType (enum), TargetType (@length 0..200, pattern ^\/[\w\.\-\:\/]*$), PlatformTypes, Author, DocumentVersion, ReviewStatus. `Categories` is absent from the on-disk model, so its presence and values are taken from the recording only.

## Steps to Reproduce
1. git_clone() the repository and build/boot the emulator from that checkout.
2. replay_wire_corpus() over trace set simparity-wire-aws-v1 and look at the three clusters whose owned_by is [] and whose stub_path is "".

Cause 1 (ssm-session-resume-then-terminate-on-own-node#task#15):
3. Register an SSM managed node, then call StartSession(Target=<node>).
4. Read StreamUrl and compare it to the documented template wss://ssmmessages.<region>.amazonaws.com/v1/data-channel/<session-id>?stream=(input|output). Observe that the authority is the emulator's own host:port (and not even the data-listener port the client reached it on) and that the path segment where the session id belongs carries an 'emulator-<uuid>' handle rather than the SessionId returned beside it.

Cause 2 (ssm-session-resume-then-terminate-on-own-node#task#16):
5. Call ResumeSession(SessionId=<the id from step 3>) and read StreamUrl; observe the same emulator-local URL, with the internal handle in place of the SessionId that was passed in.

Cause 3 (ssm-catalog-list-documents#task#1):
6. Call ListDocuments with no filters and page through DocumentIdentifiers.
7. Compare each row against the published AWS-managed catalog for CreatedDate, DocumentFormat, SchemaVersion, DocumentType, Categories, TargetType, PlatformTypes, Author and ReviewStatus. Observe one constant CreatedDate across hundreds of rows, DocumentFormat 'JSON' on documents AWS publishes as 'YAML', Categories/TargetType absent on documents that carry them, and AWS-ConfigureS3BucketPublicAccessBlock's entry not matching the published one.
