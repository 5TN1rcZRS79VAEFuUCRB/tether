//! A call goes on in another network: when a laptop is carried out of reach of
//! its Wi-Fi, when its cable is pulled out, or when one is plugged in and
//! Windows switches off the Wi-Fi.
//!
//! The server goes on sending to where this computer was, and LiveKit only
//! notices after 13 seconds that its connection is dead: 4 seconds of silence
//! when it went well, 14 after a cable was plugged in. But once this computer
//! no longer has the address that connection came from, nothing can ever come
//! over it again. So the server is told at once, and there's less than one.
//!
//! (When the same network is back after a while, the connection still works,
//! and connecting anew would only interrupt the call once more.)

use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket},
    time::Duration,
};

use tokio::sync::OnceCell;

pub const LOOK_EVERY: Duration = Duration::from_millis(500);

/// Where this computer is: the address its connection to the server comes from.
#[derive(Default)]
pub struct Here(Option<IpAddr>);

impl Here {
    /// Whether it's somewhere else now, and nowhere it was before.
    pub fn moved(&mut self, server: &Server) -> bool {
        self.became(server.way_to(), has)
    }

    fn became(&mut self, now: Option<IpAddr>, has: impl Fn(IpAddr) -> bool) -> bool {
        if now.is_none() || self.0.is_some_and(|before| Some(before) == now || has(before)) {
            return false;
        }
        std::mem::replace(&mut self.0, now).is_some()
    }
}

/// The server of a call, and where it is. Some computers need seconds to look
/// that up, so it may only be known once the call is under way.
pub struct Server {
    host: String,
    addresses: OnceCell<Vec<SocketAddr>>,
}

impl Server {
    pub fn new(url: &str) -> Self {
        let host = url.split("://").last().unwrap_or(url).split('/').next().unwrap_or_default();
        let port = host.rsplit_once(':').is_some_and(|(_, port)| port.parse::<u16>().is_ok());
        let host = if port { host.to_owned() } else { format!("{host}:443") };
        Self { host, addresses: OnceCell::new() }
    }

    /// Looks it up, unless that has worked before. Whoever asks meanwhile waits
    /// for the same answer.
    pub async fn find(&self) -> std::io::Result<()> {
        let look_up = || async { Ok(tokio::net::lookup_host(&self.host).await?.collect()) };
        self.addresses.get_or_try_init(look_up).await.map(drop)
    }

    /// The address from which something would go there now, if that's known.
    /// Nothing does.
    pub fn way_to(&self) -> Option<IpAddr> {
        self.addresses.get()?.iter().find_map(|server| {
            let any: IpAddr =
                if server.is_ipv4() { Ipv4Addr::UNSPECIFIED.into() } else { Ipv6Addr::UNSPECIFIED.into() };
            let socket = UdpSocket::bind((any, 0)).ok()?;
            socket.connect(server).ok()?;
            Some(socket.local_addr().ok()?.ip())
        })
    }
}

/// Whether this computer has this address.
#[cfg(not(windows))]
fn has(address: IpAddr) -> bool {
    !UdpSocket::bind((address, 0)).is_err_and(|error| error.kind() == std::io::ErrorKind::AddrNotAvailable)
}

/// Whether this computer has this address, in a network it's connected to:
/// Windows keeps it for a while after the cable was pulled out or the Wi-Fi was
/// left.
#[cfg(windows)]
fn has(address: IpAddr) -> bool {
    use windows_sys::Win32::{
        Foundation::{ERROR_BUFFER_OVERFLOW, NO_ERROR},
        NetworkManagement::{
            IpHelper::{
                GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses,
                IP_ADAPTER_ADDRESSES_LH,
            },
            Ndis::IfOperStatusUp,
        },
        Networking::WinSock::{AF_INET, AF_INET6, AF_UNSPEC, SOCKADDR, SOCKADDR_IN, SOCKADDR_IN6},
    };

    let what = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 16 * 1024;
    let mut memory = Vec::<u64>::new();
    loop {
        memory.resize(size as usize / 8 + 1, 0);
        let first = memory.as_mut_ptr().cast();
        match unsafe { GetAdaptersAddresses(AF_UNSPEC.into(), what, std::ptr::null(), first, &mut size) } {
            NO_ERROR => break,
            // It says how much it needs.
            ERROR_BUFFER_OVERFLOW => {}
            _ => return true,
        }
    }
    let read = |address: *const SOCKADDR| -> Option<IpAddr> {
        match unsafe { address.as_ref()? }.sa_family {
            AF_INET => {
                let address = unsafe { (*address.cast::<SOCKADDR_IN>()).sin_addr.S_un.S_addr };
                Some(Ipv4Addr::from(address.to_ne_bytes()).into())
            }
            AF_INET6 => Some(Ipv6Addr::from(unsafe { (*address.cast::<SOCKADDR_IN6>()).sin6_addr.u.Byte }).into()),
            _ => None,
        }
    };
    let mut next: *const IP_ADAPTER_ADDRESSES_LH = memory.as_ptr().cast();
    while let Some(adapter) = unsafe { next.as_ref() } {
        let mut own = adapter.FirstUnicastAddress;
        while let Some(one) = unsafe { own.as_ref() } {
            if adapter.OperStatus == IfOperStatusUp && read(one.Address.lpSockaddr) == Some(address) {
                return true;
            }
            own = one.Next;
        }
        next = adapter.Next;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOME: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 0, 2, 10));
    const SCHOOL: IpAddr = IpAddr::V4(Ipv4Addr::new(198, 51, 100, 10));

    #[test]
    fn moves_when_the_old_address_is_gone_and_theres_another() {
        let mut here = Here::default();
        let only = |has: IpAddr| move |address| address == has;
        assert!(!here.became(None, |_| false), "no network yet");
        assert!(!here.became(Some(HOME), only(HOME)), "the first one");
        assert!(!here.became(Some(HOME), |_| panic!("the same one, nobody needs to look")));
        assert!(!here.became(None, |_| false), "out of reach");
        assert!(!here.became(Some(HOME), only(HOME)), "back in the same one");
        assert!(!here.became(None, |_| false));
        assert!(here.became(Some(SCHOOL), only(SCHOOL)), "in another one");
        assert!(!here.became(Some(SCHOOL), only(SCHOOL)), "just once");
        assert!(here.became(Some(HOME), only(HOME)), "from one straight into the other");
    }

    #[test]
    fn stays_while_the_old_address_is_there() {
        let mut here = Here::default();
        assert!(!here.became(Some(HOME), |_| true));
        assert!(!here.became(Some(SCHOOL), |_| true), "a cable or VPN as well");
        assert!(!here.became(Some(HOME), |address| address == HOME), "without it again");
        assert!(!here.became(Some(SCHOOL), |_| true));
        assert!(here.became(Some(SCHOOL), |address| address == SCHOOL), "just the cable now");
    }

    #[tokio::test]
    async fn knows_this_computers_addresses() {
        let here = IpAddr::V4(Ipv4Addr::LOCALHOST);
        assert!(has(here));
        assert!(!has(HOME));
        for url in ["wss://127.0.0.1", "ws://127.0.0.1:7880", "ws://127.0.0.1:7880/rtc/", "wss://127.0.0.1/"] {
            let server = Server::new(url);
            assert_eq!(server.way_to(), None, "nobody has looked it up");
            server.find().await.unwrap();
            assert_eq!(server.way_to(), Some(here), "{url}");
        }
        for (url, address) in [("ws://[::1]:7880", "[::1]:7880"), ("wss://[::1]/rtc", "[::1]:443")] {
            let server = Server::new(url);
            server.find().await.unwrap();
            assert_eq!(server.addresses.get().unwrap()[..], [address.parse().unwrap()]);
        }
    }

    #[tokio::test]
    async fn looks_the_server_up_again_if_that_failed() {
        let mut server = Server::new("wss://nowhere.invalid");
        assert!(server.find().await.is_err());
        assert_eq!(server.way_to(), None);
        server.host = "127.0.0.1:443".into();
        server.find().await.unwrap();
        assert!(server.way_to().is_some());
        server.host = "nowhere.invalid:443".into();
        server.find().await.expect("that's known by now");
    }
}
