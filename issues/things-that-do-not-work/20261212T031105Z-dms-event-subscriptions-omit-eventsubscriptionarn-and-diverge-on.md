Issue-Source: trace-sweep-divergence
Issue-Trace: event-subscription-certificate-and-account-reads
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: event-subscription-certificate-and-account-reads dms-event-subscription-takes-listed-task-categories
Issue-Shape-Id: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Key: dms|CreateEventSubscription|2xx->2xx|$.EventSubscription.EventSubscriptionArn
Issue-Key: dms|DescribeEventSubscriptions|2xx->2xx|$.EventSubscriptionsList[*].EventSubscriptionArn
Issue-Key: dms|ModifyEventSubscription|2xx->2xx|$.EventSubscription.EventSubscriptionArn
Issue-Key: dms|DeleteEventSubscription|2xx->2xx|$.EventSubscription.EventSubscriptionArn
Issue-Key: dms|CreateEventSubscription|4xx->4xx|$.message
Issue-Key: dms|CreateEventSubscription|4xx->4xx|$.__type
Issue-Key: dms|DescribeEventSubscriptions|2xx->4xx|$.EventSubscriptionsList
Issue-Key: dms|DescribeEventSubscriptions|2xx->4xx|$.EventSubscriptionsList[*].Status
Issue-Key: dms|DescribeEventSubscriptions|2xx->4xx|status
Issue-Key: dms|DeleteEventSubscription|2xx->4xx|$.EventSubscription
Issue-Key: dms|DeleteEventSubscription|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Trace-Services: com.amazonaws.databasemigrationservice#AmazonDMSv20160101
Issue-Commit: f50f306eace7d82274e72e39d30c76b6724cc20b

# dms event subscriptions omit EventSubscriptionArn and diverge on refusals and lookup

> _Note: this issue was identified against the code base at commit `f50f306eace7d82274e72e39d30c76b6724cc20b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEventSubscription

## Description
The DMS event-subscription surface diverges from AWS in four ways: the subscription ARN is never serialized, two refusals use the wrong error class/wording, and a subscription created with replication-task categories cannot be read or deleted afterwards. Four causes.

Cause 1 of 4: every EventSubscription the service returns is missing EventSubscriptionArn.
  AWS: recorded behavior only — the on-disk Smithy EventSubscription structure declares only CustomerAwsId, CustSubscriptionId, SnsTopicArn, Status, SubscriptionCreationTime, SourceType, SourceIdsList, EventCategoriesList, Enabled, i.e. the model does NOT declare the member. The recorded AWS responses for CreateEventSubscription, DescribeEventSubscriptions, ModifyEventSubscription and DeleteEventSubscription all carry an additional EventSubscriptionArn on the EventSubscription, of the form arn:aws:dms:<region>:<account-id>:es:<SubscriptionName> (the region, account id and name come from the request/caller; only the shape of the ARN is the requirement).
  Emulator: all four operations answer 200 with the EventSubscription present but EventSubscriptionArn absent — the steps report "$.EventSubscription.EventSubscriptionArn: missing (expected 'arn:aws:dms:...:es:<name>', got None)" and "$.EventSubscriptionsList[0].EventSubscriptionArn: missing". The handler already mints the ARN internally (crate::state::EventSubscriptionRecord::arn(), used for the tag ResourceArn and the already-exists refusal), so the value exists and is simply not projected onto the wire.
  Why: a client that stores or tags an event subscription by ARN, or hands the ARN to another service, gets null and fails or writes a broken reference; IaC that reads the ARN out of the create response cannot reconcile the resource.
  Fix: the EventSubscription response projection — state::EventSubscriptionRecord::to_shape plus the output shape/serializer for the four event-subscription operations, which must emit the subscription's es ARN.
  Traces: event-subscription-certificate-and-account-reads#task#2 (CreateEventSubscription), #task#3 and #task#5 (DescribeEventSubscriptions), #task#4 (ModifyEventSubscription), #task#9 (DeleteEventSubscription).

Cause 2 of 4: a category that the requested source type does not publish is refused with the wrong error class and wording.
  AWS: Smithy: CreateEventSubscription models ResourceNotFoundFault (HTTP 400) and does NOT model InvalidParameterValueException; EventCategories is "a list of event categories for a source type that you want to subscribe to". The recorded AWS refusal is HTTP 400, __type 'ResourceNotFoundFault', message "Category : <category> not found for source type <sourceType>" — fixed text "Category : " and " not found for source type ", with the category and source type taken verbatim from the request.
  Emulator: HTTP 400 with __type 'InvalidParameterValueException' and message "Invalid event category: <category> for source type: <sourceType>" (crate::state::invalid_event_category_message, routed through the parameter-value channel in ops/create_event_subscription.rs).
  Why: a client switching on the error code sees an unmodeled InvalidParameterValueException instead of the modeled ResourceNotFoundFault, so its catch of ResourceNotFoundFault never fires and the SDK surfaces an unknown error type; message matching also fails.
  Fix: the CreateEventSubscription handler's category validation — raise the modeled ResourceNotFoundFault and emit AWS's sentence.
  Traces: dms-event-subscription-takes-listed-task-categories#task#5.

Cause 3 of 4: the duplicate-SubscriptionName refusal uses emulator wording instead of AWS's.
  AWS: Smithy: ResourceAlreadyExistsFault (HTTP 400, members message/resourceArn). The recorded AWS message is exactly "Subscription already exists" — all fixed text, no request- or state-derived parts.
  Emulator: the error class and status are right (400 / ResourceAlreadyExistsFault) but the message is "event subscription <name> already exists as <arn>" (crate::state::subscription_name_in_use_message), interpolating the name and ARN AWS does not mention.
  Why: a client that asserts on or logs the refusal text (idempotent create-if-absent loops commonly match the message) does not recognize the refusal.
  Fix: the CreateEventSubscription handler's already-exists refusal message in the service state's message helpers.
  Traces: event-subscription-certificate-and-account-reads#task#6.

Cause 4 of 4: a subscription created with replication-task event categories cannot subsequently be described or deleted.
  AWS: Smithy: DescribeEventSubscriptions (input SubscriptionName/Filters) returns 200 with EventSubscriptionsList containing the subscription, whose Status moves from creating to active on its own; DeleteEventSubscription (SubscriptionName required) returns 200 with the EventSubscription in status 'deleting'. Both model ResourceNotFoundFault only for a name that exists nowhere.
  Emulator: after the fixture creates the subscription for SourceType replication-task with a category drawn from the service's own published task categories, DescribeEventSubscriptions answers HTTP 400 where AWS answered 200 with the subscription (the step's poll for Status 'active' never sees a record), and the later DeleteEventSubscription likewise answers 400 instead of 200 with the record in 'deleting'. Hypothesis: the category catalog consulted by crate::state::category_outside_source_type does not publish the replication-task categories DMS announces, so the create is refused and no record is ever stored for the name — consistent with DescribeEventCategories being an unimplemented stub (open issue 20261209T104126Z-dms-describeeventcategories-stub.md), whose catalog is the same source of truth.
  Why: the whole event-notification workflow is unusable — a caller cannot confirm the subscription reached 'active', nor clean it up, and sees a 400 for a resource AWS reports as existing.
  Fix: the replication-task entries of the event-category catalog in crate::state (shared with DescribeEventCategories) and the CreateEventSubscription handler's category check, so a legitimate task category creates and stores the subscription that Describe/Delete then resolve by name.
  Traces: dms-event-subscription-takes-listed-task-categories#task#4 (DescribeEventSubscriptions), #task#9 (DeleteEventSubscription).

The open dms issues on validation wording (20261209T114514Z-dms-validation-refusal-messages-are-emulator-framed-rather.md) and schema-conversion error classes (20261209T114514Z-dms-schema-conversion-refusals-answer-validationexception-instead-of.md) do not cover any of these steps; the replay reports them as unowned.

## Evidence
Cause 1: event-subscription-certificate-and-account-reads#task#2 CreateEventSubscription — expected 200 with $.EventSubscription.EventSubscriptionArn = 'arn:aws:dms:us-west-2:000000000000:es:<subscription-name>', actual 200 with that member missing (None). Same defect at #task#3/#task#5 ($.EventSubscriptionsList[0].EventSubscriptionArn missing), #task#4 (ModifyEventSubscription) and #task#9 (DeleteEventSubscription).
Cause 2: dms-event-subscription-takes-listed-task-categories#task#5 CreateEventSubscription — expected 400 __type 'ResourceNotFoundFault', message 'Category : low storage not found for source type replication-task'; actual 400 __type 'InvalidParameterValueException', message 'Invalid event category: low storage for source type: replication-task'.
Cause 3: event-subscription-certificate-and-account-reads#task#6 CreateEventSubscription — expected 400 message 'Subscription already exists'; actual 400 message 'event subscription <name> already exists as arn:aws:dms:us-west-2:000000000000:es:<name>'.
Cause 4: dms-event-subscription-takes-listed-task-categories#task#4 DescribeEventSubscriptions — expected 200 with EventSubscriptionsList holding the replication-task subscription (Status polled to 'active'), actual 400 with no body member ('$.EventSubscriptionsList: missing ... got None'). dms-event-subscription-takes-listed-task-categories#task#9 DeleteEventSubscription — expected 200 with $.EventSubscription in Status 'deleting', actual 400 with the member missing.

## Steps to Reproduce
1. Boot the emulator and replay fixture event-subscription-certificate-and-account-reads: CreateEventSubscription (task#2), DescribeEventSubscriptions (task#3, task#5), ModifyEventSubscription (task#4), DeleteEventSubscription (task#9) — each 200 response's EventSubscription lacks EventSubscriptionArn.
2. In the same fixture, re-create a subscription whose SubscriptionName is already taken (task#6) — 400 ResourceAlreadyExistsFault but with the emulator's own sentence instead of 'Subscription already exists'.
3. Replay fixture dms-event-subscription-takes-listed-task-categories: CreateEventSubscription for SourceType replication-task with a category the service publishes, then DescribeEventSubscriptions (task#4) and DeleteEventSubscription (task#9) — both answer 400 instead of 200 with the subscription.
4. In the same fixture, CreateEventSubscription with EventCategories ['low storage'] for SourceType replication-task (task#5) — 400 InvalidParameterValueException / 'Invalid event category: ...' instead of 400 ResourceNotFoundFault / 'Category : low storage not found for source type replication-task'.
