//! Windows FFI is isolated here. These paths require a native Windows build/test.
use anyhow::{Context, Result, bail};
use std::os::windows::io::AsRawSocket;
use windows_sys::Win32::{
    NetworkManagement::IpHelper::{
        GetIfEntry2, GetIpInterfaceEntry, MIB_IF_ROW2, MIB_IPINTERFACE_ROW,
    },
    Networking::WinSock::{
        AF_INET, IP_UNICAST_IF, IPPROTO_IP, SOCKET_ERROR, WSAGetLastError, setsockopt,
    },
};

pub fn physical(index: Option<u32>) -> bool {
    let Some(index) = index else {
        return false;
    };
    // SAFETY: a zeroed C output structure has no references; the index selects it.
    let mut row: MIB_IF_ROW2 = unsafe { std::mem::zeroed() };
    row.InterfaceIndex = index;
    // SAFETY: row is a valid, live, correctly sized writable C structure.
    let result = unsafe { GetIfEntry2(&mut row) };
    result == 0
        && matches!(row.Type, 6 | 71)
        && (row.InterfaceAndOperStatusFlags._bitfield & 1) != 0
}
pub fn bind(socket: &tokio::net::TcpSocket, scope: &lancast_core::scope::LanScope) -> Result<()> {
    bind_socket(socket, scope)
}
pub fn bind_socket<T: AsRawSocket>(
    socket: &T,
    scope: &lancast_core::scope::LanScope,
) -> Result<()> {
    let index = if_addrs::get_if_addrs()?
        .into_iter()
        .find(|i| i.name == scope.name && i.ip() == std::net::IpAddr::V4(scope.address))
        .and_then(|i| i.index)
        .context("The selected interface index is unavailable.")?;
    // Strong-host mode plus an address-bound TCP listener restricts incoming
    // traffic. Weak-host mode would allow alternate-interface reception.
    let mut row: MIB_IPINTERFACE_ROW = unsafe { std::mem::zeroed() };
    row.Family = AF_INET;
    row.InterfaceIndex = index;
    // SAFETY: output row is valid and initialized with the required selectors.
    if unsafe { GetIpInterfaceEntry(&mut row) } != 0 || row.WeakHostReceive || row.WeakHostSend {
        bail!(
            "The selected adapter must use Windows strong-host send/receive mode. Ask the OS administrator to inspect its network configuration."
        );
    }
    let value = index.to_be();
    // SAFETY: the socket is borrowed, the four-byte index is alive for the call,
    // and Winsock copies it synchronously. The call cannot outlive either value.
    let result = unsafe {
        setsockopt(
            socket.as_raw_socket() as usize,
            IPPROTO_IP,
            IP_UNICAST_IF,
            (&value as *const u32).cast(),
            4,
        )
    };
    if result == SOCKET_ERROR {
        let code = unsafe { WSAGetLastError() };
        bail!("Unable to confine the socket to the selected adapter (Winsock {code}).");
    }
    Ok(())
}
