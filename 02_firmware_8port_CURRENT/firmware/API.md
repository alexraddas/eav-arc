# HTTP API

For home control systems. The main board answers on port 80 with JSON. From firmware 0.3; the CEC
parts need 0.3 on the port's Zero too.

**There is no password.** Anyone who can reach the board can use it, so keep it on a network you trust.

Find the board with mDNS: service `_eav-arc._udp`, name `eav-arc-xxxx.local`, TXT entry `api=80`.

| Request | What it does |
|---|---|
| `GET /api/v1/status` | The board and all eight ports |
| `GET /api/v1/ports/N` | One port, 1 to 8 |
| `PUT /api/v1/ports/N` | Change `channel`, `delay_ms` or `source` |
| `POST /api/v1/ports/N/cec` | Send the amp a CEC command |
| `POST /api/v1/ports/N/replug` | Drop hot plug for a second, as if the HDMI cable were pulled |
| `GET /api/v1/bridges` | EAV-Bridges on the board's network (takes 1.5 s) |
| `POST /api/v1/save` | Keep channels and delays after a restart. Mutes every port for about 50 ms |

`PUT` and `POST` need `Content-Type: application/json`, which also stops web pages from sending
them behind your back. Two requests are served at a time; a third connection is refused, so try
again. Asking for the status every second or two is fine.

## A port

```json
{"port":1,"fitted":true,"channel":3,"streaming":true,"delay_ms":0,"source":"link",
 "amp_connected":true,"amp_answered":true,"arc":true,"link_locked":true,"underruns":0,
 "volume":17,"muted":false}
```

| Field | Meaning |
|---|---|
| `fitted` | A Zero answers in this port |
| `channel` | Bridge channel it plays, 0 = off |
| `streaming` | Audio is arriving on that channel |
| `delay_ms` | Extra delay, 0 to 500 |
| `source` | `link` (normal), `tone` (test tone) or `silence`; `none` if not fitted |
| `amp_connected` | The amp's 5 V is there |
| `amp_answered` | The amp has spoken CEC |
| `arc` | The amp has turned ARC on |
| `underruns` | Times the audio ran dry since the start |
| `volume`, `muted` | What the amp last reported, 0 to 100; `null` if it hasn't |

Change it with any of these fields. A new channel takes up to half a second:

```
curl -X PUT -H 'Content-Type: application/json' -d '{"channel":3}' http://BOARD/api/v1/ports/1
```

## CEC

By name:

```
curl -X POST -H 'Content-Type: application/json' -d '{"command":"volume_up"}' http://BOARD/api/v1/ports/1/cec
{"result":"ack","reply":"50 7A 11"}
```

`volume_up`, `volume_down`, `mute_on`, `mute_off`, `mute_toggle`, `power_on`, `power_off`, `standby`,
`play`, `pause`, `stop`, `next`, `previous`, `arc_on`, `arc_off`. What an amp does with them is up to
the amp. Tried on a Sonos Amp: volume (2 points a press) and mute.

Or any message, as opcode and arguments in hex. `to` is the CEC address, 5 (audio system) if left out:

```
-d '{"data":"8F"}'              Give Device Power Status
-d '{"data":"46","to":5}'       Give OSD Name
```

`result` is `ack`, `no_answer` (nobody at that address) or `failed` (the line was busy); `arc_on` and
`arc_off` answer `requested`. `reply` is the first thing that came back within a second, header byte
first, or `null`. A key press (`44 xx`) is always followed by its release.

## Errors

`{"error":"..."}` with 400 (bad request), 404, 405, 409 (nothing connected, or busy with an update),
413, 415 (wrong content type), 431, 500 or 504 (the port didn't answer).
