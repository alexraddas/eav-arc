#!/usr/bin/env python3
"""Find UniFi EAV-Bridge audio streams by listening (sends nothing but IGMP joins).

Usage: find_streams.py <local-ip-on-the-bridge-subnet> [highest-channel]
Audio:      225.3.<ch//100>.<ch%100>:59300, payload starts with b"DS2I"
Keepalives: same group, port 59003, sent by the source and its receivers
"""
import math, select, socket, struct, sys, time

IF = sys.argv[1]
TOP = int(sys.argv[2]) if len(sys.argv) > 2 else 20

def join(group, port):
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEPORT, 1)
    s.bind((group, port))
    s.setsockopt(socket.IPPROTO_IP, socket.IP_ADD_MEMBERSHIP,
                 socket.inet_aton(group) + socket.inet_aton(IF))
    return s

t0 = time.time(); found = 0
for ch in range(TOP + 1):
    g = f"225.3.{ch // 100}.{ch % 100}"
    a, k = join(g, 59300), join(g, 59003)
    src, members, peak, hdr, n = set(), set(), 0, b"", 0
    end = time.time() + 1.5
    while time.time() < end:
        for s in select.select([a, k], [], [], 0.2)[0]:
            d, addr = s.recvfrom(2048)
            if s is k:
                members.add(addr[0])
            elif d[:4] == b"DS2I":
                if not src: end = time.time() + 4      # real stream: listen longer
                src.add(addr[0]); hdr = d[32:37]; n += 1
                peak = max([peak] + [abs(int.from_bytes(d[i:i+3], "little", signed=True)) for i in range(56, len(d), 4)])
    a.close(); k.close()
    if src or members:
        found += bool(src)
        lvl = f"{20*math.log10(peak/8388608):.1f} dBFS peak" if peak else "digital silence"
        print(f"channel {ch}: {g}:59300 source={','.join(src) or 'none'} receivers={','.join(sorted(members-src)) or '?'} "
              f"header={hdr.hex()} packets={n} level={lvl}", flush=True)
print(f"{found} audio stream(s), channels 0-{TOP} scanned in {time.time()-t0:.0f}s")
