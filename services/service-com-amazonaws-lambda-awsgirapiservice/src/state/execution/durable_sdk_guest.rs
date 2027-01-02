// SPDX-License-Identifier: CC0-1.0

//! The DURABLE-EXECUTION programming model a Python handler is written against: the
//! `aws_durable_execution_sdk_python` module this runtime supplies, in Python.
//!
//! AWS Lambda's managed `python3.x` runtimes ship the durable-execution SDK on a function's
//! import path, the way they ship the AWS SDK ([`super::aws_sdk_guest`]), so a handler
//! written against the durable programming model — decorated `@durable_execution`, waiting
//! with `context.wait(Duration.from_seconds(…))`, running a unit of work through
//! `context.step(…)` — imports it without shipping a dependency of its own. This module is
//! that import path's contents here.
//!
//! What it does:
//!
//! * `@durable_execution` is what makes a handler a durable function's entry point: Lambda
//!   calls `handler(event, context)`, and the decorator hands the handler the DURABLE
//!   context — the invocation's own context plus the durable operations below — so the
//!   handler's `context.wait(…)` and `context.step(…)` resolve. Every other member a
//!   handler reads off its context (`aws_request_id`, `get_remaining_time_in_millis()`, the
//!   function's name and version) is the invocation's own, read straight through, and the
//!   invocation context ITSELF is reached as `context.lambda_context` — the name the durable
//!   programming model gives the object the durable context wraps, so a handler can hand the
//!   whole context object on rather than one member of it at a time.
//! * `context.wait(duration)` waits for the span the handler asked for, so the execution is
//!   still `RUNNING` for that long and the handler continues afterwards. The duration is the
//!   handler's own parameter — nothing here shortens, lengthens or skips it — and like every
//!   other way a handler spends time it is spent inside the invocation: the wait is the
//!   standard library's own sleep, which this runtime hands the guest already clamped to what
//!   the run has left ([`super::python`]), so a wait the function's own `Timeout` cuts off
//!   ends the run as any other unfinished handler's does. A wait is CHECKPOINTED like every
//!   other operation of the model: the wait that BEGAN before the span is waited and the one
//!   that ELAPSED after it, and the one that was CANCELLED for a wait something cut off, each
//!   through the one host function that records a checkpoint
//!   ([`super::super::durable_steps`]), so the execution's history carries the wait where the
//!   handler took it.
//! * `context.step(work, …)` RUNS one STEP of the execution and answers what its work
//!   returned. `@durable_step` marks a callable as one such unit, and CALLING the marked
//!   callable NAMES that step rather than running it — `context.step(charge(order))` is how a
//!   handler runs the step it just named — while a handler that hands the callable itself to
//!   `context.step(charge, order)` names the same step inline. The work is called with
//!   the durable CONTEXT first and then the arguments the step was given, so a step can run
//!   operations of the model itself. A step is driven by its
//!   RETRY STRATEGY: the work is attempted again for as long as the strategy the step was
//!   configured with allows (`StepConfig`, `RetryStrategyConfig`), and once those attempts are
//!   spent the execution FAILS with `CallableRuntimeError` carrying the message the work's own
//!   exception carried. Every attempt is CHECKPOINTED on the execution the run belongs to —
//!   the step that was scheduled, each attempt that returned and each attempt that raised,
//!   with the attempt number the model's `RetryDetails$CurrentAttempt` reports — through the
//!   one host function that records one ([`super::super::durable_steps`]), which is how the
//!   execution's history comes to carry what the handler really did. A step that has already
//!   SUCCEEDED is never run a second time: a checkpointed step is complete, which is the
//!   at-most-once guarantee the programming model gives a unit of work.
//! * `context.invoke(function, payload)` invokes ANOTHER function as one CHAINED INVOCATION of
//!   this execution and answers what that function returned. The invocation is the same
//!   `Invoke` call a client makes, dispatched through the one seam a run reaches another service
//!   by ([`super::aws_api`]), so the invoked function RUNS, is handed the caller's payload,
//!   writes its own log and answers its own result — and an invocation the service refuses is
//!   refused exactly as a client's is. Like every other operation of the model it is
//!   CHECKPOINTED: the chained invocation that began, carrying the function it invokes and the
//!   input it carries, and then the one that answered or the one that failed, through the one
//!   host function that records a checkpoint ([`super::super::durable_steps`]), so the
//!   execution's history carries the chain the handler really took. A chained invocation that
//!   did not answer raises `CallableRuntimeError` carrying the error the service or the invoked
//!   function reported, so an uncaught one fails the execution with that error. An invocation of
//!   a DURABLE function is an execution of its own, so what it came to is that CHILD's own to
//!   report: a child its `ExecutionTimeout` ended, and one a caller stopped, did not answer the
//!   operation at all, and the operation records the event the model has for that outcome
//!   carrying the error the child holds.
//! * `Duration` is the span type the model's own operations take, with the constructors a
//!   handler writes (`from_millis`, `from_seconds`, `from_minutes`, `from_hours`,
//!   `from_days`) and the readings it gives back.
//! * A PAUSE of the execution holds the handler where it stands: "while an execution is
//!   paused, Lambda doesn't invoke your function", and an invocation already in progress runs
//!   "until the invocation reaches its next checkpoint, and then changes to `PAUSED`"
//!   (`PauseDurableExecution`) — so every operation of the model waits, before it is recorded,
//!   for the execution to be running again, and the resume is what lets the handler on. The
//!   waiting is the HOST's, taken inside the reading the run asks over, so it is the
//!   execution's wait rather than the invocation's.//! * `context.wait_for_callback(…)` waits for something OUTSIDE the execution to finish: the
//!   durable context MINTS a callback id, hands it to the callable the handler gave so the
//!   handler can send it wherever the external work is, and then waits for a client to signal
//!   that id through `SendDurableExecutionCallbackSuccess`, `…Failure` or `…Heartbeat`. The
//!   callback and the window it is open for are the HOST's
//!   ([`super::super::durable_callbacks`]), which is where the `CallbackStarted` history event
//!   carrying the id is appended; `WaitForCallbackConfig` is the configuration a handler names
//!   the timeouts in.
//! * `context.create_callback(…)` MINTS that same callback without waiting for it and answers
//!   the handle the handler carries the id out on (`Callback.callback_id`), so a handler may
//!   hand the id to the external work, take other operations of the execution, and wait for the
//!   callback afterwards — through the handle's own `result()` or by handing the handle to
//!   `context.wait_for_callback(…)`. One callback is minted once however it is waited for.
//! * `context.run_in_child_context(work, …)` runs `work` inside a CHILD CONTEXT of the
//!   execution: the context is one operation of the execution, checkpointed as the one that
//!   started and then the one that returned or raised — under the SUBTYPE this operation of the
//!   model is named by, which the history reports as `Event$SubType` — and every operation
//!   `work` takes through the child context it is handed is recorded as running INSIDE it
//!   (`OperationUpdate$ParentId`).

use super::package::PackageModule;

/// The modules this runtime puts on a Python handler's import path as the durable-execution
/// SDK it ships.
///
/// Resolved like the AWS SDK's ([`super::aws_sdk_guest::runtime_modules`]): after the
/// deployment package's own entries, so a package shipping its own copy wins.
#[must_use]
pub fn runtime_modules() -> Vec<PackageModule> {
    [
        (
            "aws_durable_execution_sdk_python/__init__.py",
            DURABLE_SDK_SOURCE,
        ),
        (
            "aws_durable_execution_sdk_python/config.py",
            DURABLE_SDK_CONFIG_SOURCE,
        ),
        (
            "aws_durable_execution_sdk_python/retries.py",
            DURABLE_SDK_RETRIES_SOURCE,
        ),
        (
            "aws_durable_execution_sdk_python/exceptions.py",
            DURABLE_SDK_EXCEPTIONS_SOURCE,
        ),
    ]
    .into_iter()
    .map(|(path, source)| PackageModule {
        path: path.to_string(),
        source: source.to_string(),
    })
    .collect()
}

/// `aws_durable_execution_sdk_python.config`: the CONFIGURATION a handler builds for the
/// model's operations — the span type their durations are named in, a step's own
/// configuration and the retry strategy it is driven by. The types themselves are the
/// package's own ([`DURABLE_SDK_SOURCE`]), so a handler that imports one from either place
/// imports the same class.
const DURABLE_SDK_CONFIG_SOURCE: &str =
    r#""""The configuration of the durable-execution programming model's operations."""

from aws_durable_execution_sdk_python import (
    CallbackConfig,
    Duration,
    InvokeConfig,
    RetryStrategyConfig,
    StepConfig,
    WaitForCallbackConfig,
)

__all__ = [
    "CallbackConfig",
    "Duration",
    "InvokeConfig",
    "RetryStrategyConfig",
    "StepConfig",
    "WaitForCallbackConfig",
]
"#;

/// `aws_durable_execution_sdk_python.exceptions`: the ERRORS the model's own operations raise,
/// which are the ones the package itself defines ([`DURABLE_SDK_SOURCE`]) — so a handler that
/// catches one caught from either place catches the same class.
const DURABLE_SDK_EXCEPTIONS_SOURCE: &str =
    r#""""The errors the operations of the durable-execution programming model raise."""

from aws_durable_execution_sdk_python import (
    CallableRuntimeError,
    CallbackError,
    CallbackFailureError,
    CallbackTimeoutError,
)

__all__ = [
    "CallableRuntimeError",
    "CallbackError",
    "CallbackFailureError",
    "CallbackTimeoutError",
]
"#;

/// `aws_durable_execution_sdk_python.retries`: the RETRY STRATEGY a step is driven by, which
/// is the one the package itself defines ([`DURABLE_SDK_SOURCE`]) — so a handler that
/// imports it from either place imports the same class.
const DURABLE_SDK_RETRIES_SOURCE: &str =
    r#""""The retry strategies a step of a durable execution is driven by."""

from aws_durable_execution_sdk_python import (
    Duration,
    RetryStrategyConfig,
    create_retry_strategy,
)

__all__ = [
    "Duration",
    "RetryStrategyConfig",
    "create_retry_strategy",
]
"#;

/// `aws_durable_execution_sdk_python`: the names a durable handler imports.
const DURABLE_SDK_SOURCE: &str = r#""""The durable-execution programming model for Python handlers."""

import base64 as _base64
import json as _json
import time

_host = __import__("_lambda_host")

__all__ = [
    "CallableRuntimeError",
    "Callback",
    "CallbackConfig",
    "CallbackError",
    "CallbackFailureError",
    "CallbackTimeoutError",
    "Duration",
    "DurableContext",
    "InvokeConfig",
    "RetryStrategyConfig",
    "StepConfig",
    "WaitForCallbackConfig",
    "create_retry_strategy",
    "durable_execution",
    "durable_step",
]


class CallableRuntimeError(Exception):
    """What an operation of this model whose work did not answer fails the execution with.

    A STEP is attempted again for as long as its retry strategy allows; once those attempts
    are spent, the execution fails with this error carrying the message the work's own
    exception carried. A CHAINED INVOCATION that did not answer -- one the service refused, one
    whose invoked function failed -- raises it carrying the message that service or that
    function reported.
    """


class CallbackError(Exception):
    """What a CALLBACK of this execution that ended badly raises, whichever way it ended.

    One callback can end badly in more than one way -- a client FAILED it, the window it was
    open for closed, or the external system stopped sending heartbeats -- and each of them is
    delivered to the handler waiting on the callback's `result()`. They are the SAME class of
    thing to a handler that has a compensating path for "the outside world did not come
    through", so each raises a subclass of this one and `except CallbackError` catches every
    one of them.
    """


class CallbackTimeoutError(CallbackError):
    """What a WAIT FOR CALLBACK whose window closed raises.

    The callback was open for the timeout its configuration named, or for the span it was
    allowed to go without a heartbeat; once that window closed nothing can signal it any more,
    so the wait raises here carrying the service's name for the window that lapsed, and the
    execution fails with it unless the handler catches it.
    """


class CallbackFailureError(CallbackError):
    """What a WAIT FOR CALLBACK a client FAILED raises, carrying that client's own error."""


class Duration:
    """A span of time, as this model's own operations take one."""

    def __init__(self, seconds):
        self._seconds = float(seconds)

    @classmethod
    def from_millis(cls, millis):
        return cls(float(millis) / 1000.0)

    @classmethod
    def from_seconds(cls, seconds):
        return cls(seconds)

    @classmethod
    def from_minutes(cls, minutes):
        return cls(float(minutes) * 60.0)

    @classmethod
    def from_hours(cls, hours):
        return cls(float(hours) * 3600.0)

    @classmethod
    def from_days(cls, days):
        return cls(float(days) * 86400.0)

    def total_seconds(self):
        return self._seconds

    def total_millis(self):
        return int(self._seconds * 1000.0)

    def __eq__(self, other):
        if isinstance(other, Duration):
            return self._seconds == other._seconds
        return NotImplemented

    def __hash__(self):
        return hash(self._seconds)

    def __repr__(self):
        return "Duration(seconds=%r)" % (self._seconds,)


class RetryStrategyConfig:
    """How many attempts a step has, and how long this model waits between two of them.

    `max_attempts` counts every attempt of the step, the first one included, so a strategy
    of one attempt is a step that is not retried. The interval is the span before the
    attempt that follows a failed one, grown by `backoff_rate` per attempt already made and
    never past `max_interval`; a strategy that names no interval is attempted again at once.
    """

    def __init__(
        self,
        max_attempts=1,
        initial_interval=None,
        backoff_rate=1.0,
        max_interval=None,
        **options
    ):
        self.max_attempts = max_attempts
        self.initial_interval = initial_interval
        self.backoff_rate = backoff_rate
        self.max_interval = max_interval
        self.options = options

    def __repr__(self):
        return "RetryStrategyConfig(max_attempts=%r, initial_interval=%r)" % (
            self.max_attempts,
            self.initial_interval,
        )


class StepConfig:
    """The configuration one step runs under: its name, and its retry strategy."""

    def __init__(self, retry_strategy=None, name=None, **options):
        self.retry_strategy = retry_strategy
        self.name = name
        self.options = options

    def __repr__(self):
        return "StepConfig(name=%r, retry_strategy=%r)" % (self.name, self.retry_strategy)


class WaitForCallbackConfig:
    """The configuration one WAIT FOR CALLBACK runs under.

    `timeout` is how long the callback stays open: once it passes, nothing can signal the
    callback any more and the wait raises `CallbackTimeoutError`. `heartbeat_timeout` is how
    long the wait goes without a heartbeat before the callback closes the same way; a
    configuration that names none asks for no heartbeats at all.
    """

    def __init__(self, timeout=None, heartbeat_timeout=None, name=None, **options):
        self.timeout = timeout
        self.heartbeat_timeout = heartbeat_timeout
        self.name = name
        self.options = options

    def __repr__(self):
        return "WaitForCallbackConfig(timeout=%r, heartbeat_timeout=%r)" % (
            self.timeout,
            self.heartbeat_timeout,
        )


class CallbackConfig(WaitForCallbackConfig):
    """The configuration one WAIT FOR CALLBACK runs under, under the name the SDK's
    configuration module publishes it as.

    The same configuration `WaitForCallbackConfig` is -- the window the callback stays open
    for, the span it goes without a heartbeat before it closes the same way, and the name the
    operation carries -- so a handler that builds either one configures the same wait.
    """


class InvokeConfig:
    """The configuration one CHAINED INVOCATION runs under.

    `function_name` is the function to invoke and `payload` the event it is handed, either of
    which a handler may name here instead of in the call itself; `tenant_id`, `client_context`
    and `trace_id` are the tenant the invocation is made under, the data about the invoking
    function the invoked one is handed in its context object, and the trace header it carries
    (`ChainedInvokeOptions$TenantId`, `$ClientContext`, `$XAmznTraceId`), and `name` is the
    name the operation is recorded under.
    """

    def __init__(
        self,
        function_name=None,
        payload=None,
        tenant_id=None,
        trace_id=None,
        name=None,
        client_context=None,
        **options
    ):
        self.function_name = function_name
        self.payload = payload
        self.tenant_id = tenant_id
        self.trace_id = trace_id
        self.name = name
        self.client_context = client_context
        self.options = options

    def __repr__(self):
        return "InvokeConfig(function_name=%r, tenant_id=%r)" % (
            self.function_name,
            self.tenant_id,
        )


def _seconds_of(duration):
    """The span `duration` names, in seconds."""
    if isinstance(duration, Duration):
        return duration.total_seconds()
    if isinstance(duration, bool):
        raise TypeError("a duration is a Duration or a number of seconds, not a bool")
    if isinstance(duration, (int, float)):
        return float(duration)
    reading = getattr(duration, "total_seconds", None)
    if reading is not None:
        return float(reading())
    millis = getattr(duration, "total_millis", None)
    if millis is not None:
        return float(millis()) / 1000.0
    raise TypeError(
        "a duration is a Duration or a number of seconds, not %r" % (type(duration),)
    )


def _member(holder, *names):
    """The first of `names` that `holder` carries, as a mapping key or as an attribute."""
    if holder is None:
        return None
    for name in names:
        if isinstance(holder, dict):
            if name in holder:
                return holder[name]
            continue
        value = getattr(holder, name, None)
        if value is not None:
            return value
    return None


def create_retry_strategy(config=None, **options):
    """The retry strategy a step is driven by, as a handler names one.

    Named with the configuration itself (`create_retry_strategy(RetryStrategyConfig(...))`),
    with the members of one (`create_retry_strategy(max_attempts=2)`), or with both — a
    member named beside a configuration is the one in force. The answer is the strategy a
    step's own configuration carries (`StepConfig.retry_strategy`).
    """
    named = {}
    if isinstance(config, dict):
        named.update(config)
    elif config is not None:
        for member in ("max_attempts", "initial_interval", "backoff_rate", "max_interval"):
            value = _member(config, member)
            if value is not None:
                named[member] = value
    named.update(options)
    return RetryStrategyConfig(**named)


def _retry_strategy_of(config):
    """The retry strategy a step configured with `config` runs under.

    The strategy is the configuration's own (`StepConfig.retry_strategy`), and a caller that
    passed the strategy AS the step's configuration is read as having named one.
    """
    if config is None:
        return None
    strategy = _member(config, "retry_strategy", "retryStrategy")
    if strategy is not None:
        return strategy
    if _member(config, "max_attempts", "maxAttempts") is not None:
        return config
    return None


def _max_attempts_of(strategy):
    """How many attempts the step has in all: every attempt, the first one included."""
    try:
        attempts = int(_member(strategy, "max_attempts", "maxAttempts"))
    except (TypeError, ValueError):
        return 1
    return attempts if attempts >= 1 else 1


def _interval_after(strategy, attempt):
    """How long before the attempt that follows the one numbered `attempt`, in seconds."""
    initial = _member(strategy, "initial_interval", "initialInterval", "interval", "delay")
    if initial is None:
        return 0.0
    try:
        seconds = _seconds_of(initial)
    except TypeError:
        return 0.0
    try:
        rate = float(_member(strategy, "backoff_rate", "backoffRate") or 1.0)
    except (TypeError, ValueError):
        rate = 1.0
    if rate > 0.0 and attempt > 1:
        seconds = seconds * (rate ** (attempt - 1))
    ceiling = _member(strategy, "max_interval", "maxInterval")
    if ceiling is not None:
        try:
            seconds = min(seconds, _seconds_of(ceiling))
        except TypeError:
            pass
    return seconds if seconds > 0.0 else 0.0


def _jsonable(value):
    """One value as the JSON form it has, for a value JSON itself carries no form for.

    Bytes are base64 text, which is the form every other blob of this wire travels as, and a
    set is the sequence it is. Anything else is rendered by its own text form, so a result
    built out of values JSON has no form for still reaches the history as a document.
    """
    if isinstance(value, (bytes, bytearray)):
        return _base64.b64encode(bytes(value)).decode("ascii")
    if isinstance(value, (set, frozenset)):
        return list(value)
    return str(value)


# The members of the durable SDK's TYPED value — the node a composite checkpointed value is
# carried in — and the tag each TYPE a value has is named by: a MAP, whose value is the
# member-name-to-typed-value object, a SEQUENCE, whose value is the list of typed elements, and
# the scalars a leaf of either is. The tags of a map, of a whole number and of text are the ones
# a step checkpoint carries; every other type names itself the same way, by the letter its own
# type begins with.
_TYPED_TAG = "t"
_TYPED_VALUE = "v"
_TAG_MAP = "m"
_TAG_SEQUENCE = "l"
_TAG_INTEGER = "i"
_TAG_TEXT = "s"
_TAG_FRACTIONAL = "d"
_TAG_TRUTH = "b"
_TAG_NOTHING = "n"


def _typed_value(value):
    """One value as the durable SDK's TYPED value: a node naming the type the value has and
    carrying the value itself, with every value inside it typed the same way.

    A truth value is read before a whole number, because in this language that is the kind of
    thing it is, and a value JSON carries no form for is the text form it reaches a document as
    ([`_jsonable`]).
    """
    if value is None:
        return {_TYPED_TAG: _TAG_NOTHING, _TYPED_VALUE: None}
    if isinstance(value, bool):
        return {_TYPED_TAG: _TAG_TRUTH, _TYPED_VALUE: value}
    if isinstance(value, int):
        return {_TYPED_TAG: _TAG_INTEGER, _TYPED_VALUE: value}
    if isinstance(value, float):
        return {_TYPED_TAG: _TAG_FRACTIONAL, _TYPED_VALUE: value}
    if isinstance(value, str):
        return {_TYPED_TAG: _TAG_TEXT, _TYPED_VALUE: value}
    if isinstance(value, dict):
        members = {}
        for member, held in value.items():
            members[member if isinstance(member, str) else str(member)] = _typed_value(held)
        return {_TYPED_TAG: _TAG_MAP, _TYPED_VALUE: members}
    if isinstance(value, (list, tuple, set, frozenset)):
        return {
            _TYPED_TAG: _TAG_SEQUENCE,
            _TYPED_VALUE: [_typed_value(held) for held in value],
        }
    return _typed_value(_jsonable(value))


def _result_payload(value):
    """The JSON a STEP's result is checkpointed as, and no payload for one that cannot be
    rendered at all.

    A COMPOSITE result — a map or a sequence — is carried in the durable SDK's TYPED value, the
    node that names the type of the value and of every value inside it, so a client reading a
    step checkpoint recovers each member's own type rather than guessing it from the JSON the
    container flattened to. A SCALAR result is carried as the plain JSON it is, whose own form
    already states the type it has.
    """
    try:
        if isinstance(value, (dict, list, tuple, set, frozenset)):
            return _json.dumps(_typed_value(value), default=_jsonable)
        return _json.dumps(value, default=_jsonable)
    except BaseException:
        return None


def _value_of_payload(payload):
    """The value a checkpointed result CARRIES, read back: the inverse of
    [`_result_payload`].

    An invocation that CONTINUES an execution is handed the operations it has already taken, and
    an operation that has already succeeded is answered its own recorded result rather than run
    again — so the payload that result was checkpointed as is read back here, with a TYPED value
    decoded to the value it carries and every other payload read as the plain JSON it is. A
    payload that is no JSON at all is the text it is.
    """
    if payload is None:
        return None
    try:
        held = _json.loads(payload)
    except BaseException:
        return payload
    return _untyped_value(held)


def _untyped_value(held):
    """One node of a checkpointed result as the value it carries; see [`_typed_value`]."""
    if isinstance(held, dict) and set(held.keys()) == set((_TYPED_TAG, _TYPED_VALUE)):
        tag = held.get(_TYPED_TAG)
        value = held.get(_TYPED_VALUE)
        if tag == _TAG_MAP and isinstance(value, dict):
            return dict(
                (member, _untyped_value(inner)) for member, inner in value.items()
            )
        if tag == _TAG_SEQUENCE and isinstance(value, list):
            return [_untyped_value(inner) for inner in value]
        return value
    return held


# The `OperationStatus` values an operation of the execution has REACHED: one a replay answers
# from the record rather than taking again (`smithy_query(query="shape",
# shape="OperationStatus")`).
_OPERATION_SUCCEEDED = "SUCCEEDED"
_OPERATION_TERMINAL = (
    _OPERATION_SUCCEEDED,
    "FAILED",
    "TIMED_OUT",
    "CANCELLED",
    "STOPPED",
)


def _replayed_operations(event):
    """The operations this execution has ALREADY taken, keyed by their own id.

    A durable execution outlives the invocations that run it, so an invocation is handed the
    state it BEGINS FROM — `InitialExecutionState`, the same `Operations` every read of the
    execution's state reports — and every operation in it that has reached a terminal status is
    answered from that record rather than taken a second time. That is what makes a further
    invocation of a durable function a REPLAY of the execution rather than a second run of its
    work. A run handed no state at all replays nothing.
    """
    if not isinstance(event, dict):
        return {}
    held = event.get("InitialExecutionState")
    operations = held.get("Operations") if isinstance(held, dict) else None
    replayed = {}
    for operation in operations or []:
        if not isinstance(operation, dict):
            continue
        identifier = operation.get("Id")
        if isinstance(identifier, str):
            replayed[identifier] = operation
    return replayed


# What ONE chained invocation is: the same `Invoke` call a client makes, made through the one
# seam a run reaches another service by, and made SYNCHRONOUSLY because the answer is what the
# handler that took the invocation reads back.
_INVOKE_SERVICE = "lambda"
_INVOKE_OPERATION = "Invoke"
_INVOKE_TYPE = "RequestResponse"

# The member `Invoke` answers the handle of the durable execution an invocation started in
# (`InvocationResponse$DurableExecutionArn`), and the member the host answers that execution's
# own status under.
_DURABLE_EXECUTION_ARN = "DurableExecutionArn"
_STATUS = "status"

# The `ExecutionStatus` values a chained invocation reads its own outcome off
# (`smithy_query(query="shape", shape="ExecutionStatus")`): the three terminal ones in which
# the invoked execution did not answer, each of which fails the chained invocation in the
# caller.
_CHILD_DID_NOT_ANSWER = ("FAILED", "TIMED_OUT", "STOPPED")
_STOPPED = "STOPPED"

# The `OperationType` of a chained invocation and the `OperationAction`s taken on it, as the
# model names them (`OperationUpdate$Type`, `OperationUpdate$Action`).
_CHAINED_INVOKE = "CHAINED_INVOKE"

# The `OperationType` of a CHILD CONTEXT a handler runs operations inside; see
# `_CHAINED_INVOKE`.
_CONTEXT = "CONTEXT"

# The `OperationSubType` the model's `Event$SubType` reports for a child context: the
# operation of this programming model the handler called to open it, which is what tells a
# reader of a history WHICH operation an operation of a given `Type` was
# (`OperationUpdate$SubType`: "the subtype of the operation, providing additional
# categorization").
_RUN_IN_CHILD_CONTEXT = "RunInChildContext"


def _first_named(options, *names):
    """The first of `names` that `options` carries a value under."""
    for name in names:
        held = options.get(name)
        if held is not None:
            return held
    return None


def _invoke_payload_text(payload):
    """The event a chained invocation carries, as the JSON text `Invoke$Payload` takes.

    Text and bytes are the document the caller rendered itself, which is the form that member
    carries one in; any other value IS the document, so it is rendered here.
    """
    if payload is None:
        return None
    if isinstance(payload, (bytes, bytearray)):
        return bytes(payload).decode("utf-8", "replace")
    if isinstance(payload, str):
        return payload
    return _json.dumps(payload)


def _invoke_call(target, input_text, tenant_id, execution_name=None, client_context=None):
    """Invoke `target` and answer what the service said.

    The invocation is dispatched through the host's own call seam, so it is the very `Invoke`
    request a client makes: the invoked function RUNS, writes its own log and answers its own
    payload, and an invocation the service refuses is refused exactly as a client's is.

    `tenant_id` is the tenant the invocation is made under and `client_context` the data about
    the invoking function the invoked one is handed, each as the operation named it
    (`ChainedInvokeOptions$TenantId`, `$ClientContext`) and otherwise the run's own
    ([`DurableContext.invoke`]), so an invocation made for a tenant is one `Invoke` carries
    that tenant on.

    `execution_name` is the `DurableExecutionName` the child execution is to be registered
    under, which the HOST reserved for this operation ([`_chained_child`]): naming it is what
    lets the registration name the child on the operation's own start event. An invocation of a
    target that starts no durable execution names none.

    The REGION is the invocation's own: the seam replaces a value that is no Region name with
    it, so a chained invocation names none and reaches the endpoint this run was addressed at.
    """
    request = {"FunctionName": target, "InvocationType": _INVOKE_TYPE}
    if input_text is not None:
        request["Payload"] = _base64.b64encode(input_text.encode("utf-8")).decode("ascii")
    if tenant_id is not None:
        request["TenantId"] = str(tenant_id)
    if client_context is not None:
        request["ClientContext"] = str(client_context)
    if execution_name:
        request["DurableExecutionName"] = str(execution_name)
    answered = _host.aws(_INVOKE_SERVICE, _INVOKE_OPERATION, "", _json.dumps(request))
    try:
        answered = _json.loads(answered)
    except ValueError:
        return {"refused": "not_made", "detail": "the chained invocation was not answered"}
    return answered if isinstance(answered, dict) else {}


def _chained_child(identifier, function_name):
    """The `DurableExecutionName` the child of the chained invocation `identifier` is to be
    started under, as the SERVICE reserved it.

    A chained invocation of a durable function IS an execution of that function, and the model
    reports that execution's handle on the operation's own start event
    (`ChainedInvokeStartedDetails$DurableExecutionArn`) -- which is what lets a client reading
    this execution's history while the child still runs address that child. The handle exists
    only once the invocation registers the execution, so the name that registration will key it
    under is reserved here and the registration names the child itself. A target that starts no
    durable execution reserves nothing, and such an invocation names no name.
    """
    asked = {"id": identifier, "functionName": function_name}
    try:
        answered = _json.loads(_host.durable_chained_child(_json.dumps(asked)))
    except ValueError:
        return None
    if not isinstance(answered, dict):
        return None
    held = answered.get("durableExecutionName")
    return held if isinstance(held, str) and held else None


def _durable_invoked(execution_arn):
    """What the durable execution `execution_arn` has COME TO, as the SERVICE reports it.

    A chained invocation of a durable function IS that execution, so its outcome is the
    service's own: the host answers the status the store holds for it and the error it ended
    with, which is neither something this run observed nor something it has to be allowed to
    read for itself. A handle the service holds no execution under is answered with no status
    at all, and the invocation is then read off the answer it already carried.
    """
    try:
        answered = _json.loads(_host.durable_invoked(str(execution_arn)))
    except ValueError:
        return {}
    return answered if isinstance(answered, dict) else {}


def _answered_document(answered):
    """The output document a call answered, keyed by the operation's own output members."""
    text = answered.get("body") or ""
    try:
        document = _json.loads(text) if text else {}
    except ValueError:
        return {}
    return document if isinstance(document, dict) else {}


def _answered_text(answered, document, member):
    """The text one member of the answer carries, decoded from the base64 a blob travelled as.

    WHICH of the answer's members carry bytes is the called operation's own model's to say, and
    the host names them beside the answer, so a member it named is decoded and any other is
    read as the text it already is.
    """
    held = document.get(member)
    if not isinstance(held, str):
        return ""
    carried = list(answered.get("payloadBlobs") or []) + list(answered.get("streams") or [])
    if member not in carried:
        return held
    try:
        return _base64.b64decode(held).decode("utf-8", "replace")
    except (TypeError, ValueError):
        return ""


def _refused_sentence(document):
    """The message a refusal carried, under either spelling this wire uses for it."""
    for member in ("message", "Message", "errorMessage"):
        held = document.get(member)
        if isinstance(held, str):
            return held
    return ""


# The separator a shape id carries between its namespace and the shape's own name, which is
# what an error class arrives named by.
_SHAPE_ID_SEPARATOR = chr(35)


def _refused_class(answered, document):
    """The error class a refusal named, as the service answered it, and none for one that
    named none."""
    for named in (answered.get("errorType"), document.get("__type"), document.get("Code")):
        if not isinstance(named, str):
            continue
        shape = named.rpartition(_SHAPE_ID_SEPARATOR)[2].split(":")[0].strip()
        if shape:
            return shape
    return None


def _error_document(text):
    """The error document a FAILED invocation answered, as a runtime writes one."""
    try:
        document = _json.loads(text)
    except ValueError:
        return {}
    return document if isinstance(document, dict) else {}


def _invoked_result(text):
    """What the invoked function returned, as the handler reads it: the JSON it answered, the
    text itself for an answer that is not JSON, and nothing for one that answered nothing."""
    if not text:
        return None
    try:
        return _json.loads(text)
    except ValueError:
        return text


# The member an invocation of a DURABLE function answers its execution's handle in
# (`Invoke$DurableExecutionArn`); what that execution came to is read through the host seam
# beside it ([`_durable_invoked`]).


# How long this model waits between two readings of a callback it is waiting on, in seconds, when
# the HOST did not wait inside the reading itself.
#
# The window a callback is open for is the HOST's, and so is the instant it closes, so a reading
# only ever reports what already happened: this is how often the wait looks. Short against the
# shortest timeout a handler would configure, and long enough that a wait of minutes is a handful
# of readings a second rather than a spin. A wait taken here is spent against what the function's
# `Timeout` allows the handler, like every other sleep a handler takes, which is what brings a
# wait the host no longer suspends to an end.
_CALLBACK_POLL_SECONDS = 0.05

# The flag a code object carries when its callable collects its positional arguments (`*args`),
# as `inspect.CO_VARARGS` names it: such a callable declares no parameter by name for them, so
# what it takes is read off this flag rather than off the count of the names.
_CO_VARARGS = 0x04


def _whole_seconds(duration):
    """`duration` as the whole number of seconds a timeout is named in, and 0 for none.

    `CallbackOptions$TimeoutSeconds` and `HeartbeatTimeoutSeconds` are whole numbers of
    seconds, and 0 is what each of them means by "not specified": no timeout, and heartbeats
    disabled.
    """
    if duration is None:
        return 0
    try:
        seconds = _seconds_of(duration)
    except TypeError:
        return 0
    if seconds <= 0:
        return 0
    return int(seconds + 0.5)


def _callback_call(asked):
    """One call about a CALLBACK of this execution, with what the host refused raised.

    The REFUSAL of the call itself travels under its own member: a callback a client FAILED
    carries an error of its own, which is the waiting handler's answer rather than a refusal.
    """
    answered = _json.loads(_host.durable_callback(_json.dumps(asked)))
    refused = answered.get("refused")
    if refused:
        raise CallableRuntimeError(refused)
    return answered


def _hand_callback_to(work, context, callback_id):
    """Hand `callback_id` to the handler's own callable, which is what carries it outside.

    The minted id is the FIRST argument the callable is handed and this durable context the
    SECOND, so a callable written `notify(callback_id, ctx)` reads each of them where the
    programming model puts it. A callable that declares fewer parameters is handed as many
    LEADING arguments as it takes — the id alone, or neither — so a handler writes the callable
    the way it reads best and the id still reaches it; one written with `*args` takes them all.
    """
    if work is None:
        return None
    if not callable(work):
        raise TypeError(
            "a callback's work is a callable that is handed the callback id, not %r"
            % (type(work),)
        )
    target = getattr(work, "__wrapped__", work)
    code = getattr(target, "__code__", None)
    if code is None:
        call = getattr(target, "__call__", None)
        code = getattr(call, "__code__", None)
        if code is not None and hasattr(call, "__self__"):
            # A bound call carries its own object, which is not one of the arguments the
            # caller supplies.
            return _called_with(work, _takes(code, code.co_argcount - 1), context, callback_id)
    if code is None:
        return work(callback_id)
    takes = code.co_argcount
    if hasattr(target, "__self__"):
        takes -= 1
    return _called_with(work, _takes(code, takes), context, callback_id)


def _takes(code, declared):
    """How many of the arguments handed over `code` takes.

    A callable that collects its arguments (`*args`) takes every one of them, whatever it
    declares by name.
    """
    if (getattr(code, "co_flags", 0) or 0) & _CO_VARARGS:
        return 2
    return max(declared, 0)


def _called_with(work, takes, context, callback_id):
    """Call `work` with as many LEADING arguments as it takes: the minted callback id, and this
    durable context after it."""
    if takes == 0:
        return work()
    if takes == 1:
        return work(callback_id)
    return work(callback_id, context)


def _named_like(wrapper, target):
    """Carry `target`'s own name and documentation onto the wrapper around it."""
    for member in ("__name__", "__qualname__", "__doc__", "__module__"):
        try:
            setattr(wrapper, member, getattr(target, member))
        except AttributeError:
            pass
    wrapper.__wrapped__ = target
    return wrapper


class _DeferredStep:
    """One STEP of a durable execution: the work, the arguments it was named with, and its
    configuration.

    What a `@durable_step` callable answers when it is CALLED — naming a step is not running
    it. `DurableContext.step` is what runs it, under the retry strategy its configuration
    carries, so a step a handler named and never handed to the context never runs at all.

    A named step is not the step's RESULT either, and it refuses to stand in for one: using it
    as a value — as a truth, a sequence, a mapping or an attribute of its own — raises here,
    so a handler that forgot to run it fails loudly instead of carrying an answer its step
    never produced.
    """

    def __init__(self, work, args, kwargs, name=None, config=None):
        self.work = work
        self.args = args
        self.kwargs = kwargs
        self.name = name or getattr(work, "__name__", "step")
        self.config = config

    def __repr__(self):
        return "DurableStep(name=%r)" % (self.name,)

    def _unrun(self):
        return TypeError(
            "the step %r has been named but not run: hand it to context.step(...) to run it "
            "and answer its result" % (self.name,)
        )

    def __getattr__(self, name):
        raise AttributeError(
            "the step %r has been named but not run, so it carries no %r: hand it to "
            "context.step(...) to run it" % (self.__dict__.get("name"), name)
        )

    def __bool__(self):
        raise self._unrun()

    def __len__(self):
        raise self._unrun()

    def __iter__(self):
        raise self._unrun()

    def __getitem__(self, key):
        raise self._unrun()


class Callback:
    """One CALLBACK of this execution, as `DurableContext.create_callback` hands it back.

    The handler carries `callback_id` to whatever runs the external work, and then waits for
    that work to signal it: `result()` is the wait, answering what a client sent with
    `SendDurableExecutionCallbackSuccess`, raising `CallbackFailureError` for a client that
    failed it and `CallbackTimeoutError` for a window that closed with nothing signalled.
    """

    def __init__(self, context, callback_id):
        self._context = context
        self.callback_id = callback_id

    @property
    def id(self):
        """The id a client signals this callback by, under the shorter name too."""
        return self.callback_id

    def result(self, *args, **kwargs):
        """Wait for this callback and answer what was sent to it."""
        return self._context.wait_for_callback(self)

    # The same wait under the names a handler reads it best by: waiting FOR the callback and
    # waiting ON it are one operation, taken once however it is named.
    wait = result
    wait_for_result = result

    def __str__(self):
        return self.callback_id

    def __repr__(self):
        return "Callback(callback_id=%r)" % (self.callback_id,)


class DurableContext:
    """One invocation's context, with this model's durable operations on it.

    Every member this class does not define is the invocation context's own.

    A context built with a `parent` is a CHILD context — the one
    `DurableContext.run_in_child_context` runs its callable with — so every operation it takes
    is checkpointed as running inside that parent (`OperationUpdate$ParentId`). The operations
    of a child are numbered by the context the run began with (`root`), so one execution never
    names two operations alike.
    """

    def __init__(self, context, parent=None, root=None, replay=None):
        self._context = context
        self._parent = parent
        self._root = root if root is not None else self
        self._steps = 0
        self._waits = 0
        self._callbacks = 0
        self._invokes = 0
        self._contexts = 0
        # The operations this execution has ALREADY taken, which a further invocation of the
        # handler resumes past rather than taking again ([`_replayed_operations`]). A child
        # context replays from the same record as the context the run began with, because the
        # operations of a child are the execution's own.
        if root is not None:
            self._replay = root._replay
        else:
            self._replay = replay if replay is not None else {}

    def __getattr__(self, name):
        return getattr(self._context, name)

    def __repr__(self):
        return "DurableContext(%r)" % (self._context,)

    @property
    def context(self):
        """The invocation context this durable context was built from."""
        return self._context

    @property
    def lambda_context(self):
        """The INVOCATION context, under the name the durable programming model gives it.

        A durable handler is called with the durable context in place of the invocation's
        own, so the model names the one it wraps: `context.lambda_context` is how a handler
        reaches `aws_request_id`, `invoked_function_arn`,
        `get_remaining_time_in_millis()` and the rest of the context object as a whole,
        rather than one member at a time through the attributes this context passes
        through (`__getattr__`). A child context wraps the same invocation, so it answers
        the same object.
        """
        return self._context

    def _numbered(self, kind):
        """The id of the next operation of `kind` this EXECUTION takes.

        The count is the root context's, so an operation a child context takes is numbered
        beside the ones the handler itself took rather than starting again at one.
        """
        root = self._root
        held = getattr(root, "_" + kind, 0) + 1
        setattr(root, "_" + kind, held)
        return "%s-%d" % (kind[:-1] if kind.endswith("s") else kind, held)

    def _replayed(self, identifier):
        """What this execution ALREADY recorded for the operation `identifier`, where that
        operation has REACHED a status, and `None` for one still to be taken.

        The ids are the execution's own ([`_numbered`]), so a handler that takes the same path
        names the same operations: an invocation that continues the execution therefore finds
        each operation it reaches already recorded and is answered from the record, and the
        first one that is not recorded is where the execution carries on.
        """
        operation = self._replay.get(identifier)
        if not isinstance(operation, dict):
            return None
        if operation.get("Status") not in _OPERATION_TERMINAL:
            return None
        return operation

    def run_in_child_context(self, work, *args, **kwargs):
        """Run `work` inside a CHILD CONTEXT of this execution and answer what it returned.

        A child context is one OPERATION of the execution, so it is checkpointed as one: the
        context that STARTED, then the one that returned — or the one that RAISED, carrying
        the error it raised — and every operation `work` itself takes is recorded as running
        INSIDE it (`OperationUpdate$ParentId`: "the unique identifier of the parent operation,
        if this operation is running within a child context").

        `work` is called with the CHILD context first and then the arguments this call was
        given, the way a step's work is, so the operations it takes belong to the child. An
        exception it raises is re-raised here, after the context it failed is recorded.
        """
        name = kwargs.pop("name", None)
        config = kwargs.pop("config", None)
        if isinstance(work, _DeferredStep):
            # A `@durable_step` callable the handler CALLED names its work and arguments;
            # running it in a child context runs that work there.
            name = name or work.name
            args = tuple(work.args) + tuple(args)
            kwargs = dict(work.kwargs, **kwargs)
            work = work.work
        target = getattr(work, "__wrapped__", work)
        if not callable(target):
            raise TypeError(
                "a child context runs a callable, not %r" % (type(work),)
            )
        if name is None:
            name = _member(config, "name") or getattr(target, "__name__", None)
        identifier = self._numbered("contexts")
        child = DurableContext(self._context, parent=identifier, root=self._root)
        self._checkpoint(
            "START",
            identifier,
            name,
            1,
            operation=_CONTEXT,
            sub_type=_RUN_IN_CHILD_CONTEXT,
        )
        try:
            result = target(child, *args, **kwargs)
        except Exception as error:
            self._checkpoint(
                "FAIL",
                identifier,
                name,
                1,
                operation=_CONTEXT,
                sub_type=_RUN_IN_CHILD_CONTEXT,
                error={
                    "errorType": type(error).__name__,
                    "errorMessage": str(error),
                },
            )
            raise
        self._checkpoint(
            "SUCCEED",
            identifier,
            name,
            1,
            operation=_CONTEXT,
            sub_type=_RUN_IN_CHILD_CONTEXT,
            payload=_result_payload(result),
        )
        return result

    def create_callback(
        self, work=None, config=None, name=None, timeout=None, heartbeat_timeout=None, **options
    ):
        """MINT one callback of this execution and answer the handle a handler waits on.

        The durable context mints the id — "callback IDs are generated by the
        `DurableContext`" (`CallbackStartedDetails$CallbackId`) — the execution takes the
        `CallbackStarted` event carrying it and the timeouts the call was configured with, and
        the handle that comes back carries that id for the handler to send wherever the
        external work is. `work`, where the handler passed one, is called with the id as well,
        exactly as `wait_for_callback` calls it.

        Nothing is waited for here: the WAIT is `Callback.result()`, or this context's own
        `wait_for_callback(handle)`, so a handler may hand the id out and do other work of the
        execution before it waits.
        """
        # Minting a callback is one more operation of this execution, so it is taken only
        # while the execution is running, exactly as a checkpointed one is.
        self._wait_while_paused()
        held = config if config is not None else options.get("callback_config")
        if timeout is None:
            timeout = _member(held, "timeout", "timeout_seconds", "timeoutSeconds")
        if heartbeat_timeout is None:
            heartbeat_timeout = _member(
                held, "heartbeat_timeout", "heartbeat_timeout_seconds", "heartbeatTimeoutSeconds"
            )
        if name is None:
            name = _member(held, "name")
        identifier = self._numbered("callbacks")
        # A callback this execution has ALREADY minted is not minted a second time: the id a
        # client signals it by was handed to the external system by the invocation that minted
        # it, so a further invocation waits on THAT id ([`_replayed`] reads the operations
        # already taken, and a callback still waiting is one of them). What it came to is
        # answered by the wait itself, which reads the callback the service holds.
        recorded = self._replay.get(identifier)
        if isinstance(recorded, dict):
            details = recorded.get("CallbackDetails") or {}
            held_id = details.get("CallbackId")
            if isinstance(held_id, str) and held_id:
                return Callback(self, held_id)
        asked = {
            "action": "START",
            "id": identifier,
            "timeoutSeconds": _whole_seconds(timeout),
            "heartbeatTimeoutSeconds": _whole_seconds(heartbeat_timeout),
        }
        if name is not None:
            asked["name"] = str(name)
        if self._parent is not None:
            asked["parentId"] = str(self._parent)
        started = _callback_call(asked)
        callback = Callback(self, started["callbackId"])
        # The handler's own callable is what carries the id to the external system, so it is
        # called with the id the context minted — and with this context too, for a callable
        # that takes one.
        _hand_callback_to(work, self, callback.callback_id)
        return callback

    def _awaited_callback(self, callback_id):
        """Wait for the callback `callback_id` and answer what was sent to it.

        The window is the HOST's, and so is the instant it closes, so a reading only ever
        reports what already happened: this loop looks again until the callback is no longer
        waiting.

        What a client sent is answered VERBATIM: `Result` is a blob the service carries from
        the client to this wait unchanged, so the waiting handler is handed exactly the payload
        the client signalled with and reading it as a document — a JSON one or any other — is
        the handler's own to do. A callback signalled with nothing answers nothing.
        """
        while True:
            answered = _callback_call({"action": "POLL", "callbackId": callback_id})
            state = answered.get("state")
            if state == "SUCCEEDED":
                return answered.get("result")
            if state == "FAILED":
                error = answered.get("error") or {}
                raise CallbackFailureError(
                    error.get("errorMessage") or error.get("errorType") or ""
                )
            if state == "TIMED_OUT":
                error = answered.get("error") or {}
                # The window's own close carries the service's error TYPE for that class and no
                # sentence wording it, so the exception the waiting handler catches names the
                # class, exactly as a failed callback's does above.
                raise CallbackTimeoutError(
                    error.get("errorMessage") or error.get("errorType") or ""
                )
            # Still waiting: the window is the host's, and so is the instant it closes. The
            # wait between two readings is this EXECUTION's wait rather than the invocation's —
            # a durable execution suspends while it waits for something outside itself — so the
            # host takes it inside the reading above and nothing of the run's own span is spent
            # on it.
            #
            # A reading the host did NOT wait inside says so, and then the wait is taken HERE,
            # through the standard library's own sleep, which this runtime clamps to what the
            # run has left. So every turn of this loop waits once: the ones the host suspends
            # cost the run nothing, and once it suspends no more the waits are the run's own and
            # its deadline is what ends the wait.
            if not answered.get("waited"):
                time.sleep(_CALLBACK_POLL_SECONDS)

    def wait(self, duration, name=None, **options):
        """Wait for `duration` before the handler continues.

        The wait is one OPERATION of this execution, so it is checkpointed as one: the wait
        that began, then the wait that elapsed — or the wait that was CANCELLED, for one
        something cut off before its span was up, carrying the error that cut it off.
        """
        seconds = _seconds_of(duration)
        if seconds < 0:
            seconds = 0.0
        identifier = self._numbered("waits")
        # A wait this execution has ALREADY taken has already elapsed: a further invocation
        # resumes past it rather than waiting it out again ([`_replayed`]).
        if self._replayed(identifier) is not None:
            return
        self._checkpoint(
            "START", identifier, name, 1, operation="WAIT", wait_seconds=seconds
        )
        try:
            if seconds > 0:
                time.sleep(seconds)
        except BaseException as error:
            self._checkpoint(
                "CANCEL",
                identifier,
                name,
                1,
                operation="WAIT",
                wait_seconds=seconds,
                error={
                    "errorType": type(error).__name__,
                    "errorMessage": str(error),
                },
            )
            raise
        self._checkpoint(
            "SUCCEED", identifier, name, 1, operation="WAIT", wait_seconds=seconds
        )

    def wait_for_callback(self, work=None, config=None, name=None, timeout=None, **options):
        """Wait for something OUTSIDE this execution to finish, and answer what it sent.

        The durable context MINTS a callback id and hands it to `work` — the callable the
        handler gave, which is how the handler sends that id wherever the external work is —
        and then waits for a client to signal it: `SendDurableExecutionCallbackSuccess` is what
        this call answers, `SendDurableExecutionCallbackFailure` is what it raises, and
        `SendDurableExecutionCallbackHeartbeat` keeps the window open while the external work
        is still running.

        The window is the `timeout` the configuration named: once it closes, nothing can signal
        the callback any more and this raises `CallbackTimeoutError`. The waiting itself is the
        HOST's: a durable execution SUSPENDS while it waits for something outside itself, so
        neither the span a client takes to signal the callback nor the window it closes after is
        spent by this invocation's own run.

        A callback this context ALREADY minted (`create_callback`) may be handed here instead
        of a callable: the wait is then the wait for that callback, and nothing is minted a
        second time.

        What a client signalled is answered as the payload it sent, unchanged: reading it is
        the handler's own to do.
        """
        if isinstance(work, Callback):
            return self._awaited_callback(work.callback_id)
        callback = self.create_callback(
            work, config=config, name=name, timeout=timeout, **options
        )
        return self._awaited_callback(callback.callback_id)

    def invoke(self, function_name=None, payload=None, config=None, name=None, **options):
        """Invoke ANOTHER function as one CHAINED INVOCATION of this execution, and answer
        what it returned.

        `function_name` is the name or ARN of the function to invoke
        (`ChainedInvokeOptions$FunctionName`) and `payload` is the event it is handed; either
        may be named on a configuration passed beside them instead. The invocation is one
        OPERATION of this execution, so it is CHECKPOINTED like every other one: the chained
        invocation that STARTED, carrying the function it invokes and the input it carries, and
        then the one that ANSWERED, carrying the answer -- or the one that FAILED, carrying the
        error it failed with.

        What comes back is what the invoked function returned. An invocation the service
        REFUSED -- a function that does not exist among them -- and one whose function FAILED
        both raise `CallableRuntimeError` carrying that error's own message, so a handler that
        does not catch it fails this execution with the error the chain failed on.

        The OPTIONS this call names for the invocation are the ones the invocation is made
        with: `tenant_id` is the tenant it is made under (`ChainedInvokeOptions$TenantId`) and
        `client_context` the data about the invoking function the invoked one is handed in its
        context object (`$ClientContext`), each named on this call or on a configuration passed
        beside it. An invocation that names no tenant is made under the RUN's own, read off the
        invocation context this durable context was built from, so a handler that names none
        stays inside the tenant of the execution that took it.
        """
        target = function_name
        if target is None:
            target = _first_named(
                options, "function_name", "functionName", "FunctionName", "target"
            )
        if target is None:
            target = _member(config, "function_name", "functionName", "FunctionName")
        if not isinstance(target, str) or not target:
            raise TypeError(
                "a chained invocation names the function to invoke, not %r" % (target,)
            )
        held = payload
        if held is None:
            held = _first_named(options, "payload", "Payload", "input", "event")
        if held is None:
            held = _member(config, "payload", "input")
        tenant = _first_named(options, "tenant_id", "tenantId", "TenantId")
        if tenant is None:
            tenant = _member(config, "tenant_id", "tenantId", "TenantId")
        if tenant is None:
            tenant = getattr(self._context, "tenant_id", None)
        client_context = _first_named(
            options, "client_context", "clientContext", "ClientContext"
        )
        if client_context is None:
            client_context = _member(
                config, "client_context", "clientContext", "ClientContext"
            )
        if name is None:
            name = _member(config, "name")
        input_text = _invoke_payload_text(held)
        identifier = self._numbered("invokes")
        self._checkpoint(
            "START",
            identifier,
            name,
            1,
            operation=_CHAINED_INVOKE,
            payload=input_text,
            function_name=target,
            tenant_id=tenant,
        )
        answered = _invoke_call(
            target,
            input_text,
            tenant,
            _chained_child(identifier, target),
            client_context,
        )
        refused = answered.get("refused")
        if refused:
            # The call was not MADE at all, so nothing invoked the function: the operation
            # failed for the reason the host gives rather than for anything a service said.
            raise self._chain_failed(
                identifier, name, target, answered.get("detail") or refused, None
            )
        status = answered.get("status") or 0
        document = _answered_document(answered)
        if not 200 <= status < 300:
            # The SERVICE refused the invocation, and its own refusal is what this operation
            # failed with: a function that does not exist fails the execution with the
            # service's own function-not-found sentence.
            raise self._chain_failed(
                identifier,
                name,
                target,
                _refused_sentence(document),
                _refused_class(answered, document),
            )
        carried = _answered_text(answered, document, "Payload")
        # A DURABLE target answers the handle of the execution the invocation started
        # (`InvocationResponse$DurableExecutionArn`), and what that EXECUTION came to is this
        # operation's own outcome: an execution that did not answer -- it failed, its own
        # `ExecutionTimeout` ended it, or a caller stopped it -- fails the chained invocation
        # here, recorded as the event that status names. An execution that is not terminal yet
        # settled nothing, so the answer the invocation already carried is what it is read off.
        child = document.get(_DURABLE_EXECUTION_ARN)
        ended = {}
        if isinstance(child, str) and child:
            ended = _durable_invoked(child)
        if ended.get(_STATUS) in _CHILD_DID_NOT_ANSWER:
            raise self._chain_ended(identifier, name, target, child, ended)
        if document.get("FunctionError"):
            # The function RAN and failed. What such an invocation answers is that run's own
            # error document, which is the error this operation failed with.
            failed = _error_document(carried)
            raise self._chain_failed(
                identifier,
                name,
                target,
                failed.get("errorMessage") or carried,
                failed.get("errorType") or document.get("FunctionError"),
            )
        self._checkpoint(
            "SUCCEED",
            identifier,
            name,
            1,
            operation=_CHAINED_INVOKE,
            payload=carried or None,
            function_name=target,
            tenant_id=tenant,
        )
        return _invoked_result(carried)

    def _chain_failed(self, identifier, name, target, message, code):
        """Checkpoint the chained invocation `identifier` as FAILED, and answer the error to
        raise for it.

        The CHECKPOINT carries the error class the service or the invoked function named, which
        is what the operation's own history event reports; what the handler is RAISED is the
        model's own error for an operation whose work did not answer. An invocation of a DURABLE
        function that did not answer is checkpointed by [`DurableContext._chain_ended`] instead,
        on what the execution it started came to.
        """
        self._checkpoint(
            "FAIL",
            identifier,
            name,
            1,
            operation=_CHAINED_INVOKE,
            function_name=target,
            error={
                "errorType": code or "CallableRuntimeError",
                "errorMessage": message,
            },
        )
        return CallableRuntimeError(message)

    def _chain_ended(self, identifier, name, target, execution_arn, ended):
        """Checkpoint the chained invocation `identifier` on the TERMINAL STATUS of the durable
        execution it started, and answer the error to raise for it.

        The checkpoint names that execution, so the event the history takes for it is the one
        its stored status names -- the invocation that failed, the one its execution's timeout
        ended, and the one a caller stopped are three different events -- and it carries the
        error object that execution ENDED with, which is an empty object for one that ended
        carrying none. What the handler is RAISED is the model's own error for an operation
        whose work did not answer.
        """
        error = ended.get("error")
        if not isinstance(error, dict):
            error = {}
        self._checkpoint(
            # `CANCEL` is the action the model has for an operation something CUT OFF, which is
            # what a stop of the invoked execution did to this one; every other terminal status
            # is the operation having failed.
            "CANCEL" if ended.get(_STATUS) == _STOPPED else "FAIL",
            identifier,
            name,
            1,
            operation=_CHAINED_INVOKE,
            function_name=target,
            durable_execution_arn=execution_arn,
            error=error,
        )
        return CallableRuntimeError(error.get("errorMessage") or "")

    def step(self, work, *args, **kwargs):
        """Run one STEP of this execution and answer what its work returned.

        `work` is the step a `@durable_step` callable NAMED when the handler called it
        (`context.step(charge(order))`), or the callable itself with the arguments to run it
        with (`context.step(charge, order)`). Either way the work is called with the durable
        CONTEXT first and then those arguments, so a step can run operations of the model
        itself, and it is driven by the retry strategy its configuration carries — the one
        this call names, or the one the step was named with.
        """
        name = kwargs.pop("name", None)
        config = kwargs.pop("config", None)
        held = kwargs.pop("step_config", None)
        options = kwargs.pop("options", None)
        if config is None:
            config = held if held is not None else options
        if isinstance(work, _DeferredStep):
            # A step the handler NAMED: its work, its arguments and its configuration are
            # that naming's own, and what this call names wins over them. A CONFIGURATION may
            # be named beside the step itself; anything else beside it is not an argument of a
            # step that already carries its own, and is refused rather than read as one.
            for named in args:
                if _retry_strategy_of(named) is None:
                    raise TypeError(
                        "beside a step that is already named, this call takes its "
                        "configuration and nothing else, not %r" % (type(named),)
                    )
                if config is None:
                    config = named
            return self._stepped(
                work.work,
                name or work.name,
                config if config is not None else work.config,
                work.args,
                work.kwargs,
            )
        return self._stepped(work, name, config, args, kwargs)

    def _stepped(self, work, name, config, args, kwargs):
        """Drive one step of this execution: its attempts, and the checkpoint of each."""
        target = getattr(work, "__wrapped__", work)
        if not callable(target):
            raise TypeError(
                "a step's work is a callable or a step named by one, not %r"
                % (type(work),)
            )
        if config is None:
            config = getattr(work, "durable_step_config", None)
        if name is None:
            name = getattr(work, "durable_step_name", None) or getattr(
                target, "__name__", "step"
            )
        strategy = _retry_strategy_of(config)
        attempts = _max_attempts_of(strategy)
        identifier = self._numbered("steps")
        # A step this execution has ALREADY taken is answered what it came to, and its work is
        # not run a second time: "the result of a step is checkpointed, so a replay resumes
        # past it" is the whole of what a durable step is for ([`_replayed`]).
        replayed = self._replayed(identifier)
        if replayed is not None:
            details = replayed.get("StepDetails") or {}
            if replayed.get("Status") == _OPERATION_SUCCEEDED:
                return _value_of_payload(details.get("Result"))
            error = details.get("Error") or {}
            raise CallableRuntimeError(
                error.get("ErrorMessage") or error.get("ErrorType") or ""
            )
        self._checkpoint("START", identifier, name, 1)
        attempt = 1
        # Every attempt, and every interval between two of them, is spent INSIDE the
        # invocation: the run's own deadline and step budget are what bound them, exactly as
        # they bound any other work the handler does.
        while True:
            try:
                result = target(self, *args, **kwargs)
            except Exception as error:
                spent = attempt >= attempts
                delay = None if spent else _interval_after(strategy, attempt)
                self._checkpoint(
                    "FAIL",
                    identifier,
                    name,
                    attempt,
                    error={
                        "errorType": type(error).__name__,
                        "errorMessage": str(error),
                    },
                    next_attempt_delay=delay,
                )
                if spent:
                    raise CallableRuntimeError(str(error))
                if delay > 0:
                    time.sleep(delay)
                attempt += 1
                continue
            self._checkpoint(
                "SUCCEED",
                identifier,
                name,
                attempt,
                payload=_result_payload(result),
            )
            return result

    def _wait_while_paused(self):
        """Wait here while this EXECUTION is paused, before reporting the checkpoint below.

        "While an execution is paused, Lambda doesn't invoke your function", and an
        invocation already in progress runs "until the invocation reaches its next
        checkpoint" -- so the operations of a paused execution are not taken: this handler
        waits here, and the resume is what lets it on. The waiting is the HOST's, which
        suspends inside the reading, and a reading it did not wait inside is one this loop
        waits after itself through the standard library's own sleep, so no number of readings
        can spin.
        """
        while True:
            answered = _json.loads(_host.durable_paused())
            if not answered.get("paused"):
                return
            if not answered.get("waited"):
                time.sleep(_CALLBACK_POLL_SECONDS)

    def _checkpoint(
        self,
        action,
        identifier,
        name,
        attempt,
        payload=None,
        error=None,
        next_attempt_delay=None,
        operation="STEP",
        sub_type=None,
        wait_seconds=None,
        function_name=None,
        tenant_id=None,
        durable_execution_arn=None,
    ):
        """Record one thing that happened to an operation of the execution this run belongs
        to."""
        self._wait_while_paused()
        record = {
            "type": operation,
            "action": action,
            "id": identifier,
            "attempt": attempt,
        }
        if sub_type is not None:
            # `OperationUpdate$SubType`: "the subtype of the operation, providing additional
            # categorization" — the operation of this model the handler took, which
            # `Event$SubType` reports back.
            record["subType"] = str(sub_type)
        if self._parent is not None:
            # `OperationUpdate$ParentId`: "the unique identifier of the parent operation, if
            # this operation is running within a child context" — which is what this context
            # is, for every operation taken through it.
            record["parentId"] = str(self._parent)
        if wait_seconds is not None:
            # `WaitOptions$WaitSeconds` and `WaitStartedDetails$Duration` are whole numbers
            # of seconds, so a span named finer than that is reported as the nearest second.
            record["waitSeconds"] = int(wait_seconds + 0.5)
        if function_name is not None:
            # `ChainedInvokeOptions$FunctionName`: the function a chained invocation invokes,
            # as the operation NAMED it.
            record["functionName"] = str(function_name)
        if tenant_id is not None:
            record["tenantId"] = str(tenant_id)
        if durable_execution_arn is not None:
            # The durable EXECUTION a chained invocation started, whose own terminal status is
            # what that invocation came to (`ChainedInvokeStartedDetails$DurableExecutionArn`).
            record["durableExecutionArn"] = str(durable_execution_arn)
        if name is not None:
            record["name"] = str(name)
        if payload is not None:
            record["payload"] = payload
        if error is not None:
            record["error"] = error
        if next_attempt_delay is not None:
            # `RetryDetails$NextAttemptDelaySeconds` is a whole number of seconds, so a span
            # named finer than that is reported as the nearest second rather than cut to zero.
            record["nextAttemptDelaySeconds"] = int(next_attempt_delay + 0.5)
        _host.durable(_json.dumps(record))


def durable_execution(handler=None, **options):
    """Mark a handler as a durable function's entry point.

    Usable bare (`@durable_execution`) and called (`@durable_execution(...)`).
    """

    def decorate(target):
        def invoke(event, context):
            # The state the run BEGINS FROM travels in the event: an invocation that continues
            # an execution is handed the operations it has already taken, and the context
            # answers each of them from that record rather than taking it again
            # ([`_replayed_operations`]).
            return target(event, DurableContext(context, replay=_replayed_operations(event)))

        invoke.durable_execution = True
        return _named_like(invoke, target)

    if handler is None:
        return decorate
    return decorate(handler)


def durable_step(work=None, name=None, config=None, retry_strategy=None, **options):
    """Mark a callable as one unit of work of a durable execution.

    Usable bare (`@durable_step`) and called (`@durable_step(name="...",
    config=StepConfig(...))`, or with the configuration itself). CALLING the marked callable
    NAMES one step of the execution and answers it rather than running it
    (`context.step(charge(order))`): the step is run by `DurableContext.step`, which is also
    where the configuration this decorator carries is read.
    """

    if config is None and retry_strategy is not None:
        config = StepConfig(retry_strategy=retry_strategy)
    # A decorator CALLED with the step's own configuration rather than with the callable:
    # `@durable_step(StepConfig(...))` names the configuration, `@durable_step("name")` the
    # step's name, and the callable is what the returned decorator is then applied to.
    if work is not None and not callable(work):
        if isinstance(work, str):
            name = name if name is not None else work
        elif config is None:
            config = work
        work = None

    def decorate(target):
        def name_step(*args, **kwargs):
            return _DeferredStep(target, args, kwargs, name=name, config=config)

        name_step.durable_step = True
        name_step.durable_step_name = name or getattr(target, "__name__", "step")
        name_step.durable_step_config = config
        return _named_like(name_step, target)

    if work is None:
        return decorate
    return decorate(work)
"#;
