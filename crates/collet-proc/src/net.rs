//! Pure `/proc/net/{tcp,tcp6,udp,udp6}` socket-table parsing extension seam (RFC-0002 §2.8).
//!
//! Zero DNS lookups, zero `libc` calls, zero `"net"` effects (`effects = []` preserved).

use std::collections::BTreeMap;

use crate::types::ProcessRef;

/// Kernel socket table protocol source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SocketProto {
    Tcp,
    Tcp6,
    Udp,
    Udp6,
}

impl SocketProto {
    /// Short lowercase display label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Tcp => "tcp",
            Self::Tcp6 => "tcp6",
            Self::Udp => "udp",
            Self::Udp6 => "udp6",
        }
    }
}

/// Decoded kernel socket state byte from `/proc/net/*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SocketState {
    Established,
    Close,
    Listen,
    Other(u8),
}

impl SocketState {
    /// Decode kernel `st` hex byte (`0x01` = established, `0x07` = UDP close/bound, `0x0A` = TCP listen).
    #[must_use]
    pub const fn from_hex_byte(raw: u8) -> Self {
        match raw {
            0x01 => Self::Established,
            0x07 => Self::Close,
            0x0A => Self::Listen,
            other => Self::Other(other),
        }
    }
}

/// Single parsed entry from `/proc/net/{tcp,tcp6,udp,udp6}`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawKernelSocket {
    pub proto: SocketProto,
    pub local_addr: String,
    pub local_port: u16,
    pub remote_addr: String,
    pub remote_port: u16,
    pub state: SocketState,
    pub uid: u32,
    pub inode: u64,
}

/// Joined listening/bound socket row attributed to an optional lifetime [`ProcessRef`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundPortRow {
    pub proto: SocketProto,
    pub local_addr: String,
    pub local_port: u16,
    pub uid: u32,
    pub inode: u64,
    pub owner: Option<ProcessRef>,
}

fn decode_ipv4_hex(hex: &str) -> Option<String> {
    if hex.len() != 8 {
        return None;
    }
    let word = u32::from_str_radix(hex, 16).ok()?;
    let [b0, b1, b2, b3] = word.to_le_bytes();
    Some(format!("{b0}.{b1}.{b2}.{b3}"))
}

fn decode_ipv6_hex(hex: &str) -> Option<String> {
    if hex.len() != 32 {
        return None;
    }
    let mut bytes = [0u8; 16];
    let mut word_idx: usize = 0;
    while word_idx < 4 {
        let start = word_idx * 8;
        let end = start + 8;
        let slice = hex.get(start..end)?;
        let w = u32::from_str_radix(slice, 16).ok()?.to_le_bytes();
        let base = word_idx * 4;
        for (offset, &byte) in w.iter().enumerate() {
            if let Some(slot) = bytes.get_mut(base + offset) {
                *slot = byte;
            }
        }
        word_idx += 1;
    }
    let addr = std::net::Ipv6Addr::from(bytes);
    Some(addr.to_string())
}

fn decode_addr_port(token: &str, is_v6: bool) -> Option<(String, u16)> {
    let (addr_hex, port_hex) = token.split_once(':')?;
    let port = u16::from_str_radix(port_hex, 16).ok()?;
    let addr = if is_v6 {
        decode_ipv6_hex(addr_hex)?
    } else {
        decode_ipv4_hex(addr_hex)?
    };
    Some((addr, port))
}

/// Parse `/proc/net/{tcp,tcp6,udp,udp6}` table lines into [`RawKernelSocket`] entries.
#[must_use]
pub fn parse_proc_net_sockets(proto: SocketProto, text: &str) -> Vec<RawKernelSocket> {
    let is_v6 = matches!(proto, SocketProto::Tcp6 | SocketProto::Udp6);
    let mut out = Vec::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        let Some(&sl) = fields.first() else {
            continue;
        };
        if !sl.ends_with(':') {
            continue;
        }
        let Some((local_addr, local_port)) = fields.get(1).and_then(|t| decode_addr_port(t, is_v6))
        else {
            continue;
        };
        let Some((remote_addr, remote_port)) =
            fields.get(2).and_then(|t| decode_addr_port(t, is_v6))
        else {
            continue;
        };
        let Some(state_byte) = fields.get(3).and_then(|t| u8::from_str_radix(t, 16).ok()) else {
            continue;
        };
        let Some(uid) = fields.get(7).and_then(|t| t.parse::<u32>().ok()) else {
            continue;
        };
        let Some(inode) = fields.get(9).and_then(|t| t.parse::<u64>().ok()) else {
            continue;
        };
        out.push(RawKernelSocket {
            proto,
            local_addr,
            local_port,
            remote_addr,
            remote_port,
            state: SocketState::from_hex_byte(state_byte),
            uid,
            inode,
        });
    }
    out
}

fn is_listening_or_bound(sock: &RawKernelSocket) -> bool {
    match sock.proto {
        SocketProto::Tcp | SocketProto::Tcp6 => sock.state == SocketState::Listen,
        SocketProto::Udp | SocketProto::Udp6 => {
            sock.state == SocketState::Close && sock.local_port > 0
        }
    }
}

/// Parse a Linux `/proc/<pid>/fd/<n>` symlink target (`"socket:[12345]"`) into its inode.
#[must_use]
pub fn parse_socket_inode_link(target: &str) -> Option<u64> {
    let inner = target.strip_prefix("socket:[")?.strip_suffix(']')?;
    inner.parse::<u64>().ok()
}

/// Filter listening TCP / bound UDP sockets and join against an `inode -> ProcessRef` table.
#[must_use]
pub fn join_listening_sockets(
    sockets: &[RawKernelSocket],
    inode_owners: &BTreeMap<u64, ProcessRef>,
) -> Vec<BoundPortRow> {
    let mut rows: Vec<BoundPortRow> = sockets
        .iter()
        .filter(|s| is_listening_or_bound(s))
        .map(|s| BoundPortRow {
            proto: s.proto,
            local_addr: s.local_addr.clone(),
            local_port: s.local_port,
            uid: s.uid,
            inode: s.inode,
            owner: inode_owners.get(&s.inode).copied(),
        })
        .collect();
    rows.sort_by(|a, b| {
        a.local_port
            .cmp(&b.local_port)
            .then_with(|| a.proto.cmp(&b.proto))
            .then_with(|| a.local_addr.cmp(&b.local_addr))
            .then_with(|| a.inode.cmp(&b.inode))
    });
    rows
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::types::{StartTicks, ValidPid};

    #[test]
    fn parses_tcp4_and_tcp6_listening_sockets_and_joins_owners() {
        let tcp4 = "\
  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 0100007F:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 55123 1 0
   1: 0100007F:1F90 0100007F:C350 01 00000000:00000000 00:00000000 00000000  1000        0 55124 1 0
";
        let tcp6 = "\
  sl  local_address                         remote_address                        st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 00000000000000000000000001000000:0050 00000000000000000000000000000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 99001 1 0
";
        let mut all = parse_proc_net_sockets(SocketProto::Tcp, tcp4);
        all.extend(parse_proc_net_sockets(SocketProto::Tcp6, tcp6));
        assert_eq!(all.len(), 3);

        let owner = ProcessRef::new(ValidPid::clamped(1842), StartTicks(948_120));
        let mut map = BTreeMap::new();
        map.insert(55_123, owner);

        let bound = join_listening_sockets(&all, &map);
        assert_eq!(bound.len(), 2);
        assert_eq!(bound[0].local_port, 80);
        assert_eq!(bound[0].local_addr, "::1");
        assert_eq!(bound[0].owner, None);
        assert_eq!(bound[1].local_port, 8080);
        assert_eq!(bound[1].local_addr, "127.0.0.1");
        assert_eq!(bound[1].owner, Some(owner));
    }

    proptest! {
        #[test]
        fn fuzz_proc_net_parser_never_panics(s in ".*") {
            let _ = parse_proc_net_sockets(SocketProto::Tcp, &s);
            let _ = parse_proc_net_sockets(SocketProto::Tcp6, &s);
            let _ = parse_proc_net_sockets(SocketProto::Udp, &s);
            let _ = parse_proc_net_sockets(SocketProto::Udp6, &s);
        }
    }
}
