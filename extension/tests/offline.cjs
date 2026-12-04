"use strict";
// Run with a locally installed Playwright and Chromium. No production profile or host needed.
const { chromium } = require("playwright-core");
const fs = require("node:fs");
const path = require("node:path");
const assert = require("node:assert/strict");
const vm = require("node:vm");
const source = name => fs.readFileSync(path.join(__dirname, "..", name), "utf8");

function relayChecks() {
  const hook = () => ({ addListener(fn) { this.emit = fn; } });
  const createPort = () => ({
    name: "gloside-local", sender: { id: "test", tab: {}, frameId: 0 },
    onMessage: hook(), onDisconnect: hook(), sent: [],
    postMessage(m) { this.sent.push(m); }, disconnect() { this.closed = true; }
  });
  const onConnect = hook(), hosts = [];
  const chrome = { action: { onClicked: hook() }, runtime: {
    id: "test", onConnect, connectNative(name) {
      assert.equal(name, "com.gloside.translate");
      const connection = createPort();
      hosts.push(connection);
      return connection;
    }
  }};
  vm.runInNewContext(source("worker.js"), { chrome });
  for (const lines of [[], ["x".repeat(1501)], Array(9).fill("Ok"), ["one\ntwo"], [""]]) {
    const port = createPort();
    onConnect.emit(port);
    port.onMessage.emit({ lines, to_english: false });
    assert(port.closed);
  }
  assert.equal(hosts.length, 0);
  const a = createPort(), b = createPort();
  onConnect.emit(a); onConnect.emit(b);
  for (const port of [a,b]) port.onMessage.emit({ lines: ["A"], to_english: true, extra: 1 });
  assert.deepEqual(Object.keys(hosts[0].sent[0]).sort(), ["lines","to_english"]);
  hosts[0].onMessage.emit({ translations: ["OK"] });
  assert.equal(a.sent[0].translations[0], "OK");
  assert.equal(b.sent.length, 0);
  hosts[1].onMessage.emit({ translations: [] });
  assert(b.closed && hosts[1].closed);
  a.onDisconnect.emit();
  assert(hosts[0].closed);
}

(async () => {
  relayChecks();
  const browser = await chromium.launch({ headless:true, executablePath:process.env.CHROMIUM_PATH || undefined });
  try {
    const page = await browser.newPage({offline:true});
    page.setDefaultTimeout(4000);
    const errors = [];
    page.on("pageerror", e => errors.push(e.message));
    await page.setContent('<main><h1>Hello</h1><p>See <b>this</b> page.</p>' +
      '<form><p>PRIVATE form</p><input type="password" value="PRIVATE"></form>' +
      '<p contenteditable>PRIVATE editor</p><p hidden>PRIVATE hidden</p><p style="opacity:0">PRIVATE</p>' +
      '<aside aria-hidden="true"><p>PRIVATE menu</p></aside><p><span style="display:none">PRIVATE</span> Hello</p>' +
      '<code>PRIVATE code</code><div data-sensitive><p>PRIVATE</p></div><p>新建任务</p>' +
      '<p>' + 'A'.repeat(1501) + '</p><p>' + 'b'.repeat(1100) + '</p><p>' + 'c'.repeat(900) + '</p>' +
      Array.from({length:11}, (_,i)=>'<p>row '+i+'</p>').join('')+'</main>');
    await page.evaluate(() => {
      window.requests = [];
      const attach = Element.prototype.attachShadow;
      // Expose only this synthetic document's test panel to Playwright.
      Element.prototype.attachShadow = function () {return attach.call(this,{mode:"open"});};
      Object.defineProperty(window,"chrome",{value:Object.assign(window.chrome ?? {}, {
        i18n:{getUILanguage:()=>"en"},runtime:{connect() {
          const port = { onDisconnect:{addListener(fn){this.fn=fn;}}, onMessage:{addListener(fn){this.fn=fn;}},
            disconnect(){},postMessage(req){
              window.requests.push(req);
              const respond=()=>this.onMessage.fn({translations:req.lines.map(s=>"<i>"+s.slice(0,12)+"</i>")});
              if (window.hold) window.resume=respond; else queueMicrotask(respond);
            }};
          return port;
        }}
      })});
    });
    const original=await page.locator("main").innerHTML();
    for(let i=0;i<2;i++) await page.addScriptTag({content:source("page.js")});
    const click = name => page.getByRole("button",{name,exact:true}).click();
    await click("Translate page");
    await page.getByText("Translated 15 blocks.",{exact:false}).waitFor();
    const reqs = await page.evaluate(()=>requests);
    assert(reqs.length>=3 && reqs.every(r=>r.lines.length<=8 && r.lines.join("").length<=1500 && !r.to_english));
    assert(!JSON.stringify(reqs).includes("PRIVATE"));
    assert(reqs[0].lines.includes("See this page."));
    assert.equal(await page.locator("[data-gloside] i").count(),0);
    await click("Restore");
    assert.equal(await page.locator("main").innerHTML(),original);
    await page.getByRole("combobox").selectOption({index:1});
    await click("Translate page");
    await page.locator("[data-gloside][lang=en]").waitFor();
    assert.deepEqual(await page.evaluate(()=>requests.at(-1)),{lines:["新建任务"],to_english:true});
    await click("Restore");
    await page.evaluate(()=>window.hold=true);
    await click("Translate page");
    assert(await page.getByRole("button", {name:"Translating…"}).isDisabled());
    assert.equal(await page.getByRole("status").getAttribute("data-state"), "working");
    await click("Restore");
    await page.evaluate(()=>window.resume());
    await page.evaluate(()=>new Promise(requestAnimationFrame));
    assert.equal(await page.locator("main").innerHTML(),original);
    await click("Translate page");
    await page.evaluate(()=>{[...document.querySelectorAll("main > p")].find(p=>p.textContent==="新建任务").textContent="已更改";window.resume();});
    await page.evaluate(()=>new Promise(requestAnimationFrame));
    assert.equal(await page.locator("[data-gloside]").count(),0);
    await click("Close and restore");
    await page.setViewportSize({width:320,height:290});
    await page.evaluate(()=>{window.chrome.i18n.getUILanguage=()=>"zh-CN";});
    await page.addScriptTag({content:source("page.js")});
    const card = page.getByRole("region",{name:"Gloside 网页翻译"});
    assert(await card.evaluate(el=>el.scrollWidth<=el.clientWidth));
    assert(await page.getByRole("button",{name:"翻译此页"}).evaluate(el=>el.matches(":focus")));
    await page.keyboard.press("Escape");
    assert.equal(await card.count(),0);
    assert.deepEqual(errors,[]);
    console.log("PASS: relay limits/isolation, privacy, batch sizes, bilingual rendering, undo, stale replies");
  } finally { await browser.close(); }
})().catch(e=>{console.error(e);process.exitCode=1;});
