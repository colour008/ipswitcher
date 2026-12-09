//! 采集本机 IPv4 和 IPv6 的 TCP 已建立连接及 UDP 端点数。

use serde::Serialize;
#[cfg(windows)]
use std::sync::Mutex;

#[derive(Default, Serialize)]
pub struct SocketCounts {
    tcp_established: Option<u64>,
    udp_endpoints: Option<u64>,
    sampled_at_ms: Option<u64>,
}

#[cfg(windows)]
mod win {
    use super::SocketCounts;
    use std::ffi::c_void;
    use std::mem::{offset_of, size_of};
    use std::time::{SystemTime, UNIX_EPOCH};
    use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR};
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, GetExtendedUdpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCP6TABLE_OWNER_PID,
        MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID, MIB_TCP_STATE_ESTAB,
        TCP_TABLE_OWNER_PID_CONNECTIONS, UDP_TABLE_OWNER_PID,
    };
    use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};

    // 四张表顺序读取，共用一块按 DWORD 对齐的缓冲区。
    fn socket_table(
        buffer: &mut Vec<u32>,
        query: impl Fn(*mut c_void, &mut u32) -> u32,
    ) -> Option<&[u32]> {
        let word_size = size_of::<u32>();
        for _ in 0..3 {
            let capacity_bytes = buffer.len() * word_size;
            let mut bytes = u32::try_from(capacity_bytes).ok()?;
            let ptr = if buffer.is_empty() {
                std::ptr::null_mut()
            } else {
                buffer.as_mut_ptr().cast()
            };
            match query(ptr, &mut bytes) {
                NO_ERROR => return buffer.get(..bytes as usize / word_size),
                ERROR_INSUFFICIENT_BUFFER if bytes as usize > capacity_bytes => {
                    let words = (bytes as usize).div_ceil(word_size);
                    buffer.try_reserve_exact(words - buffer.len()).ok()?;
                    buffer.resize(words, 0);
                }
                _ => return None,
            }
        }
        None
    }

    fn tcp_established(buffer: &mut Vec<u32>, family: u32) -> Option<u64> {
        let table = socket_table(buffer, |ptr, bytes| {
            // SAFETY: socket_table 提供系统 API 所需的对齐缓冲区、字节长度或空指针。
            unsafe { GetExtendedTcpTable(ptr, bytes, 0, family, TCP_TABLE_OWNER_PID_CONNECTIONS, 0) }
        })?;
        let (rows_offset, row_size, state_offset) = if family == u32::from(AF_INET) {
            (
                offset_of!(MIB_TCPTABLE_OWNER_PID, table),
                size_of::<MIB_TCPROW_OWNER_PID>(),
                offset_of!(MIB_TCPROW_OWNER_PID, dwState),
            )
        } else {
            (
                offset_of!(MIB_TCP6TABLE_OWNER_PID, table),
                size_of::<MIB_TCP6ROW_OWNER_PID>(),
                offset_of!(MIB_TCP6ROW_OWNER_PID, dwState),
            )
        };
        let word_size = size_of::<u32>();
        let rows = *table.first()? as usize;
        let row_words = row_size / word_size;
        let start = rows_offset / word_size;
        let end = start.checked_add(rows.checked_mul(row_words)?)?;
        let state_word = state_offset / word_size;
        let count = table.get(start..end)?
            .chunks_exact(row_words)
            .filter(|row| row[state_word] == MIB_TCP_STATE_ESTAB as u32)
            .count();
        Some(count as u64)
    }

    fn udp_endpoints(buffer: &mut Vec<u32>, family: u32) -> Option<u64> {
        let table = socket_table(buffer, |ptr, bytes| {
            // SAFETY: socket_table 提供系统 API 所需的对齐缓冲区、字节长度或空指针。
            unsafe { GetExtendedUdpTable(ptr, bytes, 0, family, UDP_TABLE_OWNER_PID, 0) }
        })?;
        // IPv4 和 IPv6 表的首个 DWORD 都是本地端点数。
        table.first().copied().map(u64::from)
    }

    pub(super) fn sample_sockets(buffer: &mut Vec<u32>) -> SocketCounts {
        let tcp_v4 = tcp_established(buffer, AF_INET.into());
        let tcp_v6 = tcp_established(buffer, AF_INET6.into());
        let udp_v4 = udp_endpoints(buffer, AF_INET.into());
        let udp_v6 = udp_endpoints(buffer, AF_INET6.into());
        SocketCounts {
            tcp_established: tcp_v4.zip(tcp_v6).map(|(v4, v6)| v4 + v6),
            udp_endpoints: udp_v4.zip(udp_v6).map(|(v4, v6)| v4 + v6),
            sampled_at_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .ok()
                .and_then(|elapsed| u64::try_from(elapsed.as_millis()).ok()),
        }
    }
}

#[tauri::command]
pub async fn get_socket_counts() -> SocketCounts {
    #[cfg(windows)]
    {
        static BUFFER: Mutex<Vec<u32>> = Mutex::new(Vec::new());
        BUFFER.lock()
            .map(|mut buffer| win::sample_sockets(&mut buffer))
            .unwrap_or_default()
    }
    #[cfg(not(windows))]
    SocketCounts::default()
}
