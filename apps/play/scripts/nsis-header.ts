import { readFile, writeFile } from "node:fs/promises";
import { inflateSync } from "node:zlib";

const PNG_SIGNATURE = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);

type RgbaImage = {
  width: number;
  height: number;
  data: Uint8Array;
};

function paeth(a: number, b: number, c: number): number {
  const p = a + b - c;
  const pa = Math.abs(p - a);
  const pb = Math.abs(p - b);
  const pc = Math.abs(p - c);
  if (pa <= pb && pa <= pc) return a;
  if (pb <= pc) return b;
  return c;
}

/** Decode an 8-bit non-interlaced RGB or RGBA PNG produced by `tauri icon`. */
export function decodePng(buffer: Buffer): RgbaImage {
  if (buffer.length < 8 || !buffer.subarray(0, 8).equals(PNG_SIGNATURE)) {
    throw new Error("Invalid PNG signature.");
  }
  let width = 0;
  let height = 0;
  let colorType = 0;
  const idatChunks: Buffer[] = [];
  let offset = 8;
  while (offset + 8 <= buffer.length) {
    const length = buffer.readUInt32BE(offset);
    const type = buffer.toString("ascii", offset + 4, offset + 8);
    const chunkStart = offset + 8;
    const chunkEnd = chunkStart + length;
    if (chunkEnd + 4 > buffer.length) throw new Error("Truncated PNG chunk.");
    if (type === "IHDR") {
      width = buffer.readUInt32BE(chunkStart);
      height = buffer.readUInt32BE(chunkStart + 4);
      const bitDepth = buffer[chunkStart + 8] ?? 0;
      colorType = buffer[chunkStart + 9] ?? 0;
      const interlace = buffer[chunkStart + 12] ?? 0;
      if (bitDepth !== 8 || (colorType !== 2 && colorType !== 6) || interlace !== 0) {
        throw new Error(`Unsupported PNG format (depth=${bitDepth}, color=${colorType}, interlace=${interlace}).`);
      }
    } else if (type === "IDAT") {
      idatChunks.push(buffer.subarray(chunkStart, chunkEnd));
    } else if (type === "IEND") {
      break;
    }
    offset = chunkEnd + 4;
  }
  if (!width || !height || !idatChunks.length) {
    throw new Error("Incomplete PNG data.");
  }
  const bpp = colorType === 6 ? 4 : 3;
  const stride = width * bpp;
  const inflated = inflateSync(Buffer.concat(idatChunks));
  const raw = new Uint8Array(height * stride);
  for (let y = 0; y < height; y++) {
    const rowStart = y * (stride + 1);
    const filter = inflated[rowStart] ?? 0;
    const outRow = y * stride;
    for (let x = 0; x < stride; x++) {
      const value = inflated[rowStart + 1 + x] ?? 0;
      const a = x >= bpp ? raw[outRow + x - bpp]! : 0;
      const b = y > 0 ? raw[outRow - stride + x]! : 0;
      const c = x >= bpp && y > 0 ? raw[outRow - stride + x - bpp]! : 0;
      let recon = value;
      if (filter === 1) recon = value + a;
      else if (filter === 2) recon = value + b;
      else if (filter === 3) recon = value + ((a + b) >> 1);
      else if (filter === 4) recon = value + paeth(a, b, c);
      else if (filter !== 0) throw new Error(`Unsupported PNG filter ${filter}.`);
      raw[outRow + x] = recon & 0xff;
    }
  }
  const rgba = new Uint8Array(width * height * 4);
  if (bpp === 4) {
    rgba.set(raw);
  } else {
    for (let i = 0, j = 0; i < raw.length; i += 3, j += 4) {
      rgba[j] = raw[i]!;
      rgba[j + 1] = raw[i + 1]!;
      rgba[j + 2] = raw[i + 2]!;
      rgba[j + 3] = 255;
    }
  }
  return { width, height, data: rgba };
}

function createBmpCanvas(width: number, height: number) {
  const rowBytes = Math.ceil((width * 3) / 4) * 4;
  const pixelBytes = rowBytes * height;
  const headerSize = 54;
  const bmp = Buffer.alloc(headerSize + pixelBytes);
  bmp.write("BM", 0, "ascii");
  bmp.writeUInt32LE(headerSize + pixelBytes, 2);
  bmp.writeUInt32LE(headerSize, 10);
  bmp.writeUInt32LE(40, 14);
  bmp.writeInt32LE(width, 18);
  bmp.writeInt32LE(height, 22);
  bmp.writeUInt16LE(1, 26);
  bmp.writeUInt16LE(24, 28);
  bmp.writeUInt32LE(0, 30);
  bmp.writeUInt32LE(pixelBytes, 34);
  bmp.writeInt32LE(2835, 38);
  bmp.writeInt32LE(2835, 42);
  return { bmp, rowBytes, headerSize };
}

function compositeIcon(
  bmp: Buffer,
  rowBytes: number,
  headerSize: number,
  canvasHeight: number,
  icon: RgbaImage,
  dstX0: number,
  dstY0: number,
  iconSize: number,
): void {
  const scaleX = icon.width / iconSize;
  const scaleY = icon.height / iconSize;
  for (let iy = 0; iy < iconSize; iy++) {
    const sy0 = Math.floor(iy * scaleY);
    const sy1 = Math.max(sy0 + 1, Math.min(icon.height, Math.ceil((iy + 1) * scaleY)));
    const bmpRow = headerSize + (canvasHeight - 1 - (dstY0 + iy)) * rowBytes;

    for (let ix = 0; ix < iconSize; ix++) {
      const sx0 = Math.floor(ix * scaleX);
      const sx1 = Math.max(sx0 + 1, Math.min(icon.width, Math.ceil((ix + 1) * scaleX)));

      // Box-filter with premultiplied alpha so antialiased rounded edges stay smooth.
      let rSum = 0;
      let gSum = 0;
      let bSum = 0;
      let aSum = 0;
      let count = 0;
      for (let sy = sy0; sy < sy1; sy++) {
        for (let sx = sx0; sx < sx1; sx++) {
          const idx = (sy * icon.width + sx) * 4;
          const a = icon.data[idx + 3]! / 255;
          rSum += icon.data[idx]! * a;
          gSum += icon.data[idx + 1]! * a;
          bSum += icon.data[idx + 2]! * a;
          aSum += a;
          count++;
        }
      }
      const alpha = aSum / count;
      const px = bmpRow + (dstX0 + ix) * 3;
      const bgB = bmp[px]!;
      const bgG = bmp[px + 1]!;
      const bgR = bmp[px + 2]!;
      const r = Math.round(rSum / count + bgR * (1 - alpha));
      const g = Math.round(gSum / count + bgG * (1 - alpha));
      const b = Math.round(bSum / count + bgB * (1 - alpha));

      bmp[px] = Math.min(255, Math.max(0, b));
      bmp[px + 1] = Math.min(255, Math.max(0, g));
      bmp[px + 2] = Math.min(255, Math.max(0, r));
    }
  }
}

/**
 * Render a 150x57 24-bit Windows BMP for the NSIS MUI2 header bar, placing the
 * downsampled Spellwake icon cleanly on the right against the native white bar.
 */
export function buildNsisHeaderBmp(
  icon: RgbaImage,
  width = 150,
  height = 57,
): Buffer {
  const iconSize = 45;
  const padRight = 10;
  const dstX0 = width - padRight - iconSize;
  const dstY0 = Math.floor((height - iconSize) / 2);
  const { bmp, rowBytes, headerSize } = createBmpCanvas(width, height);
  // Fill with white to blend seamlessly into the NSIS MUI2 header bar.
  bmp.fill(255, headerSize);
  compositeIcon(bmp, rowBytes, headerSize, height, icon, dstX0, dstY0, iconSize);
  return bmp;
}

/**
 * Render a 164x314 24-bit Windows BMP for the NSIS Welcome/Finish sidebar
 * (used in `/WIZARD` mode), using Spellwake's smoked-obsidian gradient and mark.
 */
export function buildNsisSidebarBmp(
  icon: RgbaImage,
  width = 164,
  height = 314,
): Buffer {
  const { bmp, rowBytes, headerSize } = createBmpCanvas(width, height);
  for (let y = 0; y < height; y++) {
    const t = y / (height - 1);
    const r = Math.round(31 * (1 - t) + 13 * t);
    const g = Math.round(34 * (1 - t) + 15 * t);
    const b = Math.round(41 * (1 - t) + 20 * t);
    const bmpRow = headerSize + (height - 1 - y) * rowBytes;
    for (let x = 0; x < width; x++) {
      const px = bmpRow + x * 3;
      if (x === width - 1) {
        // Subtle warm-gold edge hairline separating the dark sidebar from the page.
        bmp[px] = 106;
        bmp[px + 1] = 168;
        bmp[px + 2] = 201;
      } else {
        bmp[px] = b;
        bmp[px + 1] = g;
        bmp[px + 2] = r;
      }
    }
  }
  const iconSize = 96;
  const dstX0 = Math.floor((width - iconSize) / 2);
  const dstY0 = 56;
  compositeIcon(bmp, rowBytes, headerSize, height, icon, dstX0, dstY0, iconSize);
  return bmp;
}

export async function writeNsisHeaderBmp(
  sourcePngPath: string,
  outputBmpPath: string,
): Promise<void> {
  const png = await readFile(sourcePngPath);
  const decoded = decodePng(png);
  await writeFile(outputBmpPath, buildNsisHeaderBmp(decoded));
}

export async function writeNsisSidebarBmp(
  sourcePngPath: string,
  outputBmpPath: string,
): Promise<void> {
  const png = await readFile(sourcePngPath);
  const decoded = decodePng(png);
  await writeFile(outputBmpPath, buildNsisSidebarBmp(decoded));
}
