// Empacota a extensão em dist/: TypeScript → JavaScript (esbuild) e copia o manifesto, o popup, os ícones e o WebAssembly.
import { build } from "esbuild";
import { cpSync, mkdirSync, rmSync } from "node:fs";

rmSync("dist", { recursive: true, force: true });
mkdirSync("dist/wasm", { recursive: true });
const comum = { bundle: true, target: "chrome116", minify: true, sourcemap: false, logLevel: "info" };
await build({ ...comum, entryPoints: ["src/background.ts"], outfile: "dist/background.js", format: "esm", platform: "browser" });
await build({ ...comum, entryPoints: ["src/content.ts"], outfile: "dist/content.js", format: "iife" });
await build({ ...comum, entryPoints: ["src/popup.ts"], outfile: "dist/popup.js", format: "iife" });
cpSync("public", "dist", { recursive: true });
cpSync("src/wasm/loginhub_ext_bg.wasm", "dist/wasm/loginhub_ext_bg.wasm");
