Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ds.state-machine-directory-create-active-delete-404 ds.describe-directories-returns-inventory ds.e2e-schema-extension-teardown-flow ds.conditional-forwarder-dns-ip-order-preserved ds.reset-user-password-unknown-user-rejected
Issue-Shape-Id: com.amazonaws.directoryservice#DirectoryService_20150416
Issue-Key: ds.state-machine-directory-create-active-delete-404|run#17|AssertionError|assert (code, status) == ("EmptyDescription", 200), (
Issue-Key: directory-service|DescribeDirectories|EntityDoesNotExistException
Issue-Key: directory-service|ListSchemaExtensions|EntityDoesNotExistException
Issue-Finder-Service: com.amazonaws.directoryservice#DirectoryService_20150416
Issue-Trace-Services: com.amazonaws.directoryservice#DirectoryService_20150416
Issue-Commit: f43ac85b0cf051a79e7f912c40825b0a6c096021

# ds: 3 net-new causes — a deleted directory is refused EntityDoesNotExistException by DescribeDirectories and ListSchemaExtensions instead of reading back empty, and the CreateMicrosoftAD stage chain still never settles Active for a bounded poll

> _Note: this issue was identified against the code base at commit `f43ac85b0cf051a79e7f912c40825b0a6c096021`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeDirectories

## Description
Three net-new root causes in the Directory Service (ds) emulator, all grounded in failing behavioral checks of this replay. None of these four checks was marked ALREADY FILED or OWNED by the suite report. Causes 1 and 2 are read-after-delete refusals; cause 3 is the create-chain settle gate. A fixer must close all three before submitting.

=== Cause 1 of 3: DescribeDirectories refuses a directory that existed and was deleted, instead of answering an empty list ===
Failing check ids: ds.state-machine-directory-create-active-delete-404, ds.describe-directories-returns-inventory.

AWS: Smithy (services/service-com-amazonaws-directoryservice-directoryservice-20150416/smithy-model/com-amazonaws-directoryservice-directoryservice-20150416.json) — DescribeDirectories input {DirectoryIds (list), NextToken, Limit @range min 0}; output {DirectoryDescriptions (list), NextToken}; paginated (items=DirectoryDescriptions); errors ClientException(400), EntityDoesNotExistException(400), InvalidNextTokenException(400), InvalidParameterException(400), ServiceException(500). DeleteDirectory input {DirectoryId @required @pattern ^d-[0-9a-f]{10}$} / output {DirectoryId}. The model does not say when EntityDoesNotExistException is owed, so for this distinction there is recorded behavior only: real AWS distinguishes an id it ONCE ISSUED and has since deleted — for which DescribeDirectories(DirectoryIds=[<that id>]) answers HTTP 200 with DirectoryDescriptions: [] (and the id is absent from the unfiltered listing) — from an id it NEVER issued, which is the only case that raises EntityDoesNotExistException(400). Both checks state that contract in their own prose ("Real AWS does not raise EntityDoesNotExistException from DescribeDirectories once a directory is fully gone -- it answers 200 with an empty DirectoryDescriptions list"; "ds does not raise for this id, only for one it never issued"). A mutation on the same dead id is still refused: the state-machine check asserts a second DeleteDirectory answers EntityDoesNotExistException at HTTP 400 with the message "Directory: '<DirectoryId>' does not exist. : RequestId: <RequestId>" — fixed text "Directory: '", "' does not exist. : RequestId: ", with <DirectoryId> taken from the request and <RequestId> from that response's metadata.

Emulator: after DeleteDirectory(DirectoryId=<id>) completes, DescribeDirectories(DirectoryIds=[<id>]) answers HTTP 400 EntityDoesNotExistException with the message "Invalid directory ID(s): <DirectoryId>. : RequestId: <RequestId>" — a code, status and wording AWS reserves for a never-issued id, and a message whose fixed text ("Invalid directory ID(s): ") is the emulator's own. ds.state-machine-directory-create-active-delete-404 grades it directly: "AssertionError: DescribeDirectories on the deleted directory must answer an empty list (HTTP 200), got EntityDoesNotExistException HTTP 400". ds.describe-directories-returns-inventory hits the same wall as an uncaught error: its gone-poll helper swallows EntityDoesNotExistException and concludes the directory is gone, and the very next DescribeDirectories(DirectoryIds=[<id>]) — the one that must report [] — raises "botocore.errorfactory.EntityDoesNotExistException: An error occurred (EntityDoesNotExistException) when calling the DescribeDirectories operation: Invalid directory ID(s): <DirectoryId>.".

Why: a client that deletes a directory and then confirms the deletion the way AWS documents — a filtered DescribeDirectories read — gets a 400 instead of a 200 with an empty list, so deletion-confirmation and idempotent teardown code paths raise where AWS returns success. Every deleted-id read becomes indistinguishable from a typo'd/never-issued id, so a caller cannot tell "this directory is gone" from "this id was never valid", and a waiter coded against AWS (poll until the filtered list is empty) never terminates cleanly.

Fix: the DescribeDirectories handler and the ds directory-lifecycle state it projects, in the directoryservice crate. The state must retain a tombstone for an id it issued so the filtered read projects an empty DirectoryDescriptions list at HTTP 200 for it, while a never-issued id keeps raising EntityDoesNotExistException(400); the unfiltered listing must omit the deleted id; and mutating operations (DeleteDirectory) on the dead id must keep refusing with EntityDoesNotExistException(400) worded as AWS words it.

Traces: ds.state-machine-directory-create-active-delete-404 (verdict mismatch, assertion at the post-delete DescribeDirectories), ds.describe-directories-returns-inventory (verdict error, uncaught EntityDoesNotExistException from DescribeDirectories).

=== Cause 2 of 3: ListSchemaExtensions refuses a deleted directory instead of reporting no remaining schema-extension records ===
Failing check id: ds.e2e-schema-extension-teardown-flow.

AWS: Smithy — ListSchemaExtensions input {DirectoryId @required @pattern ^d-[0-9a-f]{10}$, NextToken, Limit @range min 0}; output {SchemaExtensionsInfo (list), NextToken}; paginated; errors ClientException(400), EntityDoesNotExistException(400), InvalidNextTokenException(400), ServiceException(500). The model does not say when the not-found error is owed here either, so recorded behavior only: after DeleteDirectory removes a directory that carried a completed schema extension, ListSchemaExtensions(DirectoryId=<that id>) answers HTTP 200 with SchemaExtensionsInfo: [] — the extension records are removed along with the directory rather than the read being refused.

Emulator: the same call answers HTTP 400 EntityDoesNotExistException with the message "Directory: '<DirectoryId>' does not exist. : RequestId: <RequestId>", so the check dies with "botocore.errorfactory.EntityDoesNotExistException: An error occurred (EntityDoesNotExistException) when calling the ListSchemaExtensions operation: Directory: '<DirectoryId>' does not exist." instead of grading the emptied listing.

Why: a client verifying that a teardown removed a directory's schema-extension records cannot do so — the confirming read raises where AWS returns an empty page, so teardown verification and any paginator over SchemaExtensionsInfo fail at the last step of an otherwise successful lifecycle.

Fix: the ListSchemaExtensions handler and the schema-extension records in the ds state, in the directoryservice crate. A directory id the service issued and has since deleted must project an empty SchemaExtensionsInfo at HTTP 200 (its extension records cascaded away with the directory), with EntityDoesNotExistException(400) kept for an id the service never issued. This is the same tombstone rule as cause 1 but in a different handler and a different state collection, so it must be closed separately.

Traces: ds.e2e-schema-extension-teardown-flow (verdict error, uncaught EntityDoesNotExistException from ListSchemaExtensions after DeleteDirectory).

=== Cause 3 of 3: the CreateMicrosoftAD stage chain still never presents a settled Stage='Active' to a bounded DescribeDirectories poll ===
Failing check id: ds.conditional-forwarder-dns-ip-order-preserved.

This replay marked this check neither ALREADY FILED nor OWNED, so by the report no filed issue carries its replay key and it is re-grounded here. Several OPEN issues describe the same mechanism and this cause should be closed as ONE work item with them: 20270101T024435Z-ds-the-createmicrosoftad-stage-chain-never-presents-a.md, 20261231T215654Z-ds-a-createmicrosoftad-directory-never-settles-on-stage--r2.md, 20261231T200356Z-ds-a-createmicrosoftad-directory-never-presents-a-settled-6a8aec.md, 20261230T220254Z-ds-a-createmicrosoftad-directory-never-presents-a-settled-fb3113.md, 20261113T164150Z-ds-3-net-new-causes-the-msad-stage.md and 20270102T014900Z-ds-2-net-new-causes-the-createmicrosoftad-stage.md. This is NOT a refusal reopen: nothing is refused in this scenario.

AWS: Smithy — CreateMicrosoftAD output carries {DirectoryId @pattern ^d-[0-9a-f]{10}$} and nothing else, so readiness is observable ONLY by polling DescribeDirectories -> DirectoryDescriptions[].Stage (DirectoryStage enum: Requested, Creating, Created, Active, Inoperable, Impaired, Restoring, RestoreFailed, Deleting, Deleted, Failed, Updating; the description also carries StageReason, LaunchTime, StageLastUpdatedDateTime). CreateConditionalForwarder input {DirectoryId @required, RemoteDomainName @required @length 0..1024, DnsIpAddrs @default [], DnsIpv6Addrs} / output {} with errors incl. DirectoryUnavailableException(400); DescribeConditionalForwarders input {DirectoryId @required, RemoteDomainNames} / output {ConditionalForwarders}. DnsIpAddrs carries no @uniqueItems and is an ordered list, so the submitted order is part of the representation. For the walk itself: recorded behavior only — a Managed Microsoft AD leaves Requested, dwells in Creating (and may show the transient Created) and SETTLES on Active, after which Stage stops changing.

Emulator: the check is killed — "the check timed out: its process outlived its 60s budget and was killed" — with no graded assertion made. It obtains the shared Managed Microsoft AD (adopting one by Name from DescribeDirectories or creating it with CreateMicrosoftAD), then polls DescribeDirectories for a settled Stage=='Active' before the graded body (CreateConditionalForwarder with three distinct addresses in a deliberately unsorted order, then DescribeConditionalForwarders asserting DnsIpAddrs element-for-element in the submitted order). A settled 'Active' never becomes observable inside the poll, so the forwarder contract is never graded. Sibling ds checks that do not gate on a settled stage pass in the same run (ds 155/164), which locates the defect in the directory-stage materialisation rather than in the emulator failing to answer.

Why: a client that provisions a directory the way AWS documents — create, poll DescribeDirectories until Stage settles, then configure — never gets past provisioning, so every Active-gated ds operation (conditional forwarders, trusts, RADIUS, log subscriptions, LDAPS) is unreachable and a stage waiter either hangs or concludes the create failed. The DnsIpAddrs submitted-order contract goes unverified: a regression that sorted, de-duplicated or dropped the forwarder would pass today.

Fix: the ds directory-lifecycle state that owns the create chain (Requested -> Creating -> Created -> Active), the materialisation point every reporting handler calls before projecting it, and the DescribeDirectories projection of Stage/StageReason/StageLastUpdatedDateTime. A created directory must present a settled 'Active' to a bounded poll without collapsing the walk to zero length, so the stage-gated DirectoryUnavailableException refusals stay reachable.

Traces: ds.conditional-forwarder-dns-ip-order-preserved (verdict mismatch, killed at the 60 s per-check budget inside the DescribeDirectories Active poll).

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against this checkout: 184/198 passed (92.9%); mismatched 12, errored 2, skipped 0, unloadable 0. Per-service: ds 155/164 (95%) 9 failed, ds__ec2 20/21 (95%) 1 failed, ds__iam__rds 1/1 ✓, ds__logs 0/1 1 failed, ds__rds 3/3 ✓, ds__secretsmanager 4/7 (57%) 3 failed, ds__sns 1/1 ✓. Of the thirteen distinct failing checks listed, nine carry an "OWNED by ... — already filed; skip it" marker; the four clustered here do not.

Failing checks (all under service heading "### ds"):

  [mismatch] ds.state-machine-directory-create-active-delete-404
    AssertionError: DescribeDirectories on the deleted directory must answer an empty list (HTTP 200), got EntityDoesNotExistException HTTP 400

  [error] ds.describe-directories-returns-inventory
    botocore.errorfactory.EntityDoesNotExistException: An error occurred (EntityDoesNotExistException) when calling the DescribeDirectories operation: Invalid directory ID(s): <DirectoryId>. : RequestId: <RequestId>

  [error] ds.e2e-schema-extension-teardown-flow
    botocore.errorfactory.EntityDoesNotExistException: An error occurred (EntityDoesNotExistException) when calling the ListSchemaExtensions operation: Directory: '<DirectoryId>' does not exist. : RequestId: <RequestId>

  [mismatch] ds.conditional-forwarder-dns-ip-order-preserved
    Error: the check timed out: its process outlived its 60s budget and was killed

Cause 1 — expected (AWS / the checks): after DeleteDirectory(DirectoryId=<id>) has completed, ds.describe_directories(DirectoryIds=[<id>]) answers HTTP 200 with DirectoryDescriptions: [] and the unfiltered ds.describe_directories() listing no longer contains <id>; EntityDoesNotExistException(400) is owed only for an id the service never issued. A second ds.delete_directory(DirectoryId=<id>) on the dead id still answers HTTP 400 EntityDoesNotExistException with Message "Directory: '<DirectoryId>' does not exist. : RequestId: <RequestId>" (fixed text "Directory: '" / "' does not exist. : RequestId: "; <DirectoryId> from the request, <RequestId> from that response's ResponseMetadata).
Actual (emulator): the filtered read answers HTTP 400, code EntityDoesNotExistException, Message "Invalid directory ID(s): <DirectoryId>. : RequestId: <RequestId>" — fixed text "Invalid directory ID(s): " is the emulator's own wording for this case, and the status/code itself is a refusal AWS does not send for a deleted-but-once-issued id.

Cause 2 — expected: ds.list_schema_extensions(DirectoryId=<id>) on the deleted directory answers HTTP 200 with SchemaExtensionsInfo: [] (the completed extension's record cascaded away with the directory). Actual: HTTP 400 EntityDoesNotExistException "Directory: '<DirectoryId>' does not exist. : RequestId: <RequestId>", raised out of the check.

Cause 3 — expected: successive DescribeDirectories(DirectoryIds=[<id>]) reads leave 'Requested', pass through 'Creating'/'Created' and settle on 'Active' inside an ordinary bounded poll, after which CreateConditionalForwarder(DirectoryId, RemoteDomainName, DnsIpAddrs=[three distinct addresses in a deliberately unsorted order]) answers HTTP 200 with an empty body and DescribeConditionalForwarders(DirectoryId, RemoteDomainNames=[<name>]) returns exactly one ConditionalForwarder whose DnsIpAddrs equals the submitted list element-for-element in the submitted order. Actual: no assertion is reached; the check is killed at the 60 s per-check ceiling inside the Active poll, and the replay reports no status/code/message/shape divergence for it — only the timeout.

Smithy consulted (services/service-com-amazonaws-directoryservice-directoryservice-20150416/smithy-model/com-amazonaws-directoryservice-directoryservice-20150416.json):
  DescribeDirectories: input {DirectoryIds, NextToken, Limit @range min 0}; output {DirectoryDescriptions, NextToken}; paginated; errors ClientException(400), EntityDoesNotExistException(400), InvalidNextTokenException(400), InvalidParameterException(400), ServiceException(500).
  ListSchemaExtensions: input {DirectoryId @required @pattern ^d-[0-9a-f]{10}$, NextToken, Limit @range min 0}; output {SchemaExtensionsInfo, NextToken}; paginated; errors ClientException(400), EntityDoesNotExistException(400), InvalidNextTokenException(400), ServiceException(500).
  DeleteDirectory: input {DirectoryId @required @pattern ^d-[0-9a-f]{10}$}; output {DirectoryId}; errors ClientException(400), EntityDoesNotExistException(400), ServiceException(500).
  DirectoryStage = [Requested, Creating, Created, Active, Inoperable, Impaired, Restoring, RestoreFailed, Deleting, Deleted, Failed, Updating].
The model does not state when EntityDoesNotExistException is owed on a read, so the deleted-vs-never-issued distinction is recorded behavior only.

Per-run values — the generated directory id (the recordings show one such id, e.g. an id matching ^d-[0-9a-f]{10}$), generated domain names, VPC/subnet ids, the literal DnsIpAddrs values, timestamps and request ids — are not requirements; they fill the message templates above.

## Steps to Reproduce
1. Boot the emulator and create botocore clients for 'sts', 'ec2' and 'ds' against it.
2. Build the substrate: a VPC with one available subnet in each of two Managed-AD-capable Availability Zones.
3. Cause 1: ds.create_microsoft_ad(Name='<label>.test', Password='<strong password>', Edition='Standard', VpcSettings={'VpcId': <vpc>, 'SubnetIds': [<subnet-az-a>, <subnet-az-b>]}) -> DirectoryId matching ^d-[0-9a-f]{10}$. Poll ds.describe_directories(DirectoryIds=[<id>]) until Stage is terminal, then ds.delete_directory(DirectoryId=<id>) and poll until the directory is gone. Now call ds.describe_directories(DirectoryIds=[<id>]) once more. Observed: HTTP 400 EntityDoesNotExistException "Invalid directory ID(s): <id>. : RequestId: <rid>". Expected: HTTP 200 with DirectoryDescriptions == []. Also confirm ds.describe_directories() (unfiltered, across all NextToken pages) omits <id>, and that a SECOND ds.delete_directory(DirectoryId=<id>) still answers HTTP 400 EntityDoesNotExistException with Message "Directory: '<id>' does not exist. : RequestId: <rid>".
4. Cause 1 control: call ds.describe_directories(DirectoryIds=['d-0000000000']) for an id the emulator never issued — that one must keep raising EntityDoesNotExistException(400). The fix must keep these two cases distinguishable.
5. Cause 2: create another Managed Microsoft AD, wait for Stage 'Active', ds.start_schema_extension(DirectoryId=<id>, CreateSnapshotBeforeSchemaExtension=False, LdifContent=<ldif>, Description=<text>), poll ds.list_schema_extensions(DirectoryId=<id>) until the extension reports a terminal SchemaExtensionStatus, then ds.delete_directory(DirectoryId=<id>) and wait until the directory is gone. Call ds.list_schema_extensions(DirectoryId=<id>). Observed: HTTP 400 EntityDoesNotExistException "Directory: '<id>' does not exist. : RequestId: <rid>". Expected: HTTP 200 with SchemaExtensionsInfo == [].
6. Cause 3: after CreateMicrosoftAD, poll ds.describe_directories(DirectoryIds=[<id>]) in a tight (1-2 s) loop and record every distinct Stage with its StageReason and StageLastUpdatedDateTime. Observed: no settled 'Active' becomes visible to the polling client inside a bounded poll. Expected: the chain leaves Requested, passes through Creating/Created and settles on 'Active', after which Stage stops changing.
7. Cause 3 gated body (confirm it is not itself the defect): with the directory Active, ds.create_conditional_forwarder(DirectoryId=<id>, RemoteDomainName='<label2>.example.com', DnsIpAddrs=[three distinct addresses in a deliberately unsorted order]) must answer HTTP 200 with an empty body, and ds.describe_conditional_forwarders(DirectoryId=<id>, RemoteDomainNames=['<label2>.example.com']) must return exactly one ConditionalForwarder whose DnsIpAddrs equals the submitted list element-for-element in the submitted order (not sorted, not de-duplicated).
8. Fix in the directoryservice crate: add the issued-id tombstone to the ds directory state and read it from the DescribeDirectories projection (cause 1) and the ListSchemaExtensions projection (cause 2), and make the create-chain settle on an observable 'Active' without collapsing the walk to zero length (cause 3).
9. Re-replay ds.state-machine-directory-create-active-delete-404, ds.describe-directories-returns-inventory, ds.e2e-schema-extension-teardown-flow and ds.conditional-forwarder-dns-ip-order-preserved and confirm all four reach a passing verdict. Close cause 3 together with the sibling open issues named in the description.
