Issue-Source: trace-sweep-divergence
Issue-Trace: kafka-cluster-mutations-notfound-2
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kafka-cluster-mutations-notfound-2 kafka-vpc-connection-list-and-reject-on-foreign-cluster
Issue-Shape-Id: com.amazonaws.kafka#Kafka
Issue-Key: kafka|UpdateConnectivity|4xx->4xx|$.message
Issue-Key: kafka|UpdateConnectivity|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: kafka|UpdateConnectivity|4xx->4xx|status
Issue-Key: kafka|RejectClientVpcConnection|4xx->4xx|$.message
Issue-Key: kafka|RejectClientVpcConnection|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: kafka|RejectClientVpcConnection|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.kafka#Kafka
Issue-Trace-Services: com.amazonaws.kafka#Kafka
Issue-Commit: 4b352a7d1cd567cf84d5ba5400b06df4855f6070

# MSK cluster-scoped mutations on an unresolvable cluster answer 404 NotFoundException instead of 403 AccessDeniedException (2 causes)

> _Note: this issue was identified against the code base at commit `4b352a7d1cd567cf84d5ba5400b06df4855f6070`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateConnectivity

## Description
TWO causes, one shared fault: a mutating, cluster-scoped MSK call whose ClusterArn resolves no cluster is answered by the emulator as an ABSENCE (404 NotFoundException) where real MSK answers it as an AUTHORIZATION refusal (403, x-amzn-errortype AccessDeniedException). Both causes must be closed.

Cause 1 of 2 - UpdateConnectivity on a cluster ARN that resolves nothing.
AWS: Smithy (services/service-com-amazonaws-kafka-kafka) models UpdateConnectivity as PUT /v1/clusters/{ClusterArn}/connectivity with ClusterArn a required @httpLabel __string, and its error list is BadRequestException(400), ForbiddenException(403), InternalServerErrorException(500), NotFoundException(404), ServiceUnavailableException(503), UnauthorizedException(401). The model does not say which of those a nonexistent cluster gets, and the error type AWS actually serializes here is not even in the model, so this is recorded behavior only: for a well-formed cluster ARN in the caller's own account and Region that names no existing cluster, MSK refuses the mutation with HTTP 403, header x-amzn-errortype 'AccessDeniedException', and the IAM authorization message whose FIXED text is 'User: ' + <principal> + ' is not authorized to perform: kafka:' + <Action> + ' on resource: ' + <resource> + ' because no resource-based policy allows the kafka:' + <Action> + ' action'. Its VARIABLE parts come from the request: <principal> is the caller's IAM principal ARN taken from the signed request, <resource> is the ClusterArn exactly as submitted, and <Action> is the operation name ('UpdateConnectivity' here). Nothing in the message is a constant of one run - the account id, cluster name and cluster uuid in the recording are just that run's values filling the template. Hypothesis: MSK evaluates resource-level authorization on the ARN as submitted BEFORE resolving it, so an ARN naming no cluster can carry no resource-based policy and the call is denied rather than reported absent.
Emulator: HTTP 404 with x-amzn-errortype 'NotFoundException' and message 'The requested resource doesn’t exist.' This is deliberate in the handler: services/service-com-amazonaws-kafka-kafka/src/ops/update_connectivity.rs documents 'Absence is not a policy decision, so it is never answered as one' and routes an own-account unresolvable ClusterArn to state::resource_not_found. That rule is wrong for this operation.
Why: a client cannot tell a permissions problem from a missing resource. An SDK dispatches on the exception type, so code written against AWS catches AccessDeniedException (re-check the policy, stop, page an operator) and never fires; the 404 instead drives the 'resource is gone' branch - re-create the cluster, or silently treat a denied mutation as an already-removed resource. Retry classification also differs: 403 is terminal for the principal, 404 can be transient during a create.
Fix: the cluster-scoped authorization gate the handler calls before resolution (crate::state::authorization, as used by ops/update_connectivity.rs) must deny a ClusterArn it can resolve no cluster for with the unmodeled AccessDeniedException at HTTP 403 and the message template above, instead of falling through to the not-found path; the not-found answer stays correct for the read/describe paths the corpus confirms.
Traces: kafka-cluster-mutations-notfound-2#task#2.

Cause 2 of 2 - RejectClientVpcConnection on a cluster ARN that resolves nothing.
AWS: Smithy models RejectClientVpcConnection as PUT /v1/clusters/{ClusterArn}/client-vpc-connection with ClusterArn a required @httpLabel and VpcConnectionArn required in the body; its modeled errors are BadRequestException(400), ForbiddenException(403), InternalServerErrorException(500), ServiceUnavailableException(503), UnauthorizedException(401) - NotFoundException is NOT modeled for this operation at all. Recorded behavior only: rejecting a connection on a cluster ARN that resolves no cluster is refused with HTTP 403 and x-amzn-errortype 'AccessDeniedException', carrying the same template as Cause 1 with <Action> = 'RejectClientVpcConnection' and <resource> = the submitted ClusterArn.
Emulator: HTTP 404 with x-amzn-errortype 'NotFoundException' and message 'The requested resource doesn’t exist.' - a status and error type the operation does not even model, so no SDK error shape matches it.
Why: same as Cause 1, and worse here because NotFoundException is outside the operation's modeled error set: a strict client deserializes an unmodeled error as a generic/unknown service exception and loses the refusal reason entirely.
Fix: the same pre-resolution authorization gate, applied in the RejectClientVpcConnection handler (services/service-com-amazonaws-kafka-kafka/src/ops/reject_client_vpc_connection.rs) so the refusal is emitted as the 403 AccessDeniedException before any connection lookup, and so no unmodeled 404 is produced by this operation.
Note for the fixer: the OPEN behavioral issue 20261029T175822Z-kafka-client-vpc-connection-surface-on-a-nonexistent-cluster.md asserts NotFoundException for the ghost-cluster reject path. The recorded wire fixture for the same operation shows 403/AccessDeniedException, and that recording is the wire evidence here; the two statements must be reconciled rather than alternated between, and the ListClientVpcConnections step of the same fixture passes, so only the mutating arm is at issue.
Traces: kafka-vpc-connection-list-and-reject-on-foreign-cluster#task#2.

## Evidence
Replay of simparity-wire-aws-v1 (84 fixtures, 364 steps, 354 passed).

Cause 1 - fixture kafka-cluster-mutations-notfound-2, step task#2, operation UpdateConnectivity:
  expected: HTTP 403, x-amzn-errortype 'AccessDeniedException', $.message 'User: arn:aws:iam::<account>:user/<principal> is not authorized to perform: kafka:UpdateConnectivity on resource: <submitted cluster ARN> because no resource-based policy allows the kafka:UpdateConnectivity action'
  actual:   HTTP 404, x-amzn-errortype 'NotFoundException', $.message 'The requested resource doesn’t exist.'
  divergence_key service=kafka|UpdateConnectivity|status=403->404|keys=$.message,$headers.x-amzn-errortype,status

Cause 2 - fixture kafka-vpc-connection-list-and-reject-on-foreign-cluster, step task#2, operation RejectClientVpcConnection:
  expected: HTTP 403, x-amzn-errortype 'AccessDeniedException', $.message 'User: arn:aws:iam::<account>:user/<principal> is not authorized to perform: kafka:RejectClientVpcConnection on resource: <submitted cluster ARN> because no resource-based policy allows the kafka:RejectClientVpcConnection action'
  actual:   HTTP 404, x-amzn-errortype 'NotFoundException', $.message 'The requested resource doesn’t exist.'
  divergence_key service=kafka|RejectClientVpcConnection|status=403->404|keys=$.message,$headers.x-amzn-errortype,status

In both messages the only variable parts are the caller's principal ARN, the submitted cluster ARN and the action name; the rest of the sentence is fixed text.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Build a well-formed cluster ARN in the endpoint's own account and Region for a cluster that was never created, e.g. arn:aws:kafka:<region>:<account>:cluster/<never-created-name>/<uuid>-1.
3. Call UpdateConnectivity(ClusterArn=<that ARN>, CurrentVersion='K3ALDL2X8CZOM', ConnectivityInfo={publicAccess:{type:'DISABLED'}}). Observe HTTP 404 / NotFoundException 'The requested resource doesn’t exist.'; AWS answers HTTP 403 with x-amzn-errortype 'AccessDeniedException' and the 'User: ... is not authorized to perform: kafka:UpdateConnectivity on resource: ... because no resource-based policy allows the kafka:UpdateConnectivity action' message.
4. Call RejectClientVpcConnection(ClusterArn=<the same ARN>, VpcConnectionArn=<any well-formed never-issued vpc-connection ARN>). Same divergence, with the action name RejectClientVpcConnection in the expected message.
5. Re-replay fixtures kafka-cluster-mutations-notfound-2 (task#2) and kafka-vpc-connection-list-and-reject-on-foreign-cluster (task#2).
