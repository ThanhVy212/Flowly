use std::path::Path;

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
    let header_index = HeaderIndex::new(&headers);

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
            Ok(record) => record,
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

fn parse_record(
    record: &csv::StringRecord,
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
    fn new(headers: &csv::StringRecord) -> Self {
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

    fn get<'a>(&self, record: &'a csv::StringRecord, name: &str) -> Option<&'a str> {
        let index = self.index_of(name)?;
        record.get(index).map(str::trim).filter(|s| !s.is_empty())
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
