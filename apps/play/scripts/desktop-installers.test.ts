import { expect, test } from "bun:test";
import { createHash } from "node:crypto";
import { mkdtemp, rm, writeFile, mkdir } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";
import {
  desktopInstallers,
  desktopRelease,
  releaseVersion,
  publishedLinks,
  verifyUploadedInstallers,
} from "./desktop-installers";
import { missingUploads } from "./publish-desktop";
import { installerLinks } from "./installer-links";
import { nativeSecurityOverlay } from "./native-config";

test("only configured packages get separate download and install capabilities", () => {
  const args = ["connect-src 'self'", null, "http://localhost:6204"] as const;
  expect(nativeSecurityOverlay(...args).app.security.capabilities).toEqual([
    "main",
  ]);
  const overlay = nativeSecurityOverlay(...args, undefined, "test-key");
  expect(overlay.plugins?.updater.requireSignedVersion).toBe(true);
  expect(overlay.bundle?.createUpdaterArtifacts).toBe(true);
  expect(JSON.stringify(overlay)).toContain("updater:allow-download");
  expect(JSON.stringify(overlay)).toContain("updater:allow-install");
  expect(JSON.stringify(overlay)).not.toContain("allow-download-and-install");
});

test("build numbers alone cannot upgrade or roll back a desktop release", () => {
  const old = "app-v1.9.4-build-2-1";
  expect(releaseVersion("app-v1.9.5", old)).toBe("1.9.5");
  expect(() => releaseVersion("app-v1.9.5", "app-v1.9.5")).toThrow();
  const links = installerLinks("1.9.5");
  expect(new Set(Object.values(links)).size).toBe(7);
  expect(links.macArm64Dark).toBe(links.macArm64.replace(".dmg", "-dark.dmg"));
  expect(links.macX64Dark).toBe(links.macX64.replace(".dmg", "-dark.dmg"));
  expect(installerLinks("1.9.5").windowsX64).toEndWith(
    "/app-v1.9.5/Spellwake-1.9.5-windows-x64.exe",
  );
  expect(installerLinks("1.9.5").macArm64).toEndWith(
    "/app-v1.9.5/Spellwake-1.9.5-macos-arm64.dmg",
  );
  expect(installerLinks("1.9.5").macX64).toEndWith(
    "/app-v1.9.5/Spellwake-1.9.5-macos-x64.dmg",
  );
  expect(installerLinks("1.9.5").appImage).toEndWith(
    "/app-v1.9.5/Spellwake-1.9.5-linux-x64.AppImage",
  );
  expect(installerLinks("1.9.5").deb).toEndWith(
    "/app-v1.9.5/Spellwake-1.9.5-linux-x64.deb",
  );
  expect(() => installerLinks("1.9.5/other")).toThrow();
  expect(releaseVersion("app-v1.10.0-build-3-1", old)).toBe("1.10.0");
  for (const tag of [
    "app-v1.9.4-build-3-1",
    "app-v1.8.0-build-4-1",
    "unexpected",
  ])
    expect(() => releaseVersion(tag, old)).toThrow();
});

test("Tauri-signed packages produce a verified per-platform feed and reject tampering", async () => {
  const root = await mkdtemp(join(tmpdir(), "spellwake-update-test-"));
  const key = join(root, "test.key");
  const signer = async (...args: string[]) => {
    const command = Bun.spawn(
      [process.execPath, "x", "--no-install", "tauri", "signer", ...args],
      {
        env: {
          ...process.env,
          TAURI_SIGNING_PRIVATE_KEY: undefined,
          TAURI_SIGNING_PRIVATE_KEY_PATH: key,
          TAURI_SIGNING_PRIVATE_KEY_PASSWORD: "",
        },
        stdout: "ignore",
        stderr: "ignore",
      },
    );
    if ((await command.exited) !== 0) throw new Error("Test signing failed.");
  };
  try {
    await signer("generate", "--ci", "--write-keys", key);
    const publicKey = await Bun.file(key + ".pub").text();
    const packages = [
      "windows-x64/nsis/Spellwake.exe",
      "macos-arm64/macos/Spellwake.app.tar.gz",
      "macos-x64/macos/Spellwake.app.tar.gz",
      "linux-x64/deb/Spellwake.deb",
      "linux-x64/appimage/Spellwake.AppImage",
    ];
    for (const name of [
      ...packages,
      "macos-x64/dmg/x64.dmg",
      "macos-x64/dmg/x64-dark.dmg",
      "macos-arm64/dmg/arm64.dmg",
      "macos-arm64/dmg/arm64-dark.dmg",
    ]) {
      const file = join(root, "spellwake-" + name);
      await mkdir(dirname(file), { recursive: true });
      await writeFile(file, name);
      if (packages.includes(name))
        await signer("sign", "--app-version", "1.2.3", file);
    }
    const tag = "app-v1.2.3-build-5-1";
    const files = await desktopRelease(root, tag, publicKey);
    expect(new Set(files.map((f) => f.name)).size).toBe(10);
    const draft = {
      id: 123,
      draft: true,
      prerelease: false,
      tag_name: tag,
      target_commitish: "abc",
      assets: files.slice(0, 3).map((f) => ({ ...f, state: "uploaded" })),
    };
    expect(missingUploads(files, draft, tag, "abc")).toEqual(files.slice(3));
    expect(() => missingUploads(files, draft, tag, "def")).toThrow("revision");
    expect(() =>
      missingUploads(files, { ...draft, draft: false }, tag, "abc"),
    ).toThrow("Incomplete");
    expect(() =>
      missingUploads(
        files,
        { ...draft, assets: [{ ...draft.assets[0]!, digest: "tampered" }] },
        tag,
        "abc",
      ),
    ).toThrow("differs");
    const feed = await Bun.file(join(root, "latest.json")).json();
    expect(feed.version).toBe("1.2.3");
    expect(Object.keys(feed.platforms).sort()).toEqual([
      "darwin-aarch64",
      "darwin-x86_64",
      "linux-x86_64-appimage",
      "linux-x86_64-deb",
      "windows-x86_64",
    ]);
    for (const [platform, entry] of Object.entries<{
      url: string;
      signature: string;
    }>(feed.platforms)) {
      expect(
        entry.url.startsWith(
          "https://github.com/Spellwake/spellwake/releases/download/" +
            tag +
            "/",
        ),
      ).toBe(true);
      expect(files.some((file) => entry.url.endsWith("/" + file.name))).toBe(
        true,
      );
      expect(entry.signature.length).toBeGreaterThan(0);
      if (platform === "darwin-aarch64")
        expect(entry.url).toEndWith("/Spellwake-1.2.3-macos-arm64.app.tar.gz");
      if (platform === "darwin-x86_64")
        expect(entry.url).toEndWith("/Spellwake-1.2.3-macos-x64.app.tar.gz");
      if (platform === "windows-x86_64")
        expect(entry.url).toEndWith("/Spellwake-1.2.3-windows-x64.exe");
      if (platform === "linux-x86_64-appimage")
        expect(entry.url).toEndWith("/Spellwake-1.2.3-linux-x64.AppImage");
      if (platform === "linux-x86_64-deb")
        expect(entry.url).toEndWith("/Spellwake-1.2.3-linux-x64.deb");
    }
    await expect(desktopRelease(root, tag, "wrong")).rejects.toThrow(
      "identity",
    );
    await expect(
      desktopRelease(root, "app-v1.2.4-build-6-1", publicKey),
    ).rejects.toThrow("version");
    await writeFile(join(root, "spellwake-" + packages[0]), "corrupted");
    await expect(desktopRelease(root, tag, publicKey)).rejects.toThrow(
      "payload",
    );
  } finally {
    await rm(root, { recursive: true, force: true });
  }
}, 30_000);

test("the release selects only the expected installers and checks the bytes GitHub received", async () => {
  const root = await mkdtemp(join(tmpdir(), "spellwake-installers-"));
  const names = [
    "windows-x64/nsis/Spellwake_0.1.0_x64-setup.exe",
    "macos-arm64/dmg/Spellwake_0.1.0_aarch64.dmg",
    "macos-x64/dmg/Spellwake_0.1.0_x64.dmg",
    "linux-x64/appimage/Spellwake_0.1.0_amd64.AppImage",
    "linux-x64/deb/Spellwake_0.1.0_amd64.deb",
  ];
  const put = async (path: string, contents = path) => {
    const target = join(root, "spellwake-" + path);
    await mkdir(dirname(target), { recursive: true });
    await writeFile(target, contents);
  };
  try {
    for (const name of names) await put(name);
    await put("other/ignore.exe");
    const files = await desktopInstallers(root);
    expect(files.map((file) => file.key)).toEqual([
      "windowsX64",
      "macArm64",
      "macX64",
      "appImage",
      "deb",
    ]);
    const remote = names
      .map((path) => ({
        name: path.split("/").at(-1),
        state: "uploaded",
        digest: "sha256:" + createHash("sha256").update(path).digest("hex"),
        size: path.length,
      }))
      .reverse();
    verifyUploadedInstallers(files, remote);
    expect(() => verifyUploadedInstallers(files, remote.slice(1))).toThrow();
    for (const change of [
      { name: "wrong.deb" },
      { size: 1 },
      { state: "new" },
      { digest: null },
      { digest: remote[1]!.digest },
    ]) {
      expect(() =>
        verifyUploadedInstallers(files, [
          { ...remote[0], ...change },
          ...remote.slice(1),
        ]),
      ).toThrow();
    }
    await put(names[2]!, "");
    await expect(desktopInstallers(root)).rejects.toThrow("Empty installer");
    await put(names[2]!);
    const armDark = names[1]!.replace(".dmg", "-dark.dmg");
    const intelDark = names[2]!.replace(".dmg", "-dark.dmg");
    await put(armDark);
    await expect(desktopInstallers(root)).rejects.toThrow("Missing dark installer");
    await put(intelDark);
    const themed = await desktopInstallers(root);
    expect(themed.filter((file) => file.key.endsWith("Dark")).map((file) => file.name))
      .toEqual([basename(armDark), basename(intelDark)]);
    await put("macos-x64/dmg/unexpected-dark.dmg");
    await expect(desktopInstallers(root)).rejects.toThrow("Unexpected dark installer");
    await put("macos-x64/dmg/extra.dmg");
    await expect(desktopInstallers(root)).rejects.toThrow(
      "exactly one installer",
    );
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});

test("website links require a published release and matching anonymous downloads", async () => {
  const tag = "app-v0.1.0-build-1-1";
  const name = "Spellwake_0.1.0_aarch64.dmg";
  const darkName = name.replace(".dmg", "-dark.dmg");
  const url = `https://github.com/Spellwake/spellwake/releases/download/${tag}/${name}`;
  const data = "simulated installer";
  const digest = "sha256:" + createHash("sha256").update(data).digest("hex");
  const files = [
    { key: "macArm64", path: name, name, size: data.length, digest },
    { key: "macArm64Dark", path: darkName, name: darkName, size: data.length, digest },
  ];
  const darkUrl = url.replace(name, darkName);
  const release = {
    tag_name: tag,
    draft: false,
    assets: [
      { ...files[0], state: "uploaded", browser_download_url: url },
      { ...files[1], state: "uploaded", browser_download_url: darkUrl },
    ],
  };
  const request = async (path: string) =>
    path === url || path === darkUrl ? new Response(data) : Response.json(release);
  expect(await publishedLinks(files, tag, request)).toEqual({ macArm64: url, macArm64Dark: darkUrl });
  await expect(
    publishedLinks(files, tag, async (path) =>
      path === url
        ? new Response("simulated installeR")
        : Response.json(release),
    ),
  ).rejects.toThrow("differs");
  release.draft = true;
  await expect(publishedLinks(files, tag, request)).rejects.toThrow();
  release.draft = false;
  release.assets[0]!.browser_download_url = "https://example.org/unrelated.dmg";
  await expect(publishedLinks(files, tag, request)).rejects.toThrow(
    "Unexpected URL",
  );
});

test("macOS DMG signing script matches tauri-macos-sign keychain setup and search list", async () => {
  const scriptPath = join(import.meta.dir, "macos", "sign-dmg.sh");
  const script = await Bun.file(scriptPath).text();
  expect(script).not.toContain("\r");
  expect(script).toContain('keychain="$HOME/Library/Keychains/');
  expect(script).toContain('security import "$cert" -f "$cert_format" -t agg');
  expect(script).toContain('security set-keychain-settings -t 3600 -u "$keychain"');
  expect(script).toContain('security list-keychain -d user -s "${existing_keychains[@]}" "$keychain"');
  expect(script).toContain('security list-keychain -d user -s "${existing_keychains[@]}"');
  expect(script).toContain("base64.b64decode");
  expect(script).toContain('"pemseq"');
  expect(script).toContain('"pkcs12"');
});
