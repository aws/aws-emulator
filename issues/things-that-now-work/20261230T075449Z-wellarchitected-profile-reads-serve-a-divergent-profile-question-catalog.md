Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-tool-profile-lifecycle
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-tool-profile-lifecycle wellarchitected-workload-profile-version-upgrade wellarchitected-profile-workload-association-lifecycle
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|UpdateProfile|2xx->2xx|$.Profile.ProfileQuestions[*]
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionChoices[*].ChoiceId
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionChoices[*].ChoiceTitle
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*]
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionChoices[*].ChoiceDescription
Issue-Key: wellarchitected|GetProfile|2xx->2xx|$.Profile.ProfileQuestions[*].QuestionDescription
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: bab69719bb4662becb694befccdd735a690e4638

# Profile reads serve a divergent profile-question catalog and UpdateProfile projects the whole questionnaire

## Resolution

Three faults, one in the write path's projection and two in the catalog data.

* `UpdateProfile` answered with `ProfileRecord::to_profile()`, the READ projection, so a revision
  reported the published questionnaire. The revising operation answers with the answers it
  recorded: `state/profiles.rs::revised_profile_questions` emits one row per question the request
  answered, in the order the request answered them, carrying that question and the choices now in
  force for it and none of the text that describes the question, then the profile's other answers
  as a read projects them. The selection is read from the stored answers, so a choice named twice
  is reported once. That closes cause 1.
* The improvement-priority question now publishes all fourteen priorities under their published
  ids and titles at their published positions (`priority-perf-efficiency`,
  `priority-org-cost-aware`, `priority-sustainability`, `priority-org-sus-aware`,
  `priority-fundamental-bp` replace the ids this emulator had invented), which is the write
  vocabulary too. That closes causes 2 and 3.
* The questionnaire's prose now carries the ASCII apostrophe (U+0027) the service serves it with,
  in every string of the table, where the module had deliberately carried U+2019. That closes the
  punctuation half of cause 4.

RESIDUE, for whoever picks the remaining keys up: `ProfileQuestions[*].QuestionDescription` and
`[*].QuestionChoices[*].ChoiceDescription` are long-form published PROSE. A wire replay withholds
the recorded value and neither the model nor this checkout carries that text, so the table keeps
this emulator's own authored guidance for the descriptions (the module documents which prose is
published and which is this emulator's). The three replay keys still failing
(`GetProfile|$.Profile.ProfileQuestions[*]` at the `profile-industry` element,
`…ChoiceDescription`, `…QuestionDescription`) are all that prose; everything about the catalog that
is structure, vocabulary, order, bounds and punctuation is pinned by
`tests/all/published_profile_question_text.rs`, `tests/all/published_profile_questions.rs` and
`tests/all/profile_revision_answer_projection.rs`, so closing the residue is a data edit in one
table.

> _Note: this issue was identified against the code base at commit `bab69719bb4662becb694befccdd735a690e4638`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetProfile

## Description
Four net-new causes, all in how a profile's ProfileQuestions are recorded and projected. They share one fault: the profile-question catalog the emulator seeds (and the projection every profile read is built by) is not the questionnaire AWS publishes, and UpdateProfile projects it where AWS projects only the answers.

Cause 1 of 4: UpdateProfile returns the full template questionnaire instead of the profile's answered questions.
AWS: Smithy UpdateProfile (PATCH, 200) -> UpdateProfileOutput.Profile, whose ProfileQuestions is a list of ProfileQuestion (QuestionId, QuestionTitle, QuestionDescription, QuestionChoices, SelectedChoiceIds, MinSelectedChoices, MaxSelectedChoices); the request carries ProfileQuestionUpdate entries (QuestionId + SelectedChoiceIds). Recorded behavior only for which questions the reply carries: AWS answers the questions the profile ANSWERS, in answer form — the first entry is {QuestionId: 'profile-industry', SelectedChoiceIds: [<the choice ids the update selected>]} with no title, description or choice list.
Emulator: ProfileQuestions[0] is the first question of the seeded template instead — {QuestionId: 'org-cloud-adoption-phase', QuestionTitle: 'What is the current cloud adoption phase for the organization architecting or operating the workloads in this profile?', QuestionDescription: ..., QuestionChoices: [adoption-envision, ...]} — i.e. the whole published questionnaire is projected whatever the update answered.
Why: a client that round-trips UpdateProfile to learn which choices are now in force reads a questionnaire, not its answers; the question it just answered is not at the position AWS puts it, so answer-diffing and optimistic UI updates read the wrong selections.
Fix: the projection the write path answers with — crate::state::ProfileRecord::to_profile(), which services/service-com-amazonaws-wellarchitected-wellarchitectedapiservicelambda/src/ops/update_profile.rs:216 returns verbatim; UpdateProfile must project the recorded answers, not the template.
Traces: wellarchitected-tool-profile-lifecycle#task#5.

Cause 2 of 4: the profile-industry question's choice ids and titles are not AWS's.
AWS: recorded behavior only (the model types QuestionChoices as ProfileQuestionChoices of ChoiceId/ChoiceTitle/ChoiceDescription but publishes no values). AWS's improvement-priority question offers, among others, ChoiceId 'priority-perf-efficiency' titled 'Improve workload performance efficiency', 'priority-org-cost-aware' titled 'Increase organizational cost awareness', 'priority-sustainability' titled 'Improve workload sustainability', 'priority-org-sus-aware' titled 'Improve organizational sustainability awareness', 'priority-fundamental-bp' titled 'Improve knowledge of AWS fundamental architectural and operational best practices', and titles the readiness choice 'Improve operational readiness'.
Emulator: GetProfile answers the same positions with different ids and titles — 'priority-performance-efficiency' / 'Evaluate performance efficiency', 'priority-sustainability' / 'Evaluate sustainability impact' at the position of 'priority-org-cost-aware', 'priority-migration-readiness' / 'Evaluate migration readiness', 'priority-modernization' / 'Evaluate modernization opportunities', 'priority-other' / 'Another improvement priority', and 'Evaluate operational readiness' for the readiness choice. The ChoiceIds are the vocabulary UpdateProfile/CreateProfile accept, so the emulator accepts ids AWS does not and refuses AWS's.
Why: a client that selects a ChoiceId AWS publishes (e.g. 'priority-perf-efficiency') cannot answer the profile at all, and a profile answered against the emulator carries choice ids real AWS rejects.
Fix: the seeded profile-question catalog in crate::state (the rows OfficialProfile/profile-template content is stated in) that ProfileRecord::to_profile() projects.
Traces: wellarchitected-workload-profile-version-upgrade#task#6.

Cause 3 of 4: GetProfile's question list does not carry AWS's profile-industry question at the position AWS serves it.
AWS: recorded behavior only — GetProfile's Profile.ProfileQuestions[3] is QuestionId 'profile-industry' with QuestionChoices beginning 'priority-cloud-strategy' ('Evaluate organizational cloud strategy and priorities'), 'priority-ops-readiness' ('Improve operational readiness'), 'priority-ops-efficiency' ('Improve operational efficiency'), 'priority-ops-incident-response', 'priority-monitoring-observability', 'priority-availability', each with its published ChoiceDescription.
Emulator: that entry is reported missing at index 3 — the served list does not contain AWS's question with those choices at that position.
Why: the questionnaire a client renders and answers from GetProfile is positionally and structurally different from AWS's, so any code that indexes the list or looks up a question by its published id fails.
Fix: the same seeded profile-question catalog and its ordering, read by crate::state::ProfileRecord::to_profile().
Traces: wellarchitected-tool-profile-lifecycle#task#6.

Cause 4 of 4: the question and choice prose in a profile read is not AWS's published text.
AWS: recorded behavior only — the cloud-adoption question's QuestionDescription begins "Consider your organization's experience and education about cloud best practices." (ASCII apostrophe) and each QuestionChoice carries AWS's published ChoiceDescription.
Emulator: GetProfile returns the description with a different apostrophe character ('organization\u2019s') and different ChoiceDescription prose for choices 1, 2 and 4 of question 0 and for every choice of questions 1, 2 and 3.
Why: the descriptions are what a console or report renders to a reviewer; a client comparing served text against AWS's published questionnaire (or hashing it) sees content AWS never published.
Fix: the prose of the seeded profile-question catalog in crate::state, the single source every profile read projects.
Traces: wellarchitected-profile-workload-association-lifecycle#task#5.

Not covered by anything already filed: the replay reports no owner for any of these four clusters. The RESOLVED issue 20261229T140128Z-wellarchitected-built-in-catalog-content-and-response-bodies-diverge.md touched built-in catalog content, and a resolved issue never covers a live failure; the OPEN 20261217T021345Z-wellarchitected-getprofiletemplate-serves-a-profile-template-without-the-published.md carries only the GetProfileTemplate replay key, so its replay does not exercise GetProfile or UpdateProfile.

## Evidence
Cause 1 — cluster service=wellarchitected|UpdateProfile|status=200->200|keys=$.Profile.ProfileQuestions[0], fixture wellarchitected-tool-profile-lifecycle step task#5, verdict mismatch, expected_status 200, actual_status 200. Detail: "$.Profile.ProfileQuestions[0]: missing (expected {'QuestionId': 'profile-industry', 'SelectedChoiceIds': ['priority-ops-readiness', 'priority-ops-efficiency']}, got {'QuestionId': 'org-cloud-adoption-phase', 'QuestionTitle': 'What is the current cloud adoption phase for the organization architecting or operating the workloads in this profile?', 'QuestionDescription': 'Consider your organization\u2019s experience ...', 'QuestionChoices': [{'ChoiceId': 'adoption-envision', 'ChoiceTitle': 'Envision Adoption Phase', ...}]})".

Cause 2 — cluster service=wellarchitected|GetProfile|status=200->200 over $.Profile.ProfileQuestions[3].QuestionChoices[*], fixture wellarchitected-workload-profile-version-upgrade step task#6. Detail: ChoiceTitle[1] expected 'Improve operational readiness', got 'Evaluate operational readiness'; ChoiceId[8] expected 'priority-perf-efficiency', got 'priority-performance-efficiency'; ChoiceTitle[8] expected 'Improve workload performance efficiency', got 'Evaluate performance efficiency'; ChoiceTitle[9] expected 'Improve workload cost optimization', got 'Evaluate cost optimization'; ChoiceId[10] expected 'priority-org-cost-aware', got 'priority-sustainability'; ChoiceTitle[10] expected 'Increase organizational cost awareness', got 'Evaluate sustainability impact'; ChoiceId[11] expected 'priority-sustainability', got 'priority-migration-readiness'; ChoiceId[12] expected 'priority-org-sus-aware', got 'priority-modernization'; ChoiceId[13] expected 'priority-fundamental-bp', got 'priority-other'.

Cause 3 — cluster service=wellarchitected|GetProfile|status=200->200|keys=$.Profile.ProfileQuestions[3], fixture wellarchitected-tool-profile-lifecycle step task#6. Detail: "$.Profile.ProfileQuestions[3]: missing (expected {'QuestionId': 'profile-industry', 'QuestionTitle': '<shaped-not-asserted>', 'QuestionDescription': '<shaped-not-asserted>', 'QuestionChoices': [{'ChoiceId': 'priority-cloud-strategy', 'ChoiceTitle': 'Evaluate organizational cloud strategy and priorities', ...}, {'ChoiceId': 'priority-ops-readiness', 'ChoiceTitle': 'Improve operational readiness', ...}, {'ChoiceId': 'priority-ops-efficiency', 'ChoiceTitle': 'Improve operational efficiency', ...}, ...]})".

Cause 4 — cluster service=wellarchitected|GetProfile|status=200->200 over $.Profile.ProfileQuestions[0..3].QuestionDescription and .QuestionChoices[*].ChoiceDescription, fixture wellarchitected-profile-workload-association-lifecycle step task#5. Detail: QuestionDescription expected "Consider your organization's experience and education about cloud best practices. ...", got 'Consider your organization\u2019s experience and education about cloud best practices. ...', plus ChoiceDescription mismatches across questions 0..3.

## Steps to Reproduce
Replay the wire fixtures wellarchitected-tool-profile-lifecycle (steps task#5 and task#6), wellarchitected-workload-profile-version-upgrade (task#6) and wellarchitected-profile-workload-association-lifecycle (task#5). By hand: CreateProfile, then UpdateProfile with ProfileQuestions naming QuestionId 'profile-industry' and SelectedChoiceIds ['priority-ops-readiness','priority-ops-efficiency'] — AWS's reply carries ProfileQuestions[0] = {QuestionId 'profile-industry', SelectedChoiceIds [...]}, the emulator's carries the full 'org-cloud-adoption-phase' template question. Then GetProfile on the same ProfileArn and read Profile.ProfileQuestions: AWS puts 'profile-industry' at index 3 with choices priority-cloud-strategy / priority-ops-readiness / priority-ops-efficiency / ... / priority-perf-efficiency / priority-org-cost-aware / priority-sustainability / priority-org-sus-aware / priority-fundamental-bp; the emulator serves differently titled choices and the ids priority-performance-efficiency / priority-migration-readiness / priority-modernization / priority-other. Finally UpdateProfile selecting AWS's ChoiceId 'priority-perf-efficiency' to see the emulator refuse a choice AWS publishes.
