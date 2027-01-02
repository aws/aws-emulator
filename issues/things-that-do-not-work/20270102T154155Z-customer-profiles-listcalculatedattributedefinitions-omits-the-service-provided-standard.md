Issue-Source: trace-sweep-divergence
Issue-Trace: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*]
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*].CalculatedAttributeName
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*].Description
Issue-Key: customer-profiles|ListCalculatedAttributeDefinitions|2xx->2xx|$.Items[*].DisplayName
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: 265c38a806ae4c1903c28a868390ac36f2e8efcd

# customer-profiles: ListCalculatedAttributeDefinitions omits the service-provided standard calculated attribute definitions after _most_frequent_channel

> _Note: this issue was identified against the code base at commit `265c38a806ae4c1903c28a868390ac36f2e8efcd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCalculatedAttributeDefinitions

## Description
Cause 1 of 1: the catalog of SERVICE-PROVIDED calculated attribute definitions that every Customer Profiles domain is created holding is truncated, so ListCalculatedAttributeDefinitions reports only a prefix of it.

AWS: Smithy: ListCalculatedAttributeDefinitions GET /domains/{DomainName}/calculated-attributes -> 200, output Items: CalculatedAttributeDefinitionsList (ListCalculatedAttributeDefinitionItem: CalculatedAttributeName, DisplayName, Description, CreatedAt, LastUpdatedAt, Status, Tags). The model does NOT enumerate the service's own predefined definitions, so for the catalog's membership this is recorded behavior only: the recording of a domain shows that, beside the definitions the caller created, the domain holds a set of service-provided definitions whose names begin with '_', each carrying the service's OWN DisplayName and Description, Status COMPLETED and Tags {} (present and empty). The recorded listing continues past '_most_frequent_channel' with at least: '_most_used_device_type' (DisplayName "Most used device type", Description "Returns the most used device type by the customer."), '_new_customer' ("New customer", "Returns true or false for new customer profiles created."), '_order_first_occurrence' ("First order created date", "Returns created date of the customer's first order."), '_order_last_occurrence' ("Last order created date", "Returns created date of the customer's last order."), '_orders_count' ("Count of orders", "Returns the count of orders for a customer."), '_orders_total_price_average' ("Orders average of total price", "Returns average of total price for all customer's orders.") and further entries beyond those. Each of those DisplayName/Description strings is FIXED text the service writes for that definition — none of it is derived from the request; only CreatedAt/LastUpdatedAt are per-environment values (the fixture does not assert them).

Emulator: the seeded catalog stops at '_most_frequent_channel'. The replayed 200 response carries 45 items: the 44 service-provided definitions the checkout seeds (which match the recording one-for-one at indices 0..43) and then immediately the caller's own definitions. At the position where the recording has '_most_used_device_type' / "Most used device type" / "Returns the most used device type by the customer." the emulator returns the caller-created definition 'sim2real-probe-lastname-count-eded95e4' with DisplayName 'Visits with a last name' and no Description, and every remaining service-provided entry ('_new_customer', '_order_first_occurrence', '_order_last_occurrence', '_orders_count', '_orders_total_price_average', ...) is absent from Items entirely. The HTTP status matches (200 expected, 200 actual); the divergence is wholly in the body. The crate's own module doc acknowledges the gap: "The observed listing is LONGER than this catalog, and the rest of it is deliberately not here." This fixture is exactly the further observation that doc says extends the table.

Why: a client that discovers the predefined calculated attributes through this listing — to render them, to read one with GetCalculatedAttributeDefinition, or to reference one from a segment/profile query — sees a domain that is missing the order-, new-customer- and device-type-derived attributes AWS provisions. Worse, because those names are not held, a caller that tries to CreateCalculatedAttributeDefinition under one of them succeeds here where the real service refuses a name it already owns, so the emulator lets a client build on a name that can never work against AWS; and a GetCalculatedAttributeDefinition for '_orders_count' answers ResourceNotFoundException where AWS serves a definition.

Fix: the service-provided catalog in the customer-profiles state layer — the constant table the domain constructor seeds each new domain's calculated_attributes map from. The table needs the entries the recording establishes (name + the service's DisplayName + the service's Description, each as fixed text) appended in the same shape the existing rows use; ListCalculatedAttributeDefinitions' handler already projects whatever the map holds, so no handler or serializer change is required. is_standard_calculated_attribute / standard_calculated_attribute_names pick the additions up from the same table, which is what also restores the create-refusal and the Get path for those names.

Traces: customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds#task#5 (ListCalculatedAttributeDefinitions, 200 vs 200, body mismatch at $.Items[44] and missing $.Items[45..]).

No open issue covers this: the open customer-profiles issues concern BatchGetIntentForProfile, BatchPutProfileObject, the CloudFormation resource types and connectcases' profile check — none of them name ListCalculatedAttributeDefinitions or the standard calculated attribute catalog.

## Evidence
Fixture customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds, step task#5, operation ListCalculatedAttributeDefinitions.

Expected status 200; actual status 200. Body divergence reported by replay:
  $.Items[44].CalculatedAttributeName: value_mismatch (expected '_most_used_device_type', got 'sim2real-probe-lastname-count-eded95e4')
  $.Items[44].DisplayName: value_mismatch (expected 'Most used device type', got 'Visits with a last name')
  $.Items[44].Description: missing (expected 'Returns the most used device type by the customer.', got None)
  $.Items[45]: missing (expected {'CalculatedAttributeName': '_new_customer', 'Description': 'Returns true or false for new customer profiles created.', 'DisplayName': 'New customer', 'Status': 'COMPLETED', 'Tags': {}, CreatedAt/LastUpdatedAt not asserted})
  $.Items[46]: missing (expected '_order_first_occurrence', 'First order created date', "Returns created date of the customer's first order.")
  $.Items[47]: missing (expected '_order_last_occurrence', 'Last order created date', "Returns created date of the customer's last order.")
  $.Items[48]: missing (expected '_orders_count', 'Count of orders', 'Returns the count of orders for a customer.')
  $.Items[49]: missing (expected '_orders_total_price_average', 'Orders average of total price', "Returns average of total price for all customer's orders.")
  $.Items[50], $.Items[51], ...: missing

Indices 0..43 matched exactly, which pins the gap to the tail of the service-provided catalog rather than to ordering or to the item projection.

Source corroboration: services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/state/standard_calculated_attributes.rs — the seeded table's last row is ("_most_frequent_channel", "{CTR.Channel}", "MAX_OCCURRENCE") at line 1241, and the module doc at lines 32-38 states the observed listing is longer than the catalog. services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/state.rs:1424 seeds Domain::new's calculated_attributes from seeded_definitions(now). services/service-com-amazonaws-customerprofiles-customerprofiles-20200815/src/ops/list_calculated_attribute_definitions.rs:163-181 simply walks that map, so the handler is not at fault.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay fixture customer-profiles-calculated-attribute-definition-timestamps-as-epoch-seconds.
2. At step task#5 the fixture calls GET /domains/{DomainName}/calculated-attributes (ListCalculatedAttributeDefinitions) on a domain created earlier in the fixture.
3. Compare the returned Items against the recording: items 0..43 agree, then the emulator yields the caller-created definitions where the recording continues with the service-provided '_most_used_device_type', '_new_customer', '_order_first_occurrence', '_order_last_occurrence', '_orders_count', '_orders_total_price_average' and the entries after them.
4. Equivalently, minimally: CreateDomain, then immediately ListCalculatedAttributeDefinitions with MaxResults=100 on the fresh domain and observe that the service-provided catalog ends at '_most_frequent_channel'. Calling GetCalculatedAttributeDefinition with CalculatedAttributeName='_orders_count' on that domain returns ResourceNotFoundException instead of the definition.
