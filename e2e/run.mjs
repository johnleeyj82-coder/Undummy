// 빌드한 앱을 실제로 켜서 스캔과 사양 화면까지 눌러 본다. Windows 전용.
import { spawn } from "node:child_process";
import { mkdirSync } from "node:fs";
import { chromium } from "playwright-core";

mkdirSync("shots", { recursive: true });
const app = spawn("../target/release/undummy.exe");
let browser;
try {
  for (let i = 0; !browser && i < 40; i++) {
    await new Promise((r) => setTimeout(r, 500));
    browser = await chromium.connectOverCDP("http://127.0.0.1:9333").catch(() => undefined);
  }
  if (!browser) throw new Error("앱 창이 열리지 않음");
  let page;
  for (let i = 0; !page && i < 40; i++) {
    page = browser.contexts().flatMap((c) => c.pages())[0];
    if (!page) await new Promise((r) => setTimeout(r, 250));
  }
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  const shot = (n) => page.screenshot({ path: `shots/${n}.png` });

  const status = async () => (await page.locator("#main header").innerText()).replace(/\s+/g, " ");
  const start = async (drive) => {
    await page.click(`input[value^="${drive}"]`);
    await page.click("[data-do=start]");
    await page.waitForSelector(".stages");
  };

  await page.waitForSelector(".drive");
  await shot("1-start");
  await start("D");
  await page.waitForSelector(".room", { timeout: 120_000 });
  await shot("3-home");
  console.log(await status(), await page.locator(".foot p").innerText());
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

  // 파일이 아주 많은 C 드라이브: 진행률이 줄지 않는지 보고, 오래 걸리면 취소가 되는지 확인한다.
  await page.click("#nav [data-v=home]");
  await page.click("[data-do=again]");
  await start("C");
  let last = 0, done = false;
  for (let i = 0; i < 16 && !done; i++) {
    await page.waitForTimeout(15_000);
    done = await page.locator(".room").isVisible();
    if (done) break;
    const text = await status(), pct = parseInt(text);
    console.log(text);
    if (pct < last) throw new Error(`진행률이 줄어듦: ${last} > ${pct}`);
    last = pct;
    if (i === 1) await shot("7-scan");
  }
  if (done) {
    await shot("8-home-c");
    console.log(await status(), await page.locator(".foot p").innerText());
    await page.click("#nav [data-v=clean]");
    await shot("9-clean-c");
    for (const f of await page.locator(".top").allInnerTexts()) console.log(f.replace(/\s+/g, " "));
  } else {
    await page.click("[data-do=cancel]");
    await page.waitForSelector(".notice", { timeout: 10_000 });
    console.log(await page.locator(".notice").innerText());
  }
  if (errors.length) throw new Error(errors.join("\n"));
} finally {
  await browser?.close();
  app.kill();
}
