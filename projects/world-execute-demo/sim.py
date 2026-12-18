"""Pure-stdlib PythonLayer procedural fractal & scanline cyber accent.

Executed deterministically over Vmotion's memmap2 shared-memory bridge when the
workspace is trusted and `enableEscapeHatches` is toggled on.
Zero external packages required (uses only Python stdlib `math`).
"""

import math


def render_frame(buf, width, height, frame, seconds, audio, params):
    """Write an RGBA8 deterministic Julia-interference + scanline HUD overlay into `buf`."""
    mode = str(params.get("mode", "cyan"))
    beat = float(audio.get("beatPulse", params.get("beat", 0.0)) or 0.0)
    bass = float(audio.get("bass", 0.0) or 0.0)
    is_crimson = mode == "crimson"

    # Palette in sRGB [0..255]
    if is_crimson:
        pr, pg, pb = 255.0, 38.0, 92.0
        sr, sg, sb = 255.0, 150.0, 185.0
    else:
        pr, pg, pb = 34.0, 211.0, 238.0
        sr, sg, sb = 165.0, 243.0, 252.0

    # Orbiting Julia constant driven strictly by deterministic `seconds`
    angle = seconds * 0.85
    cx = -0.745 + 0.14 * math.cos(angle)
    cy = 0.186 + 0.12 * math.sin(angle * 1.3)
    inv_w = 2.6 / max(width, 1)
    inv_h = 1.7 / max(height, 1)
    half_w = width * 0.5
    half_h = height * 0.5
    scan_y = int((seconds * 95.0) % max(height, 1))
    pulse_boost = 1.0 + beat * 0.45 + bass * 0.35

    out = bytearray(width * height * 4)
    idx = 0
    max_iter = 14

    for y in range(height):
        zy0 = (y - half_h) * inv_h
        scan_band = 1.0 if abs(y - scan_y) <= 2 else (0.72 if (y & 1) == 0 else 1.0)
        border_y = y < 2 or y >= height - 2
        for x in range(width):
            border = border_y or x < 2 or x >= width - 2
            if border:
                out[idx] = int(min(255, pr))
                out[idx + 1] = int(min(255, pg))
                out[idx + 2] = int(min(255, pb))
                out[idx + 3] = 220
                idx += 4
                continue

            zx = (x - half_w) * inv_w
            zy = zy0
            it = 0
            while it < max_iter and (zx * zx + zy * zy) < 4.0:
                nxt = zx * zx - zy * zy + cx
                zy = 2.0 * zx * zy + cy
                zx = nxt
                it += 1

            # Edge glow around the Julia boundary
            if it < max_iter:
                t = it / float(max_iter)
                glow = (t * t) * scan_band * pulse_boost
                r = int(min(255, (pr * (1.0 - t) + sr * t) * glow))
                g = int(min(255, (pg * (1.0 - t) + sg * t) * glow))
                b = int(min(255, (pb * (1.0 - t) + sb * t) * glow))
                a = int(min(235, 36 + glow * 190.0))
            else:
                r = int(pr * 0.08)
                g = int(pg * 0.10)
                b = int(pb * 0.14)
                a = 150

            out[idx] = r
            out[idx + 1] = g
            out[idx + 2] = b
            out[idx + 3] = a
            idx += 4

    buf[: len(out)] = out
