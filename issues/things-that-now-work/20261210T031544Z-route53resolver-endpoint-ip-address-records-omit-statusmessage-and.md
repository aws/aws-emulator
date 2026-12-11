Issue-Source: trace-sweep-divergence
Issue-Trace: route53resolver-inbound-endpoint-ip-association-refusals
Issue-Step: task#10
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: route53resolver-inbound-endpoint-ip-association-refusals route53resolver-outbound-endpoint-ip-address-add-remove-and-rename
Issue-Shape-Id: com.amazonaws.route53resolver#Route53Resolver
Issue-Key: route53resolver|ListResolverEndpointIpAddresses|2xx->2xx|$.IpAddresses[*]
Issue-Key: route53resolver|AssociateResolverEndpointIpAddress|4xx->4xx|$.Message
Issue-Key: route53resolver|AssociateResolverEndpointIpAddress|4xx->2xx|$.Message
Issue-Key: route53resolver|AssociateResolverEndpointIpAddress|4xx->2xx|$.__type
Issue-Key: route53resolver|AssociateResolverEndpointIpAddress|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.route53resolver#Route53Resolver
Issue-Trace-Services: com.amazonaws.route53resolver#Route53Resolver
Issue-Commit: 8c49cb5ed2a6d75ccd59c114048a32448fe32d3c

# route53resolver endpoint IP address records omit StatusMessage and IP-association validation is missing or misworded

> _Note: this issue was identified against the code base at commit `8c49cb5ed2a6d75ccd59c114048a32448fe32d3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListResolverEndpointIpAddresses

## Description
Five wire divergences on Route 53 Resolver endpoint IP addresses: the IpAddressResponse records the emulator serves omit the modeled StatusMessage, and the AssociateResolverEndpointIpAddress validation path either refuses with the wrong message or does not refuse at all. Each cause must be closed before this issue is submitted.

=== Cause 1 of 5: ListResolverEndpointIpAddresses omits IpAddressResponse.StatusMessage ===
AWS: Smithy (services/service-com-amazonaws-route53resolver-route53resolver/smithy-model/com-amazonaws-route53resolver-route53resolver.json) defines IpAddressResponse with members IpId, SubnetId, Ip, Ipv6, Status (enum IpAddressStatus, including ATTACHED), StatusMessage (@length 0-255, 'A message that provides additional information about the status of the request'), CreationTime and ModificationTime. Recorded behavior: every attached address AWS returns carries StatusMessage whose fixed text is 'This IP address is operational.' alongside Status ATTACHED.
Emulator: answers 200 but each element of $.IpAddresses has no StatusMessage member at all (the replay reports every element as both missing and extra because the record differs only by that member).
Why: StatusMessage is the only prose AWS attaches to a per-address state; a client that surfaces or asserts it on each network interface reads None, and code that pairs Status with its explanation has no explanation to show.
Fix: the IpAddressResponse serializer in the route53resolver crate (shared by ListResolverEndpointIpAddresses) plus the endpoint-IP record in state, which must carry the status message for each address's lifecycle state.
Traces: route53resolver-inbound-endpoint-ip-association-refusals#task#10.

=== Cause 2 of 5: the same omission on the listing taken after a third address is associated, and the listed address is one AWS never accepted ===
AWS: the listing after a successful association returns three attached addresses, each with StatusMessage 'This IP address is operational.', and each Ip inside the endpoint's subnet CIDR.
Emulator: the three records again have no StatusMessage, and the third record carries the IP from the request AWS refuses as out of CIDR range (Cause 5) rather than the address AWS actually attached — so the listing publishes an address the service would never have created.
Why: a caller enumerating the endpoint's network interfaces to build its own inventory sees a non-existent address and no status prose; downstream reconciliation against the subnet CIDR fails.
Fix: as Cause 1 for the serializer; the phantom record disappears once the association validation of Cause 5 refuses the request.
Traces: route53resolver-inbound-endpoint-ip-association-refusals#task#13.

=== Cause 3 of 5: the same StatusMessage omission on an outbound endpoint's address listing ===
AWS: as Cause 1 — direction makes no difference; each attached address carries Status ATTACHED and StatusMessage 'This IP address is operational.'.
Emulator: StatusMessage absent from every listed address here too, confirming the omission is in the shared record/serializer and not one handler.
Why: see Cause 1.
Fix: see Cause 1.
Traces: route53resolver-outbound-endpoint-ip-address-add-remove-and-rename#task#6.

=== Cause 4 of 5: AssociateResolverEndpointIpAddress refuses an IpAddress with no SubnetId using the emulator's own sentence instead of AWS's [RSLVR-00403] message ===
AWS: AssociateResolverEndpointIpAddress takes required IpAddress (IpAddressUpdate: IpId/SubnetId/Ip/Ipv6, none individually required by the model) and binds InvalidParameterException, InvalidRequestException, ResourceNotFoundException, ResourceExistsException, LimitExceededException, AccessDeniedException, InternalServiceErrorException and ThrottlingException, all at HTTP 400. The model carries no message text, so the requirement is the recorded refusal: HTTP 400 with Message whose text is entirely FIXED — '[RSLVR-00403] Subnet ID cannot be empty.' — with no variable part (nothing from the request is echoed).
Emulator: refuses with the correct HTTP 400 but Message 'IpAddress must specify the SubnetId the IP address is in' — AWS's wording replaced and the bracketed RSLVR code dropped.
Why: every modeled error of this operation is HTTP 400, so the bracketed RSLVR code inside the message is the discriminator clients, log pipelines and alarm rules key on; a message with no code cannot be matched by any classifier written against AWS.
Fix: the AssociateResolverEndpointIpAddress input validation must raise the service's RSLVR-00403 refusal builder (fixed text, no interpolation) instead of formatting its own sentence.
Traces: route53resolver-inbound-endpoint-ip-association-refusals#task#6.

=== Cause 5 of 5: AssociateResolverEndpointIpAddress ACCEPTS an IP outside the named subnet's CIDR range that AWS refuses ===
AWS: the IP in IpAddress must lie inside the CIDR range of the SubnetId it names and must not be a reserved address. Recorded behavior: an address outside that range is refused HTTP 400 with __type InvalidRequestException and a Message whose FIXED text is '[RSLVR-00405] IPv6 address "<ip>" is either not in subnet "<subnetId>" CIDR range or is reserved.' — the two quoted VARIABLE parts are the Ip and the SubnetId copied verbatim from the request; everything else, including the bracketed code, is fixed. (Smithy binds InvalidRequestException to this operation at HTTP 400 and models no message text, so the recorded body is the requirement.)
Emulator: answers HTTP 200 and attaches the address — status expected 400 got 200, with $.__type and $.Message absent. The accepted address then leaks into the endpoint's address listing (Cause 2) and inflates IpAddressCount (filed in the ResolverEndpoint shape/state issue).
Why: the refusal is the service's guarantee that an endpoint's network interfaces are reachable in their subnet. A client that relies on it to validate its own address allocation gets a success for an impossible address, builds an endpoint whose addresses cannot route, and never exercises its error path; the emulator's state is then permanently inconsistent with what AWS would hold.
Fix: the AssociateResolverEndpointIpAddress handler's validation in the route53resolver crate — before attaching, check the requested Ip/Ipv6 against the CIDR of the named subnet (and the reserved-address rule) and raise InvalidRequestException with the RSLVR-00405 body.
Traces: route53resolver-inbound-endpoint-ip-association-refusals#task#8.

## Evidence
Trace set simparity-wire-aws-v1, 315/350 steps passed; all five clusters are [mismatch] verdicts with empty stub_path and no owning issue.

Cause 1 — route53resolver-inbound-endpoint-ip-association-refusals#task#10 (ListResolverEndpointIpAddresses, 200->200): each $.IpAddresses[i] expected {'Ip': <addr>, 'IpId': <shaped-not-asserted>, 'SubnetId': <subnet>, 'Status': 'ATTACHED', 'StatusMessage': 'This IP address is operational.', 'CreationTime'/'ModificationTime': <shaped-not-asserted>} but got the same record WITHOUT StatusMessage. (The IpId/CreationTime values in the recording are per-run and not asserted.)
Cause 2 — route53resolver-inbound-endpoint-ip-association-refusals#task#13 (ListResolverEndpointIpAddresses, 200->200): three records, all missing StatusMessage; $.IpAddresses[2] expected Ip in the endpoint's subnet range but got the out-of-range address the emulator accepted in Cause 5.
Cause 3 — route53resolver-outbound-endpoint-ip-address-add-remove-and-rename#task#6 (ListResolverEndpointIpAddresses, 200->200): both records missing StatusMessage 'This IP address is operational.'.
Cause 4 — route53resolver-inbound-endpoint-ip-association-refusals#task#6 (AssociateResolverEndpointIpAddress, 400->400): $.Message expected '[RSLVR-00403] Subnet ID cannot be empty.' got 'IpAddress must specify the SubnetId the IP address is in'. Also affects the same fixture's task#9.
Cause 5 — route53resolver-inbound-endpoint-ip-association-refusals#task#8 (AssociateResolverEndpointIpAddress): status expected 400, got 200; $.__type expected 'InvalidRequestException', got None; $.Message expected '[RSLVR-00405] IPv6 address "<ip>" is either not in subnet "<subnetId>" CIDR range or is reserved.' (recorded with the request's own ip and subnet id filling the two quoted slots), got None.

Model evidence (smithy_query on services/service-com-amazonaws-route53resolver-route53resolver/smithy-model/com-amazonaws-route53resolver-route53resolver.json): IpAddressResponse declares StatusMessage @length 0-255; IpAddressStatus includes ATTACHED; AssociateResolverEndpointIpAddress takes required ResolverEndpointId and required IpAddress (IpAddressUpdate) and binds InvalidParameterException / InvalidRequestException / ResourceExistsException / ResourceNotFoundException / LimitExceededException all at HTTP 400 with no modeled message text, so the recorded refusal bodies are the requirement.

## Steps to Reproduce
1. Clone the repo, boot the emulator built from it, and replay trace set simparity-wire-aws-v1.
2. Or by hand with a botocore route53resolver client, after creating a VPC (e.g. 10.94.0.0/16), a subnet inside it (e.g. 10.94.8.0/24) and a security group, and an inbound resolver endpoint with two addresses in that subnet:
   a. list_resolver_endpoint_ip_addresses(ResolverEndpointId=<id>) — every IpAddresses element lacks StatusMessage ('This IP address is operational.') (Causes 1 and 3; repeat on an outbound endpoint for Cause 3).
   b. associate_resolver_endpoint_ip_address(ResolverEndpointId=<id>, IpAddress={'Ip': <addr in subnet>}) with NO SubnetId — expect HTTP 400 Message '[RSLVR-00403] Subnet ID cannot be empty.'; the emulator serves its own sentence (Cause 4).
   c. associate_resolver_endpoint_ip_address(ResolverEndpointId=<id>, IpAddress={'SubnetId': <subnet>, 'Ip': '10.200.0.5'}) — an address outside the subnet CIDR. Expect HTTP 400 InvalidRequestException with the [RSLVR-00405] body; the emulator returns 200 and attaches it (Cause 5).
   d. list_resolver_endpoint_ip_addresses(ResolverEndpointId=<id>) again — the phantom address is listed, still with no StatusMessage (Cause 2).
3. Re-replay these fixture steps to confirm the fix: route53resolver-inbound-endpoint-ip-association-refusals#task#6, #task#8, #task#10 and #task#13, and route53resolver-outbound-endpoint-ip-address-add-remove-and-rename#task#6.
