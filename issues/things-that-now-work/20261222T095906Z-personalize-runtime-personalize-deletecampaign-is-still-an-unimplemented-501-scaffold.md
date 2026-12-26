Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: personalize-runtime.get-personalized-ranking-round-trip personalize-runtime.recommendations-recipe-type-mismatch-rejected
Issue-Shape-Id: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Finder-Service: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Trace-Services: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Commit: 13e3cdb6fee790eeb2bb0790da585ccc03ad72c0

# personalize DeleteCampaign is still an unimplemented 501 scaffold, so a campaign can never be torn down and the GetPersonalizedRanking round trip is killed at its budget

> _Note: this issue was identified against the code base at commit `13e3cdb6fee790eeb2bb0790da585ccc03ad72c0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteCampaign

## Description
Cause 1 of 1: DeleteCampaign answers HTTP 501 NotImplemented for every well-formed request, so a campaign created over the wire can never be removed and everything underneath it (its solution, that solution's versions, the dataset group) becomes undeletable too.

ALREADY-OPEN ISSUES NAMING THIS SAME CAUSE: 20261217T043504Z-personalize-runtime-personalize-deletecampaign-is-an-unimplemented-501-scaffold-so.md, 20261221T073219Z-personalize-runtime-personalize-deletecampaign-still-answers-501-notimplemented-so-the.md and 20261222T065141Z-personalize-runtime-personalize-deletecampaign-is-still-a-501-notimplemented-scaffold.md. All three name this operation, this handler file and this check id. The replay report for THIS run marked the failing check neither 'ALREADY FILED' nor 'OWNED by', so per the sweep rules it is clustered and re-filed here rather than skipped; a fixer should treat all four as ONE work item. This is re-grounded against the current checkout, where the scaffold is verified still present (see Traces), so the defect is confirmed unfixed and is not merely a restatement.

AWS: Smithy com.amazonaws.personalize#DeleteCampaign — input DeleteCampaignRequest with the single member campaignArn (target Arn, @required, @length 0..256, @pattern ^arn:([a-z\d-]+):personalize:.*:.*:.+$); the operation is @idempotent and its output shape is smithy.api#Unit, i.e. HTTP 200 with an empty body. Its ONLY modeled failures are InvalidInputException (httpError 400), ResourceInUseException (httpError 409) and ResourceNotFoundException (httpError 404, documented 'Could not find the specified resource'). Operation documentation: 'Removes a campaign by deleting the solution deployment. The solution that the campaign is based on is not deleted and can be redeployed when needed. A deleted campaign can no longer be specified in a GetRecommendations request.' After an accepted DeleteCampaign, DescribeCampaign for the same ARN (which models only InvalidInputException 400 and ResourceNotFoundException 404) must be refused 404 ResourceNotFoundException: the fixed absent-resource text of that error class, with the campaign ARN taken from the request as its only variable part. Nothing in the model admits a NotImplemented envelope; AWS never answers 501 here.

Emulator: services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/delete_campaign.rs is unchanged scaffold — it still carries the '//! SCAFFOLDED, NOT IMPLEMENTED' marker and its handle body binds input/ctx/engine to `_` and ends in Err(crate::scaffolded::Scaffolded::not_implemented("DeleteCampaign")), i.e. HTTP 501 NotImplemented with no state change. No campaign record is removed, the inference-registry entry CreateCampaign registered is never withdrawn, DescribeCampaign keeps answering 200 with the campaign still ACTIVE indefinitely, and DeleteSolution — which refuses while a campaign still deploys one of that solution's versions — can never succeed either. In the failing check the teardown's delete-with-retry loop calls DeleteCampaign three times with a sleep between attempts; those sleeps alone consume the 60 s check budget before the describe-until-gone poll is ever entered, which is why the replay reports only 'the check timed out: its process outlived its 60s budget and was killed' and no botocore error.

Why: a client cannot release a Personalize deployment. The documented lifecycle (create a campaign, serve inference, delete the campaign, redeploy the solution later) dead-ends: the campaign name/ARN stays occupied so a re-create collides, the solution, its versions and the dataset group stay undeletable, and any application or test that cleans up after itself hangs in its delete-then-wait loop instead of being told anything. A caller that handles the three modeled refusals (400/409/404) instead receives an unmodeled 501 envelope its SDK surfaces as an unknown error.

Fix: the DeleteCampaign handler — resolve campaignArn against the campaign map in the Personalize state store, remove the record and the inference-registry entry CreateCampaign registered (so GetRecommendations / GetPersonalizedRanking / GetActionRecommendations stop serving that campaign), answer 200 with the empty Unit output, refuse an ARN naming no campaign with 404 ResourceNotFoundException carrying that error class's fixed absent-resource text with the requested ARN as its variable part, refuse a campaign whose own create or update is still outstanding with 409 ResourceInUseException, and then delete the SCAFFOLDED marker line.

Traces: personalize-runtime.get-personalized-ranking-round-trip. Source state at this checkout: services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/delete_campaign.rs line 4 (SCAFFOLDED marker) and line 172 (Err(crate::scaffolded::Scaffolded::not_implemented("DeleteCampaign"))). Note: the suite reported 2 personalize-runtime mismatches but printed the detail of only ONE, across two consecutive runs in this sweep; the second failing check id was never shown and is deliberately NOT clustered here.

## Evidence
Suite report (two consecutive runs in this sweep, identical): Total 12/14 passed; personalize-runtime 12/14 (86%), 2 failed. Printed failure: [mismatch] personalize-runtime.get-personalized-ranking-round-trip — 'the check timed out: its process outlived its 60s budget and was killed', with no botocore error reported.

The check provisions schema -> dataset group -> dataset -> dataset import job -> solution -> solution version -> campaign, calls GetPersonalizedRanking, then runs its registered cleanups. The campaign cleanup is:
    _delete_and_wait_gone(describe_fn=lambda: personalize.describe_campaign(campaignArn=<arn>), delete_fn=lambda: personalize.delete_campaign(campaignArn=<arn>), timeout_s=900, interval_s=20)
    for _ in range(3): try: delete_fn(); break; except Exception: time.sleep(interval_s)

Expected (AWS): DeleteCampaign -> HTTP 200 with an empty body, so the retry loop breaks on its FIRST attempt; then DescribeCampaign -> HTTP 404 ResourceNotFoundException whose message is the fixed absent-resource text of that error class with the campaign ARN from the request as its only variable part, so the wait returns at once.

Actual (emulator): DeleteCampaign -> HTTP 501 NotImplemented. That status and envelope are unmodeled for this operation — the model declares only 400 InvalidInputException, 409 ResourceInUseException and 404 ResourceNotFoundException — so all three attempts raise and the loop sleeps between each, exhausting the 60 s budget. DescribeCampaign continues to answer HTTP 200 with the campaign status ACTIVE, and the subsequent DeleteSolution is then refused because a campaign still deploys one of that solution's versions.

Source confirmation in this checkout: services/service-com-amazonaws-personalize-amazonpersonalize/src/ops/delete_campaign.rs:4 '//! SCAFFOLDED, NOT IMPLEMENTED: this operation answers HTTP 501 NotImplemented and asserts NOTHING about DeleteCampaign's real behaviour'; :172 'Err(crate::scaffolded::Scaffolded::not_implemented("DeleteCampaign"))'. Model confirmation: smithy_query(operation="DeleteCampaign") -> output_shape 'Unit', idempotent true, errors InvalidInputException/400, ResourceInUseException/409, ResourceNotFoundException/404.

The campaign ARN, the generated resource names, the 20 s retry interval and the 900 s wait cap are values of one run and are not part of the requirement; the requirement is that an accepted DeleteCampaign answers 200 with an empty body and that the following DescribeCampaign is refused 404 ResourceNotFoundException.

## Steps to Reproduce
1. Boot the emulator.
2. personalize.CreateSchema(name=<n>, schema=<Interactions avro schema>) -> 200; personalize.CreateDatasetGroup(name=<n>) -> 200; poll DescribeDatasetGroup until status ACTIVE.
3. personalize.CreateDataset(datasetType="Interactions", schemaArn=<arn>, datasetGroupArn=<arn>) -> 200; put an interactions CSV in an S3 bucket and personalize.CreateDatasetImportJob(dataSource={"dataLocation": "s3://<bucket>/interactions.csv"}, roleArn=<role>, importMode="FULL") -> 200; poll DescribeDatasetImportJob until ACTIVE.
4. personalize.CreateSolution(recipeArn="arn:aws:personalize:::recipe/aws-personalized-ranking", datasetGroupArn=<arn>, performHPO=False, performAutoML=False) -> 200; personalize.CreateSolutionVersion(solutionArn=<arn>) -> 200; poll DescribeSolutionVersion until ACTIVE.
5. personalize.CreateCampaign(name=<n>, solutionVersionArn=<arn>) -> 200; poll DescribeCampaign until ACTIVE.
6. personalize.DeleteCampaign(campaignArn=<the campaign ARN from step 5>). Observed: HTTP 501 NotImplemented. Expected: HTTP 200 with an empty body.
7. personalize.DescribeCampaign(campaignArn=<same ARN>). Observed: HTTP 200, the campaign still present with status ACTIVE. Expected: HTTP 404 ResourceNotFoundException naming that campaign ARN.
8. personalize.DeleteSolution(solutionArn=<the ARN from step 4>). Observed: refused because a campaign still deploys one of its versions — a refusal no client can clear, because step 6 can never succeed.
9. Replay personalize-runtime.get-personalized-ranking-round-trip: provisioning and the GetPersonalizedRanking call complete, then the teardown's three DeleteCampaign attempts sleep between retries and the check process is killed at its 60 s budget.
