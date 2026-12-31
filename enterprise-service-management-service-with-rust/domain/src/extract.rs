//! Rule-based field extraction from the plain text of invoices and HR forms (spec §6.9).
//!
//! This is pattern matching, not machine learning, and it does no OCR. Every value carries the line it
//! came from, so a person can check it before anything uses it.

use std::sync::LazyLock;

use lopdf::{Document, LoadOptions};
use regex::Regex;
use serde::Serialize;

/// One value found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Found {
    /// Which field.
    pub field: &'static str,
    /// The text of the value.
    pub value: String,
    /// The line it was found on, counting from one.
    pub line: usize,
}

static PATTERNS: LazyLock<Vec<(&'static str, Regex)>> = LazyLock::new(|| {
    [
        ("invoice_number", r"(?i)\binvoice\s*(?:number|no\.?|#)\s*[:#]?\s*([A-Z0-9][A-Z0-9/-]*)"),
        ("purchase_order", r"(?i)\b(?:purchase order|PO)\s*(?:number|no\.?|#)?\s*:\s*([A-Z0-9][A-Z0-9/-]*)"),
        ("invoice_date", r"(?i)\b(?:invoice )?date\s*:\s*(\d{4}-\d{2}-\d{2}|\d{1,2}/\d{1,2}/\d{4})"),
        ("total", r"(?i)^\s*(?:grand )?total(?: due| amount)?\s*:?\s*((?:GBP|EUR|USD|£|€|\$)?\s*[0-9][0-9,]*\.\d{2})"),
        ("tax", r"(?i)\bVAT(?: \(\d+%\))?\s*:\s*((?:GBP|EUR|USD|£|€|\$)?\s*[0-9][0-9,]*\.\d{2})"),
        ("employee_name", r"(?i)\b(?:employee|starter) name\s*:\s*(.+?)\s*$"),
        ("start_date", r"(?i)\bstart date\s*:\s*(\d{4}-\d{2}-\d{2}|\d{1,2}/\d{1,2}/\d{4})"),
        ("email", r"([A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,})"),
    ]
    .into_iter()
    .filter_map(|(name, pattern)| Regex::new(pattern).ok().map(|r| (name, r)))
    .collect()
});

/// The longest text read.
pub const MAX_TEXT: usize = 100_000;

/// The most bytes any one compressed stream of a PDF may unpack to.
const MAX_STREAM: usize = 1024 * 1024;
/// The most streams a PDF may hold, which with [`MAX_STREAM`] bounds what unpacking can cost.
const MAX_STREAMS: usize = 512;
/// The most pages read.
const MAX_PAGES: usize = 50;

/// The text of a PDF's pages, compressed or not. A file in which no page can be found is read for
/// literal strings instead. The input is untrusted: unpacking, pages and text are bounded, and a
/// document over the stream limit, or one the parser cannot survive, yields nothing.
#[must_use]
pub fn extract_pdf_text(bytes: &[u8]) -> String {
    let streams = bytes.windows(9).filter(|w| w == b"endstream");
    if streams.take(MAX_STREAMS + 1).count() > MAX_STREAMS {
        return String::new();
    }
    match std::panic::catch_unwind(|| page_text(bytes)) {
        Ok(Some(text)) => text,
        Ok(None) => literal_strings(bytes),
        Err(_) => String::new(),
    }
}

/// `None` when no page can be found.
fn page_text(bytes: &[u8]) -> Option<String> {
    let options = LoadOptions::with_max_decompressed_size(MAX_STREAM);
    let document = Document::load_mem_with_options(bytes, options).ok()?;
    let pages = document.get_pages();
    if pages.is_empty() {
        return None;
    }
    let mut text = String::new();
    for number in pages.keys().take(MAX_PAGES) {
        for chunk in document
            .extract_text_chunks_with_limit(&[*number], MAX_STREAM)
            .into_iter()
            .flatten()
        {
            text.push_str(&chunk);
        }
        text.push('\n');
        if text.len() >= MAX_TEXT {
            text.truncate(text.floor_char_boundary(MAX_TEXT));
            break;
        }
    }
    Some(text.trim().to_owned())
}

/// The literal strings (`(...)`) of uncompressed PDF text, one to a line.
fn literal_strings(bytes: &[u8]) -> String {
    let mut lines = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'(' {
            i += 1;
            let mut depth = 1_usize;
            let mut buf = Vec::new();
            while i < bytes.len() && depth > 0 {
                match bytes[i] {
                    b'\\' if i + 1 < bytes.len() => {
                        i += 1;
                        match bytes[i] {
                            b'n' => buf.push(b'\n'),
                            b'r' => buf.push(b'\r'),
                            b't' => buf.push(b'\t'),
                            other => buf.push(other),
                        }
                    }
                    b'(' => {
                        depth += 1;
                        buf.push(b'(');
                    }
                    b')' => {
                        depth -= 1;
                        if depth > 0 {
                            buf.push(b')');
                        }
                    }
                    b => buf.push(b),
                }
                i += 1;
            }
            if let Ok(s) = String::from_utf8(buf) {
                let trimmed = s.trim();
                if !trimmed.is_empty() {
                    lines.push(trimmed.to_owned());
                }
            }
        } else {
            i += 1;
        }
    }
    lines.join("\n")
}

/// The first value of each field in `text`.
#[must_use]
pub fn extract(text: &str) -> Vec<Found> {
    PATTERNS
        .iter()
        .filter_map(|(field, pattern)| {
            text.lines().enumerate().find_map(|(i, line)| {
                let value = pattern.captures(line)?.get(1)?.as_str().trim().to_string();
                Some(Found {
                    field,
                    value,
                    line: i + 1,
                })
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_an_invoice_and_not_the_subtotal() {
        let text = "ACME Ltd\nInvoice No: INV-0042\nDate: 2027-01-05\nSubtotal: £100.00\nVAT (20%): £20.00\nTotal due: £120.00\n";
        let got = extract(text);
        let value = |f: &str| got.iter().find(|x| x.field == f).map(|x| x.value.as_str());
        assert_eq!(value("invoice_number"), Some("INV-0042"));
        assert_eq!(value("total"), Some("£120.00"));
        assert_eq!(value("tax"), Some("£20.00"));
        assert_eq!(value("invoice_date"), Some("2027-01-05"));
        assert_eq!(value("employee_name"), None);
    }

    #[test]
    fn every_pattern_compiles() {
        assert_eq!(PATTERNS.len(), 8);
    }

    #[test]
    fn extracts_literal_text_streams_from_pdf() {
        let pdf = b"%PDF-1.4\n1 0 obj\n<< /Length 90 >>\nstream\nBT\n(Invoice No: INV-9910) Tj\n(Date: 2027-02-14) Tj\n(Total due: GBP 450.00) Tj\nET\nendstream\nendobj\n";
        let text = extract_pdf_text(pdf);
        let got = extract(&text);
        let value = |f: &str| got.iter().find(|x| x.field == f).map(|x| x.value.as_str());
        assert_eq!(value("invoice_number"), Some("INV-9910"));
        assert_eq!(value("invoice_date"), Some("2027-02-14"));
        assert_eq!(value("total"), Some("GBP 450.00"));
    }

    #[test]
    fn a_hostile_pdf_yields_nothing_and_does_not_crash() {
        let mut nested = b"%PDF-1.5\n1 0 obj\n".to_vec();
        nested.extend(std::iter::repeat_n(b'[', 200_000));
        assert_eq!(extract_pdf_text(&nested), "");
        let streams = b"(Total: 1.00) endstream\n".repeat(MAX_STREAMS + 1);
        assert_eq!(extract_pdf_text(&streams), "");
    }
}
