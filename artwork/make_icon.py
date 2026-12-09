"""Original ring-laptop artwork. Render a multi-size Windows ICO using only Python 3."""
from pathlib import Path
import math
import struct
import zlib

HERE = Path(__file__).resolve().parent
SIZES = (16, 20, 24, 32, 40, 48, 64, 96, 128, 256)


def rounded_box(x, y, cx, cy, hw, hh, radius):
    dx = abs(x - cx) - hw + radius
    dy = abs(y - cy) - hh + radius
    return math.hypot(max(0, dx), max(0, dy)) + min(max(dx, dy), 0) - radius


def ink(x, y, small):
    # The opening at the centre of the ring is transparent, not painted black.
    if y <= 193:
        d = rounded_box(x, y, 128, 112, 96, 80, 16)
        if d <= 0:
            r = math.hypot(x - 128, y - 110)
            if r < 38 - 3 * small:
                return (0, 0, 0, 0)
            if r <= 55:
                if r > 51.5 or r < 40 - 3 * small:
                    return (29, 100, 123, 255)
                t = max(0, min(1, .5 + (x - 128) / 180 + (y - 110) / 180))
                return (int(143 - 66*t), int(252 - 65*t), int(209 + 43*t), 255)
            if d > -2:
                return (27, 44, 60, 255)
            if d > -8 - small*2:
                t = (y - 32) / 160
                return (int(171-79*t), int(197-77*t), int(212-71*t), 255)
            glow = max(0, (73-r)/18)
            return (int(24+3*glow), int(38+20*glow), int(53+21*glow), 255)
    # Slightly flared palm rest with a bevel and a centred thumb notch.
    if 190 <= y < 220:
        left = 32 - min(20, (y-190)*.91) + max(0, (y-211)*1.1)
        if left <= x <= 256-left:
            if y > 211:
                return (43, 62, 79, 255)
            if abs(x-128) < 27 - (y-190)*.6 and y < 198:
                return (52, 79, 95, 255)
            v = (y-190)/21
            return (int(177-64*v), int(201-63*v), int(215-55*v), 255)
    return (0, 0, 0, 0)


def chunk(kind, data):
    return struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind + data))


def render(n):
    samples = 4
    step = 256 / n
    data = bytearray()
    for y in range(n):
        data.append(0)
        for x in range(n):
            red = green = blue = count = 0
            for j in range(samples):
                for i in range(samples):
                    r, g, b, a = ink((x+(i+.5)/samples)*step, (y+(j+.5)/samples)*step, n <= 32)
                    if a:
                        red += r; green += g; blue += b; count += 1
            data.extend((red//count, green//count, blue//count, round(255*count/samples**2)) if count else (0,0,0,0))
    return (b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB',n,n,8,6,0,0,0))
            + chunk(b'IDAT', zlib.compress(data,9)) + chunk(b'IEND', b''))


if __name__ == '__main__':
    images = [render(n) for n in SIZES]
    offset = 6 + 16 * len(images)
    header = bytearray(struct.pack('<HHH',0,1,len(images)))
    for n, image in zip(SIZES, images):
        header.extend(struct.pack('<BBBBHHII', n % 256,n % 256,0,0,1,32,len(image),offset))
        offset += len(image)
    (HERE/'ring-laptop.ico').write_bytes(header + b''.join(images))
    (HERE/'ring-laptop.png').write_bytes(images[-1])
