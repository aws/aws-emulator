// SPDX-License-Identifier: CC0-1.0

//! The Apache Flink JOB an application's code package defines, as the package itself names it.
//!
//! # The rule this module implements
//!
//! An application's `ApplicationCodeConfiguration` carries "the code that defines the Apache
//! Flink application" (`ApplicationCodeConfiguration$CodeContent`), and the job that code
//! defines carries the NAME the package gives it: Apache Flink takes a job's name from the
//! `pipeline.name` option the program sets, or from the name the program passes to its
//! execution environment's `execute` call. The job's own log events are about that job, so
//! they name it ([`super::application_logs`]) — two packages of one application therefore
//! write lines naming two different jobs, and a client that reads the log to tell which
//! package is running reads the package's own name there rather than the application's.
//!
//! So the name is READ OUT OF the package the application runs, never chosen for it: this
//! module fetches the package the stored code configuration points at and answers the name
//! that package declares, and nothing at all for a package that declares none.
//!
//! # What is read, and what is not
//!
//! The package is read through the tree's one object read
//! ([`::service_common::s3_object_read::read_object`]) over the emulator's own in-process
//! transport, at the bucket, key and object VERSION the stored code location names — so an
//! update that re-points the application at another version of the same object is read as that
//! version, and nothing outside this process is reached. The read is bounded
//! ([`MAX_PACKAGE_BYTES`]), and a `ZIPFILE` package is opened as the archive it is and its
//! entries read as the sources they are, bounded the same way ([`MAX_PACKAGE_ENTRIES`],
//! [`MAX_ENTRY_BYTES`]).
//!
//! Nothing here RUNS the package: what is taken from it is the one declaration that names the
//! job, and no behaviour of the program is inferred from its text.
//!
//! # What this is, and what it is not
//!
//! The search is a deliberate, bounded HEURISTIC over the two declarations Apache Flink itself
//! names a job by, not a parser of the language the program is written in: it builds no syntax
//! tree, evaluates nothing, and resolves a name bound to a literal only where the binding is
//! written in the one form every language binding shares. A program whose job name is not
//! reachable without RUNNING it — computed, read from an argument, fetched from a property —
//! declares nothing this read can see, and that is the answer it gives: `None`, on which the
//! caller falls back to the application's own name ([`super::application_logs`]). That
//! fallback, rather than a guess, is what keeps an unreadable package from turning into a job
//! name nothing declared.

use std::io::Read;

use ::smithy_server_runtime::EmbeddedEmulator;

use crate::ops::types::CodeContentDescription;

/// How much of a code package is read before the job it defines is looked for.
///
/// An EMULATOR bound, not an AWS quota: the declaration that names the job is at the head of a
/// program, and a package larger than this is left unread rather than buffered whole — the
/// application still runs, and its lines name the job the application itself names.
const MAX_PACKAGE_BYTES: usize = 1 << 20;

/// How many entries of a `ZIPFILE` package are read, and how many bytes of each. The same
/// bound, applied per entry, so one archive cannot make this read unbounded however it is laid
/// out.
const MAX_PACKAGE_ENTRIES: usize = 64;
const MAX_ENTRY_BYTES: u64 = 256 * 1024;

/// The longest job name taken from a package: Apache Flink's job name is a label carried in
/// every line the job writes, so a value past this length is not one.
const MAX_JOB_NAME: usize = 256;

/// How many candidate declarations of one source are examined.
///
/// An EMULATOR bound: a program declares its job once, near where it submits it, so the search
/// looks at the first few candidates and no further — a package carrying thousands of
/// look-alike fragments cannot make this read grow with the square of its size.
const MAX_DECLARATIONS: usize = 8;

/// The Apache Flink configuration option a program names its job with: `pipeline.name` is "the
/// job name used for printing and logging", so a package that sets it has named the job it
/// defines.
const PIPELINE_NAME_OPTION: &str = "pipeline.name";

/// The execution-environment calls a program passes its job's name to: Apache Flink's
/// `execute(jobName)` — and its asynchronous form — "run the program" under the name given.
/// Spelled as each language binding spells it.
const EXECUTE_CALLS: [&str; 3] = ["execute(", "execute_async(", "executeAsync("];

/// The name the code package `code` points at declares for the job it defines, or `None` when
/// no package can be read or the package declares no name.
///
/// Call it with NO state guard held — it awaits.
pub async fn job_name_declared_by_package(
    callback: &EmbeddedEmulator,
    region: &str,
    code: Option<&CodeContentDescription>,
) -> Option<String> {
    let code = code?;
    // Code the creator supplied inline IS the program, so it is read where it is.
    if let Some(declared) = code
        .text_content
        .as_deref()
        .and_then(declared_job_name_in_source)
    {
        return Some(declared);
    }
    let location = code.s3_application_code_location_description.as_ref()?;
    let bucket = ::service_common::arn::resource(&location.bucket_arn)?;
    let read = ::service_common::s3_object_read::read_object(
        callback,
        region,
        bucket,
        &location.file_key,
        location.object_version.as_deref(),
        MAX_PACKAGE_BYTES,
    )
    .await;
    let ::service_common::s3_object_read::ObjectRead::Served(bytes) = read else {
        // Every other answer establishes that this package cannot be read: the job it defines
        // is then named by nothing, which is what `None` says.
        return None;
    };
    declared_job_name_in_package(&bytes)
}

/// The job name the package `bytes` holds declares, over every source that package is made of.
fn declared_job_name_in_package(bytes: &[u8]) -> Option<String> {
    package_sources(bytes)
        .iter()
        .find_map(|source| declared_job_name_in_source(source))
}

/// The sources one package holds: the entries of an archive, or the package itself for a
/// package that is not one.
///
/// A `ZIPFILE` package is an archive of the program's files, so the sources are its entries; a
/// `PLAINTEXT` package staged as an object is the program itself. Read as text, lossily: a
/// byte sequence that is not text declares no name and is simply searched in vain.
fn package_sources(bytes: &[u8]) -> Vec<String> {
    let Ok(mut archive) = ::zip::ZipArchive::new(::std::io::Cursor::new(bytes)) else {
        return vec![String::from_utf8_lossy(bytes).into_owned()];
    };
    let mut sources = Vec::new();
    for index in 0..archive.len().min(MAX_PACKAGE_ENTRIES) {
        let Ok(entry) = archive.by_index(index) else {
            continue;
        };
        if !entry.is_file() {
            continue;
        }
        let mut held = Vec::new();
        if entry.take(MAX_ENTRY_BYTES).read_to_end(&mut held).is_ok() {
            sources.push(String::from_utf8_lossy(&held).into_owned());
        }
    }
    sources
}

/// The job name `source` declares, by either of the two ways a program names its job.
pub fn declared_job_name_in_source(source: &str) -> Option<String> {
    name_set_for_option(source, PIPELINE_NAME_OPTION)
        .or_else(|| name_passed_to_execute(source))
        .filter(|name| !name.is_empty() && name.len() <= MAX_JOB_NAME)
}

/// The value `source` sets the configuration option `option` to, wherever it sets it — as a
/// call that passes the option and its value, or as a line of a configuration file that assigns
/// one.
fn name_set_for_option(source: &str, option: &str) -> Option<String> {
    source
        .match_indices(option)
        .take(MAX_DECLARATIONS)
        .find_map(|(at, _)| {
            let rest = source[at + option.len()..].trim_start_matches(['"', '\'']);
            let rest = rest.trim_start();
            let rest = rest.strip_prefix([',', ':', '=']).unwrap_or(rest);
            value_at(rest.trim_start(), source)
        })
}

/// The name `source` passes to an execution-environment `execute` call, for the first such call
/// that names one.
fn name_passed_to_execute(source: &str) -> Option<String> {
    EXECUTE_CALLS.iter().find_map(|call| {
        source
            .match_indices(call)
            .take(MAX_DECLARATIONS)
            .find_map(|(at, _)| value_at(source[at + call.len()..].trim_start(), source))
    })
}

/// The value written at the head of `rest`: a string literal as it stands, the literal
/// `source` assigns to it for a value written as the name of one, and the value itself for a
/// configuration line that states one plainly.
///
/// A value that is none of those — an expression, a call, an empty argument list — names
/// nothing that can be read without running the program, so it answers `None`.
fn value_at(rest: &str, source: &str) -> Option<String> {
    let mut characters = rest.chars();
    let opening = characters.next()?;
    if opening == '"' || opening == '\'' {
        let literal: String = characters
            .take_while(|character| *character != opening)
            .collect();
        return (!literal.is_empty() && is_one_line(&literal)).then_some(literal);
    }
    let written = rest
        .split(['\n', '\r', ',', ')', ';', '}'])
        .next()
        .unwrap_or_default()
        .trim();
    if written.is_empty() {
        return None;
    }
    // A bare name is the name of a VALUE: the literal the program binds to it, when it binds
    // one, and nothing when the value comes from somewhere only a run would reach.
    if is_binding_name(written) {
        return assigned_literal(source, written);
    }
    // Anything else is a value stated plainly, as a line of a configuration file states one —
    // accepted only when it is a label rather than an expression.
    is_label(written).then(|| written.to_string())
}

/// Whether `value` is written as the name of a binding a program declares elsewhere.
fn is_binding_name(value: &str) -> bool {
    value
        .chars()
        .next()
        .is_some_and(|character| character.is_alphabetic() || character == '_')
        && value
            .chars()
            .all(|character| character.is_alphanumeric() || character == '_')
}

/// Whether `value` is a label a job can be named by, rather than an expression that would have
/// to be evaluated.
fn is_label(value: &str) -> bool {
    value
        .chars()
        .all(|character| character.is_alphanumeric() || matches!(character, '_' | '-' | '.'))
}

/// The string literal `source` assigns to `binding`, when it assigns one. Bounded by
/// [`MAX_DECLARATIONS`], as every other search over a package's text is.
fn assigned_literal(source: &str, binding: &str) -> Option<String> {
    source
        .match_indices(binding)
        .take(MAX_DECLARATIONS)
        .find_map(|(at, _)| {
            // The occurrence has to BE the binding rather than part of a longer name.
            let before = source[..at].chars().next_back();
            if before.is_some_and(|character| character.is_alphanumeric() || character == '_') {
                return None;
            }
            let rest = source[at + binding.len()..].trim_start();
            let rest = rest.strip_prefix('=')?.trim_start();
            let mut characters = rest.chars();
            let opening = characters.next()?;
            if opening != '"' && opening != '\'' {
                return None;
            }
            let literal: String = characters
                .take_while(|character| *character != opening)
                .collect();
            (!literal.is_empty() && is_one_line(&literal)).then_some(literal)
        })
}

/// Whether `value` is a single line of text: a job's name is a label, so a value carrying a
/// line break or a control character is not one.
fn is_one_line(value: &str) -> bool {
    !value.chars().any(char::is_control)
}

#[cfg(test)]
mod tests;
