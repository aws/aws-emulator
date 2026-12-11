// SPDX-License-Identifier: CC0-1.0

//! What a code-signing configuration's `AllowedPublishers` HOLDS once it is stored.
//!
//! `AllowedPublishers$SigningProfileVersionArns` is "The Amazon Resource Name (ARN) for each
//! of the signing profiles. A signing profile defines a trusted user who can sign a code
//! package" (`smithy_query(query="shape", shape="AllowedPublishers")`, `@required`,
//! `@length(min: 1, max: 20)`). The member is therefore a SET of publishers rather than a
//! sequence: one signing profile version named twice names one trusted publisher, and
//! naming it again neither adds a publisher nor spends one of the twenty the member admits.
//! So a write stores the DISTINCT publishers it was given, each one at the position it was
//! first named, and every read of the configuration serves that set. RECORDED from AWS's own
//! answer to a `CreateCodeSigningConfig` that repeated one signing-profile-version ARN to
//! fill the member, which reads back as a single entry.
//!
//! It is applied by both writes that state the member — `CreateCodeSigningConfig` and
//! `UpdateCodeSigningConfig`, the two operations whose input carries an `AllowedPublishers`
//! — so the configuration a create stores and the configuration an update leaves behind are
//! the same kind of set, and no read has to collapse anything.

/// The publishers a write STORES for the `stated` ones: each distinct signing profile version
/// ARN, in the order it was first named.
///
/// Distinctness is of the ARN as written, because an ARN identifies one signing profile
/// version exactly and this model places no case or whitespace rule on the member — so two
/// entries name one publisher when they are the same string.
#[must_use]
pub fn distinct_signing_profile_version_arns(stated: &[String]) -> Vec<String> {
    let mut held: Vec<String> = Vec::with_capacity(stated.len());
    for arn in stated {
        if !held.iter().any(|kept| kept == arn) {
            held.push(arn.clone());
        }
    }
    held
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ARN form the member carries, built per profile and version so no two rows share a
    /// publisher by accident.
    fn profile_version(profile: &str, version: u32) -> String {
        format!(
            "arn:aws:signer:us-east-1:000000000000:/signing-profiles/{profile}/{version:010}"
        )
    }

    /// One collection of publishers, as a request states one.
    fn stated(arns: &[String]) -> Vec<String> {
        arns.to_vec()
    }

    /// RULE: a stored `AllowedPublishers` holds the distinct signing profile versions it was
    /// given, each at the position it was first named.
    ///
    /// The rows span what the rule generalises over: how many publishers are named, how many
    /// of them repeat, where the repeats sit, and the member's own published ceiling of 20
    /// entries (`@length(min: 1, max: 20)`), filled with one publisher and with twenty.
    #[test]
    fn stored_publishers_are_the_distinct_ones_in_first_stated_order() {
        let one = profile_version("alpha", 1);
        let two = profile_version("beta", 1);
        let three = profile_version("alpha", 2);
        let rows: Vec<(&str, Vec<String>, Vec<String>)> = vec![
            (
                "one publisher, named once",
                std::slice::from_ref(&one).to_vec(),
                vec![one.clone()],
            ),
            (
                "one publisher repeated to the member's ceiling of 20",
                std::iter::repeat_n(one.clone(), 20).collect(),
                vec![one.clone()],
            ),
            (
                "twenty distinct publishers at the member's ceiling",
                (1..=20).map(|version| profile_version("alpha", version)).collect(),
                (1..=20).map(|version| profile_version("alpha", version)).collect(),
            ),
            (
                "three distinct publishers, kept in the order they were named",
                stated(&[three.clone(), one.clone(), two.clone()]),
                vec![three.clone(), one.clone(), two.clone()],
            ),
            (
                "a repeat after an intervening publisher keeps the first position",
                stated(&[one.clone(), two.clone(), one.clone()]),
                vec![one.clone(), two.clone()],
            ),
            (
                "two versions of one profile are two publishers",
                stated(&[one.clone(), three.clone(), one.clone(), three.clone()]),
                vec![one.clone(), three.clone()],
            ),
            ("no publisher at all", Vec::new(), Vec::new()),
        ];
        for (case, given, expected) in rows {
            let actual = distinct_signing_profile_version_arns(&given);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
