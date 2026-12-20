//! 인터넷으로 나가는 인터페이스(라우팅 표 기준)의 초당 바이트.
//! 인터페이스 목록은 읽기가 비싸서 10초마다만 다시 고르고, 바이트 수는 `GetIfEntry2`로 그 인터페이스만 읽는다.

use std::net::Ipv4Addr;
use std::time::Duration;

use mactatus_core::metrics::NetworkReading;
use mactatus_core::metrics::cadence::Refresher;
use windows::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses, GetBestInterface, GetIfEntry2,
    IP_ADAPTER_ADDRESSES_LH, MIB_IF_ROW2,
};
use windows::Win32::NetworkManagement::Ndis::{IfOperStatusUp, NET_LUID_LH};
use windows::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN, SOCKET_ADDRESS};

use crate::win::from_wide_ptr;

/// 라우팅 표에서 공용 주소(1.1.1.1)로 가는 인터페이스를 찾는다. 실제로 연결하거나 보내지는 않는다.
const PROBE_ADDRESS: u32 = 0x0101_0101;
const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;
const IF_TYPE_TUNNEL: u32 = 131;
const IP_ADAPTER_IPV4_ENABLED: u32 = 0x80;
const ERROR_BUFFER_OVERFLOW: u32 = 111;
const CHOOSE_INTERVAL: Duration = Duration::from_secs(10);

#[derive(Clone, Debug)]
struct Interface {
    luid: u64,
    name: String,
    address: Option<String>,
}

struct Candidate {
    interface: Interface,
    ipv4_index: Option<u32>,
    has_gateway: bool,
}

pub struct NetworkMeter {
    chosen: Option<Interface>,
    choose_timer: Refresher,
    last_luid: Option<u64>,
    last_received: u64,
    last_sent: u64,
    last_at: Duration,
}

impl NetworkMeter {
    pub fn new() -> NetworkMeter {
        NetworkMeter { chosen: None, choose_timer: Refresher::new(CHOOSE_INTERVAL), last_luid: None, last_received: 0, last_sent: 0, last_at: Duration::ZERO }
    }

    /// `discard`면 기준점만 잡고 `None`을 돌려준다.
    pub fn sample(&mut self, now: Duration, discard: bool) -> Option<NetworkReading> {
        if self.choose_timer.is_due(now) || self.chosen.is_none() {
            self.chosen = choose();
        }
        let Some(chosen) = self.chosen.clone() else {
            self.last_luid = None;
            return None;
        };
        let Some((received, sent)) = octets(chosen.luid) else {
            // 그사이 사라진 인터페이스: 다음에 다시 고른다
            self.chosen = None;
            self.last_luid = None;
            return None;
        };

        let seconds = now.saturating_sub(self.last_at).as_secs_f64();
        let (mut down, mut up) = (0.0, 0.0);
        if self.last_luid == Some(chosen.luid) && seconds > 0.0 && !discard {
            down = received.saturating_sub(self.last_received) as f64 / seconds;
            up = sent.saturating_sub(self.last_sent) as f64 / seconds;
        }
        (self.last_luid, self.last_received, self.last_sent, self.last_at) = (Some(chosen.luid), received, sent, now);
        (!discard).then(|| NetworkReading { down_rate: down, up_rate: up, interface_name: Some(chosen.name), address: chosen.address })
    }
}

fn octets(luid: u64) -> Option<(u64, u64)> {
    let mut row = MIB_IF_ROW2 { InterfaceLuid: NET_LUID_LH { Value: luid }, ..Default::default() };
    (unsafe { GetIfEntry2(&mut row) }.0 == 0).then_some((row.InOctets, row.OutOctets))
}

fn adapters() -> Option<Vec<u64>> {
    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 16 * 1024u32;
    for _ in 0..4 {
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let status = unsafe { GetAdaptersAddresses(0, flags, None, Some(buffer.as_mut_ptr().cast()), &mut size) };
        match status {
            0 => return Some(buffer),
            ERROR_BUFFER_OVERFLOW => continue,
            _ => return None,
        }
    }
    None
}

fn ipv4(address: &SOCKET_ADDRESS) -> Option<Ipv4Addr> {
    let pointer = address.lpSockaddr;
    if pointer.is_null() || (address.iSockaddrLength as usize) < size_of::<SOCKADDR_IN>() || unsafe { (*pointer).sa_family } != AF_INET {
        return None;
    }
    // S_addr는 네트워크 바이트 순서로 놓여 있다
    let raw = unsafe { (*pointer.cast::<SOCKADDR_IN>()).sin_addr.S_un.S_addr };
    Some(Ipv4Addr::from(raw.to_ne_bytes()))
}

fn choose() -> Option<Interface> {
    let buffer = adapters()?;
    let mut candidates = Vec::new();
    let mut entry = buffer.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
    while !entry.is_null() {
        // SAFETY: GetAdaptersAddresses가 `buffer` 안에 이어 놓은 목록이고 `buffer`는 이 함수 끝까지 살아 있다
        let adapter = unsafe { &*entry };
        entry = adapter.Next;
        if adapter.OperStatus != IfOperStatusUp || adapter.IfType == IF_TYPE_SOFTWARE_LOOPBACK || adapter.IfType == IF_TYPE_TUNNEL {
            continue;
        }
        let mut address = None;
        let mut unicast = adapter.FirstUnicastAddress;
        while !unicast.is_null() && address.is_none() {
            let item = unsafe { &*unicast };
            address = ipv4(&item.Address).map(|ip| ip.to_string());
            unicast = item.Next;
        }
        let mut has_gateway = false;
        let mut gateway = adapter.FirstGatewayAddress;
        while !gateway.is_null() && !has_gateway {
            let item = unsafe { &*gateway };
            has_gateway = ipv4(&item.Address).is_some_and(|ip| !ip.is_unspecified());
            gateway = item.Next;
        }
        let ipv4_enabled = unsafe { adapter.Anonymous2.Flags } & IP_ADAPTER_IPV4_ENABLED != 0;
        let index = unsafe { adapter.Anonymous1.Anonymous.IfIndex };
        candidates.push(Candidate {
            interface: Interface {
                luid: unsafe { adapter.Luid.Value },
                name: unsafe { from_wide_ptr(adapter.FriendlyName.0, 256) }.unwrap_or_default(),
                address,
            },
            ipv4_index: (ipv4_enabled && index != 0).then_some(index),
            has_gateway,
        });
    }
    if candidates.is_empty() {
        return None;
    }
    let mut best = 0u32;
    if unsafe { GetBestInterface(PROBE_ADDRESS, &mut best) } == 0 {
        if let Some(found) = candidates.iter().position(|candidate| candidate.ipv4_index == Some(best)) {
            return Some(candidates.swap_remove(found).interface);
        }
    }
    let index = candidates.iter().position(|candidate| candidate.has_gateway).unwrap_or(0);
    Some(candidates.swap_remove(index).interface)
}
