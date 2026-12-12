Issue-Severity: MEDIUM
Issue-Gap-Class: parameter-ignored
Issue-Commit: abdc760675d272545eb3ab5e19ff3e06319d0449

# A non-finite `D` command parameter is silently turned into JSON null in the persisted job document (and makes two different requests share one clientToken fingerprint)

_Filed: 2026-12-09T02:35:52Z_
_Operation: StartCommandExecution | Class: parameter-ignored_

> _Note: this issue was identified against the code base at commit `abdc760675d272545eb3ab5e19ff3e06319d0449`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StartCommandExecution` projects each `parameters` value into the job document it persists with `parameter_value_json`. For the `D` member — a Smithy `double` — it writes `serde_json::Value::from(d)`. `impl From<f64> for serde_json::Value` is `Number::from_f64(f).map_or(Value::Null, Value::Number)`, and `serde_json::Number::from_f64` answers `None` for any non-finite double, so `NaN`, `Infinity` and `-Infinity` are written as JSON `null`.

The framework's restJson1 reader explicitly ACCEPTS those three values for a `double` member (carried as strings, per the protocol), so they are input the model allows and they reach the handler as `Some(f64::NAN)` / `Some(f64::INFINITY)`. The start then answers 200 and persists a job document in which the parameter value the caller sent has been replaced by `null`. The device that later fetches that document through `StartNextPendingJobExecution` / `DescribeJobExecution` is handed `{"ratio": {"D": null}}` — the value is lost, with no refusal and no trace that anything was dropped. Nothing in the crate refuses the value either: `check_command_parameter_names` only checks the map's NAMES, and the handler's own comment says a pair's VALUE constraints are the framework's to report.

The SAME collapsed JSON is what `request_fingerprint` digests, so the loss also defeats the idempotency guard the `clientToken` member documents: two genuinely different requests, one carrying `{"D": "NaN"}` and one carrying `{"D": "Infinity"}`, produce byte-identical `parameters` JSON and therefore the identical fingerprint. Replaying one clientToken with the other request is answered 200 with the first execution's id — a replay — instead of the 409 `ConflictException` the member's own documentation requires for "the same token but different parameters". An error becomes a success.

The crate's own test states the rule this breaks: `job_execution_lifecycle.rs` asserts that `document["parameters"]` equals the request's `parameters` verbatim — but its only `D` row carries the finite `0.5`, so the non-finite case is uncovered.

## Evidence

1. The member is a double the model admits — smithy_query(query="shape", shape="CommandParameterValue"): `"D": {"target": "DoubleParameterValue", "type": "double", "doc": "<p>An attribute of type Double (Sixty-Four Bits).</p>"}`. No `@range`, so nothing is refused ahead of the handler.

2. The framework accepts the non-finite values for that member — vendor/smithy-schema-server/src/json.rs:934-943:
```
    fn read_double(&mut self, _schema: &Schema) -> Result<f64, SerdeError> {
        // awsJson carries the special float values (`NaN`, `Infinity`,
        // `-Infinity`) as strings. `aws-smithy-json` already implements that
        // rule (and rejects non-finite numeric literals), so delegate to it
        // rather than re-parsing the string here.
```

3. The handler collapses them to null — services/service-com-amazonaws-iotjobsdataplane-iotlaserthingjobmanagerexternalservice/src/ops/start_command_execution.rs:323-325:
```
    if let Some(d) = value.d {
        object.insert("D".to_string(), serde_json::Value::from(d));
    }
```
with `pub d: Option<f64>` at src/ops/types/start_command_execution_types.rs:31. `serde_json`'s `impl From<f64> for Value` is `Number::from_f64(f).map_or(Value::Null, Value::Number)`, and `Number::from_f64` returns `None` for a non-finite `f64` — so the stored value is `Value::Null`. Every sibling member (`S`, `B`, `I`, `L`, `BIN`, `UL`) round-trips; only `D` can vanish.

4. That JSON is what gets PERSISTED — start_command_execution.rs:492-493 and 600-605:
```
        let parameters = parameters_json(input.parameters.as_ref());
        let document = job_document(&input.command_arn, &parameters);
...
        let mut record = JobExecutionRecord::queued(
            execution_id.clone(),
            thing_name.clone(),
            Some(document),
            now,
        );
```

5. ...and it is what the idempotency fingerprint digests — start_command_execution.rs:370-381:
```
fn request_fingerprint(input: &StartCommandExecutionInput, parameters: &serde_json::Value) -> String {
    let canonical = serde_json::json!({
        "targetArn": input.target_arn,
        "commandArn": input.command_arn,
        "parameters": parameters,
        "executionTimeoutSeconds": input.execution_timeout_seconds,
    })
```
against the rule the member documents (smithy_query doc, `StartCommandExecutionRequest$clientToken`): "If you retry a request with the same token and the same parameters, the request will complete successfully. However, if you retry the request using the same token but different parameters, an HTTP 409 conflict occurs." The handler's replay branch (start_command_execution.rs:537-554) compares exactly `started.request_fingerprint == fingerprint`.

6. The rule the crate itself states, and the hole in its coverage — tests/all/job_execution_lifecycle.rs:299-303:
```
        assert_eq!(
            document["parameters"],
            parameters.unwrap_or_else(|| json!({})),
            "case {case:?}: the job document carries the request's parameters, got {document}"
        );
```
and its only `D` row, tests/all/job_execution_lifecycle.rs:205: `"ratio": {"D": 0.5},` — finite, so the non-finite case is untested. `grep -n 'NaN|Infinity' tests/` over this crate returns nothing.

## Steps to Reproduce

1. Build an emulator whose shared IoT command index holds `arn:aws:iot:us-east-1:111122223333:command/reboot`, exactly as tests/all/support.rs `Emulator::new` does.
2. POST /command-executions with body {"targetArn":"arn:aws:iot:us-east-1:111122223333:thing/laser-1","commandArn":"arn:aws:iot:us-east-1:111122223333:command/reboot","parameters":{"ratio":{"D":"NaN"}}} — answered 200 with an executionId.
3. PUT /things/laser-1/jobs/$next and parse `execution.jobDocument` as JSON. Expected (per tests/all/job_execution_lifecycle.rs:299-303, "the job document carries the request's parameters"): `parameters.ratio.D` carries the double the request sent. Actual: {"commandArn":"...command/reboot","parameters":{"ratio":{"D":null}}} — the value is gone and the device is handed null.
4. Now the idempotency consequence: POST /command-executions with "clientToken":"t1" and "parameters":{"ratio":{"D":"NaN"}} — 200, note the executionId.
5. POST /command-executions again with "clientToken":"t1" and the DIFFERENT parameters {"ratio":{"D":"Infinity"}}. Expected per the clientToken member's doc: 409 ConflictException ("the same token but different parameters"). Actual: 200 carrying the first call's executionId, because both requests fingerprint the same collapsed `{"D":null}`.
