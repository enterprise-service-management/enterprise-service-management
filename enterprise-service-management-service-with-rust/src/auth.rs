//! Who is calling: a verified token, its tenant and departments (spec §7).

use std::{collections::BTreeSet, sync::Arc};

use authentication_verifier::{Claims, Policy, ReloadablePolicy, ReloadableVerifier, Verifier};
use axa::{
    AppContext, Error,
    error::ErrorDetail,
    paseto::{Guard, GuardConfig, Rejection, bearer_token, derive_action},
};
use axum::{
    extract::{FromRequestParts, Request, State},
    http::{HeaderMap, StatusCode, request::Parts},
    middleware::Next,
    response::{IntoResponse, Response},
};

use crate::{
    ip_allowlist::AllowList,
    oidc::{self, OidcVerifier},
};

/// The audience the shared authentication service puts in every token.
pub const DEFAULT_AUDIENCE: &str = "main-x-service";
const DEFAULT_ISSUER: &str = "authentication-service";

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.trim().is_empty())
}

/// Where the authentication service's published keys are fetched from, to follow rotation.
#[derive(Debug, Clone)]
struct KeySource {
    url: String,
    issuer: String,
    audience: String,
}

/// Who may sign a token this service accepts: the shared authentication service (PASETO), a
/// deployment's own `OpenID` Connect provider, or both. There is no switch to turn checking off.
pub struct Auth {
    paseto: Arc<ReloadableVerifier>,
    keys: Option<KeySource>,
    oidc: Option<Arc<OidcVerifier>>,
    allowlist: Option<Arc<AllowList>>,
}

impl std::fmt::Debug for Auth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Auth")
            .field("keys", &self.keys)
            .field("oidc", &self.oidc)
            .field("allowlist", &self.allowlist)
            .finish_non_exhaustive()
    }
}

impl From<Verifier> for Auth {
    fn from(verifier: Verifier) -> Self {
        Self {
            paseto: Arc::new(ReloadableVerifier::new(verifier)),
            keys: None,
            oidc: None,
            allowlist: None,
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

    /// Restricts SCIM and sensitive admin/machine endpoints to the given CIDR allow-list.
    #[must_use]
    pub fn with_ip_allowlist(mut self, allowlist: AllowList) -> Self {
        self.allowlist = Some(Arc::new(allowlist));
        self
    }

    /// What the environment names: `ESM_PASETO_KEYS` or `ESM_PASETO_KEYS_URL` (with
    /// `ESM_TOKEN_ISSUER` and `ESM_TOKEN_AUDIENCE`), and `ESM_OIDC_*`.
    ///
    /// # Errors
    ///
    /// With neither way of signing in configured, or either one invalid: the service does not
    /// start. A key set that cannot be fetched is invalid unless `ESM_PASETO_KEYS` is also set.
    pub async fn from_env() -> axa::Result<Self> {
        let oidc = oidc::settings_from_lookup(env).map_err(|e| Error::string(&e))?;
        let issuer = env("ESM_TOKEN_ISSUER").unwrap_or_else(|| DEFAULT_ISSUER.into());
        let audience = env("ESM_TOKEN_AUDIENCE").unwrap_or_else(|| DEFAULT_AUDIENCE.into());
        let inline = env("ESM_PASETO_KEYS");
        let url = env("ESM_PASETO_KEYS_URL");
        if inline.is_none() && url.is_none() && oidc.is_none() {
            return Err(Error::string(
                "set ESM_PASETO_KEYS or ESM_PASETO_KEYS_URL, or ESM_OIDC_ISSUER",
            ));
        }
        let parse = |text: &str| -> axa::Result<Verifier> {
            let keys = serde_json::from_str(text)?;
            Verifier::from_paseto_keys_value(&keys, &issuer, &audience).map_err(Error::wrap)
        };
        let fallback = inline.as_deref().map(parse).transpose()?;
        let verifier = match (&url, fallback) {
            (Some(url), fallback) => {
                match Verifier::from_paseto_keys_url(url, &issuer, &audience).await {
                    Ok(fetched) => fetched,
                    Err(error) => {
                        tracing::warn!(%error, "the published key set could not be fetched");
                        fallback.ok_or_else(|| Error::wrap(error))?
                    }
                }
            }
            (None, Some(verifier)) => verifier,
            // OpenID Connect only: an empty key set refuses every PASETO token.
            (None, None) => parse(r#"{"keys":[]}"#)?,
        };
        let mut auth = Self::from(verifier);
        auth.keys = url.map(|url| KeySource {
            url,
            issuer,
            audience,
        });
        if let Some(settings) = oidc {
            auth = auth.with_oidc(OidcVerifier::new(settings));
        }
        if let Some(list) = AllowList::from_env()? {
            auth = auth.with_ip_allowlist(list);
        }
        Ok(auth)
    }

    /// Polls the published key set every `ESM_PASETO_KEYS_REFRESH_SECS` (an hour; `0` never).
    pub fn spawn_key_refresh(&self) {
        let Some(source) = self.keys.clone() else {
            return;
        };
        let secs = env("ESM_PASETO_KEYS_REFRESH_SECS")
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(3600);
        if secs == 0 {
            return;
        }
        let holder = self.paseto.clone();
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(std::time::Duration::from_secs(secs));
            ticker.tick().await;
            loop {
                ticker.tick().await;
                match Verifier::from_paseto_keys_url(&source.url, &source.issuer, &source.audience)
                    .await
                {
                    Ok(fetched) => holder.store(fetched),
                    Err(error) => tracing::warn!(%error, "key refresh failed; keeping the keys"),
                }
            }
        });
    }
}

/// The guard over every route.
#[derive(Debug)]
pub struct Gate {
    guard: Guard,
    oidc: Option<Arc<OidcVerifier>>,
    allowlist: Option<Arc<AllowList>>,
}

/// Builds the guard over every route.
#[must_use]
pub fn gate(auth: Auth) -> Arc<Gate> {
    let config = GuardConfig::new("case")
        // Verified by Slack's own request signature instead (routes::channels).
        .public_path("/api/channels/slack/command")
        // Verified by Microsoft Teams outgoing webhook HMAC signature (routes::channels).
        .public_path("/api/channels/teams/command")
        // Verified by per-tenant peer HMAC-SHA256 signature under forced RLS (routes::federation).
        .public_path("/api/federation/inbound");
    Arc::new(Gate {
        guard: Guard::new(
            config,
            auth.paseto,
            Arc::new(ReloadablePolicy::new(Policy::default_policy())),
        ),
        oidc: auth.oidc,
        allowlist: auth.allowlist,
    })
}

impl Gate {
    async fn claims(&self, headers: &HeaderMap) -> Result<Claims, Rejection> {
        if let Some(oidc) = &self.oidc {
            let token = bearer_token(headers)?;
            if oidc::unverified_issuer(token).as_deref() == Some(oidc.issuer()) {
                return oidc.verify(token).await.map_err(|error| {
                    tracing::debug!(%error, "bearer token refused");
                    Rejection(StatusCode::UNAUTHORIZED, "invalid token".into())
                });
            }
        }
        self.guard.claims(headers)
    }
}

/// Verifies the bearer token and applies the policy; handlers find the [`Claims`] on the request.
pub async fn middleware(
    State(gate): State<Arc<Gate>>,
    mut request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path();
    if let Some(allowlist) = &gate.allowlist {
        let peer = request
            .extensions()
            .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
            .map(|c| c.0);
        if !allowlist.check(path, request.headers(), peer) {
            tracing::warn!(%path, "ip_allowlist_refused");
            return Rejection(StatusCode::FORBIDDEN, "ip not allowed".into()).into_response();
        }
    }
    if gate.guard.config().is_public(path) {
        return next.run(request).await;
    }
    let action = derive_action(request.method(), path, gate.guard.config());
    let claims = match gate.claims(request.headers()).await {
        Ok(claims) => claims,
        Err(rejection) => return rejection.into_response(),
    };
    let decision = gate.guard.decide(&claims, action);
    if !decision.allowed || !decision.obligations.is_empty() {
        tracing::warn!(subject = %claims.sub, reason = %decision.reason, "auth_refused");
        return Rejection(StatusCode::FORBIDDEN, "forbidden".into()).into_response();
    }
    request.extensions_mut().insert(claims);
    next.run(request).await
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

    /// Refuses anyone but an administrator.
    ///
    /// # Errors
    ///
    /// `403`.
    pub fn require_admin(&self) -> axa::Result<()> {
        if self.admin {
            Ok(())
        } else {
            forbidden("administrators only")
        }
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
        let inactive: Option<bool> = sqlx::query_scalar(
            "SELECT true FROM users WHERE NOT active AND (user_name = $1 OR external_id = $1
                 OR lower(user_name) = lower(NULLIF($2, ''))) LIMIT 1",
        )
        .bind(&caller.sub)
        .bind(&claims.email)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| Error::from(e).into_response())?;
        if inactive.is_some() {
            return Err(refuse("this account is deactivated"));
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
