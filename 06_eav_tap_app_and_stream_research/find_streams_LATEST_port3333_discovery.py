#!/usr/bin/env python3
"""Find UniFi EAV-Bridge units and their audio streams.

Usage: find_streams.py <local-ip-on-the-bridge-subnet>

1. Discovery: send 8 zero bytes to 225.1.0.0:3333; each bridge answers to our
   UDP port 3334 with 296 bytes: u32 LE type (1=source, 2=receiver),
   state string at 8, hostname at 40. A source hostname ends in its channel.
2. Audio check: join 225.3.<ch//100>.<ch%100>:59300 and look for b"DS2I".
Only a list request and IGMP joins are sent; nothing on the bridges is changed.
"""
import math, re, select, socket, sys, time

IF = socket.inet_aton(sys.argv[1])
cstr = lambda b: b.split(b"\0")[0].decode("ascii", "replace")

def discover(tries=3, wait=0.5):
    rx = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); rx.bind(("", 3334))
    tx = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    tx.setsockopt(socket.IPPROTO_IP, socket.IP_MULTICAST_IF, IF)
    tx.setsockopt(socket.IPPROTO_IP, socket.IP_MULTICAST_TTL, 1)
    units = {}
    for _ in range(tries):
        tx.sendto(bytes(8), ("225.1.0.0", 3333)); end = time.time() + wait
        while (left := end - time.time()) > 0:
            if not select.select([rx], [], [], left)[0]: break
            d, a = rx.recvfrom(2048)
            if len(d) >= 104:
                units[a[0]] = (int.from_bytes(d[:4], "little"), cstr(d[8:40]), cstr(d[40:104]))
    rx.close(); tx.close()
    return units

def audio(group, secs=3):
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEPORT, 1); s.bind((group, 59300))
    s.setsockopt(socket.IPPROTO_IP, socket.IP_ADD_MEMBERSHIP, socket.inet_aton(group) + IF)
    n = peak = 0; src = set(); end = time.time() + secs
    while time.time() < end:
        if select.select([s], [], [], 0.2)[0]:
            d, a = s.recvfrom(2048)
            if d[:4] == b"DS2I":
                n += 1; src.add(a[0])
                peak = max([peak] + [abs(int.from_bytes(d[i:i+3], "little", signed=True)) for i in range(56, len(d), 4)])
    s.close()
    return n, src, peak

t = time.time(); units = discover()
print(f"{len(units)} bridges answered in {time.time()-t:.1f}s")
for ip, (kind, state, host) in sorted(units.items(), key=lambda u: (u[1][0], u[0])):
    line = f"{'source  ' if kind == 1 else 'receiver' if kind == 2 else kind} {ip:15} {state:12} {host}"
    m = re.search(r"-gateway(\d{4})$", host) if kind == 1 else None
    if m:
        ch = int(m[1]); g = f"225.3.{ch // 100}.{ch % 100}"; n, src, peak = audio(g)
        lvl = ("silent" if not peak else f"{20*math.log10(peak/8388608):.1f} dBFS peak") if n else "no audio packets"
        print(f"{line}  -> {g}:59300 from {','.join(src) or '-'}: {lvl}")
    else:
        print(line)
