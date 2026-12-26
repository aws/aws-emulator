// SPDX-License-Identifier: CC0-1.0

//! RUNNING a CloudFront function: the engine the stored function code executes in, inside
//! this process.
//!
//! A CONNECTION function is code of the same runtime, stored by the same kind of create and
//! held to the same quota, so it runs HERE too ([`run_connection_function`]) rather than on a
//! second engine. Its programming model is the other one: the code runs over the connection
//! CloudFront is deciding about, which this module puts in scope as the global `connection`
//! and hands to a `handler` the code declares, and the DECISION it takes on that connection
//! (`connection.allow()` or `connection.deny()`) is what the run produced — reported as the
//! connection function's RESULT document, the connection status that decision set and the
//! custom log data it carried ([`connection_decision_output`]).
//!
//! "CloudFront runs the function, passing it the event object that you provided, and returns
//! the function's result (the modified event object) in the response. The response also
//! contains function logs and error messages, if any exist." Every one of those three is
//! whatever the caller's OWN code produced, so none of them can be assembled here: the code
//! is compiled and executed by the QuickJS engine embedded in this process (`rquickjs`), the
//! function's global `handler` is CALLED over the event object, and the value it returned,
//! the lines it logged and the failure it raised are read back off that run.
//!
//! # What the code can reach
//!
//! A FRESH engine per run, so nothing of one run is reachable from the next: no global and
//! no value outlives the call that made it. Inside that engine the code reaches the language,
//! the console it logs through and the BUILT-IN MODULES its runtime provides
//! ([`super::function_builtin_modules`]) — and host functions for nothing else. Each of those
//! host functions is a pure computation over what it is handed: the log writer, which only
//! appends to this run's own captured lines, and the digest, keyed digest and byte renderings
//! the `crypto` module is made of, which take an algorithm name and bytes and answer text.
//! Every one of them is deleted from the global object inside the very call that hands it over
//! — the console's before any of the caller's code is compiled, the modules' inside the one
//! host call that builds the module asked for — so no line of the caller's code runs while any
//! of them is reachable, and only the console's and the modules' own closures still hold them.
//! A connection
//! function's code also reaches the connection in scope, whose decisions answer the run
//! through a channel the code cannot reach. The module loader installed for the runtime that
//! loads code as an ES module serves the one built-in `cloudfront` module out of this crate's
//! own source and refuses every other specifier, so no host path is opened; plain QuickJS
//! registers no filesystem, process, environment, network, host-library or thread API, and
//! nothing here adds one.
//!
//! # What bounds it
//!
//! Every bound lives in host code the running function cannot reach:
//!
//! * a WALL CLOCK ([`RUN_WALL_CLOCK`]) and a STEP budget ([`RUN_ENGINE_CHECKS`]), both spent
//!   by the engine's own interrupt handler as it works, so code that never returns and code
//!   that loops without allocating are each stopped;
//! * a MEMORY ceiling ([`RUN_MEMORY_BYTES`]) and a JavaScript STACK ceiling
//!   ([`RUN_STACK_BYTES`]), both the engine's own, so an allocation or a recursion past them
//!   ends the run inside the engine rather than on the host's stack;
//! * ceilings on what one run may REPORT: how many log lines ([`MAX_LOG_ENTRIES`]), how long
//!   one line ([`MAX_LOG_ENTRY_BYTES`]) and how large the returned event object
//!   ([`MAX_OUTPUT_BYTES`]) may be;
//! * the JOBS a returned promise settles through, drained under those same bounds: the
//!   engine's interrupt handler is asked while a job runs, so a promise chain with no end is
//!   stopped by the step and wall-clock budget rather than running on;
//! * a CONCURRENCY permit ([`MAX_CONCURRENT_RUNS`]) and a CALLER WAIT ceiling
//!   ([`CALLER_WAIT_CEILING`]) held outside the engine, so however many callers run
//!   functions at once, what the engine holds is bounded and each request is answered even
//!   where a stretch of engine-internal work outlasts the run's own clock.
//!
//! Which bound was breached is LATCHED in host state ([`Bounds`]) rather than read back out
//! of the engine, so code that catches the exception the engine raises in it cannot make the
//! run report a result: once the latch is set, the run's answer is the stop.
//!
//! The run happens on a BLOCKING thread ([`run_function`]), never on the async executor
//! serving the request, and no store lock is held across it.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use ::rquickjs::function::Func;
use ::rquickjs::loader::{ImportAttributes, Loader, Resolver};
use ::rquickjs::{CatchResultExt, Context, Ctx, Function, Module, Runtime, Value};
use ::serde_json::{Map, Value as Json};

use super::function_builtin_modules::install_builtin_modules;
use super::function_environment::{
    cloudfront_module_source, FunctionEnvironment, CLOUDFRONT_MODULE,
};

/// The global a CloudFront function's code declares and CloudFront calls: "the function code
/// ... declares a function named `handler`", which is handed the event object and whose
/// return value is the result.
pub const HANDLER_NAME: &str = "handler";

/// The member that marks the object a function returned as a RESPONSE rather than a request:
/// a response object "must contain `statusCode`", while a request object has no such member.
/// It is what decides which member of the returned event object the result is reported under.
pub const RESPONSE_STATUS_MEMBER: &str = "statusCode";

/// The member the returned event object is reported under when the function returned a
/// REQUEST — the shape `FunctionOutput` carries ("the event object returned by the
/// function"), which holds the request or the response the function came back with.
pub const OUTPUT_REQUEST_MEMBER: &str = "request";

/// The member the returned event object is reported under when the function returned a
/// RESPONSE, the other half of the pair [`OUTPUT_REQUEST_MEMBER`] documents.
pub const OUTPUT_RESPONSE_MEMBER: &str = "response";

/// The members of a REQUEST object that carry a map of named values: its query string, its
/// headers and its cookies.
///
/// The structure of the event object defines these on EVERY request object ("Event object
/// structure" in the CloudFront Developer Guide, which `TestResult$FunctionOutput` documents
/// the returned object by), so a reported request object states each of them — an empty map
/// for one the run put no value in ([`completed_event_object`]).
const REQUEST_OBJECT_MAP_MEMBERS: [&str; 3] = ["querystring", "headers", "cookies"];

/// The members of a RESPONSE object that carry a map of named values: its headers and its
/// cookies — the other half of the pair the same structure defines (a response object carries
/// `statusCode`, `statusDescription`, `headers` and `cookies`).
const RESPONSE_OBJECT_MAP_MEMBERS: [&str; 2] = ["headers", "cookies"];

/// The empty map a defined member the run stated no value for is reported as.
const EMPTY_MAP: &str = "{}";

/// The brace a JSON object document ends in, which the members it does not state are appended
/// before ([`completed_event_object`]).
const OBJECT_CLOSE: char = '}';

/// The maximum time CloudFront allows one function to run in, which `ComputeUtilization` is
/// a percentage OF: "The amount of time that the function took to run as a percentage of the
/// maximum allowed time." CloudFront's published quota for the execution time of a
/// CloudFront function is 1 millisecond, so that is the denominator; the numerator is the
/// time this engine measured for the run ([`FunctionRun::compute_utilization`]).
///
/// It is NOT what stops a run — this emulator's engine is slower than CloudFront's edge, so
/// stopping at a millisecond would refuse code CloudFront runs. [`RUN_WALL_CLOCK`] is the
/// bound a run is actually held to.
pub const MAX_FUNCTION_EXECUTION_TIME: Duration = Duration::from_millis(1);

/// How long one run may take before the engine's interrupt handler stops it.
///
/// A bound of this EMULATOR's own, not a documented CloudFront one: the code runs in this
/// process, so a function with no exit would otherwise hold a thread for ever.
const RUN_WALL_CLOCK: Duration = Duration::from_secs(2);

/// How long the CALLER waits for a run at most, which is longer than the run's own clock by
/// the margin it takes the engine to notice that clock.
///
/// A ceiling of the HOST's, held outside the engine: the engine can only be stopped at a
/// check it makes, so a stretch of engine-internal work can outlast the run's own clock.
/// This is what answers the request anyway.
const CALLER_WAIT_CEILING: Duration = Duration::from_secs(5);

/// How many engine checks one run may spend — the STEP bound beside the wall-clock one, and
/// the one that does not depend on how fast the host is. The engine asks its interrupt
/// handler once per fixed number of bytecode operations, so a budget of asks is a budget of
/// work: code that diverges is stopped after the same amount of WORK on every machine.
const RUN_ENGINE_CHECKS: u64 = 100_000;

/// The heap one run's engine is built with.
const RUN_MEMORY_BYTES: usize = 32 * 1024 * 1024;

/// The JavaScript stack one run's engine is built with. Well inside the stack of the
/// blocking thread the run happens on, so deep recursion in a function ends that run with
/// the engine's own stack-overflow exception rather than touching the thread's guard page.
const RUN_STACK_BYTES: usize = 512 * 1024;

/// How large the returned event object may be, in bytes, before the run is reported as
/// having failed: the modelled maximum length of `FunctionEventObject` (`@length 0..40960`),
/// which is the largest event object this operation carries in either direction.
pub const MAX_OUTPUT_BYTES: usize = 40_960;

/// How many log lines one run may report, which is what `FunctionExecutionLogs` carries
/// ("the log lines that the function wrote (if any) when running the test").
pub const MAX_LOG_ENTRIES: usize = 100;

/// How long one reported log line may be, in bytes.
pub const MAX_LOG_ENTRY_BYTES: usize = 4_096;

/// How many functions this emulator runs AT ONCE.
///
/// An EMULATOR bound: each run holds the engine's own heap on a blocking thread, so this is
/// what bounds what those runs can hold and occupy however many callers arrive together. The
/// permit is held by the RUN rather than by the caller waiting on it
/// ([`run_function`]), so a run the caller gave up on keeps its slot until the engine thread
/// really ends: at most this many engines exist at any instant, whatever a caller does.
const MAX_CONCURRENT_RUNS: usize = 4;

/// How long a caller waits for one of those run slots before the run is reported as one that
/// did not happen, rather than queueing behind other callers' code.
const RUN_PERMIT_WAIT: Duration = Duration::from_secs(5);

/// The run slots [`MAX_CONCURRENT_RUNS`] declares, over every function of this process: the
/// bound is on what the ENGINE may hold at once, which is a property of the process rather
/// than of one function or one request.
///
/// Held as an `Arc` so a permit can be OWNED by the blocking run it bounds rather than by the
/// future awaiting it.
fn function_runs() -> &'static ::std::sync::Arc<::tokio::sync::Semaphore> {
    static RUNS: ::std::sync::OnceLock<::std::sync::Arc<::tokio::sync::Semaphore>> =
        ::std::sync::OnceLock::new();
    RUNS.get_or_init(|| {
        ::std::sync::Arc::new(::tokio::sync::Semaphore::new(MAX_CONCURRENT_RUNS))
    })
}

/// What one run of a function came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FunctionOutcome {
    /// The function returned an event object: the JSON text of it, under the member its
    /// shape names ([`OUTPUT_REQUEST_MEMBER`] or [`OUTPUT_RESPONSE_MEMBER`]).
    Returned(String),
    /// The function FAILED, and this is the error message: the code did not compile, it
    /// declared no handler, it raised, it returned something that is not an event object, or
    /// a bound of this module stopped it.
    Failed(String),
    /// The code RAN and came back without answering, and nothing about it failed: a
    /// connection function that took no decision about the connection it was run over, and
    /// declared no handler to take one. There is nothing to report but the lines it logged
    /// and the time it spent — and no error either, because nothing went wrong. A handler
    /// model run has no such outcome: a handler that never settles is a run that failed.
    Unanswered,
    /// The run did not happen at all — the engine did not start, every run slot was taken,
    /// or the host gave up waiting for it. Nothing was learned about the code, which is a
    /// different answer from "the function failed".
    Unavailable(String),
}

impl FunctionOutcome {
    /// What a TEST RESULT reports about this outcome, or the reason the run did not happen at
    /// all — which is no result, and is answered as the test having failed instead.
    ///
    /// A test result that is served at all reports BOTH halves of what a run produced: the
    /// output document and the error message. A run that returned an event object reports it
    /// with NO error message — the empty string, which is what "there was no error" is said
    /// with — and a run that failed reports its error message beside an EMPTY event object
    /// ([`EMPTY_EVENT_OBJECT`]): the function's result IS the object it returned, so a run
    /// that returned none produced no object, and nothing it did to the one it was handed
    /// leaks past the failure. ONE mapping for every function test of this service, so the
    /// two kinds of function report a run the same way.
    pub fn reported(self) -> Result<ReportedRun, String> {
        match self {
            // "Returns the function's result (the modified event object) in the response."
            Self::Returned(output) => Ok(ReportedRun::returned(output)),
            // "If the result of testing the function was an error, this field contains the
            // error message": the code ran and failed, which is a result the test reports
            // with the error message of that failure rather than a server fault.
            Self::Failed(message) => Ok(ReportedRun::failed(message)),
            // The code ran, came back without answering and failed at nothing: there is no
            // object it produced to report, and no error either.
            Self::Unanswered => Ok(ReportedRun::returned(EMPTY_EVENT_OBJECT.to_string())),
            // The run did not happen at all, so there is no result to report and nothing is
            // known about the code.
            Self::Unavailable(reason) => Err(reason),
        }
    }
}

/// What a function test reports about one run that HAPPENED.
///
/// Both members are always reported: see [`FunctionOutcome::reported`], the one place they
/// are decided.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportedRun {
    /// The event object the run produced, as the JSON document the result carries
    /// (`TestResult$FunctionOutput`, "the event object returned by the function").
    pub output: String,
    /// The failure the run reported, or the EMPTY STRING for a run that reported none
    /// (`TestResult$FunctionErrorMessage`, "if the result of testing the function was an
    /// error, this field contains the error message").
    pub error_message: String,
}

impl ReportedRun {
    /// A run that produced `output` and failed at nothing.
    fn returned(output: String) -> Self {
        Self {
            output,
            error_message: String::new(),
        }
    }

    /// A run that failed with `message`, and so produced no event object of its own.
    ///
    /// The reported message is the service's FIXED sentence for a function that could not be
    /// run as it stands ([`FUNCTION_FAILED_SENTENCE`]) followed by `message`, the account the
    /// runtime gave of the failure: the sentence says WHAT failed, which is the same for every
    /// failure of every function, and the variable part says how.
    fn failed(message: String) -> Self {
        Self {
            output: EMPTY_EVENT_OBJECT.to_string(),
            error_message: format!("{FUNCTION_FAILED_SENTENCE}{message}"),
        }
    }
}

/// The fixed part of the error message a function test reports for a run that FAILED: the
/// sentence identifying the function as one that is invalid or could not run, which every
/// such message opens with, and which the message the runtime gave is appended to.
///
/// It names no function, no run and no value, because it is the whole fixed text: everything
/// about the particular failure is in the variable part that follows it.
pub const FUNCTION_FAILED_SENTENCE: &str =
    "The CloudFront function associated with the CloudFront distribution is invalid or could \
     not run. Error: ";

/// The event object a run that produced none is reported with: the empty JSON object
/// document.
///
/// A result reports an output document whether or not the run came back with one, so the
/// document for "the run produced none" is the object with no members in it — never a
/// fragment of the event object the request carried, which a failed run did not return.
pub const EMPTY_EVENT_OBJECT: &str = "{}";

/// Everything one run of a function produced.
#[derive(Debug, Clone)]
pub struct FunctionRun {
    /// What the run came to.
    pub outcome: FunctionOutcome,
    /// The lines the function wrote through the console, in the order it wrote them.
    pub logs: Vec<String>,
    /// How long the engine spent compiling and running the code, which is what the reported
    /// compute utilization is measured from.
    pub elapsed: Duration,
}

impl FunctionRun {
    /// `TestResult$ComputeUtilization` for this run: "the amount of time that the function
    /// took to run as a percentage of the maximum allowed time"
    /// ([`MAX_FUNCTION_EXECUTION_TIME`]), as the whole-number percentage the member carries.
    ///
    /// Rounded UP, so a run that took measurable time never reports none of the budget, and
    /// held to 100: a run that outlasted the allowed time used all of it.
    pub fn compute_utilization(&self) -> String {
        let allowed = MAX_FUNCTION_EXECUTION_TIME.as_micros().max(1);
        let spent = self.elapsed.as_micros();
        let percentage = spent.saturating_mul(100).div_ceil(allowed).min(100);
        percentage.to_string()
    }

    /// A run that did not happen, carrying `reason`.
    fn unavailable(reason: String) -> Self {
        Self {
            outcome: FunctionOutcome::Unavailable(reason),
            logs: Vec::new(),
            elapsed: Duration::ZERO,
        }
    }
}

/// The programming model one run follows: how the code is INVOKED, and how what it produced
/// is reported.
///
/// Everything else about a run — the engine, every bound it is held to, the console it logs
/// through and the clock the compute utilization is measured against — is the same for both
/// models, so the two kinds of function share this module rather than each carrying an
/// engine of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Model {
    /// A CloudFront function: the code "declares a function named `handler`", which is
    /// CALLED with the event object, and the result is "the function's result (the modified
    /// event object)" that call came back with ([`event_output`]).
    Handler,
    /// A connection function: the code runs over the connection it decides about, in scope as
    /// the global `connection` and handed to a `handler` it may declare, and the result is the
    /// DECISION it took on that connection, reported as the connection function's result
    /// document ([`connection_decision_output`]). Code that only decides is a whole connection
    /// function — and so is code that decides nothing, which is why taking no decision is not
    /// a failure.
    ConnectionScript,
}

impl Model {
    /// What the result reports for a run whose answer was `text` (the JSON the engine
    /// rendered it as), or the message of an answer that cannot be reported.
    fn output(self, text: &str) -> Result<String, String> {
        match self {
            Self::Handler => event_output(text),
            Self::ConnectionScript => connection_decision_output(text),
        }
    }

    /// What a run that came back without answering at all comes to.
    ///
    /// A HANDLER that returned a promise nothing settled produced no event object, which is
    /// the run failing — the model states the function's result IS the event object it
    /// returns. A connection function that took no decision about the connection failed at
    /// nothing: the model requires no decision of a connection function, so a run that took
    /// none produced no decision document — its logs and the time it spent, and neither an
    /// output nor an error.
    fn unanswered(self) -> FunctionOutcome {
        match self {
            Self::Handler => FunctionOutcome::Failed(UNSETTLED.to_string()),
            Self::ConnectionScript => FunctionOutcome::Unanswered,
        }
    }
}

/// Run the CloudFront function `code` over the event object `event` (the JSON text of it),
/// reporting what its handler returned as the event object a `TestResult` carries.
///
/// `environment` is what the stored configuration says the code runs under: which programming
/// model its runtime loads it as, and the key value store its association resolves to
/// ([`FunctionEnvironment`]).
///
/// See [`run_on_engine`] for what bounds the run.
pub async fn run_function(
    code: Vec<u8>,
    event: String,
    environment: FunctionEnvironment,
) -> FunctionRun {
    run_on_engine(code, event, Model::Handler, environment).await
}

/// Run the connection function `code` over the connection object `connection_object` (the
/// JSON text of it), reporting the decision it took on that connection as the output a
/// `ConnectionFunctionTestResult` carries.
///
/// A connection function is code of the same runtime, stored by the same create and held to
/// the same quota as a CloudFront function, so it runs on the same engine under the same
/// bounds ([`run_on_engine`]); what differs is the programming model: the code decides about
/// the connection in scope, and the result is that decision rather than an event object.
pub async fn run_connection_function(code: Vec<u8>, connection_object: String) -> FunctionRun {
    run_on_engine(
        code,
        connection_object,
        Model::ConnectionScript,
        FunctionEnvironment::default(),
    )
    .await
}

/// Run `code` over the document `argument` (the JSON text of the object the run is handed),
/// on a blocking thread, under the programming model `model`.
///
/// `code` is the code of a STORED function, so its size is already held to the published
/// function-code quota by the create and the update that wrote it
/// ([`super::MAX_FUNCTION_CODE_BYTES`]); this module bounds what RUNNING it may spend.
///
/// The engine, the bounds and the whole run live inside that thread, so nothing of the
/// engine crosses onto the executor serving the request, and the caller's wait is bounded
/// separately ([`CALLER_WAIT_CEILING`]): a run the engine has not come back from by then is
/// given up on, so the request is answered whatever the engine is doing — the given-up run
/// has already spent its own clock, so it ends at the next check the engine makes.
///
/// The run slot is OWNED by that thread rather than by this future: dropping the join handle
/// does not stop a blocking task, so releasing the permit when the caller stops waiting
/// would let a given-up run keep its engine while its slot was handed to the next caller,
/// and repeated calls could then hold any number of engines at once. Held by the run, the
/// slot comes back only when the engine thread ends, so [`MAX_CONCURRENT_RUNS`] bounds the
/// engines that exist whatever a caller does; a caller that finds every slot still taken is
/// answered as a run that did not happen.
async fn run_on_engine(
    code: Vec<u8>,
    argument: String,
    model: Model,
    environment: FunctionEnvironment,
) -> FunctionRun {
    let waited = ::tokio::time::timeout(
        RUN_PERMIT_WAIT,
        ::std::sync::Arc::clone(function_runs()).acquire_owned(),
    )
    .await;
    let permit = match waited {
        Ok(Ok(permit)) => permit,
        _ => {
            return FunctionRun::unavailable(format!(
                "every one of the {MAX_CONCURRENT_RUNS} run slots this emulator holds was \
                 taken for {} seconds",
                RUN_PERMIT_WAIT.as_secs()
            ))
        }
    };
    let running = ::tokio::task::spawn_blocking(move || {
        // The slot is released where the RUN ends, on every path out of it.
        let _slot = permit;
        run(code, &argument, model, &environment)
    });
    match ::tokio::time::timeout(CALLER_WAIT_CEILING, running).await {
        Ok(Ok(run)) => run,
        Ok(Err(error)) => FunctionRun::unavailable(format!(
            "the thread the function ran on did not finish: {error}"
        )),
        Err(_) => FunctionRun::unavailable(format!(
            "the function was given up on after {} seconds",
            CALLER_WAIT_CEILING.as_secs()
        )),
    }
}

/// Run `code` over the document `argument` on THIS thread, under every bound this module
/// declares and under the programming model `model`.
fn run(
    code: Vec<u8>,
    argument: &str,
    model: Model,
    environment: &FunctionEnvironment,
) -> FunctionRun {
    let collected = Arc::new(Mutex::new(Collected::default()));
    // The code is a blob on the wire, so it may be bytes no engine can read at all. That is
    // a property of the code rather than of this emulator, so it is the function failing.
    let Ok(source) = String::from_utf8(code) else {
        return finished(
            FunctionOutcome::Failed(NOT_TEXT.to_string()),
            &collected,
            Duration::ZERO,
        );
    };
    let runtime = match Runtime::new() {
        Ok(runtime) => runtime,
        Err(error) => {
            return FunctionRun::unavailable(format!("the engine did not start: {error}"))
        }
    };
    runtime.set_memory_limit(RUN_MEMORY_BYTES);
    runtime.set_max_stack_size(RUN_STACK_BYTES);
    // The MODULES this runtime provides, for code it loads as an ES module: the one built-in
    // `cloudfront` module, declared from this crate's own source with THIS run's key value
    // store in it ([`cloudfront_module_source`]). Every other specifier is refused, so an
    // `import` reaches nothing but that module and no host path is opened.
    if environment.modules {
        runtime.set_loader(
            ProvidedResolver,
            ProvidedLoader {
                cloudfront: cloudfront_module_source(environment.key_value_store.as_ref()),
            },
        );
    }
    let bounds = Arc::new(Bounds::new());
    let watched = Arc::clone(&bounds);
    // The only thing that can stop code with no exit: a timeout cannot preempt a loop
    // running on this thread, but the engine asks this handler as it works.
    //
    // The stop it raises is the ENGINE's, not a failure of the guest's own: code that wraps
    // the stopped work in `catch` or `finally` does not resume it, and the latch keeps every
    // later check answered "over" ([`Bounds::spent`]), so the run ENDS and the slot its thread
    // holds comes back. Pinned over the ways a function could try to swallow it, and over more
    // such runs than there are slots, by `tests/all/stopped_run_cannot_outlive_its_bound.rs`.
    runtime.set_interrupt_handler(Some(Box::new(move || watched.spent())));
    let context = match Context::full(&runtime) {
        Ok(context) => context,
        Err(error) => {
            return FunctionRun::unavailable(format!("the engine did not start: {error}"))
        }
    };

    let answer: Arc<Mutex<Option<Answered>>> = Arc::new(Mutex::new(None));
    let (invoked, mut elapsed) = context.with(|ctx| {
        invoke(&ctx, &source, argument, &collected, &answer, model, environment)
    });
    // Code that has not answered yet may have queued the work that answers for it — a handler
    // that returned a promise, a script that decided inside one — and nothing else of this run
    // drives those jobs.
    if matches!(invoked, Invoked::Pending) {
        let started = Instant::now();
        drain_jobs(&context, &bounds);
        elapsed += started.elapsed();
    }
    // A breached bound is the run's answer, whatever the code then said or returned: the
    // latch is host state the code cannot reach. Read BEFORE anything re-enters the engine,
    // so a run the clock or the step budget already stopped is answered without running a
    // line more of the caller's code.
    let breach = bounds.breach();

    // The run is over, and nothing the engine does to tear itself down is the function's
    // work: the interrupt handler is taken off first, then any exception a bound left
    // pending in the context is taken, so nothing of a stopped run is held at teardown.
    runtime.set_interrupt_handler(None);
    context.with(|ctx| drop(ctx.catch()));

    // The stop a bound latched: what the run came to is the stop.
    if let Some(breach) = breach {
        return finished(FunctionOutcome::Failed(breach), &collected, elapsed);
    }
    let outcome = match invoked {
        Invoked::Unavailable(reason) => FunctionOutcome::Unavailable(reason),
        Invoked::Failed(message) => FunctionOutcome::Failed(message),
        Invoked::Settled | Invoked::Pending => {
            match answer.lock().unwrap_or_else(PoisonError::into_inner).clone() {
                Some(Answered::Returned(text)) => match model.output(&text) {
                    Ok(output) => FunctionOutcome::Returned(output),
                    Err(message) => FunctionOutcome::Failed(message),
                },
                Some(Answered::Raised(message)) => FunctionOutcome::Failed(message),
                // Nothing came back through the channel at all: a connection function that
                // took no decision of its own produced no decision document, and a handler
                // that never settled is a run that failed ([`Model::unanswered`]).
                None => model.unanswered(),
            }
        }
    };
    finished(outcome, &collected, elapsed)
}

/// The whole run: `outcome`, plus the lines it wrote and the time it spent.
fn finished(
    outcome: FunctionOutcome,
    collected: &Arc<Mutex<Collected>>,
    elapsed: Duration,
) -> FunctionRun {
    let collected = collected.lock().unwrap_or_else(PoisonError::into_inner);
    FunctionRun {
        outcome,
        logs: collected.logs.clone(),
        elapsed,
    }
}

/// What the invocation itself came to, before the latch is read.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Invoked {
    /// The function answered: the latch holds what it came to.
    Settled,
    /// The function returned a promise, so the latch is written by the job that settles it.
    Pending,
    /// The function failed before it could answer.
    Failed(String),
    /// Nothing of the function ran: the engine could not be prepared for it.
    Unavailable(String),
}

/// What the invoker reported the function came to.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Answered {
    /// The JSON text of the value the function returned.
    Returned(String),
    /// The message of what it raised, or of what made its answer unreadable.
    Raised(String),
}

/// Prepare the engine for this run and invoke the code as `model` says, inside one engine
/// context — and report what the invocation came to and how long the function's own work
/// took.
fn invoke(
    ctx: &Ctx<'_>,
    source: &str,
    argument: &str,
    collected: &Arc<Mutex<Collected>>,
    answer: &Arc<Mutex<Option<Answered>>>,
    model: Model,
    environment: &FunctionEnvironment,
) -> (Invoked, Duration) {
    if let Err(reason) = install_console(ctx, collected) {
        return (Invoked::Unavailable(reason), Duration::ZERO);
    }
    // The built-in modules the runtime provides beside the language, which the code loads with
    // `require` ([`super::function_builtin_modules`]). Installed before any of the caller's
    // code is compiled, as the console is, and for both programming models: a connection
    // function's code is code of the same runtime, so it reaches the same built-in modules.
    if let Err(reason) = install_builtin_modules(ctx) {
        return (Invoked::Unavailable(reason), Duration::ZERO);
    }
    match model {
        Model::Handler => invoke_handler(ctx, source, argument, answer, environment),
        Model::ConnectionScript => invoke_script(ctx, source, argument, answer),
    }
}

/// The channel one run's answer is reported through, as a host function the engine can call.
///
/// Passed as an ARGUMENT to this module's own code rather than installed as a global, so the
/// caller's code cannot reach it; the FIRST answer through it is the run's, so a later one
/// changes nothing.
fn settle_channel(answer: &Arc<Mutex<Option<Answered>>>) -> impl Fn(bool, String) + 'static {
    let latched = Arc::clone(answer);
    move |raised: bool, text: String| {
        let mut held = latched.lock().unwrap_or_else(PoisonError::into_inner);
        if held.is_none() {
            *held = Some(if raised {
                Answered::Raised(text)
            } else {
                Answered::Returned(text)
            });
        }
    }
}

/// The document `text` read by the engine's own JSON parser.
///
/// Its caller admits only a document that already parsed as a JSON object, and the text
/// handed here is that document re-rendered, so a failure here is the ENGINE not reading what
/// the host read — never a caller's malformed document, which its caller refuses as the
/// invalid argument it is.
fn parsed<'js>(ctx: &Ctx<'js>, text: &str, what: &str) -> Result<Value<'js>, Invoked> {
    ctx.json_parse(text.to_string())
        .map_err(|error| Invoked::Unavailable(format!("the {what} could not be read: {error}")))
}

/// Compile the code, call its handler over the event object and report what the call came
/// to — the CloudFront function model.
fn invoke_handler(
    ctx: &Ctx<'_>,
    source: &str,
    event: &str,
    answer: &Arc<Mutex<Option<Answered>>>,
    environment: &FunctionEnvironment,
) -> (Invoked, Duration) {
    // Held BEFORE any of the caller's code is compiled, so the invoker this run reads its
    // answer through is this module's own however the code rebinds the global object.
    let invoker = match ctx.eval::<Function<'_>, _>(INVOKER_SOURCE).catch(ctx) {
        Ok(invoker) => invoker,
        Err(caught) => {
            return (
                Invoked::Unavailable(format!("the engine did not start: {caught}")),
                Duration::ZERO,
            )
        }
    };
    let argument = match parsed(ctx, event, "event object") {
        Ok(argument) => argument,
        Err(unavailable) => return (unavailable, Duration::ZERO),
    };

    // From here on the clock is the FUNCTION's: its compile, and the call of its handler.
    let started = Instant::now();
    let handler = if environment.modules {
        // The runtime that loads the code as an ES MODULE: the handler is the module's own
        // rather than a global ([`module_handler`]).
        match module_handler(ctx, source) {
            Ok(handler) => handler,
            Err(invoked) => return (invoked, started.elapsed()),
        }
    } else {
        if let Err(caught) = ctx.eval::<Value<'_>, _>(source).catch(ctx) {
            return (Invoked::Failed(raised_message(&caught)), started.elapsed());
        }
        let Ok(handler) = ctx.globals().get::<_, Function<'_>>(HANDLER_NAME) else {
            return (Invoked::Failed(NO_HANDLER.to_string()), started.elapsed());
        };
        handler
    };
    let settle = Func::from(settle_channel(answer));
    if let Err(caught) = invoker.call::<_, ()>((handler, argument, settle)).catch(ctx) {
        // The invoker reports the code's own raise itself, so reaching here means the run
        // was interrupted out of it — which the latch has already recorded.
        return (Invoked::Failed(raised_message(&caught)), started.elapsed());
    }
    let pending = answer
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_none();
    let invoked = if pending {
        Invoked::Pending
    } else {
        Invoked::Settled
    };
    (invoked, started.elapsed())
}

/// The handler of code loaded as an ES MODULE — the programming model the
/// `cloudfront-js-2.0` runtime runs a function's code under.
///
/// That runtime loads the code as a module, so an `import` of the built-in `cloudfront`
/// module is a statement the code may open with, and the `handler` the code DECLARES is a
/// binding of that module rather than a global: nothing of a module's scope is reachable from
/// outside it, so the module is loaded with the EXPORT of that declared binding appended
/// ([`DECLARED_HANDLER_EXPORT`]) and the handler is read off what it exported. Code that
/// declares no such binding does not compile with that export, and is loaded exactly as it
/// was written instead — so what IT exports is what is called (a module's `default`, or a
/// `handler` it exported itself), and code that exports no handler at all is reported as
/// declaring none, exactly as it is under the script model.
///
/// The compile error reported for code that does not compile is the one the code ITSELF
/// produced, never one the appended export caused: that export is only ever tried first, and
/// the message comes from compiling the code as written.
fn module_handler<'js>(ctx: &Ctx<'js>, source: &str) -> Result<Function<'js>, Invoked> {
    let exported = format!("{source}{DECLARED_HANDLER_EXPORT}");
    let declared = match Module::declare(ctx.clone(), CODE_MODULE_NAME, exported) {
        Ok(declared) => declared,
        Err(_) => {
            // Either the code declares no `handler` binding to export, or it does not
            // compile at all: loading it as written is what tells the two apart, and its own
            // compile error is what a run that cannot compile reports.
            let _ = ctx.catch();
            match Module::declare(ctx.clone(), CODE_MODULE_NAME, source.to_string()).catch(ctx) {
                Ok(declared) => declared,
                Err(caught) => return Err(Invoked::Failed(raised_message(&caught))),
            }
        }
    };
    let (module, settled) = declared
        .eval()
        .catch(ctx)
        .map_err(|caught| Invoked::Failed(raised_message(&caught)))?;
    // A module's body is evaluated through a promise, so a body that RAISED is read off that
    // promise here rather than lost. A body that has not settled is waiting on work nothing
    // of this run drives yet; its declarations are in place either way, so the handler it
    // hoisted is still what the run calls.
    if let Err(caught) = settled.finish::<()>().catch(ctx) {
        if !module_pending(&caught) {
            return Err(Invoked::Failed(raised_message(&caught)));
        }
    }
    for exported in [DECLARED_HANDLER_NAME, MODULE_DEFAULT_EXPORT, HANDLER_NAME] {
        if let Ok(handler) = module.get::<_, Function<'js>>(exported) {
            return Ok(handler);
        }
    }
    Err(Invoked::Failed(NO_HANDLER.to_string()))
}

/// Whether `caught` is the engine saying a module's evaluation has not settled, which is not
/// a failure of the code.
fn module_pending(caught: &::rquickjs::CaughtError<'_>) -> bool {
    matches!(
        caught,
        ::rquickjs::CaughtError::Error(::rquickjs::Error::WouldBlock)
    )
}

/// The name the code's own module is loaded under, which is the base an `import` inside it
/// resolves against.
const CODE_MODULE_NAME: &str = "cloudfront-function";

/// The export appended to code loaded as a module, which hands out the `handler` that code
/// DECLARES ([`module_handler`]). The name is this module's own, so it cannot collide with an
/// export the code wrote.
const DECLARED_HANDLER_EXPORT: &str = "\n;export { handler as __cloudfrontDeclaredHandler };\n";

/// The name [`DECLARED_HANDLER_EXPORT`] exports the declared handler under.
const DECLARED_HANDLER_NAME: &str = "__cloudfrontDeclaredHandler";

/// The export a module's `export default` writes, which is where a module that exports its
/// handler rather than declaring one carries it.
const MODULE_DEFAULT_EXPORT: &str = "default";

/// How an `import` specifier is resolved for a run: to the ONE built-in module this runtime
/// provides, and to nothing else.
///
/// A specifier naming any other module is refused with the engine's own resolution failure,
/// which names what this runtime provides — so no specifier is ever looked for on a host
/// path.
#[derive(Debug, Clone, Copy)]
struct ProvidedResolver;

impl Resolver for ProvidedResolver {
    fn resolve<'js>(
        &mut self,
        _ctx: &Ctx<'js>,
        base: &str,
        name: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> ::rquickjs::Result<String> {
        if name == CLOUDFRONT_MODULE {
            return Ok(name.to_string());
        }
        Err(::rquickjs::Error::new_resolving_message(
            base.to_string(),
            name.to_string(),
            format!("the only module this runtime provides is '{CLOUDFRONT_MODULE}'"),
        ))
    }
}

/// How the built-in module is loaded: from the source this run carries for it, which holds
/// the key value store the function's own association resolved to. No path is opened.
#[derive(Debug, Clone)]
struct ProvidedLoader {
    /// The source the `cloudfront` module is declared from for this run.
    cloudfront: String,
}

impl Loader for ProvidedLoader {
    fn load<'js>(
        &mut self,
        ctx: &Ctx<'js>,
        path: &str,
        _attributes: Option<ImportAttributes<'js>>,
    ) -> ::rquickjs::Result<Module<'js>> {
        if path != CLOUDFRONT_MODULE {
            return Err(::rquickjs::Error::new_loading(path.to_string()));
        }
        Module::declare(ctx.clone(), path.to_string(), self.cloudfront.clone())
    }
}

/// Put the connection in scope, run the code over it and report what it decided — the
/// connection function model.
///
/// A connection function is code that runs over the connection CloudFront is deciding about:
/// this module puts that connection in scope before any of the caller's code is compiled —
/// the connection object the request carried, carrying the two decisions the service lets code
/// take on it, `allow()` and `deny()` — and TAKING one of them is what answers the run, so the
/// result reports the connection STATUS that decision set and the custom log data it carried
/// ([`CONNECTION_SOURCE`]).
///
/// The code reaches that connection the way the runtime hands it over: as the global
/// `connection` its body reads, and as the argument of the function its code DECLARES — under
/// the name the runtime names, or as the single function that code declared
/// ([`DECLARED_SOURCE`]), since the function a connection function declares is the one the
/// runtime calls. So the code runs first, and the function it declared is then called with the
/// connection object, through the one invoker this module calls a handler through
/// ([`INVOKER_SOURCE`]): a raise inside that function is reported exactly as a raise in the
/// code's own body is, and a function that comes back with a RESULT states its decision that
/// way ([`connection_decision_output`]). The channel the answer travels through keeps the
/// FIRST answer, so the decision the code took stands over whatever it then returned.
///
/// Code that raises reports the raise; code that decided nothing produced no decision.
fn invoke_script(
    ctx: &Ctx<'_>,
    source: &str,
    connection_object: &str,
    answer: &Arc<Mutex<Option<Answered>>>,
) -> (Invoked, Duration) {
    // Held BEFORE any of the caller's code is compiled, for the reason the handler model's
    // invoker is: what a decision does is this module's own however the code rebinds the
    // global object, and the channel it answers through is unreachable from that code.
    let prepare = match ctx.eval::<Function<'_>, _>(CONNECTION_SOURCE).catch(ctx) {
        Ok(prepare) => prepare,
        Err(caught) => {
            return (
                Invoked::Unavailable(format!("the engine did not start: {caught}")),
                Duration::ZERO,
            )
        }
    };
    let invoker = match ctx.eval::<Function<'_>, _>(INVOKER_SOURCE).catch(ctx) {
        Ok(invoker) => invoker,
        Err(caught) => {
            return (
                Invoked::Unavailable(format!("the engine did not start: {caught}")),
                Duration::ZERO,
            )
        }
    };
    let connection = match parsed(ctx, connection_object, "connection object") {
        Ok(connection) => connection,
        Err(unavailable) => return (unavailable, Duration::ZERO),
    };
    let settle = Func::from(settle_channel(answer));
    if let Err(caught) = prepare
        .call::<_, ()>((
            connection.clone(),
            settle,
            CONNECTION_STATUS_ALLOWED,
            CONNECTION_STATUS_DENIED,
        ))
        .catch(ctx)
    {
        return (
            Invoked::Unavailable(format!("the connection could not be put in scope: {caught}")),
            Duration::ZERO,
        );
    }

    // What the code DECLARED, read once the code has run: prepared before any of it is
    // compiled, so the globals it compares against are this module's own and not the code's.
    let finder = match ctx.eval::<Function<'_>, _>(DECLARED_SOURCE).catch(ctx) {
        Ok(finder) => finder,
        Err(caught) => {
            return (
                Invoked::Unavailable(format!("the engine did not start: {caught}")),
                Duration::ZERO,
            )
        }
    };

    // From here on the clock is the FUNCTION's: compiling and running its code IS the
    // invocation.
    let started = Instant::now();
    let declared = match ctx.eval::<Value<'_>, _>(source).catch(ctx) {
        // The code's own value, where it IS a function: code whose body is the function it
        // declares has declared it that way.
        Ok(value) if value.is_function() => value,
        // Otherwise the function the code DECLARED, which is what the runtime calls
        // ([`DECLARED_SOURCE`]).
        Ok(_) => match finder.call::<_, Value<'_>>(()).catch(ctx) {
            Ok(declared) => declared,
            Err(caught) => return (Invoked::Failed(raised_message(&caught)), started.elapsed()),
        },
        Err(caught) => return (Invoked::Failed(raised_message(&caught)), started.elapsed()),
    };
    // The handler form: code that has not decided in its own body may have declared the
    // handler that decides, which is called with the connection object it decides about.
    if answer
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_none()
    {
        if let Some(handler) = declared.into_function() {
            let settle = Func::from(settle_channel(answer));
            if let Err(caught) = invoker
                .call::<_, ()>((handler, connection, settle))
                .catch(ctx)
            {
                // The invoker reports the code's own raise itself, so reaching here means the
                // run was interrupted out of it — which the latch has already recorded.
                return (Invoked::Failed(raised_message(&caught)), started.elapsed());
            }
        }
    }
    let pending = answer
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_none();
    // Code that has not decided yet may have queued the work that decides for it, so the run
    // is reported as pending and the jobs it queued are drained before its answer is read.
    let invoked = if pending {
        Invoked::Pending
    } else {
        Invoked::Settled
    };
    (invoked, started.elapsed())
}

/// The code that reads back WHICH function a connection function's code declared.
///
/// It is prepared before any of the caller's code is compiled: it records the globals that
/// exist then, and the function it answers afterwards is one the CODE declared — the one the
/// runtime names (`handler`) where the code declares that name, and otherwise the single
/// function the code declared, which is the function it has to run. Code that declared no
/// function, or more than one under names the runtime does not name, has declared no handler
/// and answers `null`: there is nothing a caller said to call.
///
/// An expression rather than a global, for the reason [`INVOKER_SOURCE`] is one.
const DECLARED_SOURCE: &str = r#"
(function () {
    const before = Object.create(null);
    for (const key of Object.getOwnPropertyNames(globalThis)) {
        before[key] = true;
    }
    return function () {
        if (typeof globalThis.handler === "function") {
            return globalThis.handler;
        }
        let found = null;
        let declared = 0;
        for (const key of Object.getOwnPropertyNames(globalThis)) {
            if (before[key] === true) {
                continue;
            }
            if (typeof globalThis[key] === "function") {
                found = globalThis[key];
                declared = declared + 1;
            }
        }
        return declared === 1 ? found : null;
    };
})()
"#;

/// Run the engine's pending jobs until the returned promise settles, the queue empties, or a
/// bound of this run ends it.
///
/// The engine drains its own queue ([`::rquickjs::Ctx::drain_jobs`]), and the bounds of the
/// run hold inside that drain: the interrupt handler installed for this run is asked while a
/// job runs, so a promise chain with no end is stopped by the step and wall-clock budget. A
/// job that ended on an exception nothing in the function handled leaves the promise
/// unsettled, which the latch then reports.
fn drain_jobs(context: &Context, bounds: &Arc<Bounds>) {
    if bounds.stop_if_due() {
        return;
    }
    let _ = context.with(|ctx| ctx.drain_jobs());
}

/// The result `TestResult$FunctionOutput` carries for a function that returned `text`: the
/// event object it came back with, under the member its own shape names.
///
/// "The event object returned by the function" is a request or a response, and a response
/// object is the one carrying [`RESPONSE_STATUS_MEMBER`] — so which member the returned
/// object travels under is decided by the object itself, and which members that object itself
/// states is decided by the STRUCTURE of the event object rather than by what one run chose to
/// put a value in: the reported object carries every map member the structure defines on its
/// kind ([`REQUEST_OBJECT_MAP_MEMBERS`], [`RESPONSE_OBJECT_MAP_MEMBERS`]), as the empty map
/// where the run stated none, so a client reading one of them finds it on every result rather
/// than having to tell a run that set no cookie from an object without the member.
///
/// Everything the run DID state is reported as the engine rendered it — the completed document
/// is that text with the members it does not state appended ([`completed_event_object`]) rather
/// than a re-rendering of it — so what a caller reads is still the object the function
/// returned.
fn event_output(text: &str) -> Result<String, String> {
    let Ok(returned) = ::serde_json::from_str::<Json>(text) else {
        return Err(RETURNED_UNREADABLE.to_string());
    };
    let Json::Object(members) = returned else {
        return Err(RETURNED_NO_EVENT_OBJECT.to_string());
    };
    let (member, defined) = if members.contains_key(RESPONSE_STATUS_MEMBER) {
        (OUTPUT_RESPONSE_MEMBER, &RESPONSE_OBJECT_MAP_MEMBERS[..])
    } else {
        (OUTPUT_REQUEST_MEMBER, &REQUEST_OBJECT_MAP_MEMBERS[..])
    };
    let object = completed_event_object(text, &members, defined);
    let output = format!("{{\"{member}\":{object}}}");
    if output.len() > MAX_OUTPUT_BYTES {
        return Err(format!(
            "The function returned an event object of {} bytes, and at most \
             {MAX_OUTPUT_BYTES} bytes are allowed",
            output.len()
        ));
    }
    Ok(output)
}

/// The document `text` (the object a run returned, as the engine rendered it) with every
/// member `defined` names PRESENT: the ones the run stated as it rendered them, and the empty
/// map ([`EMPTY_MAP`]) for each one it stated no value for.
///
/// The members the run stated are not re-rendered, so a reported event object states exactly
/// the values the function returned: the ones it did not state are appended before the brace
/// the document ends in, which is where a JSON object's members end.
fn completed_event_object(text: &str, stated: &Map<String, Json>, defined: &[&str]) -> String {
    let rendered = text.trim_end();
    let missing: Vec<&str> = defined
        .iter()
        .copied()
        .filter(|member| !stated.contains_key(*member))
        .collect();
    if missing.is_empty() {
        return rendered.to_string();
    }
    // Its caller admits only a document that parsed as a JSON object, and such a document ends
    // in the closing brace of that object — but the completed document is built from the text
    // rather than from the parse, so a document that somehow ends elsewhere is reported as the
    // run rendered it instead of being spliced into something that is no object at all.
    let Some(members) = rendered.strip_suffix(OBJECT_CLOSE) else {
        return rendered.to_string();
    };
    let mut completed = String::from(members);
    for (appended, member) in missing.into_iter().enumerate() {
        if appended > 0 || !stated.is_empty() {
            completed.push(',');
        }
        completed.push('"');
        completed.push_str(member);
        completed.push_str("\":");
        completed.push_str(EMPTY_MAP);
    }
    completed.push(OBJECT_CLOSE);
    completed
}

/// The result `ConnectionFunctionTestResult$ConnectionFunctionOutput` carries for a
/// connection function whose run answered with `text` (the JSON the engine rendered that
/// answer as).
///
/// "The connection function output" is the connection function's RESULT: the DECISION the code
/// took about the connection it was run over — the connection status it set
/// ([`CONNECTION_STATUS_MEMBER`]) and the custom log data it was taken with
/// ([`CUSTOM_LOG_DATA_MEMBER`]) — and never the connection object the request carried, which
/// is the test's INPUT. Both members are reported on every decision, the custom log data as
/// the empty string where the code attached none, so a client reading either one finds it.
///
/// A run answers either by taking a decision on the connection in scope, which settles that
/// document itself ([`CONNECTION_SOURCE`]), or by coming back with a result stating the status
/// — and an answer that states no status at all is a run that took no decision, which has no
/// result document to report ([`EMPTY_EVENT_OBJECT`]). A document past what this operation's
/// documents carry ([`MAX_OUTPUT_BYTES`]) is the run failing, as an event object past it is.
fn connection_decision_output(text: &str) -> Result<String, String> {
    let Ok(Json::Object(answered)) = ::serde_json::from_str::<Json>(text) else {
        return Ok(EMPTY_EVENT_OBJECT.to_string());
    };
    let Some(status) = answered
        .get(CONNECTION_STATUS_MEMBER)
        .and_then(Json::as_str)
        .filter(|status| !status.is_empty())
    else {
        return Ok(EMPTY_EVENT_OBJECT.to_string());
    };
    let log_data = answered
        .get(CUSTOM_LOG_DATA_MEMBER)
        .and_then(Json::as_str)
        .unwrap_or_default();
    let document = Json::Object(Map::from_iter([
        (
            CONNECTION_STATUS_MEMBER.to_string(),
            Json::String(status.to_string()),
        ),
        (
            CUSTOM_LOG_DATA_MEMBER.to_string(),
            Json::String(log_data.to_string()),
        ),
    ]))
    .to_string();
    if document.len() > MAX_OUTPUT_BYTES {
        return Err(format!(
            "The function answered with a connection decision of {} bytes, and at most \
             {MAX_OUTPUT_BYTES} bytes are allowed",
            document.len()
        ));
    }
    Ok(document)
}

/// The message a raise carries: the account the ENGINE gives of what was raised.
///
/// A JavaScript error stringifies as its NAME and its message joined by `": "`
/// (`Error.prototype.toString`), and the name is what tells a caller which KIND of failure
/// the run had — a `SyntaxError` from code that does not parse is a different answer from an
/// error the code threw itself — so the name is reported beside the message WHERE IT NAMES
/// that kind. The name [`GENERIC_ERROR_NAME`] names none: it is the label the sentence every
/// reported failure opens with already ends in ([`FUNCTION_FAILED_SENTENCE`]), so an error
/// carrying it contributes only its message and the label is not said twice. An error
/// carrying only one of the two halves is reported as that one, and a raised value that is no
/// error object at all as the engine renders that value.
fn raised_message(caught: &::rquickjs::CaughtError<'_>) -> String {
    match caught {
        ::rquickjs::CaughtError::Exception(exception) => {
            let message = exception.message().unwrap_or_default();
            let name = exception
                .get::<_, Option<String>>("name")
                .ok()
                .flatten()
                .unwrap_or_default();
            match (name.trim(), message.trim()) {
                ("", "") => exception.to_string(),
                ("", message) => message.to_string(),
                (name, "") => name.to_string(),
                (GENERIC_ERROR_NAME, message) => message.to_string(),
                (name, message) => format!("{name}: {message}"),
            }
        }
        other => other.to_string(),
    }
}

/// The name a JavaScript error carries when it names no KIND of failure — the base `Error`
/// constructor's own name, which is also the label [`FUNCTION_FAILED_SENTENCE`] ends in. A
/// failure reported under this name is reported by its message alone, so the label the
/// sentence already states is not repeated inside the variable part.
const GENERIC_ERROR_NAME: &str = "Error";

/// The error message reported for code that is not text at all, so no engine can read it.
const NOT_TEXT: &str = "The function code is not valid UTF-8 text, so it cannot be compiled.";

/// The error message reported for code that compiles but declares no handler to call.
const NO_HANDLER: &str = "The function code does not declare a handler function.";

/// The error message reported for a function whose returned promise never settled, so the
/// run produced no event object.
const UNSETTLED: &str =
    "The function returned a promise that did not settle, so it produced no event object.";

/// The error message reported for a returned value the engine could not render as JSON.
const RETURNED_UNREADABLE: &str = "The function returned a value that is not valid JSON.";

/// The error message reported for a returned value that is not an event object at all.
const RETURNED_NO_EVENT_OBJECT: &str =
    "The function did not return an event object: a function must return the request or the \
     response object.";

/// The log lines one run wrote, under this module's ceilings.
#[derive(Debug, Default)]
struct Collected {
    logs: Vec<String>,
}

impl Collected {
    /// Record one line, under the count and length ceilings, cut on a character boundary so
    /// a capped line is still a string.
    ///
    /// What is KEPT is what is allocated: an oversized line is copied from its retained
    /// prefix rather than copied whole and then shortened, because shortening a `String`
    /// lowers its length and keeps its allocation — a run's own lines are the guest's bytes,
    /// so holding one at the size the guest wrote it would make the ceiling bound what is
    /// reported and not what this process holds.
    fn log(&mut self, message: &str) {
        if self.logs.len() >= MAX_LOG_ENTRIES {
            return;
        }
        let kept = if message.len() > MAX_LOG_ENTRY_BYTES {
            &message[..boundary_at_or_below(message, MAX_LOG_ENTRY_BYTES)]
        } else {
            message
        };
        self.logs.push(kept.to_string());
    }
}

/// The largest byte index at or below `limit` that `text` can be cut at.
fn boundary_at_or_below(text: &str, limit: usize) -> usize {
    text.char_indices()
        .map(|(index, _)| index)
        .take_while(|index| *index <= limit)
        .last()
        .unwrap_or_default()
}

/// Install the console the function logs through: ONE host function, which only appends to
/// this run's captured lines, and the console written over it.
///
/// That host function is the only one the running code can reach, and the console source
/// deletes its global binding once it holds it, so the raw writer is reachable from nothing
/// but the console's own closure.
fn install_console(ctx: &Ctx<'_>, collected: &Arc<Mutex<Collected>>) -> Result<(), String> {
    let logged = Arc::clone(collected);
    ctx.globals()
        .set(
            HOST_LOG_NAME,
            Func::from(move |message: String| {
                logged
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .log(&message);
            }),
        )
        .map_err(|error| format!("the console could not be installed: {error}"))?;
    ctx.eval::<Value<'_>, _>(CONSOLE_SOURCE)
        .catch(ctx)
        .map(|_| ())
        .map_err(|caught| format!("the console could not be installed: {caught}"))
}

/// The global the console's writer is handed to the engine as, and which
/// [`CONSOLE_SOURCE`] removes again.
const HOST_LOG_NAME: &str = "__cfHostLog";

/// The console a CloudFront function writes its log lines through: `console.log` and its
/// neighbours, each rendering its arguments the way the engine renders a value and handing
/// the line to the host writer.
const CONSOLE_SOURCE: &str = r#"
(function () {
    var hostLog = globalThis.__cfHostLog;
    delete globalThis.__cfHostLog;
    var rendered = function (value) {
        if (typeof value === "string") { return value; }
        if (value instanceof Error) { return String(value); }
        try {
            var text = JSON.stringify(value);
            return text === undefined ? String(value) : text;
        } catch (error) {
            return String(value);
        }
    };
    var write = function () {
        hostLog(Array.prototype.map.call(arguments, rendered).join(" "));
    };
    globalThis.console = { log: write, info: write, debug: write, warn: write, error: write };
})()
"#;

/// The invoker: the ONE thing that calls the function's handler and reports what it came to,
/// over the channel it is handed.
///
/// It is an expression rather than a global, so the caller's code can neither read it nor
/// replace it, and it captures `JSON.stringify` and `String` before any of that code runs, so
/// code that rebinds either cannot change how its own answer is rendered. A handler that
/// returned a promise reports through the same channel when that promise settles.
///
/// A raise is described by the account the error itself carries: its `message`, preceded by
/// its `name` only where that name names the KIND of failure, so the kind reaches the caller
/// beside its wording while the generic error label is not repeated inside the variable part
/// of a reported message ([`FUNCTION_FAILED_SENTENCE`], [`GENERIC_ERROR_NAME`]). A raised
/// value that is no error object is described as the engine renders it (`String(value)`), and
/// a value whose conversion itself fails by one fixed sentence.
const INVOKER_SOURCE: &str = r#"
(function () {
    const stringify = JSON.stringify;
    const toText = String;
    const genericName = toText(Error.prototype.name);
    const described = function (error) {
        try {
            const held = error === null || error === undefined;
            const name = held ? null : error.name;
            const message = held ? null : error.message;
            const named = name === undefined || name === null ? "" : toText(name);
            const said = message === undefined || message === null ? "" : toText(message);
            if (said.length > 0) {
                if (named.length > 0 && named !== genericName) {
                    return named + ": " + said;
                }
                return said;
            }
            if (named.length > 0) {
                return named;
            }
        } catch (ignored) { }
        try {
            const text = toText(error);
            if (text !== undefined && text !== null && text.length > 0) {
                return text;
            }
        } catch (ignored) { }
        return "The function raised a value that cannot be read.";
    };
    return function (handler, event, settle) {
        const returned = function (value) {
            let text;
            try {
                text = stringify(value);
            } catch (error) {
                settle(true, described(error));
                return;
            }
            settle(false, text === undefined ? "null" : text);
        };
        let value;
        try {
            value = handler(event);
        } catch (error) {
            settle(true, described(error));
            return;
        }
        if (value !== null && typeof value === "object" && typeof value.then === "function") {
            try {
                value.then(returned, function (error) { settle(true, described(error)); });
            } catch (error) {
                settle(true, described(error));
            }
            return;
        }
        returned(value);
    };
})()
"#;

/// The code that puts the connection in scope: it installs the two DECISIONS the service lets
/// a connection function take — `allow()`, which states that the connection may proceed, and
/// `deny()`, which states that it may not — on the connection object the request carried, and
/// binds that object as the global `connection` the code reads.
///
/// Taking a decision ANSWERS the run with the connection function's RESULT document: the
/// connection status that decision set ([`CONNECTION_STATUS_ALLOWED`] or
/// [`CONNECTION_STATUS_DENIED`], handed in by the host rather than spelled here) and the
/// CUSTOM LOG DATA the decision carried — the text the code passed to it, and the empty string
/// where it passed none. Its two members are the ones the result is reported under
/// ([`CONNECTION_STATUS_MEMBER`] and [`CUSTOM_LOG_DATA_MEMBER`], which
/// [`connection_decision_output`] reads the answer back through). So what a caller reads is the
/// decision, never the connection the decision was taken on: a run that allowed a connection
/// and a run that denied the same one report different documents, and a client reading the
/// status can tell a deny-by-default function from an allowing one.
///
/// The decisions are installed on the connection object the request carried, which is the one
/// the code decides about and the one the handler it declares is called with.
///
/// An expression rather than a global, for the reason [`INVOKER_SOURCE`] is one: the caller's
/// code can neither read it nor replace it, and it captures `JSON.stringify` and `String`
/// before any of that code runs, so code that rebinds either cannot change how the decision is
/// rendered. The decisions report through the channel they are handed, which the caller's code
/// cannot reach. They are defined as NON-ENUMERABLE members, so nothing of this emulator's own
/// is added to the connection a function walks.
const CONNECTION_SOURCE: &str = r#"
(function () {
    const stringify = JSON.stringify;
    const toText = String;
    return function (connection, settle, allowed, denied) {
        const decision = function (status) {
            return function (customLogData) {
                let text;
                try {
                    text = stringify({
                        connectionStatus: status,
                        customLogData: customLogData === undefined || customLogData === null
                            ? ""
                            : toText(customLogData)
                    });
                } catch (error) {
                    settle(true, toText(error));
                    return;
                }
                settle(false, text === undefined ? "null" : text);
            };
        };
        const install = function (object) {
            Object.defineProperty(object, "allow", {
                enumerable: false,
                value: decision(allowed)
            });
            Object.defineProperty(object, "deny", {
                enumerable: false,
                value: decision(denied)
            });
        };
        install(connection);
        globalThis.connection = connection;
    };
})()
"#;

/// The connection STATUS the result reports for a connection a function ALLOWED: the status
/// of a connection the decision `allow()` let proceed.
///
/// `ConnectionFunctionTestResult$ConnectionFunctionOutput` is a plain string the model states
/// no structure for, so the two statuses are spelled out here once, as the words the decisions
/// they name are spelled with: a connection a function allowed is ALLOWED, and one it denied
/// is [`CONNECTION_STATUS_DENIED`].
pub const CONNECTION_STATUS_ALLOWED: &str = "ALLOWED";

/// The connection STATUS the result reports for a connection a function DENIED: the status of
/// a connection the decision `deny()` refused, the counterpart of
/// [`CONNECTION_STATUS_ALLOWED`].
pub const CONNECTION_STATUS_DENIED: &str = "DENIED";

/// The member of a connection function's result document that carries the decision taken on
/// the connection.
pub const CONNECTION_STATUS_MEMBER: &str = "connectionStatus";

/// The member of a connection function's result document that carries the custom log data the
/// decision was taken with — the empty string where the code attached none.
pub const CUSTOM_LOG_DATA_MEMBER: &str = "customLogData";

/// The run's budget, as the engine's interrupt handler spends it, and the latch that says
/// which bound ended the run.
#[derive(Debug)]
struct Bounds {
    /// When the run must be over.
    deadline: Instant,
    /// How many engine checks this budget started with, which a breach reports.
    budget: u64,
    /// How many engine checks are left.
    checks: AtomicU64,
    /// Set once the clock ran out.
    timed_out: AtomicBool,
    /// Set once the checks ran out.
    steps_spent: AtomicBool,
}

impl Bounds {
    /// A budget starting now, of the checks and the clock one run is held to.
    fn new() -> Self {
        Self::with_budget(RUN_ENGINE_CHECKS)
    }

    /// A budget of `budget` checks starting now — the one constructor, so a budget small
    /// enough to spend in a test is spent through exactly the path a run's is.
    fn with_budget(budget: u64) -> Self {
        Self {
            deadline: Instant::now() + RUN_WALL_CLOCK,
            budget,
            checks: AtomicU64::new(budget),
            timed_out: AtomicBool::new(false),
            steps_spent: AtomicBool::new(false),
        }
    }

    /// Whether the run is over, asked by the engine as it works: the latch first, then the
    /// clock, then the step budget. Each answer latches, so the breach survives code that
    /// catches the exception the engine raises — and a spent budget STAYS spent: the count is
    /// decremented without underflowing, so however many times the engine asks after the
    /// budget ran out, the answer is still "over".
    fn spent(&self) -> bool {
        if self.steps_spent.load(Ordering::Relaxed) {
            return true;
        }
        if self.stop_if_due() {
            return true;
        }
        // `try_update` answers the count as it stood BEFORE this check spent a step, so a
        // `before` of one is the check that spends the last of the budget.
        let before = self
            .checks
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |left| {
                Some(left.saturating_sub(1))
            })
            .unwrap_or_default();
        if before <= 1 {
            self.steps_spent.store(true, Ordering::Relaxed);
            return true;
        }
        false
    }

    /// Whether the run's clock has run out, latching it when it has. Read by the host where
    /// the engine is not running code of its own, so a run is stopped between jobs as well
    /// as inside one.
    fn stop_if_due(&self) -> bool {
        if Instant::now() >= self.deadline {
            self.timed_out.store(true, Ordering::Relaxed);
            return true;
        }
        false
    }

    /// What the breached bound is reported as, or `None` when none was breached.
    fn breach(&self) -> Option<String> {
        if self.timed_out.load(Ordering::Relaxed) {
            return Some(format!(
                "The function was stopped after {} seconds without returning.",
                RUN_WALL_CLOCK.as_secs()
            ));
        }
        if self.steps_spent.load(Ordering::Relaxed) {
            return Some(format!(
                "The function was stopped after {} engine steps without returning.",
                self.budget
            ));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::Bounds;

    /// The step budget is what stops code the clock has not caught, so it has to STAY spent:
    /// the engine keeps asking after a bound has been breached (every later check, and every
    /// job of a drained queue), and an answer of "keep going" there would hand the run its
    /// budget again. Asserted over a budget small enough that the clock cannot be what ends
    /// it, so what the run reports is the STEP bound on every machine.
    #[test]
    fn a_spent_step_budget_stays_spent() {
        const BUDGET: u64 = 8;

        let bounds = Bounds::with_budget(BUDGET);
        for step in 1..BUDGET {
            assert!(
                !bounds.spent(),
                "step {step}: a budget of {BUDGET} must not be spent yet"
            );
        }
        for step in BUDGET..(BUDGET + 1_000) {
            assert!(
                bounds.spent(),
                "step {step}: expected a spent budget to leave the run over"
            );
        }
        assert_eq!(
            bounds.breach(),
            Some(format!(
                "The function was stopped after {BUDGET} engine steps without returning."
            )),
            "a spent step budget is what the run reports"
        );
    }
}
