// Drives the real UI against the real backend, through the development bridge.
// Everything it contacts is a throwaway server on this computer. It never scans a network.
//
//   yarn build && cargo build -p bakunet --features devbridge --example devbridge && yarn e2e
//
// BAKUNET_BROWSER  path of a Chromium build, if Playwright's own is not installed
// BAKUNET_SHOTS    folder for screenshots
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import net from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright-core";

const PORT = 1499;
const shots = process.env.BAKUNET_SHOTS;
if (shots) mkdirSync(shots, { recursive: true });

const listen = (server) => new Promise((ok) => server.listen(0, "127.0.0.1", () => ok(server.address().port)));
let healthy = true;
const web = http.createServer((_, res) => res.writeHead(healthy ? 200 : 503).end("BakuNet test page"));
const webPort = await listen(web);
const tcp = net.createServer((s) => s.on("error", () => s.destroy()));
const tcpPort = await listen(tcp);
const closed = net.createServer();
const closedPort = await listen(closed);
await new Promise((ok) => closed.close(ok));

const data = mkdtempSync(join(tmpdir(), "bakunet-e2e-"));
const exe = join("target", "debug", "examples", process.platform === "win32" ? "devbridge.exe" : "devbridge");
const bridge = spawn(exe, [data, String(PORT)], { stdio: ["ignore", "pipe", "inherit"] });
process.on("exit", () => {
  bridge.kill();
  rmSync(data, { recursive: true, force: true });
});
await new Promise((ok, fail) => {
  bridge.stdout.on("data", (d) => String(d).includes("dev bridge") && ok());
  bridge.on("exit", (code) => fail(new Error(`The bridge stopped with code ${code}`)));
});

const browser = await chromium.launch({ executablePath: process.env.BAKUNET_BROWSER });
const page = await browser.newPage({ viewport: { width: 1320, height: 840 } });
page.setDefaultTimeout(10_000);
const problems = [];
// The bridge answers a failed command with status 400, which the browser logs. The UI handles those.
page.on("console", (m) => ["error", "warning"].includes(m.type()) && !m.text().includes("status of 400") && problems.push(m.text()));
page.on("pageerror", (e) => problems.push(e.stack ?? e.message));

const button = (name, scope = page) => scope.getByRole("button", { name, exact: typeof name === "string" });
const open = (name) => page.getByRole("navigation", { name: "Main" }).getByRole("button", { name: new RegExp(`^${name}`) }).click();
const pick = async (label, option, scope = page) => {
  await scope.getByRole("combobox", { name: label, exact: true }).click();
  await page.getByRole("option", { name: option }).first().click();
};
const see = (text, scope = page) => scope.getByText(text).first().waitFor();
const dialog = page.getByRole("dialog");
let n = 0;
const shot = async (name) => shots && page.screenshot({ path: join(shots, `${String(++n).padStart(2, "0")}-${name}.png`) });

const steps = {
  async "finish setup without scanning"() {
    await page.goto(`http://127.0.0.1:${PORT}/`);
    assert.equal(await button("Start scanning").isEnabled(), false, "scanning needs confirmation");
    await button("Set up without scanning").click();
    await page.getByRole("heading", { name: "Dashboard" }).waitFor();
    await see("Live traffic");
    assert.equal(await button("Scan network").first().isEnabled(), false, "nothing is authorized");
  },
  async "add, edit, group and find devices"() {
    await open("Devices");
    for (const [name, type, ip] of [["Rack switch", "Switch", ""], ["Test server", "Server", "127.0.0.1"], ["Lab printer", "Printer", ""]]) {
      await button("Add device").first().click();
      await dialog.getByLabel("Name").fill(name);
      await pick("Type", type, dialog);
      await dialog.getByLabel("IP address").fill(ip);
      await button("Add device", dialog).click();
      await dialog.waitFor({ state: "hidden" });
    }
    await page.getByRole("complementary").getByRole("button", { name: "Edit", exact: true }).click();
    await dialog.getByLabel("Name", { exact: true }).fill("Office printer");
    await dialog.getByLabel("Tags").fill("office, second floor");
    await pick("Group", "New group…", dialog);
    await dialog.getByLabel("New group name").fill("Office");
    await button("Save device", dialog).click();
    await dialog.waitFor({ state: "hidden" });
    await see("second floor", page.getByRole("complementary"));
    await shot("device");
    await page.getByRole("tab", { name: "Notes" }).click();
    await page.getByRole("textbox", { name: "Notes" }).fill("Toner ordered");
    await button("Save notes").click();
    await see("Notes saved");
    await page.getByRole("searchbox").fill("toner");
    await page.getByRole("row", { name: /Office printer/ }).waitFor();
    assert.equal(await page.getByRole("row", { name: /Rack switch/ }).count(), 0, "search filters by notes");
    await page.getByRole("searchbox").fill("nothing like this");
    await button("Clear filters").click();
    await button("Close details").click();
  },
  async "monitor services and record an outage"() {
    await open("Monitoring");
    const add = async (type, fill) => {
      await button("Add monitor").first().click();
      await pick("Type", type, dialog);
      await fill();
      await dialog.getByLabel("Check every (seconds)").fill("10");
      await dialog.getByLabel("Failed checks before down").fill("1");
      await dialog.getByLabel("Retries within a check").fill("0");
      await dialog.getByLabel("Name", { exact: true }).click();
      await button("Test now", dialog).click();
      await see("Passed", dialog);
      await button("Save monitor", dialog).click();
      await dialog.waitFor({ state: "hidden" });
    };
    await add("HTTP website", async () => {
      await dialog.getByLabel("Name", { exact: true }).fill("Local site");
      await dialog.getByLabel("Address (URL)").fill(`http://127.0.0.1:${webPort}/`);
    });
    await add("Other TCP port", async () => {
      await dialog.getByLabel("Name", { exact: true }).fill("Local port");
      await dialog.getByLabel("Host name or IP address").fill("127.0.0.1");
      await dialog.getByLabel("Port", { exact: true }).fill(String(tcpPort));
    });
    const row = page.getByRole("row", { name: /Local site/ });
    await row.getByText("Up", { exact: true }).waitFor({ timeout: 20_000 });
    healthy = false;
    await row.getByText("Down", { exact: true }).waitFor({ timeout: 20_000 });
    healthy = true;
    await row.getByText("Up", { exact: true }).waitFor({ timeout: 20_000 });
    await button("Local site").click();
    await see("Availability");
    await shot("monitoring");
    await page.getByRole("tab", { name: "Outage history" }).click();
    await see("Local site");
    await see(/503/);
    await open("Network Events");
    await see(/Local site/);
    await shot("events");
  },
  async "run diagnostics"() {
    await open("Diagnostics");
    await page.getByLabel("Host name or IP address").fill("127.0.0.1");
    await page.getByLabel("Requests").fill("3");
    await page.getByLabel("Interval (ms)").fill("200");
    await button("Start ping").click();
    await page.locator("ol li").nth(2).waitFor();
    await see("Packet loss");
    await page.getByRole("checkbox", { name: "Until stopped" }).click();
    await button("Start ping").click();
    await page.locator("ol li").nth(3).waitFor();
    await button("Stop").click();
    await button("Start ping").waitFor();
    await shot("ping");
    await page.getByRole("tab", { name: "Traceroute" }).click();
    await button("Trace route").click();
    await see(/Reached 127.0.0.1/);
    await page.getByRole("tab", { name: "TCP connection" }).click();
    for (const [port, state] of [[tcpPort, "Open"], [closedPort, "Closed"]]) {
      await page.getByLabel("Port", { exact: true }).fill(String(port));
      await page.keyboard.press("Tab");
      await button("Test connection").click();
      await page.getByRole("row", { name: new RegExp(`${state}.*${port}`) }).waitFor();
    }
    await page.getByRole("tab", { name: "Port check" }).click();
    await page.getByLabel("Ports", { exact: true }).fill(`${webPort},${closedPort}`);
    await button("Check ports").click();
    assert.equal(await button("Check ports", dialog).isEnabled(), false, "port checks need confirmation");
    await dialog.getByRole("checkbox").click();
    await button("Check ports", dialog).click();
    await see("1 open");
    await see("1 closed");
    await shot("ports");
  },
  async "arrange and link the map"() {
    await open("Network Map");
    await see("Rack switch");
    const node = page.locator(".react-flow__node", { hasText: "Rack switch" });
    const before = await node.boundingBox();
    await page.mouse.move(before.x + 60, before.y + 20);
    await page.mouse.down();
    await page.mouse.move(before.x + 160, before.y + 120, { steps: 6 });
    await page.mouse.up();
    await page.waitForTimeout(400);
    await button("Add links").click();
    const [a, b] = await Promise.all(["Rack switch", "Test server"].map((t) => page.locator(".react-flow__node", { hasText: t }).boundingBox()));
    await page.mouse.move(a.x + a.width / 2, a.y + a.height - 4);
    await page.mouse.down();
    await page.mouse.move(b.x + b.width / 2, b.y + 4, { steps: 8 });
    await page.mouse.up();
    await dialog.getByLabel("Label").fill("port 4");
    await button("Add link", dialog).click();
    await see("port 4");
    await button("Done linking").click();
    await shot("map");
    await page.reload();
    await see("port 4");
    // The save dialog belongs to the system, so catch the image on its way there.
    await page.evaluate(() => {
      const real = window.__TAURI_INTERNALS__.invoke;
      window.__TAURI_INTERNALS__.invoke = async (cmd, args) => {
        if (cmd !== "topology_export") return real(cmd, args);
        window.exported = Array.from(args);
        return "map.png";
      };
    });
    await button("Export image").click();
    await see("Saved to map.png");
    const png = Buffer.from(await page.evaluate(() => window.exported));
    assert.equal(png.subarray(1, 4).toString(), "PNG");
    if (shots) writeFileSync(join(shots, "map-export.png"), png);
    await button("Collapse Office").click();
    await see(/of 1 online/);
    await button("Expand Office").click();
    await button("Arrange automatically").click();
    await button("Arrange map", dialog).click();
    await dialog.waitFor({ state: "hidden" });
  },
  async "customize the dashboard"() {
    await open("Dashboard");
    await button("Customize").click();
    await button("Hide").first().click();
    await see("Hidden from the dashboard");
    await button("Done").click();
    await see("Live traffic");
    assert.equal(await page.getByRole("heading", { name: "Network overview" }).count(), 0);
    await shot("dashboard");
  },
  async "search and use shortcuts"() {
    const mod = process.platform === "darwin" ? "Meta" : "Control";
    await page.keyboard.press(`${mod}+k`);
    await page.getByRole("combobox", { name: "Search pages and devices" }).fill("office");
    await page.keyboard.press("Enter");
    await page.getByRole("complementary").getByRole("heading", { name: "Office printer" }).waitFor();
    await page.keyboard.press(`${mod}+4`);
    await page.getByRole("heading", { name: "Bandwidth" }).waitFor();
    await see("Received this session");
    await shot("bandwidth");
  },
  async "change settings that survive a reload"() {
    await open("Settings");
    await pick("Theme", "Light");
    await page.locator("html:not(.dark)").waitFor({ state: "attached" });
    for (const s of ["Network interfaces", "Discovery", "Monitoring", "Bandwidth", "Diagnostics", "Notifications", "Privacy", "Data and backup"]) {
      await page.getByRole("navigation", { name: "Settings sections" }).getByRole("button", { name: s }).click();
      await shot(`settings-${s.replaceAll(" ", "-").toLowerCase()}`);
    }
    await page.reload();
    await page.locator("html:not(.dark)").waitFor({ state: "attached" });
    for (const name of ["Dashboard", "Devices", "Monitoring", "Integrations", "Reports"]) {
      await open(name);
      await page.waitForTimeout(400);
      await shot(`light-${name.toLowerCase()}`);
    }
  },
  async "show the reason when an integration fails"() {
    await open("Integrations");
    await button("Add integration").first().click();
    await pick("Type", "OpenWrt router", dialog);
    await dialog.getByLabel("Address").fill("127.0.0.1");
    await dialog.getByRole("checkbox", { name: /Use HTTPS/ }).click();
    await dialog.getByLabel("Port", { exact: true }).fill(String(webPort));
    await dialog.getByRole("textbox", { name: "Password" }).fill("not-a-real-password");
    await button("Save and connect", dialog).click();
    await dialog.waitFor({ state: "hidden" });
    await page.getByRole("main").getByRole("alert").getByText(/OpenWrt/).waitFor();
    await shot("integration-error");
    assert.equal(await page.getByText("not-a-real-password").count(), 0);
  },
};

let failed = false;
try {
  for (const [name, run] of Object.entries(steps)) {
    const t = Date.now();
    await run();
    console.log(`ok    ${name} (${((Date.now() - t) / 1000).toFixed(1)} s)`);
  }
  assert.deepEqual(problems, [], "the page logged errors");
} catch (e) {
  failed = true;
  console.error(e);
  console.error("page log:", problems);
  await shot("failure");
} finally {
  await browser.close();
}
process.exit(failed ? 1 : 0);
