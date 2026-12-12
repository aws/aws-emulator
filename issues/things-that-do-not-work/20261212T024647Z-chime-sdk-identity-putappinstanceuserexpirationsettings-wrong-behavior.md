Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkidentity#ChimeIdentityService
Issue-Commit: f7c77341f9aac9bd0a6e42aa7944fa4477b38463

# ExpirationSettings are stored and reported but no AppInstanceUser is ever deleted — nothing in the crate reads them for expiry

_Filed: 2026-12-12T02:46:47Z_
_Operation: PutAppInstanceUserExpirationSettings | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f7c77341f9aac9bd0a6e42aa7944fa4477b38463`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The model says this operation sets the number of days after which the AppInstanceUser is *automatically deleted*, and that a background process collects expired users. The emulator treats `ExpirationSettings` as inert payload: `PutAppInstanceUserExpirationSettings` writes them onto the record, `CreateAppInstanceUser` stores the ones the create carried, `DescribeAppInstanceUser` echoes them back — and no other code in the crate ever looks at the field. There is no path, eager or lazy, that compares a user's `created_timestamp + ExpirationDays` against the clock, so a user created with `ExpirationDays: 1, ExpirationCriterion: CREATED_TIMESTAMP` stays describable and listable forever: `DescribeAppInstanceUser` keeps answering 200, `ListAppInstanceUsers` keeps paging it, and the ARN keeps occupying its id under the parent (and its slot in `MAX_APP_INSTANCE_USERS`). The modelled criterion has exactly one value (`CREATED_TIMESTAMP`, `shared_types.rs:161`), and the record already carries `created_timestamp` (`state.rs:179`), so the due instant is fully determined by state the store already holds — the deletion that is owed is simply never materialised anywhere.

## Evidence

Smithy, `smithy_query(query="doc",shape="PutAppInstanceUserExpirationSettings")`: "Sets the number of days before the AppInstanceUser is automatically deleted." and "A background process deletes expired AppInstanceUsers within 6 hours of expiration. Actual deletion times may vary."; `smithy_query(query="doc",shape="ExpirationSettings",member="ExpirationDays")`: "The period in days after which an AppInstanceUser will be automatically deleted."

Handler, services/service-com-amazonaws-chimesdkidentity-chimeidentityservice/src/ops/put_app_instance_user_expiration_settings.rs:203-207:
```
// Nothing is deleted here. AWS expires a user through a background process that
// runs within 6 hours of the expiration instant, and a user whose expiration has
// passed but which has not been collected yet still reads as active and can have
// its settings replaced — which is exactly what this handler serves.
record.expiration_settings = input.expiration_settings;
```

And nothing else in the crate consults the field. `grep -n "expiration" src/` over the crate's source yields only these use sites: `state.rs:185` (`pub expiration_settings: Option<ExpirationSettings>` on `AppInstanceUserRecord`), `ops/create_app_instance_user.rs:206-220` (folded into the idempotency fingerprint) and `:263` (`expiration_settings: input.expiration_settings`), `ops/put_app_instance_user_expiration_settings.rs:207`/`:214` (the write above and the echo), and `ops/describe_app_instance_user.rs:191` (`expiration_settings: record.expiration_settings.clone()`). No comparison against `created_timestamp` and no call to `state.remove_user(..)` driven by the settings exists — `remove_user` is called only from `ops/delete_app_instance_user.rs:204` and the tag rollback at `ops/create_app_instance_user.rs:341`.

Test coverage: tests/all/user_expiration_settings.rs pins only that "a put of a user's expiration settings REPLACES whatever that user carried … and those settings are what every later read of the user reports" (lines 5-8) — no test states a reason for an expired user remaining.

## Steps to Reproduce

1. CreateAppInstance, then CreateAppInstanceUser under it.
2. PUT /app-instance-users/{AppInstanceUserArn}/expiration-settings with {"ExpirationSettings":{"ExpirationDays":1,"ExpirationCriterion":"CREATED_TIMESTAMP"}} — 200, settings echoed.
3. Let the user's created instant fall more than ExpirationDays in the past (or create the record with a back-dated `created_timestamp`).
4. GET /app-instance-users/{AppInstanceUserArn} — still 200 with the full user, and GET /app-instance-users?app-instance-arn=… still lists it, although the model says the user is automatically deleted after that period.
5. Confirm no code path can ever delete it: grep the crate for `expiration` (5 use sites, all store/echo) and for callers of `remove_user` (delete handler and the create rollback only).
