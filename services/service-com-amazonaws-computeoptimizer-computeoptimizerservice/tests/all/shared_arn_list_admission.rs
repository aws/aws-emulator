// SPDX-License-Identifier: CC0-1.0

//! The ONE admission every reader of this service applies to the ARN list its request carries,
//! asserted over the wire for each reader whose SELECTION is the set of ARNs themselves.
//!
//! Three steps, in this order: whether the list names anything at all (a member left out and a
//! member sent empty both name nothing, so both ask about the account's whole analysed
//! inventory), whether it names more resources than one request may name (refused for its
//! LENGTH, before any entry is parsed) and whether each entry is an ARN of the resource that
//! member documents — anything its parser cannot read refused with that surface's own sentence,
//! and an entry naming another account refused with the cross-account sentence the whole
//! service shares, judged entry by entry in the order the list arrived in.
//!
//! The rows below are the readers that used to state those steps inline, one per former copy:
//! `GetRDSDatabaseRecommendations$resourceArns`, `GetLicenseRecommendations$resourceArns`,
//! `GetIdleRecommendations$resourceArns`,
//! `GetAutoScalingGroupRecommendations$autoScalingGroupArns` and
//! `GetECSServiceRecommendations$serviceArns` — crossed with the spellings the rule generalises
//! over: the two spellings of "names nothing", a list that names one resource, an entry that is
//! not an ARN of the member's kind (in first and in later position), an entry of another
//! account (likewise), and the length of the list itself at and past the bound. No reader may
//! answer a list another refuses, whichever selection it goes on to take.
//!
//! The responses themselves are asserted by each reader's own suite; what is asserted here is
//! the admission they all share.

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizer_computeoptimizerservice::state::MAX_REQUESTED_IDENTIFIERS;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    call, emulator_with_analysed_services_and_engine, error_code, make_analysis_due, opt_in,
    too_many_identifiers_message, ACCOUNT, REGION,
};

/// The refusal a request naming another account's resource is answered with: the sentence this
/// service words once for the condition, which names neither the member nor the account.
const CROSS_ACCOUNT_MESSAGE: &str = "Invalid permission to access another account. If this \
     is an organization account, request the management account to enable service access.";

/// The sentence a surface with no ARN wording of its own refuses a value it cannot read an ARN
/// from with (`crate::state::INVALID_RESOURCE_ARN_MESSAGE`).
const INVALID_RESOURCE_ARN_MESSAGE: &str = "Invalid Amazon Resource Name (ARN) specified. \
     Please check the resource name and try again.";

/// A well-formed 12-digit account id that is NOT the one this emulator answers for.
const OTHER_ACCOUNT: &str = "210987654321";

/// One reader whose selection is the SET of ARNs its list names: how to call it, the member it
/// selects by, the ARN form that member documents for a given account, a value that is NOT an
/// ARN of that kind, and the sentence this surface refuses such a value with.
struct ArnSetReader {
    operation: &'static str,
    member: &'static str,
    /// The ARN form the member documents, for the account that owns the resource.
    arn_of: fn(&str) -> String,
    /// A value that is well formed for no ARN this member documents — the "not an ARN of this
    /// kind" case, in the form each surface's own parser refuses.
    not_this_kind: &'static str,
    /// The sentence this surface refuses [`ArnSetReader::not_this_kind`] with, as its operation
    /// words it.
    invalid_arn_message: &'static str,
}

/// An Amazon RDS DB instance ARN, `arn:aws:rds:{region}:{accountId}:db:{name}`
/// (`GetRDSDatabaseRecommendations$resourceArns`).
fn db_arn_of(account_id: &str) -> String {
    format!("arn:aws:rds:{REGION}:{account_id}:db:prod")
}

/// An Amazon EC2 instance ARN: the resource `GetLicenseRecommendations$resourceArns` names
/// ("The ARN that identifies the Amazon EC2 instance").
fn instance_arn_of(account_id: &str) -> String {
    format!("arn:aws:ec2:{REGION}:{account_id}:instance/i-0123456789abcdef0")
}

/// An Amazon EBS volume ARN: one of the idle resource kinds
/// `GetIdleRecommendations$resourceArns` names.
fn volume_arn_of(account_id: &str) -> String {
    format!("arn:aws:ec2:{REGION}:{account_id}:volume/vol-0123456789abcdef0")
}

/// An Auto Scaling group ARN (`GetAutoScalingGroupRecommendations$autoScalingGroupArns`).
fn group_arn_of(account_id: &str) -> String {
    format!(
        "arn:aws:autoscaling:{REGION}:{account_id}:autoScalingGroup:\
         12345678-1234-1234-1234-123456789012:autoScalingGroupName/web-tier"
    )
}

/// An Amazon ECS service ARN,
/// `arn:aws:ecs:region:aws_account_id:service/cluster-name/service-name`
/// (`GetECSServiceRecommendations$serviceArns`).
fn ecs_service_arn_of(account_id: &str) -> String {
    format!("arn:aws:ecs:{REGION}:{account_id}:service/web/checkout")
}

/// Every reader whose ARN list resolves to a set of ARNs, with the members this service's
/// Smithy model gives them
/// (`smithy_query(query="operation",operation="GetRDSDatabaseRecommendations,GetLicenseRecommendations,GetIdleRecommendations,GetAutoScalingGroupRecommendations,GetECSServiceRecommendations")`).
const ARN_SET_READERS: [ArnSetReader; 5] = [
    ArnSetReader {
        operation: "GetRDSDatabaseRecommendations",
        member: "resourceArns",
        arn_of: db_arn_of,
        // This member takes the ARN of any database, so what its surface cannot read is a value
        // that is no ARN at all.
        not_this_kind: "prod",
        invalid_arn_message: INVALID_RESOURCE_ARN_MESSAGE,
    },
    ArnSetReader {
        operation: "GetLicenseRecommendations",
        member: "resourceArns",
        arn_of: instance_arn_of,
        not_this_kind: "arn:aws:ec2:us-east-1",
        invalid_arn_message: INVALID_RESOURCE_ARN_MESSAGE,
    },
    ArnSetReader {
        operation: "GetIdleRecommendations",
        member: "resourceArns",
        arn_of: volume_arn_of,
        not_this_kind: "vol-0123456789abcdef0",
        invalid_arn_message: INVALID_RESOURCE_ARN_MESSAGE,
    },
    ArnSetReader {
        operation: "GetAutoScalingGroupRecommendations",
        member: "autoScalingGroupArns",
        arn_of: group_arn_of,
        // An ARN of another resource kind entirely: well formed, and no Auto Scaling group.
        not_this_kind: "arn:aws:ec2:us-east-1:123456789012:instance/i-0123456789abcdef0",
        invalid_arn_message: "Invalid Auto Scaling group ARN.",
    },
    ArnSetReader {
        operation: "GetECSServiceRecommendations",
        member: "serviceArns",
        arn_of: ecs_service_arn_of,
        not_this_kind: "arn:aws:ec2:us-east-1:123456789012:instance/i-0123456789abcdef0",
        invalid_arn_message: INVALID_RESOURCE_ARN_MESSAGE,
    },
];

impl ArnSetReader {
    /// This reader's request with its selecting member spelled as `list` — left out entirely
    /// when `list` is `None`.
    fn request(&self, list: Option<&[String]>) -> Value {
        let mut request = json!({});
        if let Some(list) = list {
            request[self.member] = json!(list);
        }
        request
    }

    /// How a case of this reader is named.
    fn case(&self, spelling: &str) -> String {
        format!("{}${}: {spelling}", self.operation, self.member)
    }
}

/// Compute Optimizer over an opted-in account whose analysis is already DUE — the gate every
/// recommendation reader applies once a request is admitted.
///
/// The stored instant is moved back a span ([`make_analysis_due`]) rather than waited out, so
/// nothing here depends on how fast the host runs.
async fn admitting_emulator() -> MultiServiceRouter {
    let (router, engine) = emulator_with_analysed_services_and_engine();
    opt_in(&router).await;
    make_analysis_due(&engine);
    router
}

/// Call `reader` with its member spelled as `list`, asserting the list was ADMITTED: answered
/// with 200 rather than refused.
async fn assert_admitted(router: &MultiServiceRouter, case: &str, reader: &ArnSetReader, list: Option<&[String]>) {
    let (status, body) = call(router, reader.operation, reader.request(list)).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the list to be answered with 200, got {status}: {body}"
    );
}

/// Call `reader` with its member spelled as `list`, asserting it was REFUSED with the 400
/// `InvalidParameterValueException` carrying exactly `message`.
async fn assert_refused(
    router: &MultiServiceRouter,
    case: &str,
    reader: &ArnSetReader,
    list: &[String],
    message: &str,
) {
    let (status, body) = call(router, reader.operation, reader.request(Some(list))).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400, got {status}: {body}"
    );
    assert_eq!(
        error_code(&body),
        "InvalidParameterValueException",
        "case {case:?}: expected InvalidParameterValueException, got {body}"
    );
    assert_eq!(
        body["message"].as_str().unwrap_or_default(),
        message,
        "case {case:?}: expected the refusal {message:?}, got {body}"
    );
}

/// A LIST EVERY READER ADMITS: a member left out, a member sent empty and a member naming the
/// account's own resource are each answered, by every reader whose selection is the set of ARNs
/// it names — the two spellings of "names nothing" never refused as "no resource matches", and
/// an ARN of the caller's own account never refused for the account it names.
#[tokio::test]
async fn an_absent_an_empty_and_an_own_account_arn_list_are_admitted_by_every_reader() {
    let router = admitting_emulator().await;

    for reader in &ARN_SET_READERS {
        assert_admitted(&router, &reader.case("absent"), reader, None).await;
        assert_admitted(&router, &reader.case("sent empty"), reader, Some(&[])).await;

        let own = vec![(reader.arn_of)(ACCOUNT)];
        assert_admitted(&router, &reader.case("one resource of this account"), reader, Some(&own))
            .await;
        let twice = vec![own[0].clone(), own[0].clone()];
        assert_admitted(
            &router,
            &reader.case("the same resource twice"),
            reader,
            Some(&twice),
        )
        .await;
    }
}

/// EVERY READER REFUSES THE SAME ENTRIES: a value its member's parser cannot read an ARN of
/// that kind from is refused with that surface's own sentence, and an entry whose account field
/// names another account with the one cross-account sentence the whole service shares —
/// whichever position in the list it arrived in, and never answered as a selection resolved
/// under that other account.
#[tokio::test]
async fn an_entry_of_the_wrong_kind_or_of_another_account_is_refused_by_every_arn_set_reader() {
    assert_ne!(
        OTHER_ACCOUNT, ACCOUNT,
        "the other-account rows must not name the account this service answers for"
    );
    let router = admitting_emulator().await;

    for reader in &ARN_SET_READERS {
        let own = (reader.arn_of)(ACCOUNT);
        let foreign = (reader.arn_of)(OTHER_ACCOUNT);
        let wrong_kind = reader.not_this_kind.to_string();

        let rows: [(&str, Vec<String>, &str); 4] = [
            (
                "an entry that is not an ARN of this kind",
                vec![wrong_kind.clone()],
                reader.invalid_arn_message,
            ),
            (
                "one of this kind followed by one that is not",
                vec![own.clone(), wrong_kind.clone()],
                reader.invalid_arn_message,
            ),
            (
                "an entry naming another account",
                vec![foreign.clone()],
                CROSS_ACCOUNT_MESSAGE,
            ),
            (
                "one of this account followed by one of another",
                vec![own.clone(), foreign.clone()],
                CROSS_ACCOUNT_MESSAGE,
            ),
        ];

        for (spelling, list, message) in rows {
            assert_refused(&router, &reader.case(spelling), reader, &list, message).await;
        }
    }
}

/// EVERY READER BOUNDS ITS LIST AT THE SAME CEILING: a list of at most
/// [`MAX_REQUESTED_IDENTIFIERS`] entries is answered and one entry past it is refused, naming
/// the member and the bound — and the length is judged BEFORE any entry is parsed, so a list
/// past the bound is refused for its length even when its entries are not ARNs of the member's
/// kind at all.
#[tokio::test]
async fn an_arn_list_longer_than_the_bound_is_refused_by_every_arn_set_reader() {
    let router = admitting_emulator().await;
    let bound = MAX_REQUESTED_IDENTIFIERS;

    for reader in &ARN_SET_READERS {
        let own = (reader.arn_of)(ACCOUNT);

        let at_bound: Vec<String> = (0..bound).map(|_| own.clone()).collect();
        assert_admitted(
            &router,
            &reader.case(&format!("{bound} entries")),
            reader,
            Some(&at_bound),
        )
        .await;

        let past_bound: Vec<String> = (0..=bound).map(|_| own.clone()).collect();
        assert_refused(
            &router,
            &reader.case(&format!("{} entries", bound + 1)),
            reader,
            &past_bound,
            &too_many_identifiers_message(reader.member, bound + 1),
        )
        .await;

        // The length is judged before the entries are: the same over-long list of entries that
        // are not ARNs of this member's kind is refused for its LENGTH, not for their form.
        let past_bound_wrong_kind: Vec<String> = (0..=bound)
            .map(|_| reader.not_this_kind.to_string())
            .collect();
        assert_refused(
            &router,
            &reader.case(&format!(
                "{} entries that are not ARNs of this kind",
                bound + 1
            )),
            reader,
            &past_bound_wrong_kind,
            &too_many_identifiers_message(reader.member, bound + 1),
        )
        .await;
    }
}
