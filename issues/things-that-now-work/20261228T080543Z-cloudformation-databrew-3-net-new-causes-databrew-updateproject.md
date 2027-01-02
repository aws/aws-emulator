Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__databrew.deploy-databrew-project-binds-stack-dataset-recipe-role-update-and-delete cloudformation__databrew.deploy-databrew-recipe-and-schedule-round-trip-and-delete cloudformation__databrew.deploy-databrew-recipe-invalid-operation-rejected-and-rolled-back cloudformation__databrew.deploy-databrew-profile-job-runs-into-stack-output-location-update-and-delete
Issue-Key: cloudformation__databrew.deploy-databrew-project-binds-stack-dataset-recipe-role-update-and-delete|run#34|AssertionError|assert status == "UPDATE_COMPLETE", (
Issue-Key: cloudformation__databrew.deploy-databrew-recipe-and-schedule-round-trip-and-delete|run#15|AssertionError|assert got == want, f"DescribeRecipe {got!r}, expected {want!r}"
Issue-Key: cloudformation__databrew.deploy-databrew-recipe-invalid-operation-rejected-and-rolled-back|run#10|AssertionError|assert steps == want, f"control recipe steps {steps!r}"
Issue-Key: cloudformation__databrew|StartJobRun|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.databrew#AWSGlueDataBrew
Issue-Commit: a4043d756a13e30e9b35fe1d01a67444c597a20b

# cloudformation__databrew: 3 net-new causes — databrew UpdateProject is still a 501 scaffold stub (so an AWS::DataBrew::Project stack update fails and its rollback fails too), DescribeRecipe omits a step's empty ConditionExpressions, and StartJobRun's missing-job 404 uses the bare-kind sentence

> _Note: this issue was identified against the code base at commit `a4043d756a13e30e9b35fe1d01a67444c597a20b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateProject

## Description
Three distinct net-new root causes, all reached through CloudFormation stacks that declare AWS::DataBrew::* resources. ALL THREE must be closed before this issue is submitted.

NOTE ON EXISTING ISSUES: the suite reports 7 failures; 3 of them are marked OWNED (20261227T121157Z-cloudformation-databrew-every-databrew-deploy-stack-rolls-back.md and 20261227T185254Z-databrew-startjobrun-mints-runids-with-a-jr-prefix.md) and are skipped here. The open issues 20261109T155800Z, 20261209T122558Z, 20261216T214511Z and 20261219T091439Z (cloudformation__databrew stub-provisioning families) and 20261220T085300Z (databrew PROFILE run window) are named for cross-reference only — the suite did NOT report the four checks below as OWNED by or ALREADY FILED by any of them, and none of them carries these checks' replay keys. The resolved issue 20261209T114238Z (whose Cause 4 was the databrew ListProjects stub) no longer covers anything live: ListProjects now answers, and the same check now dies one call later, on UpdateProject.

=== Cause 1 of 3: databrew UpdateProject is an unimplemented scaffold answering HTTP 501 NotImplemented, so a stack update that changes an AWS::DataBrew::Project fails, and the rollback of that failed update fails as well (UPDATE_ROLLBACK_FAILED) ===
Failing check ids: cloudformation__databrew.deploy-databrew-project-binds-stack-dataset-recipe-role-update-and-delete

AWS: Smithy (services/service-com-amazonaws-databrew-awsgluedatabrew/smithy-model/com-amazonaws-databrew-awsgluedatabrew.json) models UpdateProject as an ordinary control-plane write — PUT /projects/{Name}, success 200, input Name (@required, @httpLabel, ProjectName) plus RoleArn @required and the optional Sample; output Name @required plus LastModifiedDate; modeled errors {ResourceNotFoundException 404, ValidationException 400}. NotImplemented is not a member of that error union at all, and there is no modeled mode in which a well-formed UpdateProject is refused 501. CloudFormation's AWS::DataBrew::Project update handler calls it, so a template change to the project's Sample/RoleArn settles the stack at UPDATE_COMPLETE and DescribeProject reads the new values back.

Emulator: the project resource IS registered and the create path works, but the update calls a stub. The stack update ends UPDATE_ROLLBACK_FAILED with the Project resource failing TWICE — once on the update and once again when the rollback tries to restore the previous sample — each with the reason 'Resource handler returned message: "operation UpdateProject is scaffolded but not implemented in this emulator (Service: DataBrew, Status Code: 501, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <uuid>, HandlerErrorCode: InvalidRequest)' followed by the stack row 'The following resource(s) failed to update: [Project]. '. Status code 501 and the emulator-prose message are the divergence; the request id, attempt count and request token are per-run values and are NOT part of the requirement.

Why: a client that manages DataBrew projects through IaC cannot change one at all. The first UpdateStack touching the project wedges the stack in UPDATE_ROLLBACK_FAILED — a state that requires manual continue-update-rollback intervention and blocks every later update and the delete — and the only diagnosis offered is emulator prose about a scaffold, which no AWS client can interpret. Because the same 501 is raised again during rollback, the stack cannot even return to its pre-update state.

Fix: implement the UpdateProject handler in the databrew service crate — move it out of the scaffolded module into the crate's ops module, resolving the project by Name in the crate's state store, refusing ResourceNotFoundException (404) when absent with the definite-article project sentence the resolved issue 20261106T092618Z established, applying RoleArn and Sample in place, stamping LastModifiedDate/LastModifiedBy, and answering 200 with the required Name member. The CloudFormation AWS::DataBrew::Project update handler must then stop producing a resource failure for a supported property change.

=== Cause 2 of 3: DescribeRecipe omits ConditionExpressions for a recipe step that carries no conditions, where DataBrew answers it as an empty list ===
Failing check ids: cloudformation__databrew.deploy-databrew-recipe-and-schedule-round-trip-and-delete, cloudformation__databrew.deploy-databrew-recipe-invalid-operation-rejected-and-rolled-back

AWS: Smithy models RecipeStep with Action (RecipeAction) @required and ConditionExpressions (ConditionExpressionList) optional — "One or more conditions that must be met for the recipe step to succeed." The model does not state the serialization of an unset list, so: recorded behavior only. The recording shows DescribeRecipe answering every step with the member PRESENT and empty — Steps[i] == {"Action": {...}, "ConditionExpressions": []} — for a step created with no condition expressions. The shape of the requirement is: the member is always emitted for each step; its value is the step's stored condition list, which is the empty list when the step was created without one. Nothing in it is taken from the request beyond the conditions the step actually carries.

Emulator: DescribeRecipe answers each step as {"Action": {"Operation": <op>, "Parameters": {...}}} with ConditionExpressions absent entirely. Replay: DescribeRecipe steps [{'Action': {'Operation': 'UPPER_CASE', 'Parameters': {'sourceColumn': 'col1'}}}], expected [{'Action': {'Operation': 'UPPER_CASE', 'Parameters': {'sourceColumn': 'col1'}}, 'ConditionExpressions': []}]. The recipe name, operation and column shown are this run's values, not the requirement — the missing member is. Both failing checks hit it on the FIRST post-deploy DescribeRecipe readback, so everything after it in each check (the schedule readback, and the invalid-operation stack's rollback assertions) is unreachable.

Why: a client that round-trips a recipe — reads the steps, edits one, and writes them back with UpdateRecipe — gets a step dict that is missing a key AWS always supplies. Equality checks against a known-good step fail, code that reads step["ConditionExpressions"] raises KeyError instead of seeing an empty list, and any diff-based drift detector reports a spurious change on every recipe.

Fix: the recipe-step serialization on the read path (the DescribeRecipe handler in the databrew crate, services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/describe_recipe.rs, which clones the stored version's steps straight into the output) — a step's ConditionExpressions must be emitted as an empty list rather than omitted when the stored step holds no conditions. Normalise it in the one place recipe steps are stored or rendered (crate::state) so ListRecipes, ListRecipeVersions and DescribeProject's recipe views cannot drift from DescribeRecipe.

=== Cause 3 of 3: StartJobRun's missing-job ResourceNotFoundException words the job with the bare capitalised kind instead of DataBrew's definite-article sentence ===
Failing check ids: cloudformation__databrew.deploy-databrew-profile-job-runs-into-stack-output-location-update-and-delete

AWS: Smithy models StartJobRun as POST /jobs/{Name}/startJobRun with Name @required @httpLabel (JobName, len 1..240) and ResourceNotFoundException (@httpError 404, member Message) among its errors; the model documents only the error class ("One or more resources can't be found."), so the text is recorded behavior only. DataBrew words a missing job on this path in the definite-article form: fixed text "The job " + " wasn't found." with a terminating period, the single variable part being the job name taken from the request's Name path label. This is the same form the already-resolved issues 20261206T123943Z (ListJobRuns), 20261206T160002Z (StopJobRun) and 20261221T120509Z (UpdateProfileJob/UpdateRecipeJob) established for the other job-addressing operations; StartJobRun was left on the generic template.

Emulator: answers the right status (404) and the right code (ResourceNotFoundException) but the bare-kind sentence — "Job <name> wasn't found." instead of "The job <name> wasn't found.". Replay: expected ('ResourceNotFoundException', "The job sim2real-cfnbrew-job-j-7f85060f3994 wasn't found."), got ('ResourceNotFoundException', "Job sim2real-cfnbrew-job-j-7f85060f3994 wasn't found."). The generated job name is this run's value filling the slot; the fixed text around it is the requirement.

Why: the message is the only place the 404 says what failed to resolve, and a client that asserts on or log-matches DataBrew's refusal text — a teardown check confirming the job is gone after the stack is deleted, exactly as this check does — sees a sentence DataBrew never sends. It also makes StartJobRun inconsistent with the sibling job operations the emulator already words correctly, so one service's refusals cannot be matched with one pattern.

Fix: the StartJobRun handler's not-found refusal in the databrew crate — the store.jobs.get(&input.name) None branch currently calls crate::state::not_found_message("Job", &input.name); it must use the article-predicate form the other job sites use (crate::state::not_found_message_stated_by(Self::NAME, "Job", ..)), adding the StartJobRun row to the single table of per-site forms in crate::state (SITE_NOT_FOUND_FORMS / NotFoundForm) so the sites cannot drift from each other. No other StartJobRun behaviour changes.

Traces: the four failing check ids named per cause above; file/line citations in Evidence. Per-run name suffixes, request ids, request tokens and SDK attempt counts inside the quoted messages are per-run values filling the templates, not part of any requirement.

## Evidence
Suite: 35/42 passed (83.3%); 7 mismatched, 0 errored, 0 skipped, 0 unloadable. Per-service: cloudformation__databrew 4/9 (44%) 5 failed, databrew 28/29 (97%) 1 failed, databrew__kms 2/3 (67%) 1 failed, cloudtrail__databrew 1/1 ✓. Three of the seven failures are marked OWNED by open issues and are skipped; the four below are the surviving ones, all under the cloudformation__databrew heading.

Cause 1 — [mismatch] cloudformation__databrew.deploy-databrew-project-binds-stack-dataset-recipe-role-update-and-delete:
  CreateStack(Bucket + IAM Role + Dataset + Recipe + AWS::DataBrew::Project) -> CREATE_COMPLETE; ListProjects/DescribeProject now answer; then UpdateStack changing the Project's Sample (sample-changing update).
  Expected (AWS): stack settles UPDATE_COMPLETE and DescribeProject reads the new Sample back (Smithy: UpdateProject PUT /projects/{Name} -> 200, errors {ResourceNotFoundException 404, ValidationException 400}).
  Actual (emulator): AssertionError: sample-changing update ended 'UPDATE_ROLLBACK_FAILED': [('Project', 'Resource handler returned message: "operation UpdateProject is scaffolded but not implemented in this emulator (Service: DataBrew, Status Code: 501, Request ID: 43d908f7-bbae-058d-9fcb-b35e43a01eab) (SDK Attempt Count: 1)" (RequestToken: 71f5124f-48e3-0ac2-ebc9-3795302ad456, HandlerErrorCode: InvalidRequest)'), ('Project', 'Resource handler returned message: "operation UpdateProject is scaffolded but not implemented in this emulator (Service: DataBrew, Status Code: 501, Request ID: 040cdb97-e882-7cba-4904-40cc294a5e47) (SDK Attempt Count: 1)" (RequestToken: 3d3bf01f-c7ed-6bcf-1686-ee49f028c908, HandlerErrorCode: InvalidRequest)'), ('sim2real-cfnbrew-proj-47893fc37166', 'The following resource(s) failed to update: [Project]. ')]
  Source: services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/update_project.rs lines 3-12 still carry the '//! SCAFFOLDED, NOT IMPLEMENTED: this operation answers HTTP 501 NotImplemented' marker and the handler returns the scaffold Err(..) (file is 160 lines, no implementation). Note the resource fails a SECOND time during rollback, which is why the stack ends UPDATE_ROLLBACK_FAILED rather than UPDATE_ROLLBACK_COMPLETE.

Cause 2 — [mismatch] cloudformation__databrew.deploy-databrew-recipe-and-schedule-round-trip-and-delete:
  After CREATE_COMPLETE, databrew.DescribeRecipe(Name=<recipe>, RecipeVersion='LATEST_WORKING').
  Expected (AWS): Steps == [{'Action': {'Operation': 'UPPER_CASE', 'Parameters': {'sourceColumn': 'col1'}}, 'ConditionExpressions': []}]  (the check's own comment: "DescribeRecipe returns the unset ConditionExpressions as [].")
  Actual (emulator): AssertionError: DescribeRecipe ('sim2real-dbrecipe-61e9ad2124ef', [{'Action': {'Operation': 'UPPER_CASE', 'Parameters': {'sourceColumn': 'col1'}}}], {'sim2real': ..., 'sim2real-recipe': ...}), expected (..., [{'Action': {...}, 'ConditionExpressions': []}], ...) — only the ConditionExpressions key differs; Name and Tags match.
  Same cause — [mismatch] cloudformation__databrew.deploy-databrew-recipe-invalid-operation-rejected-and-rolled-back, on its positive-control recipe: AssertionError: control recipe steps [{'Action': {'Operation': 'UPPER_CASE', 'Parameters': {'sourceColumn': 'col1'}}}] against want [{'Action': {...}, 'ConditionExpressions': []}] (check source lines 1528-1532: "DescribeRecipe returns the step's (empty) ConditionExpressions too.").
  Source: services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/describe_recipe.rs line 228 (`steps: Some(version.steps.clone())`) emits the stored steps verbatim, so a step whose condition list was never set is serialized with the member absent. Smithy RecipeStep: Action @required (RecipeAction), ConditionExpressions (ConditionExpressionList) optional.

Cause 3 — [mismatch] cloudformation__databrew.deploy-databrew-profile-job-runs-into-stack-output-location-update-and-delete:
  After the stack holding the AWS::DataBrew::Job is deleted, databrew.StartJobRun(Name=<job>) must still refuse the now-absent job.
  Expected (AWS): ('ResourceNotFoundException', "The job <job name> wasn't found.")  — fixed text "The job " + " wasn't found.", variable part = the request's Name label.
  Actual (emulator): AssertionError: expected ('ResourceNotFoundException', "The job sim2real-cfnbrew-job-j-7f85060f3994 wasn't found."), got ('ResourceNotFoundException', "Job sim2real-cfnbrew-job-j-7f85060f3994 wasn't found.")
  Source: services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/start_job_run.rs lines 203-210, the `store.jobs.get(&input.name)` None branch, builds the message with `crate::state::not_found_message("Job", &input.name)` — the bare-kind template — rather than the per-site article-predicate form used by ListJobRuns/StopJobRun/UpdateProfileJob/UpdateRecipeJob.

Status/code/message requirements quoted above: HTTP 200 for UpdateProject (501/NotImplemented is not in its modeled error union) and a CloudFormation terminal status of UPDATE_COMPLETE for a supported Project property change; DescribeRecipe HTTP 200 carrying ConditionExpressions as [] per step; StartJobRun HTTP 404 + ResourceNotFoundException with the definite-article sentence.

## Steps to Reproduce
Boot the emulator from this checkout and replay the behavioral suite; all three causes are in it.

Cause 1 (cloudformation__databrew.deploy-databrew-project-binds-stack-dataset-recipe-role-update-and-delete):
1. cloudformation.CreateStack(Capabilities=[CAPABILITY_IAM]) with {Bucket: AWS::S3::Bucket; Role: AWS::IAM::Role assumable by databrew.amazonaws.com with s3:GetObject/ListBucket on the bucket; Dataset: AWS::DataBrew::Dataset over an uploaded CSV key; Recipe: AWS::DataBrew::Recipe with one step; Project: AWS::DataBrew::Project {Name, DatasetName: {Ref Dataset}, RecipeName: {Ref Recipe}, RoleArn: {Fn::GetAtt Role.Arn}, Sample: {Type: FIRST_N, Size: N}}}. Poll DescribeStacks to CREATE_COMPLETE.
2. cloudformation.UpdateStack with the same template and only the Project's Sample changed (e.g. Size N -> M).
3. Poll DescribeStacks: the emulator ends UPDATE_ROLLBACK_FAILED. DescribeStackEvents (all pages) shows two CREATE_FAILED/UPDATE_FAILED rows for logical id "Project" whose reason quotes 'operation UpdateProject is scaffolded but not implemented in this emulator (Service: DataBrew, Status Code: 501, ...)'. Expected UPDATE_COMPLETE with DescribeProject reading the new Sample back.
4. Equivalently, call databrew.UpdateProject(Name=<existing project>, RoleArn=<role>, Sample={Type: FIRST_N, Size: M}) directly: observe HTTP 501 NotImplemented instead of HTTP 200 with the required Name member.

Cause 2 (cloudformation__databrew.deploy-databrew-recipe-and-schedule-round-trip-and-delete and ...recipe-invalid-operation-rejected-and-rolled-back):
1. Create a recipe with a single step that has NO ConditionExpressions — via cloudformation.CreateStack with Recipe: AWS::DataBrew::Recipe {Steps: [{Action: {Operation: UPPER_CASE, Parameters: {sourceColumn: col1}}}]} (or databrew.CreateRecipe with the same Steps).
2. Call databrew.DescribeRecipe(Name=<recipe>, RecipeVersion='LATEST_WORKING').
3. Observe Steps[0] == {'Action': {...}} with no 'ConditionExpressions' key; AWS answers Steps[0] == {'Action': {...}, 'ConditionExpressions': []}.

Cause 3 (cloudformation__databrew.deploy-databrew-profile-job-runs-into-stack-output-location-update-and-delete):
1. With no job stored under the name N (e.g. after the stack that owned the AWS::DataBrew::Job is deleted, or simply with a name never created), call databrew.StartJobRun(Name=N).
2. Observe HTTP 404 ResourceNotFoundException with Message "Job <N> wasn't found."; AWS answers "The job <N> wasn't found." — same code and status, the definite-article sentence with a terminating period.
3. Re-replay the four check ids in trace_ids to confirm the fixes.
