//! Wake-on-LAN: a packet that turns on whichever device has the address in it.

use super::{PORT, soap::Sleeper};
use crate::error::{Error, Result};
use std::net::{Ipv4Addr, SocketAddr};
use tokio::net::UdpSocket;

/// By convention. Nothing listens there, since the network card looks at every packet.
const WAKE_PORT: u16 = 9;

pub async fn wake(sleeper: &Sleeper) -> Result<()> {
    let packet = packet(&sleeper.mac).ok_or(Error::PlayerRefused)?;
    // Only pretend speakers have another
    let pretend = sleeper.address.port() != PORT;
    let direct = match pretend {
        true => sleeper.address,
        false => SocketAddr::new(sleeper.address.ip(), WAKE_PORT),
    };
    // Its own address may lead nowhere while it sleeps. A broadcast doesn't leave a container's own network
    let everyone = (!pretend).then_some((Ipv4Addr::BROADCAST, WAKE_PORT).into());
    let socket = UdpSocket::bind(("0.0.0.0", 0)).await?;
    socket.set_broadcast(true)?;
    let mut sent = false;
    for to in [Some(direct), everyone].into_iter().flatten() {
        match socket.send_to(&packet, to).await {
            Ok(_) => sent = true,
            Err(error) => tracing::debug!(%to, %error, "can't send it there"),
        }
    }
    tracing::info!(speaker = sleeper.name, sent, "waking a speaker");
    sent.then_some(()).ok_or(Error::PlayerGone)
}

/// Six times 255, and then the address 16 times.
fn packet(mac: &str) -> Option<Vec<u8>> {
    let mac = mac.split([':', '-']);
    let mac: Option<Vec<_>> = mac.map(|part| u8::from_str_radix(part, 16).ok()).collect();
    let mac = mac.filter(|mac| mac.len() == 6)?;
    Some([vec![255; 6], mac.repeat(16)].concat())
}

#[cfg(test)]
mod tests {
    use super::packet;

    #[test]
    fn the_packet_has_the_address_16_times() {
        let packet = packet("00:00:5E:00:53:0a").unwrap();
        assert_eq!(packet.len(), 102);
        assert_eq!(packet[..6], [255; 6]);
        assert!(
            packet[6..]
                .chunks(6)
                .all(|mac| mac == [0, 0, 0x5E, 0, 0x53, 10])
        );
        assert!(super::packet("00:00").is_none() && super::packet("x").is_none());
    }
}
