// SPDX-License-Identifier: CC0-1.0

//! The WRITE a completed run makes into the object store, and what it establishes.
//!
//! A run's outputs live where the run says they live: under the `runOutputUri` the start
//! derived for it ([`super::run_output_uri`]). So a run this emulator carried out to
//! `COMPLETED` ([`super::workflow_execution`]) leaves the objects its performance produced
//! THERE, at the keys beneath it the service stores them under
//! ([`super::RUN_OUTPUTS_OBJECT_KEY`]) — written through the in-process Amazon S3 client this
//! workspace builds once ([`::service_common::s3_client`]), so the objects are held by the
//! service that owns them and a client reads them back through that service's own API.
//!
//! WHICH run owes that write is its own REPORTED status: only a run that reached the modelled
//! `COMPLETED` produced outputs, so a run that stopped in any other terminal status — one the
//! caller cancelled, one whose work failed — leaves NOTHING at its output location, however
//! far the performance behind it had got. A bucket a cancelled run's caller empties stays
//! empty.
//!
//! The write is OWED from the instant the run's completion fell due, whether or not anybody
//! polled, so it is made by EVERY operation of this slice that materialises a run's clock-due
//! state before it answers — the reads of one run, the listings, the batch readers and the
//! deletes alike — rather than by the read of one run by id alone: a client that learns a run
//! is finished through any of them, and then reads the output location, finds the objects
//! there. The store is not held across the call into the service that owns the bucket.
//!
//! What the store answers does NOT re-grade the run: the run's status is what its WORK came
//! to in this process, and whether the bucket a caller named exists in this assembly is a
//! fact about another service. A store that ANSWERS — it took the objects, or it refused
//! them — settles the write either way, and a refusal is logged; a call NOTHING answered (no
//! object store is mounted here) establishes nothing, so the write is left owed and the next
//! read of the run makes it.

use smithy_server_runtime::EmbeddedEmulator;

/// The integrity checksum the write of an outputs document DECLARES, which is the checksum
/// the object store records for the object and reports back on a read that enables the
/// checksum mode (`GetObjectOutput$ChecksumCRC32`, under the `FULL_OBJECT` type a one-shot
/// write stores).
///
/// A service writes into a caller's bucket through an AWS SDK, and an SDK computes a CRC32
/// checksum for every upload it makes unless the caller asks for another algorithm (the
/// default request checksum calculation of every current SDK), so the objects a finished run
/// leaves behind carry that checksum and a client that downloads one can verify the bytes it
/// got. Named here rather than left to the transport: the in-process hop every emulated
/// service shares computes a checksum only where one is asked for
/// ([`::service_common::s3_client`]), so this is the SERVICE stating what its write carries.
const OUTPUTS_CHECKSUM_ALGORITHM: ::aws_sdk_s3::types::ChecksumAlgorithm =
    ::aws_sdk_s3::types::ChecksumAlgorithm::Crc32;

/// One write a run owes: the run it belongs to, where it goes, and the objects it carries.
struct OwedWrite {
    /// The run whose completion made this write due, so the write is recorded against the
    /// record it was owed by and never against another.
    run_id: String,
    bucket: String,
    /// The prefix inside the bucket the run's output location names; empty when the location
    /// is the bucket itself.
    prefix: String,
    outputs: Vec<(String, Vec<u8>)>,
}

/// Make every write the clock has already made due, for every run that owes one.
///
/// A run that owes no write — one still in flight, one that did not complete, one whose
/// objects are already stored — is left exactly as it was found.
pub async fn deliver_owed_run_outputs<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: &EmbeddedEmulator,
    region: &str,
) {
    let Some(state) = super::service_state(engine) else {
        return;
    };
    // Settled first, so the runs this walks are the ones every other reader would report:
    // a completion the clock has already made due owes its write even if nobody read it.
    let owed: Vec<OwedWrite> = {
        let mut store = state.lock();
        store.settle(super::now_epoch_millis());
        store.runs.values().filter_map(owed_write).collect()
    };
    for write in owed {
        let answered =
            write_objects(callback, region, &write.bucket, &write.prefix, &write.outputs).await;
        if answered.is_none() {
            continue;
        }
        let mut store = state.lock();
        if let Some(run) = store.run_mut(&write.run_id) {
            run.execution.outputs_delivered = true;
        }
    }
}

/// The write `run` owes, or `None` when it owes none.
///
/// The run's own REPORTED status decides it: the modelled `COMPLETED` is the one status a run
/// produced outputs in — it is reached only off a performance that completed
/// ([`super::Run::settle`]) — so every other status, terminal or not, owes nothing.
fn owed_write(run: &super::Run) -> Option<OwedWrite> {
    if run.status != super::RUN_STATUS_COMPLETED || run.execution.outputs_delivered {
        return None;
    }
    let (bucket, prefix) = ::service_common::s3_uri::object_address(&run.run_output_uri)?;
    Some(OwedWrite {
        run_id: run.id.clone(),
        bucket,
        prefix,
        outputs: run.execution.outputs.clone(),
    })
}

/// Write each output object under `prefix` in `bucket`, and report what the store answered.
///
/// Each output carries the key it is stored under BENEATH that prefix
/// ([`super::RUN_OUTPUTS_OBJECT_KEY`]), so the location a run reports and the keys its
/// objects are at are stated in one place.
///
/// `Some(true)` when it took every object, `Some(false)` when it ANSWERED a refusal of one,
/// and `None` when nothing answered the write at all.
///
/// The write states no media type: an upload that declares none is stored under the object
/// store's own default for an object with no stated type, which is what a read of a run's
/// outputs reports, and this service states nothing of its own over it.
async fn write_objects(
    callback: &EmbeddedEmulator,
    region: &str,
    bucket: &str,
    prefix: &str,
    outputs: &[(String, Vec<u8>)],
) -> Option<bool> {
    use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;

    let client = ::service_common::s3_client::s3_client(callback, region);
    for (beneath, document) in outputs {
        let key = if prefix.is_empty() {
            beneath.clone()
        } else {
            format!("{}/{beneath}", prefix.trim_end_matches('/'))
        };
        let written = client
            .put_object()
            .bucket(bucket)
            .key(&key)
            .checksum_algorithm(OUTPUTS_CHECKSUM_ALGORITHM)
            .body(::aws_sdk_s3::primitives::ByteStream::from(document.clone()))
            .send()
            .await;
        match written {
            Ok(_) => {}
            Err(error) => match error.code() {
                Some(code) => {
                    ::tracing::warn!(
                        bucket = %bucket,
                        key = %key,
                        code = %code,
                        "a completed run's outputs were refused by the emulator's Amazon S3"
                    );
                    return Some(false);
                }
                None => {
                    ::tracing::warn!(
                        bucket = %bucket,
                        "nothing answered a completed run's output write: this emulator has no \
                         Amazon S3 to store it in"
                    );
                    return None;
                }
            },
        }
    }
    Some(true)
}
