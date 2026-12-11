Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 0f652194a79ad99bab27dca895672325eed550b8

# The attribute-key refusal echoes a key out of the model's @sensitive Attributes map, where the boundary walk redacts the very same map's values

_Filed: 2026-12-10T02:52:14Z_
_Operation: PutOutboundRequestBatch | Class: error-response_

> _Note: this issue was identified against the code base at commit `0f652194a79ad99bab27dca895672325eed550b8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`PutOutboundRequestBatch` is refused for an attribute key outside `AttributeName`'s bounds by `crate::state::attribute_keys_violation`, which goes through `crate::state::map_keys_violation`. That helper hand-builds the `::smithy_server_runtime::Violation` it reports with `value: Some(echoed)` and `sensitive: false` — unconditionally, for every map key shape it is given.

The map it is given here is `Attributes`, which the model marks `@sensitive`, as do all four members that carry it (`TelephonyChannelSubtypeParameters$attributes`, and `templateParameters` on the SMS, email and WhatsApp parameter shapes). The framework in this repo honours that trait by hiding the value: `redact_since` clears `violation.value` and sets `violation.sensitive = true` for any leaf under a `@sensitive` member or a map that holds sensitive values, and `Violation::message` then renders `"Value at '<path>' failed to satisfy constraint: ..."` instead of quoting the value.

So the two halves of ONE helper disagree about the same `@sensitive` structure. `channel_subtype_parameters_violation` judges the structure behind the channel in force with `structure_refusal` (the framework's own `validate`), so a violation of `destinationPhoneNumber` — `@sensitive` — or of an over-long `AttributeValue` inside the same `attributes` map comes back redacted; the attribute KEY it judges itself in the next `.or_else(..)` comes back quoted verbatim in both the clause's path and its value. That contradicts the helper's own stated contract that a handler refusal and a boundary refusal "read identically", and it is the one place in this crate where caller-supplied text the model marks `@sensitive` is echoed into a response body.

The crate's validation seam enumerates exactly which clauses withhold their value — enum sets, framework-elided values, and the Connect instance id — and sensitivity is not among them, so nothing downstream puts the value back.

## Evidence

The model marks the map and its carriers `@sensitive` — `smithy_query(query="shape", shape="Attributes")`:

    "Attributes": {"type": "map", "sensitive": true,
      "key": {"target": "AttributeName", "length": {"min": 0, "max": 32767}, "pattern": "^[a-zA-Z0-9\\-_]+$"},
      "value": {"target": "AttributeValue", "length": {"min": 0, "max": 32767}, ...}}

and `smithy_query(query="shape", shape="TelephonyChannelSubtypeParameters")`:

    "attributes": {"target": "Attributes", "required": true, "sensitive": true, "type": "map"}
    "destinationPhoneNumber": {"target": "DestinationPhoneNumber", ..., "sensitive": true}

What the framework does with that trait — vendor/smithy-schema-server/src/constraints.rs:864-873:

    /// Hides the value of every violation recorded since `from` when the member is `@sensitive`.
    fn redact_since(&mut self, from: usize, sensitive: bool) {
        if !sensitive { return; }
        for violation in &mut self.violations[from..] {
            violation.value = None;
            violation.sensitive = true;
        }
    }

called on every leaf and every scalar collection value — vendor/smithy-schema-server/src/constraints.rs:849-861:

            if let Some(inner) = element_constraints(schema) {
                let from = self.violations.len();
                self.run_leaf_traits(inner, value, len, numeric, &path);
                self.redact_since(from, holds_sensitive_values(schema));
            }
            ...
        self.run_leaf_traits(traits, value, len, numeric, &path);
        self.redact_since(from, is_sensitive(traits));

and what that changes in the sentence — vendor/smithy-schema-server/src/constraints.rs:167-179:

    pub fn message(&self) -> String {
        let requirement = self.requirement();
        if self.sensitive {
            return format!(
                "Value at '{}' failed to satisfy constraint: {requirement}",
                self.path
            );
        }
        match &self.value {
            Some(shown) => format!(
                "Value '{shown}' at '{}' failed to satisfy constraint: {requirement}", ...

The crate's own side, which never sets that flag — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs:248-264:

            Some(::smithy_server_runtime::Violation {
                path: format!(
                    "{member}.{}",
                    ::aws_smithy_schema_server::constraints::path::entry(&echoed)
                ),
                kind,
                // `Violation::value` must arrive ALREADY elided: the message
                // interpolates it verbatim.
                value: Some(echoed),
                sensitive: false,
            })

under the claim it breaks — src/state.rs:225-228:

    /// order, how an offending key is named and how much of it is echoed. The sentence is
    /// built from the framework's own [`::smithy_server_runtime::Violation`] and rendered by
    /// [`crate::service::validation::stated`] — the one place that wording
    /// lives — so a handler refusal and a boundary refusal read identically.

and the two halves of the one helper, side by side — src/state.rs:913-933:

    /// As the union section above settles it, the leaves of the structure behind the channel
    /// in force are a backstop here and a map's KEY is the first line of defence, so the key
    /// shape of the `Attributes` map behind each channel is weighed beside them through
    /// [`attribute_keys_violation`] ...
    pub fn channel_subtype_parameters_violation(...) -> Option<String> {
        match parameters {
            ChannelSubtypeParameters::Telephony(telephony) => structure_refusal(
                &format!("{member}.telephony"),
                telephony,
                &TelephonyChannelSubtypeParameters::SCHEMA,
            )
            .or_else(|| {
                attribute_keys_violation(
                    &format!("{member}.telephony.attributes"),
                    telephony.attributes.keys().map(String::as_str),
                )
            }),

where `structure_refusal` is the framework walk that redacts — src/state.rs:703-712:

    fn structure_refusal(... ) -> Option<String> {
        union_member_refusal(
            member,
            ::aws_smithy_schema_server::constraints::validate(value, schema),
        )
    }

The call site: src/ops/put_outbound_request_batch.rs:184-196 passes every request's `channel_subtype_parameters` through `crate::state::channel_subtype_parameters_violation`.

Nothing downstream restores the redaction: src/service/validation.rs:238-247 collects the paths whose clause states no value from the violation KIND and from the framework's elision marker only —

    fn withholds_value_at(violations: &[Violation]) -> HashSet<&str> {
        violations.iter().filter(|violation| {
            matches!(violation.kind, ViolationKind::EnumValue(_))
                || elides_the_submitted_value(violation)
        })

Test coverage: tests/all/attribute_map_keys.rs:209-231 pins the echoed form (`"Value '{key}' at '{member}.{key}.member' failed to satisfy constraint: {requirement}"`) and states no reason about `@sensitive`; tests/all/attribute_map_keys.rs:538-548 and :596-614 pin the multi-offender ordering through the same `expected_message` helper.

## Steps to Reproduce

1. Create and start a campaign configured for TELEPHONY, as tests/all/attribute_map_keys.rs's `running_campaign` helper does.
2. `PUT /v2/campaigns/{id}/outbound-requests` with one request whose `channelSubtypeParameters.telephony.attributes` carries the key `"Customer Id"` (a space, which `AttributeName`'s `@pattern ^[a-zA-Z0-9\-_]+$` rejects) and a valid `destinationPhoneNumber`.
3. Read the 400 `ValidationException` body: the clause is `Value 'Customer Id' at 'outboundRequests.1.member.channelSubtypeParameters.telephony.attributes.Customer Id.member' failed to satisfy constraint: ...` — the caller's attribute key quoted twice, from a map the model marks `@sensitive`.
4. Now send a request whose `destinationPhoneNumber` is `"++not a number++"` (outside that member's `@pattern`) with a valid attributes map. The clause the framework's walk produces for that `@sensitive` member reads `Value at '...telephony.destinationPhoneNumber' failed to satisfy constraint: ...` — no value quoted.
5. Compare the two: the same `@sensitive` structure of the same request is refused two different ways, against src/state.rs:225-228's claim that a handler refusal and a boundary refusal read identically.
