Issue-Source: trace-sweep-divergence
Issue-Trace: kms-decrypt-encryption-algorithm-values
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kms-decrypt-encryption-algorithm-values kms-generate-data-key-key-spec-enum kms-generate-data-key-pair-key-pair-spec-values kms-generate-mac-algorithm-outside-enum-refused kms-import-key-material-import-token-length-bound kms-import-parameters-wrapping-algorithm-enum kms-update-custom-key-store-name-length-bound update-custom-key-store-cluster-id-bounds
Issue-Shape-Id: com.amazonaws.kms#TrentService
Issue-Key: kms|Decrypt|4xx->4xx|$.message
Issue-Key: kms|GenerateDataKey|4xx->4xx|$.message
Issue-Key: kms|GenerateDataKeyPair|4xx->4xx|$.message
Issue-Key: kms|GenerateMac|4xx->4xx|$.message
Issue-Key: kms|ImportKeyMaterial|4xx->4xx|$.message
Issue-Key: kms|GetParametersForImport|4xx->4xx|$.message
Issue-Key: kms|UpdateCustomKeyStore|4xx->4xx|$.message
Issue-Commit: b88c501d2e4ace193dcff54041fddbba70b62bdd

# KMS enum-constraint validation messages print the wrong enum value set (7 causes)

> _Note: this issue was identified against the code base at commit `b88c501d2e4ace193dcff54041fddbba70b62bdd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Decrypt

## Description
Seven net-new root causes with ONE shared fault: when a request carries a value outside an enum member's value set, KMS refuses it with `ValidationException` 400 and the aggregate text `1 validation error detected: Value '<value>' at '<member>' failed to satisfy constraint: Member must satisfy enum value set: [<v1>, <v2>, ...]`. The HTTP status, the error code and all the fixed text are already correct in the emulator; what diverges is the bracketed value set itself. The emulator renders it by walking the Smithy enum declaration of the member's target shape, so it prints the members in MODEL order and prints exactly the model's membership. AWS prints a per-member, server-side fixed list whose ORDER is not the model order, and for several members whose MEMBERSHIP is not the model's either. The `[...]` list is fixed text of the refusal, not a value taken from the request, so every one of these messages is wrong for every rejected value.

Cause 1 of 7: Decrypt `encryptionAlgorithm`. AWS: Smithy — `Decrypt.EncryptionAlgorithm` targets `com.amazonaws.kms#EncryptionAlgorithmSpec`; AWS prints the set as `[RSAES_OAEP_SHA_1, RSAES_OAEP_SHA_256, SM2PKE, SYMMETRIC_DEFAULT]` (recorded behavior only for the order: the model declares `SYMMETRIC_DEFAULT` first). Emulator: prints the model order, `[SYMMETRIC_DEFAULT, RSAES_OAEP_SHA_1, RSAES_OAEP_SHA_256, SM2PKE]`. Why: a client that surfaces the refusal to a user, or that parses the bracketed list to offer the permitted algorithms, is shown a list in an order AWS never emits, and any golden-text comparison of the refusal fails. Fix: the enum-constraint clause of the shared validation-message builder, which must carry a per-member rendering order rather than deriving it from the model. Traces: kms-decrypt-encryption-algorithm-values#task#4 (also #task#5).

Cause 2 of 7: GenerateDataKey `keySpec` prints the WRONG SET, not just the wrong order. AWS: Smithy — `GenerateDataKey.KeySpec` targets `com.amazonaws.kms#DataKeySpec` (`[AES_256, AES_128]`), but the recorded refusal names the CMK key-spec set instead: `[RSA_2048, RSA_3072, RSA_4096, ECC_NIST_P256, ECC_NIST_P384, ECC_NIST_P521, ECC_SECG_P256K1, ECC_NIST_EDWARDS25519, SYMMETRIC_DEFAULT, HMAC_224, HMAC_256, HMAC_384, HMAC_512, SM2, ML_DSA_44, ML_DSA_65, ML_DSA_87]` — recorded behavior only; AWS's front door validates this member against `KeySpec`, not `DataKeySpec`, and omits the `ML_KEM_*` members. Emulator: prints `[AES_256, AES_128]`. Why: the list is the only machine-readable statement of what the member accepts, so a client is told KMS accepts two values where AWS says seventeen; the text does not match AWS for any rejected keySpec. Fix: the GenerateDataKey input validation must report this member against AWS's recorded set. Traces: kms-generate-data-key-key-spec-enum#task#4 (also #task#5, #task#6).

Cause 3 of 7: GenerateDataKeyPair `keyPairSpec` prints the wrong set and order. AWS: Smithy — `GenerateDataKeyPair.KeyPairSpec` targets `com.amazonaws.kms#DataKeyPairSpec` = `[RSA_2048, RSA_3072, RSA_4096, ECC_NIST_P256, ECC_NIST_P384, ECC_NIST_P521, ECC_SECG_P256K1, SM2, ECC_NIST_EDWARDS25519, ML_KEM_512, ML_KEM_768, ML_KEM_1024]`; the recorded refusal prints `[RSA_2048, ECC_NIST_P384, ML_KEM_512, ECC_NIST_EDWARDS25519, ML_DSA_87, ML_DSA_65, ECC_NIST_P256, ML_KEM_1024, ML_KEM_768, ML_DSA_44, ECC_NIST_P521, RSA_3072, SM2, ECC_SECG_P256K1, RSA_4096]` — recorded behavior only: the order is unsorted and the set additionally contains `ML_DSA_44/65/87`, which the model does not declare on this shape. Emulator: prints the model shape in model order. Why: as cause 1, plus the emulator's list omits three values AWS names as permitted. Fix: same builder, with this member's recorded set. Traces: kms-generate-data-key-pair-key-pair-spec-values#task#3 (also #task#4).

Cause 4 of 7: GenerateMac `macAlgorithm` order. AWS: Smithy — target `com.amazonaws.kms#MacAlgorithmSpec`, declared `[HMAC_SHA_224, HMAC_SHA_256, HMAC_SHA_384, HMAC_SHA_512]`; AWS prints `[HMAC_SHA_384, HMAC_SHA_256, HMAC_SHA_224, HMAC_SHA_512]` (recorded behavior only). Emulator: prints the declared order. Why/Fix: as cause 1. Traces: kms-generate-mac-algorithm-outside-enum-refused#task#4 (also #task#5).

Cause 5 of 7: ImportKeyMaterial `expirationModel` order. AWS: Smithy — target `com.amazonaws.kms#ExpirationModelType`, declared `[KEY_MATERIAL_EXPIRES, KEY_MATERIAL_DOES_NOT_EXPIRE]`; AWS prints `[KEY_MATERIAL_DOES_NOT_EXPIRE, KEY_MATERIAL_EXPIRES]` (recorded behavior only). Emulator: declared order. Why/Fix: as cause 1. Traces: kms-import-key-material-import-token-length-bound#task#3 (also #task#4).

Cause 6 of 7: GetParametersForImport `wrappingAlgorithm` prints an extra value. AWS: Smithy — target `com.amazonaws.kms#AlgorithmSpec` = `[RSAES_PKCS1_V1_5, RSAES_OAEP_SHA_1, RSAES_OAEP_SHA_256, RSA_AES_KEY_WRAP_SHA_1, RSA_AES_KEY_WRAP_SHA_256, SM2PKE]`; the recorded refusal stops at `RSA_AES_KEY_WRAP_SHA_256` and does NOT list `SM2PKE` (recorded behavior only). Emulator: appends `SM2PKE`. Why: the client is told a wrapping algorithm is permitted that AWS does not advertise for this member. Fix: same builder/validation. Traces: kms-import-parameters-wrapping-algorithm-enum#task#2 (also #task#3).

Cause 7 of 7: UpdateCustomKeyStore `xksProxyConnectivity` order. AWS: Smithy — target `com.amazonaws.kms#XksProxyConnectivityType`, declared `[PUBLIC_ENDPOINT, VPC_ENDPOINT_SERVICE]`; AWS prints `[VPC_ENDPOINT_SERVICE, PUBLIC_ENDPOINT]` (recorded behavior only). Emulator: declared order. Why/Fix: as cause 1; this cluster also covers the same refusal reached through the `update-custom-key-store-cluster-id-bounds` fixture. Traces: kms-update-custom-key-store-name-length-bound#task#1 (also #task#2, #task#3 and update-custom-key-store-cluster-id-bounds#task#1).

Related but NOT covering: the open issue "kms custom-key-store id validation messages diverge" (20261209T092330Z) is about pattern-vs-length clause ordering and pattern anchor spelling for custom-key-store ids. It says nothing about enum value sets, so none of these seven causes is covered by it.

## Evidence
All seven clusters are verdict=mismatch with expected_status 400 and actual_status 400; the only diverging key is $.message.

Cause 1 — kms-decrypt-encryption-algorithm-values#task#4:
  expected: "1 validation error detected: Value 'RSAES_OAEP_SHA_512' at 'encryptionAlgorithm' failed to satisfy constraint: Member must satisfy enum value set: [RSAES_OAEP_SHA_1, RSAES_OAEP_SHA_256, SM2PKE, SYMMETRIC_DEFAULT]"
  actual:   "1 validation error detected: Value 'RSAES_OAEP_SHA_512' at 'encryptionAlgorithm' failed to satisfy constraint: Member must satisfy enum value set: [SYMMETRIC_DEFAULT, RSAES_OAEP_SHA_1, RSAES_OAEP_SHA_256, SM2PKE]"

Cause 2 — kms-generate-data-key-key-spec-enum#task#4:
  expected: "1 validation error detected: Value 'AES_512' at 'keySpec' failed to satisfy constraint: Member must satisfy enum value set: [RSA_2048, RSA_3072, RSA_4096, ECC_NIST_P256, ECC_NIST_P384, ECC_NIST_P521, ECC_SECG_P256K1, ECC_NIST_EDWARDS25519, SYMMETRIC_DEFAULT, HMAC_224, HMAC_256, HMAC_384, HMAC_512, SM2, ML_DSA_44, ML_DSA_65, ML_DSA_87]"
  actual:   "1 validation error detected: Value 'AES_512' at 'keySpec' failed to satisfy constraint: Member must satisfy enum value set: [AES_256, AES_128]"

Cause 3 — kms-generate-data-key-pair-key-pair-spec-values#task#3:
  expected: "...Value 'RSA_1024' at 'keyPairSpec' ... enum value set: [RSA_2048, ECC_NIST_P384, ML_KEM_512, ECC_NIST_EDWARDS25519, ML_DSA_87, ML_DSA_65, ECC_NIST_P256, ML_KEM_1024, ML_KEM_768, ML_DSA_44, ECC_NIST_P521, RSA_3072, SM2, ECC_SECG_P256K1, RSA_4096]"
  actual:   "...enum value set: [RSA_2048, RSA_3072, RSA_4096, ECC_NIST_P256, ECC_NIST_P384, ECC_NIST_P521, ECC_SECG_P256K1, SM2, ECC_NIST_EDWARDS25519, ML_KEM_512, ML_KEM_768, ML_KEM_1024]"

Cause 4 — kms-generate-mac-algorithm-outside-enum-refused#task#4:
  expected: "...Value 'HMAC_SHA_1' at 'macAlgorithm' ... enum value set: [HMAC_SHA_384, HMAC_SHA_256, HMAC_SHA_224, HMAC_SHA_512]"
  actual:   "...enum value set: [HMAC_SHA_224, HMAC_SHA_256, HMAC_SHA_384, HMAC_SHA_512]"

Cause 5 — kms-import-key-material-import-token-length-bound#task#3:
  expected: "...Value 'KEY_MATERIAL_NEVER_EXPIRES' at 'expirationModel' ... enum value set: [KEY_MATERIAL_DOES_NOT_EXPIRE, KEY_MATERIAL_EXPIRES]"
  actual:   "...enum value set: [KEY_MATERIAL_EXPIRES, KEY_MATERIAL_DOES_NOT_EXPIRE]"

Cause 6 — kms-import-parameters-wrapping-algorithm-enum#task#2 (GetParametersForImport):
  expected: "...Value 'RSAES_OAEP_SHA_512' at 'wrappingAlgorithm' ... enum value set: [RSAES_PKCS1_V1_5, RSAES_OAEP_SHA_1, RSAES_OAEP_SHA_256, RSA_AES_KEY_WRAP_SHA_1, RSA_AES_KEY_WRAP_SHA_256]"
  actual:   "...enum value set: [RSAES_PKCS1_V1_5, RSAES_OAEP_SHA_1, RSAES_OAEP_SHA_256, RSA_AES_KEY_WRAP_SHA_1, RSA_AES_KEY_WRAP_SHA_256, SM2PKE]"

Cause 7 — kms-update-custom-key-store-name-length-bound#task#1:
  expected: "...Value 'DIRECT_CONNECTIVITY' at 'xksProxyConnectivity' ... enum value set: [VPC_ENDPOINT_SERVICE, PUBLIC_ENDPOINT]"
  actual:   "...enum value set: [PUBLIC_ENDPOINT, VPC_ENDPOINT_SERVICE]"

Model facts used (smithy_query shape, services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json): EncryptionAlgorithmSpec = [SYMMETRIC_DEFAULT, RSAES_OAEP_SHA_1, RSAES_OAEP_SHA_256, SM2PKE]; DataKeySpec = [AES_256, AES_128]; KeySpec = [RSA_2048 ... ML_KEM_1024]; DataKeyPairSpec = 12 values without ML_DSA_*; MacAlgorithmSpec = [HMAC_SHA_224, HMAC_SHA_256, HMAC_SHA_384, HMAC_SHA_512]; ExpirationModelType = [KEY_MATERIAL_EXPIRES, KEY_MATERIAL_DOES_NOT_EXPIRE]; AlgorithmSpec = [RSAES_PKCS1_V1_5, RSAES_OAEP_SHA_1, RSAES_OAEP_SHA_256, RSA_AES_KEY_WRAP_SHA_1, RSA_AES_KEY_WRAP_SHA_256, SM2PKE]; XksProxyConnectivityType = [PUBLIC_ENDPOINT, VPC_ENDPOINT_SERVICE].

## Steps to Reproduce
For each cause, call the operation with a value outside the enum (client-side parameter validation disabled so the value reaches the wire) and read Error.Message:
1. kms:Decrypt(CiphertextBlob=<any>, EncryptionAlgorithm="RSAES_OAEP_SHA_512") — fixture kms-decrypt-encryption-algorithm-values, step task#4.
2. kms:GenerateDataKey(KeyId=<any key>, KeySpec="AES_512") — kms-generate-data-key-key-spec-enum#task#4.
3. kms:GenerateDataKeyPair(KeyId=<any key>, KeyPairSpec="RSA_1024") — kms-generate-data-key-pair-key-pair-spec-values#task#3.
4. kms:GenerateMac(KeyId=<any HMAC key>, Message=<any>, MacAlgorithm="HMAC_SHA_1") — kms-generate-mac-algorithm-outside-enum-refused#task#4.
5. kms:ImportKeyMaterial(..., ExpirationModel="KEY_MATERIAL_NEVER_EXPIRES") — kms-import-key-material-import-token-length-bound#task#3.
6. kms:GetParametersForImport(KeyId=<any key>, WrappingAlgorithm="RSAES_OAEP_SHA_512", WrappingKeySpec=<any>) — kms-import-parameters-wrapping-algorithm-enum#task#2.
7. kms:UpdateCustomKeyStore(CustomKeyStoreId=<any>, XksProxyConnectivity="DIRECT_CONNECTIVITY") — kms-update-custom-key-store-name-length-bound#task#1.
In every case the status (400) and code (ValidationException) match and the bracketed enum value set after "Member must satisfy enum value set: " differs from the recorded one in order, in membership, or both.
Re-replay the whole bundle with the wire corpus: kms-decrypt-encryption-algorithm-values#task#4 plus the five fixture#step tokens in Issue-Trace-Ids.
