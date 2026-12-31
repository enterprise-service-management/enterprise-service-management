# Microsoft Entra ID (OIDC + SCIM 2.0) Integration Pack

## 1. OIDC Sign-On (Service + UI BFF)

Create an Entra ID App Registration for the ESM Web UI (confidential client, Authorization Code + PKCE):

- **Redirect URI (Web)**: `https://<esm-host>/signin/oidc/callback`
- **App Roles** (define explicit roles matching your tenant's departments):
  - `esm.admin`
  - `esm.dept.it`
  - `esm.dept.hr`
  - `esm.dept.facilities`
  - `esm.dept.finance`
  - `esm.dept.legal`
- **Token configuration**: emit the `roles` claim in access tokens for the API audience.

### Service environment variables

```bash
ESM_OIDC_ISSUER=https://login.microsoftonline.com/<entra-tenant-guid>/v2.0
ESM_OIDC_AUDIENCE=api://<esm-api-app-id>
ESM_OIDC_TENANT=<esm-tenant-id>
ESM_OIDC_ROLE_CLAIM=roles
ESM_OIDC_ROLE_MAP='{"esm.admin":["access=admin"],"esm.dept.it":["dept=it"],"esm.dept.hr":["dept=hr"],"esm.dept.facilities":["dept=facilities"],"esm.dept.finance":["dept=finance"],"esm.dept.legal":["dept=legal"]}'
```

Unmapped Entra roles grant **zero** permissions (fail-closed by design).

### UI BFF environment variables

```bash
ORIGIN=https://<esm-host>
PUBLIC_OIDC_DIRECT_ENABLED=true
OIDC_ISSUER=https://login.microsoftonline.com/<entra-tenant-guid>/v2.0
OIDC_CLIENT_ID=<entra-client-id>
OIDC_CLIENT_SECRET_FILE=/run/secrets/oidc_client_secret
```

## 2. SCIM 2.0 Provisioning & Active Offer Language Flags

Configure Entra ID Enterprise Applications → Provisioning with:
- **Tenant URL**: `https://<esm-api-internal-host>/scim/v2`
- **Secret Token**: a dedicated machine admin bearer token for `<esm-tenant-id>`

### Recommended SCIM Attribute Mappings

| Entra ID attribute | ESM SCIM 2.0 attribute | Purpose |
| --- | --- | --- |
| `userPrincipalName` | `userName` | Stable subject login id |
| `objectId` | `externalId` | Immutable directory link |
| `displayName` | `displayName` | Agent picker & case display |
| `mail` | `emails[type eq "work"].value` | Verified email gateway matching |
| `preferredLanguage` | `preferredLanguage` | Default requester case language (e.g. `cy`, `fr`) |
| `extension_<app>_SpokenLanguages` | `languages` (array, e.g. `["en","cy"]`) | Active Offer agent auto-routing for secondary-language requests |
| `department` | `urn:ietf:params:scim:schemas:extension:enterprise:2.0:User:department` | Department key for Active Offer matching |
| `officeLocation` | `location` | Site / building context |
| `manager` | `urn:ietf:params:scim:schemas:extension:enterprise:2.0:User:manager.value` | Manager reference for approval workflows |
| `Switch([IsSoftDeleted], ...)` | `active` | Immediate deactivation blocks live tokens on next request |

> **Not yet verified**: Live Entra ID sign-on, key rotation, and Entra SCIM sync have not been executed against a live Microsoft 365 tenant.
