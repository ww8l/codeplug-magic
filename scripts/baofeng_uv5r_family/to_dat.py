#!/usr/bin/env python3
"""Our UV-5R-family image -> the `.dat` file Baofeng's VIP programmers open (#168).

The UV-82C, UV-82HP and BF-F8HP programmers (BTECH's downloads) save and open a
`.dat` that is radio memory 0x0000..0x1E10 written as decimal text: each byte
as " %d ", 16 to a line, CRLF. Measured by saving a blank from the UV-82C
programmer; this writer reproduces that file byte for byte. The file carries no
aux block, so the power-on message and band limits are not in it.

Our image is CHIRP's `.img` layout (8-byte ident, then radio 0x0000..0x1800).
Channels and names come from one image and everything else from another, so a
single `.dat` shows the oracle's channel matrix and its settings pass together;
pass the same image twice to convert one image. 0x1800..0x1E10 is 0xFF, as in
the programmer's own blank.

    python3 to_dat.py <channels.bin> <settings.bin> <out.dat>
"""
import sys

DAT_LEN = 0x1E10


def read_dat(path):
    rows = [[int(x) for x in line.split()]
            for line in open(path, 'rb').read().decode('ascii').split('\r\n') if line.strip()]
    return bytes(v for row in rows for v in row)


def write_dat(body, path):
    out = ''.join(''.join(' %d ' % v for v in body[i:i + 16]) + '\r\n' for i in range(0, len(body), 16))
    open(path, 'wb').write(out.encode('ascii'))


def main():
    chans = open(sys.argv[1], 'rb').read()
    sets = open(sys.argv[2], 'rb').read()
    body = bytearray(sets[8:8 + 0x1800])
    body[0x0000:0x0800] = chans[8:8 + 0x0800]
    body[0x1000:0x1800] = chans[0x1008:0x1808]
    write_dat(bytes(body) + b'\xff' * (DAT_LEN - 0x1800), sys.argv[3])


if __name__ == '__main__':
    main()
