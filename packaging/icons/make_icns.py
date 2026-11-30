import struct, sys
# icns: 'icns' + total length, then entries of (type, length incl. 8-byte header, PNG data)
d = sys.argv[1]
entries = [("icp4", 16), ("icp5", 32), ("icp6", 64), ("ic07", 128), ("ic08", 256), ("ic09", 512), ("ic10", 1024)]
body = b""
for t, s in entries:
    png = open(f"{d}/rgdraw-{s}.png", "rb").read()
    body += t.encode() + struct.pack(">I", len(png) + 8) + png
open(f"{d}/rgdraw.icns", "wb").write(b"icns" + struct.pack(">I", len(body) + 8) + body)
