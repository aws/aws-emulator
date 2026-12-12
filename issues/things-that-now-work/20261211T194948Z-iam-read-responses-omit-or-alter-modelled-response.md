Issue-Source: trace-sweep-divergence
Issue-Trace: iam-acquire-role-name-held-by-plain-role-conflict
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iam-acquire-role-name-held-by-plain-role-conflict iam-create-role-path-and-name-pattern-edges iam-role-create-date-iso8601-utc iam-update-role-description-length-edges iam-list-roles-path-prefix-and-marker-length-edges iam-upload-signing-certificate-name-and-body-length-edges iam-identity-providers-saml-and-oidc-batch6 iam-add-client-id-to-openid-connect-provider
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam|GetRole|2xx->2xx|$.GetRoleResponse.GetRoleResult.Role.MaxSigninSessionDuration
Issue-Key: iam|ListRoles|2xx->2xx|$.ListRolesResponse.ListRolesResult.Roles.member.MaxSigninSessionDuration
Issue-Key: iam|UploadSigningCertificate|2xx->2xx|$.UploadSigningCertificateResponse.UploadSigningCertificateResult.Certificate.CertificateBody
Issue-Key: iam|ListSigningCertificates|2xx->2xx|$.ListSigningCertificatesResponse.ListSigningCertificatesResult.Certificates.member.CertificateBody
Issue-Key: iam|GetSAMLProvider|2xx->2xx|$.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLProviderUUID
Issue-Key: iam|GetOpenIDConnectProvider|2xx->2xx|$.GetOpenIDConnectProviderResponse.GetOpenIDConnectProviderResult.Url
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: b9413dd922e4cbeb7bc4869737d196360d2fdeae

# IAM read responses omit or alter modelled response members on roles, certificates and identity providers

> _Note: this issue was identified against the code base at commit `b9413dd922e4cbeb7bc4869737d196360d2fdeae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRole

## Description
6 causes, one fault family: a successful read (HTTP 200 on both sides) returns a response member the recorded AWS response does not have — either missing, or carrying a value that is not what the member is defined to hold.

Cause 1 of 6 — GetRole omits Role.MaxSigninSessionDuration.
AWS: Smithy Role.MaxSigninSessionDuration -> maxSigninSessionDurationType, integer, @range {min 3600, max 7776000}; documented as the maximum Sign-In duration for OAuth-based flows, independent of MaxSessionDuration. The recorded GetRole response carries it (value 3600, the member's floor, for a role created without an explicit setting).
Emulator: the member is absent from GetRoleResult.Role.
Why: a client reading a role's sign-in duration gets None and cannot distinguish 'unset' from 'not served'; code that reads the member unconditionally breaks.
Fix: the Role serializer / the role record in state must carry and emit MaxSigninSessionDuration.
Trace: iam-acquire-role-name-held-by-plain-role-conflict#task#3 (cluster also covers iam-create-role-path-and-name-pattern-edges#task#4, iam-role-create-date-iso8601-utc#task#2, iam-update-role-description-length-edges#task#5).

Cause 2 of 6 — ListRoles omits the same member on every listed role.
AWS: ListRolesResult.Roles.member carries MaxSigninSessionDuration (recorded value 3600) because the list returns the same Role shape.
Emulator: absent.
Why and Fix: as cause 1, through the list path's Role serializer.
Trace: iam-list-roles-path-prefix-and-marker-length-edges#task#2 (cluster also covers iam-role-create-date-iso8601-utc#task#3).

Cause 3 of 6 — UploadSigningCertificate does not echo CertificateBody verbatim.
AWS: Smithy SigningCertificate.CertificateBody -> certificateBodyType, required, @length {min 1, max 16384}, @pattern '^[\u0009\u000A\u000D\u0020-\u00FF]+$'; documented as 'The contents of the signing certificate'. The recorded response returns the uploaded PEM exactly as submitted, including its '-----BEGIN CERTIFICATE-----' header and CRLF line breaks.
Emulator: returns a CertificateBody that differs from the body the step uploaded.
Why: a caller that stores or re-uploads the returned body, or compares it against what it sent, gets a certificate that is not the one it registered.
Fix: the UploadSigningCertificate handler must persist the submitted body byte-for-byte and the SigningCertificate serializer must emit it unmodified.
Trace: iam-upload-signing-certificate-name-and-body-length-edges#task#5.

Cause 4 of 6 — ListSigningCertificates returns the same altered body.
AWS: Certificates.member.CertificateBody equals the uploaded PEM.
Emulator: the stored/served body diverges, as in cause 3 — confirming the loss is in storage rather than one serializer.
Why and Fix: as cause 3, verified through the list path.
Trace: iam-upload-signing-certificate-name-and-body-length-edges#task#6.

Cause 5 of 6 — GetSAMLProvider returns a SAMLProviderUUID that fails the shape the recording asserts.
AWS: Smithy GetSAMLProvider output SAMLProviderUUID -> privateKeyIdType, @length {min 22, max 64}, @pattern '^[A-Z0-9]+$'. The recorded value is shape-asserted rather than literal (the id itself is generated per account), so the requirement is the shape, not the recorded characters.
Emulator: serves a 32-character upper-case alphanumeric id that the replay's shape comparison rejects.
Hypothesis: the emulator mints this id from its own generator rather than from the shape AWS uses for SAML provider UUIDs, so it lands outside the asserted form even though it is upper-case alphanumeric. The recorded assertion is the authority here; the exact recorded characters are not a requirement.
Why: a client that validates or indexes the provider UUID against AWS's form rejects the emulator's.
Fix: the SAML-provider id generator in the GetSAMLProvider/CreateSAMLProvider state path.
Trace: iam-identity-providers-saml-and-oidc-batch6#task#3.

Cause 6 of 6 — GetOpenIDConnectProvider announces a Url on a host the emulator does not serve.
AWS: recorded behavior only — GetOpenIDConnectProviderResult.Url returns the provider URL as registered.
Emulator: returns that URL unchanged, and the replay flags it `host_not_own`: the emulator announces an address other than the one it is reached on, so nothing resolves that host inside the emulated environment.
Why: a client that takes the returned Url and fetches the OIDC discovery document (the normal use of this member) reaches a host the emulator does not serve, so the OIDC flow cannot be exercised end to end against the emulator.
Fix: the GetOpenIDConnectProvider read path must announce the provider on an address the emulator serves (serve the registered host, or rewrite it to the emulator's own endpoint consistently with how the provider was registered).
Trace: iam-add-client-id-to-openid-connect-provider#task#4.

## Evidence
Replay output, HTTP 200 on both sides in all six causes:
- $.GetRoleResponse.GetRoleResult.Role.MaxSigninSessionDuration: missing (expected '3600', got None); affected_count 4.
- $.ListRolesResponse.ListRolesResult.Roles.member.MaxSigninSessionDuration: missing (expected '3600', got None); affected_count 2.
- $.UploadSigningCertificateResponse.UploadSigningCertificateResult.Certificate.CertificateBody: value_mismatch against the uploaded '-----BEGIN CERTIFICATE-----\r\n...' PEM.
- $.ListSigningCertificatesResponse.ListSigningCertificatesResult.Certificates.member.CertificateBody: value_mismatch, same PEM.
- $.GetSAMLProviderResponse.GetSAMLProviderResult.SAMLProviderUUID: value_mismatch (expected '<shaped-not-asserted>', got a 32-char [A-Z0-9] id).
- $.GetOpenIDConnectProviderResponse.GetOpenIDConnectProviderResult.Url: host_not_own.
Smithy: Role.MaxSigninSessionDuration integer @range{3600,7776000}; SigningCertificate.CertificateBody required certificateBodyType @length{1,16384}; GetSAMLProvider.SAMLProviderUUID privateKeyIdType @length{22,64} @pattern '^[A-Z0-9]+$'.

## Steps to Reproduce
1. Replay the wire corpus (replay_wire_corpus).
2. Cause 1: fixture iam-acquire-role-name-held-by-plain-role-conflict step task#3 — GetRole on a freshly created role; observe Role.MaxSigninSessionDuration absent where AWS returns it.
3. Cause 2: fixture iam-list-roles-path-prefix-and-marker-length-edges step task#2 — ListRoles; same member absent on each listed role.
4. Causes 3-4: fixture iam-upload-signing-certificate-name-and-body-length-edges steps task#5 and task#6 — upload a PEM, then read it back via UploadSigningCertificate's response and ListSigningCertificates; compare CertificateBody byte-for-byte with what was uploaded.
5. Cause 5: fixture iam-identity-providers-saml-and-oidc-batch6 step task#3 — GetSAMLProvider; check SAMLProviderUUID against the asserted shape.
6. Cause 6: fixture iam-add-client-id-to-openid-connect-provider step task#4 — GetOpenIDConnectProvider; attempt to reach the returned Url from inside the emulated environment.
