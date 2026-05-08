// Codama: Anchor IDL -> Kit-compatible TypeScript client.
// D-061: codegen output is checked into git so consumers don't need to run this.
// CI re-runs `yarn codegen` and fails if `sdk/src/generated/` differs.
//
// Run: yarn codegen
//
// Inputs:  target/idl/raffle.json   (produced by `anchor build`)
// Output:  sdk/src/generated/*.ts   (Kit-compatible TS client)

import { readFileSync, rmSync, mkdirSync } from "node:fs";
import { resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";

import { createFromRoot } from "codama";
import { rootNodeFromAnchor } from "@codama/nodes-from-anchor";
import { renderVisitor } from "@codama/renderers-js";

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(here, "..");

const idlPath = resolve(repoRoot, "target", "idl", "raffle.json");
const outDir = resolve(repoRoot, "sdk", "src", "generated");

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

console.log(`codegen: wrote Kit-compatible client to ${outDir}`);
