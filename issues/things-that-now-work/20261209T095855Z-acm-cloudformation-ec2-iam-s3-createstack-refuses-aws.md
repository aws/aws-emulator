Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__cloudformation__ec2__iam__s3.deploy-ec2-enclave-certificate-iam-role-association-bundle-readable-by-role-then-removed acm__cloudformation__ec2__iam__s3.deploy-ec2-enclave-certificate-iam-role-association-unknown-certificate-rejected
Issue-Key: acm__cloudformation__ec2__iam__s3|CreateStack|ValidationError
Issue-Commit: 2e7e466d433060585e16a01326de041d1f31e661

# acm__cloudformation__ec2__iam__s3: CreateStack refuses AWS::EC2::EnclaveCertificateIamRoleAssociation as an unrecognized resource type, so no enclave certificate/role association can be deployed

> _Note: this issue was identified against the code base at commit `2e7e466d433060585e16a01326de041d1f31e661`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause (Cause 1 of 1). Failing checks: acm__cloudformation__ec2__iam__s3.deploy-ec2-enclave-certificate-iam-role-association-bundle-readable-by-role-then-removed, acm__cloudformation__ec2__iam__s3.deploy-ec2-enclave-certificate-iam-role-association-unknown-certificate-rejected.

Cause 1 of 1: the CloudFormation resource-type registry does not know AWS::EC2::EnclaveCertificateIamRoleAssociation, so CreateStack rejects any template declaring it at template-validation time and neither the positive nor the negative trajectory of that resource can run.

AWS:      recorded behavior only for the registry entry (resource types are not Smithy shapes; the wire operation is CloudFormation CreateStack, whose ValidationError is reserved for templates AWS actually cannot parse). AWS::EC2::EnclaveCertificateIamRoleAssociation is a registered CloudFormation resource type backed by the EC2 API operation AssociateEnclaveCertificateIamRole, which is present in this repo's EC2 Smithy model (input CertificateArn + RoleArn, output CertificateS3BucketName / CertificateS3ObjectKey / EncryptionKmsKeyId). On AWS, CreateStack for such a template is ACCEPTED (HTTP 200, a StackId is returned) and the stack then proceeds: a valid certificate+role pair reaches CREATE_COMPLETE and the association's S3 bundle becomes readable by the role, while a template naming a certificate that does not exist fails at the resource (CREATE_FAILED with the EC2 refusal as ResourceStatusReason) and the stack rolls back. A ValidationError 'Template format error: Unrecognized resource types: [...]' is only correct for a type AWS does not have.
Emulator: both CreateStack calls are refused up front with HTTP 400 ValidationError and the message 'Template format error: Unrecognized resource types: [AWS::EC2::EnclaveCertificateIamRoleAssociation]'. The fixed text is 'Template format error: Unrecognized resource types: [' ... ']' and the variable part is the list of type names taken from the request's template; here the type is one AWS does recognize, so the refusal itself is the defect.
Why:      a client cannot deploy an ACM-certificate-to-IAM-role association for Nitro Enclaves through CloudFormation at all, and the whole stack is refused rather than partly built — so neither the success path (the certificate bundle in S3 being readable by the associated role, then removed when the stack is deleted) nor the refusal path (an unknown certificate ARN failing the resource) is reachable.
Fix:      the CloudFormation resource-type registry and a resource handler for AWS::EC2::EnclaveCertificateIamRoleAssociation that creates/deletes the association through EC2's AssociateEnclaveCertificateIamRole / DisassociateEnclaveCertificateIamRole, surfacing the EC2 refusal as the resource's CREATE_FAILED reason instead of rejecting the template.
Traces:   acm__cloudformation__ec2__iam__s3.deploy-ec2-enclave-certificate-iam-role-association-bundle-readable-by-role-then-removed, acm__cloudformation__ec2__iam__s3.deploy-ec2-enclave-certificate-iam-role-association-unknown-certificate-rejected.

## Evidence
Both checks, verdict error, from the replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (3065/3434 passed, 89.3%; bootstrap_signal false — CloudFormation answered, it answered a refusal).

Actual (emulator), identical for both checks:
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
  botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::EC2::EnclaveCertificateIamRoleAssociation]

Expected (AWS): CreateStack returns 200 with a StackId.
  - deploy-...-bundle-readable-by-role-then-removed: the stack reaches CREATE_COMPLETE, the association's certificate bundle is readable from S3 by the associated role, and deleting the stack removes the association.
  - deploy-...-unknown-certificate-rejected: the stack is accepted, the association resource ends CREATE_FAILED with EC2's refusal for the unknown certificate ARN as its ResourceStatusReason, and the stack ends ROLLBACK_COMPLETE.
The stack names, certificate ARNs, role names and bucket names in the recording are per-run values.

## Steps to Reproduce
1. Clone the repo, boot the emulator built from that checkout, and replay simparity-behavioral-aws-v1.
2. Call CloudFormation CreateStack with a template whose Resources contain an AWS::EC2::EnclaveCertificateIamRoleAssociation (Properties CertificateArn + RoleArn) alongside the ACM certificate, IAM role and S3 bucket it needs.
3. Observe HTTP 400 ValidationError 'Template format error: Unrecognized resource types: [AWS::EC2::EnclaveCertificateIamRoleAssociation]' — the stack is never created.
4. Expected: CreateStack is accepted and returns a StackId; the association resource is created through EC2 AssociateEnclaveCertificateIamRole (CREATE_COMPLETE), or, when the certificate ARN names no certificate, ends CREATE_FAILED with EC2's refusal as the reason and the stack rolls back.
5. Re-replay both listed checks to confirm the fix.
