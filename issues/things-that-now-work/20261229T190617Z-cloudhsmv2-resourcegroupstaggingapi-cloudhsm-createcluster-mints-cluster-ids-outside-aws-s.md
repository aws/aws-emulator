Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudhsmv2__resourcegroupstaggingapi.tag-resources-unknown-cluster-fails-its-entry-only-rejected
Issue-Key: cloudhsmv2__resourcegroupstaggingapi.tag-resources-unknown-cluster-fails-its-entry-only-rejected|run#8|AssertionError|assert _CLUSTER_ID.fullmatch(live_id), "CreateCluster returned an id not of the form the unknown id takes"
Issue-Finder-Service: com.amazonaws.cloudhsmv2#BaldrApiService
Issue-Trace-Services: com.amazonaws.cloudhsmv2#BaldrApiService com.amazonaws.resourcegroupstaggingapi#ResourceGroupsTaggingAPI_20170126
Issue-Commit: e44cf815bbfe87374e9078f60f42665f8d71ef77

# CloudHSM CreateCluster mints cluster ids outside AWS's lowercase base32 class (uppercase letters appear)

> _Note: this issue was identified against the code base at commit `e44cf815bbfe87374e9078f60f42665f8d71ef77`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: the ClusterId CreateCluster mints is not of the form CloudHSM issues.
AWS: Smithy: Cluster.ClusterId targets ClusterId with pattern ^cluster-[2-7a-zA-Z]{11,16}$ — a wide acceptance pattern. Recorded behavior: the ids CloudHSM actually ISSUES are `cluster-` followed by exactly 11 characters drawn from the lowercase base32 alphabet [a-z2-7] (no uppercase), which is the form the check's generated "never-created" id also takes so that a real id and a synthetic one are indistinguishable in shape.
Emulator: cloudhsmv2 state.rs mints the body from ID_ALPHABET = "234567abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ", i.e. it folds digest bytes into a 58-character mixed-case alphabet, so a minted id commonly contains uppercase letters. The id satisfies the model's loose pattern but not the issued-id class, and the check asserting `cluster-[a-z2-7]{11}` over the id CreateCluster returned fails on the very first assertion (so the TagResources/UntagResources partial-failure behavior this check covers was never exercised and may hold further divergences).
Why: a client that validates, routes on, or canonicalises CloudHSM cluster ids against the issued form (lowercase base32, as every AWS-issued cluster id and every doc example shows) rejects or mis-handles the emulator's ids; ARNs built from them (arn:aws:cloudhsm:<region>:<account>:cluster/<id>) likewise carry a form no real account produces, and case-insensitive stores can collide two distinct emulator ids.
Fix: the id minting in cloudhsmv2's state (mint_cluster_id / ID_ALPHABET) — mint from the lowercase base32 alphabet [a-z2-7]; the sibling hsm-/backup- minters share the same alphabet constant and need the same treatment.
Traces: services/service-com-amazonaws-cloudhsmv2-baldrapiservice/src/state.rs:256 (ID_ALPHABET), :260 (ID_BODY_LEN), :646-655 (mint_cluster_id), :726-733 (encode_in_id_alphabet); minted at src/ops/create_cluster.rs:285. Failing check: cloudhsmv2__resourcegroupstaggingapi.tag-resources-unknown-cluster-fails-its-entry-only-rejected.

## Evidence
Expected: CreateCluster returns a ClusterId matching ^cluster-[a-z2-7]{11}$ (the same form a never-created id takes). Actual: AssertionError: CreateCluster returned an id not of the form the unknown id takes — the returned id matches only the looser modelled ^cluster-[2-7a-zA-Z]{11,16}$ (it contains characters outside [a-z2-7]), because the emulator folds its digest into the mixed-case 58-character ID_ALPHABET.

## Steps to Reproduce
CreateCluster(HsmType='hsm2m.medium', Mode='FIPS', SubnetIds=[one subnet]) and match the returned Cluster.ClusterId against ^cluster-[a-z2-7]{11}$; repeat a few times — ids carrying uppercase letters are returned.
