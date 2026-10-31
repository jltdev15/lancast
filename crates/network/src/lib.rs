pub mod client;
pub mod discovery;
pub mod identity;
pub mod rtc;
pub mod server;
#[cfg(target_os = "windows")]
mod windows;
pub mod wire;
use anyhow::Result;
use lancast_core::scope::LanScope;

pub fn adapters() -> Result<Vec<LanScope>> {
    let mut result = Vec::new();
    for i in if_addrs::get_if_addrs()? {
        if i.is_loopback() || !i.is_oper_up() {
            continue;
        }
        let name = i.name.clone();
        let lower = name.to_lowercase();
        if [
            "tun",
            "tap",
            "wg",
            "docker",
            "veth",
            "virbr",
            "br-",
            "tailscale",
            "zerotier",
            "vpn",
            "vmnet",
            "vbox",
            "vethernet",
            "hamachi",
        ]
        .iter()
        .any(|s| lower.contains(s))
        {
            continue;
        }
        #[cfg(target_os = "linux")]
        if !std::path::Path::new("/sys/class/net")
            .join(&name)
            .join("device")
            .exists()
        {
            continue;
        }
        #[cfg(target_os = "windows")]
        if !windows::physical(i.index) {
            continue;
        }
        if let if_addrs::IfAddr::V4(v4) = i.addr
            && let Ok(s) = LanScope::new(name, v4.ip, v4.netmask)
        {
            result.push(s);
        }
    }
    result.sort_by(|a, b| a.name.cmp(&b.name));
    result.dedup();
    Ok(result)
}
pub fn still_present(scope: &LanScope) -> bool {
    adapters().is_ok_and(|a| a.contains(scope))
}

pub fn bind_interface(socket: &tokio::net::TcpSocket, scope: &LanScope) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        use anyhow::Context;
        socket2::SockRef::from(socket).bind_device(Some(scope.name.as_bytes())).context("Cannot constrain this socket to the selected interface. Hosting/joining is stopped; no alternate interface will be used.")?;
    }
    #[cfg(target_os = "windows")]
    {
        windows::bind(socket, scope)?;
    }
    Ok(())
}
