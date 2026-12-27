// 빌드한 앱을 실제로 켜서 스캔과 사양 화면까지 눌러 본다. Windows 전용.
import { execSync, spawn } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { chromium } from "playwright-core";

mkdirSync("shots", { recursive: true });
// 테스트용 폴더에 만든 중복 파일만 지우고 복원한다.
const dir = "D:\\undummy-test", pair = [`${dir}\\원본.bin`, `${dir}\\사본.bin`], body = Buffer.alloc(6 << 20, "undummy");
mkdirSync(dir, { recursive: true });
pair.forEach((p) => writeFileSync(p, body));
mkdirSync(`${homedir()}\\Documents`, { recursive: true });
writeFileSync(`${homedir()}\\Documents\\메모.txt`, "임대차 계약서 보증금 오천만 원");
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

  // 삭제: 확인 두 번을 거쳐야만 옮겨지고, 정리 기록에서 되돌아온다.
  await page.click("#nav [data-v=clean]");
  await page.click("[data-do=view][data-v=list]");
  for (const b of await page.locator("[data-do=pick]:checked").all()) await b.click();
  await page.click("[data-do=open][data-v=duplicates]");
  let target;
  for (const p of pair) if (await page.locator("[data-do=pickfile]").evaluateAll((l, p) => { const e = l.find((x) => x.dataset.path === p); e?.click(); return !!e; }, p)) target = p;
  if (!target) throw new Error("테스트용 중복 파일을 찾지 못함");
  await shot("10-pick");
  await page.click("[data-do=review]");
  await page.waitForSelector("[data-do=agree]");
  await page.click("[data-do=agree]");
  await shot("11-review");
  console.log(await page.locator(".sum").innerText());
  if (!pair.every(existsSync)) throw new Error("확인하기 전에 옮겨짐");
  await page.click("[data-do=next]");
  await shot("12-ask");
  await page.click("#ask button[value=no]");
  await page.click("[data-do=next]");
  if (!pair.every(existsSync)) throw new Error("취소했는데 옮겨짐");
  await page.click("#ask button[value=yes]");
  await page.waitForSelector("[data-do=tab][data-v=history]:not(#nav *)", { timeout: 30_000 });
  await shot("13-done");
  console.log(await status());
  if (existsSync(target) || pair.filter(existsSync).length !== 1) throw new Error("고른 파일만 옮겨지지 않음");
  await page.click("#nav [data-v=history]");
  await page.waitForSelector("[data-do=restore]");
  await shot("14-history");
  await page.click("[data-do=restore]");
  for (let i = 0; i < 40 && !existsSync(target); i++) await page.waitForTimeout(250);
  if (!existsSync(target) || !readFileSync(target).equals(body)) throw new Error("복원되지 않음");
  console.log("복원 확인", target);

  await page.click("#nav [data-v=find]");
  await page.waitForSelector("[data-do=opt]");
  await shot("15-find");
  await page.click("[data-do=opt][data-v=contents]");
  await page.click("[data-do=fstart]");
  await page.waitForSelector("#q", { timeout: 60_000 });
  await page.waitForTimeout(3000);
  await page.fill("#q", "오늘 저장한 계약서");
  await page.waitForSelector(".hit");
  await page.click(".hit .open");
  await page.waitForTimeout(1000);
  await shot("16-found");
  console.log(await page.locator("#fstat").innerText(), await page.locator(".hit").first().innerText());

  await page.click("#nav [data-v=health]");
  await page.waitForTimeout(12_000);
  await shot("17-health");
  console.log(await page.locator("#main").innerText());

  // 파일이 아주 많은 C 드라이브: 진행률이 줄지 않는지 보고, 오래 걸리면 취소가 되는지 확인한다.
  await page.click("#nav [data-v=home]");
  await page.click("[data-do=again]");
  await start("C");
  let last = 0, done = false;
  for (let i = 0; i < 10 && !done; i++) {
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
  // 게임: 이름만 게임인 창을 띄워 감지, 프레임 측정, 게임 모드, 되돌리기를 확인한다.
  const plan = () => execSync("powercfg /getactivescheme").toString().match(/[0-9a-f-]{36}/)[0];
  const running = (exe) => execSync(`tasklist /FI "IMAGENAME eq ${exe}"`).toString().toLowerCase().includes(exe.toLowerCase());
  execSync("powercfg /setactive SCHEME_BALANCED");
  const before = plan();
  await page.click("#nav [data-v=game]");
  await page.waitForSelector("[data-do=gopt][data-v=watch]");
  await page.click("[data-do=gopt][data-v=watch]");
  await page.waitForSelector("[data-do=gopt][data-v=frames]:enabled");
  await page.click("[data-do=gopt][data-v=frames]");
  await page.click("[data-do=gopt][data-v=boost]");
  await page.waitForSelector("[data-do=gopt][data-v=power]");
  const polite = page.locator("[data-do=polite]").first();
  if (await polite.count()) await polite.click();
  await page.waitForTimeout(20_000);
  await shot("18-game");
  const fake = `${dir}\\cs2.exe`;
  copyFileSync("C:\\Windows\\System32\\WindowsPowerShell\\v1.0\\powershell.exe", fake);
  const play = spawn(fake, ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", "game.ps1"], { stdio: "inherit" });
  await page.waitForSelector("#glive .live", { timeout: 40_000 });
  await page.waitForTimeout(12_000);
  await shot("19-playing");
  console.log(await page.locator("#glive").innerText());
  if (plan() === before) throw new Error("고성능 전원이 적용되지 않음");
  console.log("PresentMon 실행", running("PresentMon.exe"), await page.locator("#gopts .notice").allInnerTexts());
  await page.waitForTimeout(65_000);
  console.log(await page.locator("#glive").innerText());
  play.kill();
  await page.waitForSelector("[data-do=played]", { timeout: 20_000 });
  await page.waitForTimeout(500);
  if (plan() !== before) throw new Error("전원 계획이 되돌아오지 않음");
  if (!(await page.locator(".causes").count())) await page.click("[data-do=played]");
  await shot("20-played");
  console.log(await page.locator("#main").innerText());
  if (!(await page.locator(".fps .line").count()) || !(await page.locator(".fps .mark").count())) throw new Error("프레임이나 버벅임을 재지 못함");
  if (errors.length) throw new Error(errors.join("\n"));

  // 지켜보는 동안에는 창을 닫아도 남아 있고, 끄면 측정 프로그램도 함께 끝난다.
  const close = () => execSync(`taskkill /PID ${app.pid}`);
  close();
  await page.waitForTimeout(3000);
  if (app.exitCode !== null) throw new Error("창을 닫자 앱이 꺼짐");
  spawn("../target/release/undummy.exe");
  await page.waitForTimeout(3000);
  await page.click("[data-do=gopt][data-v=watch]");
  await page.waitForTimeout(4000);
  if (running("PresentMon.exe")) throw new Error("측정 프로그램이 남아 있음");
  close();
  for (let i = 0; i < 20 && app.exitCode === null; i++) await new Promise((r) => setTimeout(r, 500));
  if (app.exitCode === null) throw new Error("앱이 꺼지지 않음");
  console.log("닫기와 끄기 확인");
} finally {
  await browser?.close();
  app.kill();
}
