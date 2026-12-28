// Empacota a extensão em dist/: TypeScript → JavaScript (esbuild) e copia o manifesto, o popup, os ícones e o WebAssembly.
import { build } from "esbuild";
import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";

rmSync("dist", { recursive: true, force: true });
mkdirSync("dist/wasm", { recursive: true });
const comum = { bundle: true, target: "chrome116", minify: true, sourcemap: false, logLevel: "info" };
await build({ ...comum, entryPoints: ["src/background.ts"], outfile: "dist/background.js", format: "esm", platform: "browser" });
await build({ ...comum, entryPoints: ["src/content.ts"], outfile: "dist/content.js", format: "iife" });
await build({ ...comum, entryPoints: ["src/popup.ts"], outfile: "dist/popup.js", format: "iife" });
cpSync("public", "dist", { recursive: true });
cpSync("src/wasm/loginhub_ext_bg.wasm", "dist/wasm/loginhub_ext_bg.wasm");

// Versão da extensão: o Chrome só mostra que atualizou se o número mudar. Vem do script de build (0.3.<commits da pasta>) e a data
// da compilação vai em version_name, que aparece em chrome://extensions e no rodapé do popup.
const versao = process.env.EXT_VERSAO ?? "0.3.0";
const agora = new Date(new Date().toLocaleString("en-US", { timeZone: "America/Sao_Paulo" }));
const p2 = (n) => String(n).padStart(2, "0");
const nome = `${versao} · ${p2(agora.getDate())}/${p2(agora.getMonth() + 1)} ${p2(agora.getHours())}:${p2(agora.getMinutes())}`;
const manifesto = JSON.parse(readFileSync("dist/manifest.json", "utf8"));
manifesto.version = versao;
manifesto.version_name = nome;
writeFileSync("dist/manifest.json", JSON.stringify(manifesto, null, 2));
