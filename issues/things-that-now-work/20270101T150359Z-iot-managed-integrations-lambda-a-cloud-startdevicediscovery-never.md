Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iot-managed-integrations__lambda.cloud-discovery-devices-reported-by-connector-function
Issue-Key: iot-managed-integrations__lambda.cloud-discovery-devices-reported-by-connector-function|_discovered_devices#41|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.iotmanagedintegrations#IotManagedIntegrations com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 7b569a558dfe221c74e6dae1391b217231c81993

# iot-managed-integrations__lambda: a CLOUD StartDeviceDiscovery never leaves RUNNING — the connector Lambda is not invoked and no discovered device is ever listed

> _Note: this issue was identified against the code base at commit `7b569a558dfe221c74e6dae1391b217231c81993`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartDeviceDiscovery

## Description
Cause 1 of 1.

AWS: recorded behavior only for the discovery lifecycle (the Smithy model declares the shapes but not the state machine). A CLOUD device discovery started against an account association whose connector destination points at a LAMBDA cloud connector:
  * StartDeviceDiscovery returns an `Id` matching the modelled identifier shape `[A-Za-z0-9]{1,200}`;
  * the connector's Lambda function is invoked with the discovery's id in its payload (`deviceDiscoveryId`), and the function reports devices back through SendConnectorEvent(Operation=DEVICE_DISCOVERY, Devices=[...]);
  * GetDeviceDiscovery then LEAVES `RUNNING` and reports `Status=SUCCEEDED`, `DiscoveryType=CLOUD` and the `AccountAssociationId` it was started for;
  * ListDiscoveredDevices under that discovery id lists exactly the devices the connector reported, each carrying ConnectorDeviceId/ConnectorDeviceName from the event, DeviceTypes derived from the CapabilityReport (`On/Off Light` for an on/off-light capability), Brand and Model lifted out of DeviceMetadata, `Modification=DISCOVERED`, and `AuthenticationMaterial` of the fixed form `CLOUD:<discoveryId>:<connectorDeviceId>` (fixed text `CLOUD:`, the two variable parts taken from the discovery and the reported device).

Emulator: the replay ends in `Error: Check timed out after 60.0s` with no terminal discovery ever observed. The check's only unbounded waits are GetDeviceDiscovery polled until Status != 'RUNNING' and ListDiscoveredDevices polled until the list is non-empty, so the discovery stayed RUNNING with an empty device list for the whole budget. Every control-plane call ahead of it returned — CreateCloudConnector (EndpointType=LAMBDA over the function ARN), CreateConnectorDestination with a SecretsManager GeneralAuthorization, CreateAccountAssociation (which reported AssociationState=ASSOCIATION_SUCCEEDED), and StartDeviceDiscovery itself. Hypothesis: the emulator accepts StartDeviceDiscovery but never drives the connector endpoint, so the connector function is never invoked, no SendConnectorEvent ever arrives, and the discovery has no path out of RUNNING.

Why: a client that starts a cloud discovery and waits for it — which is the only supported way to use the API — waits forever. No managed thing is ever created under the connector destination, so the whole CLOUD onboarding path is unusable, and a caller cannot distinguish 'no devices found' from 'discovery never ran'.

Fix: the StartDeviceDiscovery handler and the device-discovery state machine in the iot-managed-integrations service — invoking the cloud connector's LAMBDA endpoint with the discovery id, accepting the connector's SendConnectorEvent report, moving the discovery to SUCCEEDED, and populating ListDiscoveredDevices (including DeviceTypes from the CapabilityReport, Brand/Model from DeviceMetadata, Modification=DISCOVERED and the `CLOUD:<discoveryId>:<deviceId>` AuthenticationMaterial).

Traces: iot-managed-integrations__lambda.cloud-discovery-devices-reported-by-connector-function.

## Evidence
Expected: after StartDeviceDiscovery(DiscoveryType='CLOUD', AccountAssociationId=<id>), GetDeviceDiscovery leaves RUNNING and reports Status='SUCCEEDED'/DiscoveryType='CLOUD'/the same AccountAssociationId, and ListDiscoveredDevices returns the one device the connector reported with ConnectorDeviceId/ConnectorDeviceName as sent, DeviceTypes=['On/Off Light'], Brand='Lumen Works', Model='Desk Lamp 2', Modification='DISCOVERED' and AuthenticationMaterial='CLOUD:<discoveryId>:<connectorDeviceId>'.
Actual: `Error: Check timed out after 60.0s`. No terminal GetDeviceDiscovery status and no ListDiscoveredDevices item was ever produced; the discovery remained RUNNING with an empty device list. Preceding calls succeeded, including CreateAccountAssociation reporting AssociationState='ASSOCIATION_SUCCEEDED'.

## Steps to Reproduce
In eu-west-1: 1. Create an IAM role trusted by lambda.amazonaws.com whose only permission is iotmanagedintegrations:SendConnectorEvent. 2. Create a python3.13 Lambda connector function that, on a DEVICE_DISCOVERY request, calls SendConnectorEvent(Operation='DEVICE_DISCOVERY', Devices=[{ConnectorDeviceId, ConnectorDeviceName, CapabilityReport (an on/off light), DeviceMetadata{Brand,Model}}]) and returns responseCode 200; AddPermission for principal iotmanagedintegrations.amazonaws.com. 3. CreateCloudConnector(EndpointType='LAMBDA', EndpointConfig={'lambda':{'arn': <fnArn>}}). 4. CreateSecret with an apiKey and CreateConnectorDestination(CloudConnectorId=..., AuthConfig.GeneralAuthorization[SecretsManager]). 5. CreateAccountAssociation(ConnectorDestinationId=...). 6. StartDeviceDiscovery(DiscoveryType='CLOUD', AccountAssociationId=...). 7. Poll GetDeviceDiscovery(Identifier=<id>): AWS leaves RUNNING and reports SUCCEEDED; the emulator stays RUNNING indefinitely. 8. ListDiscoveredDevices(Identifier=<id>): AWS lists the reported device, the emulator lists none.
