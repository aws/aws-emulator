Issue-Source: trace-sweep-divergence
Issue-Trace: geo-maps-static-map-bounding-box-length-bound
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: geo-maps-static-map-bounding-box-length-bound geo-maps-static-map-political-view-pattern
Issue-Shape-Id: com.amazonaws.geomaps#MapsService
Issue-Key: maps.geo|GetStaticMap|2xx->2xx|$headers.content-length
Issue-Related: 20261229T143832Z-maps-geo-asset-and-raster-responses-carry-emulator.md
Issue-Finder-Service: com.amazonaws.geomaps#MapsService
Issue-Trace-Services: com.amazonaws.geomaps#MapsService
Issue-Commit: fc6038e2c4846de9d58d6b5e6f77bcb1d9c30365

# maps.geo GetStaticMap serves a placeholder raster: Content-Type is always image/png and the body is a few hundred bytes

> _Note: this issue was identified against the code base at commit `fc6038e2c4846de9d58d6b5e6f77bcb1d9c30365`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetStaticMap

## Description
GetStaticMap answers 200 for these requests, but the raster it returns is an emulator-synthesized placeholder rather than a render of the requested map: the declared media type is a constant and the payload is a few hundred bytes whatever Width/Height/Style/PoliticalView was asked for. Two net-new causes in one component (the GetStaticMap response path). The x-amz-geo-pricing-bucket divergence that also appears in both clusters ('Core' expected, 'StaticMaps' served) is NOT re-filed here: it is already carried as cause 4 of the open issue 20261229T143832Z-maps-geo-asset-and-raster-responses-carry-emulator.md. That issue's cause 5 asserts the opposite direction of the Content-Type defect (a request AWS records as image/png answered image/jpeg) and does not cover the Content-Length/body-size cause at all, so neither cause below is owned by it.

Cause 1 of 2: GetStaticMap declares one constant Content-Type instead of the encoding AWS serves for the requested render.
AWS: GetStaticMapResponse binds Blob as the @httpPayload and ContentType to the Content-Type header, and the request carries NO member that selects an image codec (Smithy com.amazonaws.geomaps#GetStaticMap: input FileName @required @httpLabel @pattern ^map(@2x)?$, Width/Height @required @range 64..1400, Style enum, PoliticalView, Zoom, BoundingBox; output GetStaticMapResponse {Blob @httpPayload, ContentType @httpHeader("Content-Type"), CacheControl, ETag, PricingBucket @required}). The encoding is therefore chosen by the service from what it renders, and it is not one fixed value across requests: the recorded 200 for this request carries Content-Type: image/jpeg, while another recorded static-map request in the same corpus (geo-maps-static-map-label-size-enum) carries image/png (recorded behavior only - the model types ContentType as String and states no value). Hypothesis: imagery/raster-backed renders are served JPEG and vector-rendered maps PNG.
Emulator: answers 200 with Content-Type: image/png for every GetStaticMap, including this request, where the recording is image/jpeg.
Why: a client dispatches on the declared media type - it stores or re-serves the body as a .png, hands it to a PNG-only decoder, or applies PNG-specific handling (lossless/alpha) to bytes AWS delivers as JPEG. The 200 looks correct and the content handling is wrong, and a client cannot discover the real encoding from the response.
Fix: the GetStaticMap handler's response serializer in the geo-maps service crate - ContentType must be derived from the encoding the render actually produced for the requested style, not hard-wired to one value.
Traces: geo-maps-static-map-bounding-box-length-bound#task#1.

Cause 2 of 2: the static-map body is a fixed tiny placeholder, not a raster of the requested size.
AWS: the response payload is the rendered map image for the requested viewport at the requested Width and Height (both @required, @range 64..1400) - a raster of those pixel dimensions, whose Content-Length is accordingly orders of magnitude larger than a few hundred bytes. The corpus asserts the SHAPE of the recorded Content-Length (magnitude class), not a literal byte count, precisely because the exact byte count of a render is environment-specific (recorded behavior only).
Emulator: answers 200 with a body of 492 bytes for geo-maps-static-map-bounding-box-length-bound#task#1 and 577 bytes for geo-maps-static-map-political-view-pattern#task#1 - a constant-size stub that does not scale with Width/Height and does not depict the requested bounding box, zoom or political view.
Why: a client that decodes the image to display it, to measure its dimensions, or to size a cache/quota gets a stub instead of a map; a PoliticalView-sensitive caller in particular cannot see that the requested view was applied, since the same stub is returned for every view. Any test that renders a map area and checks it is non-empty passes against AWS and fails here.
Fix: the GetStaticMap handler's raster payload source in the geo-maps service crate - the served blob must be a render of the requested viewport at the requested pixel dimensions, not a fixed placeholder image.
Traces: geo-maps-static-map-political-view-pattern#task#1 (the same cluster key also covers geo-maps-static-map-bounding-box-length-bound#task#1).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout: 48 steps, 10 passed, 38 mismatched, 23 divergence clusters. Both clusters below answered the expected HTTP status 200; only response metadata/body diverge. Neither cluster is blocked by a stub and neither is reported as owned by an open issue (owned_by is empty for both).

Cause 1 - geo-maps-static-map-bounding-box-length-bound#task#1, GetStaticMap, 200 -> 200:
  $headers.content-type: value_mismatch (expected 'image/jpeg', got 'image/png')
  $headers.content-length: shape_mismatch (expected '<shaped-not-asserted>', got '492')
  $headers.x-amz-geo-pricing-bucket: value_mismatch (expected 'Core', got 'StaticMaps')  [already owned by 20261229T143832Z-maps-geo-asset-and-raster-responses-carry-emulator.md, cause 4]

Cause 2 - geo-maps-static-map-political-view-pattern#task#1, GetStaticMap, 200 -> 200:
  $headers.content-length: shape_mismatch (expected '<shaped-not-asserted>', got '577')
  $headers.x-amz-geo-pricing-bucket: value_mismatch (expected 'Core', got 'StaticMaps')  [already owned as above]

For contrast, the recorded Content-Type of the other static-map clusters in the corpus (geo-maps-static-map-label-size-enum#task#1/#task#4, geo-maps-static-map-zoom-range#task#1/#task#2) is image/png, which is what makes the constant image/png visible as a defect only on the request AWS records as image/jpeg.

Model citation: Smithy com.amazonaws.geomaps#GetStaticMap - GET /v2/static/{FileName}; FileName @required @httpLabel @pattern ^map(@2x)?$; Width, Height @required @range 64..1400; GetStaticMapResponse {Blob @httpPayload, ContentType @httpHeader("Content-Type"), CacheControl @httpHeader("Cache-Control"), ETag @httpHeader("ETag"), PricingBucket @required @httpHeader("x-amz-geo-pricing-bucket")}; no request member selects an image codec.

## Steps to Reproduce
1. git clone the repository and build/boot the emulator from the checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Cause 1: replay fixture geo-maps-static-map-bounding-box-length-bound step task#1 - GET /v2/static/map with the recorded bounding-box/width/height query - and inspect the Content-Type response header. It must be the media type of the image AWS renders for that request (image/jpeg in the recording), not a constant image/png.
4. Cause 2: replay fixture geo-maps-static-map-political-view-pattern step task#1 - GET /v2/static/map with the recorded political-view query - and inspect Content-Length / the body. The payload must be a raster of the requested Width x Height pixels (hundreds of times larger than the 577-byte stub served), and must differ when the viewport or political view differs; the same check applies to geo-maps-static-map-bounding-box-length-bound#task#1, which returns 492 bytes.
5. Both steps must answer 200 with the recorded header shapes; the x-amz-geo-pricing-bucket value in these same steps is tracked separately by 20261229T143832Z-maps-geo-asset-and-raster-responses-carry-emulator.md.
