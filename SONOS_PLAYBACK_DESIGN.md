# Sonos playback: findings and design

It's built: `pkg/api/src/player.rs`, `sonos/` and `service/player.rs`, and `player*.tsx` in `pkg/web/src`. This
is why it is as it is, and what we learned from real speakers. Playback was tried on a Play:5 and a Move, on
2026-12-25.

> **Never play anything on a real speaker, or change its queue, volume or grouping, without asking
> William first, each time.** Other people live with these speakers. Looking for them and reading their
> state is fine.

## Requirements

- Send a fixed list of tracks to a Sonos player on the local network.
- Look for players when the server starts, about every 10 minutes, and when somebody asks from the UI.
  Keep them in memory only.
- Put a `MediaPlayer` trait in front, so that other kinds of player can come later.
- Report status and offer transport controls, for a now-playing UI. No album art for now.
- Serve the music at `/api/v1/media`, with range requests. It needs no login: knowing the ids is enough.
  It stores no configuration, and only reads the `track` table. Later it may remux or transcode, as the
  URL says.
- In the UI, a play button asks for a player once, and then sends the queue there.
- Volume, for each speaker and for a group, and grouping.

Not now: DLNA (looked into, and put off), AirPlay, Chromecast, playback in the browser, and
editing a queue other than adding to it.

## What we know

**Seen on real speakers:** six of them, Play:1, Play:3, Play:5, Beam and Move, with software 86.12 and
98.1.

- SSDP finds all six. The search target is `urn:schemas-upnp-org:device:ZonePlayer:1`.
- They answer SOAP over plain HTTP on port 1400, with no login or key.
- `GetZoneGroupState`, sent to one speaker, describes every group in the house.
- A grouped speaker that isn't the coordinator has the URI `x-rincon:<coordinator's UUID>`, and doesn't
  know the track or position. Only the coordinator does.
- A coordinator that's playing its queue has the URI `x-rincon-queue:<its UUID>#0`. One that's playing a
  TV has `x-sonos-htastream:...`.
- `GetPositionInfo` on the coordinator returned the track's number, URI, length and DIDL-Lite metadata.
- `GetProtocolInfo` lists `http-get` for `audio/mp4`, `audio/x-m4a`, `audio/mpeg`, `audio/flac`, WAV,
  AIFF and Ogg.

**The music:** the library checked has 919 tracks, all `.m4a`: 808 AAC-LC and 111 ALAC (16-bit), in
44.1 kHz stereo. Every file was found, reading the NAS from a Mac. The largest is 67 MB. In a sample of
60, the index (`moov`) always came before the audio, so playback can start without reading the end.

**Tried on real speakers:**

- Our URLs play, both AAC and ALAC over HTTP. Playing started 1.2 seconds after asking, with 44 tracks.
- `AddMultipleURIsToQueue` takes 16 at a time, in about 0.1 seconds. The first batch with the track to start at
  is enough to begin playing, and the rest can follow.
- `TrackURI` returns our URL unchanged, so we know our tracks again.
- The Play:5 asks for a whole file, and then for ranges. The Move asks for many ranges of 6 KB. Neither sent
  a `HEAD`.
- Seeking, skipping, jumping in the queue, playing next, pausing, joining and leaving all work.
- A member of a group answers a change of the group's volume with HTTP 500.
- A group's volume is the average of its rooms.
- When the leader leaves a group, the others play on.
- Speakers don't answer an `M-SEARCH` that's sent to them directly.

**Not known yet:**

- Whether it plays without gaps between tracks. That takes an ear.
- Discovery from inside a container.

## The player

The trait and its rules are in `pkg/api/src/player.rs`. There's no queue in our database: the speaker has it,
and other apps change it.

Commands have to go to a group's coordinator. Each speaker is a player, and `grouped_to` names the one that
leads it. A command to a member is a 409, and is never passed on. Otherwise music could start in a room that
nobody chose. Groups change at any time, from the Sonos app, so ask again before every command.

Leave out members with `Invisible="1"`. From memory, that's how the second speaker of a stereo pair
appears. There were none to check.

### The volume of a group

Sonos keeps the balance between the rooms as it was at the last `SnapshotGroupVolume`. Its
[documentation](https://docs.sonos.com/docs/volume) says "proportionally", with one example: rooms at 22 and 4,
so a group at 13, go to 34 and 20 when the group goes to 27. That fits each room going the same part of the way
to 100, and to 0 on the way down. Real speakers do the same, to the nearest number. The web app shows that while a slider moves, and then what the speakers report.

Take a snapshot only when a drag begins. Otherwise, dragging to 0 and back makes all rooms the same.

## Discovery

1. Send an `M-SEARCH` for `ZonePlayer:1` to `239.255.255.250:1900` over UDP, three times, and collect
   replies for about 3 seconds. Each has the speaker's address in `LOCATION`.
2. Send `GetZoneGroupState` to any that answered. Its `Location` attributes have every speaker's address.
3. If SSDP finds nothing, try the speakers that we already knew, then `media_player.sonos.bootstrap_host`, an optional setting
   with the address of any one speaker.

Only the first step needs multicast. Replace the list after each successful search. If a search fails,
keep the old list and log it.

A computer with a VPN has several interfaces, and multicast can leave by the wrong one. The test script
chose the interface itself. If the default doesn't work, send from each, with `socket2`.

## Talking to Sonos

`POST` to `http://<speaker>:1400<path>`, with these headers and a SOAP envelope:

```
Content-Type: text/xml; charset="utf-8"
SOAPACTION: "urn:schemas-upnp-org:service:AVTransport:1#GetTransportInfo"
```

| Service | Path | For |
|---|---|---|
| `AVTransport:1` | `/MediaRenderer/AVTransport/Control` | Queue, transport, position. `InstanceID` is always 0 |
| `ZoneGroupTopology:1` | `/ZoneGroupTopology/Control` | Groups |
| `ContentDirectory:1` | `/MediaServer/ContentDirectory/Control` | Reading the queue: `Browse` `Q:0` |

- XML comes escaped inside XML: `ZoneGroupState` and `TrackMetaData` have to be parsed twice. Use a real
  parser. Escape what we send in the same way: titles have `&` and `'`.
- `NOT_IMPLEMENTED` is a normal value, and means "none".
- Set a short timeout, such as 5 seconds. A portable speaker can go away at any time.
- Speakers also have a newer API on port 1443, which wants an API key. We don't need it.

### Playing a queue

To the coordinator, in this order:

1. `RemoveAllTracksFromQueue`
2. `AddMultipleURIsToQueue`, 16 tracks at a time, with the URIs separated by spaces
3. `SetAVTransportURI` with `x-rincon-queue:<coordinator's UUID>#0`, and empty metadata
4. `SetPlayMode` `NORMAL`. Otherwise shuffle may still be on from before, which would ruin a symphony
5. `Seek`, with unit `TRACK_NR` and the target counted from 1, if it doesn't start at the first track
6. `Play`, with `Speed` 1

The queue replaces what was there, and we can't bring that back. If something fails halfway, say so, and
don't play half a queue. Let only one `play` at a time run for each player.

Metadata for a track, to be escaped into `EnqueuedURIMetaData`:

```xml
<DIDL-Lite xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:upnp="urn:schemas-upnp-org:metadata-1-0/upnp/"
    xmlns="urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/">
  <item id="-1" parentID="-1" restricted="true">
    <res protocolInfo="http-get:*:audio/mp4:*" duration="0:04:20">http://...</res>
    <dc:title>II. Andante</dc:title>
    <dc:creator>Rattle / Berlin Philharmonic, 2002</dc:creator>
    <upnp:album>Symphony No. 6</upnp:album>
    <upnp:class>object.item.audioItem.musicTrack</upnp:class>
  </item>
</DIDL-Lite>
```

Take the title and album from the compositions, as the pages do, and the performers from the recording. Use
the track's own `title` only if it plays no composition.

### Status and controls

- State, from `GetTransportInfo`: `PLAYING`, `PAUSED_PLAYBACK`, `STOPPED` or `TRANSITIONING`.
- Track and position, from `GetPositionInfo`: `Track`, `RelTime` and `TrackDuration` (`H:MM:SS`), and
  `TrackURI`.
- What's allowed now, from `GetCurrentTransportActions`.
- `Play`, `Pause`, `Stop`, `Next` and `Previous`. To seek within a track: `Seek`, with unit `REL_TIME`
  and target `H:MM:SS`.

If `TrackURI` is one of our media URLs, the ids in it say which track is playing, even after the server
restarts. Compare the path, not the host. Anything else, such as a TV or another app, shows as playing
something else, with the title if there is one.

The speaker has the queue, so its buttons and the Sonos app can skip too. So we subscribe to its
events (GENA), and hear of a change in about 0.1 s:

- `SUBSCRIBE` at a service's `/Event` address names a callback, which the speaker calls with `NOTIFY`. The
  first event comes right away, and has every value. Later ones have only what changed.
- A subscription ends after the time we ask for, unless we renew it. A speaker also drops one if it can't
  deliver its events.
- `AVTransport` doesn't say the position, so ask for that once after each of its events. In between, work it
  out from the clock.
- A member of a group only has a volume to report. The rest is up to its leader.
- Until a speaker has reached our callback, poll every 2 seconds. After that, still look every 30 seconds.

## The media server

```
GET, HEAD  /api/v1/media/{library_id}/{track_id}/original.m4a
```

- **It needs the library's id.** Forks keep the ids of their tracks, so a track's id alone doesn't say
  which one it is.
- The last part says what to send. `original` is the file as it is. Later there could be others, such as
  `flac-48000.flac`. Whoever builds the URL chooses. Anything unknown is a 404.
- It ends in the file's real extension, in case a player goes by that. If it doesn't match the file, it's
  a 404.
- Send the MIME type that the queue promised: `audio/mp4` for `.m4a`. Don't let a library guess.
- `tower-http`'s `ServeFile`, behind its `fs` feature, does ranges, `HEAD` and `If-Modified-Since`.

It has no `Ctx`, so by the rules in [`pkg/api/CLAUDE.md`](pkg/api/CLAUDE.md) it's Weird. Mark it
`security(())`, keep it small, and assume that a stranger is calling:

- A library is a file that can come from somewhere else, so don't trust `track.path`. Refuse a path with
  `..` in it, and never serve anything outside `MEDIA_DIR`.
- An unknown library, track or file is the same 404. Don't say which, or log or return a path.
- Close the read transaction before sending the file.

**Accents.** Paths are stored in NFC, but the disk may spell them another way. macOS hides this and Linux
doesn't, so it can work in development and fail on the NAS. Follow "Finding a file" in
[`prototype/README.md`](prototype/README.md). `find` in `prototype/import_media.py` does this in Python.

## The address that speakers use

A speaker can't open `localhost`, or `.local` names as far as we know. Use an IP address in the URLs:

- By default, the server's own address on the way to that speaker: connect a UDP socket to it, which sends
  nothing, and read `local_addr()`.
- The port is the one people use, not the API's: 8080 in the container, and 3000 in `make dev`. The API
  itself only listens on `127.0.0.1:8000`. So this has to be a setting, such as `PUBLIC_PORT`.
- An optional `MEDIA_URL`, such as `http://192.168.1.10:8080`, overrides both.

Caddy and Vite both pass `/api` on. Check that ranges survive each of them.

## Setup

**Development on a Mac**

- Allow the terminal app in System Settings → Privacy & Security → Local Network. Without it, anything
  but Apple's own tools gets "No route to host". iTerm is allowed already.
- Run `make dev HOST=:: MEDIA_DIR=/Volumes/Music/AJGiTunes`, or speakers can't reach port 3000.
- The macOS firewall drops the speakers' answers to our server, so it finds none. Set `media_player.sonos.bootstrap_host`.

**The container**

- `docker run -p` puts it on Docker's own network, which multicast doesn't normally reach. The simplest
  fix is `--network host`. Then ports 8080 and 8000 have to be free on the NAS.
- The other way is `-p 8080:8080` with both that setting and `MEDIA_URL`, because the container only sees
  its own address.
- The README's `-p 127.0.0.1:8080:8080` can't work for this: speakers couldn't fetch anything. So it uses
  `--network host`.
