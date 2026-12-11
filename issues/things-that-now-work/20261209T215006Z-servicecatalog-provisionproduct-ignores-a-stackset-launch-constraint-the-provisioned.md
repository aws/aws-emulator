Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: servicecatalog.stackset-provisioned-product-lists-its-stack-instance
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog.stackset-provisioned-product-lists-its-stack-instance|run#37|AssertionError|assert (detail["Type"], detail["Status"]) == ("CFN_STACKSET", "AVAILABLE"), (
Issue-Commit: 10a0108f33a542c71a7b8058b06b381a8c3e956a

# ProvisionProduct ignores a STACKSET launch constraint: the provisioned product is CFN_STACK instead of CFN_STACKSET

> _Note: this issue was identified against the code base at commit `10a0108f33a542c71a7b8058b06b381a8c3e956a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ProvisionProduct

## Description
Cause 1 of 1: a product launched through a portfolio constraint of Type "STACKSET" is provisioned as a single CloudFormation stack, not as a CloudFormation stack set, so DescribeProvisionedProduct classifies it CFN_STACK. Failing check: servicecatalog.stackset-provisioned-product-lists-its-stack-instance.

AWS: CreateConstraint with Type="STACKSET" and Parameters {"Version":"2.0","Properties":{"AccountList":[...],"RegionList":[...],"AdminRole":<arn>,"ExecutionRole":<name>}} makes every launch of that product in that portfolio deploy through a CloudFormation stack set (AWS docs: Service Catalog stack set constraints). The launch therefore produces a stack-set-backed provisioned product: Smithy ProvisionedProductDetail.Type documents "The type of provisioned product. The supported values are CFN_STACK, CFN_STACKSET, TERRAFORM_OPEN_SOURCE, TERRAFORM_CLOUD, and EXTERNAL", and a stack-set launch reports CFN_STACKSET with Status AVAILABLE once the record reaches SUCCEEDED. ListStackInstancesForProvisionedProduct (modeled output member StackInstances) then returns one entry per account x region named by the constraint, with StackInstanceStatus CURRENT, and the launch record's RecordOutputs carry the output key CloudformationStackSetARN whose value is the ARN of the stack set CloudFormation itself reports (arn:aws:cloudformation:<region>:<account>:stackset/<stack-set-name>:<uuid> — only the fixed arn/partition/service/resource-type text is a requirement; region, account, name and uuid come from the request and the emulator's state).

Emulator: the launch is accepted and settles SUCCEEDED/AVAILABLE, but DescribeProvisionedProduct returns ProvisionedProductDetail.Type = "CFN_STACK" with Status "AVAILABLE" — the STACKSET constraint is not consulted when the product is provisioned, and a plain stack is deployed instead. The check asserts (Type, Status) == ("CFN_STACKSET", "AVAILABLE") and fails with "the provisioned product is 'CFN_STACK' in 'AVAILABLE'". Hypothesis (not reached by the check, which aborts at that assertion): because no stack set is created, ListStackInstancesForProvisionedProduct for this provisioned product can only return an empty StackInstances list, the record's RecordOutputs can carry no CloudformationStackSetARN, and CloudFormation's ListStackInstances has no stack set to report.

Why: a client that governs multi-account/multi-Region rollouts through Service Catalog stack set constraints cannot tell a stack-set product from an ordinary stack product, and cannot enumerate where the product was deployed. Anything that branches on ProvisionedProductDetail.Type (console views, deployment tooling, drift/compliance sweeps) takes the single-stack path, and the per-account/per-Region stack-instance inventory the constraint exists to produce is absent. The launch silently succeeds, so the divergence surfaces only as missing deployments in the other accounts and Regions.

Fix: the ProvisionProduct handler (its launch path for a product whose portfolio association carries a STACKSET constraint) must resolve that constraint, deploy via a CloudFormation stack set using the constraint's AdminRole/ExecutionRole/AccountList/RegionList, stamp the resulting provisioned product's Type as CFN_STACKSET in provisioned-product state, record the stack set ARN as the launch record's CloudformationStackSetARN output, and back ListStackInstancesForProvisionedProduct from that stack set's instances.

Traces: servicecatalog.stackset-provisioned-product-lists-its-stack-instance (the only failing check grounded in this cause). Handler: services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/src/ops/provision_product.rs (and ops/list_stack_instances_for_provisioned_product.rs for the instance listing). No open Service Catalog issue covers this: the open issues 20261209T145314Z-servicecatalog-service-catalog-loses-association-and-lifecycle-state-artifact.md and 20261209T145314Z-servicecatalog-service-catalog-error-paths-skip-duplicate-in-use.md concern association/lifecycle state and error wording, not the STACKSET launch mode.

## Evidence
Expected (AWS): after provisioning a CLOUD_FORMATION_TEMPLATE product whose portfolio carries a STACKSET constraint for this account and Region, DescribeProvisionedProduct returns ProvisionedProductDetail.Type == "CFN_STACKSET" and Status == "AVAILABLE"; ListStackInstancesForProvisionedProduct returns exactly one StackInstance {Account: <this account>, Region: <this Region>, StackInstanceStatus: "CURRENT"}; the launch record's RecordOutputs contain CloudformationStackSetARN = arn:aws:cloudformation:<region>:<account>:stackset/<name>:<uuid>.

Actual (emulator): the launch record settles SUCCEEDED, but DescribeProvisionedProduct returns Type "CFN_STACK" with Status "AVAILABLE".

Replay output:
  [mismatch] servicecatalog.stackset-provisioned-product-lists-its-stack-instance
  File "check_servicecatalog_stackset_provisioned_product_lists_its_stack_instance.py", line 261, in run
    assert (detail["Type"], detail["Status"]) == ("CFN_STACKSET", "AVAILABLE")
  AssertionError: the provisioned product is 'CFN_STACK' in 'AVAILABLE'

## Steps to Reproduce
1. Create IAM roles for the stack set administration role (trusted by cloudformation.amazonaws.com) and the execution role, plus a launcher role with servicecatalog/cloudformation permissions.
2. Upload a small CloudFormation template to S3 and CreateProduct (ProductType=CLOUD_FORMATION_TEMPLATE, ProvisioningArtifactParameters.Info.LoadTemplateFromURL = that object URL).
3. CreatePortfolio, AssociateProductWithPortfolio, AssociatePrincipalWithPortfolio for the launcher role.
4. CreateConstraint(PortfolioId, ProductId, Type="STACKSET", Parameters=json {"Version":"2.0","Properties":{"AccountList":["self"],"RegionList":[<region>],"AdminRole":<admin role arn>,"ExecutionRole":<execution role name>}}).
5. Signed as the launcher role, ListLaunchPaths for the product and ProvisionProduct with that PathId and the artifact id.
6. Poll DescribeRecord until the launch leaves CREATED/IN_PROGRESS/IN_PROGRESS_IN_ERROR; it reaches SUCCEEDED.
7. Call DescribeProvisionedProduct(Id=<provisioned product id>): ProvisionedProductDetail.Type is "CFN_STACK" where AWS returns "CFN_STACKSET".
8. Call ListStackInstancesForProvisionedProduct(ProvisionedProductId=<id>) and inspect the record's RecordOutputs for CloudformationStackSetARN: no stack set exists to report.
