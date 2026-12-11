Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-inference-component-endpoint-config-instance-type
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-inference-component-endpoint-config-instance-type
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|CreateEndpointConfig|4xx->2xx|$.__type
Issue-Key: sagemaker|CreateEndpointConfig|4xx->2xx|$.message
Issue-Key: sagemaker|CreateEndpointConfig|4xx->2xx|status
Issue-Key: sagemaker|DescribeEndpointConfig|4xx->2xx|$.__type
Issue-Key: sagemaker|DescribeEndpointConfig|4xx->2xx|$.message
Issue-Key: sagemaker|DescribeEndpointConfig|4xx->2xx|status
Issue-Key: sagemaker|CreateEndpointConfig|2xx->4xx|$.EndpointConfigArn
Issue-Key: sagemaker|CreateEndpointConfig|2xx->4xx|status
Issue-Key: sagemaker|DescribeEndpointConfig|2xx->2xx|$.ProductionVariants[*].InstanceType
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 8c49cb5ed2a6d75ccd59c114048a32448fe32d3c

# SageMaker CreateEndpointConfig accepts an unsupported inference-component instance type

> _Note: this issue was identified against the code base at commit `8c49cb5ed2a6d75ccd59c114048a32448fe32d3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEndpointConfig

## Description
Four independent net-new root causes under the `sagemaker` service heading, all on the inference-component endpoint-config path: an over-permissive accept and the three divergences it produces downstream. This issue bundles FOUR causes (Cause 1 of 4 ... Cause 4 of 4) and ALL FOUR must be closed before submitting; the first is the root cause, but each of the others is a separate step a fixer must re-replay.

Cause 1 of 4: CreateEndpointConfig accepts an instance type AWS refuses for an inference-component-supported endpoint.
AWS:      Smithy: CreateEndpointConfig takes ProductionVariants, whose ProductionVariant carries both InstanceType (enum) and InferenceComponent-related members (ManagedInstanceScaling / RoutingConfig), and models ResourceLimitExceeded (HTTP 400); the cross-member rule is recorded behavior only. Recorded AWS refuses the combination with HTTP 400, code `ValidationException`, message `The instance type ml.t2.medium is not supported for an inference component supported endpoint. Please disable the instance type specification.` Fixed text: `The instance type `, ` is not supported for an inference component supported endpoint. Please disable the instance type specification.`; the variable part is the InstanceType from the request.
Emulator: HTTP 200 — the config is created and stored.
Why:      this is an over-permissive accept: the client gets a 200 for a configuration AWS would never store, and the failure surfaces later (at endpoint creation or component placement) instead of at the API boundary. A negative test or IaC validation gate that relies on the refusal passes wrongly.
Fix:      CreateEndpointConfig's input validation must reject an InstanceType on a variant configured for inference components, with AWS's ValidationException sentence, and store nothing.
Traces:   sagemaker-inference-component-endpoint-config-instance-type#task#2.

Cause 2 of 4: because the config was stored, DescribeEndpointConfig answers 200 where AWS reports it does not exist.
AWS:      Smithy: DescribeEndpointConfig models ResourceNotFound (HTTP 400); the sentence is recorded behavior only: `Could not find endpoint configuration "<EndpointConfigName>".` with code ValidationException. Recorded AWS answers 400 with that body, because the refused create left nothing behind.
Emulator: HTTP 200 with the config.
Why:      a client that probes for the config to decide whether to create it takes the wrong branch, and a cleanup routine believes it owns a resource AWS never created.
Fix:      falls out of Cause 1 (nothing must be stored on a refused create); verify this step answers 400 with AWS's sentence.
Traces:   sagemaker-inference-component-endpoint-config-instance-type#task#3.

Cause 3 of 4: the subsequent legal CreateEndpointConfig for the same name is refused, because the name is already taken.
AWS:      recorded AWS answers 200 with EndpointConfigArn for the corrected request (a supported instance type under the same config name), since the earlier attempt was refused.
Emulator: HTTP 400 with no EndpointConfigArn.
Why:      the caller cannot retry with a corrected request under the name it chose — a deterministic-naming deploy is wedged after one bad attempt.
Fix:      falls out of Cause 1; verify the corrected create answers 200 once the invalid one stores nothing.
Traces:   sagemaker-inference-component-endpoint-config-instance-type#task#4.

Cause 4 of 4: the describe then reports the instance type from the refused attempt instead of the accepted one.
AWS:      recorded AWS reports ProductionVariants[0].InstanceType = the type of the ACCEPTED config (ml.c5.large in the recording).
Emulator: reports ml.t2.medium — the value from the rejected first attempt, which it had stored.
Why:      the endpoint config a client reads back is not the one it successfully created, so capacity planning and any later endpoint creation use the wrong instance type.
Fix:      falls out of Cause 1; verify the describe reports the accepted variant.
Traces:   sagemaker-inference-component-endpoint-config-instance-type#task#5.

## Evidence
Cause 1 — sagemaker-inference-component-endpoint-config-instance-type#task#2, CreateEndpointConfig: status expected 400, got 200; $.__type expected 'ValidationException', got None; $.message expected 'The instance type ml.t2.medium is not supported for an inference component supported endpoint. Please disable the instance type specification.', got None.

Cause 2 — #task#3, DescribeEndpointConfig: status expected 400, got 200; $.__type expected 'ValidationException', got None; $.message expected 'Could not find endpoint configuration "<config name>".', got None.

Cause 3 — #task#4, CreateEndpointConfig: status expected 200, got 400; $.EndpointConfigArn expected 'arn:aws:sagemaker:<region>:<account>:endpoint-config/<name>', got None.

Cause 4 — #task#5, DescribeEndpointConfig, 200 vs 200: $.ProductionVariants[0].InstanceType expected 'ml.c5.large', got 'ml.t2.medium'.

## Steps to Reproduce
1. CreateModel(M).
2. CreateEndpointConfig(EndpointConfigName=C, ProductionVariants=[{VariantName:'v', ModelName:M, InstanceType:'ml.t2.medium', ...inference-component configuration}]) — expect 400 ValidationException 'The instance type ml.t2.medium is not supported for an inference component supported endpoint. Please disable the instance type specification.'
3. DescribeEndpointConfig(C) — expect 400 ValidationException 'Could not find endpoint configuration "C".'
4. CreateEndpointConfig(C) again with InstanceType 'ml.c5.large' — expect 200 with EndpointConfigArn.
5. DescribeEndpointConfig(C) — ProductionVariants[0].InstanceType must be 'ml.c5.large'.
