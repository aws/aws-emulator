Issue-Source: trace-sweep-divergence
Issue-Trace: directconnect-catalog-describe-locations
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: directconnect-catalog-describe-locations
Issue-Shape-Id: com.amazonaws.directconnect#OvertureService
Issue-Key: directconnect|DescribeLocations|2xx->2xx|$.locations[*]
Issue-Finder-Service: com.amazonaws.directconnect#OvertureService
Issue-Trace-Services: com.amazonaws.directconnect#OvertureService
Issue-Commit: 9a03f19fd5be18078d61a7e1ffe9ab8689ae96ff

# DescribeLocations us-west-2 catalog tail diverges from AWS's published location list

> _Note: this issue was identified against the code base at commit `9a03f19fd5be18078d61a7e1ffe9ab8689ae96ff`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeLocations

## Description
Cause 1 of 1: `DescribeLocations` for the `us-west-2` Region answers 200 with the right shape and the right element COUNT (ten), but the tail of the list — elements `$.locations[6]` through `$.locations[9]` — is not the list AWS publishes for that Region. Element 6 is published under the right identity but with an invented delivery-partner roster, and elements 7, 8 and 9 are locations the emulator invented rather than the ones AWS publishes at those positions.

AWS: Smithy `DescribeLocations` takes `smithy.api#Unit` and returns `Locations.locations: LocationList` of `Location{locationCode, locationName, region, availablePortSpeeds, availableProviders: ProviderList, availableMacSecPortSpeeds, availableBillingModes}` (status 200, errors `DirectConnectClientException` 400 / `DirectConnectServerException` 500). The model constrains none of the VALUES: which locations a Region publishes, each location's delivery partners (`availableProviders` — "The name of the service provider for the location") and the order they are published in are catalog facts, so this is recorded behavior only. The recorded `us-west-2` response publishes ten locations in a fixed order; at index 6 it publishes `locationCode` `CSDE1` / `locationName` `CoreSite DE1, Denver, CO` with nine partners — `Verizon, CoreSite, Megaport, GTT, Zayo Group, CenturyLink, IX Reach, XO Communications, Arelion` — and it publishes further locations at indices 7, 8 and 9 that the emulator's catalog does not carry.

Emulator: the step replays as a 200/200 mismatch on four element keys, `$.locations[6]`, `$.locations[7]`, `$.locations[8]`, `$.locations[9]`. For index 6 the emulator serves the correct `locationCode`/`locationName`/`region`/`availablePortSpeeds`/`availableMacSecPortSpeeds`/`availableBillingModes` but `availableProviders` = `Megaport, Zayo Group, CenturyLink, AT&T, Crown Castle, Comcast, Cox Business, PacketFabric, Arelion` — the right count (nine) with five wrong names (`AT&T`, `Crown Castle`, `Comcast`, `Cox Business`, `PacketFabric` served where AWS publishes `Verizon`, `CoreSite`, `GTT`, `IX Reach`, `XO Communications`). The crate's own comment admits it: `CORESITE_DENVER_PROVIDERS` is documented as "WHICH nine is catalogued" — a guess kept only to hold the count. Indices 7, 8 and 9 are likewise filled with rows the crate marks "Catalogued" rather than recorded — `EqSe3-EQ` / `Equinix SE3, Seattle, WA | Equinix, SE3, Seattle, WA`, `FlexHB1` / `Flexential Hillsboro, Hillsboro, OR` and `T5PDX` / `T5@Portland, Hillsboro, OR` — so the recorded locations AWS publishes at those positions are absent and three invented ones take their place.

Why: `DescribeLocations` is the operation a client calls to discover which `locationCode` it may pass to `CreateConnection`/`CreateInterconnect` and which delivery partner it can order a cross-connect from. A client that reads the catalog back gets location codes that do not exist in AWS and misses ones that do, so a provisioning flow driven by the emulator's catalog selects a code AWS would reject, and any partner-based selection (filtering locations by `availableProviders`) picks the wrong location or finds no match. Because the element count and ordering are right, the divergence is invisible to a client that only checks list length.

Fix: this is catalog state, not serialization — the handler renders faithfully from the store. The seeded `us-west-2` rows belong in the service's location-catalog state: correct `CSDE1`'s partner roster to the recorded nine names and replace the three catalogued placeholder rows at the end of the Region's published order with the locations the recorded response publishes at indices 7-9, keeping the Region's element count at ten and its published order intact.

Traces: fixture `directconnect-catalog-describe-locations`, step `task#1` (diverging keys `$.locations[6..9]`). The emulator's catalog rows are in `services/service-com-amazonaws-directconnect-overtureservice/src/state/published_locations.rs` (`CORESITE_DENVER_PROVIDERS` ~line 199; the `CSDE1` row ~line 746; the catalogued `EqSe3-EQ`/`FlexHB1`/`T5PDX` rows ~lines 766-823), rendered by `src/ops/describe_locations.rs`. No existing open issue covers this: the open `directconnect`-mentioning issues are about CloudFormation resource types and service-quotas defaults, not this catalog.

## Evidence
Replay step: fixture `directconnect-catalog-describe-locations`, step `task#1`, operation `DescribeLocations`, verdict `mismatch`, expected_status 200, actual_status 200.
divergence_key: `service=directconnect|DescribeLocations|status=200->200|keys=$.locations[6],$.locations[7],$.locations[8],$.locations[9]`

$.locations[6] — expected (AWS, recorded):
  locationCode: "CSDE1", locationName: "CoreSite DE1, Denver, CO", region: "us-west-2"
  availableProviders: ["Verizon", "CoreSite", "Megaport", "GTT", "Zayo Group", "CenturyLink", "IX Reach", "XO Communications", "Arelion"]
  availablePortSpeeds: ["100G", "1G", "10G"], availableMacSecPortSpeeds: ["100G", "10G"], availableBillingModes: PayAsYouGo + FlatRateTier1..5

$.locations[6] — actual (emulator):
  locationCode/locationName/region/availablePortSpeeds/availableMacSecPortSpeeds/availableBillingModes all match
  availableProviders: ["Megaport", "Zayo Group", "CenturyLink", "AT&T", "Crown Castle", "Comcast", "Cox Business", "PacketFabric", "Arelion"]  <-- 5 of 9 names wrong

$.locations[7], $.locations[8], $.locations[9] — reported as diverging in the same step. The emulator publishes, at those positions, rows its own source marks "Catalogued" (invented): "EqSe3-EQ", "FlexHB1", "T5PDX". They are not the locations the recorded us-west-2 response publishes there.

No status or error-code divergence: both sides are 200 and no error is involved, so the defect is purely the catalog's published values.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. Replay fixture `directconnect-catalog-describe-locations`, step `task#1`: an unsigned-body `DescribeLocations` (empty input) signed for Region `us-west-2`.
3. Compare the 200 response body against the recorded one: elements 0-5 match; `$.locations[6].availableProviders` differs in five of nine names, and `$.locations[7]`, `$.locations[8]`, `$.locations[9]` are different locations entirely.
