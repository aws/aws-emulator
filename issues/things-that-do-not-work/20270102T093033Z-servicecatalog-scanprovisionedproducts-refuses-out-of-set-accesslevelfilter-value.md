Issue-Source: trace-sweep-divergence
Issue-Trace: servicecatalog-scan-provisioned-products-parameter-validation
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: servicecatalog-scan-provisioned-products-parameter-validation
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog|ScanProvisionedProducts|4xx->4xx|$.message
Issue-Related: 20261231T042349Z-servicecatalog-scanprovisionedproducts-accepts-and-misclassifies-accesslevelfilter-value-and.md
Issue-Finder-Service: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Trace-Services: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: 53bc8966890619ed21ee13c131ce0bfbda36eebb

# servicecatalog: ScanProvisionedProducts refuses out-of-set accessLevelFilter.value as InvalidParametersException instead of ValidationException

> _Note: this issue was identified against the code base at commit `53bc8966890619ed21ee13c131ce0bfbda36eebb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ScanProvisionedProducts

## Description
ONE root cause, from the only wire divergence cluster this replay marked with BOTH an empty stub_path and an empty owned_by.

Cause 1 of 1: when ScanProvisionedProducts DOES refuse an accessLevelFilter.value outside the supported value set, it answers the wrong error code and a bespoke sentence instead of AWS's request-validation error.

AWS: Smithy (services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json): ScanProvisionedProducts takes AccessLevelFilter -> AccessLevelFilter, whose Value member targets AccessLevelFilterValue (a plain string, no enum/pattern/length trait) and is documented "The user to which the access level applies. The only supported value is self."; the only modelled operation error is InvalidParametersException at HTTP 400. The model therefore does NOT state the code used for an out-of-set value, so the refusal itself is recorded behavior only: AWS enforces that one-value set at the REQUEST-VALIDATION layer, answering HTTP 400 with __type 'ValidationException' and the standard constraint-violation message "<n> validation error detected: Value '<submitted value>' at 'accessLevelFilter.value' failed to satisfy constraint: Member must satisfy enum value set: [self]". Fixed text of that message: "1 validation error detected: Value '", then "' at 'accessLevelFilter.value' failed to satisfy constraint: Member must satisfy enum value set: [self]" — the member path accessLevelFilter.value and the bracketed descriptor [self] are part of the fixed text. The ONLY variable part is the rejected value, taken verbatim from the request ('everyone' in this fixture is that request's value, not part of the template).

Emulator: the status is correct (HTTP 400) but both error members diverge. Replay detail for servicecatalog-scan-provisioned-products-parameter-validation#task#5: "$.__type: value_mismatch (expected 'ValidationException', got 'InvalidParametersException')" and "$.message: value_mismatch (expected \"1 validation error detected: Value 'everyone' at 'accessLevelFilter.value' failed to satisfy constraint: Member must satisfy enum value set: [self]\", got 'Invalid AccessLevelFilter value everyone: the only supported value is self.')". The refusal is built inside the operation handler as the modelled InvalidParametersException carrying a service-specific sentence, rather than raised as a framework request-validation failure over the member path.

Why: an HTTP status, an error code and an error message are all requirements, and here two of the three are wrong. A client switching on __type sees a modelled operation error (InvalidParametersException) where AWS reports a framework validation error (ValidationException), so SDK error matching, retry classification and error-branching logic all take the wrong path; the emulator's sentence also never names the member path 'accessLevelFilter.value', so a caller cannot tell from the message which request field it got wrong, and any comparison against AWS's refusal text fails.

Fix: ScanProvisionedProducts' request-validation layer (not the handler body) — accessLevelFilter.value must be validated against its one-value set before the handler runs and the violation answered as ValidationException via the shared constraint-violation formatter (rejected value + member path + "Member must satisfy enum value set: [self]"), with the handler's bespoke InvalidParametersException for this member removed.

Related open issue that does NOT cover this: 20261231T042349Z-servicecatalog-scanprovisionedproducts-accepts-and-misclassifies-accesslevelfilter-value-and.md discusses the same operation and carries replay keys for the 4xx->2xx acceptance cluster and for DescribeRecord, but the replay reports owned_by [] for THIS cluster — its key set does not carry this cluster's $.message binding, so this 400->400 code-and-message divergence is not gated by it and a fixer replaying that issue would not exercise this step. 20261230T083146Z-servicecatalog-validationexception-messages-state-the-wrong-constraint-descriptor.md covers descriptor wording for other members (accessLevelFilter.Key among them), not accessLevelFilter.value.

Traces: servicecatalog-scan-provisioned-products-parameter-validation#task#5 (ScanProvisionedProducts, 400/400).

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against this checkout: 660/698 steps passed (94.6%), 38 mismatched, 0 errored, 0 blocked, 9 divergence clusters, emulator_up true ("/__admin/health answered 200 and the :33459 data listener accepts"). Eight of the nine clusters carry a non-empty owned_by and were skipped; this is the only cluster with an empty stub_path AND an empty owned_by.

Cluster: service=servicecatalog|ScanProvisionedProducts|status=400->400|keys=$.__type,$.message
Fixture servicecatalog-scan-provisioned-products-parameter-validation, step task#5, expected_status 400 / actual_status 400, affected_count 1 (that step only):
  $.__type:   expected 'ValidationException', got 'InvalidParametersException'
  $.message:  expected "1 validation error detected: Value 'everyone' at 'accessLevelFilter.value' failed to satisfy constraint: Member must satisfy enum value set: [self]"
              got      'Invalid AccessLevelFilter value everyone: the only supported value is self.'

Message anatomy: fixed text is "1 validation error detected: Value '" + "' at 'accessLevelFilter.value' failed to satisfy constraint: Member must satisfy enum value set: [self]"; the single variable part is the rejected value supplied by the request (here 'everyone'). No per-run values (ids, timestamps, hosts, request ids) participate in this message.

Smithy citations (services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json): ScanProvisionedProducts input member AccessLevelFilter -> AccessLevelFilter; AccessLevelFilter$Value -> AccessLevelFilterValue, type string, doc "The user to which the access level applies. The only supported value is self."; AccessLevelFilter$Key -> AccessLevelFilterKey (enum Account|Role|User); operation errors: [InvalidParametersException, client, httpError 400 (defaulted)]. InvalidParametersException$Message -> ErrorMessage @length 1..1024. The ValidationException code and the [self] descriptor are recorded behavior only — the model states neither.

## Steps to Reproduce
1. Boot the emulator from this checkout and point a Service Catalog client at its data listener.
2. Call ScanProvisionedProducts with AccessLevelFilter={'Key': 'Account', 'Value': 'everyone'} (any value other than 'self').
3. Observe the response: both AWS and the emulator answer HTTP 400, so read the body members.
   - AWS: $.__type == 'ValidationException', $.message == "1 validation error detected: Value 'everyone' at 'accessLevelFilter.value' failed to satisfy constraint: Member must satisfy enum value set: [self]".
   - Emulator: $.__type == 'InvalidParametersException', $.message == 'Invalid AccessLevelFilter value everyone: the only supported value is self.'
4. Repeat with any other out-of-set value (e.g. 'Account', 'all'): the emulator substitutes that value into its own sentence and still reports InvalidParametersException, so the divergence is in the code and the message template, not in one value.
5. Equivalent replay: replay fixture servicecatalog-scan-provisioned-products-parameter-validation and inspect step task#5.
