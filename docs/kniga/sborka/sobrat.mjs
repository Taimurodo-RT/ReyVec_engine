// Сборка книги ReyVec в PDF.
//
// Что делает:
//   1. берёт главы из docs/kniga/glavy в порядке файла docs/kniga/poryadok.txt;
//   2. переводит Markdown в HTML через pandoc (таблицы, врезки «::: recept», сноски);
//   3. открывает HTML в Chromium (Playwright), рисует схемы Mermaid и раскладывает
//      страницы через Paged.js (колонтитулы, номера страниц, оглавление с номерами);
//   4. печатает PDF с закладками.
//
// Запуск (Linux, нужны pandoc, node 20+, Chromium для Playwright):
//   cd docs/kniga/sborka && npm ci && node sobrat.mjs [--html] [--vyhod путь.pdf]
//   --html — только собрать HTML (быстро, для просмотра в браузере).
//   --tolko 01,07 — собрать только главы, имена которых начинаются так (черновик).

import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync, mkdirSync, existsSync, readdirSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { createRequire } from "node:module";

const here = dirname(fileURLToPath(import.meta.url));
const kniga = resolve(here, "..");
const repo = resolve(kniga, "..", "..");
const require = createRequire(import.meta.url);

const args = process.argv.slice(2);
const flag = (name) => args.includes(name);
const value = (name, def) => {
  const i = args.indexOf(name);
  return i >= 0 && args[i + 1] ? args[i + 1] : def;
};

const outDir = join(kniga, "vyhod");
mkdirSync(outDir, { recursive: true });
const pdfPath = resolve(value("--vyhod", join(outDir, "ReyVec-kniga.pdf")));
const only = value("--tolko", "")
  .split(",")
  .map((s) => s.trim())
  .filter(Boolean);

// Порядок глав: строки файла, пустые и «#»-комментарии пропускаются.
const order = readFileSync(join(kniga, "poryadok.txt"), "utf8")
  .split(/\r?\n/)
  .map((l) => l.replace(/#.*$/, "").trim())
  .filter(Boolean)
  .filter((f) => only.length === 0 || only.some((p) => f.startsWith(p)));

const missing = order.filter((f) => !existsSync(join(kniga, "glavy", f)));
if (missing.length) {
  console.error("Нет файлов глав:", missing.join(", "));
  process.exit(1);
}

// Pandoc: каждая глава отдельно, чтобы ошибка показывала файл.
const parts = order.map((f) => {
  const src = join(kniga, "glavy", f);
  const html = execFileSync(
    "pandoc",
    [
      src,
      "--from=markdown+fenced_divs+bracketed_spans+pipe_tables+grid_tables+footnotes+smart-implicit_figures",
      "--to=html5",
      "--section-divs",
      `--id-prefix=k${f.replace(/\.md$/, "").replace(/[^a-z0-9-]/gi, "")}-`,
      "--wrap=none",
      "--no-highlight",
    ],
    { encoding: "utf8", maxBuffer: 256 * 1024 * 1024 },
  );
  return `<div class="glava-fail" data-fail="${f}">\n${html}\n</div>`;
});

const css = readFileSync(join(here, "kniga.css"), "utf8").replaceAll(
  "{{FONTS}}",
  pathToFileURL(join(repo, "engine-content", "fonts")).href,
);
const mermaid = pathToFileURL(join(here, "node_modules", "mermaid", "dist", "mermaid.min.js")).href;
const paged = pathToFileURL(join(here, "node_modules", "pagedjs", "dist", "paged.polyfill.js")).href;
const today = new Date().toISOString().slice(0, 10);

const page = `<!DOCTYPE html>
<html lang="ru"><head><meta charset="utf-8">
<title>ReyVec: книга движка</title>
<base href="${pathToFileURL(join(kniga, "glavy")).href}/">
<style>${css}</style>
<script>window.PagedConfig = { auto: false };</script>
<script src="${mermaid}"></script>
<script src="${paged}"></script>
</head><body data-date="${today}">
${parts.join("\n")}
<script src="${pathToFileURL(join(here, "razmetka.js")).href}"></script>
</body></html>`;

const htmlPath = join(outDir, "kniga.html");
writeFileSync(htmlPath, page);
console.log("HTML:", htmlPath, `(${order.length} файлов глав)`);
if (flag("--html")) process.exit(0);

const { chromium } = require("playwright");
const browser = await chromium.launch();
const tab = await browser.newPage();
const problems = [];
tab.on("console", (m) => {
  if (m.type() === "error" || m.text().startsWith("КНИГА:")) problems.push(m.text());
});
tab.on("pageerror", (e) => problems.push("ошибка страницы: " + e.message));
await tab.goto(pathToFileURL(htmlPath).href, { waitUntil: "load" });
await tab.waitForFunction(() => window.__knigaGotova === true, null, { timeout: 15 * 60 * 1000 });
const pages = await tab.evaluate(() => document.querySelectorAll(".pagedjs_page").length);
await tab.pdf({
  path: pdfPath,
  preferCSSPageSize: true,
  printBackground: true,
  outline: true,
  tagged: true,
});
await browser.close();
for (const p of problems) console.log(p);
console.log(`PDF: ${pdfPath} — ${pages} страниц`);
if (problems.some((p) => p.includes("ОШИБКА"))) process.exit(2);
