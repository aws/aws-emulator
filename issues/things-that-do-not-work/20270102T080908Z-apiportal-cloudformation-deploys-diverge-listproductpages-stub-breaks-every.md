Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apiportal__cloudformation.deploy-apiportal-product-and-page-read-back-then-page-drop-and-stack-delete apiportal__cloudformation.deploy-apiportal-product-page-with-unknown-product-id-rejected apiportal__cloudformation.deploy-product-page-for-unknown-product-rejected apiportal__cloudformation.deploy-product-page-move-to-unknown-product-rejected-and-page-kept apiportal__cloudformation.deploy-product-page-moved-to-another-product-is-replaced-under-it apiportal__cloudformation.deploy-product-page-reads-back-and-dropping-it-leaves-the-product apiportal__cloudformation.deploy-product-page-round-trip-then-child-and-stack-delete apiportal__cloudformation.deploy-product-page-with-unknown-product-id-rejected apiportal__cloudformation.deploy-product-read-only-product-id-in-template-yields-a-minted-id
Issue-Key: apiportal__cloudformation|ListProductPages|NotImplemented
Issue-Key: apiportal__cloudformation.deploy-product-read-only-product-id-in-template-yields-a-minted-id|run#6|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.apiportal#APIPortalControlService
Issue-Trace-Services: com.amazonaws.apiportal#APIPortalControlService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 14f95e8da4cdf3b63b3a1165c3a0d414ead8e146

# apiportal+CloudFormation deploys diverge: ListProductPages stub breaks every product-page stack check, and a template-set read-only ProductId rolls the stack back

> _Note: this issue was identified against the code base at commit `14f95e8da4cdf3b63b3a1165c3a0d414ead8e146`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListProductPages

## Description
Two distinct root causes in the cross-service apiportal+CloudFormation deploy surface. Both were reached through CloudFormation stacks that deploy AWS::APIPortal::Product / AWS::APIPortal::ProductPage resources and then read the resources back through the apiportal data plane.

Cause 1 of 2: ListProductPages is an unimplemented scaffold stub, so no CloudFormation-deployed product page can be read back or refused.
  AWS: Smithy (com.amazonaws.apiportal#ListProductPages) binds GET /products/{productId}/productpages, returns 200 with a required `items` (ProductPageList) plus optional `nextToken`, is @readonly and @paginated (inputToken/outputToken nextToken, pageSize maxResults, items items). Its modeled errors are AccessDeniedException(403), BadRequestException(400), LimitExceededException(429) and ResourceNotFoundException(404); NotImplemented is not among them. For a productId that satisfies the member constraints (@length 10-30, @pattern ^[a-z0-9]+$) but names no product, the recorded behavior is 404 ResourceNotFoundException with message "Product not found" — that is the message's complete fixed text, it has no variable parts. For a product that exists, the recording expects a 200 whose `items` lists exactly the pages deployed under it (empty list when the stack dropped its page).
  Emulator: every ListProductPages call answers the scaffold refusal — error code `NotImplemented`, message "operation ListProductPages is scaffolded but not implemented in this emulator" (botocore: "An error occurred (NotImplemented) when calling the ListProductPages operation: ..."). One check graded the refusal directly and reports expected ('ResourceNotFoundException', 'Product not found'), got ('NotImplemented', 'operation ListProductPages is scaffolded but not implemented in this emulator'); the other seven aborted on the raised ClientError mid-scenario.
  Why: a client that deploys an AWS::APIPortal::ProductPage through CloudFormation cannot enumerate the pages of a product at all — it gets neither the page list nor the modeled 404, so stack verification, drift checks and "page was dropped" reconciliation all fail, and the unmodeled NotImplemented code is not in any generated client's error union so it surfaces as a generic client error instead of ResourceNotFoundException.
  Fix: implement the ListProductPages handler (services/service-com-amazonaws-apiportal-apiportalcontrolservice/src/ops/list_product_pages.rs) over the product-page state — productId lookup, ResourceNotFoundException when the product is absent, nextToken/maxResults paging over `items`. The apiportal-scoped stub issue 20261226T230651Z-apiportal-listproductpages-stub.md names the same stub; it does not carry these cross-service deploy checks, which are listed here so they are re-replayed once the handler lands.
  Traces: apiportal__cloudformation.deploy-apiportal-product-and-page-read-back-then-page-drop-and-stack-delete, apiportal__cloudformation.deploy-apiportal-product-page-with-unknown-product-id-rejected, apiportal__cloudformation.deploy-product-page-for-unknown-product-rejected, apiportal__cloudformation.deploy-product-page-move-to-unknown-product-rejected-and-page-kept, apiportal__cloudformation.deploy-product-page-moved-to-another-product-is-replaced-under-it, apiportal__cloudformation.deploy-product-page-reads-back-and-dropping-it-leaves-the-product, apiportal__cloudformation.deploy-product-page-round-trip-then-child-and-stack-delete, apiportal__cloudformation.deploy-product-page-with-unknown-product-id-rejected.

Cause 2 of 2: an AWS::APIPortal::Product whose template also sets the read-only ProductId property fails to create and rolls the whole stack back.
  AWS: recorded behavior only, corroborated by the model — CreateProduct's input (CreateProductRequest) declares only displayName, description, tags and apiSelectionConfiguration; there is no productId input member, and productId is an output-only value (@length 10-30, @pattern ^[a-z0-9]+$, mirrored in productArn's pattern .../products/[a-z0-9]{10,30}). ProductId is therefore a read-only resource property: the recording shows the stack reaching CREATE_COMPLETE, the product created under an id API Portal mints (not the template's value), Ref resolving to arn:<partition>:apiportal:<region>:<account>:products/<minted-id>, Fn::GetAtt Item.ProductId returning that same minted id, ListProducts/GetProduct agreeing on it, and GetProduct on the id the template named refusing with ResourceNotFoundException "Product not found". Deleting the stack removes the product.
  Emulator: the resource create fails and the stack ends ROLLBACK_COMPLETE. Stack events show the logical resource going CREATE_FAILED then DELETE_COMPLETE and the stack ROLLBACK_COMPLETE, so the product is never created and no minted id is ever handed back through Ref or GetAtt.
  Why: any template that carries a read-only property — as CDK- and importer-generated templates routinely do when round-tripping an existing resource — cannot be deployed at all; the client sees a rolled-back stack instead of a created product, and the minted-id contract (Ref/GetAtt/ListProducts agreeing on one server-assigned id) is never exercised.
  Fix: the CloudFormation engine's resource provider for AWS::APIPortal::Product — its property handling must drop read-only properties (ProductId) from the CreateProduct call instead of failing the resource, and its Ref/GetAtt resolution must return the product ARN and the minted productId.
  Traces: apiportal__cloudformation.deploy-product-read-only-product-id-in-template-yields-a-minted-id.

## Evidence
Cause 1 — expected vs actual:
  expected: ('ResourceNotFoundException', 'Product not found') [HTTP 404]
  actual:   ('NotImplemented', 'operation ListProductPages is scaffolded but not implemented in this emulator')
Raised as: botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ListProductPages operation: operation ListProductPages is scaffolded but not implemented in this emulator
For an existing product the same stub refusal replaces the expected 200 { items: [...], nextToken? }, so the seven happy-path/move/drop scenarios abort on the raised ClientError before they can compare page lists.

Cause 2 — expected vs actual:
  expected: DescribeStacks StackStatus == 'CREATE_COMPLETE'; Outputs ItemId == a minted product id matching ^[a-z0-9]{1,30}$ and != the template's 'chosenproductid0'; Outputs ItemRef == arn:<partition>:apiportal:<region>:<account>:products/<ItemId>; GetProduct(productId='chosenproductid0') refused with ResourceNotFoundException 'Product not found'.
  actual:   AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Item', 'CREATE_FAILED'), ('Item', 'DELETE_COMPLETE'), ('<stack-name>', 'ROLLBACK_COMPLETE')]
(The stack name and the concrete minted/chosen id values are per-run; the requirement is the status and the id/ARN shapes, not those literals.)

## Steps to Reproduce
Cause 1:
1. cloudformation:CreateStack with a template containing an AWS::APIPortal::Product and an AWS::APIPortal::ProductPage under it; wait for CREATE_COMPLETE.
2. Call apiportal ListProductPages(productId=<the deployed product id>) (or paginate list_product_pages). Observe the NotImplemented refusal instead of 200 with `items`.
3. Call apiportal ListProductPages(productId=<a well-formed id, 10-30 chars of [a-z0-9], that names no product>). Observe NotImplemented instead of 404 ResourceNotFoundException 'Product not found'.

Cause 2:
1. cloudformation:CreateStack with a template whose single resource is {"Item": {"Type": "AWS::APIPortal::Product", "Properties": {"DisplayName": <name>, "Description": <text>, "ProductId": "chosenproductid0"}}} and Outputs {"ItemRef": {"Ref": "Item"}, "ItemId": {"Fn::GetAtt": ["Item", "ProductId"]}}.
2. Poll DescribeStacks(StackName=<StackId>). Observe ROLLBACK_COMPLETE with the Item resource CREATE_FAILED, instead of CREATE_COMPLETE with ItemId a minted id different from 'chosenproductid0' and ItemRef the product ARN built from it.
