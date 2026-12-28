//! Who is calling: a verified PASETO token, its tenant and departments (spec §7.2).

use std::{collections::BTreeSet, sync::Arc};

use authentication_verifier::{Claims, Policy, ReloadablePolicy, ReloadableVerifier, Verifier};
use axa::{
    AppContext, Error,
    error::ErrorDetail,
    paseto::{AuthUser, Guard, GuardConfig},
};
use axum::{
    extract::FromRequestParts,
    http::{StatusCode, request::Parts},
};

/// The audience a token must name.
pub const AUDIENCE: &str = "enterprise-service-management";

/// The guard over every route. There is no switch to turn it off.
#[must_use]
pub fn guard(verifier: Verifier) -> Arc<Guard> {
    let config = GuardConfig::new("case")
        // Verified by Slack's own request signature instead (routes::channels).
        .public_path("/api/channels/slack/command");
    Arc::new(Guard::new(
        config,
        Arc::new(ReloadableVerifier::new(verifier)),
        Arc::new(ReloadablePolicy::new(Policy::default_policy())),
    ))
}

/// The verifier the environment names: `ESM_PASETO_KEYS` (the key set itself) or
/// `ESM_PASETO_KEYS_URL`, with `ESM_TOKEN_ISSUER`.
///
/// # Errors
///
/// With neither, or a key set that cannot be read: the service does not start.
pub async fn verifier_from_env() -> axa::Result<Verifier> {
    let get = |name: &str| std::env::var(name).ok().filter(|v| !v.trim().is_empty());
    let issuer = get("ESM_TOKEN_ISSUER").unwrap_or_else(|| "authentication-service".into());
    if let Some(keys) = get("ESM_PASETO_KEYS") {
        let keys = serde_json::from_str(&keys)?;
        Verifier::from_paseto_keys_value(&keys, &issuer, AUDIENCE).map_err(Error::wrap)
    } else if let Some(url) = get("ESM_PASETO_KEYS_URL") {
        Verifier::from_paseto_keys_url(&url, &issuer, AUDIENCE)
            .await
            .map_err(Error::wrap)
    } else {
        Err(Error::string("set ESM_PASETO_KEYS or ESM_PASETO_KEYS_URL"))
    }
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
        use axum::response::IntoResponse;
        let AuthUser(claims) = AuthUser::from_request_parts(parts, ctx)
            .await
            .map_err(IntoResponse::into_response)?;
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
            "SELECT true FROM users WHERE NOT active AND (user_name = $1 OR external_id = $1) LIMIT 1",
        )
        .bind(&caller.sub)
        .fetch_optional(&mut *tx)
        .await
        .map_err(|e| Error::from(e).into_response())?;
        if inactive.is_some() {
            return Err(refuse("this account is deactivated"));
        }
        Ok(caller)
    }
}
