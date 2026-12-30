# Zero-Config Enterprise Directory, Identity & Mail Packs

Ready-to-adapt configuration templates for connecting Enterprise Service Management to regional identity providers, HR directories, and centralised mail gateways without custom middleware:

- [Microsoft Entra ID (OIDC + SCIM 2.0)](entra-id-oidc-scim.md) — App Registration, explicit role-to-department mapping, Active Offer language flags, and SCIM 2.0 attribute mapping
- [Keycloak / Sovereign OIDC Realm Template](keycloak-realm.json) — importable realm template with tenant/department/admin role mappers (placeholder values only)
- [Centralised Mail Gateway Relay Pack](mail-gateway.md) — connecting Exchange Online, Postfix, or Haraka to `POST /api/channels/email/raw` and the private outbound reply queue

> **Status**: Configuration templates only. Live Microsoft Entra ID sign-on, token refresh, signing-key rotation, SCIM sync, and live mail relay delivery remain unverified against external tenant infrastructure.
