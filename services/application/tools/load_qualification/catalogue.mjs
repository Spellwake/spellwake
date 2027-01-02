// Reuse the development catalogue and runtime discovery without reading app dotenv files.
import { existsSync } from "node:fs";
import { discoverNativeRuntimeAssets, LOCAL_FREE_COSMETICS, NATIVE_ARTIFACT_BUCKET,
  NATIVE_VIEWS_POOL } from "../../../../scripts/dev-local.ts";
import { DEFAULT_SNAPSHOT_PATH, restoreCatalog } from "../../../../scripts/local-reset.ts";

const assets = discoverNativeRuntimeAssets();
if (!assets?.commanderManifestSha256 || !existsSync(DEFAULT_SNAPSHOT_PATH)) {
  throw Error("Missing local catalogue snapshot or native Commander release");
}
const container = process.argv[2];
if (container) {
  if (!/^supabase_db_swactor-[0-9a-f]{32}$/.test(container)) throw Error("Expected disposable project");
  if (!await restoreCatalog(DEFAULT_SNAPSHOT_PATH, container)) throw Error("Catalogue restore failed");
} else {
  console.log(JSON.stringify({
    SPELLWAKE_FREE_BACK_ID: LOCAL_FREE_COSMETICS.backId,
    SPELLWAKE_FREE_SLEEVE_ID: LOCAL_FREE_COSMETICS.sleeveId,
    SPELLWAKE_FREE_DICE_ID: LOCAL_FREE_COSMETICS.diceId,
    SPELLWAKE_NATIVE_VIEWS_POOL: NATIVE_VIEWS_POOL,
    SPELLWAKE_NATIVE_ARTIFACT_BUCKET: NATIVE_ARTIFACT_BUCKET,
    SPELLWAKE_CATALOGUE_METADATA: assets.metadataPath,
    SPELLWAKE_CATALOGUE_INPUT: assets.cataloguePath,
    SPELLWAKE_CREATURE_VOCABULARY_INPUT: assets.vocabularyPath,
    SPELLWAKE_COMMANDER_RELEASE_MANIFEST: assets.commanderManifestPath,
    SPELLWAKE_COMMANDER_RELEASE_MANIFEST_SHA256: assets.commanderManifestSha256,
  }));
}
