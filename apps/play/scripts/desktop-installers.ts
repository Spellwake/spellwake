import { createHash } from "node:crypto";
import { basename, join } from "node:path";
import { z } from "zod";
import { verifiedSignature } from "./desktop-signature";
import { installerNames } from "./installer-links";

// The keys match the website. Keep the two Mac builds distinct even though
// both installers have the same extension.
const targets = {
  windowsX64: ["windows-x64", ".exe"],
  macArm64: ["macos-arm64", ".dmg"],
  macX64: ["macos-x64", ".dmg"],
  appImage: ["linux-x64", ".AppImage"],
  deb: ["linux-x64", ".deb"],
} as const;

const macDarkKeys = { macArm64: "macArm64Dark", macX64: "macX64Dark" } as const;

const updateTargets = {
  windowsX64: "windows-x86_64",
  macArm64: "darwin-aarch64",
  macX64: "darwin-x86_64",
  appImage: "linux-x86_64-appimage",
  deb: "linux-x86_64-deb",
} as const;

export function releaseVersion(tag: string, previous?: string) {
  const version = /^app-v(\d+\.\d+\.\d+)(?:-build-\d+-\d+)?$/.exec(tag)?.[1];
  if (!version || !Bun.semver.satisfies(version, ">=0.0.0"))
    throw new Error("Invalid desktop release tag.");
  if (previous && Bun.semver.order(version, releaseVersion(previous)) <= 0)
    throw new Error("Desktop updates require a higher application version.");
  return version;
}

async function fingerprint(stream: ReadableStream<Uint8Array>) {
  const hash = createHash("sha256");
  const reader = stream.getReader();
  let size = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    size += value.byteLength;
    hash.update(value);
  }
  return { size, digest: "sha256:" + hash.digest("hex") };
}

export async function desktopInstallers(root: string) {
  const files: { key: string; path: string; name: string; size: number; digest: string }[] = [];
  const names = new Set<string>();
  async function add(key: string, path: string) {
    const name = basename(path);
    if (
      !/^[A-Za-z0-9][A-Za-z0-9_.-]+$/.test(name) ||
      names.has(name.toLowerCase())
    ) {
      throw new Error(`Invalid or duplicate installer filename for ${key}.`);
    }
    names.add(name.toLowerCase());
    const fingerprinted = await fingerprint(Bun.file(path).stream());
    if (!fingerprinted.size) throw new Error(`Empty installer for ${key}.`);
    files.push({ key, path, name, ...fingerprinted });
  }
  let darkCount = 0;
  for (const [key, [platform, extension]] of Object.entries(targets)) {
    const cwd = join(root, "spellwake-" + platform);
    const matches = [
      ...new Bun.Glob("**/*" + extension).scanSync({ cwd, onlyFiles: true }),
    ];
    const standard = matches.filter((file) => !file.endsWith("-dark.dmg"));
    if (standard.length !== 1)
      throw new Error(`Expected exactly one installer for ${key}.`);
    const file = standard[0]!;
    await add(key, join(cwd, file));
    if ((key === "macArm64" || key === "macX64") && matches.length > 1) {
      const dark = file.replace(/\.dmg$/, "-dark.dmg");
      if (matches.length !== 2 || !matches.includes(dark))
        throw new Error(`Unexpected dark installer for ${key}.`);
      await add(macDarkKeys[key], join(cwd, dark));
      darkCount++;
    }
  }
  // Earlier published releases have no dark images. Never accept a partial pair.
  if (darkCount === 1) throw new Error("Missing dark installer for one Mac architecture.");
  return files;
}

export async function desktopRelease(
  root: string,
  tag: string,
  publicKey: string,
) {
  const version = releaseVersion(tag);
  const canonical = installerNames(version);
  const rawFiles = await desktopInstallers(root);
  const originalPaths = new Map(rawFiles.map((file) => [file.key, file.path]));
  const files: { key: string; path: string; name: string; size: number; digest: string }[] = [];
  for (const file of rawFiles) {
    const normalized =
      Object.hasOwn(canonical, file.key)
        ? canonical[file.key as keyof typeof canonical]
        : file.name;
    if (file.name !== normalized) {
      // Stage under the canonical cross-platform filename without altering bytes.
      const output = join(root, normalized);
      await Bun.write(output, Bun.file(file.path));
      files.push({ ...file, path: output, name: normalized });
    } else {
      files.push(file);
    }
  }
  const platforms: Record<string, { signature: string; url: string }> = {};
  for (const [key, target] of Object.entries(updateTargets)) {
    const file = files.find((f) => f.key === key)!;
    let signaturePath = originalPaths.get(key)!;
    let name = file.name;
    if (key === "macArm64" || key === "macX64") {
      const cwd = join(root, "spellwake-" + targets[key][0]);
      const matches = [
        ...new Bun.Glob("**/*.app.tar.gz").scanSync({ cwd, onlyFiles: true }),
      ];
      if (matches.length !== 1)
        throw new Error("Expected one update archive for " + key);
      signaturePath = join(cwd, matches[0]!);
      // Both Mac outputs have the same basename. Keep their original bytes intact.
      const arch = key === "macArm64" ? "arm64" : "x64";
      name = `Spellwake-${version}-macos-${arch}.app.tar.gz`;
      const output = join(root, name);
      await Bun.write(output, Bun.file(signaturePath));
      const hash = await fingerprint(Bun.file(output).stream());
      if (!hash.size) throw new Error("Empty Mac update archive.");
      files.push({ key: target, path: output, name, ...hash });
    }
    platforms[target] = {
      signature: await verifiedSignature(signaturePath, publicKey, version),
      url: `https://github.com/Spellwake/spellwake/releases/download/${tag}/${name}`,
    };
  }
  const name = "latest.json";
  const path = join(root, name);
  await Bun.write(path, JSON.stringify({ version, platforms }, null, 2));
  files.push({
    key: "manifest",
    path,
    name,
    ...(await fingerprint(Bun.file(path).stream())),
  });
  return files;
}

const assets = z.array(
  z.object({
    name: z.string(),
    state: z.literal("uploaded"),
    size: z.number().positive(),
    digest: z.string().regex(/^sha256:[0-9a-f]{64}$/),
    browser_download_url: z.string().optional(),
  }),
);

export function verifyUploadedInstallers(
  files: Awaited<ReturnType<typeof desktopInstallers>>,
  response: unknown,
) {
  const uploaded = assets.parse(response);
  if (uploaded.length !== files.length)
    throw new Error("Unexpected desktop asset count.");
  for (const file of files) {
    const asset = uploaded.find((item) => item.name === file.name);
    if (asset?.digest !== file.digest || asset.size !== file.size) {
      throw new Error(
        `Uploaded installer does not match the tested package for ${file.key}.`,
      );
    }
  }
  return uploaded;
}

/** Build the website's link map only after the selected draft goes public.
 * Compare the anonymous release response with the original CI packages. */
export async function publishedLinks(
  files: Awaited<ReturnType<typeof desktopInstallers>>,
  tag: string,
  request: (url: string, init: RequestInit) => Promise<Response> = fetch,
) {
  if (!/^[a-zA-Z0-9][\w.-]*$/.test(tag))
    throw new Error("Invalid release tag.");
  const response = await request(
    "https://api.github.com/repos/Spellwake/spellwake/releases/tags/" + tag,
    { redirect: "error", signal: AbortSignal.timeout(15_000) },
  );
  if (!response.ok) throw new Error("Release is unavailable to the public.");
  const release = z
    .object({
      draft: z.literal(false),
      tag_name: z.literal(tag),
      assets: z.unknown(),
    })
    .parse(await response.json());
  const uploaded = verifyUploadedInstallers(files, release.assets);
  const links: Record<string, string> = {};
  for (const file of files) {
    const url = `https://github.com/Spellwake/spellwake/releases/download/${tag}/${file.name}`;
    const asset = uploaded.find((item) => item.name === file.name);
    if (asset?.browser_download_url !== url)
      throw new Error(`Unexpected URL for ${file.key}.`);
    const result = await request(url, { signal: AbortSignal.timeout(300_000) });
    if (!result.ok || !result.body)
      throw new Error(`Public download failed for ${file.key}.`);
    const actual = await fingerprint(result.body);
    if (actual.digest !== file.digest || actual.size !== file.size)
      throw new Error(
        `Public download differs from the tested installer for ${file.key}.`,
      );
    if (Object.hasOwn(targets, file.key) || Object.values(macDarkKeys).some((key) => key === file.key))
      links[file.key] = url;
  }
  return links;
}

if (import.meta.main) {
  const root = process.argv[4] ?? "release-artifacts";
  const tag = process.argv[3] ?? "";
  if (process.argv[2] === "--draft")
    releaseVersion(tag, process.env.PREVIOUS_DESKTOP_TAG);
  const files = tag
    ? await desktopRelease(
        root,
        tag,
        process.env.SPELLWAKE_UPDATER_PUBLIC_KEY ?? "",
      )
    : await desktopInstallers(root);
  if (process.argv[2] === "--links") {
    console.log(
      JSON.stringify(await publishedLinks(files, process.argv[3] ?? "")),
    );
  } else if (process.argv[2] === "--verify") {
    verifyUploadedInstallers(files, await Bun.stdin.json());
    console.log("All GitHub artifact names, sizes and SHA-256 digests match.");
  } else {
    console.log(JSON.stringify(files));
  }
}
