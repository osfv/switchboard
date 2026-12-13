use std::io;
use std::mem::{offset_of, size_of};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCP6TABLE_OWNER_PID, MIB_TCPROW_OWNER_PID,
    MIB_TCPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Endpoint {
    pub address: IpAddr,
    pub port: u16,
    pub pid: u32,
}

impl Endpoint {
    /// A browser shortcut, not a protocol or health check. Wildcard binds are
    /// reachable on loopback. Keep the actual bind address for the Ports view.
    pub fn url(&self) -> String {
        let address = match self.address {
            IpAddr::V4(ip) if ip.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(ip) if ip.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
            ip => ip,
        };
        format!("http://{}", SocketAddr::new(address, self.port))
    }
}

/// Preflight and destructive actions require a complete IPv4 and IPv6 snapshot.
pub fn listeners() -> Result<Vec<Endpoint>, String> {
    let (endpoints, warnings) = snapshot()?;
    if warnings.is_empty() {
        Ok(endpoints)
    } else {
        Err(warnings.join(" "))
    }
}

/// Preserve the other address family's listeners if a query fails in the UI.
pub(super) fn snapshot() -> Result<(Vec<Endpoint>, Vec<String>), String> {
    let mut endpoints = Vec::new();
    let mut warnings = Vec::new();
    for (family, label) in [(AF_INET, "IPv4"), (AF_INET6, "IPv6")] {
        match table(family) {
            Ok(rows) => endpoints.extend(rows),
            Err(error) => warnings.push(format!("Could not list {label} TCP listeners. {error}")),
        }
    }
    if warnings.len() == 2 {
        return Err(warnings.join(" "));
    }
    endpoints.sort_unstable_by_key(|e| (e.port, e.address, e.pid));
    endpoints.dedup();
    Ok((endpoints, warnings))
}

fn table(family: u16) -> io::Result<Vec<Endpoint>> {
    // A few KiB suffice on a typical machine. Retry if the table grows during
    // the query. Both Windows table types use DWORD alignment.
    let mut buffer = vec![0u32; 1024];
    for _ in 0..5 {
        let mut bytes = size_of_val(buffer.as_slice()) as u32;
        // SAFETY: the aligned writable buffer holds the advertised byte count.
        // The API is synchronous and retains no references to it.
        let status = unsafe {
            GetExtendedTcpTable(
                buffer.as_mut_ptr().cast(),
                &mut bytes,
                0,
                family.into(),
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        };
        match status {
            NO_ERROR => return decode(family, &buffer),
            ERROR_INSUFFICIENT_BUFFER if bytes <= 64 * 1024 * 1024 => {
                buffer.resize((bytes as usize).div_ceil(size_of::<u32>()), 0);
            }
            _ => return Err(io::Error::from_raw_os_error(status as i32)),
        }
    }
    Err(io::Error::other(
        "The listener table kept changing. Retry the scan.",
    ))
}

fn decode(family: u16, buffer: &[u32]) -> io::Result<Vec<Endpoint>> {
    let truncated = || io::Error::other("Windows returned an incomplete listener table.");
    let count = *buffer.first().ok_or_else(truncated)? as usize;
    if family == AF_INET {
        let offset = offset_of!(MIB_TCPTABLE_OWNER_PID, table) / size_of::<u32>();
        let data = buffer.get(offset..).ok_or_else(truncated)?;
        // SAFETY: the repr(C) row is composed entirely of DWORDs. Any bit
        // pattern is valid and Windows' header offset includes alignment padding.
        let (_, rows, _) = unsafe { data.align_to::<MIB_TCPROW_OWNER_PID>() };
        Ok(rows
            .get(..count)
            .ok_or_else(truncated)?
            .iter()
            .map(|row| Endpoint {
                address: row.dwLocalAddr.to_ne_bytes().into(),
                port: u16::from_be(row.dwLocalPort as u16),
                pid: row.dwOwningPid,
            })
            .collect())
    } else {
        let offset = offset_of!(MIB_TCP6TABLE_OWNER_PID, table) / size_of::<u32>();
        let data = buffer.get(offset..).ok_or_else(truncated)?;
        // SAFETY: as above. IPv6 rows add byte arrays, also valid for any bytes.
        let (_, rows, _) = unsafe { data.align_to::<MIB_TCP6ROW_OWNER_PID>() };
        Ok(rows
            .get(..count)
            .ok_or_else(truncated)?
            .iter()
            .map(|row| Endpoint {
                address: row.ucLocalAddr.into(),
                port: u16::from_be(row.dwLocalPort as u16),
                pid: row.dwOwningPid,
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    #[test]
    fn wildcard_urls_use_the_matching_loopback_family() {
        for (ip, url) in [
            ("0.0.0.0", "http://127.0.0.1:8000"),
            ("::", "http://[::1]:8000"),
            ("192.0.2.1", "http://192.0.2.1:8000"),
            ("2001:db8::1", "http://[2001:db8::1]:8000"),
        ] {
            let endpoint = Endpoint {
                address: ip.parse().unwrap(),
                port: 8000,
                pid: 1,
            };
            assert_eq!(endpoint.url(), url);
        }
    }

    #[test]
    fn truncated_tables_never_read_past_the_buffer() {
        for family in [AF_INET, AF_INET6] {
            assert!(decode(family, &[]).is_err());
            assert!(decode(family, &[u32::MAX, 1, 2, 3]).is_err());
            assert!(decode(family, &[0]).unwrap().is_empty());
        }
    }

    #[test]
    fn native_table_finds_our_listeners_on_both_loopback_addresses() {
        let v4 = TcpListener::bind("127.0.0.1:0").unwrap();
        let v6 = TcpListener::bind("[::1]:0").unwrap();
        let live = listeners().unwrap();
        for socket in [&v4, &v6] {
            let address = socket.local_addr().unwrap();
            assert!(live.iter().any(|e| {
                e.pid == std::process::id() && e.address == address.ip() && e.port == address.port()
            }));
        }
    }
}
