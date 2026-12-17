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
  const { document, FontFace } = globalThis;
  const { width, height, positions, iconSize } = layout;
  const [left, y] = positions["Spellwake.app"];
  const [right] = positions.Applications;
  const mid = (left + right) / 2;
  const canvas = document.createElement("canvas");
  canvas.width = width * scale;
  canvas.height = height * scale;
  const c = canvas.getContext("2d");
  c.scale(scale, scale);
  const background = dark ? "#202125" : "#f1f2f4";
  c.fillStyle = background;
  c.fillRect(0, 0, width, height);
  const inset = 14.5;
  c.strokeStyle = dark ? "#48494f" : "#cdced2";
  c.beginPath();
  c.roundRect(inset, inset, width - 2 * inset, height - 2 * inset, 12);
  c.stroke();

  for (const [index, family] of ["Lora", "Albert"].entries()) {
    const face = new FontFace(family, `url(data:font/woff2;base64,${fonts[index]})`, { weight: "400 700" });
    document.fonts.add(await face.load());
  }
  c.textAlign = "center";
  c.fillStyle = dark ? "#ffffff" : "#222328";
  c.font = "550 35px Lora";
  c.fillText("Install Spellwake", mid, 99);
  c.font = "500 17px Albert";
  c.fillStyle = dark ? "#ffffff" : "#51535b";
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

  // Keep the loading frames readable at Finder's non-Retina scale.
  c.translate(mid, y);
  const face = c.createLinearGradient(0, -11, 0, 11);
  face.addColorStop(0, dark ? "#d3d5db" : "#545761");
  face.addColorStop(1, dark ? "#a6a9b2" : "#343640");
  function card(x, offset, angle = 0, w = 16, h = 22) {
    c.save();
    c.translate(x, offset);
    c.rotate(angle);
    c.scale(w / 16, h / 22);
    c.beginPath();
    c.roundRect(-8, -11, 16, 22, 2);
    c.lineWidth = 4;
    c.strokeStyle = background;
    c.stroke();
    c.fillStyle = face;
    c.fill();
    c.fillStyle = dark ? "#22263261" : "#ffffff51";
    c.fillRect(-6, -9, 12, 1);
    c.fillRect(-6, 3, 8, 1);
    c.fillRect(-6, 5, 11, 1);
    c.fillRect(-6, 7, 7, 1);
    c.fillStyle = dark ? "#22263242" : "#ffffff38";
    c.fillRect(-6, -7, 12, 8);
    c.restore();
  }

  for (let i = 0; i < 6; i++) card(-64 + i * 18, 0);
  // Two mirrored rows meet under a slightly wider card at the point.
  const turn = Math.PI / 4;
  for (const side of [-1, 1]) {
    for (let step = 3; step > 0; step--) {
      const distance = step * 13;
      card(60 - distance, side * (distance + 1), -side * turn);
    }
  }
  card(60, 0, turn, 18, 20);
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
