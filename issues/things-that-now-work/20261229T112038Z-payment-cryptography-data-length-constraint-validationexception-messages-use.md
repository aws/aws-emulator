Issue-Source: trace-sweep-divergence
Issue-Trace: payment-cryptography-data-arqc-psn-length
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: payment-cryptography-data-arqc-psn-length payment-cryptography-data-emv2000-pan-length-limit payment-cryptography-data-decrypt-iv-length-limit payment-cryptography-data-emv-mac-pan-length payment-cryptography-data-ibm3624-from-offset-pad-character-length payment-cryptography-data-translate-pin-iso3-pan-length
Issue-Shape-Id: com.amazonaws.paymentcryptographydata#PaymentCryptographyDataPlane
Issue-Key: payment-cryptography-data|GenerateAuthRequestCryptogram|4xx->4xx|$.fieldList[*].message
Issue-Key: payment-cryptography-data|GenerateAuthRequestCryptogram|4xx->4xx|$.message
Issue-Key: payment-cryptography-data|DecryptData|4xx->4xx|$.fieldList[*]
Issue-Key: payment-cryptography-data|DecryptData|4xx->4xx|$.fieldList[*].message
Issue-Key: payment-cryptography-data|DecryptData|4xx->4xx|$.message
Issue-Key: payment-cryptography-data|GenerateMac|4xx->4xx|$.fieldList[*].message
Issue-Key: payment-cryptography-data|GenerateMac|4xx->4xx|$.message
Issue-Key: payment-cryptography-data|GeneratePinData|4xx->4xx|$.fieldList[*].message
Issue-Key: payment-cryptography-data|GeneratePinData|4xx->4xx|$.message
Issue-Key: payment-cryptography-data|TranslatePinData|4xx->4xx|$.fieldList[*].message
Issue-Key: payment-cryptography-data|TranslatePinData|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.paymentcryptographydata#PaymentCryptographyDataPlane
Issue-Trace-Services: com.amazonaws.paymentcryptographydata#PaymentCryptographyDataPlane
Issue-Commit: f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6

# payment-cryptography-data length-constraint ValidationException messages use one-sided bound wording instead of AWS's range clause (5 causes)

> _Note: this issue was identified against the code base at commit `f4f0ed617c5df8ab76c3d9525a3ad0bba7f230a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GenerateAuthRequestCryptogram

## Description
This issue bundles 5 causes, all one defect in how the payment-cryptography-data crate renders @length violations into the ValidationException body ($.message and $.fieldList[].message).

AWS renders EVERY string @length violation with a RANGE clause that also states the observed length. The template is:

  "<N> validation error(s) detected. Value with length <actualLength> at '<memberPath>' failed to satisfy constraint: Member must have length between <min> and <max>, inclusive"

Fixed text (exact, never varies): "validation error detected. ", "Value with length ", " at ", " failed to satisfy constraint: Member must have length between ", " and ", ", inclusive". Variable parts, taken from the REQUEST and from the member's modeled constraint: the error count, the rejected value's actual length, the JSON-pointer member path, and the min/max from the @length trait. The same sentence (without the leading count) is the fieldList entry's "message", paired with "path": "<memberPath>". AWS uses this one range form even when min == max, and even when the member additionally carries a @pattern that the same value violates.

The emulator instead synthesises a ONE-SIDED clause: it drops "with length <actualLength>" entirely and names only the single bound that was crossed - "Member must have length less than or equal to <max>" or "Member must have length greater than or equal to <min>". The status (400) and the error type are correct in all five causes; only the wording diverges.

Cause 1 of 5: GenerateAuthRequestCryptogram, member /SessionKeyDerivationAttributes/Mastercard/PanSequenceNumber. AWS: Smithy SessionKeyMastercard.PanSequenceNumber -> NumberLengthEquals2, @length min 2 max 2, @pattern ^[0-9]+$, @required; modeled error ValidationException (httpError 400). An over-length value is refused 400 with "1 validation error detected. Value with length <actualLength> at '/SessionKeyDerivationAttributes/Mastercard/PanSequenceNumber' failed to satisfy constraint: Member must have length between 2 and 2, inclusive". Emulator: 400 with "1 validation error detected. Value at '/SessionKeyDerivationAttributes/Mastercard/PanSequenceNumber' failed to satisfy constraint: Member must have length less than or equal to 2" - the observed length is omitted and the exact-equality bound (min==max==2) is collapsed to an upper bound only. Why: a client that parses the clause to report which range a field must fall in is told only a ceiling, and cannot recover the floor (here also 2) or the length it actually sent. Fix: the crate's shared input-constraint validation / ValidationException field-list renderer for this service - it must emit the range form with the observed length for every @length member, including min==max. Traces: payment-cryptography-data-arqc-psn-length#task#4 (also task#5, and payment-cryptography-data-emv2000-pan-length-limit#task#8, #task#9).

Cause 2 of 5: DecryptData, member /DecryptionAttributes/Symmetric/InitializationVector. AWS: Smithy SymmetricEncryptionAttributes.InitializationVector -> @length min 16 max 32, @pattern ^(?:[0-9a-fA-F]{16}|[0-9a-fA-F]{32})$, @sensitive; modeled error ValidationException (400). For a short value AWS answers 400 with exactly ONE field-list entry, the range-form length clause: "1 validation error detected. Value with length <actualLength> at '/DecryptionAttributes/Symmetric/InitializationVector' failed to satisfy constraint: Member must have length between 16 and 32, inclusive" - the @pattern violation implied by the same value is NOT reported alongside it (recorded behavior). Emulator: 400 with the one-sided "...Member must have length greater than or equal to 16" AND a SECOND fieldList entry for the pattern ("...Member must satisfy regular expression pattern: ^(?:[0-9a-fA-F]{16}|[0-9a-fA-F]{32})$"), so the summary count changes from "1 validation error detected." to "2 validation errors detected.". Why: a client counting or indexing fieldList sees an error that AWS does not report and a different total, so per-field error reporting and any assertion on fieldList length break. Fix: same validation layer - the length clause must be the range form, and a length failure must suppress the length-coupled @pattern check on the same member. Traces: payment-cryptography-data-decrypt-iv-length-limit#task#5 (also #task#8).

Cause 3 of 5: GenerateMac, member /GenerationAttributes/EmvMac/PrimaryAccountNumber. AWS: Smithy PrimaryAccountNumberType, @length min 12 max 19, @pattern ^[0-9]+$, @sensitive; modeled error ValidationException (400). A short PAN is refused with "1 validation error detected. Value with length <actualLength> at '/GenerationAttributes/EmvMac/PrimaryAccountNumber' failed to satisfy constraint: Member must have length between 12 and 19, inclusive". Emulator: "...Value at '/GenerationAttributes/EmvMac/PrimaryAccountNumber' failed to satisfy constraint: Member must have length greater than or equal to 12". Why: as cause 1 - the stated requirement loses its upper bound and the observed length. Fix: same validation layer. Traces: payment-cryptography-data-emv-mac-pan-length#task#7 (also #task#8).

Cause 4 of 5: GeneratePinData, member /GenerationAttributes/Ibm3624PinFromOffset/PinValidationDataPadCharacter. AWS: Smithy Ibm3624PinFromOffset.PinValidationDataPadCharacter -> HexLengthEquals1, @length min 1 max 1, @pattern ^[0-9A-F]+$, @required; modeled error ValidationException (400). Refusal: "1 validation error detected. Value with length <actualLength> at '/GenerationAttributes/Ibm3624PinFromOffset/PinValidationDataPadCharacter' failed to satisfy constraint: Member must have length between 1 and 1, inclusive". Emulator: "...Value at '/GenerationAttributes/Ibm3624PinFromOffset/PinValidationDataPadCharacter' failed to satisfy constraint: Member must have length less than or equal to 1". Why: as cause 1, again on an exact-equality member. Fix: same validation layer. Traces: payment-cryptography-data-ibm3624-from-offset-pad-character-length#task#4.

Cause 5 of 5: TranslatePinData, member /IncomingTranslationAttributes/IsoFormat3/PrimaryAccountNumber. AWS: Smithy TranslationPinDataIsoFormat034.PrimaryAccountNumber -> PrimaryAccountNumberType, @length min 12 max 19, @pattern ^[0-9]+$, @required; modeled error ValidationException (400). Refusal: "1 validation error detected. Value with length <actualLength> at '/IncomingTranslationAttributes/IsoFormat3/PrimaryAccountNumber' failed to satisfy constraint: Member must have length between 12 and 19, inclusive". Emulator: "...Value at '/IncomingTranslationAttributes/IsoFormat3/PrimaryAccountNumber' failed to satisfy constraint: Member must have length less than or equal to 19". Why: as cause 1. Fix: same validation layer. Traces: payment-cryptography-data-translate-pin-iso3-pan-length#task#7 (also #task#8).

All five causes are one renderer, so one edit to the shared @length clause (emit "Value with length <n> ... between <min> and <max>, inclusive") plus the cause-2 suppression rule closes the bundle. No existing open issue covers this service's data plane; the only payment-cryptography issue on file (20261109T223435Z-cloudformation-payment-cryptography-...) is about CloudFormation resource-type registration and is unrelated.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator, 5 mismatch clusters (12 affected steps), all status 400 -> 400 with diverging $.message / $.fieldList[].message:

1) payment-cryptography-data-arqc-psn-length#task#4 (GenerateAuthRequestCryptogram)
   expected $.message: "1 validation error detected. Value with length 3 at '/SessionKeyDerivationAttributes/Mastercard/PanSequenceNumber' failed to satisfy constraint: Member must have length between 2 and 2, inclusive"
   actual   $.message: "1 validation error detected. Value at '/SessionKeyDerivationAttributes/Mastercard/PanSequenceNumber' failed to satisfy constraint: Member must have length less than or equal to 2"
   affected: arqc-psn-length#task#4, #task#5; emv2000-pan-length-limit#task#8, #task#9

2) payment-cryptography-data-decrypt-iv-length-limit#task#5 (DecryptData)
   expected $.message: "1 validation error detected. Value with length 15 at '/DecryptionAttributes/Symmetric/InitializationVector' failed to satisfy constraint: Member must have length between 16 and 32, inclusive"
   actual   $.message: "2 validation errors detected. Value at '/DecryptionAttributes/Symmetric/InitializationVector' failed to satisfy constraint: Member must have length greater than or equal to 16; Value at '/DecryptionAttributes/Symmetric/InitializationVector' failed to satisfy constraint: Member must satisfy regular expression pattern: ^(?:[0-9a-fA-F]{16}|[0-9a-fA-F]{32})$"
   actual $.fieldList[1]: extra (expected None)
   affected: #task#5, #task#8

3) payment-cryptography-data-emv-mac-pan-length#task#7 (GenerateMac)
   expected "...Value with length 11 at '/GenerationAttributes/EmvMac/PrimaryAccountNumber' ... between 12 and 19, inclusive"
   actual   "...Value at '/GenerationAttributes/EmvMac/PrimaryAccountNumber' ... greater than or equal to 12"
   affected: #task#7, #task#8

4) payment-cryptography-data-ibm3624-from-offset-pad-character-length#task#4 (GeneratePinData)
   expected "...Value with length 2 at '/GenerationAttributes/Ibm3624PinFromOffset/PinValidationDataPadCharacter' ... between 1 and 1, inclusive"
   actual   "...Value at '/GenerationAttributes/Ibm3624PinFromOffset/PinValidationDataPadCharacter' ... less than or equal to 1"

5) payment-cryptography-data-translate-pin-iso3-pan-length#task#7 (TranslatePinData)
   expected "...Value with length 20 at '/IncomingTranslationAttributes/IsoFormat3/PrimaryAccountNumber' ... between 12 and 19, inclusive"
   actual   "...Value at '/IncomingTranslationAttributes/IsoFormat3/PrimaryAccountNumber' ... less than or equal to 19"
   affected: #task#7, #task#8

Model references: SessionKeyMastercard.PanSequenceNumber @length 2..2 @pattern ^[0-9]+$; SymmetricEncryptionAttributes.InitializationVector @length 16..32 @pattern ^(?:[0-9a-fA-F]{16}|[0-9a-fA-F]{32})$; PrimaryAccountNumberType @length 12..19 @pattern ^[0-9]+$; Ibm3624PinFromOffset.PinValidationDataPadCharacter @length 1..1 @pattern ^[0-9A-F]+$; all five operations model ValidationException with httpError 400.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Cause 1: POST /cryptogram/generate (GenerateAuthRequestCryptogram) with SessionKeyDerivationAttributes.Mastercard.PanSequenceNumber set to a 3-digit value (constraint is exactly 2). Observe 400 whose $.message names only "length less than or equal to 2" and omits "Value with length 3"; AWS answers "Value with length 3 ... must have length between 2 and 2, inclusive". Fixture payment-cryptography-data-arqc-psn-length, step task#4.
4. Cause 2: POST /keys/{KeyIdentifier}/decrypt (DecryptData) with DecryptionAttributes.Symmetric.InitializationVector 15 hex chars. Observe TWO fieldList entries and "2 validation errors detected."; AWS answers one entry and "1 validation error detected. Value with length 15 ... between 16 and 32, inclusive". Fixture payment-cryptography-data-decrypt-iv-length-limit, step task#5.
5. Cause 3: POST /mac/generate (GenerateMac) with GenerationAttributes.EmvMac.PrimaryAccountNumber of 11 digits. Fixture payment-cryptography-data-emv-mac-pan-length, step task#7.
6. Cause 4: POST /pindata/generate (GeneratePinData) with GenerationAttributes.Ibm3624PinFromOffset.PinValidationDataPadCharacter of 2 chars. Fixture payment-cryptography-data-ibm3624-from-offset-pad-character-length, step task#4.
7. Cause 5: POST /pindata/translate (TranslatePinData) with IncomingTranslationAttributes.IsoFormat3.PrimaryAccountNumber of 20 digits. Fixture payment-cryptography-data-translate-pin-iso3-pan-length, step task#7.
8. In each case compare $.message and $.fieldList[*] against the recorded response.
