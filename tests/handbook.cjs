// Optional maintainer check for the static handbook. No production JS runtime.
const { chromium } = require(process.env.PW || 'playwright-core')
const { pathToFileURL } = require('node:url')
const { resolve } = require('node:path')
const { mkdirSync, existsSync } = require('node:fs')
const assert = require('node:assert/strict')
const dest = process.argv[2] || 'target/handbook'
const file = pathToFileURL(resolve(process.argv[3] || 'docs/REPORT.html')).href
mkdirSync(dest, {recursive:true})
const errors = []
;(async () => {
  const browser = await chromium.launch({
    headless:true, executablePath:process.env.CHROME_BIN,
    args: ['--disable-gpu','--disable-background-networking','--disable-component-update',
      '--disable-dev-shm-usage','--no-first-run','--mute-audio','--renderer-process-limit=1']
  })
  try {
    for (const width of [1340,390,320]) {
      const ctx = await browser.newContext({ viewport:{width,height:864},offline:true })
      await ctx.addInitScript(()=>Object.defineProperty(navigator,'clipboard',{configurable:true,
        value:{writeText:async value=>{window.copiedText=value}}}))
      const page = await ctx.newPage()
      page.on('pageerror',e=>errors.push(String(e)))
      page.on('request',r=>{if(!r.url().startsWith('file:')&&!r.url().startsWith('data:'))errors.push('request')})
      await page.goto(file)
      const check = async slug=>{
        await page.locator('article#'+slug).waitFor({state:'visible'})
        assert.equal(await page.locator('article:visible').count(),1)
        assert(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth),slug+' on '+width)
      }
      const jump = async slug=>{
        await page.locator('nav a[href="#'+slug+'"]').click()
        await check(slug)
      }
      await check('report')
      assert(await page.locator('nav').evaluate(n=>n.scrollWidth<=n.clientWidth))
      assert.equal(await page.locator('#theme option').count(),8)
      assert.equal(await page.locator('#capture option').count(),10)
      if(width!==1340) await page.selectOption('#theme','ink')
      await page.locator('figure img:visible').evaluate(i=>i.decode())
      await page.screenshot({path:dest+'/report-'+width+'.png'})
      await page.locator('.capture:visible').click()
      await page.locator('dialog[open] img').evaluate(i=>i.decode())
      await page.keyboard.press('Escape')
      await page.locator('dialog').waitFor({state:'hidden'})
      await page.selectOption('#capture','6')
      await page.locator('figure img:visible').evaluate(i=>i.decode())
      assert((await page.locator('.capture img:visible').getAttribute('alt')).includes('联调'))
      for(const slug of ['integration','api','sources','testing','readme'])await jump(slug)
      await jump('api')
      await page.fill('#filter','播放')
      assert.equal(await page.locator('details:visible').count(),1)
      await page.locator('summary:visible').click()
      const example = JSON.parse(await page.locator('details:visible pre').last().innerText())
      assert.equal(example.encrypted,false)
      await page.locator('details:visible button').first().click()
      await page.getByText(/已复制|已选中/).first().waitFor({timeout:3000})
      assert((await page.evaluate(()=>window.copiedText)).startsWith('/api/play/'))
      await page.screenshot({path:dest+'/api-'+width+'.png'})
      await page.fill('#filter','no matches')
      assert(await page.locator('#empty').isVisible())
      await page.fill('#filter','')
      assert.equal(await page.locator('details[data-key]:visible').count(),8)
      await jump('integration')
      await page.fill('#fault','429')
      const filtered=page.locator('#fault-none + .table tbody tr:visible')
      assert.equal(await filtered.count(),1)
      assert((await filtered.innerText()).includes('RATE_LIMITED'))
      await page.fill('#fault','')
      await page.locator('.todo input').first().check()
      assert((await page.locator('#record code').innerText()).includes('1 / 7'))
      await page.locator('#integration a[href="#rust-example"]').click()
      await page.locator('#rust-example pre').waitFor({state:'visible'})
      await page.screenshot({path:dest+'/code-'+width+'.png'})
      if(width===1340) {
        for(const option of await page.locator('#theme option').all()) {
          const id=await option.getAttribute('value')
          await page.selectOption('#theme',id)
          assert.equal(await page.locator('html').getAttribute('data-theme'),id)
        }
        const links = await page.locator('a').evaluateAll(links=>links.map(a=>a.getAttribute('href')))
        for(const link of links) {
          if(link.startsWith('https://'))continue
          if(link.startsWith('#'))assert(await page.locator(link).count()===1,link)
          else assert(existsSync(new URL(link,file)),link)
        }
      }
      console.log('PASS offline reading, references, theme, capture, API, copy and Rust source at',width)
      await ctx.close()
    }
    assert.deepEqual(errors,[])
  } finally {await browser.close()}
})().catch(e=>{console.error(e);process.exitCode=1})
