Issue-Source: trace-sweep-divergence
Issue-Trace: geo-maps-vector-basemap-style-workflow
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: geo-maps-vector-basemap-style-workflow geo-maps-static-map-bounding-box-length-bound
Issue-Shape-Id: com.amazonaws.geomaps#MapsService
Issue-Key: maps.geo|GetSprites|2xx->2xx|$headers.content-type
Issue-Key: maps.geo|GetGlyphs|2xx->2xx|$headers.content-type
Issue-Key: maps.geo|GetStaticMap|2xx->2xx|$headers.content-type
Issue-Related: 20261208T094500Z-maps-geo-getsprites-sprite-index-the-plates-after-the-blue-pentagon-and-the-offsets-that-follow-them.md
Issue-Related: 20261208T171419Z-maps-geo-getglyphs-and-getsprites-serve-synthesized-asset-bytes-instead.md
Issue-Related: 20261230T005500Z-maps-geo-getstaticmap-serves-a-placeholder-raster-content.md
Issue-Finder-Service: com.amazonaws.geomaps#MapsService
Issue-Trace-Services: com.amazonaws.geomaps#MapsService
Issue-Commit: b44c53de6ead32460e663b72ffbbb927dc5a23ed

# maps.geo binary asset responses synthesize the payload and guess Content-Type

> _Note: this issue was identified against the code base at commit `b44c53de6ead32460e663b72ffbbb927dc5a23ed`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetSprites

## Description
Four causes, all in maps.geo's raw-asset delivery path: every operation whose output is an httpPayload Blob (GetSprites, GetGlyphs, GetStaticMap) returns a locally synthesized body and derives the Content-Type response header from whatever the emulator decided to generate, instead of serving the published asset and the Content-Type that asset is published with. The Smithy model binds these as opaque payloads -- GetSpritesResponse/GetGlyphsResponse/GetStaticMapResponse each have `Blob` @httpPayload and `ContentType` @httpHeader("Content-Type") with target `String` -- so the service, not the protocol, decides both the bytes and the header, and a client has no other source of truth for either.

Cause 1 of 4: GetSprites sprite sheet (the .png plate).
AWS: recorded behavior only -- the model constrains GetSprites.FileName to `^sprites(@2x)?\.(png|json)$` and types ContentType as a free String, so the wire recording is the requirement. For the sprite *sheet* request AWS answers 200 with ContentType `binary/octet-stream` and the published plate bytes (the recording's plate is ~120 KB; the exact length and digest are properties of the published asset, not of a run).
Emulator: answers 200 but with Content-Type `image/png` and a ~3 KB body generated at request time; the payload digest differs from the published asset's.
Why: a client that stores or proxies sprite plates keys on the served Content-Type and caches the bytes; it records `image/png` where AWS records `binary/octet-stream`, and any consumer that renders the sheet against sprites.json gets a plate whose dimensions do not match the index, so icons are sliced from the wrong pixels.
Fix: the GetSprites handler's asset source and its ContentType serialization -- serve the published plate for (Style, ColorScheme, Variant, FileName) and emit the asset's published Content-Type rather than sniffing the generated image.
Traces: geo-maps-vector-basemap-style-workflow#task#2.

Cause 2 of 4: GetSprites sprite index (the .json document).
AWS: recorded behavior only -- AWS answers the `sprites.json` variant 200 with ContentType `binary/octet-stream` (AWS does not label this payload `application/json`), and the index's per-icon `x`/`y`/`width`/`height` values are the published plate geometry.
Emulator: answers 200 with Content-Type `application/json`, and the index geometry is computed by the emulator rather than published: icon boxes come out one pixel short and the trailing icons' origins are shifted by one (e.g. a 22x22 icon reported 21x21, and the x origins of the trailing place icons each low by 1; the heavy-goods-vehicle shield's height reported short).
Why: the Content-Type differs from AWS for the same request, and a renderer that trusts the index crops each icon one pixel short and one pixel off-origin across the whole tail of the sheet.
Fix: the GetSprites handler's sprite-index state/serializer -- return the published index document verbatim and its published Content-Type, not a computed packing.
Traces: geo-maps-vector-basemap-style-workflow#task#3. Related open issues that do NOT cover this step (the replay reports it unowned): 20261208T094500Z-maps-geo-getsprites-sprite-index-the-plates-after-the-blue-pentagon-and-the-offsets-that-follow-them.md and 20261208T171419Z-maps-geo-getglyphs-and-getsprites-serve-synthesized-asset-bytes-instead.md.

Cause 3 of 4: GetGlyphs glyph range (.pbf).
AWS: recorded behavior only -- the model constrains GetGlyphs.FontUnicodeRange to `^[0-9]+-[0-9]+\.pbf$` and types ContentType as a free String; AWS answers 200 with ContentType `binary/octet-stream` and the published glyph-range protobuf for that font stack and range.
Emulator: answers 200 with Content-Type `application/protobuf` and a body it generated (the recording's published range and the emulator's differ in both length and digest -- the emulator's is roughly twice the published size).
Why: the served header is not the one AWS serves for the same URI, and the SDF glyph metrics in a synthesized range are not the published font's, so text layout computed from them is wrong wherever that range is used.
Fix: the GetGlyphs handler's asset source and its ContentType serialization.
Traces: geo-maps-vector-basemap-style-workflow#task#4. Related open issue that does NOT cover this step: 20261208T171419Z-maps-geo-getglyphs-and-getsprites-serve-synthesized-asset-bytes-instead.md.

Cause 4 of 4: GetStaticMap raster.
AWS: recorded behavior only -- GetStaticMapResponse binds `Blob` @httpPayload and `ContentType` @httpHeader("Content-Type"); for a bounding-box render AWS answers 200 with ContentType `image/jpeg` and a rendered raster whose length is in the tens-of-kilobytes class for the requested Width/Height (the model ranges both 64..1400).
Emulator: answers 200 with Content-Type `image/png` for the same request, and the body is a few hundred bytes -- a fixed placeholder, not a render sized to the requested Width/Height.
Why: a client that dispatches on Content-Type (saving the tile, handing it to an image decoder that was told to expect JPEG, or content-negotiating a cache) gets a format AWS never returned here, and anything asserting that a requested WxH map produced a plausible raster sees a constant stub.
Fix: the GetStaticMap handler's raster production and its ContentType serialization -- emit the JPEG Content-Type AWS serves for this request shape and a body whose size tracks the requested Width/Height.
Traces: geo-maps-static-map-bounding-box-length-bound#task#1. Related open issue that does NOT cover this step (the replay reports it unowned; the owned sibling is the political-view fixture): 20261230T005500Z-maps-geo-getstaticmap-serves-a-placeholder-raster-content.md.

## Evidence
Replay of corpus simparity-wire-aws-v1 against the emulator (15 fixtures, 48 steps, 38 passed, 10 mismatched, score 79.2%). All four causes are status 200 -> 200 mismatches on the response header/body.

Cause 1 -- geo-maps-vector-basemap-style-workflow#task#2, GetSprites:
  $headers.content-type: expected 'binary/octet-stream', got 'image/png'
  $.__wire_length__: expected 120949, got 3137
  $.__wire_sha256__: expected '79fb0e71750a9b00152aaae4966e8e2e0b868ecd04bde28e6fef72baf85749cd', got 'f14a67fa7bbdd41d0ff8aec0755b1f6be23f066086265eed7e55b4b0e2e2eef7'
  (length/digest are the published asset's identity in this recording; the requirement is "the published plate", not these literals.)

Cause 2 -- geo-maps-vector-basemap-style-workflow#task#3, GetSprites (sprites.json):
  $headers.content-type: expected 'binary/octet-stream', got 'application/json'
  $.truck-parking.width: expected 22, got 21
  $.truck-parking.height: expected 22, got 21
  $.truck-services.x: expected 898, got 897
  $.truck-weigh-station.x: expected 919, got 918
  $.shield-hgv-weight_per_axle_restriction_usa.height: expected 36, got 34

Cause 3 -- geo-maps-vector-basemap-style-workflow#task#4, GetGlyphs:
  $headers.content-type: expected 'binary/octet-stream', got 'application/protobuf'
  $.__wire_length__: expected 79062, got 139603
  $.__wire_sha256__: expected '6caf4cd6cd7527a06080129bc7c98d62f61a86691a38658afef79f86fe6a3a39', got '9044c401cc493f75b5832ff33eeb9f53e43875fa2605dcab75395a88d2e5c2aa'

Cause 4 -- geo-maps-static-map-bounding-box-length-bound#task#1, GetStaticMap:
  $headers.content-type: expected 'image/jpeg', got 'image/png'
  $headers.content-length: shape_mismatch (recorded length class not matched; emulator served 492 bytes)

Smithy (services/service-com-amazonaws-geomaps-mapsservice): GetSprites GET /v2/styles/{Style}/{ColorScheme}/{Variant}/sprites/{FileName}, FileName pattern ^sprites(@2x)?\.(png|json)$, output Blob @httpPayload + ContentType @httpHeader("Content-Type"); GetGlyphs GET /v2/glyphs/{FontStack}/{FontUnicodeRange}, FontUnicodeRange pattern ^[0-9]+-[0-9]+\.pbf$, same output binding; GetStaticMap GET /v2/static/{FileName}, Width/Height @range 64..1400 required, output Blob @httpPayload + ContentType @httpHeader("Content-Type"). No operation declares a Content-Type value, so the served header is the service's choice and the recording is the requirement.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay corpus simparity-wire-aws-v1.
3. Cause 1: replay fixture geo-maps-vector-basemap-style-workflow step task#2 -- GET /v2/styles/Standard/Light/Default/sprites/sprites.png. Observe Content-Type image/png and a ~3 KB synthesized body where the recording has binary/octet-stream and the published ~121 KB plate.
4. Cause 2: replay geo-maps-vector-basemap-style-workflow step task#3 -- GET the sprites.json variant of the same path. Observe Content-Type application/json and an index whose icon boxes/origins are computed (22x22 reported as 21x21, trailing x origins low by 1) where the recording has binary/octet-stream and the published geometry.
5. Cause 3: replay geo-maps-vector-basemap-style-workflow step task#4 -- GET /v2/glyphs/{FontStack}/{range}.pbf. Observe Content-Type application/protobuf and a body of a different length/digest than the published range, where the recording has binary/octet-stream.
6. Cause 4: replay geo-maps-static-map-bounding-box-length-bound step task#1 -- GET /v2/static/map?bounding-box=...&width=...&height=.... Observe Content-Type image/png and a ~492-byte placeholder where the recording has image/jpeg and a rendered raster sized to the request.
All four steps return HTTP 200; only the Content-Type header and the payload diverge.
