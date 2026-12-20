// Usage and environment setup are documented in README.md.
const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { chromium } = require(process.env.TRUNK_PLAYWRIGHT || 'playwright');

async function capture() {
  const output = process.argv[2] ? path.resolve(process.argv[2]) : null;
  if (output) await fs.mkdir(output, { recursive: true });
  const browser = await chromium.launch({ channel: process.env.TRUNK_BROWSER_CHANNEL || 'msedge', headless: true });
  try {
    const page = await browser.newPage({ viewport: {width: 1440, height: 900}, deviceScaleFactor: 1 });
    const failures = [];
    page.on('pageerror', e => failures.push(e.message));
    page.on('requestfailed', request => failures.push(request.url() + ' ' + request.failure().errorText));
    page.on('request', r => { if (/^https?:/.test(r.url())) failures.push('External request: ' + r.url()); });
    const file = relative => pathToFileURL(path.resolve(__dirname, relative)).href;
    async function open(relative, hash) {
      await page.goto(file(relative) + '#' + hash);
      await page.evaluate(async () => {
        await document.fonts.ready;
        await Promise.all([...document.images].map(img => img.decode()));
        await new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
      });
      assert.equal(await page.evaluate(() => document.fonts.check('14px Podkova') &&
        [...document.fonts].some(f => f.family === 'Podkova' && f.status === 'loaded')), true);
    }
    await open('index.html','library');
    const catalog = await page.evaluate(() => TRUNK_FLOWS);
    assert.equal(new Set(catalog.map(f => f.id)).size, catalog.length);
    assert.equal(await page.locator('.flow-link').count(), catalog.length);
    await page.locator('#search').fill('schematic');
    assert(await page.locator('.flow-link').count() > 0);
    assert(await page.locator('.flow-link').count() < catalog.length);
    await page.locator('#search').fill('no matching example query');
    assert.equal(await page.locator('.flow-link').count(),0);
    await page.locator('#search').fill('');
    if(output) await page.screenshot({path:path.join(output,'library.png')});
    for(const flow of catalog) {
      await open('index.html',flow.id);
      assert.equal(await page.locator('h1').innerText(),flow.title,flow.id);
      assert.equal(await page.locator('.terminal-help code').textContent(),flow.command,flow.id);
      assert.equal(await page.locator('.rail-list [aria-current]').innerText(),flow.title);
      assert.equal(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth),false,flow.id);
      if(output) await page.screenshot({path:path.join(output,flow.id+'.png')});
      for(const field of await page.locator('input[required],textarea[required]').all()){
        if(await field.getAttribute('type')==='checkbox') await field.check();
        else if((await field.inputValue()).trim()==='') await field.fill('sample');
      }
      await page.getByRole('button',{name:flow.action,exact:false}).click();
      assert(await page.locator('#result').innerText(),flow.id);
      if(flow.next) assert.equal(await page.locator('#result a').getAttribute('href'),'#'+flow.next);
      if(flow.id==='artifact-store'){
        await page.locator('#choice').selectOption({index:1});
        await page.getByRole('button',{name:flow.action}).click();
        assert.match(await page.locator('#result').innerText(), /enough capacity/);
        assert.equal(await page.locator('#result a').count(),0);
      }
      assert.equal(await page.evaluate(() => [...document.querySelectorAll('#content *')].filter(el=>
        el.textContent.trim() && !el.children.length && !getComputedStyle(el).fontFamily.includes('Podkova')).length),0,flow.id);
    }
    const specimens = [
      ['../desktop/index.html', 'compare','../desktop/compare.png'],
      ['../desktop/index.html', 'results','../desktop/results.png'],
      ['../desktop/index.html', 'merge','../desktop/merge.png'],
      ['../mockup.html', 'design','../design.png'],
      ['../mockup.html', 'results','../results.png'],
      ['../mockup.html', 'merge','../merge.png'],
    ];
    for(const [relative,hash,png] of specimens){
      await page.goto('about:blank');
      if(relative==='../mockup.html') await page.setViewportSize({width:1320,height:820});
      await open(relative,hash);
      if(relative.includes('desktop') && hash==='merge') assert(await page.locator('dialog').isVisible());
      if(process.argv.includes('--refresh-specimens')) await page.screenshot({path:path.resolve(__dirname,png)});
    }
    await page.setViewportSize({width:390,height:844});
    for (const id of ['library','sign-in','geometry','schematic','terminal','merge']){
      await open('index.html',id);
      assert.equal(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth),false,id+' on narrow screen');
    }
    assert.deepEqual(failures,[]);
    console.log(catalog.length+' workflow routes, all form actions, command mappings, annotations, responsive layouts, font loads and six comparison states passed.');
  } finally { await browser.close(); }
}
capture().catch(e=>{console.error(e);process.exitCode=1;});
