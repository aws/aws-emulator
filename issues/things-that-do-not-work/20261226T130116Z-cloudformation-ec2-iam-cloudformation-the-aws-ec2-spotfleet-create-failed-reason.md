Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ec2__iam.deploy-ec2-spot-fleet-wrong-trust-policy-rejected-and-valid-role-succeeds
Issue-Key: cloudformation__ec2__iam.deploy-ec2-spot-fleet-wrong-trust-policy-rejected-and-valid-role-succeeds|run#39|AssertionError|assert got == _REJECTED, f"CREATE_FAILED reason {got!r}, expected {_REJECTED!r}"
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ec2#AmazonEC2 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 901d5961234d241c59693ac5a81a8d290580d580

# cloudformation: the AWS::EC2::SpotFleet CREATE_FAILED reason renders the EC2 refusal in the wrong SDK trailer form and classes it HandlerErrorCode InvalidRequest instead of GeneralServiceException

> _Note: this issue was identified against the code base at commit `901d5961234d241c59693ac5a81a8d290580d580`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Two net-new causes, both in how the AWS::EC2::SpotFleet resource handler turns a refusal from the downstream EC2 API into the stack event's ResourceStatusReason. The event envelope itself is right — the reason does parse as 'Resource handler returned message: "<message>" (RequestToken: <uuid>, HandlerErrorCode: <code>)' — but both fields inside it diverge. Failing check for both causes: cloudformation__ec2__iam.deploy-ec2-spot-fleet-wrong-trust-policy-rejected-and-valid-role-succeeds.

Cause 1 of 2 — the embedded service-error trailer is written in the retired AWS SDK for Java v1 form.
AWS: recorded behavior only (no Smithy member fixes this text; the registry handler composes it). CloudFormation's AWS::EC2::SpotFleet handler embeds the downstream EC2 error as its message with the SDK v2 trailer: fixed text 'Parameter: SpotFleetRequestConfig.IamFleetRole is invalid.' followed by ' (Service: Ec2, Status Code: 400, Request ID: <request id>) (SDK Attempt Count: <n>)' — comma-separated fields, no 'Error Code:' field and no 'Proxy:' field, and an SDK-attempt-count clause. The variable parts are the request id and the attempt count; the parameter path named ('SpotFleetRequestConfig.IamFleetRole') comes from the member of the request EC2 refused, and the status code from that refusal.
Emulator: 'Parameter: SpotFleetRequestConfig.IamFleetRole is invalid. (Service: Ec2; Status Code: 400; Error Code: InvalidSpotFleetRequestConfig; Request ID: <id>; Proxy: null)' — semicolon-separated, with an 'Error Code:' field and a 'Proxy: null' field AWS does not emit here, and no '(SDK Attempt Count: <n>)' clause.
Why: the reason string is the ONLY machine-readable account a client gets of why a resource failed. Tooling and tests that parse the trailer (CDK, Terraform, deployment wrappers, log scrapers that split on ', ' and read 'Request ID') find none of the fields where AWS puts them, and a parity assertion on the failure reason fails even though the resource was correctly rejected and rolled back.
Fix: the AWS::EC2::SpotFleet create handler in the CloudFormation resource-handler layer — the one place that formats a downstream service refusal into ResourceStatusReason for this type; the trailer belongs in the shared service-error renderer so every type that wraps an SDK error words it the same way.

Cause 2 of 2 — the HandlerErrorCode for an EC2-refused SpotFleet create is wrong.
AWS: recorded behavior only — a spot fleet whose IamFleetRole cannot be assumed fails with HandlerErrorCode GeneralServiceException (the class the handler uses for a refusal the downstream service raised), carried in the same '(RequestToken: <uuid>, HandlerErrorCode: <code>)' suffix.
Emulator: HandlerErrorCode InvalidRequest.
Why: HandlerErrorCode is the classified, enum-valued half of the failure that clients branch on — retryability and 'bad template vs downstream failure' decisions are made from it. InvalidRequest tells a client the template/request was malformed, when AWS is telling it the downstream service refused the call, so retry and remediation logic takes the wrong branch.
Fix: the same handler's error mapping — where the EC2 refusal is classified into a HandlerErrorCode.

Traces: cloudformation__ec2__iam.deploy-ec2-spot-fleet-wrong-trust-policy-rejected-and-valid-role-succeeds (assertion at check line 372, `assert got == _REJECTED`). The stack correctly ended ROLLBACK_COMPLETE with exactly one CREATE_FAILED row for the Fleet resource and no leaked spot fleet request, so only the reason's rendering and classification diverge.

## Evidence
cloudformation__ec2__iam.deploy-ec2-spot-fleet-wrong-trust-policy-rejected-and-valid-role-succeeds [mismatch]:
AssertionError: CREATE_FAILED reason ('Parameter: SpotFleetRequestConfig.IamFleetRole is invalid. (Service: Ec2; Status Code: 400; Error Code: InvalidSpotFleetRequestConfig; Request ID: <id>; Proxy: null)', 'InvalidRequest'), expected ('Parameter: SpotFleetRequestConfig.IamFleetRole is invalid. (Service: Ec2, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)', 'GeneralServiceException')

(the check masks the request id as <id> and the attempt count as <n> before comparing, so those per-run values are not part of the divergence).

Fixed text vs variable parts of the message: fixed — 'Parameter: ' + '<member path>' + ' is invalid.' then ' (Service: Ec2, Status Code: ' + status + ', Request ID: ' + id + ') (SDK Attempt Count: ' + n + ')'; variable — the member path EC2 names from the request (SpotFleetRequestConfig.IamFleetRole), the status code of EC2's refusal, the request id and the attempt count. The emulator's extra 'Error Code: InvalidSpotFleetRequestConfig' and 'Proxy: null' fields and its ';' separators are not part of AWS's template at all. HandlerErrorCode is an enum value, not prose: AWS says GeneralServiceException, the emulator says InvalidRequest.

## Steps to Reproduce
1. Create an IAM role whose trust policy does NOT allow spotfleet.amazonaws.com to assume it.
2. cloudformation.create_stack with a template containing an AWS::EC2::SpotFleet whose SpotFleetRequestConfig.IamFleetRole is that role's ARN (plus the launch specification the check uses).
3. Wait for the stack: it ends ROLLBACK_COMPLETE with one CREATE_FAILED event for the Fleet resource (correct).
4. Read that event's ResourceStatusReason: it parses as 'Resource handler returned message: "<message>" (RequestToken: <uuid>, HandlerErrorCode: <code>)', but <message> carries the ';'-separated SDK-v1 trailer with 'Error Code:' and 'Proxy: null' instead of AWS's ','-separated trailer with '(SDK Attempt Count: <n>)', and <code> is InvalidRequest instead of GeneralServiceException.
5. Re-replay the check in trace_ids to confirm a fix.
