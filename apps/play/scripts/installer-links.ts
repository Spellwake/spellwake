/** Canonical release filenames shared by CI, GitHub Releases and the website. */
export function installerNames(version: string) {
  if (!/^\d+\.\d+\.\d+$/.test(version))
    throw new Error("Invalid installer version");
  const base = `Spellwake-${version}-`;
  return {
    windowsX64: base + "windows-x64.exe",
    macArm64: base + "macos-arm64.dmg",
    macArm64Dark: base + "macos-arm64-dark.dmg",
    macX64: base + "macos-x64.dmg",
    macX64Dark: base + "macos-x64-dark.dmg",
    appImage: base + "linux-x64.AppImage",
    deb: base + "linux-x64.deb",
  } as const;
}

/** The site is built only after CI verifies the assets at these exact URLs. */
export function installerLinks(version: string) {
  const names = installerNames(version);
  const base = `https://github.com/Spellwake/spellwake/releases/download/app-v${version}/`;
  return {
    windowsX64: base + names.windowsX64,
    macArm64: base + names.macArm64,
    macArm64Dark: base + names.macArm64Dark,
    macX64: base + names.macX64,
    macX64Dark: base + names.macX64Dark,
    appImage: base + names.appImage,
    deb: base + names.deb,
  };
}
