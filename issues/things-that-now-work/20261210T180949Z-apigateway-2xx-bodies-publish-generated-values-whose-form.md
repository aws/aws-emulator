Issue-Source: trace-sweep-divergence
Issue-Trace: apigateway-client-certificate-tag-refusals
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigateway-client-certificate-tag-refusals apigateway-get-client-certificates-errors apigateway-get-documentation-parts-errors
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway|GenerateClientCertificate|2xx->2xx|$.pemEncodedCertificate
Issue-Key: apigateway|GetClientCertificate|2xx->2xx|$.pemEncodedCertificate
Issue-Key: apigateway|GetDocumentationParts|2xx->2xx|$.item[*].id
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: f19a7cfde150d31cd5a04dfd72d1eba3c736d89e

# apigateway 2xx bodies publish generated values whose form AWS never emits (3 causes)

> _Note: this issue was identified against the code base at commit `f19a7cfde150d31cd5a04dfd72d1eba3c736d89e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GenerateClientCertificate

## Description
THREE net-new causes on the apigateway (REST, BackplaneControlService) wire surface sharing ONE fault: a 2xx read/create body carries a value the emulator GENERATES whose FORM differs from the form API Gateway emits - the client certificate's PEM in two operations, and a documentation-part identifier in a listing. The literal token of any one run is never the requirement; the form is. All THREE causes must be closed before this issue is submitted.

Cause 1 of 3: GenerateClientCertificate's pemEncodedCertificate is not in API Gateway's PEM form (fixture apigateway-client-certificate-tag-refusals, step task#3).
AWS: Smithy GenerateClientCertificate - POST /clientcertificates, success code 201; input {description, tags}; output ClientCertificate{clientCertificateId, description, pemEncodedCertificate, createdDate, expirationDate, tags}, where pemEncodedCertificate is documented "The PEM-encoded public key of the client certificate, which can be used to configure certificate authentication in the integration endpoint."; errors BadRequestException 400, ConflictException 409, LimitExceededException 429, TooManyRequestsException 429, UnauthorizedException 401. The model states no encoding detail, so the form is RECORDED BEHAVIOR ONLY: the recording's value is a PEM block whose exact bytes are not asserted but whose form is - a single '-----BEGIN CERTIFICATE-----' / base64 body / '-----END CERTIFICATE-----' block separated by LF ('\n') newlines, carrying API Gateway's own issued client certificate.
Emulator: answers 201 with a PEM whose lines are separated by CRLF ('\r\n') and whose payload is a ~290-byte self-signed ECDSA P-256 certificate (subject/issuer CN equal to the emulator-minted certificate id, ecdsa-with-SHA256), where the recorded value is of a different form. The CRLF separators are the concrete, byte-level divergence; Hypothesis: the generator writes PEM with Windows line endings and uses an EC key because that is what the local crypto helper defaults to.
Why: pemEncodedCertificate is consumed verbatim - a caller writes it to a trust store or pins it on the integration endpoint's backend. A PEM whose lines end CRLF is rejected or mis-parsed by trust-store loaders that split on LF, and a client that validates the certificate's key algorithm/size (or embeds it in a backend configuration template) sees a certificate AWS would never have issued.
Fix: the client-certificate generator behind the GenerateClientCertificate handler - emit the PEM with LF line separators and in the certificate form API Gateway issues.
Traces: apigateway-client-certificate-tag-refusals#task#3 (GenerateClientCertificate, 201 vs 201, key $.pemEncodedCertificate).

Cause 2 of 3: GetClientCertificate republishes the same mis-formed PEM (fixture apigateway-client-certificate-tag-refusals, step task#4; same cluster also covers apigateway-get-client-certificates-errors#task#2).
AWS: GetClientCertificate - GET /clientcertificates/{clientCertificateId}, success 200, output ClientCertificate (same shape as cause 1); the read returns the stored certificate, i.e. a PEM of the same form as the create answered.
Emulator: answers 200 and returns the stored CRLF/EC PEM, so every read path carries the divergence too - it is the stored value, not just the create response.
Why: callers normally fetch the PEM on the read path (or via GetClientCertificates during a stage-configuration step), so the unusable PEM is what reaches integration-endpoint trust configuration.
Fix: state follow-on of cause 1 - once the generator emits AWS's form, the stored value and both read paths follow; no separate serializer change is expected.
Traces: apigateway-client-certificate-tag-refusals#task#4 (GetClientCertificate, 200 vs 200, key $.pemEncodedCertificate); the same cluster also covers apigateway-get-client-certificates-errors#task#2.

Cause 3 of 3: GetDocumentationParts lists a documentation part whose id is not of API Gateway's sub-resource identifier form (fixture apigateway-get-documentation-parts-errors, step task#5).
AWS: Smithy GetDocumentationParts - GET /restapis/{restApiId}/documentation/parts, success 200, output DocumentationParts{items (jsonName "item"), position}; DocumentationPart.id is "generated by API Gateway when the DocumentationPart is created". The model says nothing about its form, so RECORDED BEHAVIOR ONLY: the recording does not assert the literal id but does assert its form, which in this corpus is API Gateway's SHORT sub-resource identifier shape (6 lowercase alphanumeric characters, the same shape the recordings show for deployment ids and resource ids), not the 10-character shape used for rest-api and api-key ids.
Emulator: answers 200 and lists the part with a 10-character token (this run 'fa8tasd6sf'), i.e. the shared identifier minter selected the long rest-api id shape for a documentation part.
Why: the documentation-part id is the handle for GetDocumentationPart / UpdateDocumentationPart / DeleteDocumentationPart and appears in exported OpenAPI documents; a client or fixture that pattern- or length-validates an API Gateway sub-resource identifier rejects every part the emulator lists.
Fix: the identifier minter used by the documentation-part state (the shared apigateway id generator's per-resource-kind shape selection) - mint documentation-part ids in AWS's short sub-resource form.
Traces: apigateway-get-documentation-parts-errors#task#5 (GetDocumentationParts, 200 vs 200, key $.item[0].id).

Related but NOT covering: open issue 20261204T001618Z-apigateway-create-import-2xx-bodies-mint-a-new.md covers documentation-part IDENTITY (which object a create/import body names) and the usage-plan id form, and owns those steps; it does not cover the documentation-part id FORM on the GetDocumentationParts read path, and this cluster reports owned_by []. Open issue 20261209T133528Z-apigateway-control-plane-10-causes-clientcertificateid-refuses-every.md concerns clientCertificateId acceptance, not the PEM's form.

## Evidence
Replay summary: trace_set_id simparity-wire-aws-v1, emulator_up true, 269 fixtures replayed, 2592 steps (2539 passed, 50 mismatched, 3 blocked), score_pct 98.0, 35 clusters, bootstrap_signal false. All three clusters: service apigateway, verdict mismatch, stub_path "", owned_by [].

Cause 1 - fixture apigateway-client-certificate-tag-refusals, step task#3, operation GenerateClientCertificate, divergence_key service=apigateway|GenerateClientCertificate|status=201->201|keys=$.pemEncodedCertificate, affected_count 1:
  status: expected 201, got 201.
  $.pemEncodedCertificate: value_mismatch against the recording's shaped expectation. Emulator value (this run): '-----BEGIN CERTIFICATE-----\r\nMIIBITCByKADAgECAhR2purp+WaB+JwxbgZ8sAZKgbIxzzAKBggqhkjOPQQDAjAR\r\n... (6 further CRLF-separated base64 lines) ...\r\n-----END CERTIFICATE-----\r\n' - every line terminated CRLF, total DER ~290 bytes, ECDSA P-256 / ecdsa-with-SHA256, subject CN = the minted certificate id. The base64 bytes themselves are per-run and are not the requirement; the CRLF separators and the certificate form are.

Cause 2 - fixture apigateway-client-certificate-tag-refusals, step task#4, operation GetClientCertificate, divergence_key service=apigateway|GetClientCertificate|status=200->200|keys=$.pemEncodedCertificate, affected_count 2 (also apigateway-get-client-certificates-errors#task#2):
  status: expected 200, got 200.
  $.pemEncodedCertificate: value_mismatch - the identical CRLF/EC PEM returned by the create, i.e. the stored value.

Cause 3 - fixture apigateway-get-documentation-parts-errors, step task#5, operation GetDocumentationParts, divergence_key service=apigateway|GetDocumentationParts|status=200->200|keys=$.item[0].id, affected_count 1:
  status: expected 200, got 200.
  $.item[0].id: value_mismatch against the recording's shaped expectation - got 'fa8tasd6sf' (10 characters). Corroborating shapes in this corpus: recorded deploymentId 'b9nego' and emulator resource ids of the 6-character form, versus 10-character emulator tokens for authorizer id, clientCertificateId and usage-plan id.
  Smithy: GetDocumentationParts GET /restapis/{restApiId}/documentation/parts code 200, output items jsonName 'item'.

## Steps to Reproduce
1. git_clone(), then replay_wire_corpus(). The three clusters are in Evidence (service=apigateway, verdict mismatch, owned_by []).
2. Cause 1: POST /clientcertificates with a description and read $.pemEncodedCertificate. Expect a single LF-separated '-----BEGIN CERTIFICATE-----' block carrying API Gateway's issued client certificate; actual CRLF-separated lines around a ~290-byte self-signed ECDSA P-256 certificate. Replay apigateway-client-certificate-tag-refusals (task#3).
3. Cause 2: GET /clientcertificates/{clientCertificateId} (and GET /clientcertificates) for that certificate and read $.pemEncodedCertificate - the same mis-formed PEM is stored and re-served. Replay apigateway-client-certificate-tag-refusals (task#4) and apigateway-get-client-certificates-errors (task#2).
4. Cause 3: create a REST API, POST a documentation part, then GET /restapis/{restApiId}/documentation/parts and read $.item[0].id. Expect API Gateway's short 6-character sub-resource identifier form; actual a 10-character token. Replay apigateway-get-documentation-parts-errors (task#5).
