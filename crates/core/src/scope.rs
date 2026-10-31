use serde::{Deserialize, Serialize};
use std::net::{Ipv4Addr, SocketAddrV4};
use thiserror::Error;

#[derive(Debug, Error)]
#[error("Choose a numeric IPv4 address on the selected directly connected private LAN subnet.")]
pub struct ScopeError;
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanScope {
    pub name: String,
    pub address: Ipv4Addr,
    pub netmask: Ipv4Addr,
}
impl LanScope {
    pub fn new(name: String, address: Ipv4Addr, netmask: Ipv4Addr) -> Result<Self, ScopeError> {
        let mask = u32::from(netmask);
        let prefix = mask.leading_ones();
        if (!address.is_private() && !address.is_link_local())
            || prefix == 0
            || prefix > 30
            || mask != u32::MAX << (32 - prefix)
        {
            return Err(ScopeError);
        }
        let result = Self {
            name,
            address,
            netmask,
        };
        if !result.contains(address) {
            return Err(ScopeError);
        }
        Ok(result)
    }
    pub fn contains(&self, peer: Ipv4Addr) -> bool {
        let mask = u32::from(self.netmask);
        let net = u32::from(self.address) & mask;
        let ip = u32::from(peer);
        ip & mask == net
            && ip != net
            && ip != net | !mask
            && !peer.is_loopback()
            && !peer.is_multicast()
            && (peer.is_private() || peer.is_link_local())
    }
    pub fn parse_endpoint(&self, text: &str) -> Result<SocketAddrV4, ScopeError> {
        let a: SocketAddrV4 = text.trim().parse().map_err(|_| ScopeError)?;
        if a.port() == 0 || !self.contains(*a.ip()) {
            return Err(ScopeError);
        }
        Ok(a)
    }
    pub fn subnet(&self) -> String {
        format!(
            "{}/{}",
            Ipv4Addr::from(u32::from(self.address) & u32::from(self.netmask)),
            u32::from(self.netmask).leading_ones()
        )
    }
}
impl std::fmt::Display for LanScope {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} · {} · {}", self.name, self.address, self.subnet())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn numeric_lan_only_no_manual_bypass() {
        let s = LanScope::new(
            "eth0".into(),
            "192.168.2.10".parse().unwrap(),
            "255.255.255.0".parse().unwrap(),
        )
        .unwrap();
        for p in ["192.168.2.11:47100", "192.168.2.10:47100"] {
            assert!(s.parse_endpoint(p).is_ok());
        }
        for p in [
            "192.168.3.11:47100",
            "8.8.8.8:80",
            "localhost:47100",
            "[::1]:47100",
            "192.168.2.255:1",
            "192.168.2.0:1",
            "192.168.2.2:0",
        ] {
            assert!(s.parse_endpoint(p).is_err(), "{p}");
        }
        assert!(
            LanScope::new(
                "x".into(),
                "192.168.0.1".parse().unwrap(),
                "255.0.255.0".parse().unwrap()
            )
            .is_err()
        );
    }
}
