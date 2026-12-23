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
    async function checkSyncControl(control, label) {
      assert.equal(await control.isVisible(), true, label);
      const fits = await control.evaluate((el) => {
        const box = el.getBoundingClientRect();
        const icon = el.querySelector('.sync-command svg').getBoundingClientRect();
        const range = document.createRange();
        range.selectNodeContents(el.querySelector('.sync-command span'));
        const text = range.getBoundingClientRect();
        return box.left >= 0 && box.right <= innerWidth && icon.width >= 14 &&
          icon.left >= box.left && icon.right + 4 <= text.left && text.width > 12 &&
          text.right <= box.right && text.top >= box.top && text.bottom <= box.bottom;
      });
      assert.equal(fits, true, label + " icon and text must both fit");
    }
    await open("open");
    async function checkSearch(label) {
      const field = page.getByRole("searchbox",{name:label});
      const inset = await field.evaluate(input => ({
        left: parseFloat(getComputedStyle(input).paddingLeft), right: parseFloat(getComputedStyle(input).paddingRight),
        height: input.getBoundingClientRect().height
      }));
      assert(inset.left >= 36 && inset.right >= 12 && inset.height >= 36, JSON.stringify(inset));
    }
    await checkSearch("Search projects");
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
    assert.equal(await page.getByRole("link", { name: "Sign up" }).getAttribute("href"), "https://www.engacademi.org/register");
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
    await open("branch-manage");
    await checkSearch("Find a branch");
    await page.getByRole("searchbox",{name:"Find a branch"}).fill("mesh");
    assert.equal(await page.locator(".bm-match").count(),1);
    await page.getByRole("button",{name:"Refresh branches"}).click();
    assert.equal(await page.getByRole("searchbox",{name:"Find a branch"}).inputValue(),"");
    assert.equal(await page.locator(".bm-row").count(),5);
    assert.equal(await page.locator(".bm-wires").getAttribute("data-edges"),"5");
    await page.getByRole("button",{name:"Current branch · main",exact:true}).click();
    assert.equal(await page.locator(".bm-footer .primary").isDisabled(),true);
    await page.getByRole("button",{name:"Fetched branch · trunk/wide-bore",exact:true}).click();
    assert.equal(await page.locator(".bm-footer .primary").isEnabled(),true);
    assert.match(await page.locator(".bm-info").innerText(),/Fetched branch/);
    await shot("branch-map");
    await page.locator(".bm-footer .primary").click();
    await page.waitForURL(u=>u.hash==="#geometry");
    assert.equal(await page.locator("#source").inputValue(),"trunk/wide-bore");
    await page.locator(".bm-link").click();
    await page.waitForURL(u=>u.hash==="#branch-manage");
    await page.locator(".bm-node").first().focus();
    await page.keyboard.press("End");
    assert.equal(await page.locator(".bm-selected").getAttribute("data-revision"),"234cb6a");
    await page.keyboard.press("Home");
    assert.equal(await page.locator(".bm-selected").getAttribute("data-revision"),"a49d8c2");
    const isolated=await page.evaluate(()=>{
      const long="thermal/qualification/"+"revise-clearance-".repeat(9);
      dispose();
      dispose=BranchMap.mount(document.querySelector("#branch-map"),{
        rows:[...BranchMap.example,{id:"2103104",title:"Independent thermal model",lane:2,parents:[],refs:[{name:long,fetched:true}]}],
        source:long,compare:()=>{}
      });
      return long;
    });
    await settled();
    assert.equal(await page.locator(".bm-wires").getAttribute("data-edges"),"5");
    assert.equal(await page.locator(".bm-info strong").innerText(),isolated);
    await shot("branch-map-isolated");
    await page.setViewportSize({width:390,height:844});
    await settled();
    assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth>innerWidth),false);
    await page.locator(".bm-ref").last().scrollIntoViewIfNeeded();
    assert.equal(await page.locator(".bm-ref").last().isVisible(),true);
    await shot("branch-map-narrow");
    await page.setViewportSize({width:1440,height:900});
    await open("geometry");
    await page.locator("#source").selectOption("wide-bore");
    await open("curves");
    assert.equal(await page.locator(".csv-sheet table").count(), 2);
    assert.equal(await page.locator(".csv-sheet tbody tr").count(), 10);
    assert.equal(await page.locator("[data-chart]").inputValue(), "Line");
    await page.getByRole("button", {name:"Sheets", exact:true}).click();
    assert.equal(await page.locator(".csv-sheet table:visible").count(), 2);
    await shot("curves-sheets");
    assert.equal(await page.locator(".csv-sheet canvas:visible").count(), 0);
    await page.getByRole("button", {name:"Chart", exact:true}).click();
    await page.locator("[data-chart]").selectOption("Bar");
    await page.locator("[data-x]").selectOption("1");
    await page.locator("[data-y]").selectOption("0");
    assert.equal(await page.locator(".csv-sheet canvas:visible").count(), 2);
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
      await page.locator(".change-heading").click();
      assert.equal(await diff.getAttribute("aria-pressed"), "false");
      await diff.click();
      const background = await first.evaluate((c) => {
        const pixels = c.getContext("2d").getImageData(0, 0, c.width, c.height).data;
        for (let y = 8; y < c.height - 8; y += 8)
          for (let x = 8; x < c.width - 8; x += 8) {
            const blank = [-3, 0, 3].every(dy => [-3, 0, 3].every(dx => !pixels[4*((y+dy)*c.width+x+dx)+3]));
            if (blank) return {x:x*c.clientWidth/c.width,y:y*c.clientHeight/c.height};
          }
        return null;
      });
      if (background) {
        await first.click({position:background});
        assert.equal(await diff.getAttribute("aria-pressed"), "false");
      }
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
    for (const id of ["open", "geometry", "schematic", "curves", "merge", "status", "branch-manage"]) {
      await open(id);
      assert.equal(
        await page.evaluate(
          () => document.documentElement.scrollWidth > innerWidth,
        ),
        false,
        id,
      );
    }
    for (const width of [390, 720, 1240]) {
      await page.setViewportSize({width, height: 844});
      for (const [id, label, target] of [["pull","Pull","main"],["push","Push","wide-bore"]]) {
        await open("geometry");
        const control = page.getByRole("link", {name: label, exact: true});
        await checkSyncControl(control, label);
        await control.click();
        await page.waitForURL(url => url.hash === "#" + id);
        const action = label + " " + target;
        await checkSyncControl(page.getByRole("link", {name:action, exact:true}), action);
        const confirm = page.getByRole("button", {name:action, exact:true});
        await checkSyncControl(confirm, action);
        await confirm.click();
        assert.match(await page.locator("#result").innerText(), /now points to/);
      }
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
