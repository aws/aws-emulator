Issue-Source: trace-sweep-divergence
Issue-Trace: databrew-publish-recipe-description-length-bounds
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: databrew-publish-recipe-description-length-bounds databrew-recipe-publish-missing-and-tag-round-trip databrew-recipe-version-lifecycle
Issue-Shape-Id: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Key: databrew|DescribeRecipe|2xx->2xx|$.Steps[*].ConditionExpressions
Issue-Key: databrew|ListRecipeVersions|2xx->2xx|$.Recipes[*].Steps[*].ConditionExpressions
Issue-Finder-Service: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Trace-Services: com.amazonaws.databrew#AWSGlueDataBrew
Issue-Commit: 265c38a806ae4c1903c28a868390ac36f2e8efcd

# databrew: optional RecipeStep.ConditionExpressions is serialized as an empty array instead of being omitted

> _Note: this issue was identified against the code base at commit `265c38a806ae4c1903c28a868390ac36f2e8efcd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeRecipe

## Description
Every recipe-step the emulator serves carries a `ConditionExpressions` member holding an empty JSON array, where AWS omits the member entirely for a step that declares no conditions. Three replay clusters show the same defect on the two operations that project stored recipe steps onto the wire.

Cause 1 of 3: DescribeRecipe returns `Steps[i].ConditionExpressions: []` for a step created with no condition expressions.
AWS: Smithy: `RecipeStep$ConditionExpressions` targets `ConditionExpressionList` (a list) and is NOT `@required` and carries no `@default`; only `RecipeStep$Action` is required. For a recipe step created without condition expressions, AWS's recorded DescribeRecipe body (HTTP 200) contains the step object WITHOUT a `ConditionExpressions` key at all — the member is absent, not an empty array. `Steps` itself is present and populated. Smithy: DescribeRecipe -> HTTP 200 GET /recipes/{Name}, output member `Steps : RecipeStepList`.
Emulator: HTTP 200, but `$.Steps[0].ConditionExpressions` is present with the value `[]` (replay detail: `type_mismatch (expected None, got [])`). Status, step ordering, `Action` and every other member match; only the presence of the empty list diverges.
Why: a client that distinguishes "no conditions declared" from "an empty condition set" — by testing key presence (`"ConditionExpressions" in step`), by round-tripping a described recipe straight back into UpdateRecipe, or by diffing a described recipe against the step document it submitted — sees a step it never wrote. Strict comparisons of a described recipe against its source definition never match, and a round-trip through Describe -> Update rewrites every step with an explicit empty condition list.
Fix: the recipe-step projection shared by the recipe read paths in this service — the stored step is echoed verbatim from `version.steps` by `DescribeRecipe`'s handler, so the empty list is being materialized either when the request's steps are normalized into `RecipeRecord` or when the stored step is serialized. The optional member must stay `None`/absent when the request carried no condition expressions, and must only be emitted when the caller supplied one or more.
Traces: databrew-publish-recipe-description-length-bounds#task#5 ($.Steps[0].ConditionExpressions), plus 4 further affected steps in the same cluster (databrew-recipe-publish-missing-and-tag-round-trip#task#4, databrew-recipe-version-lifecycle#task#3, #task#6, #task#9).

Cause 2 of 3: the same omission defect on a MULTI-step recipe — DescribeRecipe emits `ConditionExpressions: []` on every step of the recipe, not just the first.
AWS: as above; each step object in `Steps` omits the member when that step declares no conditions.
Emulator: HTTP 200 with `$.Steps[0].ConditionExpressions` and `$.Steps[1].ConditionExpressions` both present as `[]` (expected None for both).
Why: as above, and it scales with the recipe — a recipe of N condition-free steps comes back with N spurious members, so no described multi-step recipe ever compares equal to what was created.
Fix: same component; the defect is per-step, so fixing the single-step case in the step projection fixes this one.
Traces: databrew-recipe-version-lifecycle#task#8.

Cause 3 of 3: ListRecipeVersions projects the same spurious empty list onto every step of every version it lists.
AWS: Smithy: ListRecipeVersions -> HTTP 200 GET /recipeVersions, output `Recipes : RecipeList` (`@required`), whose entries carry the same `RecipeStep` shape; AWS's recorded body omits `ConditionExpressions` on a condition-free step.
Emulator: HTTP 200 with `$.Recipes[0].Steps[0].ConditionExpressions: []` (expected None).
Why: a client that enumerates recipe versions to find the one matching a known step document never matches it, because every listed version's steps differ from the submitted steps by this member.
Fix: same component — the shared recipe-step projection, reached from the list path as well as the describe path, so one fix must cover both (confirm by re-replaying the ListRecipeVersions step, not just the DescribeRecipe ones).
Traces: databrew-recipe-version-lifecycle#task#10.

No open issue covers this: the open databrew issue (StartJobRun 'jr_' vs 'db_' RunId prefix) and the cloudformation__databrew stub-provisioning issues are unrelated to recipe-step serialization.

## Evidence
Cause 1 — fixture databrew-publish-recipe-description-length-bounds, step task#5, DescribeRecipe:
  Expected (AWS): HTTP 200; `Steps[0]` has NO `ConditionExpressions` key.
  Actual (emulator): HTTP 200; `$.Steps[0].ConditionExpressions` present, value `[]`.
  Replay detail: `$.Steps[0].ConditionExpressions: type_mismatch (expected None, got [])`.
  Also affected (same cluster, 5 steps): databrew-recipe-publish-missing-and-tag-round-trip#task#4, databrew-recipe-version-lifecycle#task#3, #task#6, #task#9.
Cause 2 — fixture databrew-recipe-version-lifecycle, step task#8, DescribeRecipe:
  Replay detail: `$.Steps[0].ConditionExpressions: type_mismatch (expected None, got [])` and `$.Steps[1].ConditionExpressions: type_mismatch (expected None, got [])`.
Cause 3 — fixture databrew-recipe-version-lifecycle, step task#10, ListRecipeVersions:
  Replay detail: `$.Recipes[0].Steps[0].ConditionExpressions: type_mismatch (expected None, got [])`.
Model: `com.amazonaws.databrew#RecipeStep` members = { Action (required), ConditionExpressions (optional list, no @default) }; `ConditionExpressionList` is a plain list of `ConditionExpression`. Nothing in the model makes the member required or gives it an empty-list default, and the recordings show it absent.
Source: steps are stored verbatim from the request (services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/create_recipe.rs line 173 passes `input.steps.clone()` into `RecipeRecord::created`) and echoed verbatim on read (services/service-com-amazonaws-databrew-awsgluedatabrew/src/ops/describe_recipe.rs line 228, `steps: Some(version.steps.clone())`), so the empty list is introduced in the step round-trip (input normalization or step serialization), not in the handler logic.
Status (200) and every other member of the response match; the divergence is purely the presence of an absent optional member.

## Steps to Reproduce
1. CreateRecipe with a single step whose `Action` is set and whose `ConditionExpressions` is omitted entirely from the request.
2. Call DescribeRecipe(Name=<recipe>) and inspect `Steps[0]`: the emulator returns `"ConditionExpressions": []`; real DataBrew returns the step object with no `ConditionExpressions` key.
3. Repeat with a two-step recipe (both steps condition-free) — the emulator adds the empty array to `Steps[0]` and `Steps[1]`.
4. PublishRecipe the recipe, then call ListRecipeVersions(Name=<recipe>) and inspect `Recipes[0].Steps[0]` — the same spurious `"ConditionExpressions": []` appears there too.
5. Test for key presence rather than value (`"ConditionExpressions" in step`): it is true against the emulator and false against AWS.
