import { Buffer } from "node:buffer";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { join } from "node:path";
import process from "node:process";
import { URL } from "node:url";
import { chromium } from "@playwright/test";

const layout = JSON.parse(await readFile(new URL("./layout.json", import.meta.url), "utf8"));
const output = process.argv[2];
if (!output) throw new Error("Pass the installer artwork output directory");
await mkdir(output, { recursive: true });
const fonts = await Promise.all(
  ["lora", "albert-sans"].map(async (name) =>
    (await readFile(new URL(`../../public/fonts/${name}.woff2`, import.meta.url))).toString("base64"),
  ),
);

async function paint({ layout, fonts, scale, dark }) {
  const { document, FontFace, Path2D } = globalThis;
  const { width, height, positions, iconSize } = layout;
  const [left, y] = positions["Spellwake.app"];
  const [right] = positions.Applications;
  const mid = (left + right) / 2;
  const canvas = document.createElement("canvas");
  canvas.width = width * scale;
  canvas.height = height * scale;
  const c = canvas.getContext("2d");
  c.scale(scale, scale);
  c.fillStyle = dark ? "#18191e" : "#f9f6ef";
  c.fillRect(0, 0, width, height);
  const inset = 14.5;
  c.strokeStyle = dark ? "#655841" : "#d7c6a8";
  c.beginPath();
  c.roundRect(inset, inset, width - 2 * inset, height - 2 * inset, 12);
  c.stroke();

  for (const [index, family] of ["Lora", "Albert"].entries()) {
    const face = new FontFace(family, `url(data:font/woff2;base64,${fonts[index]})`, { weight: "400 700" });
    document.fonts.add(await face.load());
  }
  c.textAlign = "center";
  c.fillStyle = dark ? "#ffffff" : "#262321";
  c.font = "550 35px Lora";
  c.fillText("Install Spellwake", mid, 99);
  c.font = "500 17px Albert";
  c.fillStyle = dark ? "#ffffff" : "#59534b";
  c.fillText("Drag Spellwake to Applications", mid, 133);

  // Finder draws black filenames over custom backgrounds, even in Dark Mode.
  if (dark) {
    c.fillStyle = "#adaeb3";
    for (const x of [left, right]) {
      c.beginPath();
      c.roundRect(x - 72, y + iconSize / 2 - 2, 144, 32, 9);
      c.fill();
    }
  }

  // Keep the title, art, type and rules of CardFace's loading frame legible
  // in fourteen points. The stepped rows leave both Finder icons unobstructed.
  const body = c.createLinearGradient(0, 0, 14, 20);
  body.addColorStop(0, dark ? "#ffffff" : "#383a44");
  body.addColorStop(1, dark ? "#e9e7e3" : "#12141b");
  const art = c.createLinearGradient(2, 4, 12, 12);
  art.addColorStop(0, dark ? "#a3a1a0" : "#6b6a6b");
  art.addColorStop(1, dark ? "#cfcfcf" : "#3c3e48");
  const line = dark ? "#97979b" : "#6a6b72";
  const cards = new Path2D();
  function card(column, row) {
    const x = mid - 83 + column * 17;
    const top = y - 10 + row * 23;
    cards.roundRect(x, top, 14, 20, 2);
    c.save();
    c.translate(x, top);
    c.fillStyle = body;
    c.beginPath();
    c.roundRect(0, 0, 14, 20, 2);
    c.fill();
    c.fillStyle = art;
    c.fillRect(2, 4, 10, 8);
    c.fillStyle = line;
    c.fillRect(2, 2, 10, 1);
    c.fillRect(2, 13, 7, 1);
    c.fillRect(2, 15, 9, 1);
    c.fillRect(2, 17, 6, 1);
    c.restore();
  }
  for (let col = 0; col < 10; col++) card(col, 0);
  for (const row of [-2, -1, 1, 2]) {
    card(8 - Math.abs(row), row);
    card(9 - Math.abs(row), row);
  }
  // Finder displays a still image. Capture one frame of the diagonal sheen.
  const sheen = c.createLinearGradient(mid - 42, y - 8, mid + 2, y + 8);
  sheen.addColorStop(0, "#ffcc7800");
  sheen.addColorStop(0.5, dark ? "#ffbc55a0" : "#ffd07a99");
  sheen.addColorStop(1, "#ffcc7800");
  c.fillStyle = sheen;
  c.fill(cards);
  return canvas.toDataURL().split(",")[1];
}

const browser = await chromium.launch(process.platform === "win32" ? { channel: "msedge" } : {});
try {
  const page = await browser.newPage();
  for (const dark of [false, true]) {
    for (const scale of [1, 2]) {
      const png = await page.evaluate(paint, { layout, fonts, scale, dark });
      const name = `spellwake${dark ? "-dark" : ""}${scale === 2 ? "@2x" : ""}.png`;
      await writeFile(join(output, name), Buffer.from(png, "base64"));
    }
  }
} finally {
  await browser.close();
}
