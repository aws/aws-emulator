Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.put-object-encoded-word-metadata-spellings-read-back-as-one-value
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3.put-object-encoded-word-metadata-spellings-read-back-as-one-value|run#10|AssertionError|assert label["q-spelling"] == label["b-spelling"], (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: 5c08733755d7b531b14958e89f03578d324f335b

# s3: RFC 2047 encoded-word user metadata is echoed in the spelling it was sent in, so the 'Q' and 'B' encoded-words of one text read back as two different values instead of one canonical value

> _Note: this issue was identified against the code base at commit `5c08733755d7b531b14958e89f03578d324f335b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutObject

## Description
This issue carries 1 root cause.

Related resolved work (it does not cover this check, and the two requirements are compatible — see the AWS paragraph): 20261207T182741Z-s3-non-ascii-user-metadata-is-not-stored.md is status fixed and carried a DIFFERENT check (s3.object-metadata-unicode-value-round-trip), which asked that a 'B' (base64) encoded-word survive HeadObject/GetObject byte-identical. Reading that as "store the header opaquely" satisfies the 'B' case by accident and breaks this one: both requirements hold only if the canonical read-back form IS the UTF-8 base64 ('B') encoded-word.

Cause 1 of 1: PutObject user metadata whose value is an RFC 2047 encoded-word is returned by HeadObject/GetObject in whichever spelling the caller sent, so the quoted-printable ('Q') and base64 ('B') encoded-words of the SAME text read back as two different values. Failing check id for this cause: s3.put-object-encoded-word-metadata-spellings-read-back-as-one-value.

AWS: Smithy com.amazonaws.s3#PutObjectRequest$Metadata (and HeadObjectOutput$Metadata / GetObjectOutput$Metadata) is map<MetadataKey, MetadataValue> of plain strings bound with httpPrefixHeaders "x-amz-meta-"; the model declares no charset, encoding or canonical form, so the normalization itself is recorded behavior only (https://docs.aws.amazon.com/AmazonS3/latest/userguide/UsingMetadata.html). Recorded behaviour, taken from the two recordings together: an ASCII-only value reads back verbatim ('AMAZONS3' -> 'AMAZONS3'); a non-ASCII value carried as an RFC 2047 encoded-word is normalized to ONE canonical representation, so the 'Q' word '=?UTF-8?Q?caf=C3=A9?=' and the 'B' word '=?UTF-8?B?Y2Fmw6k=?=' of the same text both read back as the SAME string, and that string decodes (RFC 2047) back to the original text ('café'). The sibling recording s3.object-metadata-unicode-value-round-trip pins which spelling is canonical: a value sent as the UTF-8 base64 ('B') encoded-word comes back byte-identical, so the canonical form is the 'B' encoded-word over the UTF-8 bytes of the text. The requirement is that pair of rules — one value for both spellings, decoding to the caller's text, with the 'B' word returned unchanged — and not any single recording's string: the fixed part is the encoded-word syntax, its variable part is the caller's own text. No request here is refused; every call answers 200.

Emulator: HeadObject returns Metadata['label'] exactly as submitted for each spelling — '=?UTF-8?Q?caf=C3=A9?=' for the object written with the 'Q' word and '=?UTF-8?B?Y2Fmw6k=?=' for the object written with the 'B' word (replay detail: "AssertionError: the Q spelling read back as '=?UTF-8?Q?caf=C3=A9?=' and the B spelling of the same text as '=?UTF-8?B?Y2Fmw6k=?='; expected one value for both"). The metadata key set and the ASCII-only value are correct; only the normalization is missing. The decode-to-text assertions and the GetObject metadata assertion behind the failing one were not reached in this run.

Why: a client that writes the same non-ASCII metadata text through two code paths (one SDK or library emitting 'Q' words, another emitting 'B' words) sees two different stored values for one text, so equality comparisons, de-duplication, indexing and cache keys built on the metadata value disagree with each other, and a reader whose decoder only accepts the canonical spelling cannot read metadata written by the other path. It also makes the value unusable as a stable identity for the text it encodes.

Fix: the S3 object-metadata path — the PutObject (and CopyObject / CreateMultipartUpload, which share this state) capture of x-amz-meta-* headers and the HeadObject/GetObject metadata serializer: an RFC 2047 encoded-word value must be decoded to its text and re-emitted in the one canonical spelling (the UTF-8 base64 'B' encoded-word), so that the 'B' form is returned unchanged and the 'Q' form of the same text returns the identical canonical string, while a value that is not an encoded-word (plain ASCII) is still returned verbatim.

Traces: s3.put-object-encoded-word-metadata-spellings-read-back-as-one-value (the Q==B assertion is reached first; the decode-to-'café' assertions and the GetObject metadata assertion follow it).

## Evidence
Behavioral suite simparity-behavioral-aws-v1, service heading `### s3`. The check is marked neither ALREADY FILED nor OWNED by an open issue.

[mismatch] s3.put-object-encoded-word-metadata-spellings-read-back-as-one-value
  File "check_s3_put_object_encoded_word_metadata_spellings_read_back_as_one_value.py", line 84, in run
    assert label["q-spelling"] == label["b-spelling"]
  AssertionError: the Q spelling read back as '=?UTF-8?Q?caf=C3=A9?=' and the B spelling of the same text as '=?UTF-8?B?Y2Fmw6k=?='; expected one value for both

Requests: three PutObject calls into one bucket, Key 'ascii' with Metadata={'label': 'AMAZONS3'}, Key 'q-spelling' with Metadata={'label': '=?UTF-8?Q?caf=C3=A9?='}, Key 'b-spelling' with Metadata={'label': '=?UTF-8?B?Y2Fmw6k=?='}; then HeadObject on each.

Expected (AWS):
  - HeadObject on each key returns metadata keys exactly ['label'] (observed).
  - label['ascii'] == 'AMAZONS3' (observed).
  - label['q-spelling'] == label['b-spelling'] — one canonical value for both spellings, and per the sibling recording that canonical value is the 'B' word, i.e. '=?UTF-8?B?Y2Fmw6k=?=' here.
  - RFC 2047 decoding each of those values yields 'café'.
  - GetObject on 'q-spelling' returns body b'q-spelling' and Metadata {'label': <the same canonical value>}.

Actual (emulator): each object's value is returned in the spelling it was written with, so the two differ. HTTP status is 200 throughout and no error code or message is involved. 'café' and the two encoded-words are the recording's text; the requirement is the normalization rule, with the text itself taken from the request.

## Steps to Reproduce
1. git clone the mockforge-aws-emulator repo and boot the emulator built from that checkout.
2. CreateBucket <bucket> (with CreateBucketConfiguration.LocationConstraint outside us-east-1).
3. PutObject(Bucket=<bucket>, Key='ascii', Body=b'ascii', Metadata={'label': 'AMAZONS3'}).
4. PutObject(Bucket=<bucket>, Key='q-spelling', Body=b'q-spelling', Metadata={'label': '=?UTF-8?Q?caf=C3=A9?='}).
5. PutObject(Bucket=<bucket>, Key='b-spelling', Body=b'b-spelling', Metadata={'label': '=?UTF-8?B?Y2Fmw6k=?='}).
6. HeadObject each key and read Metadata['label']: AWS returns 'AMAZONS3' for 'ascii' and the SAME canonical encoded-word (the 'B' form '=?UTF-8?B?Y2Fmw6k=?=') for both 'q-spelling' and 'b-spelling'; the emulator returns the Q word for one and the B word for the other.
7. RFC 2047-decode both values: each must stand for 'café'.
8. GetObject 'q-spelling' and confirm Metadata['label'] equals the HeadObject value.
9. Re-replay s3.put-object-encoded-word-metadata-spellings-read-back-as-one-value, and also re-replay s3.object-metadata-unicode-value-round-trip (the resolved issue 20261207T182741Z) to confirm the 'B' word still round-trips byte-identical; both must pass before closing.
