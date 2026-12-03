use futures_util::{stream, StreamExt};
use serde::{Deserialize, Serialize};
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4};
#[cfg(windows)]
use std::os::windows::io::AsRawSocket;
use std::time::{Duration, Instant};
use tauri::ipc::Channel;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::{TcpSocket, UdpSocket},
    sync::Semaphore,
    time::timeout,
};

const MAX_CONCURRENCY: usize = 8;
const MAX_TARGETS: usize = 128;
const MAX_ROUNDS: u8 = 10;
const COLD_LABEL_LENGTH: usize = 8;
const COLD_LABEL_ALPHABET: &[u8; 36] = b"abcdefghijklmnopqrstuvwxyz0123456789";
const COLD_LABEL_SPACE: u64 = 36_u64.pow(COLD_LABEL_LENGTH as u32);
static PROBE_SLOTS: Semaphore = Semaphore::const_new(MAX_CONCURRENCY);

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DnsTransport {
    Udp,
    Tcp,
}

#[derive(Deserialize)]
pub struct DnsProbeTargetDto {
    id: String,
    ip: String,
    domain: String,
    rounds: Option<u8>,
    timeout_ms: Option<u64>,
    #[serde(default)]
    cold_query: bool,
}

#[derive(Serialize)]
pub struct DnsProbeResultDto {
    id: String,
    ip: String,
    domain: String,
    avg_ms: Option<f64>,
    min_ms: Option<f64>,
    max_ms: Option<f64>,
    success_count: u8,
    total_rounds: u8,
    timeout_count: Option<u8>,
    timeout_ms: u64,
    nxdomain_count: u8,
    status: &'static str,
    error_msg: Option<String>,
}

#[derive(Serialize)]
pub struct IspDnsInfo {
    adapter_name: String,
    dhcp_enabled: Option<bool>,
    dns_list: Vec<String>,
    source: &'static str,
}

fn cold_domain(base_domain: &str, seed: u64, sample: usize) -> String {
    // Each target owns MAX_ROUNDS consecutive labels in this task.
    let mut value = (seed % COLD_LABEL_SPACE + sample as u64) % COLD_LABEL_SPACE;
    let mut label = [b'a'; COLD_LABEL_LENGTH];
    for byte in label.iter_mut().rev() {
        *byte = COLD_LABEL_ALPHABET[(value % 36) as usize];
        value /= 36;
    }
    let mut domain = String::with_capacity(COLD_LABEL_LENGTH + 1 + base_domain.len());
    domain.extend(label.into_iter().map(char::from));
    domain.push('.');
    domain.push_str(base_domain);
    domain
}

fn build_query(domain: &str) -> Result<Vec<u8>, String> {
    let domain = domain.trim().strip_suffix('.').unwrap_or(domain.trim());
    if domain.len() > 253 || !domain.split('.').all(|label| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    }) {
        return Err("请输入有效的 DNS 域名，例如 www.example.com".into());
    }

    // The transaction ID is filled in separately for each round.
    let mut packet = vec![0, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for label in domain.split('.') {
        packet.push(label.len() as u8);
        packet.extend_from_slice(label.as_bytes());
    }
    packet.extend_from_slice(&[0, 0, 1, 0, 1]); // Root label, A, IN
    Ok(packet)
}

#[derive(Debug, PartialEq, Eq)]
enum DnsReply {
    Success,
    NxDomain,
}

fn check_response(response: &[u8], query: &[u8]) -> Option<Result<DnsReply, String>> {
    if response.len() < 12 || response[..2] != query[..2] {
        return None;
    }
    let flags = u16::from_be_bytes([response[2], response[3]]);
    if flags & 0xf800 != 0x8000 {
        return None;
    }
    let code = flags & 0xf;
    // An error reply may omit the question entirely. Accept it only for the
    // active transaction on this connected socket.
    let question_count = u16::from_be_bytes([response[4], response[5]]);
    let matches_question = question_count == 1
        && response.get(12..query.len())
            .is_some_and(|question| question.eq_ignore_ascii_case(&query[12..]));
    if !(matches_question || (code != 0 && question_count == 0)) {
        return None;
    }
    if flags & 0x0200 != 0 {
        return Some(Err("DNS 响应被截断".into()));
    }
    if code == 3 {
        return Some(Ok(DnsReply::NxDomain));
    }
    if code != 0 {
        let reason = match code {
            1 => "FORMERR",
            2 => "SERVFAIL",
            4 => "NOTIMP",
            5 => "REFUSED",
            _ => "解析错误",
        };
        return Some(Err(format!("{reason} · RCODE {code}")));
    }
    Some(Ok(DnsReply::Success))
}

fn parse_server(ip: &str) -> Result<Ipv4Addr, String> {
    ip.trim().parse::<Ipv4Addr>()
        .ok()
        .filter(|ip| (1..224).contains(&ip.octets()[0]))
        .ok_or_else(|| "请输入有效的 IPv4 DNS 地址".into())
}

#[cfg(windows)]
fn use_interface(socket: &impl AsRawSocket, index: u32) -> io::Result<()> {
    use windows_sys::Win32::Networking::WinSock::{setsockopt, WSAGetLastError, IPPROTO_IP, IP_UNICAST_IF};

    let index = index.to_be_bytes();
    // IP_UNICAST_IF expects the IPv4 interface index in network byte order.
    unsafe {
        if setsockopt(socket.as_raw_socket() as usize, IPPROTO_IP, IP_UNICAST_IF, index.as_ptr(), 4) != 0 {
            return Err(io::Error::from_raw_os_error(WSAGetLastError()));
        }
    }
    Ok(())
}

async fn open_socket(ip: Ipv4Addr, index: u32) -> io::Result<UdpSocket> {
    let socket = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    // Localhost resolvers need the loopback route even when a physical NIC is selected.
    #[cfg(windows)]
    if !ip.is_loopback() {
        use_interface(&socket, index)?;
    }
    #[cfg(not(windows))]
    let _ = index;
    socket.set_nonblocking(true)?;
    let socket = UdpSocket::from_std(socket)?;
    socket.connect((ip, 53)).await?;
    Ok(socket)
}

async fn query_udp(socket: &UdpSocket, query: &[u8]) -> Result<(f64, DnsReply), String> {
    let start = Instant::now();
    socket.send(query).await.map_err(|e| format!("发送失败：{e}"))?;
    let mut answer = [0; 4096];
    loop {
        let size = socket.recv(&mut answer).await.map_err(|e| format!("接收失败：{e}"))?;
        let elapsed = start.elapsed();
        if let Some(result) = check_response(&answer[..size], query) {
            return result.map(|reply| (elapsed.as_secs_f64() * 1000.0, reply));
        }
    }
}

async fn exchange_tcp(server: SocketAddrV4, index: u32, query: &[u8]) -> io::Result<Vec<u8>> {
    let socket = TcpSocket::new_v4()?;
    #[cfg(windows)]
    if !server.ip().is_loopback() {
        use_interface(&socket, index)?;
    }
    #[cfg(not(windows))]
    let _ = index;
    let mut stream = socket.connect(server.into()).await?;
    exchange_tcp_message(&mut stream, query).await
}

async fn exchange_tcp_message(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    query: &[u8],
) -> io::Result<Vec<u8>> {
    let mut request = (query.len() as u16).to_be_bytes().to_vec();
    request.extend_from_slice(query);
    stream.write_all(&request).await?;

    let length = stream.read_u16().await? as usize;
    let mut response = vec![0; length];
    stream.read_exact(&mut response).await?;
    Ok(response)
}

async fn query_tcp(server: SocketAddrV4, index: u32, query: &[u8]) -> Result<(f64, DnsReply), String> {
    let start = Instant::now();
    let reply = exchange_tcp(server, index, query).await.map_err(|e| format!("TCP 查询失败：{e}"))?;
    let elapsed = start.elapsed().as_secs_f64() * 1000.0;
    let reply = check_response(&reply, query).ok_or("TCP 响应与查询不匹配")??;
    Ok((elapsed, reply))
}

fn transaction_ids(rounds: u8) -> Result<Vec<[u8; 2]>, String> {
    let mut ids = Vec::with_capacity(rounds.into());
    while ids.len() < usize::from(rounds) {
        let mut id = [0, 0];
        getrandom::fill(&mut id).map_err(|error| format!("无法生成 DNS 事务 ID：{error}"))?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Ok(ids)
}

async fn probe_one(
    target: DnsProbeTargetDto,
    index: u32,
    transport: DnsTransport,
    cold_sample_range: Option<(u64, usize)>,
) -> DnsProbeResultDto {
    let rounds = target.rounds.unwrap_or(3).clamp(1, MAX_ROUNDS);
    let timeout_ms = target.timeout_ms.unwrap_or(1200).clamp(100, 5000);
    let deadline = Duration::from_millis(timeout_ms);
    let mut result = DnsProbeResultDto {
        id: target.id,
        ip: target.ip,
        domain: target.domain,
        avg_ms: None,
        min_ms: None,
        max_ms: None,
        success_count: 0,
        total_rounds: rounds,
        timeout_count: None,
        timeout_ms,
        nxdomain_count: 0,
        status: "error",
        error_msg: None,
    };
    let prepared = async {
        let ip = parse_server(&result.ip)?;
        let base_domain = result.domain.trim();
        let base_domain = base_domain.strip_suffix('.').unwrap_or(base_domain);
        let query = build_query(&result.domain)?;
        if cold_sample_range.is_some() && base_domain.len() + COLD_LABEL_LENGTH + 1 > 253 {
            return Err("域名过长，冷查询的基础域名最多 244 字符".into());
        }
        let ids = transaction_ids(rounds)?;
        let socket = match transport {
            DnsTransport::Udp => Some(open_socket(ip, index).await.map_err(|e| format!("UDP 连接失败：{e}"))?),
            DnsTransport::Tcp => None,
        };
        Ok::<_, String>((ip, socket, base_domain, query, ids))
    }.await;
    let (ip, socket, base_domain, mut query, ids) = match prepared {
        Ok(prepared) => prepared,
        Err(error) => {
            result.error_msg = Some(error);
            return result;
        }
    };

    let mut sum = 0.0;
    let mut timed_out = 0;
    for (round, id) in ids.into_iter().enumerate() {
        if let Some((seed, first_sample)) = cold_sample_range {
            let domain = cold_domain(base_domain, seed, first_sample + round);
            query = match build_query(&domain) {
                Ok(query) => query,
                Err(error) => {
                    result.error_msg = Some(error);
                    return result;
                }
            };
        }
        query[..2].copy_from_slice(&id);

        let sample = timeout(deadline, async {
            match &socket {
                Some(socket) => query_udp(socket, &query).await,
                None => query_tcp(SocketAddrV4::new(ip, 53), index, &query).await,
            }
        }).await;
        match sample {
            Ok(Ok((_, DnsReply::NxDomain))) if cold_sample_range.is_none() => {
                result.error_msg = Some("NXDOMAIN · RCODE 3".into());
            }
            Ok(Ok((ms, reply))) => {
                result.success_count += 1;
                if reply == DnsReply::NxDomain {
                    result.nxdomain_count += 1;
                }
                sum += ms;
                result.min_ms = Some(result.min_ms.map_or(ms, |best| best.min(ms)));
                result.max_ms = Some(result.max_ms.map_or(ms, |worst| worst.max(ms)));
            }
            Ok(Err(message)) => result.error_msg = Some(message),
            Err(_) => timed_out += 1,
        }
    }
    result.timeout_count = Some(timed_out);
    if result.success_count > 0 {
        result.status = "ok";
        result.avg_ms = Some(sum / f64::from(result.success_count));
    } else if timed_out > 0 && result.error_msg.is_none() {
        result.status = "timeout";
    }
    if timed_out > 0 {
        let detail = format!("{timed_out} 轮等待 DNS 响应超过 {timeout_ms} ms（超时）");
        result.error_msg = Some(match result.error_msg.take() {
            Some(error) => format!("{error} · {detail}"),
            None => detail,
        });
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{build_query, check_response, cold_domain, exchange_tcp_message, DnsReply, COLD_LABEL_SPACE, MAX_ROUNDS, MAX_TARGETS};
    use std::time::Duration;
    use tokio::{
        io::{duplex, AsyncReadExt, AsyncWriteExt},
        time::timeout,
    };

    #[test]
    fn ignores_mismatched_transactions_and_questions() {
        let query = build_query("www.example.com").unwrap();
        let mut reply = query.clone();
        reply[2..4].copy_from_slice(&[0x81, 0x80]);
        assert_eq!(check_response(&reply, &query), Some(Ok(DnsReply::Success)));
        reply[0] ^= 1;
        assert!(check_response(&reply, &query).is_none());
        reply[0] ^= 1;
        reply[13] = b'x';
        assert!(check_response(&reply, &query).is_none());
    }

    #[test]
    fn reports_dns_errors_and_truncated_replies() {
        let query = build_query("www.example.com.").unwrap();
        let mut reply = query.clone();
        reply[2..4].copy_from_slice(&[0x81, 0x83]);
        assert_eq!(check_response(&reply, &query), Some(Ok(DnsReply::NxDomain)));
        reply[3] = 0x82;
        assert!(matches!(check_response(&reply, &query), Some(Err(msg)) if msg.contains("SERVFAIL")));
        reply[2..4].copy_from_slice(&[0x83, 0x80]);
        assert!(matches!(check_response(&reply, &query), Some(Err(msg)) if msg.contains("截断")));
        assert!(build_query("https://www.example.com").is_err());
    }

    #[test]
    fn cold_query_names_are_unique_and_fit_the_dns_limit() {
        let base_domain = ["a".repeat(63), "a".repeat(63), "a".repeat(63), "a".repeat(52)].join(".");
        let mut domains = std::collections::HashSet::new();
        for sample in 0..MAX_TARGETS * usize::from(MAX_ROUNDS) {
            let domain = cold_domain(&base_domain, COLD_LABEL_SPACE - 1, sample);
            assert_eq!(domain.len(), 253);
            assert!(build_query(&domain).is_ok());
            assert!(domains.insert(domain));
        }
        assert!(build_query(&cold_domain(&(base_domain + "a"), 0, 0)).is_err());
    }

    #[test]
    fn tcp_probe_reads_length_prefixed_reply() {
        tauri::async_runtime::block_on(async {
            let (mut client, mut server) = duplex(64);
            let mut query = build_query("www.example.com").unwrap();
            query[..2].copy_from_slice(&[0x30, 0x61]);
            let serve = async {
                let length = server.read_u16().await.unwrap();
                let mut request = vec![0; length as usize];
                server.read_exact(&mut request).await.unwrap();
                assert_eq!(request, query);
                request[2..4].copy_from_slice(&[0x81, 0x80]);
                server.write_u16(length).await.unwrap();
                server.write_all(&request).await.unwrap();
            };
            let (_, reply) = timeout(
                Duration::from_secs(2),
                futures_util::future::join(serve, exchange_tcp_message(&mut client, &query)),
            )
            .await
            .unwrap();
            assert_eq!(check_response(&reply.unwrap(), &query), Some(Ok(DnsReply::Success)));
        });
    }
}

#[tauri::command]
pub async fn probe_dns_servers(
    adapter_name: String,
    if_index: Option<u32>,
    transport: DnsTransport,
    targets: Vec<DnsProbeTargetDto>,
    on_result: Channel<DnsProbeResultDto>,
) -> Result<(), String> {
    if targets.len() > MAX_TARGETS {
        return Err(format!("一次最多测速 {MAX_TARGETS} 个地址，可分栏测速"));
    }
    let index = probe_interface(&adapter_name, if_index)?;
    let mut cold_seed = [0; 8];
    if targets.iter().any(|target| target.cold_query) {
        getrandom::fill(&mut cold_seed).map_err(|error| format!("无法生成冷查询域名：{error}"))?;
    }
    let cold_seed = u64::from_ne_bytes(cold_seed);
    let mut results = stream::iter(targets.into_iter().enumerate().map(|(position, target)| async move {
        let _permit = PROBE_SLOTS.acquire().await.map_err(|e| e.to_string())?;
        let cold_sample_range = target.cold_query.then_some((cold_seed, position * usize::from(MAX_ROUNDS)));
        Ok::<_, String>(probe_one(target, index, transport, cold_sample_range).await)
    })).buffer_unordered(MAX_CONCURRENCY);
    while let Some(result) = results.next().await {
        on_result.send(result?).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(windows)]
fn probe_interface(name: &str, index: Option<u32>) -> Result<u32, String> {
    use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;

    let adapter = crate::netcfg::read_interface(name, index)?;
    if adapter.OperStatus != IfOperStatusUp {
        return Err("当前网卡未连接，请选择已连接的网卡".into());
    }
    Ok(adapter.InterfaceIndex)
}

#[cfg(not(windows))]
fn probe_interface(_: &str, _: Option<u32>) -> Result<u32, String> {
    Err("当前系统不支持绑定网卡测速".into())
}

#[cfg(windows)]
fn read_dhcp_dns(name: String, if_index: Option<u32>) -> Result<IspDnsInfo, String> {
    use winreg::{enums::{HKEY_LOCAL_MACHINE, KEY_READ}, RegKey};

    let id = crate::netcfg::read_interface(&name, if_index)?.InterfaceGuid;
    let [a, b, c, d, e, f, g, h] = id.data4;
    let path = format!(
        r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces\{{{:08X}-{:04X}-{:04X}-{a:02X}{b:02X}-{c:02X}{d:02X}{e:02X}{f:02X}{g:02X}{h:02X}}}",
        id.data1, id.data2, id.data3,
    );

    let mut info = IspDnsInfo {
        adapter_name: name,
        dhcp_enabled: None,
        dns_list: Vec::new(),
        source: "none",
    };
    let key = match RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(path, KEY_READ) {
        Ok(key) => key,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(info),
        Err(e) => return Err(format!("无法读取网卡 DHCP 配置：{e}")),
    };
    info.dhcp_enabled = key.get_value::<u32, _>("EnableDHCP").ok().map(|mode| mode != 0);
    let servers = match key.get_value::<String, _>("DhcpNameServer") {
        Ok(servers) => servers,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(info),
        Err(e) => return Err(format!("无法读取 DHCP DNS：{e}")),
    };
    let mut seen = std::collections::HashSet::new();
    info.dns_list = servers.split(|c: char| c.is_whitespace() || c == ',' || c == ';')
        .filter_map(|value| parse_server(value).ok())
        .filter(|ip| !ip.is_loopback() && seen.insert(*ip))
        .map(|ip| ip.to_string())
        .collect();
    if !info.dns_list.is_empty() {
        info.source = if info.dhcp_enabled == Some(true) { "dhcp" } else { "interface_dhcp_config" };
    }
    Ok(info)
}

#[tauri::command]
pub async fn get_isp_dns(adapter_name: String, if_index: Option<u32>) -> Result<IspDnsInfo, String> {
    #[cfg(windows)]
    return tauri::async_runtime::spawn_blocking(move || read_dhcp_dns(adapter_name, if_index))
        .await.map_err(|e| e.to_string())?;

    #[cfg(not(windows))]
    {
        let _ = (adapter_name, if_index);
        Err("当前系统不支持读取 Windows DHCP 配置".into())
    }
}
