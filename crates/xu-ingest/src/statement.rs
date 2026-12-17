use std::io::Cursor;
use std::path::Path;

use calamine::{Data, Reader, open_workbook_auto_from_rs};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;
use xu_domain::money::Currency;
use xu_domain::timeutil::{date_to_string, parse_date};

use crate::amount::parse_amount_minor;
use crate::error::{IngestError, Result};

#[derive(Clone, Debug, Deserialize)]
pub struct StatementProfile {
    pub bank: String,
    #[serde(default)]
    pub delimiter: Option<String>,
    #[serde(default)]
    pub skip_rows: usize,
    #[serde(default)]
    pub amount_convention: AmountConvention,
    pub columns: ColumnMap,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AmountConvention {
    /// One amount column; sign is trusted.
    #[default]
    Signed,
    /// Separate debit/credit columns; debit is money out.
    DebitCredit,
    /// One positive amount column that always means money out (common in some
    /// bank exports).
    AbsoluteDebit,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ColumnMap {
    pub date: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub amount: Option<String>,
    #[serde(default)]
    pub debit: Option<String>,
    #[serde(default)]
    pub credit: Option<String>,
    #[serde(default)]
    pub balance: Option<String>,
    #[serde(default)]
    pub reference: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatementRow {
    pub line: usize,
    pub occurred_date: String,
    pub occurred_at: String,
    pub amount_minor: i64,
    pub description: String,
    pub reference: Option<String>,
    pub balance_after_minor: Option<i64>,
    pub fingerprint: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatementRowError {
    pub line: usize,
    pub message: String,
}

#[derive(Clone, Debug)]
pub struct StatementRead {
    pub rows: Vec<StatementRow>,
    pub errors: Vec<StatementRowError>,
    pub detected_encoding: &'static str,
}

pub fn read_statement(
    bytes: &[u8],
    profile: &StatementProfile,
    currency: &Currency,
    account_id: Uuid,
) -> Result<StatementRead> {
    if is_spreadsheet(bytes) {
        return read_statement_spreadsheet(bytes, profile, currency, account_id);
    }
    let (text, encoding) = decode(bytes);
    read_statement_text(&text, encoding, profile, currency, account_id)
}

pub fn read_statement_file(
    path: impl AsRef<Path>,
    profile: &StatementProfile,
    currency: &Currency,
    account_id: Uuid,
) -> Result<StatementRead> {
    let bytes = std::fs::read(path)?;
    read_statement(bytes.as_slice(), profile, currency, account_id)
}

pub fn file_hash(bytes: &[u8]) -> String {
    hex(Sha256::digest(bytes).as_slice())
}

fn read_statement_text(
    text: &str,
    encoding: &'static str,
    profile: &StatementProfile,
    currency: &Currency,
    account_id: Uuid,
) -> Result<StatementRead> {
    // `skip_rows` drops preamble lines before the header (some exports put the
    // account number and date range on top).
    let (body, line_offset) = if profile.skip_rows > 0 {
        let stripped: String = text.split_inclusive('\n').skip(profile.skip_rows).collect();
        (stripped, profile.skip_rows)
    } else {
        (text.to_string(), 0)
    };
    let text = body.as_str();

    let delimiter = match profile.delimiter.as_deref() {
        None | Some("") | Some(",") => b',',
        Some(";") => b';',
        Some("tab") | Some("\\t") => b'\t',
        Some("|") => b'|',
        Some(other) => {
            return Err(IngestError::Csv(format!(
                "unsupported delimiter {other:?} (use , ; tab |)"
            )));
        }
    };

    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .flexible(true)
        .from_reader(text.as_bytes());

    let headers = reader
        .headers()
        .map_err(|e| IngestError::Csv(e.to_string()))?
        .clone();
    let header_cells: Vec<String> = headers.iter().map(str::to_string).collect();
    let header_index = HeaderIndex::new(&header_cells);

    let required = [
        Some(profile.columns.date.as_str()),
        profile.columns.amount.as_deref(),
        profile.columns.debit.as_deref(),
        profile.columns.credit.as_deref(),
    ];
    if profile.amount_convention == AmountConvention::DebitCredit
        && (profile.columns.debit.is_none() || profile.columns.credit.is_none())
    {
        return Err(IngestError::Csv(
            "debit_credit convention requires debit and credit columns".into(),
        ));
    }

    for column in required.iter().flatten() {
        if !header_index.contains(column) {
            return Err(IngestError::Csv(format!(
                "column {column:?} not found in header; available: {:?}",
                headers.iter().collect::<Vec<_>>()
            )));
        }
    }

    let mut rows = Vec::new();
    let mut errors = Vec::new();

    for (index, record) in reader.records().enumerate() {
        let line = index + 2 + line_offset; // header follows the preamble
        let record = match record {
            Ok(record) => record.iter().map(str::to_string).collect::<Vec<_>>(),
            Err(e) => {
                errors.push(StatementRowError {
                    line,
                    message: e.to_string(),
                });
                continue;
            }
        };

        match parse_record(&record, &header_index, profile, currency, account_id, line) {
            Ok(Some(row)) => rows.push(row),
            Ok(None) => {}
            Err(message) => errors.push(StatementRowError { line, message }),
        }
    }

    Ok(StatementRead {
        rows,
        errors,
        detected_encoding: encoding,
    })
}

/// Excel/ODS/XLSB workbooks are ZIP (or legacy OLE) containers. CSV is plain
/// text, so the magic bytes are enough to choose the reader.
fn is_spreadsheet(bytes: &[u8]) -> bool {
    bytes.starts_with(b"PK\x03\x04")
        || bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1])
}

fn read_statement_spreadsheet(
    bytes: &[u8],
    profile: &StatementProfile,
    currency: &Currency,
    account_id: Uuid,
) -> Result<StatementRead> {
    let cursor = Cursor::new(bytes.to_vec());
    let mut workbook = open_workbook_auto_from_rs(cursor)
        .map_err(|e| IngestError::Csv(format!("không mở được file Excel: {e}")))?;
    let sheet_name = workbook
        .sheet_names()
        .first()
        .cloned()
        .ok_or_else(|| IngestError::Csv("file Excel không có sheet nào".into()))?;
    let range = workbook
        .worksheet_range(&sheet_name)
        .map_err(|e| IngestError::Csv(format!("không đọc được sheet {sheet_name:?}: {e}")))?;
    let rows: Vec<Vec<String>> = range
        .rows()
        .map(|row| row.iter().map(cell_text).collect())
        .collect();
    read_statement_rows(&rows, profile, currency, account_id)
}

fn read_statement_rows(
    rows: &[Vec<String>],
    profile: &StatementProfile,
    currency: &Currency,
    account_id: Uuid,
) -> Result<StatementRead> {
    let Some(header_cells) = rows.get(profile.skip_rows) else {
        return Err(IngestError::Csv(
            "file Excel không có dòng tiêu đề (kiểm tra skip_rows)".into(),
        ));
    };
    let header_index = HeaderIndex::new(header_cells);

    let required = [
        Some(profile.columns.date.as_str()),
        profile.columns.amount.as_deref(),
        profile.columns.debit.as_deref(),
        profile.columns.credit.as_deref(),
    ];
    if profile.amount_convention == AmountConvention::DebitCredit
        && (profile.columns.debit.is_none() || profile.columns.credit.is_none())
    {
        return Err(IngestError::Csv(
            "debit_credit convention requires debit and credit columns".into(),
        ));
    }
    for column in required.iter().flatten() {
        if !header_index.contains(column) {
            return Err(IngestError::Csv(format!(
                "column {column:?} not found in Excel header; available: {:?}",
                header_cells
            )));
        }
    }

    let mut parsed_rows = Vec::new();
    let mut errors = Vec::new();
    for (index, record) in rows.iter().enumerate().skip(profile.skip_rows + 1) {
        let line = index + 1; // physical 1-based spreadsheet row
        if record.iter().all(|cell| cell.trim().is_empty()) {
            continue;
        }
        match parse_record(record, &header_index, profile, currency, account_id, line) {
            Ok(Some(row)) => parsed_rows.push(row),
            Ok(None) => {}
            Err(message) => errors.push(StatementRowError { line, message }),
        }
    }

    Ok(StatementRead {
        rows: parsed_rows,
        errors,
        detected_encoding: "excel",
    })
}

fn cell_text(cell: &Data) -> String {
    match cell {
        Data::Empty => String::new(),
        Data::String(value) => value.trim().to_string(),
        Data::Float(value) => format_number(*value),
        Data::Int(value) => value.to_string(),
        Data::Bool(value) => value.to_string(),
        Data::DateTime(value) => value
            .as_datetime()
            .map(|dt| dt.date().to_string())
            .unwrap_or_else(|| format_number(value.as_f64())),
        Data::DateTimeIso(value) => value.split(['T', ' ']).next().unwrap_or(value).to_string(),
        Data::DurationIso(value) => value.clone(),
        Data::Error(error) => format!("#LỖI({error:?})"),
    }
}

fn format_number(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{value:.0}")
    } else {
        value.to_string()
    }
}

fn parse_record(
    record: &[String],
    headers: &HeaderIndex,
    profile: &StatementProfile,
    currency: &Currency,
    account_id: Uuid,
    line: usize,
) -> std::result::Result<Option<StatementRow>, String> {
    let date_raw = headers
        .get(record, &profile.columns.date)
        .ok_or_else(|| format!("empty date in column {:?}", profile.columns.date))?;
    let date = parse_date(date_raw).map_err(|e| format!("date {date_raw:?}: {e}"))?;
    let occurred_date = date_to_string(date);
    let occurred_at = format!("{occurred_date}T00:00:00.000000Z");

    let amount_minor = match profile.amount_convention {
        AmountConvention::Signed => {
            let column = profile
                .columns
                .amount
                .as_deref()
                .ok_or_else(|| "signed convention requires an amount column".to_string())?;
            let raw = headers
                .get(record, column)
                .ok_or_else(|| format!("empty amount in column {column:?}"))?;
            parse_amount_minor(raw, currency)
                .ok_or_else(|| format!("cannot parse amount {raw:?}"))?
        }
        AmountConvention::DebitCredit => {
            let debit = profile
                .columns
                .debit
                .as_deref()
                .and_then(|c| headers.get(record, c))
                .and_then(|raw| parse_amount_minor(raw, currency))
                .map(i64::abs);
            let credit = profile
                .columns
                .credit
                .as_deref()
                .and_then(|c| headers.get(record, c))
                .and_then(|raw| parse_amount_minor(raw, currency))
                .map(i64::abs);
            match (debit, credit) {
                (Some(d), None) => -d,
                (None, Some(c)) => c,
                (Some(d), Some(c)) => d.max(c),
                (None, None) => return Ok(None),
            }
        }
        AmountConvention::AbsoluteDebit => {
            let column =
                profile.columns.amount.as_deref().ok_or_else(|| {
                    "absolute_debit convention requires an amount column".to_string()
                })?;
            let raw = headers
                .get(record, column)
                .ok_or_else(|| format!("empty amount in column {column:?}"))?;
            -parse_amount_minor(raw, currency)
                .ok_or_else(|| format!("cannot parse amount {raw:?}"))?
                .abs()
        }
    };

    let description = profile
        .columns
        .description
        .as_deref()
        .and_then(|c| headers.get(record, c))
        .unwrap_or_default()
        .trim()
        .to_string();

    let balance_after_minor = profile
        .columns
        .balance
        .as_deref()
        .and_then(|c| headers.get(record, c))
        .and_then(|raw| parse_amount_minor(raw, currency));

    let reference = profile
        .columns
        .reference
        .as_deref()
        .and_then(|c| headers.get(record, c))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let fingerprint = fingerprint(
        account_id,
        &occurred_date,
        amount_minor,
        &description,
        balance_after_minor,
    );

    Ok(Some(StatementRow {
        line,
        occurred_date,
        occurred_at,
        amount_minor,
        description,
        reference,
        balance_after_minor,
        fingerprint,
    }))
}

fn fingerprint(
    account_id: Uuid,
    date: &str,
    amount_minor: i64,
    description: &str,
    balance: Option<i64>,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(account_id.as_bytes());
    hasher.update(b"|");
    hasher.update(date.as_bytes());
    hasher.update(b"|");
    hasher.update(amount_minor.to_string().as_bytes());
    hasher.update(b"|");
    hasher.update(description.as_bytes());
    hasher.update(b"|");
    if let Some(balance) = balance {
        hasher.update(balance.to_string().as_bytes());
    }
    hex(hasher.finalize().as_slice())
}

fn decode(bytes: &[u8]) -> (String, &'static str) {
    match std::str::from_utf8(bytes) {
        Ok(text) => (strip_bom(text).to_string(), "utf-8"),
        Err(_) => {
            let (text, _, _) = encoding_rs::WINDOWS_1258.decode(bytes);
            (strip_bom(&text).to_string(), "windows-1258")
        }
    }
}

fn strip_bom(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

struct HeaderIndex {
    columns: Vec<String>,
}

impl HeaderIndex {
    fn new(headers: &[String]) -> Self {
        Self {
            columns: headers
                .iter()
                .map(|h| h.trim().trim_start_matches('\u{feff}').to_lowercase())
                .collect(),
        }
    }

    fn contains(&self, name: &str) -> bool {
        let name = name.trim().to_lowercase();
        self.columns.iter().any(|c| *c == name)
    }

    fn index_of(&self, name: &str) -> Option<usize> {
        let name = name.trim().to_lowercase();
        self.columns.iter().position(|c| *c == name)
    }

    fn get<'a>(&self, record: &'a [String], name: &str) -> Option<&'a str> {
        let index = self.index_of(name)?;
        record
            .get(index)
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> StatementProfile {
        StatementProfile {
            bank: "ACB".into(),
            delimiter: None,
            skip_rows: 0,
            amount_convention: AmountConvention::DebitCredit,
            columns: ColumnMap {
                date: "Ngày".into(),
                description: Some("Diễn giải".into()),
                amount: None,
                debit: Some("Ghi nợ".into()),
                credit: Some("Ghi có".into()),
                balance: Some("Số dư".into()),
                reference: Some("Mã GD".into()),
            },
        }
    }

    #[test]
    fn reads_debit_credit_csv() {
        let csv = "Ngày,Diễn giải,Ghi nợ,Ghi có,Số dư,Mã GD\n\
                   12/12/2026,GRAB RIDE,\"45.000\",,955.000,FT1\n\
                   11/12/2026,LUONG,,10.000.000,10.000.000,FT2\n";
        let read = read_statement(
            csv.as_bytes(),
            &profile(),
            &Currency::vnd(),
            Uuid::from_u128(1),
        )
        .unwrap();
        assert_eq!(read.rows.len(), 2);
        assert!(read.errors.is_empty());
        assert_eq!(read.rows[0].amount_minor, -45_000);
        assert_eq!(read.rows[0].balance_after_minor, Some(955_000));
        assert_eq!(read.rows[0].occurred_date, "2026-12-12");
        assert_eq!(read.rows[1].amount_minor, 10_000_000);
        assert_ne!(read.rows[0].fingerprint, read.rows[1].fingerprint);
    }

    #[test]
    fn skip_rows_drops_preamble_before_header() {
        let mut profile = profile();
        profile.skip_rows = 2;
        let csv = "ACB - Sao ke\nTu 01/12/2026 den 31/12/2026\n\
                   Ngày,Diễn giải,Ghi nợ,Ghi có,Số dư,Mã GD\n\
                   12/12/2026,GRAB RIDE,\"45.000\",,955.000,FT1\n";
        let read = read_statement(
            csv.as_bytes(),
            &profile,
            &Currency::vnd(),
            Uuid::from_u128(1),
        )
        .unwrap();
        assert!(read.errors.is_empty());
        assert_eq!(read.rows.len(), 1);
        assert_eq!(read.rows[0].amount_minor, -45_000);
        // Physical line number includes the two preamble lines.
        assert_eq!(read.rows[0].line, 4);
    }

    #[test]
    fn bad_rows_are_reported_not_fatal() {
        let csv = "Ngày,Diễn giải,Ghi nợ,Ghi có,Số dư,Mã GD\n\
                   not-a-date,GRAB,\"45.000\",,,FT1\n\
                   12/12/2026,OK,,1.000.000,1.000.000,FT2\n";
        let read = read_statement(
            csv.as_bytes(),
            &profile(),
            &Currency::vnd(),
            Uuid::from_u128(1),
        )
        .unwrap();
        assert_eq!(read.rows.len(), 1);
        assert_eq!(read.errors.len(), 1);
        assert_eq!(read.errors[0].line, 2);
    }

    fn stored_zip(files: &[(&str, &str)]) -> Vec<u8> {
        fn crc32(data: &[u8]) -> u32 {
            let mut crc = 0xFFFF_FFFFu32;
            for &byte in data {
                crc ^= byte as u32;
                for _ in 0..8 {
                    crc = if crc & 1 != 0 {
                        (crc >> 1) ^ 0xEDB8_8320
                    } else {
                        crc >> 1
                    };
                }
            }
            !crc
        }
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, text) in files {
            let data = text.as_bytes();
            let offset = out.len() as u32;
            let crc = crc32(data);
            let size = data.len() as u32;
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);

            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&crc.to_le_bytes());
            central.extend_from_slice(&size.to_le_bytes());
            central.extend_from_slice(&size.to_le_bytes());
            central.extend_from_slice(&(name.len() as u16).to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let central_offset = out.len() as u32;
        let central_size = central.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&central_size.to_le_bytes());
        out.extend_from_slice(&central_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    fn xlsx_statement() -> Vec<u8> {
        let content_types = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
<Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>
</Types>"#;
        let rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>"#;
        let workbook = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
<sheets><sheet name="SaoKe" sheetId="1" r:id="rId1"/></sheets>
</workbook>"#;
        let workbook_rels = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/>
</Relationships>"#;
        let row = |r: u32, cells: &str| format!(r#"<row r="{r}">{cells}</row>"#);
        let text = |cell: &str, value: &str| {
            format!(r#"<c r="{cell}" t="inlineStr"><is><t>{value}</t></is></c>"#)
        };
        let number = |cell: &str, value: &str| format!(r#"<c r="{cell}"><v>{value}</v></c>"#);
        let sheet = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{}{}{}{}{}</sheetData></worksheet>"#,
            row(1, &text("A1", "Sao ke ACB")),
            row(
                2,
                &[
                    text("A2", "Ngày"),
                    text("B2", "Diễn giải"),
                    text("C2", "Ghi nợ"),
                    text("D2", "Ghi có"),
                    text("E2", "Số dư"),
                    text("F2", "Mã GD"),
                ]
                .concat()
            ),
            row(
                3,
                &[
                    text("A3", "12/12/2026"),
                    text("B3", "GRAB RIDE"),
                    number("C3", "-45000"),
                    number("E3", "955000"),
                    text("F3", "FT1"),
                ]
                .concat()
            ),
            row(
                4,
                &[
                    text("A4", "11/12/2026"),
                    text("B4", "LUONG"),
                    number("D4", "10000000"),
                    number("E4", "1000000"),
                    text("F4", "FT2"),
                ]
                .concat()
            ),
            row(
                5,
                &[
                    text("A5", "khong phai ngay"),
                    text("B5", "BAD"),
                    number("C5", "1000"),
                ]
                .concat()
            )
        );
        stored_zip(&[
            ("[Content_Types].xml", content_types),
            ("_rels/.rels", rels),
            ("xl/workbook.xml", workbook),
            ("xl/_rels/workbook.xml.rels", workbook_rels),
            ("xl/worksheets/sheet1.xml", &sheet),
        ])
    }

    #[test]
    fn reads_excel_statement_with_preamble_and_numbers() {
        let mut profile = profile();
        profile.skip_rows = 1;
        let read = read_statement(
            &xlsx_statement(),
            &profile,
            &Currency::vnd(),
            Uuid::from_u128(1),
        )
        .unwrap();
        assert_eq!(read.detected_encoding, "excel");
        assert_eq!(read.rows.len(), 2);
        assert_eq!(read.errors.len(), 1);
        assert_eq!(read.errors[0].line, 5);
        assert!(read.errors[0].message.contains("date"));
        let first = &read.rows[0];
        assert_eq!(first.line, 3);
        assert_eq!(first.occurred_date, "2026-12-12");
        assert_eq!(first.amount_minor, -45_000);
        assert_eq!(first.balance_after_minor, Some(955_000));
        assert_eq!(first.description, "GRAB RIDE");
        assert_eq!(first.reference.as_deref(), Some("FT1"));
        let second = &read.rows[1];
        assert_eq!(second.line, 4);
        assert_eq!(second.amount_minor, 10_000_000);
        assert_eq!(second.reference.as_deref(), Some("FT2"));
    }

    #[test]
    fn excel_date_cell_formats_as_iso_date() {
        let cell = Data::DateTime(calamine::ExcelDateTime::new(
            46368.0,
            calamine::ExcelDateTimeType::DateTime,
            false,
        ));
        assert_eq!(cell_text(&cell), "2026-12-12");
    }

    #[test]
    fn windows_1258_is_decoded() {
        let profile = StatementProfile {
            bank: "ACB".into(),
            delimiter: None,
            skip_rows: 0,
            amount_convention: AmountConvention::Signed,
            columns: ColumnMap {
                date: "date".into(),
                description: Some("desc".into()),
                amount: Some("amount".into()),
                debit: None,
                credit: None,
                balance: Some("balance".into()),
                reference: Some("ref".into()),
            },
        };
        let mut bytes =
            b"date,desc,amount,balance,ref\n12/12/2026,c\xe0 ph\xea,-45000,955000,FT1\n".to_vec();
        let read = read_statement(&bytes, &profile, &Currency::vnd(), Uuid::from_u128(1)).unwrap();
        assert_eq!(read.detected_encoding, "windows-1258");
        assert_eq!(read.rows.len(), 1);
        assert_eq!(read.rows[0].amount_minor, -45_000);
        let _ = &mut bytes;
    }
}
