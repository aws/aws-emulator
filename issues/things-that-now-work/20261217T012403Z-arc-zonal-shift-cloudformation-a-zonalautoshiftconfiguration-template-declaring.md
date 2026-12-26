Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: arc-zonal-shift__cloudformation.deploy-zonal-autoshift-configuration-tags-property-rejected
Issue-Key: arc-zonal-shift__cloudformation.deploy-zonal-autoshift-configuration-tags-property-rejected|run#6|AssertionError|assert tagged == want, f"the template with Tags planned as {tagged!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.arczonalshift#PercDataPlane
Issue-Trace-Services: com.amazonaws.arczonalshift#PercDataPlane com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 010d2af7ae1110510c581d4d84df721f692c88cb

# arc-zonal-shift__cloudformation: a ZonalAutoshiftConfiguration template declaring an unsupported Tags property plans CREATE_COMPLETE instead of failing property validation at /Resources/<id>/Properties/Tags

> _Note: this issue was identified against the code base at commit `010d2af7ae1110510c581d4d84df721f692c88cb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChangeSet

## Description
Cause 1 of 1: CloudFormation accepts a property the AWS::ARCZonalShift::ZonalAutoshiftConfiguration resource type does not declare.
AWS: recorded behavior only (the property set of the CloudFormation resource type is not in the arc-zonal-shift Smithy model). Recorded behavior: a CREATE change set for a template whose AWS::ARCZonalShift::ZonalAutoshiftConfiguration resource declares a Tags property — a property that resource type does not support — ends with change-set Status 'FAILED' and ExecutionStatus 'UNAVAILABLE', and DescribeEvents reports an OperationEvent with EventType 'VALIDATION_ERROR', ValidationStatus 'FAILED', ValidationName 'PROPERTY_VALIDATION', LogicalResourceId the resource's logical id and ValidationPath '/Resources/<logical id>/Properties/Tags'. The path and logical id are values taken from the submitted template; 'PROPERTY_VALIDATION', 'FAILED' and 'VALIDATION_ERROR' are fixed. The same template without Tags plans cleanly (CREATE_COMPLETE / AVAILABLE / no failed validations), which the emulator does get right.
Emulator: the tagged template plans as ('CREATE_COMPLETE', 'AVAILABLE', []) — the change set succeeds, is executable, and no validation event is emitted at all, so the unsupported property is silently carried into the plan.
Why: a client that deploys a template with a property the resource type rejects is told the plan is good and can execute it; on AWS that stack would never plan. Template-validation feedback — the whole reason to create a change set before executing — is absent for unsupported properties on this resource type, so authoring errors surface only later (or never) in the emulator.
Fix: the change-set property validation for AWS::ARCZonalShift::ZonalAutoshiftConfiguration (the resource type's declared property schema and the VALIDATION_ERROR/PROPERTY_VALIDATION event emission that drives change-set Status/ExecutionStatus).
Traces: arc-zonal-shift__cloudformation.deploy-zonal-autoshift-configuration-tags-property-rejected.

## Evidence
AssertionError: the template with Tags planned as ('CREATE_COMPLETE', 'AVAILABLE', []), expected ('FAILED', 'UNAVAILABLE', [('PROPERTY_VALIDATION', 'Autoshift', '/Resources/Autoshift/Properties/Tags')]). The control template (identical but with no Tags property) planned as ('CREATE_COMPLETE', 'AVAILABLE', []) in both, so only the unsupported-property case diverges.

## Steps to Reproduce
CreateChangeSet(StackName=<new>, ChangeSetName='plan', ChangeSetType='CREATE', TemplateBody=<template with one resource of type AWS::ARCZonalShift::ZonalAutoshiftConfiguration whose Properties carry ResourceIdentifier, PracticeRunConfiguration.OutcomeAlarms and an extra 'Tags': [{'Key':'team','Value':'payments'}]>). Poll DescribeChangeSet until Status is CREATE_COMPLETE or FAILED, read ExecutionStatus, and page DescribeEvents for OperationEvents with EventType VALIDATION_ERROR / ValidationStatus FAILED.
