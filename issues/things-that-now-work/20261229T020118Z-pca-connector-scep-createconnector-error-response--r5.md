Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.pcaconnectorscep#PcaConnectorScep
Issue-Commit: 9e4cb6301b6c52b21860318ec58b954df0ead403

# SCEP enrolment never reads the signer's signature algorithm, so an algorithm this plane does not implement is answered badMessageCheck instead of the badAlg its own doc promises

_Filed: 2026-12-29T02:01:18Z_
_Operation: CreateConnector | Class: error-response_

> _Note: this issue was identified against the code base at commit `9e4cb6301b6c52b21860318ec58b954df0ead403`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The SCEP data plane that serves the `Connector$Endpoint` this operation publishes verifies a device's `pkiMessage` in `pki_message::verified_signature`. That function's own doc states that BOTH an unimplemented digest algorithm AND an unimplemented signature algorithm are reported as the RFC 8894 `failInfo` `badAlg`, while "anything that does not check out" is `badMessageCheck`.

The code never reads `SignerInfo::signature_algorithm` at all. It reads `signer.digest_alg.oid` twice — once through `content_digest` and once through `verification_algorithm` — and those two functions match over the IDENTICAL three OIDs (`ID_SHA256`, `ID_SHA384`, `ID_SHA512`). So:

* a signer whose `signature_algorithm` names something this plane cannot verify (an ECDSA or RSASSA-PSS signer, say) but whose `digest_alg` is one of the three implemented digests reaches `UnparsedPublicKey::new(RSA_PKCS1_…, …).verify(..)`, which fails, and the device is answered `FailInfo::FailedMessageCheck` (`badMessageCheck`, "Integrity check … failed") — not the `badAlg` ("Unrecognized or unsupported algorithm") the doc states for exactly that case;
* and because `content_digest` has already returned `Some` for that same OID a few lines earlier, `verification_algorithm(..).ok_or(FailInfo::UnsupportedAlgorithm)?` on line 260 can never fire. The only path to `UnsupportedAlgorithm` from signature verification is the digest, so the "or signature algorithm" half of the stated rule is unimplemented.

The crate's own end-to-end enrolment table confirms it: it claims to cover "every way the authentication of an enrolment can fail, and the `failInfo` each" yet never exercises `badAlg` (0) at all — only `badMessageCheck` (1) and `badRequest` (2).

## Evidence

Doc stating the rule — services/service-com-amazonaws-pcaconnectorscep-pcaconnectorscep/src/service/scep/pki_message.rs:237-239:
```
/// 5.4). A digest or signature algorithm this plane does not implement is `badAlg` — the
/// digests it implements are the ones it advertises; anything that does not check out is
/// `badMessageCheck`, which is that failure's own `failInfo` (RFC 8894 section 3.2.4).
```

The code under it reads only the DIGEST algorithm, twice — pki_message.rs:249-250 and :259-260:
```
    let digest = content_digest(&signer.digest_alg.oid, content)
        .ok_or(FailInfo::UnsupportedAlgorithm)?;
...
    let algorithm =
        verification_algorithm(&signer.digest_alg.oid).ok_or(FailInfo::UnsupportedAlgorithm)?;
```

The two tables cover the same OID set, so the second `ok_or` is unreachable — pki_message.rs:297-304 and :309-316:
```
fn content_digest(oid: &ObjectIdentifier, content: &[u8]) -> Option<Vec<u8>> {
    match *oid {
        ID_SHA256 => Some(Sha256::digest(content).to_vec()),
        ID_SHA384 => Some(Sha384::digest(content).to_vec()),
        ID_SHA512 => Some(Sha512::digest(content).to_vec()),
        _ => None,
    }
}
...
fn verification_algorithm(oid: &ObjectIdentifier) -> Option<&'static dyn VerificationAlgorithm> {
    match *oid {
        ID_SHA256 => Some(&RSA_PKCS1_2048_8192_SHA256),
        ID_SHA384 => Some(&RSA_PKCS1_2048_8192_SHA384),
        ID_SHA512 => Some(&RSA_PKCS1_2048_8192_SHA512),
        _ => None,
    }
}
```

`signature_algorithm` is written on the way OUT (cert_rep.rs:121) and never read on the way IN: grep for `signature_algorithm|digest_alg` over `src/service/scep/` returns only pki_message.rs:249, pki_message.rs:260 (both `digest_alg`) and cert_rep.rs:119/121/130/155/182 (all writes).

Test coverage, which never reaches badAlg — tests/all/connector_scep_enrolment.rs:137-140 and :1226-1263:
```
/// `failInfo` badMessageCheck (section 3.2.4).
const FAIL_INFO_BAD_MESSAGE_CHECK: &str = "1";
/// `failInfo` badRequest.
const FAIL_INFO_BAD_REQUEST: &str = "2";
...
/// The table: every way the authentication of an enrolment can fail, and the `failInfo` each
```
Every row of that table uses `FAIL_INFO_BAD_REQUEST` or `FAIL_INFO_BAD_MESSAGE_CHECK`; no row asserts failInfo `0`.

## Steps to Reproduce

1. CreateConnector with a resolvable CertificateAuthorityArn and let the clock settle it to ACTIVE; read Connector$Endpoint from GetConnector.
2. Build a CMS SignedData pkiMessage for PKIOperation whose SignerInfo carries digest_alg = id-sha256 (an algorithm this plane implements) and signature_algorithm = an algorithm it does not implement (e.g. ecdsa-with-SHA256), with a correct messageDigest attribute over the enclosed pkcsPKIEnvelope.
3. POST it to <Endpoint>?operation=PKIOperation.
4. Observe the signed CertRep reports pkiStatus FAILURE with failInfo "1" (badMessageCheck).
5. Compare with pki_message.rs:237-239, which states that a signature algorithm this plane does not implement is answered failInfo "0" (badAlg).
