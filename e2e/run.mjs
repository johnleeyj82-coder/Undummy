// 빌드한 앱을 실제로 켜서 스캔과 사양 화면까지 눌러 본다. Windows 전용.
import { spawn } from "node:child_process";
import { mkdirSync } from "node:fs";
import { chromium } from "playwright-core";

mkdirSync("shots", { recursive: true });
const app = spawn("../target/release/undummy.exe", { env: { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: "--remote-debugging-port=9333" } });
let browser;
try {
  for (let i = 0; !browser && i < 40; i++) {
    await new Promise((r) => setTimeout(r, 500));
    browser = await chromium.connectOverCDP("http://127.0.0.1:9333").catch(() => undefined);
  }
  if (!browser) throw new Error("앱 창이 열리지 않음");
  const page = browser.contexts()[0].pages()[0];
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  const shot = (n) => page.screenshot({ path: `shots/${n}.png` });

  await page.waitForSelector(".drive");
  await shot("1-start");
  await page.click("[data-do=start]");
  await page.waitForSelector(".stages");
  await page.waitForTimeout(2000);
  await shot("2-scan");
  await page.waitForSelector(".room", { timeout: 360_000 });
  await shot("3-home");
  console.log(await page.locator(".foot p").innerText());
  await page.click("#nav [data-v=clean]");
  await shot("4-clean");
  for (const f of await page.locator(".top").allInnerTexts()) console.log(f.replace(/\s+/g, " "));
  await page.click("[data-v=map]");
  await page.waitForSelector("[data-do=dir]");
  await shot("5-map");
  await page.click("#nav [data-v=specs]");
  await page.waitForSelector(".specs");
  await shot("6-specs");
  console.log(await page.locator(".specs").innerText());
  if (errors.length) throw new Error(errors.join("\n"));
} finally {
  await browser?.close();
  app.kill();
}
