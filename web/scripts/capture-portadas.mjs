import { chromium } from "playwright";
import { readFileSync } from "node:fs";

const state = JSON.parse(readFileSync("/tmp/gacetin-storage.json", "utf8"));
const outDir = "/Users/marcelo_pcx/.cursor/projects/empty-window/assets/capturas";

const shots = [
  { url: "http://127.0.0.1:4322/?tema=contemporaneo", file: `${outDir}/gacetin-contemporaneo-1440.png` },
  { url: "http://127.0.0.1:4322/?tema=clasico", file: `${outDir}/gacetin-clasico-1440.png` },
  { url: "http://127.0.0.1:4322/?tema=punk", file: `${outDir}/gacetin-punk-1440.png` },
];

const browser = await chromium.launch();
const context = await browser.newContext({
  viewport: { width: 1440, height: 900 },
  deviceScaleFactor: 2,
});
await context.addCookies(state.cookies);
const page = await context.newPage();

for (const { url, file } of shots) {
  await page.goto(url, { waitUntil: "networkidle", timeout: 60_000 });
  await page.waitForTimeout(1500);
  await page.screenshot({ path: file, type: "png" });
  console.log("ok", file);
}

await browser.close();