// SPDX-License-Identifier: CC0-1.0

//! The NETWORK import file an enrichment job reads, and the ENRICHED file it writes.
//!
//! `StartImportFileEnrichment` "processes and enriches network migration import files with
//! additional metadata and IP assignment strategies"
//! (`smithy_query(query="doc",shape="StartImportFileEnrichment")`). The file it is pointed at
//! is a comma-separated network import file whose rows are the servers being migrated: one
//! column names the server the way the operator does (the import template's
//! `mgn:server:user-provided-id`) and another the private address its first launch network
//! interface is to carry. What the job ADDS per row is the placement of that address: the
//! subnet the address falls inside, and — for an address no subnet covers — the remark that
//! says so.
//!
//! A column of the template that is about a LAUNCH NETWORK INTERFACE is indexed by the
//! interface it is about — `launch:nic:<nic>:<attribute>` — and an attribute an interface
//! carries one of PER ADDRESS is indexed by that address as well,
//! `launch:nic:<nic>:private-ip:<address>`. So the private address of the first interface is
//! `mgn:launch:nic:0:private-ip:0`, while the subnet that interface lands in, of which it has
//! one, is `mgn:launch:nic:0:subnet-id`. [`nic_attribute`] is the ONE reading of that grammar.
//!
//! The enriched file therefore carries four columns ([`ENRICHED_COLUMNS`]): the two the row
//! was read from, beside the remarks and the subnet the enrichment resolved. What the ADDRESS
//! column itself carries follows the `IpAssignmentStrategy` the job was started under
//! ([`assigned_private_ip`]): a job assigning FIXED addresses carries the address the row asked
//! for, while one allowing dynamic allocation pins none and writes the template's reset token
//! ([`RESET_VALUE_TOKEN`]) instead. The Smithy model describes no artifact, so the headings,
//! that token and the remark text below are what the service itself writes rather than
//! something the model states.
//!
//! Headings are READ the way the import template's are ([`super::import_sheet`]): surrounding
//! whitespace is insignificant, the name is matched without regard to ASCII case, and the
//! leading namespace label is optional — so one reading of a heading serves both files; the
//! address index of a per-address attribute is optional on the same terms, a heading that
//! names none naming the interface's first address. The parse and the rendering are the `csv`
//! crate's, so quoting, embedded separators and line endings are read and written by a
//! maintained reader rather than by a second hand-written scanner.

use super::import_sheet::{without_namespace, SheetFault};

/// The headings the enriched file carries, in the order the columns are written: the server
/// the row is about, the private address its first launch network interface is to carry, what
/// the enrichment has to say about that address, and the subnet it resolved for it.
///
/// The address column is the PER-ADDRESS heading — the interface index and the address index
/// both — while the remark and the subnet are one per interface, so those name the interface
/// alone. The test below pins the address column against [`ENRICHED_NIC`],
/// [`ENRICHED_ADDRESS`] and [`PRIVATE_IP_ATTRIBUTE`], which is the grammar
/// [`nic_attribute`] reads a heading back by.
pub const ENRICHED_COLUMNS: [&str; 4] = [
    "mgn:server:user-provided-id",
    "mgn:launch:nic:0:private-ip:0",
    "launch:nic:0:remarks",
    "mgn:launch:nic:0:subnet-id",
];

/// The heading of the column a source row names its SERVER in: the first column of
/// [`ENRICHED_COLUMNS`], so the file the job writes is a file it reads again.
const USER_PROVIDED_ID_HEADING: &str = ENRICHED_COLUMNS[0];

/// The launch network interface, and the address of that interface, the enrichment is about:
/// a network import file's FIRST interface and its FIRST private address, which is the
/// placement the enriched file reports per server row.
const ENRICHED_NIC: u32 = 0;
const ENRICHED_ADDRESS: u32 = 0;

/// The labels a heading about a launch network interface opens with, ahead of the index of
/// the interface it is about.
const NIC_LABELS: [&str; 2] = ["launch", "nic"];

/// The attribute label of the PRIVATE ADDRESS column: an attribute an interface carries one of
/// per address, so its heading is indexed by the address beside the interface.
const PRIVATE_IP_ATTRIBUTE: &str = "private-ip";

/// What terminates one record of the enriched file, as the service writes it: a line feed.
/// The remark a row carries has line breaks of its own, which are data inside its quoted
/// field rather than record terminators.
const RECORD_TERMINATOR: u8 = b'\n';

/// The token an import file carries in a cell to CLEAR that attribute: a row imported with it
/// is imported with NO value for the attribute, rather than with the text of the cell.
///
/// The enriched file writes it in the private-address column of a row whose address the
/// enrichment is not to pin ([`assigned_private_ip`]), which is how the file says "assign this
/// interface no fixed address" rather than leaving the cell empty — an empty cell is a row
/// that named no address at all.
pub const RESET_VALUE_TOKEN: &str = "[RESET_VALUE]";

/// The two `IpAssignmentStrategy` values, resolved at compile time against the model's own
/// generated value list exactly as a status is ([`super::import_file_enrichments`]): a name the
/// model does not declare is a compile error rather than a wire value no client would send.
///
/// `STATIC` "assigns fixed IP addresses, while DYNAMIC allows for dynamic IP allocation"
/// (`smithy_query(query="shape",shape="IpAssignmentStrategy")`).
pub const IP_ASSIGNMENT_STATIC: &str = ip_assignment_strategy("STATIC");
pub const IP_ASSIGNMENT_DYNAMIC: &str = ip_assignment_strategy("DYNAMIC");

/// The `IpAssignmentStrategy` value the model spells `wanted`.
const fn ip_assignment_strategy(wanted: &str) -> &str {
    let declared = crate::ops::types::IP_ASSIGNMENT_STRATEGY_VALUES;
    let mut index = 0;
    while index < declared.len() {
        if super::same_ascii(declared[index], wanted) {
            return declared[index];
        }
        index += 1;
    }
    panic!("the model declares no such IpAssignmentStrategy")
}

/// The private address the enriched file pins for a row that ASKED for `requested`, under the
/// `strategy` the enrichment was started with.
///
/// `STATIC` "assigns fixed IP addresses", so the address the row asked for is carried through
/// to the enriched file as the address to assign. `DYNAMIC` "allows for dynamic IP allocation"
/// (`smithy_query(query="shape",shape="IpAssignmentStrategy")`), so the enriched file pins NO
/// address for that interface: the cell carries the template's reset token
/// ([`RESET_VALUE_TOKEN`]), which imports the row with no fixed address and leaves the
/// allocation to the launch.
///
/// A row that asked for no address at all has none to pin and none to clear, so its cell stays
/// empty whichever strategy the job ran under.
pub fn assigned_private_ip<'row>(requested: &'row str, strategy: Option<&str>) -> &'row str {
    if requested.is_empty() {
        return requested;
    }
    if strategy.is_some_and(|strategy| strategy.eq_ignore_ascii_case(IP_ASSIGNMENT_DYNAMIC)) {
        return RESET_VALUE_TOKEN;
    }
    requested
}

/// The first sentence of the remark a row whose address no subnet covers carries, up to the
/// address itself.
const UNMATCHED_SUBNET_SENTENCE: &str = "Unable to find a subnet that matches the private IP";

/// What the remark tells the operator to do about it, and where the sizing rules are
/// published. One line each, as the service writes them, and the remark ends in a line break
/// of its own.
const UNMATCHED_SUBNET_ADVICE: &str = "Check your subnet CIDR reservations.";
const UNMATCHED_SUBNET_REFERENCE: &str = "For more information, see \
     https://docs.aws.amazon.com/vpc/latest/userguide/subnet-sizing.html#subnet-sizing-ipv4.";

/// One row of the network import file an enrichment reads: the server it is about and the
/// private address it asks for.
///
/// Both are plain text as the file carries them — a row that names neither carries the empty
/// field for it, which is what makes it a row the enrichment places nothing for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceServerRow {
    /// The server the row is about, as the operator named it.
    pub user_provided_id: String,
    /// The private address the row's first launch network interface is to carry.
    pub private_ip: String,
}

impl SourceServerRow {
    /// Whether this row is about no server and no address at all: a blank line, or a line
    /// whose every read column is empty.
    pub fn is_blank(&self) -> bool {
        self.user_provided_id.is_empty() && self.private_ip.is_empty()
    }
}

/// One row of the ENRICHED file: the row the source carried, with the placement the
/// enrichment resolved for its address.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnrichedRow {
    pub user_provided_id: String,
    pub private_ip: String,
    /// What the enrichment has to say about the address: empty for an address it placed, and
    /// [`unmatched_subnet_remark`] for one no subnet covers.
    pub remarks: String,
    /// The subnet the address falls inside, and the empty field for an address no subnet
    /// covers — a subnet id is Amazon EC2's to report, so an unplaced address names none.
    pub subnet_id: String,
}

/// The remark a row whose `private_ip` no subnet of the account covers carries: the fixed
/// text, with the address taken from that row.
pub fn unmatched_subnet_remark(private_ip: &str) -> String {
    format!(
        "{UNMATCHED_SUBNET_SENTENCE} {private_ip}.\n{UNMATCHED_SUBNET_ADVICE}\n\
         {UNMATCHED_SUBNET_REFERENCE}\n"
    )
}

/// Read `bytes` as a network import file, answering its server rows in file order.
///
/// `max_rows` bounds how many rows one enrichment reads; a file past it is read as nothing, so
/// a caller cannot grow the emulator's heap through an enrichment. A file whose header names
/// neither of this template's columns is no network import file
/// ([`SheetFault::NoKnownColumn`]), exactly as an inventory sheet naming no column of the
/// import template is none.
pub fn read_sheet(bytes: &[u8], max_rows: usize) -> Result<Vec<SourceServerRow>, SheetFault> {
    let mut reader = ::csv::ReaderBuilder::new()
        .has_headers(true)
        // A row with fewer or more fields than the header named is read as far as it goes
        // instead of failing the whole file: one short row is a fault of that row.
        .flexible(true)
        .trim(::csv::Trim::All)
        .from_reader(bytes);

    let headers = reader
        .headers()
        .map_err(|error| sheet_fault(&error, SheetFault::NoHeaderRow))?
        .clone();
    if headers.is_empty() {
        return Err(SheetFault::NoHeaderRow);
    }
    let server_column = headers
        .iter()
        .position(|header| names(header, USER_PROVIDED_ID_HEADING));
    let address_column = headers.iter().position(names_private_ip);
    if server_column.is_none() && address_column.is_none() {
        return Err(SheetFault::NoKnownColumn);
    }

    let mut rows: Vec<SourceServerRow> = Vec::new();
    for record in reader.records() {
        let record = record.map_err(|error| sheet_fault(&error, SheetFault::NotSeparatedValues))?;
        if rows.len() >= max_rows {
            return Err(SheetFault::TooManyRows(max_rows));
        }
        let field = |index: Option<usize>| {
            index
                .and_then(|index| record.get(index))
                .unwrap_or_default()
                .trim()
                .to_string()
        };
        rows.push(SourceServerRow {
            user_provided_id: field(server_column),
            private_ip: field(address_column),
        });
    }
    Ok(rows)
}

/// Whether `header` is `heading`, read the way the import template's headings are: trimmed,
/// without regard to ASCII case, and with the namespace label optional.
fn names(header: &str, heading: &str) -> bool {
    without_namespace(header) == without_namespace(heading)
}

/// What a heading about a LAUNCH NETWORK INTERFACE names: the interface it is about, the
/// attribute it carries and, for an attribute the interface carries one of per address, the
/// address that attribute is about.
///
/// `None` for a heading that is about no interface at all.
#[derive(Debug, Clone, PartialEq, Eq)]
struct NicAttribute {
    /// The index of the launch network interface the heading is about.
    nic: u32,
    /// The attribute the heading carries, as the template labels it.
    attribute: String,
    /// The address the attribute is about, for a heading that names one — a per-address
    /// attribute's heading carries it, a per-interface attribute's heading carries none.
    address: Option<u32>,
}

/// `header` as the interface attribute it names, read the way every heading of this service's
/// files is: trimmed, without regard to ASCII case and with the namespace label optional.
///
/// The ONE reading of the template's interface grammar
/// `[<namespace>:]launch:nic:<nic>:<attribute>[:<address>]`, so the per-address form and the
/// per-interface form are told apart in one place: a heading whose interface or address index
/// is not a number names no column of this template.
fn nic_attribute(header: &str) -> Option<NicAttribute> {
    let scoped = without_namespace(header);
    let mut parts = scoped.split(':').map(str::trim);
    for label in NIC_LABELS {
        if parts.next() != Some(label) {
            return None;
        }
    }
    let nic: u32 = parts.next()?.parse().ok()?;
    let attribute = parts.next()?;
    if attribute.is_empty() {
        return None;
    }
    let address = match parts.next() {
        Some(address) => Some(address.parse().ok()?),
        None => None,
    };
    // A heading carrying further parts beyond the address names something else again.
    if parts.next().is_some() {
        return None;
    }
    Some(NicAttribute {
        nic,
        attribute: attribute.to_string(),
        address,
    })
}

/// Whether `header` names the private address the enrichment places: the per-address attribute
/// of the interface and address the enriched file is about.
///
/// The address index is optional on the same terms as the namespace label, so a heading
/// written without it names that interface's first address.
fn names_private_ip(header: &str) -> bool {
    nic_attribute(header).is_some_and(|parsed| {
        parsed.nic == ENRICHED_NIC
            && parsed.attribute == PRIVATE_IP_ATTRIBUTE
            && parsed.address.is_none_or(|address| address == ENRICHED_ADDRESS)
    })
}

/// The fault a reader error establishes, logged rather than quoted into an answer: the
/// error's own text carries the caller's file.
fn sheet_fault(error: &::csv::Error, fault: SheetFault) -> SheetFault {
    ::tracing::debug!(error = %error, "a network import file could not be read as a sheet");
    fault
}

/// Render `rows` as the enriched file: the header row [`ENRICHED_COLUMNS`] names, then one
/// line per row.
///
/// Every field is quoted, which is how the service writes this file: the remarks column
/// carries line breaks, so the file is read by a reader that handles them whatever a row
/// carries.
///
/// `None` when the rows could not be rendered at all, which is the job reporting that it has
/// no enriched file to store rather than storing a partial one.
pub fn write_sheet(rows: &[EnrichedRow]) -> Option<String> {
    let mut writer = ::csv::WriterBuilder::new()
        .quote_style(::csv::QuoteStyle::Always)
        // One record per LINE FEED-terminated line, which is how the service writes this
        // file. The remarks column's own line breaks are data inside a quoted field, so a
        // reader keeps the two apart — and the terminator between records is the single byte
        // either way.
        .terminator(::csv::Terminator::Any(RECORD_TERMINATOR))
        .from_writer(Vec::new());
    written(writer.write_record(ENRICHED_COLUMNS))?;
    for row in rows {
        written(writer.write_record([
            row.user_provided_id.as_str(),
            row.private_ip.as_str(),
            row.remarks.as_str(),
            row.subnet_id.as_str(),
        ]))?;
    }
    let rendered = match writer.into_inner() {
        Ok(rendered) => rendered,
        Err(error) => {
            ::tracing::debug!(error = %error, "an enriched file could not be rendered");
            return None;
        }
    };
    // Every field above is text this process already holds; the conversion is still checked
    // rather than assumed.
    match String::from_utf8(rendered) {
        Ok(sheet) => Some(sheet),
        Err(error) => {
            ::tracing::debug!(error = %error, "an enriched file rendered no text");
            None
        }
    }
}

/// Whether one record went into the file, logged rather than quoted into an answer.
fn written(result: Result<(), ::csv::Error>) -> Option<()> {
    match result {
        Ok(()) => Some(()),
        Err(error) => {
            ::tracing::debug!(error = %error, "an enriched file row could not be written");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a row is read from the column its heading named, whatever else the file carries
    /// and however the columns are ordered, with the namespace label optional and the name
    /// matched without regard to case.
    #[test]
    fn a_row_is_read_from_the_columns_the_header_named() {
        let cases: &[(&str, &str, Vec<SourceServerRow>)] = &[
            (
                "the template's own spelling",
                "mgn:server:user-provided-id,mgn:launch:nic:0:private-ip:0\nweb-1,10.0.1.23\n",
                vec![SourceServerRow {
                    user_provided_id: "web-1".to_string(),
                    private_ip: "10.0.1.23".to_string(),
                }],
            ),
            (
                "the address index left off, which names the interface's first address",
                "mgn:server:user-provided-id,mgn:launch:nic:0:private-ip\nweb-1,10.0.1.23\n",
                vec![SourceServerRow {
                    user_provided_id: "web-1".to_string(),
                    private_ip: "10.0.1.23".to_string(),
                }],
            ),
            (
                "without the namespace label, upper case, and a column the template does not \
                 name",
                "NOTES,SERVER:USER-PROVIDED-ID,LAUNCH:NIC:0:PRIVATE-IP:0\n\
                 ignored,db-7,192.168.4.9\n",
                vec![SourceServerRow {
                    user_provided_id: "db-7".to_string(),
                    private_ip: "192.168.4.9".to_string(),
                }],
            ),
            (
                "a column about a FURTHER interface or a further address of this one, which \
                 names no column of the enriched file",
                "mgn:server:user-provided-id,mgn:launch:nic:1:private-ip:0,\
                 mgn:launch:nic:0:private-ip:1\nweb-1,10.0.1.23,10.0.1.24\n",
                vec![SourceServerRow {
                    user_provided_id: "web-1".to_string(),
                    private_ip: String::new(),
                }],
            ),
            (
                "a row naming a server and no address",
                "mgn:server:user-provided-id,mgn:launch:nic:0:private-ip:0\napp-2,\n",
                vec![SourceServerRow {
                    user_provided_id: "app-2".to_string(),
                    private_ip: String::new(),
                }],
            ),
            (
                "a file carrying only the server column",
                "mgn:server:user-provided-id\nweb-1\nweb-2\n",
                vec![
                    SourceServerRow {
                        user_provided_id: "web-1".to_string(),
                        private_ip: String::new(),
                    },
                    SourceServerRow {
                        user_provided_id: "web-2".to_string(),
                        private_ip: String::new(),
                    },
                ],
            ),
            (
                "a quoted value carrying the separator",
                "mgn:server:user-provided-id,mgn:launch:nic:0:private-ip\n\
                 \"web,1\",10.0.0.4\n",
                vec![SourceServerRow {
                    user_provided_id: "web,1".to_string(),
                    private_ip: "10.0.0.4".to_string(),
                }],
            ),
        ];
        for (case, file, expected) in cases {
            let actual = read_sheet(file.as_bytes(), 10);
            assert_eq!(
                actual.as_deref(),
                Ok(expected.as_slice()),
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: what the enriched file PINS in a row's private-address column follows the
    /// `IpAssignmentStrategy` the job was started under — the address the row asked for while
    /// the job assigns fixed addresses, and the template's reset token while it allows dynamic
    /// allocation, which imports the row with no fixed address at all. A row that asked for no
    /// address has none to pin and none to clear.
    #[test]
    fn the_address_column_follows_the_assignment_strategy() {
        // (the case, the address the row asked for, the strategy the job ran under, the cell)
        let cases: &[(&str, &str, Option<&str>, &str)] = &[
            (
                "fixed addresses carry the address the row asked for",
                "10.0.1.23",
                Some(IP_ASSIGNMENT_STATIC),
                "10.0.1.23",
            ),
            (
                "no strategy named assigns the address the row asked for",
                "10.0.1.23",
                None,
                "10.0.1.23",
            ),
            (
                "dynamic allocation pins no address",
                "10.0.1.23",
                Some(IP_ASSIGNMENT_DYNAMIC),
                RESET_VALUE_TOKEN,
            ),
            (
                "dynamic allocation, whatever the address",
                "198.51.100.40",
                Some(IP_ASSIGNMENT_DYNAMIC),
                RESET_VALUE_TOKEN,
            ),
            (
                "the value as the wire spells it, read without regard to ASCII case",
                "192.0.2.30",
                Some("dynamic"),
                RESET_VALUE_TOKEN,
            ),
            (
                "a row that asked for no address has none to pin",
                "",
                Some(IP_ASSIGNMENT_DYNAMIC),
                "",
            ),
            (
                "a row that asked for no address under fixed assignment",
                "",
                Some(IP_ASSIGNMENT_STATIC),
                "",
            ),
        ];
        for (case, requested, strategy, expected) in cases {
            let actual = assigned_private_ip(requested, *strategy);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?} in the address column, got {actual:?}"
            );
        }

        // Both strategies are the model's own values, and the token is the one the template
        // publishes for clearing a cell.
        assert!(
            [IP_ASSIGNMENT_STATIC, IP_ASSIGNMENT_DYNAMIC]
                .iter()
                .all(|strategy| crate::ops::types::IP_ASSIGNMENT_STRATEGY_VALUES
                    .contains(strategy)),
            "the strategies are the model's declared values"
        );
        assert_eq!(
            RESET_VALUE_TOKEN, "[RESET_VALUE]",
            "the reset token is the one the import template publishes"
        );
    }

    /// RULE: a file that is no network import file is read as the fault it is — no header
    /// row, no column of this template, or more rows than one enrichment reads.
    #[test]
    fn a_file_that_is_no_network_import_file_reads_as_its_fault() {
        let cases: &[(&str, &str, usize, SheetFault)] = &[
            ("empty file", "", 10, SheetFault::NoHeaderRow),
            (
                "a header naming no column of this template",
                "mgn:wave:name,mgn:app:name\nwave-one,billing\n",
                10,
                SheetFault::NoKnownColumn,
            ),
            (
                "more rows than one enrichment reads",
                "mgn:server:user-provided-id\na\nb\nc\n",
                2,
                SheetFault::TooManyRows(2),
            ),
        ];
        for (case, file, max_rows, expected) in cases {
            let actual = read_sheet(file.as_bytes(), *max_rows);
            assert_eq!(
                actual.as_ref().err(),
                Some(expected),
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the enriched file is the four columns' header row followed by one quoted line
    /// per enriched row, and the remark of an address no subnet covers names that address.
    #[test]
    fn the_enriched_file_carries_one_quoted_row_per_server() {
        let rows = [
            EnrichedRow {
                user_provided_id: "web-1".to_string(),
                private_ip: "10.0.1.23".to_string(),
                remarks: unmatched_subnet_remark("10.0.1.23"),
                subnet_id: String::new(),
            },
            EnrichedRow {
                user_provided_id: "db-7".to_string(),
                private_ip: "172.31.4.9".to_string(),
                remarks: String::new(),
                subnet_id: "subnet-0123456789abcdef0".to_string(),
            },
        ];
        let file = write_sheet(&rows).expect("the enriched file must render");
        let header = format!(
            "\"{}\",\"{}\",\"{}\",\"{}\"\n",
            ENRICHED_COLUMNS[0], ENRICHED_COLUMNS[1], ENRICHED_COLUMNS[2], ENRICHED_COLUMNS[3]
        );
        assert!(
            file.starts_with(&header),
            "case \"header row\": expected {header:?}, got {file:?}"
        );
        assert!(
            file.contains("\"web-1\",\"10.0.1.23\",\"Unable to find a subnet that matches the \
                 private IP 10.0.1.23.\nCheck your subnet CIDR reservations.\n"),
            "case \"an address no subnet covers\": expected the remark to name it, got {file:?}"
        );
        assert!(
            file.ends_with("\"db-7\",\"172.31.4.9\",\"\",\"subnet-0123456789abcdef0\"\n"),
            "case \"a placed address\": expected the subnet beside it and no remark, got \
             {file:?}"
        );
        assert!(
            !file.contains('\r'),
            "case \"record terminators\": every record ends with a line feed alone, got \
             {file:?}"
        );
    }

    /// RULE: a heading about a launch network interface names the interface it is about, and
    /// an attribute the interface carries one of per address names that address as well — so
    /// the enriched file's private-address column is the per-address spelling of the first
    /// address of the first interface, and a heading about another interface or another
    /// address of the same one is not that column.
    #[test]
    fn a_nic_heading_names_its_interface_and_its_address() {
        let expected = format!(
            "{}:{}:{ENRICHED_NIC}:{PRIVATE_IP_ATTRIBUTE}:{ENRICHED_ADDRESS}",
            NIC_LABELS[0], NIC_LABELS[1]
        );
        let written = without_namespace(ENRICHED_COLUMNS[1]);
        assert_eq!(
            written, expected,
            "case \"the column the file is written with\": expected {expected:?}, got \
             {written:?}"
        );

        // (the heading, whether it names the private address the enrichment places)
        let cases: &[(&str, bool)] = &[
            ("mgn:launch:nic:0:private-ip:0", true),
            ("launch:nic:0:private-ip:0", true),
            ("  MGN:Launch:NIC:0:Private-IP:0  ", true),
            // The address index is optional, as the namespace label is.
            ("mgn:launch:nic:0:private-ip", true),
            // Another interface, and another address of this one: other columns.
            ("mgn:launch:nic:1:private-ip:0", false),
            ("mgn:launch:nic:0:private-ip:1", false),
            ("mgn:launch:nic:10:private-ip:0", false),
            // Neither index is a number.
            ("mgn:launch:nic:first:private-ip:0", false),
            ("mgn:launch:nic:0:private-ip:second", false),
            // Other attributes of the same interface, and no attribute at all.
            ("mgn:launch:nic:0:subnet-id", false),
            ("launch:nic:0:remarks", false),
            ("mgn:launch:nic:0", false),
            // Not about an interface at all.
            ("mgn:server:user-provided-id", false),
            ("private-ip", false),
            ("", false),
        ];
        for (heading, names_it) in cases {
            let actual = names_private_ip(heading);
            assert_eq!(
                actual, *names_it,
                "case {heading:?}: expected names_private_ip {names_it}, got {actual}"
            );
        }

        // The grammar the match is read through, on a heading of an attribute this enrichment
        // places nothing for: the interface, the attribute and the address are each read out.
        let parsed = nic_attribute("MGN:launch:nic:2:security-group-id:3");
        assert_eq!(
            parsed,
            Some(NicAttribute {
                nic: 2,
                attribute: "security-group-id".to_string(),
                address: Some(3),
            }),
            "case \"a per-address attribute of another interface\": expected its interface, \
             attribute and address, got {parsed:?}"
        );
    }

    /// RULE: a file with no server row is still the header row, so a reader reads it as a
    /// network import file carrying no server rather than as a file that is none.
    #[test]
    fn a_file_with_no_row_is_still_the_header() {
        let file = write_sheet(&[]).expect("an empty enriched file must render");
        let read = read_sheet(file.as_bytes(), 10).expect("an empty enriched file must read");
        assert!(
            read.is_empty(),
            "an empty file carries no row, got {read:?} from {file:?}"
        );
        for heading in ENRICHED_COLUMNS {
            assert!(
                file.contains(heading),
                "the header row names {heading:?}, got {file:?}"
            );
        }
    }
}
