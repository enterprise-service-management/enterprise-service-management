//! Who is calling: a verified token, its tenant and departments (spec §7).
//!
//! Token verification (PASETO key loading/refresh + OIDC discovery/JWKS + multi-verifier
//! dispatch) comes from `axa::paseto` and `axa::oidc`. This module layers ESM's optional
//! CIDR IP allow-list and the tenant-scoped `Caller` extractor (SCIM active check & rate limits).

use std::{collections::BTreeSet, net::IpAddr, sync::Arc};

use authentication_verifier::{Claims, Policy, ReloadablePolicy, ReloadableVerifier, Verifier};
use axa::{
    AppContext, Error,
    error::ErrorDetail,
    oidc::{OidcSettings, OidcVerifier},
    paseto::{
        Guard, GuardConfig, Rejection, derive_action,
        key_fetch::{KeySetSource, load_verifier, spawn_key_refresh},
    },
};
use axum::{
    extract::{FromRequestParts, Request, State},
    http::{HeaderMap, StatusCode, request::Parts},
    middleware::Next,
    response::{IntoResponse, Response},
};

use base64::Engine as _;

use crate::ip_allowlist::AllowList;

tokio::task_local! {
    /// Whether the request being served came from outside the administrator allow-list.
    static OUTSIDE_ALLOWLIST: bool;
}

/// The audience the shared authentication service puts in every token.
pub const DEFAULT_AUDIENCE: &str = "main-x-service";
const DEFAULT_ISSUER: &str = "authentication-service";

/// Who may sign a token this service accepts: the shared authentication service (PASETO), a
/// deployment's own `OpenID` Connect provider, or both. There is no switch to turn checking off.
pub struct Auth {
    paseto: Arc<ReloadableVerifier>,
    key_source: Option<KeySetSource>,
    oidc: Option<Arc<OidcVerifier>>,
    allowlist: Option<Arc<AllowList>>,
    /// The provider claim that SCIM knows people by, beside the subject.
    user_claim: String,
}

/// Microsoft Entra ID's object id: its `sub` differs for every application, so SCIM's
/// `externalId` cannot be it.
const DEFAULT_USER_CLAIM: &str = "oid";

impl std::fmt::Debug for Auth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Auth")
            .field("key_source", &self.key_source)
            .field("oidc", &self.oidc)
            .field("allowlist", &self.allowlist)
            .finish_non_exhaustive()
    }
}

impl From<Verifier> for Auth {
    fn from(verifier: Verifier) -> Self {
        Self {
            paseto: Arc::new(ReloadableVerifier::new(verifier)),
            key_source: None,
            oidc: None,
            allowlist: None,
            user_claim: DEFAULT_USER_CLAIM.to_owned(),
        }
    }
}

impl Auth {
    /// Also accepts this provider's access tokens.
    #[must_use]
    pub fn with_oidc(mut self, oidc: OidcVerifier) -> Self {
        self.oidc = Some(Arc::new(oidc));
        self
    }

    /// Names the provider claim compared with SCIM's `externalId` (`oid` otherwise).
    #[must_use]
    pub fn with_user_claim(mut self, claim: &str) -> Self {
        claim.clone_into(&mut self.user_claim);
        self
    }

    /// Restricts SCIM and sensitive admin/machine endpoints to the given CIDR allow-list.
    #[must_use]
    pub fn with_ip_allowlist(mut self, allowlist: AllowList) -> Self {
        self.allowlist = Some(Arc::new(allowlist));
        self
    }

    /// What the environment names: `ESM_PASETO_KEYS` / `ESM_PASETO_KEYS_FILE` /
    /// `ESM_PASETO_KEYS_URL` (with `ESM_TOKEN_ISSUER` and `ESM_TOKEN_AUDIENCE`), and `ESM_OIDC_*`.
    ///
    /// # Errors
    ///
    /// With neither way of signing in configured, or either one invalid: the service does not
    /// start. A key set that cannot be fetched is invalid unless `ESM_PASETO_KEYS` is also set.
    pub async fn from_env() -> axa::Result<Self> {
        let oidc_settings =
            OidcSettings::from_env("ESM").map_err(|e| Error::string(&e.to_string()))?;
        let mut source = KeySetSource::from_env("ESM", DEFAULT_ISSUER, DEFAULT_AUDIENCE)
            .map_err(|e| Error::string(&e.to_string()))?;
        if source.inline_keys_json.is_none() && source.keys_url.is_none() && oidc_settings.is_none()
        {
            return Err(Error::string(
                "set ESM_PASETO_KEYS, ESM_PASETO_KEYS_FILE, ESM_PASETO_KEYS_URL, or ESM_OIDC_ISSUER",
            ));
        }
        source.allow_empty_keys = oidc_settings.is_some();
        let paseto = load_verifier(&source)
            .await
            .map_err(|e| Error::string(&e.to_string()))?;
        let mut auth = Self {
            paseto,
            key_source: source.keys_url.is_some().then_some(source),
            oidc: None,
            allowlist: None,
            user_claim: DEFAULT_USER_CLAIM.to_owned(),
        };
        if let Ok(claim) = std::env::var("ESM_OIDC_USER_CLAIM")
            && !claim.trim().is_empty()
        {
            auth = auth.with_user_claim(claim.trim());
        }
        if let Some(settings) = oidc_settings {
            let verifier =
                OidcVerifier::new(settings).map_err(|e| Error::string(&e.to_string()))?;
            auth = auth.with_oidc(verifier);
        }
        if let Some(list) = AllowList::from_env()? {
            auth = auth.with_ip_allowlist(list);
        }
        Ok(auth)
    }

    /// Polls the published key set every `ESM_PASETO_KEYS_REFRESH_SECS` (an hour; `0` never).
    /// Dropping or sending `true` on the returned shutdown sender stops the refresh task.
    #[must_use]
    pub fn spawn_key_refresh(
        &self,
    ) -> Option<(
        tokio::sync::watch::Sender<bool>,
        tokio::task::JoinHandle<()>,
    )> {
        let source = self.key_source.clone()?;
        let (tx, rx) = tokio::sync::watch::channel(false);
        let handle = spawn_key_refresh(self.paseto.clone(), source, rx)?;
        Some((tx, handle))
    }
}

/// The guard over every route.
#[derive(Debug)]
pub struct Gate {
    guard: Guard,
    allowlist: Option<Arc<AllowList>>,
    /// Set when a provider is accepted.
    user_claim: Option<String>,
}

/// What a provider's verified token says beyond [`Claims`].
#[derive(Debug, Clone)]
struct ProviderToken {
    user_id: Option<String>,
}

/// Reads `claim` from the bearer token. Only for a request whose token has already been verified:
/// nothing is checked here. A PASETO token is not a provider's.
fn provider_token(headers: &HeaderMap, claim: &str) -> Option<ProviderToken> {
    let token = headers.get("authorization")?.to_str().ok()?;
    let token = token.split_once(' ')?.1.trim();
    let mut parts = token.split('.');
    let (_, payload, _, None) = (parts.next()?, parts.next()?, parts.next()?, parts.next()) else {
        return None;
    };
    if token.starts_with("v4.") {
        return None;
    }
    let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .ok()?;
    let claims: serde_json::Value = serde_json::from_slice(&payload).ok()?;
    Some(ProviderToken {
        user_id: claims[claim].as_str().map(str::to_owned),
    })
}

/// Says, once for each person while the service runs, that SCIM cannot reach them.
fn warn_unprovisioned(tenant: &str, sub: &str) {
    static WARNED: std::sync::Mutex<BTreeSet<(String, String)>> =
        std::sync::Mutex::new(BTreeSet::new());
    let Ok(mut warned) = WARNED.lock() else {
        return;
    };
    if warned.len() < 10_000 && warned.insert((tenant.to_owned(), sub.to_owned())) {
        tracing::warn!(
            %tenant,
            subject = %sub,
            "scim_no_match: no provisioned user matches this sign-in, so deactivation cannot refuse it"
        );
    }
}

/// The routes a bearer token does not guard, because each request proves itself by signature.
pub(crate) const SIGNED_PATHS: [&str; 3] = [
    // Verified by Slack's own request signature (routes::channels).
    "/api/channels/slack/command",
    // Verified by the Microsoft Teams outgoing webhook HMAC signature (routes::channels).
    "/api/channels/teams/command",
    // Verified by the per-tenant peer HMAC-SHA256 signature under forced RLS (routes::federation).
    "/api/federation/inbound",
];

/// Builds the guard over every route, registering OIDC via `axa::paseto::Guard::with_verifier`.
#[must_use]
pub fn gate(auth: Auth) -> Arc<Gate> {
    let config = SIGNED_PATHS
        .iter()
        .fold(GuardConfig::new("case"), |config, path| {
            config.public_path(*path)
        });
    let mut guard = Guard::new(
        config,
        auth.paseto,
        Arc::new(ReloadablePolicy::new(Policy::default_policy())),
    );
    let user_claim = auth.oidc.is_some().then_some(auth.user_claim);
    if let Some(oidc) = auth.oidc {
        guard = guard.with_verifier(oidc);
    }
    Arc::new(Gate {
        guard,
        allowlist: auth.allowlist,
        user_claim,
    })
}

/// Verifies the bearer token and applies the policy; handlers find the [`Claims`] on the request.
pub async fn middleware(
    State(gate): State<Arc<Gate>>,
    mut request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path();
    // The address `axa` resolved from the connection and any `TRUSTED_PROXIES`.
    let client = request.extensions().get::<IpAddr>().copied();
    let outside = gate
        .allowlist
        .as_ref()
        .is_some_and(|allowlist| !allowlist.admits(client));
    if outside && AllowList::protects(path) {
        tracing::warn!(%path, "ip_allowlist_refused");
        return Rejection(StatusCode::FORBIDDEN, "ip not allowed".into()).into_response();
    }
    if gate.guard.config().is_public(path) {
        return next.run(request).await;
    }
    let action = derive_action(request.method(), path, gate.guard.config());
    let claims = match gate.guard.verify_claims(request.headers()).await {
        Ok(claims) => claims,
        Err(rejection) => return rejection.into_response(),
    };
    let decision = gate.guard.decide(&claims, action);
    if !decision.allowed || !decision.obligations.is_empty() {
        tracing::warn!(subject = %claims.sub, reason = %decision.reason, "auth_refused");
        return Rejection(StatusCode::FORBIDDEN, "forbidden".into()).into_response();
    }
    if let Some(claim) = &gate.user_claim
        && let Some(token) = provider_token(request.headers(), claim)
    {
        request.extensions_mut().insert(token);
    }
    request.extensions_mut().insert(claims);
    OUTSIDE_ALLOWLIST.scope(outside, next.run(request)).await
}

/// The caller, as handlers see them.
#[derive(Debug, Clone)]
pub struct Caller {
    /// The tenant every statement is confined to.
    pub tenant: String,
    /// Stable subject id.
    pub sub: String,
    /// Keys of the departments the caller works in.
    pub departments: BTreeSet<String>,
    /// Configures the tenant. Grants no sight of a restricted department's cases.
    pub admin: bool,
    /// A machine peer, such as a mail gateway.
    pub service: bool,
}

/// A `403` that says why.
///
/// # Errors
///
/// Always.
pub fn forbidden<T>(why: &str) -> axa::Result<T> {
    Err(Error::CustomError(
        StatusCode::FORBIDDEN,
        ErrorDetail::new("forbidden", why),
    ))
}

impl Caller {
    fn from_claims(claims: &Claims) -> Option<Self> {
        let values = |name: &str| claims.attrs.get(name).cloned().unwrap_or_default();
        let tenants = values("tenant");
        let [tenant] = tenants.as_slice() else {
            return None;
        };
        if !axa::paseto::is_tenant_id(tenant) {
            return None;
        }
        Some(Self {
            tenant: tenant.clone(),
            sub: claims.sub.clone(),
            departments: values("dept").into_iter().collect(),
            admin: values("access").iter().any(|v| v == "admin"),
            service: values("svc").iter().any(|v| v == "true"),
        })
    }

    /// Refuses anyone but an administrator, and an administrator outside the allow-list.
    ///
    /// # Errors
    ///
    /// `403`.
    pub fn require_admin(&self) -> axa::Result<()> {
        if !self.admin {
            return forbidden("administrators only");
        }
        if OUTSIDE_ALLOWLIST.try_with(|outside| *outside) == Ok(true) {
            tracing::warn!(subject = %self.sub, "ip_allowlist_refused");
            return forbidden("ip not allowed");
        }
        Ok(())
    }

    /// Whether the caller works in `department`.
    #[must_use]
    pub fn works_in(&self, department: &str) -> bool {
        self.departments.contains(department)
    }

    /// The departments as a JSON array, for binding into a query.
    #[must_use]
    pub fn departments_json(&self) -> String {
        serde_json::Value::from(self.departments.iter().cloned().collect::<Vec<_>>()).to_string()
    }
}

impl FromRequestParts<AppContext> for Caller {
    type Rejection = axum::response::Response;

    async fn from_request_parts(
        parts: &mut Parts,
        ctx: &AppContext,
    ) -> Result<Self, Self::Rejection> {
        let claims = parts.extensions.get::<Claims>().cloned().ok_or_else(|| {
            Rejection(StatusCode::UNAUTHORIZED, "invalid token".into()).into_response()
        })?;
        let refuse = |why: &str| {
            Error::CustomError(StatusCode::FORBIDDEN, ErrorDetail::new("forbidden", why))
                .into_response()
        };
        let caller =
            Self::from_claims(&claims).ok_or_else(|| refuse("the token names no single tenant"))?;
        // Deprovisioned through SCIM: the token may outlive the account.
        let mut tx = crate::db::begin(&ctx.db, &caller.tenant)
            .await
            .map_err(IntoResponse::into_response)?;
        let provider = parts.extensions.get::<ProviderToken>();
        let (all_active, provisioning): (Option<bool>, bool) = sqlx::query_as(
            "SELECT bool_and(active), EXISTS(SELECT 1 FROM users) FROM users \
             WHERE user_name = $1 OR external_id = $1 OR external_id = NULLIF($3, '') \
                OR lower(user_name) = lower(NULLIF($2, ''))",
        )
        .bind(&caller.sub)
        .bind(&claims.email)
        .bind(provider.and_then(|token| token.user_id.as_deref()))
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| Error::from(e).into_response())?;
        match all_active {
            Some(false) => return Err(refuse("this account is deactivated")),
            None if provisioning && provider.is_some() && !caller.service => {
                warn_unprovisioned(&caller.tenant, &caller.sub);
            }
            _ => {}
        }
        let limits = parts
            .extensions
            .get::<crate::limits::Limits>()
            .ok_or_else(|| Error::string("missing request limits").into_response())?;
        let refused = limits
            .admit(&mut tx, &caller, &parts.method)
            .await
            .map_err(IntoResponse::into_response)?;
        tx.commit()
            .await
            .map_err(|e| Error::from(e).into_response())?;
        if let Some(response) = refused {
            return Err(response);
        }
        Ok(caller)
    }
}
