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
  c.fillStyle = dark ? "#202125" : "#f1f2f4";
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

  // Five CardFace loading frames form the shaft. Keep the head continuous
  // so that the direction is clear even at Finder's non-Retina scale.
  c.translate(mid, y);
  const arrow = new Path2D(`
    M 30 -26 C 30 -32 36 -34 40 -30
    L 66 -5 Q 71 0 66 5
    L 40 30 C 36 34 30 32 30 26 Z
  `);
  const cardCount = 5;
  const cardLeft = (index) => -70 + index * 20;
  for (let i = 0; i < cardCount; i++) arrow.roundRect(cardLeft(i), -13, 18, 26, 3);

  const face = c.createLinearGradient(0, -19, 0, 19);
  face.addColorStop(0, dark ? "#d3d5db" : "#545761");
  face.addColorStop(1, dark ? "#a6a9b2" : "#343640");
  c.fillStyle = face;
  c.fill(arrow);
  for (let i = 0; i < cardCount; i++) {
    const x = cardLeft(i) + 2;
    c.fillStyle = dark ? "#22263261" : "#ffffff51";
    c.fillRect(x, -11, 14, 1);
    c.fillRect(x, 3, 9, 1);
    c.fillRect(x, 6, 12, 1);
    c.fillRect(x, 9, 8, 1);
    c.fillStyle = dark ? "#22263242" : "#ffffff38";
    c.beginPath();
    c.roundRect(x, -8, 14, 9, 1);
    c.fill();
  }

  // One diagonal reflection crosses the frames, including their inner detail.
  // Finder displays one still frame of the sweep.
  const sheen = c.createLinearGradient(-53, -10, 11, 10);
  sheen.addColorStop(0, "#ffefd300");
  sheen.addColorStop(0.32, "#ffefd326");
  sheen.addColorStop(0.48, "#fff0cd68");
  sheen.addColorStop(0.55, "#fffaf0aa");
  sheen.addColorStop(0.65, "#ffe4b340");
  sheen.addColorStop(1, "#ffe4b300");
  c.fillStyle = sheen;
  c.fill(arrow);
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
