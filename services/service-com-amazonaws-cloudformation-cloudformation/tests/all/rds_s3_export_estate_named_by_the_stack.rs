// SPDX-License-Identifier: CC0-1.0

//! The Amazon RDS snapshot-export ESTATE whose resources CLOUDFORMATION names.
//!
//! RULE under test: **a declaration that states no physical name is created under a name
//! CloudFormation generates for it, in the service that OWNS the resource, so a stack whose export
//! role, key and DB instance are left unnamed deploys the same estate a fully named one does — it
//! reaches a terminal status, publishes the identities the owning services minted, and the work
//! behind it is reachable: the manual snapshot of the declared instance settles and
//! `StartExportTask` is decided on the call.**
//!
//! Why it matters: naming a resource is the exception, not the rule — a template that names its
//! IAM role has to be acknowledged with `CAPABILITY_NAMED_IAM`, so the ordinary estate leaves the
//! role, the key and the database unnamed and reads what they became out of the stack's own
//! `Outputs`. A generated name that never reaches the owning service leaves the deployment waiting
//! for a resource nobody created, and every call behind it — the snapshot, the export and the
//! refusal a missing destination earns — unreachable.
//!
//! The rows differ along what the rule generalises over: WHICH of the estate's resources state a
//! physical name and which are left for CloudFormation to name — none of them, the database only,
//! the role only, and all of them — with the destination bucket named by a parameter throughout,
//! since that is the one name the export's caller has to know in advance.
//!
//! Every wait here is on the CONDITION the next step needs, looked at again until it holds or a
//! deadline far beyond this emulator's own spans passes, so a loaded host cannot decide an outcome.

use std::time::{Duration, Instant};

use serde_json::json;

use crate::harness::{
    call, member, reported_failures, router_with_engine, settled_stack, xml_text, xml_texts,
    xml_unescape,
};
use crate::stack_lifecycle::{rds, REGION};
use service_com_amazonaws_cloudformation_cloudformation::state::status;

/// The `Capabilities` a create whose template declares IAM resources acknowledges, and the second
/// one a template that names them under a name of its own also needs ("if you have IAM resources
/// with custom names, you must specify CAPABILITY_NAMED_IAM").
const IAM: &str = "CAPABILITY_IAM";
const NAMED_IAM: &str = "CAPABILITY_NAMED_IAM";

/// The master user every declared instance is created with, and its password — test credentials,
/// and the only place in this suite they appear.
const MASTER_USER: &str = "stacknamed";
const MASTER_PASSWORD: &str = "stack-Secret-99";

/// `DBSnapshot$Status` — the value a snapshot carries while it is still being taken, and the one
/// it settles on.
const SNAPSHOT_CREATING: &str = "creating";
const SNAPSHOT_AVAILABLE: &str = "available";

/// `ExportTask$Status` — the statuses an accepted export carries while it is still on its way, and
/// the one an export that did its work settles on. The values AWS documents for this member are
/// `CANCELED`, `CANCELING`, `COMPLETE`, `FAILED`, `IN_PROGRESS` and `STARTING`
/// (`smithy_query(query="shape",shape="ExportTask")`, member `Status`).
const RUNNING_EXPORT_STATUSES: [&str; 3] = ["STARTING", "IN_PROGRESS", "CANCELING"];
const EXPORT_COMPLETE: &str = "COMPLETE";

/// What Amazon RDS answers for an export whose destination it cannot find: the `httpError` of the
/// `InvalidS3BucketFault` `StartExportTask` models, and the `awsQueryError` code that fault
/// carries (`smithy_query(query="operation",operation="StartExportTask")`).
const INVALID_BUCKET_STATUS: u16 = 400;
const INVALID_BUCKET_CODE: &str = "InvalidS3BucketFault";

/// How long a wait on one of Amazon RDS's own conditions is given, and how often it looks again —
/// the stack's own settling is waited for by this target's shared waiter ([`settled_stack`]). The
/// deadline is far beyond every span this emulator gives these transitions, so a loaded host cannot
/// decide an outcome; what a caller asserts is the condition, never the time it took.
const CONDITION_DEADLINE: Duration = Duration::from_secs(60);
const CONDITION_POLL: Duration = Duration::from_millis(50);

/// One row: which of the estate's resources the template names itself.
struct Row {
    case: &'static str,
    /// The label this row's names are built from — letters and digits only, since a DB instance
    /// identifier "must begin with a letter; must contain only ASCII letters, digits, and hyphens".
    label: &'static str,
    /// Whether the declaration states `DBInstanceIdentifier`.
    names_instance: bool,
    /// Whether the declaration states `RoleName`.
    names_role: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "an estate whose role and database CloudFormation names",
        label: "unnamed",
        names_instance: false,
        names_role: false,
    },
    Row {
        case: "an estate that names its database and leaves the role to CloudFormation",
        label: "dbonly",
        names_instance: true,
        names_role: false,
    },
    Row {
        case: "an estate that names its role and leaves the database to CloudFormation",
        label: "roleonly",
        names_instance: false,
        names_role: true,
    },
    Row {
        case: "an estate that names both",
        label: "bothnamed",
        names_instance: true,
        names_role: true,
    },
];

/// The names one row's estate is deployed under, each derived from that row's own stack so every
/// row deploys an estate of its own.
struct Names {
    stack: String,
    bucket: String,
    role: String,
    instance: String,
    snapshot: String,
    export: String,
    absent_bucket: String,
}

impl Names {
    fn of(label: &str) -> Self {
        let stack = format!("stack-named-estate-{label}");
        Self {
            bucket: format!("{stack}-destination"),
            role: format!("{stack}-role"),
            instance: format!("{stack}-instance"),
            snapshot: format!("{stack}-snapshot"),
            export: format!("{stack}-export"),
            absent_bucket: format!("{stack}-nowhere"),
            stack,
        }
    }
}

/// The whole estate: the destination bucket (named by a parameter, since the export's caller has
/// to know it), the key the export is encrypted under, the role the export runs as — whose trust
/// policy names the principal that performs a snapshot export — and the DB instance whose snapshot
/// is exported.
fn template(row: &Row, names: &Names) -> String {
    let mut role = json!({
        "AssumeRolePolicyDocument": {
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": {"Service": "export.rds.amazonaws.com"},
                "Action": "sts:AssumeRole",
            }],
        },
        // The actions "to allow the transfer of files from Amazon RDS or Amazon Aurora to an S3
        // bucket" (`StartExportTask$IamRoleArn`), on the bucket this stack creates and the objects
        // in it.
        "Policies": [{
            "PolicyName": "export-to-s3",
            "PolicyDocument": {
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": "Allow",
                    "Action": [
                        "s3:PutObject*",
                        "s3:GetObject*",
                        "s3:ListBucket",
                        "s3:DeleteObject*",
                        "s3:GetBucketLocation",
                    ],
                    "Resource": [
                        {"Fn::Sub": "arn:aws:s3:::${GoodBucketName}"},
                        {"Fn::Sub": "arn:aws:s3:::${GoodBucketName}/*"},
                    ],
                }],
            },
        }],
    });
    if row.names_role {
        role["RoleName"] = json!({"Ref": "RoleName"});
    }

    let mut instance = json!({
        "Engine": "postgres",
        "DBInstanceClass": "db.t3.micro",
        "AllocatedStorage": 20,
        "MasterUsername": MASTER_USER,
        "MasterUserPassword": {"Ref": "MasterUserPassword"},
        "BackupRetentionPeriod": 0,
        "PubliclyAccessible": false,
    });
    if row.names_instance {
        instance["DBInstanceIdentifier"] = json!({"Ref": "DbInstanceId"});
    }

    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Parameters": {
            "RoleName": {"Type": "String", "Default": names.role},
            "GoodBucketName": {"Type": "String", "Default": names.bucket},
            "DbInstanceId": {"Type": "String", "Default": names.instance},
            "MasterUserPassword": {
                "Type": "String",
                "NoEcho": true,
                "Default": MASTER_PASSWORD,
            },
        },
        "Resources": {
            "GoodBucket": {
                "Type": "AWS::S3::Bucket",
                "Properties": {"BucketName": {"Ref": "GoodBucketName"}},
            },
            "ExportKmsKey": {
                "Type": "AWS::KMS::Key",
                "Properties": {
                    "Description": "the export's own key",
                    // The account's own root, and the two operations the caller of an export
                    // "must be authorized to run" on the key (`StartExportTask$KmsKeyId`) granted
                    // to the export role itself — which makes the key DEPEND on that role.
                    "KeyPolicy": {
                        "Version": "2012-10-17",
                        "Statement": [
                            {
                                "Effect": "Allow",
                                "Principal": {"AWS": {"Fn::Sub": "arn:aws:iam::${AWS::AccountId}:root"}},
                                "Action": "kms:*",
                                "Resource": "*",
                            },
                            {
                                "Effect": "Allow",
                                "Principal": {"AWS": {"Fn::GetAtt": ["ExportRole", "Arn"]}},
                                "Action": ["kms:CreateGrant", "kms:DescribeKey"],
                                "Resource": "*",
                            },
                        ],
                    },
                },
            },
            "ExportRole": {"Type": "AWS::IAM::Role", "Properties": role},
            "DbInstance": {"Type": "AWS::RDS::DBInstance", "Properties": instance},
        },
        "Outputs": {
            "ExportRoleArn": {"Value": {"Fn::GetAtt": ["ExportRole", "Arn"]}},
            "ExportKmsKeyArn": {"Value": {"Fn::GetAtt": ["ExportKmsKey", "Arn"]}},
            "GoodBucketName": {"Value": {"Ref": "GoodBucket"}},
            "DbInstanceId": {"Value": {"Ref": "DbInstance"}},
        },
    })
    .to_string()
}

/// The `CreateStack` members a row sends: the template, the capabilities an estate declaring IAM
/// resources is acknowledged with, and the `ParameterValue`s the row supplies.
fn create_members(row: &Row, names: &Names) -> Vec<(String, String)> {
    let mut members = vec![
        member("StackName", &names.stack),
        member("TemplateBody", &template(row, names)),
        member("Capabilities.member.1", IAM),
    ];
    if row.names_role {
        members.push(member("Capabilities.member.2", NAMED_IAM));
    }
    for (index, (key, value)) in [
        ("RoleName", names.role.as_str()),
        ("GoodBucketName", names.bucket.as_str()),
        ("DbInstanceId", names.instance.as_str()),
        ("MasterUserPassword", MASTER_PASSWORD),
    ]
    .iter()
    .enumerate()
    {
        let at = index + 1;
        members.push(member(&format!("Parameters.member.{at}.ParameterKey"), key));
        members.push(member(
            &format!("Parameters.member.{at}.ParameterValue"),
            value,
        ));
    }
    members
}

/// The stack's outputs, keyed by `OutputKey`.
fn outputs_of(case: &str, described: &str) -> std::collections::BTreeMap<String, String> {
    let keys = xml_texts(described, "OutputKey");
    let values = xml_texts(described, "OutputValue");
    assert_eq!(
        keys.len(),
        values.len(),
        "case {case:?}: expected one OutputValue per OutputKey {keys:?}, got {values:?}"
    );
    keys.into_iter().zip(values).collect()
}

/// The sentence `InvalidS3BucketFault` carries for the destination the request named — the fixed
/// text of the class with the bucket name read off the request.
fn invalid_bucket_sentence(bucket: &str) -> String {
    format!(
        "The S3 bucket {bucket} isn't valid. Either it isn't located in the current AWS Region or \
         it doesn't exist."
    )
}

/// RULE: an estate whose resources CloudFormation names deploys exactly as a named one does, and
/// the snapshot export behind it is decided on the call.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_estate_cloudformation_names_itself_deploys_and_its_export_is_decided() {
    for row in ROWS {
        let case = row.case;
        let names = Names::of(row.label);
        let (router, _engine) = router_with_engine();

        let (code, created) = call(&router, "CreateStack", &create_members(row, &names)).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );

        let described = settled_stack(case, &router, REGION, &names.stack).await;
        let reached = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            reached,
            status::CREATE_COMPLETE,
            "case {case:?}: expected the deploy to complete, got {reached:?} with the failures {:?}",
            reported_failures(&router, REGION, &names.stack).await
        );

        // ---- the stack publishes the identities the owning services minted ----
        let outputs = outputs_of(case, &described);
        assert_eq!(
            outputs.get("GoodBucketName").map(String::as_str),
            Some(names.bucket.as_str()),
            "case {case:?}: expected the destination the parameter named, got {outputs:?}"
        );
        let role_arn = outputs.get("ExportRoleArn").cloned().unwrap_or_default();
        assert!(
            role_arn.contains(":role/"),
            "case {case:?}: expected the role ARN IAM minted, got {role_arn:?}"
        );
        let key_arn = outputs.get("ExportKmsKeyArn").cloned().unwrap_or_default();
        assert!(
            key_arn.contains(":key/"),
            "case {case:?}: expected the key the export encrypts under, got {key_arn:?}"
        );
        let instance_id = outputs.get("DbInstanceId").cloned().unwrap_or_default();
        assert!(
            !instance_id.is_empty(),
            "case {case:?}: expected the stack to publish the instance it created, got {outputs:?}"
        );
        if row.names_instance {
            assert_eq!(
                instance_id, names.instance,
                "case {case:?}: expected the declared identifier, got {instance_id:?}"
            );
        }

        // ---- the instance the stack reports created is available in Amazon RDS ----
        let (code, instance) = rds(
            &router,
            "DescribeDBInstances",
            &[("DBInstanceIdentifier", &instance_id)],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected Amazon RDS to hold the deployed instance {instance_id:?}, got \
             {code} {instance}"
        );
        assert_eq!(
            xml_text(&instance, "DBInstanceStatus").as_deref(),
            Some(SNAPSHOT_AVAILABLE),
            "case {case:?}: expected the deployed instance to be available once the stack reports \
             it created, got {instance}"
        );

        // ---- the manual snapshot the export reads settles ----
        let (code, taken) = rds(
            &router,
            "CreateDBSnapshot",
            &[
                ("DBInstanceIdentifier", &instance_id),
                ("DBSnapshotIdentifier", &names.snapshot),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateDBSnapshot must answer 200, got {code} {taken}"
        );
        let giving_up_at = Instant::now() + CONDITION_DEADLINE;
        let snapshot_arn = loop {
            let (code, body) = rds(
                &router,
                "DescribeDBSnapshots",
                &[("DBSnapshotIdentifier", &names.snapshot)],
            )
            .await;
            let reported = xml_text(&body, "Status").unwrap_or_default();
            if code == 200 && reported == SNAPSHOT_AVAILABLE {
                break xml_text(&body, "DBSnapshotArn").unwrap_or_default();
            }
            assert!(
                code == 200 && reported == SNAPSHOT_CREATING,
                "case {case:?}: expected the snapshot to be taken, got {code} with {body}"
            );
            assert!(
                Instant::now() < giving_up_at,
                "case {case:?}: expected the snapshot to settle at {SNAPSHOT_AVAILABLE:?}, last \
                 read {reported:?}"
            );
            tokio::time::sleep(CONDITION_POLL).await;
        };

        // ---- and the export is decided ON THE CALL ----
        let (code, refused) = rds(
            &router,
            "StartExportTask",
            &[
                ("ExportTaskIdentifier", &names.export),
                ("SourceArn", &snapshot_arn),
                ("S3BucketName", &names.absent_bucket),
                ("IamRoleArn", &role_arn),
                ("KmsKeyId", &key_arn),
            ],
        )
        .await;
        assert_eq!(
            code, INVALID_BUCKET_STATUS,
            "case {case:?}: expected an export to a destination nobody holds to be refused, got \
             {code} {refused}"
        );
        assert_eq!(
            xml_text(&refused, "Code").as_deref(),
            Some(INVALID_BUCKET_CODE),
            "case {case:?}: expected the fault that reports an impossible destination, got {refused}"
        );
        assert_eq!(
            xml_text(&refused, "Message")
                .map(|message| xml_unescape(&message))
                .unwrap_or_default(),
            invalid_bucket_sentence(&names.absent_bucket),
            "case {case:?}: expected the sentence that fault carries for the bucket the request \
             named, got {refused}"
        );
        let (code, read) = rds(
            &router,
            "DescribeExportTasks",
            &[("ExportTaskIdentifier", &names.export)],
        )
        .await;
        assert!(
            code != 200 || !read.contains("<ExportTaskIdentifier>"),
            "case {case:?}: expected a refused export to record no task, got {code} with {read}"
        );

        let (code, accepted) = rds(
            &router,
            "StartExportTask",
            &[
                ("ExportTaskIdentifier", &names.export),
                ("SourceArn", &snapshot_arn),
                ("S3BucketName", &names.bucket),
                ("IamRoleArn", &role_arn),
                ("KmsKeyId", &key_arn),
            ],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: expected the export to the bucket the stack created to be accepted, \
             got {code} {accepted}"
        );
        let started = xml_text(&accepted, "Status").unwrap_or_default();
        assert!(
            RUNNING_EXPORT_STATUSES.contains(&started.as_str()),
            "case {case:?}: expected the accepted export to be on its way, got {started:?} in \
             {accepted}"
        );
        let giving_up_at = Instant::now() + CONDITION_DEADLINE;
        loop {
            let (code, body) = rds(
                &router,
                "DescribeExportTasks",
                &[("ExportTaskIdentifier", &names.export)],
            )
            .await;
            assert_eq!(
                code, 200,
                "case {case:?}: DescribeExportTasks must be served for an accepted export, got \
                 {code} {body}"
            );
            let reported = xml_text(&body, "Status").unwrap_or_default();
            if !RUNNING_EXPORT_STATUSES.contains(&reported.as_str()) {
                // The export the stack's own resources made possible did its work, so the one
                // terminal status it may settle on is the one that says so — never `FAILED`, and
                // never a cancellation nobody asked for.
                assert_eq!(
                    reported, EXPORT_COMPLETE,
                    "case {case:?}: the export to the bucket, role and key the stack created must \
                     settle at {EXPORT_COMPLETE}, got {body}"
                );
                break;
            }
            assert!(
                Instant::now() < giving_up_at,
                "case {case:?}: expected the accepted export to leave its running statuses, last \
                 read {reported:?}"
            );
            tokio::time::sleep(CONDITION_POLL).await;
        }
    }
}
