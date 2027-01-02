Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigateway-import-rest-api-greedy-proxy-any-method-extension
Issue-Shape-Id: com.amazonaws.apigateway#BackplaneControlService
Issue-Key: apigateway|GetIntegration|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService

# apigateway: two recordings disagree on the GetIntegration 404 wording for a method that is not there

> _Filed by the fix for
> `20261223T163809Z-apigateway-2-causes-getintegration-and-getintegrationresponse-report-invalid.md`,
> which had to choose between two recordings of the same condition. It is recorded here rather
> than left invisible, so the next change to this wording starts from the conflict instead of
> flipping it a third time._

## Operation
GetIntegration

## Description
For a `GetIntegration` (and `GetIntegrationResponse`) whose addressed `httpMethod` names NO
method of the resource, two recordings of real AWS disagree on the `NotFoundException` message.
The HTTP status (404) and the error code (`NotFoundException`) are the same on both sides of
the disagreement; only the fixed message text differs.

* The BEHAVIORAL corpus (`simparity-behavioral-aws-v1`, checks
  `apigateway.delete-method-removes-integration`,
  `apigateway.put-integration-without-method-not-found` and
  `apigateway.get-integration-response-not-found-vs-badrequest`) records
  `Invalid Integration identifier specified` for a hand-built API, both when the method was
  removed by `DeleteMethod` and when the resource never carried a method — and, in the same
  flow, `Invalid Method identifier specified` for `PutIntegration` on that same method-less
  resource.
* The WIRE corpus (`simparity-wire-aws-v1`, fixture
  `apigateway-import-rest-api-greedy-proxy-any-method-extension`, step `task#3`) records
  `Invalid Method identifier specified` for a `GetIntegration` reading an integration an
  `ImportRestApi` of a greedy `{proxy+}` / any-method document did not materialise.

The emulator serves the behavioral reading: a call that needs the integration to stand is
refused with the integration whenever none stands at the addressed method, and only the calls
that need the method itself (the method's own operations, `PutIntegration`, `DeleteIntegration`)
are refused with the method. That rule is stated on
`crate::state::NO_SUCH_INTEGRATION` and exercised by the
`integration_record_a_call_needs`, `absent_integration_read_refusal`,
`integration_identifier_resolution`, `integration_address_refusals`,
`integration_address_resolution` and `imported_integration_address_levels` suites.

So the wire fixture's step diverges on `$.message` again, and the behavioral checks pass. The
reverse choice swaps which of the two diverges: it was made twice before (resolved issues
`20261208T122011Z-...`, `20261221T233729Z-...` cause 3) and each time the three behavioral
checks above were refiled.

## Evidence
`apigateway-import-rest-api-greedy-proxy-any-method-extension#task#3`, GetIntegration, status
404 on both sides:
  expected `$.message`: 'Invalid Method identifier specified'
  actual   `$.message`: 'Invalid Integration identifier specified'

The three behavioral checks named above pass with the current wording and fail with the other
one, so no wording satisfies both corpora at once.

## What would settle it
A recording that pins the CONDITION the two differ on rather than the operation: the same
`GetIntegration` against (1) a resource of an imported API that carries no method, (2) a
resource of a hand-built API that carries no method, (3) a method that stands with no
integration, in one run. A rule keyed on how the API was provisioned is not a rule the service
can be following, so the distinction — if there is one — has to be something the request or
the stored records carry. Until such a recording exists, do not flip the wording back: that
re-files the three behavioral checks without closing this one.

## Resolution
The distinction was in the request after all: the VERB the address carries. The wire step is
addressed at the `ANY` catch-all, which is not an HTTP method but the name of a resource's
catch-all method, while every behavioral row above is addressed at a plain HTTP verb (`GET`,
`DELETE`). A method's integration is the record it holds for the HTTP method it serves, so an
address spelled with an HTTP verb keys an integration whether or not a method stands under it
— and the integration is what the call could not produce — whereas an address spelled with the
catch-all (or any spelling no method can be stored under) keys none on its own and reaches an
integration only through the method record it names, so where no such method stands the METHOD
is what resolved to nothing. Both corpora are served by that one rule: no wording was flipped,
and the wire step and the three behavioral checks now agree.

