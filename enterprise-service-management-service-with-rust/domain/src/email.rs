//! Raw gateway messages (spec §6.3a). No raw mail or attachments leave this parser.

use mail_parser::{Headers, MessageParser};

/// A human message from the mailbox verified by the gateway.
#[derive(Debug, PartialEq, Eq)]
pub struct Mail {
    /// Bare mailbox, compared case-insensitively to the provisioned address.
    pub sender: String,
    /// The unique Message-ID without angle brackets.
    pub id: String,
    /// Thread identifiers from In-Reply-To and References.
    pub parents: Vec<String>,
    /// Decoded subject for new cases.
    pub subject: String,
    /// First text body, including any quoted history.
    pub body: String,
}

fn automatic(headers: Headers<'_>) -> bool {
    headers.contains("List-Id")
        || headers.contains("X-Autoreply")
        || headers.contains("X-Autorespond")
        || headers
            .all("Return-Path")
            .any(|h| h.raw_value().trim_ascii() == b"<>")
        || headers.all("Auto-Submitted").any(|h| {
            !h.raw_value()
                .split(|c| *c == b';')
                .next()
                .unwrap_or_default()
                .trim_ascii()
                .eq_ignore_ascii_case(b"no")
        })
        || headers.all("Precedence").any(|h| {
            ["bulk", "list", "junk"].iter().any(|s| {
                h.raw_value()
                    .trim_ascii()
                    .eq_ignore_ascii_case(s.as_bytes())
            })
        })
}

// Bare ASCII addresses and message identifiers only. These go back to the gateway as headers.
fn bare(value: &str) -> bool {
    value
        .split_once('@')
        .is_some_and(|(left, right)| !left.is_empty() && !right.is_empty() && !right.contains('@'))
        && value
            .bytes()
            .all(|b| b.is_ascii_graphic() && !b"<>(),;:\\\"[]".contains(&b))
}

/// The header text without comments and quoted strings, which may say anything.
fn statements(value: &[u8]) -> String {
    let mut out = String::new();
    let (mut depth, mut quoted, mut escaped) = (0_u32, false, false);
    for c in String::from_utf8_lossy(value).chars() {
        if escaped {
            escaped = false;
        } else if c == '\\' && (quoted || depth > 0) {
            escaped = true;
        } else if quoted {
            quoted = c != '"';
        } else if c == '(' {
            depth += 1;
        } else if c == ')' && depth > 0 {
            depth -= 1;
            out.push(' ');
        } else if depth == 0 && c == '"' {
            quoted = true;
            out.push(' ');
        } else if depth == 0 {
            out.push(c.to_ascii_lowercase());
        }
    }
    out
}

/// Whether the receiving mail service found that the sender's domain passed DMARC.
///
/// Only the first `Authentication-Results` header is read: the receiving service puts its own above
/// whatever arrived with the message. Every DMARC result in it must be a pass for the domain of
/// `sender`, and there must be one. Call this only for mail taken from a service that adds the
/// header; on any other message the sender could have written it.
#[must_use]
pub fn dmarc_passed(raw: &[u8], sender: &str) -> bool {
    let Some((_, domain)) = sender.rsplit_once('@') else {
        return false;
    };
    let from = format!("header.from={}", domain.to_ascii_lowercase());
    let Some(message) = MessageParser::default().parse_headers(raw) else {
        return false;
    };
    let headers = message.headers();
    let Some(first) = headers.all("Authentication-Results").next() else {
        return false;
    };
    let text = statements(first.raw_value());
    let mut found = false;
    for result in text.split(';') {
        let mut words = result.split_whitespace();
        let Some(verdict) = words.find_map(|w| w.strip_prefix("dmarc=")) else {
            continue;
        };
        if verdict != "pass" || !words.any(|w| w == from) {
            return false;
        }
        found = true;
    }
    found
}

/// Decode a message, returning None for automated or bulk messages.
///
/// # Errors
///
/// Refuse missing or conflicting identity, ambiguous thread headers and empty text.
pub fn parse(raw: &[u8], verified: &str) -> Result<Option<Mail>, &'static str> {
    let msg = MessageParser::default()
        .parse(raw)
        .ok_or("invalid message")?;
    let headers = msg.headers();
    if automatic(headers)
        || msg
            .content_type()
            .and_then(|c| c.subtype())
            .is_some_and(|s| {
                ["report", "delivery-status", "disposition-notification"]
                    .iter()
                    .any(|v| s.eq_ignore_ascii_case(v))
            })
    {
        return Ok(None);
    }
    let from = msg.from().ok_or("missing From")?;
    if headers.all("From").count() != 1
        || from.mailboxes().count() != 1
        || !bare(verified)
        || verified.len() > 254
        || !from.contains(verified)
    {
        return Err("expected one From matching the verified sender");
    }
    let id = msg.message_id().ok_or("missing Message-ID")?;
    if headers.all("Message-ID").count() != 1
        || !bare(id)
        || id.len() > 998
        || headers
            .value("Message-ID")
            .and_then(|v| v.as_text_list())
            .is_some_and(|ids| ids.len() != 1)
    {
        return Err("expected one Message-ID");
    }
    let mut parents = Vec::new();
    for (name, values) in [
        ("In-Reply-To", msg.in_reply_to()),
        ("References", msg.references()),
    ] {
        if headers.contains(name) {
            let ids = values.ok_or("invalid thread header")?;
            if headers.all(name).count() != 1 || ids.is_empty() || ids.len() > 100 {
                return Err("invalid thread header");
            }
            for parent in ids.iter() {
                if !bare(parent) || parent.len() > 998 || parent == id {
                    return Err("invalid parent Message-ID");
                }
                parents.push(parent.to_owned());
            }
        }
    }
    let subject = msg.subject().unwrap_or_default();
    let text = msg.body_text(0).ok_or("missing text body")?;
    let body = text.trim();
    if body.is_empty() || body.contains('\0') || subject.contains('\0') {
        return Err("invalid subject or empty or invalid body");
    }
    Ok(Some(Mail {
        sender: verified.to_ascii_lowercase(),
        id: id.to_owned(),
        parents,
        subject: subject.to_owned(),
        body: body.to_owned(),
    }))
}

/// Deterministic bilingual (`en`, `cy`, `fr`) detection for brief gratitude / acknowledgement
/// replies (e.g. `"Thanks!"`, `"Diolch yn fawr!"`, `"Merci beaucoup"`) so polite replies on a
/// resolved email thread append a comment without needlessly reopening the case.
#[must_use]
pub fn is_thank_you(body: &str) -> bool {
    const BLOCKERS: &[&str] = &[
        "still", "not", "broken", "error", "issue", "problem", "failed", "fail", "help", "urgent",
        "but", "however", "actually", "wait", "cannot", "can't", "doesn't", "won't", "didn't",
        "isn't", "unable", "wrong", "again", "dim", "ond", "eto", "mais", "pas", "encore",
        "toujours",
    ];
    const PHRASES: &[&str] = &[
        "thank you",
        "thanks",
        "many thanks",
        "thx",
        "ty",
        "cheers",
        "appreciated",
        "all sorted",
        "all good",
        "works now",
        "working now",
        "fixed now",
        "diolch",
        "merci",
        "parfait",
        "c'est bon",
    ];
    let mut fresh = String::new();
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('>')
            || trimmed.starts_with("---")
            || trimmed.starts_with("___")
            || trimmed.starts_with("From:")
            || trimmed.starts_with("Sent:")
            || (trimmed.starts_with("On ") && trimmed.ends_with("wrote:"))
        {
            break;
        }
        if !trimmed.is_empty() {
            if !fresh.is_empty() {
                fresh.push(' ');
            }
            fresh.push_str(trimmed);
        }
    }
    if fresh.is_empty() || fresh.contains('?') || fresh.chars().count() > 120 {
        return false;
    }
    let normalized: String = fresh
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '\'' {
                c
            } else {
                ' '
            }
        })
        .collect();
    let words: Vec<&str> = normalized.split_whitespace().collect();
    if words.is_empty() || words.len() > 12 || words.iter().any(|w| BLOCKERS.contains(w)) {
        return false;
    }
    let joined = words.join(" ");
    PHRASES.iter().any(|p| {
        joined == *p
            || joined.starts_with(&format!("{p} "))
            || joined.ends_with(&format!(" {p}"))
            || joined.contains(&format!(" {p} "))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_mime_and_leaves_out_attachments() {
        let raw = concat!(
            "From: Ann <Ann@example.org>\r\nMessage-ID: <first@example.org>\r\n",
            "Subject: =?utf-8?Q?Caf=C3=A9?=\r\nAuto-Submitted: no\r\n",
            "Content-Type: multipart/mixed; boundary=X\r\n\r\n",
            "--X\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n",
            "H=C3=A9llo\r\n--X\r\nContent-Type: text/plain\r\nContent-Disposition: attachment\r\n\r\nprivate\r\n--X--\r\n"
        );
        let mail = parse(raw.as_bytes(), "ann@example.org").unwrap().unwrap();
        assert_eq!(mail.subject, "Café");
        assert_eq!(mail.body, "Héllo");
        assert_eq!(mail.id, "first@example.org");
        assert!(mail.parents.is_empty());
    }

    #[test]
    fn ignores_machine_messages_even_without_sender_or_id() {
        for header in [
            "Auto-Submitted: auto-replied",
            "Auto-Submitted: auto-generated; owner=x",
            "List-Id: list",
            "Precedence: Bulk",
            "Return-Path: <>",
            "Content-Type: multipart/report",
        ] {
            assert_eq!(
                parse(format!("{header}\r\n\r\naway").as_bytes(), ""),
                Ok(None),
                "{header}"
            );
        }
    }

    #[test]
    fn requires_unambiguous_verified_sender_and_identifiers() {
        let check = |extra: &str| {
            parse(
                format!("From: a@example.org\nMessage-ID: <m@example.org>\n{extra}\n\nhello")
                    .as_bytes(),
                "a@example.org",
            )
        };
        for invalid in [
            "From: b@example.org",
            "Message-ID: <b@example.org>",
            "References: <>",
            "In-Reply-To: <m@example.org>",
        ] {
            assert!(check(invalid).is_err(), "{invalid}");
        }
        assert!(
            parse(
                b"From: b@example.org\nMessage-ID: <m@example.org>\n\ntext",
                "a@example.org"
            )
            .is_err()
        );
        let mail = check("References: <a@example.org>\n <b@example.org>")
            .unwrap()
            .unwrap();
        assert_eq!(mail.parents, ["a@example.org", "b@example.org"]);
    }

    #[test]
    fn a_dmarc_pass_counts_only_from_the_first_results_for_the_senders_domain() {
        let passed = |headers: &str| {
            dmarc_passed(
                format!("{headers}From: a@example.org\r\n\r\nhello").as_bytes(),
                "a@Example.org",
            )
        };
        let results = |text: &str| format!("Authentication-Results: {text}\r\n");
        // As Exchange Online writes it: folded, no server name, comments and an action.
        assert!(passed(&results(
            "spf=pass (sender IP is 192.0.2.1)\r\n smtp.mailfrom=example.org; dkim=pass\r\n (signature was verified) header.d=example.org;dmarc=pass action=none\r\n header.from=example.org;compauth=pass reason=100"
        )));
        assert!(passed(&results(
            "mx.example.net; dmarc=pass header.from=EXAMPLE.ORG"
        )));
        for no in [
            "mx; dmarc=fail action=none header.from=example.org",
            "mx; dmarc=bestguesspass header.from=example.org",
            "mx; dmarc=none header.from=example.org",
            "mx; dmarc=pass header.from=example.net",
            "mx; dmarc=pass",
            "mx; spf=pass smtp.mailfrom=example.org",
            "mx; spf=pass (dmarc=pass header.from=example.org)",
            "mx; spf=pass reason=\"; dmarc=pass header.from=example.org\"",
            "mx; dmarc=fail header.from=example.org; dmarc=pass header.from=example.org",
        ] {
            assert!(!passed(&results(no)), "{no}");
        }
        assert!(!passed(""));
        let ours = results("mx; dmarc=fail header.from=example.org");
        let theirs = results("mx; dmarc=pass header.from=example.org");
        assert!(!passed(&format!("{ours}{theirs}")));
    }

    #[test]
    fn detects_bilingual_thank_you_without_swallowing_followups() {
        for yes in [
            "Thanks!",
            "Thank you so much, all sorted.",
            "Diolch yn fawr!\r\n\r\nOn Tue, 1 Jan wrote:\r\n> Your issue is resolved.",
            "Merci beaucoup, parfait !",
            "Cheers, working now!",
        ] {
            assert!(is_thank_you(yes), "expected thank-you: {yes}");
        }
        for no in [
            "Thanks, can you also reset Bob's password?",
            "Thanks for looking, but it is still broken.",
            "Actually the printer is jamming again.",
            "Diolch, ond mae dal yn methu.",
            "Merci mais ce n'est pas résolu.",
            "",
        ] {
            assert!(!is_thank_you(no), "expected follow-up: {no}");
        }
    }
}
