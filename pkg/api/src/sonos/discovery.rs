//! Finding speakers, by asking everyone on the network at once. That's SSDP, over multicast.

use anyhow::Result;
use futures_util::stream::{FuturesUnordered, StreamExt};
use socket2::SockRef;
use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;
use tokio::net::UdpSocket;
use tokio::time::{Instant, timeout_at};

const EVERYONE: (Ipv4Addr, u16) = (Ipv4Addr::new(239, 255, 255, 250), 1900);
const QUESTION: &str = "M-SEARCH * HTTP/1.1\r\n\
    HOST: 239.255.255.250:1900\r\n\
    MAN: \"ssdp:discover\"\r\n\
    MX: 1\r\n\
    ST: urn:schemas-upnp-org:device:ZonePlayer:1\r\n\r\n";
const WAIT: Duration = Duration::from_secs(3);
/// Once one has answered, which knows the others, how long to wait for another that may be closer.
const WAIT_MORE: Duration = Duration::from_millis(200);

/// Some of the speakers. Any one of them knows all the others.
pub async fn search() -> Result<HashSet<SocketAddr>> {
    // With a VPN or several networks, the default one may be wrong, so ask on each
    let addresses = if_addrs::get_if_addrs()?;
    let networks = addresses.iter().filter_map(|network| match network.ip() {
        IpAddr::V4(ip) if !ip.is_loopback() => Some(ip),
        _ => None,
    });
    let searches = networks.map(async |ip| {
        search_on(ip).await.unwrap_or_else(|error| {
            tracing::debug!(%ip, %error, "can't look for speakers on this network");
            HashSet::new()
        })
    });
    let mut searches: FuturesUnordered<_> = searches.collect();
    while let Some(found) = searches.next().await {
        if !found.is_empty() {
            return Ok(found);
        }
    }
    Ok(HashSet::new())
}

async fn search_on(ip: Ipv4Addr) -> Result<HashSet<SocketAddr>> {
    let socket = UdpSocket::bind((ip, 0)).await?;
    SockRef::from(&socket).set_multicast_if_v4(&ip)?;
    for _ in 0..3 {
        socket.send_to(QUESTION.as_bytes(), EVERYONE).await?;
    }
    let mut end = Instant::now() + WAIT;
    let mut found = HashSet::new();
    let mut answer = [0; 2048];
    while let Ok(received) = timeout_at(end, socket.recv_from(&mut answer)).await {
        let (length, _) = received?;
        if let Some(address) = location(&String::from_utf8_lossy(&answer[..length])) {
            found.insert(address);
            end = end.min(Instant::now() + WAIT_MORE);
        }
    }
    Ok(found)
}

fn location(answer: &str) -> Option<SocketAddr> {
    let is_sonos = answer.contains("device:ZonePlayer:");
    let mut headers = answer.lines().filter_map(|line| line.split_once(':'));
    let (_, url) = headers.find(|(name, _)| name.eq_ignore_ascii_case("location"))?;
    address(url.trim()).filter(|_| is_sonos)
}

/// Whose page this is.
pub fn address(url: &str) -> Option<SocketAddr> {
    url.strip_prefix("http://")?.split('/').next()?.parse().ok()
}

#[test]
fn reads_an_answer() {
    let answer = "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age = 1800\r\n\
        Location: http://192.0.2.7:1400/xml/device_description.xml\r\n\
        ST: urn:schemas-upnp-org:device:ZonePlayer:1\r\n\r\n";
    assert_eq!(location(answer), Some(([192, 0, 2, 7], 1400).into()));
    assert_eq!(location(&answer.replace("ZonePlayer", "Printer")), None);
    assert_eq!(location("nonsense"), None);
}
