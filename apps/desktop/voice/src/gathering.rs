//! When an offer or an answer may leave. libwebrtc gathers for the whole call
//! here, so that a change of network is followed, and never says it is done.
use livekit::webrtc::peer_connection_factory::IceServer;
use rv_call::Candidate;
use std::collections::HashSet;
use std::net::{IpAddr, UdpSocket};
use std::time::Duration;
use tokio::time::Instant;

/// The networks are found together: once this long passes with nothing new, all were.
const QUIET: Duration = Duration::from_millis(100);

/// How a relay is reached.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Via {
    Udp,
    Tcp,
    Tls,
}

impl Via {
    fn of_url(url: &str) -> Option<Via> {
        if url.starts_with("turns:") {
            Some(Via::Tls)
        } else if url.starts_with("turn:") {
            Some(if url.contains("transport=tcp") { Via::Tcp } else { Via::Udp })
        } else {
            None
        }
    }
}

/// The value after `name` in a candidate line.
fn named<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    line.split(' ').skip_while(|field| *field != name).nth(1)
}

/// A relay's way: libwebrtc tells it in the priority's type preference.
fn relay(line: &str) -> Option<Via> {
    if named(line, "typ") != Some("relay") {
        return None;
    }
    match line.split(' ').nth(3)?.parse::<u32>().ok()? >> 24 {
        0 => Some(Via::Tls),
        1 => Some(Via::Tcp),
        _ => Some(Via::Udp),
    }
}

fn over_udp(line: &str) -> bool {
    line.split(' ').nth(2).is_some_and(|transport| transport.eq_ignore_ascii_case("udp"))
}

#[derive(Debug, Default)]
pub struct Gathering {
    pub found: Vec<Candidate>,
    refused: Vec<Via>,
    last: Option<Instant>,
}

impl Gathering {
    pub fn add(&mut self, candidate: Candidate) {
        self.found.push(candidate);
        self.last = Some(Instant::now());
    }

    /// The relay at `url` failed, from one of the networks.
    pub fn refuse(&mut self, url: &str) {
        self.refused.extend(Via::of_url(url));
    }

    /// Whether nothing worth waiting for is left: a way in, and each kind of relay
    /// asked for answered once, or refused from every network.
    pub fn settled(&self, servers: &[IceServer]) -> bool {
        self.networks_found() && self.relays_done(servers)
    }

    /// Whether every network told its candidates, as far as can be known.
    fn networks_found(&self) -> bool {
        self.lines().next().is_some() && self.last.is_some_and(|at| at.elapsed() >= QUIET)
    }

    fn lines(&self) -> impl Iterator<Item = &str> {
        self.found.iter().map(|c| c.line.as_str()).filter(|line| over_udp(line))
    }

    fn relays_done(&self, servers: &[IceServer]) -> bool {
        let networks = self
            .lines()
            .filter(|line| named(line, "typ") == Some("host"))
            .map(|line| named(line, "network-id"))
            .collect::<HashSet<_>>()
            .len()
            .max(1);
        let asked: Vec<Via> = servers.iter().flat_map(|s| &s.urls).filter_map(|url| Via::of_url(url)).collect();
        asked.iter().all(|via| {
            let count = |all: &[Via]| all.iter().filter(|other| *other == via).count();
            self.lines().any(|line| relay(line) == Some(*via)) || count(&self.refused) >= networks * count(&asked)
        })
    }

    /// The candidates, those of the network that carries the default route first.
    pub fn home_first(&self) -> Vec<Candidate> {
        home_first(&self.found, default_address())
    }
}

fn home_first(found: &[Candidate], home: Option<IpAddr>) -> Vec<Candidate> {
    let network = home.and_then(|home| {
        let direct = found.iter().find(|c| c.line.split(' ').nth(4).and_then(|a| a.parse().ok()) == Some(home))?;
        named(&direct.line, "network-id")
    });
    let (mut first, others): (Vec<Candidate>, Vec<Candidate>) =
        found.iter().cloned().partition(|c| network.is_some() && named(&c.line, "network-id") == network);
    first.extend(others);
    first
}

/// This machine's address on the default route. Nothing is sent: connecting a
/// datagram socket only picks the route.
fn default_address() -> Option<IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    Some(socket.local_addr().ok()?.ip())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(line: &str) -> Candidate {
        Candidate { mid: "0".into(), line: format!("candidate:{line}") }
    }

    fn direct(network: u8) -> Candidate {
        candidate(&format!("1 1 udp 2122260223 10.{network}.0.2 5000 typ host generation 0 network-id {network}"))
    }

    fn relayed(preference: u32) -> Candidate {
        let priority = preference << 24 | 7;
        candidate(&format!("2 1 udp {priority} 198.51.100.1 6000 typ relay raddr 1.1.1.1 rport 1 network-id 1"))
    }

    fn servers() -> Vec<IceServer> {
        let urls = ["turn:r:3478?transport=udp", "turn:r:443?transport=tcp", "turns:r:443"];
        vec![IceServer { urls: urls.map(str::to_owned).to_vec(), username: "u".into(), password: "p".into() }]
    }

    async fn quiet() {
        tokio::time::sleep(QUIET + Duration::from_millis(10)).await;
    }

    #[tokio::test]
    async fn with_no_relay_the_networks_are_enough() {
        let mut gathering = Gathering::default();
        quiet().await;
        assert!(!gathering.settled(&[]), "no way in yet");
        gathering.add(candidate("3 1 tcp 1518280447 10.1.0.2 9 typ host tcptype active network-id 1"));
        quiet().await;
        assert!(!gathering.settled(&[]), "a TCP one is not told");
        gathering.add(direct(1));
        assert!(!gathering.settled(&[]), "others may follow");
        quiet().await;
        assert!(gathering.settled(&[]));
    }

    #[tokio::test]
    async fn each_kind_of_relay_answers_or_fails_everywhere_first() {
        let mut gathering = Gathering::default();
        gathering.add(direct(1));
        gathering.add(direct(2));
        gathering.add(relayed(2));
        gathering.add(relayed(1));
        quiet().await;
        assert!(!gathering.settled(&servers()), "TLS is still awaited");
        gathering.refuse("turns:r:443?transport=tcp");
        assert!(!gathering.settled(&servers()), "the other network may reach it");
        gathering.refuse("turns:r:443?transport=tcp");
        assert!(gathering.settled(&servers()));
        gathering.add(relayed(0));
        quiet().await;
        assert!(gathering.settled(&servers()));
    }

    #[test]
    fn the_default_routes_network_goes_first() {
        let found = [direct(1), relayed(2), direct(3), direct(2)];
        let lines = |home: &str| -> Vec<Candidate> { home_first(&found, home.parse().ok()) };
        assert_eq!(lines("10.3.0.2")[..2], [found[2].clone(), found[0].clone()]);
        assert_eq!(lines("10.1.0.2")[..2], found[..2]);
        assert_eq!(lines("10.9.0.2"), found, "unknown, as they came");
        assert_eq!(lines("none"), found);
    }
}
