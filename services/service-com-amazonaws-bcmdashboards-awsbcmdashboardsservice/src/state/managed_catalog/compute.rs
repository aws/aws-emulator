// SPDX-License-Identifier: CC0-1.0

//! The panels the `Compute` entry publishes.
//!
//! Recorded here are: the thirteen `WidgetId`s this entry publishes; the `SERVICE` values its
//! panels narrow the bill to ([`super::scopes::COMPUTE_SERVICES`]), and the narrower list its
//! Savings-Plans-coverage panel carries — the compute services a Savings Plan can cover
//! ([`super::scopes::SAVINGS_PLANS_COMPUTE_SERVICES`]); the cost-per-service
//! panel in full — the unblended `STACK` graph grouped by service over the trailing year with
//! its published title and description; the published title, description and
//! `PURCHASE_TYPE` grouping of the committed-vs-flexible panel; the published title,
//! description, `BAR` graph and `INSTANCE_TYPE` grouping of the cost-by-instance-type panel,
//! which the record shows drawn as a graph and NOT as a table; that the usage panel is
//! drawn as a `STACK` graph of `UsageQuantity` grouped by `USAGE_TYPE` and is published as
//! the EC2 running-hours panel, under that title and description; the published title,
//! description and `PLATFORM` grouping of the panel that splits the compute bill by
//! operating platform; the published title and description of the on-demand panel; the
//! published title, description and `AZ` grouping of the panel that reads the compute bill
//! Availability Zone by Availability Zone; and the running-hours COST panel in full — its
//! published title and description, its `USAGE_TYPE_GROUP` scope and its `PURCHASE_TYPE`
//! grouping.
//! Three of its panels are the EC2 and commitment panels the catalog also publishes on
//! another entry, so they are defined once in [`super::shared_panels`].
//!
//! The one panel whose prose the record does not disclose is the by-account table. Its scope
//! IS recorded, and it is not the compute family the entry's other panels report: a compound
//! `and` of the three EC2 charges, in the order its own filter lists them
//! ([`super::scopes::EC2_SERVICES_BY_ACCOUNT`]), and of the two discounted purchase types a
//! bill files compute capacity under ([`super::scopes::PURCHASE_TYPE_SAVINGS_PLANS_AND_SPOT`]),
//! reported as amortized cost grouped by `LINKED_ACCOUNT` and drawn as a table. Only its
//! title and description are this emulator's, written to that reading, since the model merely
//! bounds that text.

use crate::ops::types::Widget;

use super::panels::{
    all_of, cost_and_usage, dimension_filter, graph_display, monthly_cost, panel,
    savings_plans_coverage, table_display, trailing_year, wide_panel, DIMENSION_AZ,
    DIMENSION_INSTANCE_TYPE, DIMENSION_LINKED_ACCOUNT, DIMENSION_PLATFORM,
    DIMENSION_PURCHASE_TYPE, DIMENSION_SERVICE, DIMENSION_USAGE_TYPE, DIMENSION_USAGE_TYPE_GROUP,
    GRANULARITY_MONTHLY, METRIC_AMORTIZED_COST, METRIC_UNBLENDED_COST, METRIC_USAGE_QUANTITY,
    PANEL_WIDTH_WIDE, VISUAL_TYPE_BAR, VISUAL_TYPE_STACK,
};
use super::scopes::{
    COMPUTE_SERVICES, EC2_RUNNING_HOURS_USAGE_TYPE_GROUP, EC2_SERVICES_BY_ACCOUNT,
    PURCHASE_TYPE_ON_DEMAND, PURCHASE_TYPE_SAVINGS_PLANS_AND_SPOT,
    SAVINGS_PLANS_COMPUTE_SERVICES,
};
use super::shared_panels::{
    compute_commitment_utilization_on_compute_entry, ec2_reservation_coverage,
    ec2_reservation_utilization,
};

/// The published `WidgetId`s of this entry's own panels, from its recorded detail read.
const WIDGET_ID_COST_PER_SERVICE: &str = "5b409f68aa9093525bfe5195b04cb975";
const WIDGET_ID_COMMITTED_VS_FLEXIBLE: &str = "548b95216f045ec2f5da23067f8e3768";
const WIDGET_ID_COST_PER_PLATFORM: &str = "0241f9abbdbd20e3d93b196f40678f0f";
const WIDGET_ID_COST_PER_ACCOUNT: &str = "064adb1bb9690bf0fa1c85e9876c9ae4";
const WIDGET_ID_COST_PER_AVAILABILITY_ZONE: &str = "0874d882ac0b7b8d1343d6f54245ce8f";
const WIDGET_ID_SAVINGS_PLANS_COVERAGE: &str = "16d66087316cf44454a2efdc86c0e2cf";
const WIDGET_ID_USAGE_PER_USAGE_TYPE: &str = "176354389adbb656d157b533fd239069";
const WIDGET_ID_COST_PER_INSTANCE_TYPE: &str = "31d834ccdeedda0007ee07a0c2f5e811";
const WIDGET_ID_EC2_RUNNING_HOURS_COST: &str = "f8b45d4e6069b5b3ba5ff44dfb5394b0";
const WIDGET_ID_ON_DEMAND_SPEND: &str = "da7ad4ebb647e09f893b338b1cf42ad4";

/// The thirteen panels this entry publishes.
pub(super) fn widgets() -> Vec<Widget> {
    let compute = || dimension_filter(DIMENSION_SERVICE, &COMPUTE_SERVICES);
    vec![
        panel(
            WIDGET_ID_COST_PER_SERVICE,
            "Cost Per Compute Service",
            "Monthly unblended cost across your top spending compute services.",
            monthly_cost(
                METRIC_UNBLENDED_COST,
                &[DIMENSION_SERVICE],
                Some(compute()),
            ),
            graph_display(METRIC_UNBLENDED_COST, VISUAL_TYPE_STACK),
        ),
        panel(
            WIDGET_ID_COMMITTED_VS_FLEXIBLE,
            "Committed vs Flexible Compute Spend",
            "Monthly amortized compute cost split by purchase type.",
            monthly_cost(
                METRIC_AMORTIZED_COST,
                &[DIMENSION_PURCHASE_TYPE],
                Some(compute()),
            ),
            graph_display(METRIC_AMORTIZED_COST, VISUAL_TYPE_STACK),
        ),
        panel(
            WIDGET_ID_COST_PER_INSTANCE_TYPE,
            "Compute Cost By Instance Type",
            "Monthly unblended compute cost by instance type.",
            monthly_cost(
                METRIC_UNBLENDED_COST,
                &[DIMENSION_INSTANCE_TYPE],
                Some(compute()),
            ),
            graph_display(METRIC_UNBLENDED_COST, VISUAL_TYPE_BAR),
        ),
        panel(
            WIDGET_ID_COST_PER_PLATFORM,
            "Cost By Platform",
            "Monthly unblended Linux vs Windows cost split.",
            monthly_cost(
                METRIC_UNBLENDED_COST,
                &[DIMENSION_PLATFORM],
                Some(compute()),
            ),
            graph_display(METRIC_UNBLENDED_COST, VISUAL_TYPE_BAR),
        ),
        // The compute bill read Availability Zone by Availability Zone.
        panel(
            WIDGET_ID_COST_PER_AVAILABILITY_ZONE,
            "Compute Cost By Availability Zone",
            "Monthly unblended compute cost by availability zone.",
            monthly_cost(METRIC_UNBLENDED_COST, &[DIMENSION_AZ], Some(compute())),
            graph_display(METRIC_UNBLENDED_COST, VISUAL_TYPE_BAR),
        ),
        // The EC2 instance hours themselves, selected by the usage-type group a bill files
        // them under rather than by service — the quantity whose cost the running-hours cost
        // panel below reports.
        panel(
            WIDGET_ID_USAGE_PER_USAGE_TYPE,
            "EC2 Running Hours",
            "Monthly EC2 running hours by usage type.",
            cost_and_usage(
                METRIC_USAGE_QUANTITY,
                GRANULARITY_MONTHLY,
                trailing_year(),
                &[DIMENSION_USAGE_TYPE],
                Some(dimension_filter(
                    DIMENSION_USAGE_TYPE_GROUP,
                    &EC2_RUNNING_HOURS_USAGE_TYPE_GROUP,
                )),
            ),
            graph_display(METRIC_USAGE_QUANTITY, VISUAL_TYPE_STACK),
        ),
        // The two panels scoped by a purchase type INSIDE the compute bill, so each states
        // its scope as a compound `and` of the service family and the purchase type.
        panel(
            WIDGET_ID_ON_DEMAND_SPEND,
            "On Demand Spend By Compute Service",
            "Monthly unblended on-demand spend for compute services.",
            monthly_cost(
                METRIC_UNBLENDED_COST,
                &[DIMENSION_SERVICE],
                Some(all_of(vec![
                    compute(),
                    dimension_filter(DIMENSION_PURCHASE_TYPE, &PURCHASE_TYPE_ON_DEMAND),
                ])),
            ),
            graph_display(METRIC_UNBLENDED_COST, VISUAL_TYPE_BAR),
        ),
        // The discounted EC2 bill read account by account: the record scopes this panel by a
        // compound `and` of the three EC2 charges, in its own order, and the two discounted
        // purchase types — NOT the whole compute family the entry's other panels report — and
        // reports it amortized, as a table. Its prose is this emulator's, written to that
        // reading; the record's own title and description for it are not disclosed, and the
        // model only bounds them (`WidgetTitle` 2..50, `Description` 1..200).
        wide_panel(
            WIDGET_ID_COST_PER_ACCOUNT,
            "EC2 Savings Plans And Spot Cost By Account",
            "Monthly amortized EC2 cost bought as Savings Plans or Spot, by linked account.",
            PANEL_WIDTH_WIDE,
            monthly_cost(
                METRIC_AMORTIZED_COST,
                &[DIMENSION_LINKED_ACCOUNT],
                Some(all_of(vec![
                    dimension_filter(DIMENSION_SERVICE, &EC2_SERVICES_BY_ACCOUNT),
                    dimension_filter(
                        DIMENSION_PURCHASE_TYPE,
                        &PURCHASE_TYPE_SAVINGS_PLANS_AND_SPOT,
                    ),
                ])),
            ),
            table_display(),
        ),
        // What those instance hours COST, split by the purchase option they were bought
        // under: the same usage-type-group scope as the hours panel above, reported as
        // amortized cost rather than as a quantity.
        panel(
            WIDGET_ID_EC2_RUNNING_HOURS_COST,
            "EC2 Running Hours Cost By Purchase Option",
            "Monthly amortized EC2 running-hours cost split by purchase option.",
            monthly_cost(
                METRIC_AMORTIZED_COST,
                &[DIMENSION_PURCHASE_TYPE],
                Some(dimension_filter(
                    DIMENSION_USAGE_TYPE_GROUP,
                    &EC2_RUNNING_HOURS_USAGE_TYPE_GROUP,
                )),
            ),
            graph_display(METRIC_AMORTIZED_COST, VISUAL_TYPE_STACK),
        ),
        // The share of the eligible compute spend the Savings Plans cover: a coverage
        // reading, so it runs the `savingsPlansCoverage` query rather than a cost one, and
        // it is narrowed to the compute services a Savings Plan can cover rather than to
        // every compute service this entry reports.
        wide_panel(
            WIDGET_ID_SAVINGS_PLANS_COVERAGE,
            "Compute Savings Plans Coverage",
            "Shows percentage of eligible compute on-demand usage covered by Savings Plans.",
            PANEL_WIDTH_WIDE,
            savings_plans_coverage(
                trailing_year(),
                Some(dimension_filter(
                    DIMENSION_SERVICE,
                    &SAVINGS_PLANS_COMPUTE_SERVICES,
                )),
            ),
            table_display(),
        ),
        // The commitment panels this entry shares with the dashboards published for the
        // commitments themselves.
        ec2_reservation_utilization(),
        ec2_reservation_coverage(),
        compute_commitment_utilization_on_compute_entry(),
    ]
}
