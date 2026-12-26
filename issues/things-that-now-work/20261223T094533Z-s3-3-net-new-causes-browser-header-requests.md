Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3.cors-headers-on-header-signed-requests-follow-the-bucket-rule s3.presigned-urls-ignore-unsigned-browser-headers-tampered-signature-rejected s3.global-namespace-name-owned-in-one-region-rejected-from-another s3.s3-website-hosting-bare-folder-path-redirects-to-trailing-slash s3.s3-website-hosting-missing-key-with-no-error-document-is-rejected-with-the-default-error-page s3.s3-website-hosting-redirect-all-requests-to-answers-301-to-the-target-host
Issue-Shape-Id: com.amazonaws.s3#AmazonS3
Issue-Key: s3|GetObject|AccessDenied
Issue-Key: s3.presigned-urls-ignore-unsigned-browser-headers-tampered-signature-rejected|run#17|AssertionError|assert status == 200, f"presigned PUT with browser headers and Origin answered {status}: {raw!r}"
Issue-Key: s3.global-namespace-name-owned-in-one-region-rejected-from-another|run#10|AssertionError|assert (code, message) == ("BucketAlreadyOwnedByYou", _OWNED), (
Issue-Key: s3.s3-website-hosting-bare-folder-path-redirects-to-trailing-slash|_website_base_url#7|CapabilityNotOffered|candidates = ctx.s3_website_urls([f"http://{bucket}.s3-website-{ctx.region}.amazonaws.com",
Issue-Key: s3.s3-website-hosting-missing-key-with-no-error-document-is-rejected-with-the-default-error-page|_website_base_url#9|CapabilityNotOffered|candidates = ctx.s3_website_urls([f"http://{bucket}.s3-website-{ctx.region}.amazonaws.com",
Issue-Key: s3.s3-website-hosting-redirect-all-requests-to-answers-301-to-the-target-host|_website_base_url#9|CapabilityNotOffered|candidates = ctx.s3_website_urls([f"http://{bucket}.s3-website-{ctx.region}.amazonaws.com",
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3
Issue-Commit: bea109884d3f2765de23754206233d1db64e35e3

# s3: 3 net-new causes — browser-header requests refused with a non-AWS AccessDenied, CreateBucket of an owned name through another region answers IllegalLocationConstraintException, and no website endpoint is published

## Resolution

Cause 2 is FIXED: `CreateBucket` now settles whether the bucket name is already held in the
global namespace before it judges the location the create asks for against the endpoint it was
sent to, so a create of an owned name is answered 409 `BucketAlreadyOwnedByYou` through any
Region's endpoint (and a name held outside this account 409 `BucketAlreadyExists`). Its replay
key `s3.global-namespace-name-owned-in-one-region-rejected-from-another|run#10|…` passes, and
the rule is pinned by
`services/service-com-amazonaws-s3-amazons3/tests/all/global_namespace_ownership_order.rs`.

Causes 1 and 3 are BLOCKED outside the service crates; their five keys remain failing.

* Cause 1 (a signed request carrying `Origin`/`Sec-Fetch-*` is refused 403 `AccessDenied`) is
  refused by the CORE front door, in the agent-immutable `vendor/` tree:
  `vendor/smithy-server-runtime/src/multi_service_router.rs:258` calls
  `refuse_cross_site_browsers` (defined at `:375`) on every dispatch, after the operation is
  named and before authentication, and that function classifies with
  `RemoteOrigins::SameOriginOnly` and `allow_remote = false`
  (`vendor/server/src/listener_guard.rs:87`), so any request carrying an `Origin`, or a
  `Sec-Fetch-Site` of `same-site`/`cross-site`, is answered with the fixed sentence at
  `multi_service_router.rs:369`. No seam a service crate owns (`can_handle`,
  `override_operation`, `override_refusal`) is consulted for that decision, and the S3 crate
  already keeps CORS where it belongs — matching a bucket's rule in
  `src/service/cors_preflight.rs` and decorating the response rather than denying. The core
  change this needs: the router must not refuse a request on those headers alone when it carries
  a SigV4 presentation (or must offer the claiming service the verdict), leaving CORS to the
  response serializer.
* Cause 3 (no website endpoint is published) is the same absence already recorded in
  `20261126T115748Z-s3-the-static-website-data-plane-is-unreachable.md` and
  `20261118T010000Z-s3-the-rest-endpoint-serves-no-plaintext-http-and-no-website-endpoint.md`.
  The website SURFACE is served — `src/service/website_endpoint.rs`, reached at a bucket's
  website host and, for a client that resolves nothing else, at `/_aws/s3-website/<bucket>` —
  but no ADDRESS for it can be ANNOUNCED from a service crate: the core serves its one data port
  with a single TLS listener (`vendor/server/src/lib.rs:1252`) while a website endpoint is an
  `http://` host, and the same file computes exactly one published address for that port
  (`vendor/server/src/lib.rs:1261-1264`), with no seam for a service to announce a second.

> _Note: this issue was identified against the code base at commit `bea109884d3f2765de23754206233d1db64e35e3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetObject

## Description
Three distinct root causes in the S3 emulator, all grounded in failing behavioral checks of this run. None of these checks was marked ALREADY FILED or OWNED by the replay report.

Cause 1 of 3: a correctly signed S3 request that merely CARRIES browser headers is refused 403 AccessDenied.
AWS: Smithy: S3 GetObject (GET /{Bucket}/{Key+}) and PutObject (PUT /{Bucket}/{Key+}) take no CORS-related input members; the model binds no `Origin` or `Sec-Fetch-*` header and declares no error for one. AWS treats `Origin` and the `Sec-Fetch-Site`/`Sec-Fetch-Mode`/`Sec-Fetch-Dest` fetch-metadata headers as unsigned request metadata: a SigV4 header-signed or query-string-presigned request that carries them is authorized exactly as it would be without them, and the bucket's CORS configuration only governs which `Access-Control-*` response headers come back. A cross-site `Origin` is never itself a denial reason. Recorded behavior only for the fetch-metadata headers (the model is silent); the recordings show a 200 with the rule's CORS response headers.
Emulator: any request carrying `Origin` (or the browser fetch-metadata triple) is refused with HTTP 403, error code `AccessDenied`, message `Requests a browser sends from another site are refused`. That message is 100% emulator-authored fixed text — AWS has no such sentence for any error class. The signed GetObject in the CORS check never reached the object at all, and the presigned PUT carrying `Sec-Fetch-Site: cross-site` answered 403 instead of 200.
Why: every browser-based client of S3 — presigned-URL uploads/downloads from a web page, XHR/fetch with an Origin, any SDK run inside a browser — is refused outright. A client relying on AWS gets a hard AccessDenied for traffic AWS serves, and the CORS contract (the `Access-Control-Allow-Origin`/`-Methods`/`-Expose-Headers`/`-Max-Age`/`-Allow-Credentials` response headers the bucket rule grants) can never be observed.
Fix: the S3 crate's request-authorization/edge gate that inspects `Origin` and `Sec-Fetch-*` before dispatch — it must not deny on those headers; CORS belongs in the response-header serializer, keyed off the bucket's CORS configuration. Related open issue 20261117T213222Z-s3-3-net-new-browser-edge-refusal-causes.md describes neighbouring browser-edge refusals but does not carry these two checks' replay keys.
Traces: s3.cors-headers-on-header-signed-requests-follow-the-bucket-rule (header-signed GetObject with Origin refused), s3.presigned-urls-ignore-unsigned-browser-headers-tampered-signature-rejected (presigned PUT with browser headers answered 403).

Cause 2 of 3: CreateBucket for a name the caller already owns, sent to a different region's endpoint, answers IllegalLocationConstraintException instead of BucketAlreadyOwnedByYou.
AWS: Smithy: CreateBucket (PUT /{Bucket}) declares exactly two errors, `BucketAlreadyExists` (httpError 409) and `BucketAlreadyOwnedByYou` (httpError 409). The S3 bucket namespace is global: re-creating a name the same account already owns is answered 409 `BucketAlreadyOwnedByYou` with the message `Your previous request to create the named bucket succeeded and you already own it.` (fixed text, no variable parts). Ownership is resolved before the location constraint is considered, so the answer is the same whichever regional endpoint the second create is sent to.
Emulator: the second create, sent to a different regional endpoint with that region's `LocationConstraint`, is answered `IllegalLocationConstraintException` with `The <region> location constraint is incompatible for the region specific endpoint this request was sent to.` (the recording shows `us-east-2` filled into that template; the region is a value from the request, not part of the requirement). The already-owned condition is never reached.
Why: a client that probes global-namespace ownership — the standard "is this bucket name mine?" idempotent-create pattern — sees a location error instead of the ownership answer, and cannot distinguish "I already own this" from "someone else owns this" or from a genuine endpoint/constraint mistake.
Fix: the CreateBucket handler's ordering — resolve global-namespace ownership against bucket state before validating the location constraint against the endpoint region, and raise the modeled `BucketAlreadyOwnedByYou` (409).
Traces: s3.global-namespace-name-owned-in-one-region-rejected-from-another.

Cause 3 of 3: the emulator publishes no S3 static-website endpoint at all, so no website-hosting behavior can be served.
AWS: recorded behavior only (the website data plane is not in the Smithy model — PutBucketWebsiteConfiguration configures it, but the serving endpoint `<bucket>.s3-website-<region>.amazonaws.com` / `<bucket>.s3-website.<region>.amazonaws.com` is a separate HTTP endpoint). The recordings show that endpoint answering: a bare folder path 301-redirects to the same path with a trailing slash; a missing key on a bucket with no error document is refused with S3's default error page; a bucket configured with RedirectAllRequestsTo answers 301 to the configured target host.
Emulator: no website endpoint is announced or served — the harness reports `the emulator offers no S3 website endpoint (the run names no website endpoint template: s3_website_url=, SIMPARITY_S3_WEBSITE_URL)`, so none of the three website reads could be issued.
Why: static-website hosting is unusable. Index/error-document serving, folder redirects and RedirectAllRequestsTo are all unreachable, and anything downstream that resolves a WebsiteURL cannot be exercised.
Fix: the S3 crate's HTTP front end — stand up and announce the website endpoint alongside the REST endpoint, and route it to a website handler that applies the bucket's website configuration. Open issue 20261126T115748Z-s3-the-static-website-data-plane-is-unreachable.md covers the same missing endpoint for a different set of checks but does not carry these three checks' replay keys; 20261118T010000Z-s3-the-rest-endpoint-serves-no-plaintext-http-and-no-website-endpoint.md is also adjacent.
Traces: s3.s3-website-hosting-bare-folder-path-redirects-to-trailing-slash, s3.s3-website-hosting-missing-key-with-no-error-document-is-rejected-with-the-default-error-page, s3.s3-website-hosting-redirect-all-requests-to-answers-301-to-the-target-host.

## Evidence
Cause 1 — expected: a header-signed GetObject carrying `Origin: https://app.sim2real-probe.example.com` on a bucket whose CORS rule allows that origin answers 200 and carries access-control-allow-origin/-methods/-expose-headers/-max-age/-allow-credentials. Actual: `AssertionError: GetObject with an Origin header was refused: 'AccessDenied' 'Requests a browser sends from another site are refused'`.
Expected: a presigned PUT sent with `Sec-Fetch-Site: cross-site`, `Sec-Fetch-Mode: cors`, `Sec-Fetch-Dest: empty` and an Origin answers 200 (unsigned browser headers are ignored). Actual: `presigned PUT with browser headers and Origin answered 403: b'<?xml version="1.0"?><Error><Code>AccessDenied</Code><Message>Requests a browser sends from another site are refused</Message>...'`.

Cause 2 — expected: `('BucketAlreadyOwnedByYou', 'Your previous request to create the named bucket succeeded and you already own it.')` with HTTP 409. Actual: `creating an owned name through us-east-2 was answered 'IllegalLocationConstraintException': 'The us-east-2 location constraint is incompatible for the region specific endpoint this request was sent to.'`

Cause 3 — expected: an HTTP website endpoint for the bucket (http://<bucket>.s3-website-<region>.amazonaws.com) answering 301/404/200 per the bucket's website configuration. Actual: `simparity.behavioral.context.CapabilityNotOffered: the emulator offers no S3 website endpoint (the run names no website endpoint template: s3_website_url=, SIMPARITY_S3_WEBSITE_URL)` raised in context.py line 664 for all three website checks.

## Steps to Reproduce
Cause 1: create a bucket, PutBucketCors with a rule allowing origin https://app.example.com for GET/PUT/HEAD/POST with AllowedHeaders ['*'] and ExposeHeaders ['ETag']; put an object; then (a) issue a normally SigV4 header-signed GetObject with an extra `Origin: https://app.example.com` request header, and (b) issue a presigned PUT URL with `Sec-Fetch-Site: cross-site`, `Sec-Fetch-Mode: cors`, `Sec-Fetch-Dest: empty`. Both are refused 403 AccessDenied 'Requests a browser sends from another site are refused'; AWS answers 2xx and attaches the CORS response headers.
Cause 2: CreateBucket <name> against the us-west-2 endpoint; then CreateBucket the same <name> against the us-east-2 endpoint with CreateBucketConfiguration.LocationConstraint=us-east-2. The emulator answers IllegalLocationConstraintException; AWS answers 409 BucketAlreadyOwnedByYou.
Cause 3: PutBucketWebsite on a bucket (index document, optionally RedirectAllRequestsTo) and GET the bucket's website endpoint. No website endpoint is published by the emulator.
