//! Optional CIDR IP allow-list for `/scim`, sensitive machine endpoints and every route that
//! needs an administrator.
//!
//! The address judged is the one `axa` resolved (`axa::client`): the connecting peer, or, only
//! when that peer is listed in `TRUSTED_PROXIES`, the address it vouches for in
//! `X-Forwarded-For`. A header from anyone else counts for nothing.
//!
//! Disabled unless `ESM_ADMIN_IP_ALLOWLIST` (comma-separated IPv4/IPv6 CIDRs or single IPs)
//! is configured; invalid entries fail closed at startup.

use std::net::{IpAddr, Ipv4Addr};

use axa::{Error, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Cidr {
    V4 { network: u32, mask: u32 },
    V6 { network: u128, mask: u128 },
}

impl Cidr {
    fn parse(token: &str) -> std::result::Result<Self, String> {
        let token = token.trim();
        if token.is_empty() {
            return Err("empty CIDR entry".into());
        }
        let (addr_str, prefix_opt) = match token.split_once('/') {
            Some((a, p)) => (a.trim(), Some(p.trim())),
            None => (token, None),
        };
        let ip: IpAddr = addr_str
            .parse()
            .map_err(|_| format!("invalid IP address '{addr_str}'"))?;
        match ip {
            IpAddr::V4(v4) => {
                let prefix = match prefix_opt {
                    Some(p) => p
                        .parse::<u32>()
                        .map_err(|_| format!("invalid IPv4 prefix '{p}'"))?,
                    None => 32,
                };
                if prefix > 32 {
                    return Err(format!("IPv4 prefix /{prefix} exceeds 32"));
                }
                let mask = if prefix == 0 {
                    0
                } else {
                    u32::MAX << (32 - prefix)
                };
                Ok(Self::V4 {
                    network: u32::from(v4) & mask,
                    mask,
                })
            }
            IpAddr::V6(v6) => {
                let prefix = match prefix_opt {
                    Some(p) => p
                        .parse::<u32>()
                        .map_err(|_| format!("invalid IPv6 prefix '{p}'"))?,
                    None => 128,
                };
                if prefix > 128 {
                    return Err(format!("IPv6 prefix /{prefix} exceeds 128"));
                }
                let mask = if prefix == 0 {
                    0
                } else {
                    u128::MAX << (128 - prefix)
                };
                Ok(Self::V6 {
                    network: u128::from(v6) & mask,
                    mask,
                })
            }
        }
    }

    fn contains(&self, ip: IpAddr) -> bool {
        match (self, ip) {
            (Self::V4 { network, mask }, IpAddr::V4(v4)) => (u32::from(v4) & *mask) == *network,
            (Self::V6 { network, mask }, IpAddr::V6(v6)) => (u128::from(v6) & *mask) == *network,
            (Self::V4 { .. }, IpAddr::V6(v6)) => v6
                .to_ipv4_mapped()
                .is_some_and(|v4| self.contains(IpAddr::V4(v4))),
            (Self::V6 { .. }, IpAddr::V4(v4)) => {
                self.contains(IpAddr::V6(Ipv4Addr::to_ipv6_mapped(&v4)))
            }
        }
    }
}

/// Parsed CIDR allow-list protecting SCIM, sensitive machine endpoints and administrator routes.
#[derive(Debug, Clone)]
pub struct AllowList {
    entries: Vec<Cidr>,
}

impl AllowList {
    /// Parses a comma-separated list of IPv4/IPv6 addresses or CIDR blocks.
    ///
    /// # Errors
    ///
    /// Returns an error if empty or if any entry is malformed.
    pub fn parse(raw: &str) -> std::result::Result<Self, String> {
        let mut entries = Vec::new();
        for part in raw.split(',') {
            let trimmed = part.trim();
            if trimmed.is_empty() {
                continue;
            }
            entries.push(Cidr::parse(trimmed)?);
        }
        if entries.is_empty() {
            return Err("ESM_ADMIN_IP_ALLOWLIST must contain at least one IP or CIDR".into());
        }
        Ok(Self { entries })
    }

    /// Reads `ESM_ADMIN_IP_ALLOWLIST` from the environment; returns `Ok(None)` when unset.
    ///
    /// # Errors
    ///
    /// Returns an error when set to an invalid CIDR specification.
    pub fn from_env() -> Result<Option<Self>> {
        let Ok(raw) = std::env::var("ESM_ADMIN_IP_ALLOWLIST") else {
            return Ok(None);
        };
        if raw.trim().is_empty() {
            return Ok(None);
        }
        Self::parse(&raw).map(Some).map_err(|e| Error::string(&e))
    }

    /// Whether `path` is covered whoever calls it. Routes that need an administrator are covered
    /// as well, by `Caller::require_admin`.
    #[must_use]
    pub fn protects(path: &str) -> bool {
        path == "/scim"
            || path.starts_with("/scim/")
            || path == "/api/audit"
            || path.starts_with("/api/audit/")
            || path.starts_with("/api/compliance/")
            || path == "/api/federation/peers"
            || path.starts_with("/api/federation/peers/")
            || path == "/api/connectors"
            || path.starts_with("/api/connectors/")
            || path == "/api/webhooks"
            || path.starts_with("/api/webhooks/")
            || path == "/api/assets/sync"
            || path.starts_with("/api/channels/email")
    }

    /// Returns `true` when `ip` matches any configured CIDR entry.
    #[must_use]
    pub fn allows(&self, ip: IpAddr) -> bool {
        self.entries.iter().any(|c| c.contains(ip))
    }

    /// Whether the resolved client address is listed. An unknown address is not.
    #[must_use]
    pub fn admits(&self, client: Option<IpAddr>) -> bool {
        client.is_some_and(|ip| self.allows(ip))
    }

    /// Whether a request to `path` from `client` is permitted.
    #[must_use]
    pub fn check(&self, path: &str, client: Option<IpAddr>) -> bool {
        !Self::protects(path) || self.admits(client)
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv6Addr;

    use super::*;

    #[test]
    fn parses_ipv4_ipv6_and_rejects_malformed_entries() {
        let list = AllowList::parse("10.0.0.0/8, 192.168.1.42, 2001:db8::/32, ::1/128").unwrap();
        assert!(list.allows(IpAddr::V4(Ipv4Addr::new(10, 20, 30, 40))));
        assert!(list.allows(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 42))));
        assert!(!list.allows(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 43))));
        assert!(list.allows(IpAddr::V6("2001:db8:abcd::1".parse::<Ipv6Addr>().unwrap())));
        assert!(!list.allows(IpAddr::V6("2001:db9::1".parse::<Ipv6Addr>().unwrap())));
        assert!(list.allows(IpAddr::V6(Ipv6Addr::LOCALHOST)));

        assert!(AllowList::parse("").is_err());
        assert!(AllowList::parse("10.0.0.0/33").is_err());
        assert!(AllowList::parse("not-an-ip").is_err());
        assert!(AllowList::parse("::1/129").is_err());
    }

    #[test]
    fn protects_only_scim_and_sensitive_admin_machine_paths() {
        let list = AllowList::parse("10.10.0.0/16").unwrap();
        let allowed = Some(IpAddr::V4(Ipv4Addr::new(10, 10, 4, 5)));
        let blocked = Some(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 9)));

        assert!(list.check("/scim/v2/Users", allowed));
        assert!(!list.check("/scim/v2/Users", blocked));
        assert!(!list.check("/api/audit", None));
        assert!(!list.check("/api/assets/sync", blocked));
        assert!(!list.check("/api/connectors", blocked));
        assert!(list.check("/api/me", blocked));
        assert!(list.check("/api/cases", blocked));
    }
}
