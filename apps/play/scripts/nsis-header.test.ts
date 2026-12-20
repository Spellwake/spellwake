import { expect, test } from "bun:test";
import { deflateSync } from "node:zlib";
import { buildNsisHeaderBmp, buildNsisSidebarBmp, decodePng } from "./nsis-header";

function makeSolidPng(width: number, height: number, rgba: [number, number, number, number]): Buffer {
  const crcTable = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    crcTable[n] = c >>> 0;
  }
  const crc32 = (buf: Buffer) => {
    let c = 0xffffffff;
    for (const byte of buf) c = crcTable[(c ^ byte) & 0xff]! ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  };
  const chunk = (type: string, data: Buffer) => {
    const out = Buffer.alloc(12 + data.length);
    out.writeUInt32BE(data.length, 0);
    out.write(type, 4, "ascii");
    data.copy(out, 8);
    out.writeUInt32BE(crc32(out.subarray(4, 8 + data.length)), 8 + data.length);
    return out;
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8;
  ihdr[9] = 6; // RGBA
  const raw = Buffer.alloc(height * (1 + width * 4));
  for (let y = 0; y < height; y++) {
    const row = y * (1 + width * 4);
    raw[row] = 0;
    for (let x = 0; x < width; x++) {
      const px = row + 1 + x * 4;
      raw[px] = rgba[0];
      raw[px + 1] = rgba[1];
      raw[px + 2] = rgba[2];
      raw[px + 3] = rgba[3];
    }
  }
  return Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk("IHDR", ihdr),
    chunk("IDAT", deflateSync(raw)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

test("decodes RGBA PNG and renders a valid 150x57 24-bit NSIS header BMP", () => {
  const png = makeSolidPng(128, 128, [32, 34, 40, 255]);
  const decoded = decodePng(png);
  expect(decoded.width).toBe(128);
  expect(decoded.height).toBe(128);
  expect(decoded.data[0]).toBe(32);
  expect(decoded.data[3]).toBe(255);

  const bmp = buildNsisHeaderBmp(decoded);
  expect(bmp.toString("ascii", 0, 2)).toBe("BM");
  expect(bmp.readInt32LE(18)).toBe(150);
  expect(bmp.readInt32LE(22)).toBe(57);
  expect(bmp.readUInt16LE(28)).toBe(24);
  // Left margin stays white to blend into the NSIS header bar.
  const rowBytes = Math.ceil((150 * 3) / 4) * 4;
  expect(bmp.length).toBe(54 + rowBytes * 57);
  const topLeft = 54 + 56 * rowBytes;
  expect([bmp[topLeft], bmp[topLeft + 1], bmp[topLeft + 2]]).toEqual([255, 255, 255]);
  // Right-aligned icon area carries the composited icon color (BGR).
  const iconCenter = 54 + 28 * rowBytes + 118 * 3;
  expect([bmp[iconCenter], bmp[iconCenter + 1], bmp[iconCenter + 2]]).toEqual([40, 34, 32]);

  const sidebar = buildNsisSidebarBmp(decoded);
  expect(sidebar.toString("ascii", 0, 2)).toBe("BM");
  expect(sidebar.readInt32LE(18)).toBe(164);
  expect(sidebar.readInt32LE(22)).toBe(314);
  expect(sidebar.readUInt16LE(28)).toBe(24);
  const sidebarRow = Math.ceil((164 * 3) / 4) * 4;
  expect(sidebar.length).toBe(54 + sidebarRow * 314);
  // Rightmost 1px edge uses the warm-gold hairline (BGR).
  const edge = 54 + 100 * sidebarRow + 163 * 3;
  expect([sidebar[edge], sidebar[edge + 1], sidebar[edge + 2]]).toEqual([106, 168, 201]);
});
