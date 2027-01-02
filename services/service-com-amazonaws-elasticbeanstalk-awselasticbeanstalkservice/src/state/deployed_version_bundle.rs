// SPDX-License-Identifier: CC0-1.0

//! The COPY of a deployed application version's source bundle into the account's
//! Elastic Beanstalk storage bucket.
//!
//! An environment is deployed FROM an application version, and the archive that
//! version names is the one its instances run — so Elastic Beanstalk keeps its
//! own copy of that archive in the storage bucket `CreateStorageLocation`
//! reports ("creates a bucket in Amazon S3 to store application versions, logs,
//! and other files used by Elastic Beanstalk environments"), under the prefix of
//! the environment that deploys it.
//!
//! RECORDED behaviour, not modelled: the model carries the version's own
//! `SourceBundle` location and the storage bucket's name, and says nothing about
//! a copy between them. What the copy IS for a client is the point: the bundle an
//! environment runs can be read, or audited, out of the account's own storage
//! location — the bucket Elastic Beanstalk owns — rather than only out of the
//! bucket the client happened to upload to, and it is still there once that
//! upload bucket is gone.
//!
//! The copy is made by the deploy itself, in object storage and in process (see
//! [`super::object_storage::s3_client`]), so the object under the environment's
//! prefix really holds the bundle's bytes rather than being a reference nothing
//! wrote. It is a COPY, never a read-and-write: the bytes stay in object storage.
//!
//! Split out of [`super::object_storage`], which holds the storage bucket itself
//! and the reads of a caller-named archive, so this one concern — what a DEPLOY
//! puts in that bucket — lives in its own file.

use super::*;

/// The key prefix the account's Elastic Beanstalk storage bucket holds the files
/// of ONE environment under: `resources/environments/<environment id>/`.
///
/// The environments subtree of the same `resources/` layout the saved
/// configurations ([`super::object_storage::configuration_template_key`]) and the
/// compiled environment information ([`environment_info_key`]) are held in, keyed
/// by the `EnvironmentId` the launch minted — the one name for an environment
/// that never changes, while its `EnvironmentName` and its CNAME can move.
pub fn environment_storage_prefix(environment_id: &str) -> String {
    format!("resources/environments/{environment_id}/")
}

/// The Amazon S3 key the account's storage bucket holds the source bundle of the
/// version `version_label` of `application_name`, as deployed to the environment
/// `environment_id`, at:
///
/// ```text
/// resources/environments/<environment id>/_runtime/_versions/<application>/<version label>
/// ```
///
/// Under the environment's own prefix ([`environment_storage_prefix`]), in the
/// runtime subtree that environment's deploys write, and then the application and
/// the version label the bundle belongs to — so one environment's deploys of two
/// versions are two objects, and two environments deploying one version each keep
/// their own copy.
pub fn deployed_version_bundle_key(
    environment_id: &str,
    application_name: &str,
    version_label: &str,
) -> String {
    format!(
        "{}_runtime/_versions/{application_name}/{version_label}",
        environment_storage_prefix(environment_id)
    )
}

/// The characters the Amazon S3 location a copy reads FROM travels unescaped in
/// `x-amz-copy-source`: the unreserved set of RFC 3986 §2.3, plus the `/` that
/// separates the bucket from the key and one key prefix from the next.
///
/// "The value must be URL-encoded" (`CopyObjectRequest$CopySource`): every `%XX`
/// escape in that header stands for the byte it spells and a `+` stands for a
/// SPACE, so a key really carrying a plus, a space or a percent sign has to arrive
/// escaped or the copy reads the object of ANOTHER name — or none. The separator
/// stays literal, which is the `bucket/key` form the member documents.
const COPY_SOURCE_UNESCAPED: &::percent_encoding::AsciiSet = &::percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~')
    .remove(b'/');

/// The `x-amz-copy-source` value naming the Amazon S3 object `key` in `bucket`,
/// encoded as that member takes it ([`COPY_SOURCE_UNESCAPED`]).
fn copy_source(bucket: &str, key: &str) -> String {
    ::percent_encoding::utf8_percent_encode(&format!("{bucket}/{key}"), COPY_SOURCE_UNESCAPED)
        .to_string()
}

/// WHAT one deploy has to copy: the environment it deployed to, the version it
/// deployed, and where in object storage that version's source bundle sits.
///
/// Read off the store while the guard is held
/// ([`ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState::deployed_version_bundle`])
/// and handed to the copy, which awaits object storage with no guard held.
#[derive(Debug, Clone)]
pub struct DeployedVersionBundle {
    /// The environment the version was deployed to, whose prefix the copy lands
    /// under.
    pub environment_id: String,
    pub application_name: String,
    pub version_label: String,
    /// The Amazon S3 location the version's `SourceBundle` names — the archive
    /// the copy is made FROM.
    pub source_bundle: S3Location,
}

impl ComAmazonawsElasticbeanstalkAwselasticbeanstalkserviceState {
    /// What the environment `environment_id` has deployed that the storage bucket
    /// is owed a copy of, or `None` when there is nothing to copy: no such
    /// environment, an environment running no application version, a version this
    /// application no longer holds, or a version whose `SourceBundle` names no
    /// Amazon S3 object (one taking the sample application names the location that
    /// sample sits at, which is an object like any other).
    pub fn deployed_version_bundle(&self, environment_id: &str) -> Option<DeployedVersionBundle> {
        let environment = self.environments.get(environment_id)?;
        let version_label = environment.version_label.clone()?;
        let version = self
            .application_versions
            .get(&(environment.application_name.clone(), version_label.clone()))?;
        let source_bundle = version.source_bundle.clone()?;
        if source_bundle.s3_bucket.as_deref().unwrap_or_default().is_empty()
            || source_bundle.s3_key.as_deref().unwrap_or_default().is_empty()
        {
            return None;
        }
        Some(DeployedVersionBundle {
            environment_id: environment.environment_id.clone(),
            application_name: environment.application_name.clone(),
            version_label,
            source_bundle,
        })
    }
}

/// Copy the source bundle of the version the environment `environment_id` has
/// deployed into the account's Elastic Beanstalk storage bucket, at the key
/// [`deployed_version_bundle_key`] names.
///
/// Called by every operation that DEPLOYS a version to an environment — the
/// launch and the update, and so the composition that performs either — once the
/// deploy has been recorded and this service's store given back: the copy awaits
/// object storage, so no guard may be held across it, and what it copies is read
/// off the record the deploy wrote rather than off the request, so a deploy that
/// kept the version the environment was already running copies that version's
/// bundle.
///
/// Every failure is logged and nothing else: the deploy has happened, and an
/// emulator assembled without object storage — or one that refused the copy —
/// answers nothing about the environment this service launched. The copy of an
/// archive object storage will not hand over is simply not there, which is what a
/// listing of the environment's prefix then says.
pub async fn copy_deployed_version_bundle<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    environment_id: &str,
) {
    let Some(state) = service_state(engine) else {
        return;
    };
    let deployed = state.lock().deployed_version_bundle(environment_id);
    let Some(deployed) = deployed else {
        return;
    };
    let bucket = storage_bucket_name(region);
    // The copy lands where the account's Elastic Beanstalk files are stored, so
    // the bucket has to be there first; the create is idempotent.
    if let Err(refusal) = create_storage_bucket(ctx, region, &bucket).await {
        ::tracing::warn!(
            bucket,
            region,
            refusal = ?refusal,
            "object storage would not stand up the Elastic Beanstalk storage bucket, so the \
             deployed version's source bundle could not be copied into it",
        );
    }
    let source_bucket = deployed.source_bundle.s3_bucket.unwrap_or_default();
    let source_key = deployed.source_bundle.s3_key.unwrap_or_default();
    let key = deployed_version_bundle_key(
        &deployed.environment_id,
        &deployed.application_name,
        &deployed.version_label,
    );
    if let Err(failure) = s3_client(ctx, region)
        .copy_object()
        .bucket(&bucket)
        .key(&key)
        .copy_source(copy_source(&source_bucket, &source_key))
        .send()
        .await
    {
        ::tracing::warn!(
            bucket,
            key = %key,
            source_bucket = %source_bucket,
            source_key = %source_key,
            detail = %::aws_smithy_types::error::display::DisplayErrorContext(&failure),
            "object storage did not copy the deployed version's source bundle into the Elastic \
             Beanstalk storage bucket",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One Amazon S3 location a copy reads from, and the `x-amz-copy-source` value
    /// that names it.
    struct Row {
        case: &'static str,
        bucket: &'static str,
        key: &'static str,
        names: &'static str,
    }

    /// RULE: the location a copy reads FROM travels percent-encoded, with only the
    /// unreserved set and the `bucket`/`key` separator left as written — so a key
    /// carrying a character that header substitutes (`+` for a space, `%XX` for a
    /// byte) names the object the version points at rather than another one.
    ///
    /// The rows span what the rule generalises over: a flat key, a nested one, and
    /// the characters the encoding is FOR — a plus, a space, a literal percent
    /// sign, a reserved delimiter, and a character outside ASCII.
    #[test]
    fn the_copy_source_names_the_object_the_version_points_at() {
        let rows = [
            Row {
                case: "a flat key",
                bucket: "eb-bundles",
                key: "app.zip",
                names: "eb-bundles/app.zip",
            },
            Row {
                case: "a nested key, whose separators stay separators",
                bucket: "eb-bundles",
                key: "builds/2026/app-1.2.3_final~rc.war",
                names: "eb-bundles/builds/2026/app-1.2.3_final~rc.war",
            },
            Row {
                case: "a key carrying a plus, which stands for a space unescaped",
                bucket: "eb-bundles",
                key: "builds/app+1.zip",
                names: "eb-bundles/builds/app%2B1.zip",
            },
            Row {
                case: "a key carrying a space",
                bucket: "eb-bundles",
                key: "builds/app 1.zip",
                names: "eb-bundles/builds/app%201.zip",
            },
            Row {
                case: "a key carrying a literal percent sign",
                bucket: "eb-bundles",
                key: "builds/100%.zip",
                names: "eb-bundles/builds/100%25.zip",
            },
            Row {
                case: "a key carrying a reserved delimiter",
                bucket: "eb-bundles",
                key: "builds/app?v=1&b=2.zip",
                names: "eb-bundles/builds/app%3Fv%3D1%26b%3D2.zip",
            },
            Row {
                case: "a key outside ASCII",
                bucket: "eb-bundles",
                key: "builds/æble.zip",
                names: "eb-bundles/builds/%C3%A6ble.zip",
            },
        ];

        for row in rows {
            let case = row.case;
            let named = copy_source(row.bucket, row.key);
            assert_eq!(
                named, row.names,
                "case {case:?}: expected the copy source {:?}, got {named:?}",
                row.names
            );
        }
    }
}
