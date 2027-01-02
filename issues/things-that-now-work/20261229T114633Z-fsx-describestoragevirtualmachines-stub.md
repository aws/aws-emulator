Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datasync__fsx.ontap-location-nfs-version-other-than-3-rejected
Issue-Key: datasync__fsx.ontap-location-nfs-version-other-than-3-rejected|run#18|AssertionError|assert code == "StorageVirtualMachineNotFound", f"absent SVM described as {code!r}: {msg!r}"
Issue-Finder-Service: com.amazonaws.datasync#FmrsService
Issue-Trace-Services: com.amazonaws.datasync#FmrsService com.amazonaws.fsx#AWSSimbaAPIService_v20180301
Issue-Commit: ae475343895a926b23f24f09b61ff58c4df3f742

# Implement fsx DescribeStorageVirtualMachines: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `ae475343895a926b23f24f09b61ff58c4df3f742`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStorageVirtualMachines

## Description
`DescribeStorageVirtualMachines` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-fsx-awssimbaapiservice-v20180301/src/ops/describe_storage_virtual_machines.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `DescribeStorageVirtualMachines` call, so each one unblocks only when `DescribeStorageVirtualMachines` works: `datasync__fsx.ontap-location-nfs-version-other-than-3-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-fsx-awssimbaapiservice-v20180301/src/ops/describe_storage_virtual_machines.rs`. Replaying the corpus, the emulator refused the `DescribeStorageVirtualMachines` call: File "run.py", line 462, in <lambda>
    body = calls.in_phase(calls.BODY, lambda: fn(ctx))
                                              ^^^^^^^
  File "check_datasync__fsx_ontap_location_nfs_version_other_than_3_rejected.py", line 94, in run
    assert code == "StorageVirtualMachineNotFound", f"absent SVM described as {code!r}: {msg!r}"
           ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
AssertionError: absent SVM described as 'NotImplemented': 'operation DescribeStorageVirtualMachines is scaffolded but not implemented in this emulator'

## Steps to Reproduce
Boot the fsx emulator
Call DescribeStorageVirtualMachines and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
