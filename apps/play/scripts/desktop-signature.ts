import { createHash, createPublicKey, verify } from "node:crypto";

function lines(encoded: string) {
  return Buffer.from(encoded.trim(), "base64")
    .toString("utf8")
    .trim()
    .split(/\r?\n/);
}

/** Verify both Minisign signatures before distributing anything. Tauri repeats
 * verification on the device. A trusted comment binds the release version. */
export async function verifiedSignature(
  path: string,
  publicKey: string,
  version: string,
) {
  const key = Buffer.from(lines(publicKey)[1] ?? "", "base64");
  const encoded = (await Bun.file(path + ".sig").text()).trim();
  const [, packet, comment, global] = lines(encoded);
  const signed = Buffer.from(packet ?? "", "base64");
  if (
    key.length !== 42 ||
    key.toString("ascii", 0, 2) !== "Ed" ||
    signed.length !== 74 ||
    signed.toString("ascii", 0, 2) !== "ED" ||
    !key.subarray(2, 10).equals(signed.subarray(2, 10)) ||
    !comment?.startsWith("trusted comment: ") ||
    !global
  )
    throw new Error("Invalid desktop update signature or signing identity.");

  const trusted = comment.slice("trusted comment: ".length);
  const versions = trusted
    .split("\t")
    .filter((field) => field.startsWith("version:"));
  if (versions.length !== 1 || versions[0] !== "version:" + version)
    throw new Error("Signature does not match this release version.");

  // Wrap Minisign's raw Ed25519 public key in the standard SPKI header.
  const signer = createPublicKey({
    key: Buffer.concat([
      Buffer.from("302a300506032b6570032100", "hex"),
      key.subarray(10),
    ]),
    format: "der",
    type: "spki",
  });
  const signature = signed.subarray(10);
  if (
    !verify(
      null,
      Buffer.concat([signature, Buffer.from(trusted)]),
      signer,
      Buffer.from(global, "base64"),
    )
  )
    throw new Error("Invalid signed update metadata.");
  const hash = createHash("blake2b512");
  const reader = Bun.file(path).stream().getReader();
  for (;;) {
    const { value, done } = await reader.read();
    if (done) break;
    hash.update(value);
  }
  if (!verify(null, hash.digest(), signer, signature))
    throw new Error("Invalid signed update payload.");
  return encoded;
}
