Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm-pca.root-ca-subject-of-custom-object-identifiers-signs-as-requested acm-pca.rpcv2-cbor-blob-member-sent-as-text-rejected
Issue-Shape-Id: com.amazonaws.acmpca#ACMPrivateCA
Issue-Key: acm-pca|CreateCertificateAuthority|InvalidArgsException
Issue-Key: acm-pca.rpcv2-cbor-blob-member-sent-as-text-rejected|run#9|AssertionError|assert got == (400, "SerializationException", None), (
Issue-Finder-Service: com.amazonaws.acmpca#ACMPrivateCA
Issue-Trace-Services: com.amazonaws.acmpca#ACMPrivateCA
Issue-Commit: 9b6b0139861469831f4a3e1daf1fa05271da503c

# acm-pca: CustomAttributes-only Subject refused as unencodable, and an rpcv2Cbor blob sent as a text string is refused as ValidationException instead of SerializationException (2 causes)

> _Note: this issue was identified against the code base at commit `9b6b0139861469831f4a3e1daf1fa05271da503c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCertificateAuthority, IssueCertificate

## Description
Two distinct root causes in the acm-pca emulator. Cause 1 of 2 blocks a whole supported way of expressing a certificate subject; Cause 2 of 2 misclassifies a protocol-level deserialization failure.

=== Cause 1 of 2: CreateCertificateAuthority refuses a Subject given only as CustomAttributes ===
Failing check: acm-pca.root-ca-subject-of-custom-object-identifiers-signs-as-requested

AWS:      Smithy (ACMPrivateCA 2017-08-22): ASN1Subject.CustomAttributes targets CustomAttributeList with @length min 1 max 150; each CustomAttribute has required ObjectIdentifier (CustomObjectIdentifier, @length 0..64, @pattern ^([0-2])\.([0-9]|([0-3][0-9]))((\.([0-9]+)){0,126})$) and required Value (String1To256, @length 1..256). ASN1Subject's own documentation states the Subject "must contain an X.500 distinguished name (DN). A DN is a sequence of relative distinguished names (RDNs)", and CustomAttributes is documented as exactly that: "a sequence of one or more X.500 relative distinguished names (RDNs), each of which consists of an object identifier (OID) and a value". A Subject consisting ONLY of CustomAttributes is therefore a complete, legal DN and AWS accepts it: CreateCertificateAuthority succeeds, DescribeCertificateAuthority echoes the Subject back as {"CustomAttributes": [...]} unchanged, the CA's own CSR (GetCertificateAuthorityCsr) carries exactly those attributes as one RDN each in the order supplied, the self-signed root certificate issued from arn:aws:acm-pca:::template/RootCACertificate/V1 carries the same subject and is self-issued, and every leaf the CA signs carries that same sequence as its issuer. Standard attributes mixed with CustomAttributes in one Subject is the case AWS refuses, with InvalidArgsException and the message "Subject can either have standard attributes or custom attributes but not both." (recorded behavior for the message text; the model documents InvalidArgsException only as "One or more of the specified arguments was not valid."). The emulator already gets that mixed-subject refusal right - it is the legal, custom-only subject it rejects.

Emulator: CreateCertificateAuthority with CertificateAuthorityConfiguration.Subject = {"CustomAttributes": [{ObjectIdentifier: 2.5.4.3, Value: <cn>}, {ObjectIdentifier: 2.5.4.10, Value: <org>}, {ObjectIdentifier: <private OID under the 2.25 UUID arc>, Value: <label>}]}, CertificateAuthorityType=ROOT, UsageMode=SHORT_LIVED_CERTIFICATE is refused outright with HTTP 400 InvalidArgsException and the message "CertificateAuthorityConfiguration.Subject cannot be encoded as an X.500 distinguished name". No CA is created, so the CSR, root-signing and leaf-issuer behavior behind it is never reached. In that message the whole text is fixed emulator-invented wording with no variable parts, and it is not a message AWS produces for any CreateCertificateAuthority input - AWS has no "cannot be encoded as an X.500 distinguished name" refusal class for a well-formed CustomAttributes list.

Why:      A client that names subject attributes by OID - the documented route for any attribute type ACM PCA does not expose as a named member, including privately registered arcs - cannot create a CA at all. The refusal is at creation time, so there is no workaround: private PKIs whose naming scheme is not expressible through CommonName/Organization/etc. are entirely unservable, and a client that handles InvalidArgsException as "my arguments are wrong" will report a caller bug for a request AWS accepts.

Fix:      CreateCertificateAuthority's Subject validation - it must accept a Subject whose only populated member is CustomAttributes, and reserve InvalidArgsException for the mixed standard+custom case (whose message it already has right). The DN encoder behind it must emit one RDN per CustomAttribute, preserving the supplied order and each attribute's OID and value, and that encoded name must flow through to DescribeCertificateAuthority's echoed Subject, the generated CSR subject, the self-signed root certificate's subject (which must equal its issuer) and the issuer name stamped onto leaves signed by that CA.

=== Cause 2 of 2: rpcv2Cbor blob member sent as a CBOR text string refused with the wrong error shape ===
Failing check: acm-pca.rpcv2-cbor-blob-member-sent-as-text-rejected

AWS:      Smithy: the ACMPrivateCA service supports protocols awsJson1_1 and rpcv2Cbor; IssueCertificate.Csr is required and targets CsrBlob, a blob with @length min 1 max 32768. In RPC v2 CBOR a blob member is encoded as a CBOR byte string (major type 2); a text string (major type 3) in that position cannot be deserialized into the modeled shape, so the request never reaches the operation. AWS answers that with HTTP 400 and the error shape SerializationException, and the CBOR error body carries ONLY the __type member - there is no message member at all (recorded behavior; SerializationException is not an error modeled on IssueCertificate, it is the protocol's deserialization refusal). The legal neighbour confirms the boundary: the identical PEM bytes sent as a CBOR byte string deserialize and reach the CA lookup, which refuses the absent CA with 400 ResourceNotFoundException and the message "Could not find specified CA" (fixed text, no variable parts) - the emulator gets that neighbour right.

Emulator: the same request with Csr as a CBOR text string is answered HTTP 400 with __type ValidationException and a message member "invalid input: unexpected type string at position 187: expected bytes". Two things diverge: the error code is ValidationException where AWS uses SerializationException (ValidationException is not among IssueCertificate's modeled errors - ConflictException, InvalidArgsException, InvalidArnException, InvalidStateException, LimitExceededException, MalformedCSRException, RequestFailedException, RequestInProgressException, ResourceNotFoundException - nor an acm-pca common error), and the body carries a message where AWS's carries none, so the body has a member beyond __type. In the emulator's message the text "invalid input: unexpected type", "at position" and "expected" is fixed emulator wording while "string", "187" and "bytes" are derived from the request's CBOR encoding - a byte offset into the request body that AWS never discloses; none of it belongs in the response.

Why:      SDKs and clients classify SerializationException as a non-retryable protocol/marshalling fault distinct from a modeled service ValidationException: retry policies, error-shape dispatch tables and generated exception hierarchies branch on the __type. A client that encodes a blob wrongly gets routed into service-validation handling instead of protocol handling, and code that switches on the modeled error set sees a shape IssueCertificate never declares. The extra message member also leaks the emulator's decoder internals (a byte offset in the caller's body) on a path where AWS returns a bare error.

Fix:      The rpcv2Cbor request deserializer for acm-pca - when a CBOR item's major type does not match the target member's shape (text string where a blob is modeled), it must raise the protocol deserialization refusal and the error serializer must render it as HTTP 400 with __type SerializationException and no message member, rather than mapping decode failures onto ValidationException with a decoder diagnostic. Responses on this path must keep the smithy-protocol: rpc-v2-cbor and Content-Type: application/cbor headers the emulator already sets correctly.

## Evidence
Cause 1 of 2 - check acm-pca.root-ca-subject-of-custom-object-identifiers-signs-as-requested:
  Expected: CreateCertificateAuthority(CertificateAuthorityConfiguration={KeyAlgorithm: RSA_2048, SigningAlgorithm: SHA256WITHRSA, Subject: {CustomAttributes: [{2.5.4.3, <cn>}, {2.5.4.10, <org>}, {<2.25.x private OID>, <label>}]}}, CertificateAuthorityType=ROOT, UsageMode=SHORT_LIVED_CERTIFICATE) succeeds and returns a certificate-authority ARN; Describe echoes the same CustomAttributes list; CSR/root-cert subject and leaf issuer each equal that OID/value sequence in order.
  Actual:   botocore.errorfactory.InvalidArgsException: An error occurred (InvalidArgsException) when calling the CreateCertificateAuthority operation: CertificateAuthorityConfiguration.Subject cannot be encoded as an X.500 distinguished name
  Neighbour that passes: a Subject of CommonName plus one CustomAttribute is correctly refused with InvalidArgsException "Subject can either have standard attributes or custom attributes but not both."

Cause 2 of 2 - check acm-pca.rpcv2-cbor-blob-member-sent-as-text-rejected:
  Request: POST /service/ACMPrivateCA/operation/IssueCertificate, headers smithy-protocol: rpc-v2-cbor, Content-Type: application/cbor, body = CBOR map {CertificateAuthorityArn, SigningAlgorithm: SHA256WITHRSA, Validity: {Value: 30, Type: DAYS}, Csr: <PEM bytes as a CBOR TEXT string, major type 3>}
  Expected: (400, "SerializationException", None) and the error body's members == {"__type"} only
  Actual:   (400, "ValidationException", "invalid input: unexpected type string at position 187: expected bytes")
  Assertion: assert got == (400, "SerializationException", None) -> AssertionError: IssueCertificate with Csr as a CBOR text string answered (400, 'ValidationException', 'invalid input: unexpected type string at position 187: expected bytes')
  Neighbour that passes: the same bytes as a CBOR byte string (major type 2) answer (400, "ResourceNotFoundException", "Could not find specified CA").

## Steps to Reproduce
Cause 1 of 2:
1. pca = client("acm-pca"); call CreateCertificateAuthority with CertificateAuthorityConfiguration={"KeyAlgorithm": "RSA_2048", "SigningAlgorithm": "SHA256WITHRSA", "Subject": {"CustomAttributes": [{"ObjectIdentifier": "2.5.4.3", "Value": "<any CN>"}, {"ObjectIdentifier": "2.5.4.10", "Value": "<any org>"}, {"ObjectIdentifier": "2.25.329800735698586629295641978511506172918", "Value": "<any label>"}]}}, CertificateAuthorityType="ROOT", UsageMode="SHORT_LIVED_CERTIFICATE".
2. Observe InvalidArgsException "CertificateAuthorityConfiguration.Subject cannot be encoded as an X.500 distinguished name" instead of a created CA.
3. Once it is accepted, verify DescribeCertificateAuthority echoes the identical CustomAttributes list, GetCertificateAuthorityCsr's subject is exactly those three (OID, value) RDNs in order, the RootCACertificate/V1 certificate issued from that CSR is self-issued with the same subject, and a leaf signed under EndEntityCertificate/V1 carries that sequence as its issuer.

Cause 2 of 2:
1. Build a SigV4-signed POST to /service/ACMPrivateCA/operation/IssueCertificate with headers smithy-protocol: rpc-v2-cbor, Content-Type: application/cbor, Accept: application/cbor.
2. Body = definite-length CBOR map with CertificateAuthorityArn (a syntactically valid, non-existent certificate-authority ARN), SigningAlgorithm "SHA256WITHRSA", Validity {Value: 30, Type: "DAYS"}, and Csr encoded as a CBOR text string (major type 3) holding a PEM certificate request.
3. Observe 400 with __type ValidationException and a message member; expected 400 with __type SerializationException and no other members.
4. Re-send with Csr as a CBOR byte string (major type 2) to confirm the neighbour still answers 400 ResourceNotFoundException "Could not find specified CA".
