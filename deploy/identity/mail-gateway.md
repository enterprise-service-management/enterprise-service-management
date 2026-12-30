# Centralised Mail Gateway Relay Pack

Enterprise Service Management isolates mail transport behind a small, stateless mail gateway holding a machine token (`svc=true`) for one tenant. This keeps MIME ingestion auditable and avoids storing SMTP/IMAP credentials inside the web-facing service.

## Inbound MIME Relay (`POST /api/channels/email/raw`)

1. Map each inbound support mailbox address to a catalogue key:
   - `it-help@example.gov.uk` → `catalogue_key=it-incident`
   - `facilities@example.gov.uk` → `catalogue_key=facilities-repair`
   - `foi@example.gov.uk` → `catalogue_key=foi-request`
2. Forward the raw RFC 5322 message bytes from Postfix, Haraka, or an Exchange Online transport webhook:
   ```bash
   curl -fsS -X POST "https://<esm-api>/api/channels/email/raw?catalogue_key=it-incident" \
     -H "Authorization: Bearer <machine-svc-token>" \
     -H "Content-Type: message/rfc822" \
     -H "X-ESM-Sender: <envelope-sender-verified-by-dmarc-spf>" \
     --data-binary @message.eml
   ```
3. Only active provisioned users with a unique matching email address open or reply to raw-email cases. Automated bounces (`Auto-Submitted`, `Precedence: bulk`) and duplicate `Message-ID`s are ignored idempotently.

## Outbound Agent Reply Poller (`replies/claim` & `replies/{id}/delivered`)

Run a 15-second cron/systemd timer on the originating gateway:

```bash
# 1. Claim pending public agent replies destined for this gateway
POST /api/channels/email/replies/claim
Authorization: Bearer <machine-svc-token>

# 2. Send each reply over internal TLS SMTP with In-Reply-To / References headers

# 3. Acknowledge delivery so the outbox marks it sent
POST /api/channels/email/replies/{id}/delivered
Authorization: Bearer <machine-svc-token>
```

> **Not yet verified**: Tested end-to-end against PostgreSQL in `tests/main.rs` (`email_round_trip_is_private_threaded_and_retryable`), not yet verified against a live Exchange Online or Postfix relay.
