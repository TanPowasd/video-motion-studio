import type { FlowCue } from '../../core/flow-schema.js';

export function parseWavDurationSeconds(bytes: Uint8Array): {
  durationSeconds?: number;
  sampleRate?: number;
  channels?: number;
} {
  if (bytes.length < 44) return {};
  const ascii = (start: number, len: number) =>
    String.fromCharCode(...bytes.subarray(start, start + len));
  if (ascii(0, 4) !== 'RIFF' || ascii(8, 4) !== 'WAVE') return {};

  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let offset = 12;
  let byteRate = 0;
  let sampleRate = 0;
  let channels = 0;
  let dataBytes = 0;

  while (offset + 8 <= bytes.length) {
    const chunkId = ascii(offset, 4);
    const chunkSize = view.getUint32(offset + 4, true);
    const bodyStart = offset + 8;
    if (chunkId === 'fmt ' && bodyStart + 16 <= bytes.length) {
      channels = view.getUint16(bodyStart + 2, true);
      sampleRate = view.getUint32(bodyStart + 4, true);
      byteRate = view.getUint32(bodyStart + 8, true);
    } else if (chunkId === 'data') {
      dataBytes = Math.min(chunkSize, bytes.length - bodyStart);
      break;
    }
    offset = bodyStart + chunkSize + (chunkSize % 2);
  }

  if (byteRate > 0 && dataBytes > 0) {
    return {
      durationSeconds: Number((dataBytes / byteRate).toFixed(4)),
      sampleRate,
      channels,
    };
  }
  return {};
}

export function parsePngDimensions(bytes: Uint8Array): { width?: number; height?: number } {
  if (
    bytes.length < 24 ||
    bytes[0] !== 0x89 ||
    bytes[1] !== 0x50 ||
    bytes[2] !== 0x4e ||
    bytes[3] !== 0x47
  ) {
    return {};
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  return {
    width: view.getUint32(16, false),
    height: view.getUint32(20, false),
  };
}

/** Zero-dependency ISO BMFF (`mp4`/`mov`) `moov -> mvhd` header parser for exact video duration. */
export function parseMp4DurationSeconds(bytes: Uint8Array): { durationSeconds?: number } {
  if (bytes.length < 32) return {};
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const boxType = (off: number) =>
    String.fromCharCode(bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]);

  let offset = 0;
  while (offset + 8 <= bytes.length) {
    let size = view.getUint32(offset, false);
    const type = boxType(offset + 4);
    let headerSize = 8;
    if (size === 1) {
      if (offset + 16 > bytes.length) break;
      size = Number(view.getBigUint64(offset + 8, false));
      headerSize = 16;
    } else if (size === 0) {
      size = bytes.length - offset;
    }
    if (size < headerSize || offset + size > bytes.length) break;

    if (type === 'moov') {
      let inner = offset + headerSize;
      const moovEnd = offset + size;
      while (inner + 8 <= moovEnd) {
        let cSize = view.getUint32(inner, false);
        const cType = boxType(inner + 4);
        let cHeader = 8;
        if (cSize === 1) {
          if (inner + 16 > moovEnd) break;
          cSize = Number(view.getBigUint64(inner + 8, false));
          cHeader = 16;
        } else if (cSize === 0) {
          cSize = moovEnd - inner;
        }
        if (cSize < cHeader || inner + cSize > moovEnd) break;
        if (cType === 'mvhd') {
          const body = inner + cHeader;
          if (body + 20 <= moovEnd) {
            const version = bytes[body];
            if (version === 1 && body + 32 <= moovEnd) {
              const timescale = view.getUint32(body + 20, false);
              const duration = Number(view.getBigUint64(body + 24, false));
              if (timescale > 0 && duration > 0) {
                return { durationSeconds: Number((duration / timescale).toFixed(4)) };
              }
            } else if (version === 0 && body + 20 <= moovEnd) {
              const timescale = view.getUint32(body + 12, false);
              const duration = view.getUint32(body + 16, false);
              if (timescale > 0 && duration > 0) {
                return { durationSeconds: Number((duration / timescale).toFixed(4)) };
              }
            }
          }
          break;
        }
        inner += cSize;
      }
      break;
    }
    offset += size;
  }
  return {};
}

export function synthesizeProportionalCues(text: string, totalSeconds: number): FlowCue[] {
  const clean = text.trim();
  if (!clean || totalSeconds <= 0) return [];
  const rawClauses = clean
    .split(/(?<=[。！？!?；;\n，,、])/)
    .map((s) => s.trim().replace(/[，,、。；;]$/, ''))
    .filter(Boolean);
  if (rawClauses.length <= 1) {
    return [{ text: clean, start: 0, end: Number(totalSeconds.toFixed(3)) }];
  }
  const weights = rawClauses.map((c) => Math.max(1, [...c].length));
  const totalWeight = weights.reduce((a, b) => a + b, 0);
  let cursor = 0;
  return rawClauses.map((clause, idx) => {
    const start = Number(cursor.toFixed(3));
    const span = (weights[idx] / totalWeight) * totalSeconds;
    cursor += span;
    const end =
      idx === rawClauses.length - 1
        ? Number(totalSeconds.toFixed(3))
        : Number(Math.min(totalSeconds, cursor).toFixed(3));
    return { text: clause, start, end: Math.max(Number((start + 0.04).toFixed(3)), end) };
  });
}
