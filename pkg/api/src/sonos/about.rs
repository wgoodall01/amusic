//! What there is to know about a speaker besides what it does.

use super::soap::{self, Sleeper};
use super::{PROTOCOL_ID, player_id};
use crate::player::{FoundPlayer, Groupable, Page, PageGroup, PlayerIcon, PlayerId};
use reqwest::Url;
use sinuous_client::groups::{Group, Groups, Player};
use sinuous_client::{GroupId, PlayerId as Id};
use tracing::Span;

/// What a speaker is called, and where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Address {
    pub id: Id,
    pub name: String,
    /// Of its WebSocket.
    pub url: Url,
    pub serial: String,
}

impl Address {
    pub fn of(player: &Player) -> Self {
        let device = player.devices.first();
        Self {
            id: player.id.clone(),
            name: player.name.clone(),
            url: player.websocket_url.clone(),
            serial: device.map_or(String::new(), |device| device.serial_number.clone()),
        }
    }

    /// Around everything that has to do with this speaker, whoever wants it.
    pub fn span(&self) -> Span {
        let Self {
            id,
            name,
            url,
            serial,
        } = self;
        let ip = url.host_str().unwrap_or_default();
        tracing::info_span!("speaker", player_id = %player_id(id), speaker = name, ip, serial)
    }
}

/// What a speaker's own list says about itself. Nobody knows better who leads it.
pub(super) struct Itself<'a> {
    pub player: &'a Player,
    pub group: &'a Group,
    pub leader: Option<&'a Player>,
}

impl<'a> Itself<'a> {
    pub fn of(groups: &'a Groups, id: &Id) -> Option<Self> {
        let player = |id: &Id| groups.players.iter().find(|player| player.id == *id);
        let mut all = groups.groups.iter();
        let group = all.find(|group| group.player_ids.contains(id))?;
        Some(Self {
            player: player(id)?,
            group,
            leader: player(&group.coordinator_id),
        })
    }

    /// The group that it leads, if any.
    pub fn leads(&self) -> Option<&'a GroupId> {
        (self.group.coordinator_id == self.player.id).then_some(&self.group.id)
    }

    pub fn icon(&self) -> PlayerIcon {
        let device = self.player.devices.first();
        icon(device.map_or("", |device| &device.model_display_name))
    }

    pub fn found(&self) -> FoundPlayer {
        let address = Address::of(self.player);
        let icon = self.icon();
        let leader = &self.group.coordinator_id;
        FoundPlayer {
            id: player_id(&address.id),
            groupable: Groupable::SameProtocol,
            leader_id: self.leads().is_none().then(|| player_id(leader)),
            icon,
            // An IPv6 address is in brackets there
            ip: address
                .url
                .host_str()
                .and_then(|host| host.trim_matches(['[', ']']).parse().ok()),
            pages: pages(&soap::url(&address.url), icon),
            serial: Some(address.serial).filter(|serial| !serial.is_empty()),
            name: address.name,
            battery: None,
            requires_wake: false,
        }
    }
}

/// Only portable ones ever sleep. Of one that we saw awake, we know more than the others do.
pub(super) fn sleeping(sleeper: &Sleeper, before: Option<&FoundPlayer>) -> FoundPlayer {
    if let Some(before) = before {
        return FoundPlayer {
            battery: sleeper.battery,
            requires_wake: true,
            leader_id: None,
            ..before.clone()
        };
    }
    let icon = PlayerIcon::Portable;
    let page = format!("http://{}", sleeper.address);
    FoundPlayer {
        id: PlayerId::new(PROTOCOL_ID, sleeper.id.as_str()),
        name: sleeper.name.clone(),
        icon,
        groupable: Groupable::SameProtocol,
        serial: Some(sleeper.mac.replace(':', "-")),
        ip: Some(sleeper.address.ip()),
        pages: page.parse().map_or(Vec::new(), |url| pages(&url, icon)),
        battery: sleeper.battery,
        requires_wake: true,
        leader_id: None,
    }
}

/// What a speaker's own web server has. Not `/status/info`, which is empty on S2, nor `/tools.htm` and
/// `/region.htm`, which are gone.
fn pages(speaker: &Url, icon: PlayerIcon) -> Vec<PageGroup> {
    let page = |name: &str, path: &str| {
        let mut url = speaker.clone();
        url.set_path(path);
        Page {
            name: name.into(),
            url: url.into(),
        }
    };
    let mut status = vec![
        page("Status", "/status"),
        page("Info", "/info"),
        page("Support Review", "/support/review"),
    ];
    if icon == PlayerIcon::Portable {
        status.push(page("Battery", "/status/batterystatus"));
    }
    let mut upnp = vec![page("Device Description", "/xml/device_description.xml")];
    let only_for_tv = (icon == PlayerIcon::Soundbar).then_some("HTControl");
    let services = SERVICES.iter().copied().chain(only_for_tv);
    upnp.extend(services.map(|name| page(name, &format!("/xml/{name}1.xml"))));
    let group = |name: &str, pages| PageGroup {
        name: name.into(),
        pages,
    };
    vec![group("Status & Diagnostics", status), group("UPnP", upnp)]
}

const SERVICES: [&str; 14] = [
    "AlarmClock",
    "AVTransport",
    "ConnectionManager",
    "ContentDirectory",
    "DeviceProperties",
    "GroupManagement",
    "GroupRenderingControl",
    "MusicServices",
    "QPlay",
    "Queue",
    "RenderingControl",
    "SystemProperties",
    "VirtualLineIn",
    "ZoneGroupTopology",
];

fn icon(model: &str) -> PlayerIcon {
    let is = |names: &[&str]| {
        let mut words = model.split_whitespace();
        words.any(|word| names.iter().any(|name| word.eq_ignore_ascii_case(name)))
    };
    if is(&["Arc", "Beam", "Playbar", "Playbase", "Ray"]) {
        PlayerIcon::Soundbar
    } else if is(&["Move", "Roam"]) {
        PlayerIcon::Portable
    } else {
        PlayerIcon::Speaker
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_to_the_pages_that_a_speaker_has() {
        let speaker = "http://[fe80::1]:1400/".parse().unwrap();
        let names = |icon| {
            let groups = pages(&speaker, icon);
            let pages = groups.into_iter().flat_map(|group| group.pages);
            Vec::from_iter(pages.map(|page| (page.name, page.url)))
        };
        let has = |icon, name: &str| names(icon).iter().any(|(page, _)| page == name);
        let status = ("Status".into(), "http://[fe80::1]:1400/status".into());
        assert_eq!(names(PlayerIcon::Speaker)[0], status);
        assert!(has(PlayerIcon::Portable, "Battery") && !has(PlayerIcon::Speaker, "Battery"));
        assert!(has(PlayerIcon::Soundbar, "HTControl") && !has(PlayerIcon::Speaker, "HTControl"));
    }
}
