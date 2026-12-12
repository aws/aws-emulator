Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Commit: 2915410a129dfd1002f081e324df4f47a78422d4

# Padded DestinationPhoneNumber drops isoCountryCode from every published voice event

_Filed: 2026-12-09T05:14:15Z_
_Operation: SendVoiceMessage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `2915410a129dfd1002f081e324df4f47a78422d4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`SendVoiceMessage` admits a `DestinationPhoneNumber` whose content is surrounded by whitespace (the `NonEmptyString` form only trims to detect blankness) and records it EXACTLY as sent, padding included. The event records the accepted call publishes then read the country off that raw stored value, and `service_common::e164_numbering_plan::iso_country_code` rejects any value carrying anything but digits past an optional `+` — so the padded number resolves to no country and `isoCountryCode` is left out of all four published records, even though the number's digits plainly name one.

That breaks the rule the crate's own helper states one line above itself: `crate::state::voice_events::iso_country_code` documents its `None` answer as "when its digits name no country at all", while here the digits DO name a country and the answer is still `None`. The same send without the padding publishes `isoCountryCode` (pinned for `+14255550182` -> `US`), so two sends naming the same E.164 number disagree about the country of the call purely over padding the handler deliberately keeps.

## Evidence

The helper's own promise, src/state/voice_events.rs:153-164:
```
/// The ISO 3166-1 alpha-2 code of the country `phone_number` belongs to, or `None` when its
/// digits name no country at all ([`iso_country_code`]).
...
/// A call event reports the country of the number the call was placed TO, which is the country
/// whose numbering plan that number is in.
pub fn iso_country_code(phone_number: &str) -> Option<&'static str> {
    ::service_common::e164_numbering_plan::iso_country_code(phone_number)
}
```
What that delegate actually admits, services/common/src/e164_numbering_plan.rs:49-55:
```
/// national number and is not read. A value carrying anything but digits past an optional `+`
/// names no country.
pub fn iso_country_code(phone_number: &str) -> Option<&'static str> {
    let digits = phone_number.strip_prefix('+').unwrap_or(phone_number);
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
```
The raw stored value is what is handed to it, src/state/voice_events.rs:175-179:
```
    let destination = message
        .destination_phone_number
        .clone()
        .unwrap_or_default();
    let iso_country_code = iso_country_code(&destination);
```
And the handler keeps the padding on purpose, src/ops/send_voice_message.rs:192-196:
```
        // is optional, so binding nothing is served ... Each value
        // is recorded EXACTLY as sent — trimming is only how blankness is detected.
        let destination = input
            .destination_phone_number
            .filter(|number| super::types::member_form::is_non_empty_string(number));
```
with a padded number admitted by that form, pinned in src/ops/types/member_form.rs:126-127:
```
            ("content", "+12065550100", true),
            ("content with padding", "  +12065550100  ", true),
```
Test coverage: the un-padded rows are pinned in tests/all/voice_event_publication.rs:257-288 (`destination: "+14255550182"` -> `iso_country_code: Some("US")`, `"46790645100"` -> `Some("SE")`) by `a_record_reports_the_send_it_is_about` (tests/all/voice_event_publication.rs:293); no row of `RECORD_ROWS` carries padding, so the padded case is unpinned. Acceptance of a padded number is pinned for the origination member in tests/all/send_voice_message_member_forms.rs:329-335.

## Steps to Reproduce

1. Entitle the account (`legacy_surface_entitled = true`), CreateConfigurationSet("demo-set") and CreateConfigurationSetEventDestination("demo-set", "dest1", {Enabled: true, MatchingEventTypes: ["INITIATED_CALL","RINGING","ANSWERED","COMPLETED_CALL"], SnsDestination/CloudWatchLogsDestination: ...}).
2. SendVoiceMessage(ConfigurationSetName="demo-set", DestinationPhoneNumber="+14255550182", Content={PlainTextMessage:{Text:"hi"}}) and read the published records: each carries "isoCountryCode":"US".
3. SendVoiceMessage again with DestinationPhoneNumber="  +14255550182  " (accepted, HTTP 200, recorded as sent).
4. Read the records published for the second send: `isoCountryCode` is absent from all four, although the number's digits name US — contradicting `voice_events::iso_country_code`'s documented `None` condition ("when its digits name no country at all").
