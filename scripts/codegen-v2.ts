// Codama codegen for raffle-v2: Anchor IDL → Kit-compatible TypeScript client.
// Sibling of scripts/codegen.ts; identical pipeline pointed at v2 paths.
//
// Run: yarn codegen-v2
//
// Inputs:  target/idl/raffle_v2.json
// Output:  sdk-v2/src/generated/*.ts

import { readFileSync, rmSync, mkdirSync } from "node:fs";
import { resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";

import { createFromRoot } from "codama";
import { rootNodeFromAnchor } from "@codama/nodes-from-anchor";
import { renderVisitor } from "@codama/renderers-js";

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(here, "..");

const idlPath = resolve(repoRoot, "target", "idl", "raffle_v2.json");
const outDir = resolve(repoRoot, "sdk-v2", "src", "generated");

const idl = JSON.parse(readFileSync(idlPath, "utf-8"));
const codama = createFromRoot(rootNodeFromAnchor(idl));

rmSync(outDir, { recursive: true, force: true });
mkdirSync(outDir, { recursive: true });

await codama.accept(
  renderVisitor(outDir, {
    generatedFolder: ".",
    syncPackageJson: false,
    deleteFolderBeforeRendering: false,
  }),
);

console.log(`codegen-v2: wrote Kit-compatible client to ${outDir}`);
