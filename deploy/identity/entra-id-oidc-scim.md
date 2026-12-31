# Microsoft Entra ID (OIDC + SCIM 2.0) Integration Pack

## 1. OIDC Sign-On (Service + UI BFF)

Create two app registrations in Microsoft Entra ID.

**ESM API** (the service verifies tokens issued for it):

- In the manifest set `requestedAccessTokenVersion` to `2`. Without it Entra issues version 1 tokens, from another
  issuer, and every request is refused.
- **Expose an API**: keep the Application ID URI `api://<esm-api-app-id>` and add a delegated scope `access`.
- **App roles**, assigned to users and groups under the API's enterprise application:
  - `esm.user`: raises and follows cases
  - `esm.admin`: configures the tenant
  - `esm.dept.it`, `esm.dept.hr`, `esm.dept.facilities`, `esm.dept.finance`, `esm.dept.legal`: works in that department

**ESM Web UI** (confidential client, authorization code with PKCE):

- **Redirect URI (Web)**: `https://<esm-host>/signin/oidc/callback`
- **API permissions**: the ESM API's `access` scope, with admin consent.

### Service environment variables

```bash
ESM_OIDC_ISSUER=https://login.microsoftonline.com/<entra-tenant-guid>/v2.0
ESM_OIDC_AUDIENCES=<esm-api-app-id>
ESM_OIDC_ROLES_CLAIM=roles
ESM_OIDC_USER_CLAIM=oid
ESM_OIDC_REQUIRE_VERIFIED_EMAIL=false
ESM_OIDC_ROLE_MAP='{
  "esm.user": {"tenant": ["<esm-tenant-id>"], "access": ["write"]},
  "esm.admin": {"tenant": ["<esm-tenant-id>"], "access": ["admin"]},
  "esm.dept.it": {"tenant": ["<esm-tenant-id>"], "access": ["write"], "dept": ["it"]},
  "esm.dept.hr": {"tenant": ["<esm-tenant-id>"], "access": ["write"], "dept": ["hr"]},
  "esm.dept.facilities": {"tenant": ["<esm-tenant-id>"], "access": ["write"], "dept": ["facilities"]},
  "esm.dept.finance": {"tenant": ["<esm-tenant-id>"], "access": ["write"], "dept": ["finance"]},
  "esm.dept.legal": {"tenant": ["<esm-tenant-id>"], "access": ["write"], "dept": ["legal"]}
}'
```

- The role map is role, then attribute, then a list of values. It may also be a file, `ESM_OIDC_ROLE_MAP_FILE`.
  Multi-line values work in a shell or a compose file; in a systemd environment file write it on one line.
- Every role names the tenant: a token whose roles give no tenant, or two different ones, is refused. A tenant id
  is lower-case letters, digits and hyphens. A `dept` value is the department's key in ESM.
- `ESM_OIDC_AUDIENCES` is the API's application (client) id, which is what a version 2 access token carries as
  `aud`, not the `api://` URI.
- `ESM_OIDC_REQUIRE_VERIFIED_EMAIL=false`: Entra ID access tokens carry no `email_verified` claim, and the default
  refuses a token without it.

- `ESM_OIDC_USER_CLAIM` is the token claim the service compares with a SCIM user's `externalId`, so that a person
  deactivated through SCIM is refused while their token is still valid. `oid`, the default, is Entra's object id.
  Entra's `sub` differs for every application, so it cannot serve. See the attribute mapping in section 2.

Unmapped Entra roles grant **zero** permissions (fail-closed by design).

### UI BFF environment variables

```bash
ORIGIN=https://<esm-host>
PUBLIC_OIDC_DIRECT_ENABLED=true
OIDC_ISSUER=https://login.microsoftonline.com/<entra-tenant-guid>/v2.0
OIDC_CLIENT_ID=<esm-web-ui-app-id>
OIDC_CLIENT_SECRET_FILE=/run/secrets/oidc_client_secret
OIDC_SCOPES="openid profile email offline_access api://<esm-api-app-id>/access"
OIDC_TENANT_ID=<entra-tenant-guid>
```

The `api://` scope is what makes Entra issue an access token for the ESM API, with the app roles in it. Without it
the service refuses every request.

## 2. SCIM 2.0 Provisioning & Active Offer Language Flags

Configure Entra ID Enterprise Applications → Provisioning with:
- **Tenant URL**: `https://<esm-api-internal-host>/scim/v2`
- **Secret Token**: a dedicated machine admin bearer token for `<esm-tenant-id>`

### Recommended SCIM Attribute Mappings

| Entra ID attribute | ESM SCIM 2.0 attribute | Purpose |
| --- | --- | --- |
| `userPrincipalName` | `userName` | Stable subject login id |
| `objectId` | `externalId` | Immutable directory link, matched with the token's `oid`. Replace Entra's default, `mailNickname` |
| `displayName` | `displayName` | Agent picker & case display |
| `mail` | `emails[type eq "work"].value` | Verified email gateway matching |
| `preferredLanguage` | `preferredLanguage` | Default requester case language (e.g. `cy`, `fr`) |
| `extension_<app>_SpokenLanguages` | `languages` (array, e.g. `["en","cy"]`) | Active Offer agent auto-routing for secondary-language requests |
| `department` | `urn:ietf:params:scim:schemas:extension:enterprise:2.0:User:department` | Department key for Active Offer matching |
| `officeLocation` | `location` | Site / building context |
| `manager` | `urn:ietf:params:scim:schemas:extension:enterprise:2.0:User:manager.value` | Manager reference for approval workflows |
| `Switch([IsSoftDeleted], ...)` | `active` | Immediate deactivation blocks live tokens on next request |

> **Not yet verified**: Live Entra ID sign-on, key rotation, and Entra SCIM sync have not been executed against a live
> Microsoft 365 tenant. `scripts/test-deploy entra` gives the service these settings and a token shaped like
> Entra's, from a stand-in provider.
