Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.hyper-parameter-tuning-job-listed-by-name-and-status
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|ListHyperParameterTuningJobs|NotImplemented
Issue-Commit: f5b69fe9023f6f573bbf24a5ef82c398151c80c1

# Implement sagemaker ListHyperParameterTuningJobs: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `f5b69fe9023f6f573bbf24a5ef82c398151c80c1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListHyperParameterTuningJobs

## Description
`ListHyperParameterTuningJobs` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-sagemaker-sagemaker/src/ops/list_hyper_parameter_tuning_jobs.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

1 recorded unit(s) fail on their `ListHyperParameterTuningJobs` call, so each one unblocks only when `ListHyperParameterTuningJobs` works: `sagemaker.hyper-parameter-tuning-job-listed-by-name-and-status`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-sagemaker-sagemaker/src/ops/list_hyper_parameter_tuning_jobs.rs`. Replaying the corpus, the emulator refused the `ListHyperParameterTuningJobs` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListHyperParameterTuningJobs operation: operation ListHyperParameterTuningJobs is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the sagemaker emulator
Call ListHyperParameterTuningJobs and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
