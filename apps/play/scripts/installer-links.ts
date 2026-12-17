/** The site is built only after CI verifies the assets at these exact URLs. */
export function installerLinks(version: string) {
  if (!/^\d+\.\d+\.\d+$/.test(version))
    throw new Error("Invalid installer version");
  const base = `https://github.com/Spellwake/spellwake/releases/download/app-v${version}/Spellwake_${version}_`;
  return {
    windowsX64: base + "x64-setup.exe",
    macArm64: base + "aarch64.dmg",
    macArm64Dark: base + "aarch64-dark.dmg",
    macX64: base + "x64.dmg",
    macX64Dark: base + "x64-dark.dmg",
    appImage: base + "amd64.AppImage",
    deb: base + "amd64.deb",
  };
}
