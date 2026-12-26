// SPDX-License-Identifier: CC0-1.0

//! A TIMESTAMP member of a response rendered at the fractional-second width the service
//! answering it reports an instant at — a fixed three digits, where the framework's writer
//! prints whatever width the value happens to carry.
//!
//! # The gap this closes
//!
//! RFC 3339 makes the fractional-second component optional and leaves its width to the
//! writer, so a `date-time` member's text is not settled by the format alone: the width is a
//! property of the SERVICE answering it ([`FractionalSeconds`], where that rule lives). The
//! framework's XML writer hands a timestamp to `aws_smithy_types`' own RFC-3339 formatter
//! (`vendor/smithy-schema-server/src/xml.rs`'s `write_timestamp`), which prints the value's
//! own precision with trailing zeros removed — so one instant leaves as `…:47.88037Z`, the
//! next as `…:47.4Z`, and an instant that landed on a whole second leaves with no fraction at
//! all. A service that answers the fixed millisecond form therefore answers three widths, and
//! a client comparing, sorting or re-parsing the text with a fixed-width reader is handed a
//! value that service never emits.
//!
//! The structural fix belongs in that writer, which a service crate cannot edit (`vendor/` is
//! read-only), so this module closes it on the SERVICE side at the typed [`Operation`] seam —
//! the seam the sibling rendering gap for a floating-point member is closed at
//! ([`crate::query_decimal_floats`]).
//!
//! # What it is made of
//!
//! Nothing about the rendering is written here. The walk that rewrites a timestamp leaf — and
//! re-enters a structure, a list and a map so the rule reaches every depth, since the member
//! carrying an instant is rarely the output's own — is [`crate::date_time_json`]'s
//! ([`DateTimes`]), the tree's one rewrite of such a leaf, and so is the TEXT it writes. This
//! module is the OPERATION half: a service answering an XML protocol has no codec seam to hand
//! that walk to (the JSON families wrap their codec), so the output is wrapped on its way out
//! of the handler instead. Everything that walk states holds here: a member declaring its own
//! `@timestampFormat` keeps the format the model gave it, an instant the formatter cannot
//! express keeps the codec's rendering, and a `Document` leaf is forwarded untouched. A
//! modelled ERROR shape is outside it — the wrapper rewrites the success output alone — so a
//! service whose faults carry an instant words that fault's width itself.
//!
//! # How a service serves its operations through it
//!
//! Exactly as it serves them through any other wrapper of this crate — from the table where
//! its operations are constructed:
//!
//! ```ignore
//! table.serve_behind(
//!     crate::ops::describe_load_balancers::DescribeLoadBalancers::new(engine),
//!     CallKind::Reporting,
//!     |operation, envelope| at_millisecond_precision(operation, envelope),
//! );
//! ```
//!
//! The wrapper runs the framework's own deserialize -> validate -> handle -> serialize
//! sequence ([`smithy_server_runtime::run_operation_http`]) and forwards the wrapped
//! operation's modelled auth schemes, so no status, code or message is this module's.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
use aws_smithy_schema::Schema;
use smithy_server_runtime::{
    BoxFuture, ErasedOperation, Operation, OperationContext, PreDispatchProtocol, Service,
};

use crate::date_time_json::{DateTimeMembers, DateTimes, FractionalSeconds};

/// One output shape, serialized with every timestamp rendered at `fraction`.
///
/// Built by [`FixedWidthTimestampsOperation`]; there is no reason to name this type
/// elsewhere.
pub struct FixedWidthTimestamps<T> {
    /// The output the handler built.
    output: T,
    /// The width every instant of it is written at.
    fraction: FractionalSeconds,
}

impl<T: SerializableStruct> SerializableStruct for FixedWidthTimestamps<T> {
    fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
        // Every format-less timestamp member, which is what a model declaring no
        // `@timestampFormat` anywhere — the usual shape of a Query model — reports an instant
        // in; a member that DOES declare one is left to the codec by the walk itself.
        DateTimes::at(&self.output, DateTimeMembers::Every, self.fraction).serialize_members(s)
    }
}

/// One modelled operation served with every timestamp of its response rendered at one width.
pub struct FixedWidthTimestampsOperation<O> {
    /// The operation that serves the call.
    operation: O,
    /// The width every instant of its response is written at.
    fraction: FractionalSeconds,
    /// The protocol envelope the framework renders a pre-dispatch failure of this operation
    /// in — the same value the generated shim passes.
    pre_dispatch: PreDispatchProtocol<'static>,
}

/// Serve `operation` — already constructed — with every timestamp of its response rendered as
/// ISO 8601 UTC with exactly three fractional-second digits, with its pre-dispatch failures
/// rendered in `pre_dispatch`.
///
/// The width a service answers is a property of that service, so it is named at the call site;
/// this is the millisecond one, which is what an AWS Query service reporting an instant
/// answers.
pub fn at_millisecond_precision<O: Operation>(
    operation: O,
    pre_dispatch: PreDispatchProtocol<'static>,
) -> FixedWidthTimestampsOperation<O> {
    FixedWidthTimestampsOperation {
        operation,
        fraction: FractionalSeconds::Milliseconds,
        pre_dispatch,
    }
}

impl<O: Operation> Operation for FixedWidthTimestampsOperation<O> {
    type Input = O::Input;
    type Output = FixedWidthTimestamps<O::Output>;
    type Error = O::Error;

    const NAME: &'static str = O::NAME;
    const INPUT_SCHEMA: &'static Schema = O::INPUT_SCHEMA;
    const OUTPUT_SCHEMA: &'static Schema = O::OUTPUT_SCHEMA;
    const SUCCESS_STATUS: u16 = O::SUCCESS_STATUS;

    async fn handle(
        &self,
        input: Self::Input,
        ctx: &OperationContext<'_>,
    ) -> Result<Self::Output, Self::Error> {
        // The handler's own answer, untouched: only how it is RENDERED changes, which is the
        // wrapper around it rather than anything about the output it built.
        let fraction = self.fraction;
        // Awaited through a POINTER: this body is compiled once per wrapped operation, so a
        // future carrying the handler's whole state inline would make each copy as large as
        // its handler.
        Box::pin(self.operation.handle(input, ctx))
            .await
            .map(|output| FixedWidthTimestamps { output, fraction })
    }
}

impl<O> ErasedOperation for FixedWidthTimestampsOperation<O>
where
    O: Operation + ErasedOperation,
{
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The framework's own per-request sequence, driven with THIS wrapper as the
            // operation: the handler it calls is the wrapped one, so the only difference is
            // the serializer the output is written with. Nothing is awaited after it, which is
            // what a layer wrapped inside this one (an audit recorder) requires of a wrapper
            // around it.
            smithy_server_runtime::run_operation_http(self, svc, req, ctx, self.pre_dispatch).await
        })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // The wrapped operation's modelled schemes: wrapping must not change which
        // credentials sign a call.
        self.operation.auth_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::{FixedWidthTimestamps, FractionalSeconds};
    use aws_smithy_schema::serde::{SerdeError, SerializableStruct, ShapeSerializer};
    use aws_smithy_schema::{Schema, ShapeId, ShapeType};
    use aws_smithy_types::{BigDecimal, BigInteger, DateTime, Document};

    /// A member schema of each kind the rows below write, named the way a model names one.
    static TIMESTAMP: Schema = Schema::new(
        ShapeId::from_static("test#Shape$At", "test", "Shape$At"),
        ShapeType::Timestamp,
    );
    static STRING: Schema = Schema::new(
        ShapeId::from_static("test#Shape$Name", "test", "Shape$Name"),
        ShapeType::String,
    );
    static STRUCTURE: Schema = Schema::new(
        ShapeId::from_static("test#Shape", "test", "Shape"),
        ShapeType::Structure,
    );
    static LIST: Schema = Schema::new(
        ShapeId::from_static("test#Output$Shapes", "test", "Output$Shapes"),
        ShapeType::List,
    );

    /// What one walk wrote, as `<member> = <text>` pairs in the order it wrote them. A
    /// timestamp that reached the codec AS a timestamp — rather than as the text this rule
    /// writes — is recorded as one, so a row that was not rewritten reads differently.
    #[derive(Debug, Default)]
    struct Recorded(Vec<String>);

    impl ShapeSerializer for Recorded {
        fn write_struct(
            &mut self,
            _schema: &Schema,
            value: &dyn SerializableStruct,
        ) -> Result<(), SerdeError> {
            value.serialize_members(self)
        }
        fn write_list(
            &mut self,
            _schema: &Schema,
            write_elements: &dyn Fn(&mut dyn ShapeSerializer) -> Result<(), SerdeError>,
        ) -> Result<(), SerdeError> {
            write_elements(self)
        }
        fn write_map(
            &mut self,
            _schema: &Schema,
            write_entries: &dyn Fn(&mut dyn ShapeSerializer) -> Result<(), SerdeError>,
        ) -> Result<(), SerdeError> {
            write_entries(self)
        }
        fn write_boolean(&mut self, _schema: &Schema, _value: bool) -> Result<(), SerdeError> {
            Ok(())
        }
        fn write_byte(&mut self, _schema: &Schema, _value: i8) -> Result<(), SerdeError> {
            Ok(())
        }
        fn write_short(&mut self, _schema: &Schema, _value: i16) -> Result<(), SerdeError> {
            Ok(())
        }
        fn write_integer(&mut self, _schema: &Schema, _value: i32) -> Result<(), SerdeError> {
            Ok(())
        }
        fn write_long(&mut self, _schema: &Schema, _value: i64) -> Result<(), SerdeError> {
            Ok(())
        }
        fn write_float(&mut self, _schema: &Schema, _value: f32) -> Result<(), SerdeError> {
            Ok(())
        }
        fn write_double(&mut self, _schema: &Schema, _value: f64) -> Result<(), SerdeError> {
            Ok(())
        }
        fn write_big_integer(
            &mut self,
            _schema: &Schema,
            _value: &BigInteger,
        ) -> Result<(), SerdeError> {
            Ok(())
        }
        fn write_big_decimal(
            &mut self,
            _schema: &Schema,
            _value: &BigDecimal,
        ) -> Result<(), SerdeError> {
            Ok(())
        }
        fn write_string(&mut self, schema: &Schema, value: &str) -> Result<(), SerdeError> {
            self.0
                .push(format!("{} = {value}", schema.shape_id().shape_name()));
            Ok(())
        }
        fn write_blob(&mut self, _schema: &Schema, _value: &[u8]) -> Result<(), SerdeError> {
            Ok(())
        }
        fn write_timestamp(&mut self, schema: &Schema, value: &DateTime) -> Result<(), SerdeError> {
            let text = value
                .fmt(aws_smithy_types::date_time::Format::DateTime)
                .unwrap_or_default();
            self.0.push(format!(
                "{} (timestamp) = {text}",
                schema.shape_id().shape_name()
            ));
            Ok(())
        }
        fn write_document(&mut self, _schema: &Schema, _value: &Document) -> Result<(), SerdeError> {
            Ok(())
        }
        fn write_null(&mut self, _schema: &Schema) -> Result<(), SerdeError> {
            Ok(())
        }
    }

    /// One reported resource: a name and an instant.
    #[derive(Debug)]
    struct Resource {
        name: &'static str,
        at: DateTime,
    }

    impl SerializableStruct for Resource {
        fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
            s.write_string(&STRING, self.name)?;
            s.write_timestamp(&TIMESTAMP, &self.at)
        }
    }

    /// The output the walk starts at: a LIST of reported resources, each a nested structure,
    /// which is where a reported instant actually sits — so the walk has to re-enter both a
    /// list and a structure to reach one.
    #[derive(Debug)]
    struct Output(Vec<Resource>);

    impl SerializableStruct for Output {
        fn serialize_members(&self, s: &mut dyn ShapeSerializer) -> Result<(), SerdeError> {
            s.write_list(&LIST, &|elements| {
                for resource in &self.0 {
                    elements.write_struct(&STRUCTURE, resource)?;
                }
                Ok(())
            })
        }
    }

    /// What the walk wrote for a list holding one resource reported at `secs`/`nanos`.
    fn walked(secs: i64, nanos: u32) -> Vec<String> {
        let output = FixedWidthTimestamps {
            output: Output(vec![Resource {
                name: "reported",
                at: DateTime::from_secs_and_nanos(secs, nanos),
            }]),
            fraction: FractionalSeconds::Milliseconds,
        };
        let mut recorded = Recorded::default();
        output
            .serialize_members(&mut recorded)
            .expect("the recording serializer accepts every leaf");
        recorded.0
    }

    /// RULE: a timestamp leaf the walk reaches is written as TEXT carrying exactly three
    /// fractional-second digits, at any depth, and every other leaf is written as it was.
    ///
    /// The rows differ along what the rule generalises over: how much sub-second precision the
    /// instant holds (none, a tenth, whole milliseconds, finer than a millisecond, the finest
    /// a clock reads) and where it sits (a present-day instant, the epoch, before the epoch).
    #[test]
    fn a_timestamp_leaf_is_written_as_text_at_one_width() {
        let rows: [(&str, i64, u32, &str); 7] = [
            ("a whole second", 1_765_400_867, 0, "2025-12-10T21:07:47.000Z"),
            (
                "a tenth of a second",
                1_765_400_867,
                400_000_000,
                "2025-12-10T21:07:47.400Z",
            ),
            (
                "whole milliseconds",
                1_765_400_867,
                880_000_000,
                "2025-12-10T21:07:47.880Z",
            ),
            (
                "a fraction finer than a millisecond, which is truncated",
                1_765_400_867,
                880_370_000,
                "2025-12-10T21:07:47.880Z",
            ),
            (
                "the finest fraction a clock reads",
                1_765_400_867,
                999_999_999,
                "2025-12-10T21:07:47.999Z",
            ),
            ("the epoch itself", 0, 0, "1970-01-01T00:00:00.000Z"),
            (
                "an instant before the epoch",
                -1,
                500_000_000,
                "1969-12-31T23:59:59.500Z",
            ),
        ];
        for (case, secs, nanos, expected) in rows {
            let written = walked(secs, nanos);
            let expected_walk = vec![
                "Shape$Name = reported".to_string(),
                format!("Shape$At = {expected}"),
            ];
            assert_eq!(
                written, expected_walk,
                "case {case:?}: expected {expected_walk:?}, got {written:?}"
            );
        }
    }
}
