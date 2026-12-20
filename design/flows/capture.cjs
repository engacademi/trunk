// Verify the offline prototype with a real browser, then optionally export desktop PNGs.
const assert = require("node:assert/strict"),
  fs = require("node:fs/promises"),
  path = require("node:path");
const { pathToFileURL } = require("node:url");
const { chromium } = require(process.env.TRUNK_PLAYWRIGHT || "playwright");
async function run() {
  const output = process.argv[2] ? path.resolve(process.argv[2]) : null,
    refresh = process.argv.includes("--refresh-specimens");
  if (output) await fs.mkdir(output, { recursive: true });
  const browser = await chromium.launch({
    channel: process.env.TRUNK_BROWSER_CHANNEL || "msedge",
    headless: true,
  });
  try {
    const page = await browser.newPage({
      viewport: { width: 1440, height: 900 },
      deviceScaleFactor: 1,
    });
    const failures = [];
    page.on("pageerror", (e) => failures.push(e.message));
    page.on("requestfailed", (r) => failures.push(r.url()));
    page.on("request", (r) => {
      if (/^https?:/.test(r.url())) failures.push("External " + r.url());
    });
    const file = (f) => pathToFileURL(path.resolve(__dirname, f)).href;
    const settled = () =>
      page.evaluate(async () => {
        await document.fonts.ready;
        await new Promise((r) =>
          requestAnimationFrame(() => requestAnimationFrame(r)),
        );
      });
    async function open(id, fileName = "index.html") {
      await page.goto(file(fileName) + "#" + id);
      await settled();
    }
    async function shot(name, where = output) {
      if (where)
        await page.screenshot({ path: path.join(where, name + ".png") });
    }
    await open("open");
    await page.locator("#project-search").fill("instrument");
    assert.equal(await page.locator("[data-project]:visible").count(), 1);
    await page.locator("[data-project]:visible").click();
    await page.waitForURL((u) => u.hash === "#schematic");
    await open("open");
    await shot("library");
    await page.locator(".account-trigger").click();
    assert.equal(
      await page
        .getByRole("button", { name: "Sign out", exact: true })
        .isVisible(),
      true,
    );
    await shot("account-menu");
    await page.locator("#logout").click();
    await page.locator("#demo-login").waitFor();
    assert.equal(await page.locator("#demo-login").isVisible(), true);
    await open("geometry");
    assert.equal(await page.locator(".review-pane").count(), 0);
    await page.locator("#demo-login").click();
    await settled();
    assert.equal(await page.locator("[data-project]").count(), 3);
    const list = await page.evaluate(() => TRUNK_FLOWS);
    assert.equal(new Set(list.map((f) => f.id)).size, 75);
    const ids = await page.evaluate(() =>
      spaces.flatMap((s) => s.actions).sort(),
    );
    assert.deepEqual(ids, list.map((f) => f.id).sort());
    for (const flow of list) {
      await open(flow.id);
      if (flow.id === "sign-in") {
        assert.equal(await page.locator("#demo-login").isVisible(), true);
      } else {
        assert.equal(
          await page.locator("#action-picker").inputValue(),
          flow.id,
        );
        assert.equal(
          await page.locator(".terminal-help code").textContent(),
          flow.command,
        );
      }
      assert.equal(
        await page.evaluate(
          () => document.documentElement.scrollWidth > innerWidth,
        ),
        false,
      );
      await shot(flow.id);
      if (await page.locator("#inline-action").count()) {
        for (const field of await page
          .locator("#inline-action [required]")
          .all()) {
          if ((await field.getAttribute("type")) === "checkbox")
            await field.check();
          else if (!(await field.inputValue())) await field.fill("Preview");
        }
        await page
          .locator(
            "#inline-action button[type=submit],#inline-action button.primary",
          )
          .first()
          .click();
        if (flow.id === "sign-out") await page.locator("#demo-login").click();
        else assert(await page.locator("#result").innerText());
      }
    }
    for (const id of ["geometry", "schematic"]) {
      await open(id);
      const panes = page.locator(".review-pane"),
        first = panes.first();
      const old = await first.getAttribute("data-camera");
      const bounds = await first.boundingBox();
      const x = bounds.x + bounds.width / 2,
        y = bounds.y + bounds.height / 2;
      await page.mouse.move(x, y);
      await page.mouse.down();
      await page.mouse.move(x + 70, y + 20, { steps: 4 });
      await page.mouse.up();
      await settled();
      assert.notEqual(await first.getAttribute("data-camera"), old);
      const drag = await first.getAttribute("data-camera");
      await page.mouse.wheel(0, -220);
      await settled();
      assert.notEqual(await first.getAttribute("data-camera"), drag);
      assert.equal(
        await first.getAttribute("data-camera"),
        await panes.nth(1).getAttribute("data-camera"),
      );
      await page.getByRole("button", { name: "Fit", exact: true }).click();
      await settled();
      assert.equal(await first.getAttribute("data-camera"), old);
      const diff = page.locator(".change-item").first();
      assert(await diff.count());
      assert.match(
        await diff.innerText(),
        id === "geometry" ? /26 → 38 mm/ : /1µF → 2\.2µF/,
      );
      await diff.click();
      await settled();
      assert.equal(await diff.getAttribute("aria-pressed"), "true");
      assert.notEqual(await first.getAttribute("data-camera"), old);
      await page.getByRole("button", { name: "Overlay", exact: true }).click();
      await settled();
      assert.equal(await panes.count(), 1);
      await shot(id + "-overlay");
      await page
        .getByRole("button", { name: "Side by side", exact: true })
        .click();
      await settled();
      assert.equal(await panes.count(), 2);
    }
    for (const [fileName, id, target] of [
      ["../desktop/index.html", "compare", "../desktop/compare"],
      ["../desktop/index.html", "results", "../desktop/results"],
      ["../desktop/index.html", "merge", "../desktop/merge"],
      ["../mockup.html", "design", "../design"],
      ["../mockup.html", "results", "../results"],
      ["../mockup.html", "merge", "../merge"],
    ]) {
      await open(id, fileName);
      if (fileName.includes("desktop"))
        await page.locator("#action-picker").waitFor();
      if (id === "design") {
        await page.locator(".change-item").waitFor();
        await page.locator(".change-item").click();
      }
      await settled();
      if (refresh) await shot(target, __dirname);
    }
    await page.setViewportSize({ width: 390, height: 844 });
    for (const id of ["open", "geometry", "schematic", "merge", "status"]) {
      await open(id);
      assert.equal(
        await page.evaluate(
          () => document.documentElement.scrollWidth > innerWidth,
        ),
        false,
        id,
      );
    }
    assert.deepEqual(failures, []);
    console.log(
      "75 intents in five workspaces; live camera, focus, outline overlay, account gate, project search, website/desktop entries and narrow layouts passed.",
    );
  } finally {
    await browser.close();
  }
}
run().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
