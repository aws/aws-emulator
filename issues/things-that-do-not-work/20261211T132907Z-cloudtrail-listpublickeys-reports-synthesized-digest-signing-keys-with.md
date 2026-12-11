Issue-Source: trace-sweep-divergence
Issue-Trace: cloudtrail-lookup-events-and-public-keys
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudtrail-lookup-events-and-public-keys
Issue-Shape-Id: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Key: cloudtrail|ListPublicKeys|2xx->2xx|$.PublicKeyList[*]
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: a813bcda39ff1ea549f4a3fbccecb3446e6ba77c

# cloudtrail ListPublicKeys reports synthesized digest-signing keys with a fabricated rotation schedule

> _Note: this issue was identified against the code base at commit `a813bcda39ff1ea549f4a3fbccecb3446e6ba77c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListPublicKeys

## Description
One net-new cause in what the ListPublicKeys read path puts on the wire: every PublicKey entry it answers for a Region/time window diverges from the keys the service publishes, in both the key material and the validity range that accompanies it.

Cause 1 of 1: ListPublicKeys answers derived key material on a derived rotation schedule instead of the Region's published digest-signing keys.
AWS: ListPublicKeys "Returns all public keys whose private keys were used to sign the digest files within the specified time range", and each entry is a PublicKey with Value ("The DER encoded public key value in PKCS#1 format"), Fingerprint ("The fingerprint of the public key"), ValidityStartTime and ValidityEndTime (Smithy: ListPublicKeys input StartTime/EndTime: Date; output PublicKeyList of PublicKey{Value: blob ByteBuffer, Fingerprint: String, ValidityStartTime/ValidityEndTime: Date}). The key pairs are the Region's, not the caller's — "CloudTrail uses different private and public key pairs per Region" — so the listing for a given Region and window is fixed, published data that is identical for every account, not a per-run or per-account value. Recorded behavior for the window this step asks about: 200 with a PublicKeyList whose entries are the Region's real keys, each a distinct 2048-bit PKCS#1 body with its own MD5 fingerprint, and each carrying a 30-day validity range (end - start = 2592000s) where the entries of one listing are minted within a second or two of each other (e.g. ValidityStartTime 1703797626 / ValidityEndTime 1706389626 next to ValidityStartTime 1703797625 / ValidityEndTime 1706389625). The requirement is the structure: for one window the service reports the Region's actual keys, whose fingerprint is the one a digest file names and whose Value verifies that digest's signature, and the entries of a single listing share one validity range rather than being spread across it.
Emulator: the 200 has the right shape and the right entry count, and the window filtering is right (the keys selected do fall in the window the step asks about), but no reported entry is a key the service publishes. Every entry's Value and Fingerprint is SYNTHESIZED — the modulus is SHA-256 run in counter mode over "<region>:<mint-instant>:<block>" and the fingerprint is the MD5 of that DER — and every validity range is placed by a derived schedule: a pair is minted every KEY_VALIDITY_SPAN/4 (7.5 days) at an offset obtained from SHA-256("<region>:rotation:<n>"), so the entries of one listing are staggered days apart instead of sharing a range (replay: expected entry 0 Fingerprint b55a1d48a635eaf6fe19e86747f1c8af, ValidityStartTime 1703797626, ValidityEndTime 1706389626, got Fingerprint fb1a5d84512edeeca638592e82574cd7, ValidityStartTime 1702050726, ValidityEndTime 1704642726; expected entry 1 Fingerprint 5d6afd740efeabd819d3b0abb1a371ac, ValidityStartTime 1703797625, got Fingerprint fb/5d-unrelated 2nd derived key with ValidityStartTime 1702158199, ValidityEndTime 1704750199). All four entries of the list diverge ($.PublicKeyList[0] through $.PublicKeyList[3]).
Why: ListPublicKeys exists so a client can validate a CloudTrail digest file — it looks the signing key up by the fingerprint the digest records and verifies the signature with the key's Value. Against the emulator the fingerprint named by any real digest file is never in the listing, the Value verifies nothing, and the validity ranges report a rotation cadence the service does not have, so digest validation, key-rotation inspection and any assertion on the Region's published keys all read values AWS never emits. Nothing here is a per-run or account-specific value: the same Region and window answer the same keys on every real call, which is why the corpus asserts them concretely (contrast the Date members the corpus marks '<shaped-not-asserted>').
Fix: the ListPublicKeys handler's key derivation and schedule — services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/list_public_keys.rs (keys_in_window / validity_start_millis / rotation_offset_millis place the validity ranges; key_of / public_key_der / modulus_of / fingerprint_of synthesize Value and Fingerprint). The window selection and the entry count are already right; what must change is that the reported keys and their validity ranges come from the Region's published key data rather than from a hash of the Region and the mint instant.
Traces: cloudtrail-lookup-events-and-public-keys#task#2.

No open issue covers this operation: the three open cloudtrail wire bundles (20261209T100636Z-cloudtrail-event-configuration-and-trail-status-responses-omit.md, ...-trail-configuration-validation-invalid-inputs-accepted-and.md, ...-trail-identifier-handling-malformed-arns-accepted-and.md) own the other cloudtrail clusters in this replay and none of them names ListPublicKeys.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (score 92.4%, 35 mismatched steps):
- cloudtrail-lookup-events-and-public-keys#task#2, operation ListPublicKeys, verdict=mismatch, expected_status 200 / actual_status 200, stub_path empty, owned_by empty (the one cloudtrail cluster in this replay that no open issue owns).
- divergence_key: service=cloudtrail|ListPublicKeys|status=200->200|keys=$.PublicKeyList[0],$.PublicKeyList[1],$.PublicKeyList[2],$.PublicKeyList[3] — i.e. every entry of the returned list diverges.
- detail, entry 0: expected {'Fingerprint': 'b55a1d48a635eaf6fe19e86747f1c8af', 'ValidityStartTime': 1703797626.0, 'ValidityEndTime': 1706389626.0, 'Value': 'MIIBCgKCAQEA2M1Y4jLocveQPbp3tCJbj3qbOUxmmLnYoDrK5QQbSSIwLsiMN8r6T7avsUf0ZCG8upCivSS/x5svHXRcJkvT5Drb3KjN+AzfwD6SJ5NXeR0LGgCKFqF7xi/geTZQv7SyVuxm2sCV28nhe5xxev/5I/AxCwijSVTIK+w6cpuz2s/0...'} ; got {'Fingerprint': 'fb1a5d84512edeeca638592e82574cd7', 'ValidityStartTime': 1702050726, 'ValidityEndTime': 1704642726, 'Value': 'MIIBCgKCAQEAoQsICne9BcPnFdEnDf5h8LV//0aSPXmbg9u29Jyim5baO/lcmWU3A8+hL0PSMPsy+8pZdb2sv40bZgBPGU0sijf2oHDRC1VHFkzWqJXlkcx2j7qvh8G6j+khc4C9PTOsCV2KfVQTsqnAvHOJyEplxA2vku37pN1DX5Z/difGmM+Y...'}.
- detail, entry 1: expected {'Fingerprint': '5d6afd740efeabd819d3b0abb1a371ac', 'ValidityStartTime': 1703797625.0, 'ValidityEndTime': 1706389625.0, ...} ; got {'Fingerprint': 'fb1a...'-unrelated second derived key, 'ValidityStartTime': 1702158199, 'ValidityEndTime': 1704750199, ...}.
- Expected ranges: both recorded entries span exactly 2592000s (30 days) and start within one second of each other. Emulator ranges: same 30-day span, but the two entries' starts lie 107473s (~1.24 days) apart and neither coincides with a recorded start — the schedule is derived in the handler (rotation every 7.5 days plus a SHA-256-derived offset), as is each key's modulus (SHA-256 counter mode) and fingerprint (MD5 of the derived DER).

## Steps to Reproduce
1. Clone the repo, build and boot the emulator from this checkout.
2. Call replay_wire_corpus on simparity-wire-aws-v1 and read the service=cloudtrail cluster for operation ListPublicKeys (fixture cloudtrail-lookup-events-and-public-keys, step task#2).
3. By hand: call ListPublicKeys with the StartTime/EndTime window that fixture uses (a us-west-2 window inside the recorded keys' validity range) and compare the 200 body against the recording: expect each entry's Fingerprint/Value to be one of the Region's published digest-signing keys and all entries of the listing to carry the same 30-day validity range (e.g. 1703797626..1706389626); observe four entries whose Value/Fingerprint are hash-derived and whose ValidityStartTime values are staggered across the window (1702050726, 1702158199, ...).
4. Call it twice with the same window: the answers are self-consistent, confirming the values are derived from Region+instant in services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/ops/list_public_keys.rs rather than read from the Region's published key data.
