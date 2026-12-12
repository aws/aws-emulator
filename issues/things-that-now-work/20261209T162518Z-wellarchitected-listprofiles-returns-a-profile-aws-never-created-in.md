Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-profile-workload-association-lifecycle
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-profile-workload-association-lifecycle
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|ListProfiles|2xx->2xx|$.ProfileSummaries[*].ProfileArn
Issue-Key: wellarchitected|ListProfiles|2xx->2xx|$.ProfileSummaries[*].ProfileDescription
Issue-Related: 20261209T084836Z-wellarchitected-profile-version-numbering-and-the-profile-template-question.md
Issue-Commit: d7ac3e4c8490310c3a783e922a3a987df411b0f7

# ListProfiles returns a profile AWS never created, in creation order, with sub-second timestamps

> _Note: this issue was identified against the code base at commit `d7ac3e4c8490310c3a783e922a3a987df411b0f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListProfiles

## Description
Cause 1 of 1: ListProfiles (GET /profileSummaries) serves a ProfileSummaries list whose membership, ordering and timestamp rendering all diverge from AWS, on fixture wellarchitected-profile-workload-association-lifecycle step task#6.

AWS: Smithy: ListProfiles -> ListProfilesOutput.ProfileSummaries (list of ProfileSummary), http GET /profileSummaries, code 200, paginated {inputToken: NextToken, outputToken: NextToken, pageSize: MaxResults}; ProfileSummary members ProfileArn, ProfileVersion (@length 1..32, @pattern ^[A-Za-z0-9-]+$), ProfileName, ProfileDescription, Owner, CreatedAt/UpdatedAt (smithy.api#Timestamp). ListProfiles enumerates exactly the profiles that CreateProfile actually accepted for the caller's account: a CreateProfile that AWS rejected with ValidationException leaves no profile behind, so it must not appear in any later listing. In the recording, the earlier CreateProfile in this fixture (the one that answers only one template question) is refused by AWS with a 400 ValidationException ('All questions must be answered: [...]' -- see the sibling cluster at the same fixture's task#2 / wellarchitected-profile-from-template-shares-and-deletion#task#8, owned by 20261209T084836Z-wellarchitected-workload-profile-association-drops-profile-metadata-prioritizedriskcounts-and.md), and ListProfiles at task#3 consequently returns an EMPTY ProfileSummaries. After the fully-answered profile is created, AWS's task#6 listing contains exactly ONE summary -- that profile -- and reports ProfileVersion as the dotted initial version string AWS assigns on create, with CreatedAt/UpdatedAt as whole-second epoch timestamps (every CreatedAt/UpdatedAt elsewhere in this corpus, e.g. the lens catalog's 1719497854, is a whole second).

Emulator: the task#6 listing carries TWO summaries. ProfileSummaries[0] is the profile that AWS never created (ProfileDescription 'answers one template question'), and the profile AWS does return is pushed to ProfileSummaries[1] -- i.e. the listing is ordered oldest-created first and includes a resource whose creating call AWS refused. In addition every summary reports ProfileVersion as a bare integer-looking string ('1') where AWS reports the dotted form ('1.0.0'), and CreatedAt/UpdatedAt are emitted as floats carrying sub-second precision (fractional epoch seconds) instead of whole seconds.

Why: a client that lists profiles to pick one for AssociateProfiles, or that counts/pages its profiles, sees a profile that does not exist on AWS and sees the one it just created in the wrong position -- so index-based or first-match selection binds the wrong ProfileArn, and MaxResults/NextToken paging shifts by one. A client that parses or compares ProfileVersion against GetProfile/profile-notification payloads sees a version string of a different shape than AWS's, and a client that serializes CreatedAt/UpdatedAt or uses them as equality keys sees a fractional timestamp AWS never emits.

Fix: the ListProfiles handler and the profile state it reads -- (a) the CreateProfile validation that must reject an incompletely-answered profile so it is never stored (shared root cause with the task#2 cluster named above), (b) the ListProfiles ordering/collection step so summaries come back in AWS's order with the most recently created profile first, (c) the profile-version assignment in profile state, and (d) the timestamp serializer for ProfileSummary.CreatedAt/UpdatedAt, which must truncate to whole seconds. The ProfileVersion string form is also reported, for other operations, by the open issue 20261209T084836Z-wellarchitected-profile-version-numbering-and-the-profile-template-question.md, and the sub-second-timestamp rendering for workloads by 20261209T084836Z-wellarchitected-workload-timestamps-carry-sub-second-precision-and-updateworkload.md; neither open issue carries this ListProfiles replay key, so this cluster is filed on its own.

Traces: wellarchitected-profile-workload-association-lifecycle#task#6 (ListProfiles, 200 vs 200, keys $.ProfileSummaries[0].ProfileArn, $.ProfileSummaries[0].ProfileDescription, $.ProfileSummaries[0].ProfileVersion, $.ProfileSummaries[0].CreatedAt, $.ProfileSummaries[0].UpdatedAt, $.ProfileSummaries[1]).

## Evidence
Fixture wellarchitected-profile-workload-association-lifecycle, step task#6, operation ListProfiles. Status matches (200 expected, 200 actual); the body diverges:

  $.ProfileSummaries[0].ProfileArn: expected the ARN of the fully-answered profile (recorded 'arn:aws:wellarchitected:us-west-2:000000000000:profile/d4fb8f518c6c7fada67b127e7d44221e'), got the ARN of the profile whose CreateProfile AWS refused (recorded '...:profile/74ec2a54c53e68a3a5042b3d99920725')
  $.ProfileSummaries[0].ProfileDescription: expected 'answers every template question', got 'answers one template question'
  $.ProfileSummaries[0].ProfileVersion: expected '1.0.0', got '1'
  $.ProfileSummaries[0].CreatedAt: expected a whole-second epoch timestamp (<shaped-not-asserted>), got 1796833386.0728579
  $.ProfileSummaries[0].UpdatedAt: expected a whole-second epoch timestamp (<shaped-not-asserted>), got 1796833386.0728579
  $.ProfileSummaries[1]: expected absent (AWS returns exactly one summary), got a second summary {'ProfileArn': '...:profile/d4fb8f518c6c7fada67b127e7d44221e', 'ProfileVersion': '1', 'ProfileName': ..., 'ProfileDescription': 'answers every template question', 'Owner': '000000000000', 'CreatedAt': 1796833386.0949636, 'UpdatedAt': 1796833386.0949636}

Requirement vs per-run values: the requirements are (1) ProfileSummaries contains only profiles whose CreateProfile was accepted, (2) the most recently created profile comes first, (3) ProfileVersion uses AWS's dotted initial-version form rather than a bare counter, (4) CreatedAt/UpdatedAt carry whole seconds. The literal ARNs, profile ids, profile names and epoch values above are this run's values filling those templates, not requirements. Corroborating step in the same fixture: task#3, where AWS's ListProfiles returns an EMPTY ProfileSummaries and the emulator already returns the phantom profile 74ec2a54c53e68a3a5042b3d99920725.

Smithy evidence: ListProfiles input {ProfileNamePrefix, ProfileOwnerType, NextToken, MaxResults range 1..50}, output {ProfileSummaries, NextToken}; ProfileSummary.ProfileVersion @length 1..32 @pattern ^[A-Za-z0-9-]+$; CreatedAt/UpdatedAt target smithy.api#Timestamp. The ordering rule and the dotted version form are recorded behavior only (the model states neither).

## Steps to Reproduce
1. Replay fixture wellarchitected-profile-workload-association-lifecycle against the emulator.
2. At task#2 the fixture calls CreateProfile with only one template question answered; AWS answers 400 ValidationException and stores nothing, while the emulator answers 200 and stores a profile.
3. At task#4 the fixture calls CreateProfile with every template question answered.
4. At task#6 call ListProfiles (GET /profileSummaries) for the same account.
5. Compare the recorded response with the emulator's: AWS returns one ProfileSummary -- the profile from step 3 -- with a dotted ProfileVersion and whole-second CreatedAt/UpdatedAt; the emulator returns two summaries, the phantom profile from step 2 first, ProfileVersion '1', and fractional-second CreatedAt/UpdatedAt.
6. Also compare task#3's ListProfiles, which AWS answers with an empty ProfileSummaries list.
