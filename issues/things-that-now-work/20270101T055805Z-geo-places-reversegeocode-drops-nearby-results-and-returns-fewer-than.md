Issue-Source: trace-sweep-divergence
Issue-Trace: reverse-geocode-include-place-types-count-bounds
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: reverse-geocode-include-place-types-count-bounds
Issue-Shape-Id: com.amazonaws.geoplaces#PlacesService
Issue-Key: geo-places|ReverseGeocode|2xx->2xx|$.ResultItems[*]
Issue-Finder-Service: com.amazonaws.geoplaces#PlacesService
Issue-Trace-Services: com.amazonaws.geoplaces#PlacesService
Issue-Commit: cc4502b1b7b55d2d4d7bef811dc2a145e7f4637e

# ReverseGeocode drops nearby results and returns fewer than MaxResults

> _Note: this issue was identified against the code base at commit `cc4502b1b7b55d2d4d7bef811dc2a145e7f4637e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ReverseGeocode

## Description
Cause 1 of 1: ReverseGeocode under-populates ResultItems — it answers with only the place whose own extent contains QueryPosition and omits the other places of the requested PlaceType that stand near that position, so the response carries fewer items than the request's MaxResults even though the catalog holds qualifying places.

AWS: ReverseGeocode "converts geographic coordinates into a human-readable address or place" and answers with the places NEAR the queried position, ranked by proximity. Smithy (com.amazonaws.geoplaces#ReverseGeocode): input QueryPosition (Position, @length 2..2, required) documents "Results closer to the position will be ranked higher then results further away from the position"; MaxResults (Integer, @range 1..100, "Default value: 1") is "an optional limit for the number of results returned in a single call" — a LIMIT, not a target, but AWS fills it up to the number of qualifying places; Filter.IncludePlaceTypes (ReverseGeocodeFilterPlaceTypeList, @length 1..7, @uniqueItems, values Locality | Intersection | Street | PointAddress | InterpolatedAddress | SecondaryAddress | PointOfInterest) restricts WHICH types may be returned and does not restrict how many. Output ResultItems is a ReverseGeocodeResultItemList of @length 0..100. The recording shows a single ReverseGeocode request, with a place-type filter admitting Intersection and a MaxResults above 1, answering HTTP 200 with three ResultItems: the covering place, then two further places of PlaceType "Intersection" (street crossings on the same street), each with its own PlaceId, Title, Address (whose Address.Intersection names the two crossing streets), Position, Distance and MapView.

Emulator: the same request answers HTTP 200 with ResultItems[0] only. ResultItems[1] and ResultItems[2] are missing entirely (replay detail: "$.ResultItems[1]: missing (expected {...'PlaceType': 'Intersection'...}, got None)" and the same for $.ResultItems[2]). The status, the PricingBucket header and ResultItems[0] are as recorded; the list is simply short.

Why: a client asking for the crossings or other nearby features around a coordinate, and sizing its page with MaxResults, receives a single item and concludes the catalog holds nothing else at that position. Any consumer that reverse-geocodes a point to enumerate the crossings bounding its block, or that pages a reverse-geocode result set, silently loses results; the omission is indistinguishable from "no such place" because the list comes back well-formed and the response status is a success.

Hypothesis: candidate selection admits a place only when the place's own extent CONTAINS the queried position unless an explicit QueryRadius was supplied, so places standing near the position — which AWS returns ranked by Distance — are never candidates when no radius is given, and the place-type filter then has nothing but the single covering place left to admit.

Fix: the ReverseGeocode handler's candidate selection — the proximity/extent query behind it and the MaxResults truncation that follows, in the geo-places state layer, not the serializer: the items that do come back are shaped correctly.

Traces: reverse-geocode-include-place-types-count-bounds#task#1.

No open geo-places issue covers this: the open issues on this service concern PricingBucket tiering, AdditionalFeatures projection, Autocomplete result typing/Language and SearchText's QueryId mutual-exclusion refusal, none of which touch ReverseGeocode's result-set population.

## Evidence
Fixture reverse-geocode-include-place-types-count-bounds, step task#1, operation ReverseGeocode (POST /v2/reverse-geocode).

Expected (recorded AWS): HTTP 200 with three entries in $.ResultItems. $.ResultItems[1] = {PlaceId: <shaped>, PlaceType: 'Intersection', Title: 'W 14th Ave & Bannock St, Denver, CO, United States', Address: {Label: same, Country: {Code2 US, Code3 USA, Name United States}, Region: {Code CO, Name Colorado}, SubRegion: {Name Denver}, Locality: Denver, District: Civic Center, Intersection: ['W 14th Ave','Bannock St']}, Position: [-104.99024, 39.73846], Distance: <shaped>, MapView: [-104.99034, 39.73846, -104.99024, 39.74]}. $.ResultItems[2] = the analogous Intersection entry {Title/Label: 'Bannock St & W Colfax Ave, Denver, CO 80202, United States', Intersection: ['Bannock St','W Colfax Ave'], Position: [-104.99034, 39.74], MapView: [-104.99034, 39.73846, -104.99024, 39.74]}. (Those names, coordinates and ids are this recording's catalog values filling the template; the requirement is that the additional qualifying nearby places of the filtered PlaceType are present, each with PlaceId/PlaceType/Title/Address/Position/Distance/MapView, ordered nearest first.)

Actual (emulator): HTTP 200 with a single entry. $.ResultItems[1] -> None, $.ResultItems[2] -> None. No status, error code or error message divergence; the divergence is the missing list members.

Model citations: Smithy com.amazonaws.geoplaces#ReverseGeocode — MaxResults @range 1..100 ("Default value: 1"); QueryPosition @length 2..2 ("Results closer to the position will be ranked higher then results further away"); ReverseGeocodeFilter.IncludePlaceTypes @length 1..7 @uniqueItems over ReverseGeocodeFilterPlaceType {Locality, Intersection, Street, PointAddress, InterpolatedAddress, SecondaryAddress, PointOfInterest}; ReverseGeocodeResponse.ResultItems @length 0..100.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Fixture reverse-geocode-include-place-types-count-bounds, step task#1: POST /v2/reverse-geocode with a QueryPosition, a Filter.IncludePlaceTypes list that admits Intersection, and MaxResults greater than 1.
3. Observe HTTP 200 with exactly one element in ResultItems.
4. Compare with the recorded response, which carries three elements: the covering place followed by the two nearby PlaceType 'Intersection' places on the same street, each with Distance and MapView.
5. The divergence clusters as service=geo-places|ReverseGeocode|status=200->200|keys=$.ResultItems[1],$.ResultItems[2].
