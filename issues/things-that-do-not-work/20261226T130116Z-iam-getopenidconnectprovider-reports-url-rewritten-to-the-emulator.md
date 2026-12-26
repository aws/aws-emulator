Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iam.get-open-id-connect-provider-contract iam.op-contract-create-openid-connect-provider
Issue-Shape-Id: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Key: iam.get-open-id-connect-provider-contract|run#9|AssertionError|assert resp["Url"] == expected_url, f"expected scheme-stripped Url {expected_url!r}, got {resp['Url']!r}"
Issue-Key: iam.op-contract-create-openid-connect-provider|run#7|AssertionError|assert got["Url"] == oidc_url.removeprefix("https://"), (
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 901d5961234d241c59693ac5a81a8d290580d580

# iam: GetOpenIDConnectProvider reports Url rewritten to the emulator's own listening authority instead of the registered scheme-stripped issuer

> _Note: this issue was identified against the code base at commit `901d5961234d241c59693ac5a81a8d290580d580`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetOpenIDConnectProvider

## Description
Cause 1 of 1: a read of an OIDC provider whose registered issuer host is one of AWS's own endpoint hosts (e.g. a Cognito user pool issuer, or an EKS oidc.eks.<region>.amazonaws.com issuer) reports Url with that authority REPLACED by the address this emulator is served at, keeping only the registered path. The provider is stored correctly — the ARN is still derived from the registered host-and-path — so the value a read announces no longer matches the provider's own identity. Failing checks: iam.get-open-id-connect-provider-contract, iam.op-contract-create-openid-connect-provider.

AWS: Smithy (services/service-com-amazonaws-iam-awsidentitymanagementv20100508/smithy-model) — CreateOpenIDConnectProvider$Url is OpenIDConnectProviderUrlType and its doc says "The URL of the identity provider. The URL must begin with https:// and should correspond to the iss claim in the provider's OpenID Connect ID tokens. Per the OIDC standard, path components are allowed but query parameters are not"; GetOpenIDConnectProvider$Url is documented as "The URL that the IAM OIDC provider resource object is associated with". The model does not transform the value; recorded behavior only for the read: IAM stores and returns the REGISTERED URL with the https:// scheme stripped and every other character kept — host, any port, and the whole path — i.e. GetOpenIDConnectProvider(Url) == request Url with 'https://' removed, for every issuer including AWS-hosted ones. That is also the text the provider's ARN (arn:aws:iam::<account>:oidc-provider/<url>) and the 'Federated' oidc-provider principal of a trust policy are built from.

Emulator: for an issuer whose authority is an AWS endpoint host, the read substitutes the authority this process is reached on, so a provider registered at https://cognito-idp.<region>.amazonaws.com/<poolId> reads back as '<emulator-host>:<port>/<poolId>'. This is deliberate in the code (services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/state/open_id_connect_provider_urls.rs — announced_open_id_connect_url / OpenIdConnectProviderRecord::reported_url, gated on addresses_an_aws_endpoint), but it is not what IAM answers.

Why: the reported Url is not a locator clients merely dereference — it is the provider's identity. A client that reads a provider and then builds arn:aws:iam::<account>:oidc-provider/<Url>, writes that string as the Federated principal of a role trust policy, compares it with the issuer configured in its own application, or asserts a create/read round trip, gets a value that matches nothing the account holds: the ARN it composes names no provider, the trust policy it writes trusts an issuer that is not registered, and the round trip fails. The substitution also makes the read disagree with the duplicate-create refusal and the ARN, which both still carry the registered text.

Fix: the read projection of the provider's Url — OpenIdConnectProviderRecord::reported_url and announced_open_id_connect_url in services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/state/open_id_connect_provider_urls.rs, reached from the GetOpenIDConnectProvider handler (and every other reader of a provider's Url). The member must report the stored, scheme-stripped registered issuer unchanged; an address this emulator answers at is not part of this member's contract.

Note: open issue 20261225T144019Z-iam-createopenidconnectprovider-the-duplicate-url-entityalreadyexists-message-is covers the duplicate-URL EntityAlreadyExists MESSAGE on the same operation pair and lists iam.op-contract-create-openid-connect-provider among its trace ids; it does NOT cover this Url rewrite, which is a separate cause in the read projection and is what both checks above now fail on, before any duplicate create is attempted.

Traces: iam.get-open-id-connect-provider-contract (assertion at check line 32), iam.op-contract-create-openid-connect-provider (assertion at check line 27). Code cited above: state/open_id_connect_provider_urls.rs lines 89-169; ops/create_open_id_connect_provider.rs lines 263-271 and 425-452 show the registered text IS stored intact.

## Evidence
iam.get-open-id-connect-provider-contract [mismatch] — AssertionError: expected scheme-stripped Url 'cognito-idp.us-west-2.amazonaws.com/us-west-2_d9cdc8f5e', got '127.0.0.1:38991/us-west-2_d9cdc8f5e'.

iam.op-contract-create-openid-connect-provider [mismatch] — AssertionError: expected Url 'https://cognito-idp.us-west-2.amazonaws.com/us-west-2_277b6ffee' (scheme stripped), got '127.0.0.1:35155/us-west-2_277b6ffee'.

The requirement is structural, not the literal values: for a CreateOpenIDConnectProvider(Url="https://<authority>/<path>"), GetOpenIDConnectProvider must report Url == "<authority>/<path>" — the authority and path the REQUEST carried. The pool ids, host and port above are per-run values; what diverges is that the registered authority ('cognito-idp.<region>.amazonaws.com') is replaced by the emulator's own listening authority while the path is kept. In both checks the remaining assertions (ClientIDList echo, a non-empty list of 40-char hex thumbprints, CreateDate present) were never reached.

## Steps to Reproduce
1. Create any OIDC issuer whose host is an AWS endpoint host — e.g. cognito-idp.create_user_pool(...) and form url = f"https://cognito-idp.{region}.amazonaws.com/{pool_id}".
2. iam.create_open_id_connect_provider(Url=url, ClientIDList=["sts.amazonaws.com"]) — returns an ARN whose resource part is the registered host-and-path.
3. iam.get_open_id_connect_provider(OpenIDConnectProviderArn=<that arn>) — observe Url == "<emulator-host>:<port>/<pool_id>" instead of url.removeprefix("https://").
4. Note the self-inconsistency: arn:aws:iam::<account>:oidc-provider/<reported Url> names no provider, while the ARN returned in step 2 carries the registered text.
5. Re-replay both checks in trace_ids to confirm a fix.
