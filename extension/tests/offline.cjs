"use strict";
// Run with a locally installed Playwright and Chromium. No production profile or host needed.
const { chromium } = require("playwright-core");
const fs = require("node:fs");
const path = require("node:path");
const assert = require("node:assert/strict");
const vm = require("node:vm");
const source = name => fs.readFileSync(path.join(__dirname, "..", name), "utf8");

async function openSettings(page, name = "Translation settings") {
  const bubble = page.locator(".bubble:visible");
  const settings = page.getByRole("button", {name, exact:true});
  await bubble.hover();
  await settings.waitFor();
  const b = await bubble.boundingBox(), s = await settings.boundingBox();
  assert(b && s && (s.x+s.width<=b.x+1 || b.x+b.width<=s.x+1), "Settings should sit beside the bubble");
  assert(s.x>=0 && s.y>=0 && s.x+s.width<=page.viewportSize().width && s.y+s.height<=page.viewportSize().height);
  await page.mouse.move(s.x+s.width/2,s.y+s.height/2,{steps:8});
  await settings.click();
  await page.getByRole("combobox").waitFor();
}

async function relayChecks() {
  const hook = () => ({ addListener(fn) { this.emit = fn; } });
  const createPort = () => ({
    name: "gloside-local", sender: { id: "test", tab: {}, frameId: 0 },
    onMessage: hook(), onDisconnect: hook(), sent: [],
    postMessage(m) { this.sent.push(m); }, disconnect() { this.closed = true; }
  });
  const onConnect = hook(), onMessage = hook(), hosts = [], queries = [];
  const chrome = { action: { onClicked: hook() }, runtime: {
    id: "test", onConnect, onMessage,
    async sendNativeMessage(name, message) {
      queries.push([name, JSON.stringify(message)]);
      return {provider:"offline",extra:"do not forward"};
    },
    connectNative(name) {
      assert.equal(name, "com.gloside.translate");
      const connection = createPort();
      hosts.push(connection);
      return connection;
    }
  }};
  vm.runInNewContext(source("worker.js"), { chrome, setTimeout, clearTimeout });
  const provider = await new Promise((resolve,reject) => {
    const timer = setTimeout(()=>reject(new Error("Provider lookup timed out")),2000);
    const done = result => {clearTimeout(timer); resolve(result);};
    const result = onMessage.emit({type:"provider",extra:"do not forward"},createPort().sender,done);
    if (result?.then) result.then(done,reject);
  });
  assert.deepEqual(queries,[["com.gloside.translate",'{"type":"provider"}']]);
  assert.deepEqual(JSON.parse(JSON.stringify(provider)),{provider:"offline"});
  for (const sender of [{id:"other",tab:{},frameId:0},{id:"test",tab:{},frameId:1}]) {
    onMessage.emit({type:"provider"},sender,()=>{});
  }
  assert.equal(queries.length,1);
  for (const provider of [undefined,"other"]) {
    const port = createPort();
    onConnect.emit(port);
    port.onMessage.emit({lines:["Hello"],to_english:false,provider});
    assert(port.closed);
  }
  for (const lines of [[], ["x".repeat(1501)], Array(9).fill("Ok"), ["one\ntwo"], [""]]) {
    const port = createPort();
    onConnect.emit(port);
    port.onMessage.emit({ lines, to_english: false, provider:"offline" });
    assert(port.closed);
  }
  assert.equal(hosts.length, 0);
  const a = createPort(), b = createPort();
  onConnect.emit(a); onConnect.emit(b);
  for (const port of [a,b]) port.onMessage.emit({ lines: ["A"], to_english: true, provider:"microsoft", extra: 1 });
  assert.deepEqual(Object.keys(hosts[0].sent[0]).sort(), ["lines","provider","to_english"]);
  assert.equal(hosts[0].sent[0].provider,"microsoft");
  hosts[0].onMessage.emit({ translations: ["OK"] });
  assert.equal(a.sent[0].translations[0], "OK");
  assert.equal(b.sent.length, 0);
  hosts[1].onMessage.emit({ translations: [] });
  assert(b.closed && hosts[1].closed);
  a.onDisconnect.emit();
  assert(hosts[0].closed);
  const stale = createPort();
  onConnect.emit(stale);
  stale.onMessage.emit({lines:["Hello"],to_english:false,provider:"offline"});
  hosts[2].onMessage.emit({error:"provider_changed"});
  assert(stale.closed && hosts[2].closed);
  assert.equal(stale.sent[0].error,"provider_changed");
  assert.equal(hosts[2].sent.length,1);
}

async function persistenceChecks(browser) {
  const manifest = JSON.parse(source("manifest.json"));
  assert(manifest.permissions.includes("storage"));
  const injection = manifest.content_scripts.find(s => s.js.includes("page.js"));
  assert.deepEqual(injection.js, ["auto.js","page.js"]);
  assert(!injection.all_frames);
  for (const scheme of ["http", "https"]) {
    assert(injection.matches.some(m => [scheme+"://*/*","*://*/*"].includes(m)));
  }
  const ctx = await browser.newContext({viewport:{width:1000,height:700}});
  try {
    const saved = {}, queries = [], errors = [];
    let provider = "offline";
    await ctx.exposeFunction("readStored",()=>saved);
    await ctx.exposeFunction("saveStored",v=>{ Object.assign(saved,v); });
    await ctx.exposeFunction("queryProvider",message=>{
      queries.push(message);
      return provider ? {provider} : {};
    });
    await ctx.route("**/*",route=>route.fulfill({contentType:"text/html",
      body:'<!doctype html><html lang="en"><body><p>Sample webpage</p></body></html>'}));
    await ctx.addInitScript(()=>{
      const attach = Element.prototype.attachShadow;
      Element.prototype.attachShadow = function () {return attach.call(this,{mode:"open"});};
      Object.defineProperty(window,"chrome",{value:Object.assign(window.chrome ?? {}, {
        storage:{local:{get:()=>window.readStored(),set:v=>window.saveStored(v)},
          onChanged:{addListener(fn){window.onStorageChange=fn;},removeListener(){delete window.onStorageChange;}}},
        i18n:{getUILanguage:()=>"en"},runtime:{sendMessage:m=>window.queryProvider(m),
          connect(){throw new Error("Unexpected translation request");}}
      })});
    });
    ctx.setDefaultTimeout(4000);
    const inject = async (page, action="Translate page") => {
      for (const name of injection.js) await page.addScriptTag({content:source(name)});
      const bubble = page.getByRole("button",{name:action,exact:true});
      await bubble.waitFor();
      assert.equal(await page.getByRole("combobox").count(),0);
      return bubble;
    };
    ctx.on("page",p=>p.on("pageerror",e=>errors.push(e.message)));
    const first = await ctx.newPage();
    await first.goto("https://first.test/");
    const bubble = await inject(first);
    const initial = await bubble.boundingBox();
    await first.mouse.move(initial.x+initial.width/2,initial.y+initial.height/2);
    await first.mouse.down();
    await first.mouse.move(510,390,{steps:8});
    await first.mouse.up();
    await first.waitForFunction(async()=>Array.isArray((await window.readStored()).glosideAnchor));
    assert.deepEqual(Object.keys(saved),["glosideAnchor"]);
    assert.equal(saved.glosideAnchor.length,2);
    assert(saved.glosideAnchor.every(n=>Number.isFinite(n) && n>=0 && n<=1));
    const moved = await bubble.boundingBox();
    assert(Math.abs(moved.x+ moved.width/2-510)<3);
    await first.reload();
    const second = await ctx.newPage();
    await second.goto("https://second.test/");
    for (const p of [first,second]) {
      const restored = await inject(p);
      const handle = await restored.elementHandle();
      await p.waitForFunction(({el,x,y})=>{
        const r = el.getBoundingClientRect();
        return Math.abs(r.x-x)<=1 && Math.abs(r.y-y)<=1;
      }, {el:handle,x:moved.x,y:moved.y});
    }
    assert.deepEqual(queries,[]);
    const button = name => second.getByRole("button",{name,exact:true});
    const warning = second.getByText(/Microsoft/);
    const settings = button("Translation settings");
    assert(!await settings.isVisible());
    await button("Translate page").hover();
    await settings.waitFor();
    await second.mouse.move(0,0);
    await settings.waitFor({state:"hidden"});
    assert.deepEqual(queries,[]);
    await openSettings(second);
    await second.getByRole("button",{name:"Translate page",disabled:false}).waitFor();
    assert.deepEqual(queries,[{type:"provider"}]);
    assert(!await warning.isVisible());
    await button("Collapse Gloside").click();
    provider = "microsoft";
    // The local engine changed while collapsed. Do not send the page to a new cloud engine silently.
    await button("Translate page").click();
    await warning.waitFor();
    assert(await button("Translate page").isEnabled());
    await button("Collapse Gloside").click();
    provider = null;
    await button("Translate page").click();
    await button("Reconnect").waitFor();
    assert(await button("Translate page").isDisabled());
    assert(!await warning.isVisible());
    provider = "offline";
    await button("Reconnect").click();
    await second.getByRole("button",{name:"Translate page",disabled:false}).waitFor();
    assert(!await warning.isVisible());
    provider = "microsoft";
    await second.evaluate(()=>window.dispatchEvent(new Event("focus")));
    await warning.waitFor();
    const queryCount = queries.length;
    assert.equal(await button("Follow Chrome").getAttribute("aria-pressed"),"true");
    await button("简体中文").click();
    await second.waitForFunction(async()=> (await window.readStored()).glosideLanguage==="zh-CN");
    assert.equal(await button("简体中文").getAttribute("aria-pressed"),"true");
    await second.getByText(/网页文字.*微软/).waitFor();
    assert.equal(queries.length,queryCount);
    const hoverHints = async (action,settingsName) => {
      await button(action).hover();
      const hint = second.locator(".dock small");
      await hint.waitFor();
      assert.equal(await hint.innerText(),action);
      await button(settingsName).hover();
      assert.equal(await hint.innerText(),settingsName);
    };
    await second.reload();
    await inject(second,"开启网页翻译");
    await hoverHints("开启网页翻译","翻译设置");
    assert.equal(queries.length,queryCount);
    await button("翻译设置").click();
    await second.getByText(/网页文字.*微软/).waitFor();
    await button("跟随 Chrome").click();
    await second.waitForFunction(async()=> (await window.readStored()).glosideLanguage==="auto");
    assert.equal(await button("Follow Chrome").getAttribute("aria-pressed"),"true");
    await warning.waitFor();
    await button("Collapse Gloside").click();
    await hoverHints("Translate page","Translation settings");
    // A change in another tab must also apply while the bubble is collapsed.
    await second.evaluate(()=>window.onStorageChange({glosideLanguage:{newValue:"zh-CN"}},"local"));
    await hoverHints("开启网页翻译","翻译设置");
    assert(queries.every(q=>JSON.stringify(q)==='{"type":"provider"}'));
    assert.deepEqual(errors,[]);
    console.log("PASS: automatic bubble, refresh, cross-site position, local/cloud disclosure, unavailable host, language persistence and bilingual hover hints");
  } finally { await ctx.close(); }
}

(async () => {
  await relayChecks();
  const browser = await chromium.launch({ headless:true, executablePath:process.env.CHROMIUM_PATH || undefined });
  try {
    await persistenceChecks(browser);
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
        storage:{local:{async get(){return {};},async set(){}},onChanged:{addListener(){},removeListener(){}}},
        i18n:{getUILanguage:()=>"en"},runtime:{async sendMessage(){return {provider:"offline"};},connect() {
          const port = { onDisconnect:{addListener(fn){this.fn=fn;}}, onMessage:{addListener(fn){this.fn=fn;}},
            disconnect(){},postMessage(req){
              window.requests.push(req);
              const respond=()=>this.onMessage.fn({translations:req.lines.map(s=>
                s===window.keep ? s : "<i>"+s.slice(0,12)+"</i>")});
              if (window.hold) window.resume=respond; else queueMicrotask(respond);
            }};
          return port;
        }}
      })});
    });
    const original=await page.locator("main").innerHTML();
    for(let i=0;i<2;i++) await page.addScriptTag({content:source("page.js")});
    const button = name => page.getByRole("button",{name,exact:true});
    const click = name => button(name).click();
    const bubble = page.locator(".bubble:visible");
    const checkBounds = async locator => {
      await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));
      const rect = await locator.boundingBox();
      const size = page.viewportSize();
      assert(rect && rect.x>=0 && rect.y>=0 && rect.x+rect.width<=size.width &&
        rect.y+rect.height<=size.height, JSON.stringify({rect,size}));
    };
    await click("Collapse Gloside");
    await bubble.waitFor();
    assert.equal(await page.getByRole("combobox").count(),0);
    const box = await bubble.boundingBox();
    const [x,y] = [box.x+box.width/2,box.y+box.height/2];
    const end = {x:x>900 ? 650 : 1050,y:y>480 ? 330 : 580};
    await page.mouse.move(x,y);
    await page.mouse.down();
    await page.mouse.move(end.x,end.y,{steps:8});
    await page.mouse.up();
    await checkBounds(bubble);
    const moved = await bubble.boundingBox();
    assert(Math.abs(moved.x+moved.width/2-end.x)<3 && Math.abs(moved.y+moved.height/2-end.y)<3);
    await bubble.press("ArrowLeft");
    const shifted = await bubble.boundingBox();
    assert(shifted.x < moved.x && shifted.y === moved.y);
    await page.mouse.move(0,0);
    await page.locator("[contenteditable]").focus();
    await page.keyboard.press("Tab");
    assert(await bubble.evaluate(el=>el.matches(":focus-visible")));
    await button("Translation settings").waitFor();
    await page.keyboard.press("Tab");
    assert(await button("Translation settings").evaluate(el=>el.matches(":focus-visible")));
    await page.keyboard.press("Enter");
    await click("Collapse Gloside");
    assert.deepEqual(await bubble.boundingBox(),shifted);
    assert.equal(await page.evaluate(()=>requests.length),0);
    await page.setViewportSize({width:360,height:310});
    await checkBounds(bubble);
    // A second toolbar injection expands the existing panel instead of creating a duplicate.
    await page.addScriptTag({content:source("page.js")});
    await checkBounds(page.getByRole("region",{name:"Gloside page translation"}));
    assert.equal(await page.getByRole("combobox").count(),1);
    assert.equal(await bubble.count(),0);
    await page.setViewportSize({width:1280,height:720});
    await click("Translate page");
    await button("Restore original").waitFor();
    await openSettings(page);
    await page.getByText("Translated 16 blocks.",{exact:false}).waitFor();
    assert.match(await page.getByRole("status").innerText(),/\d+\.\d{2} s$/);
    const reqs = await page.evaluate(()=>requests);
    assert(reqs.length>=3 && reqs.every(r=>r.lines.length<=8 && r.lines.join("").length<=1500 && !r.to_english && r.provider==="offline"));
    assert(!JSON.stringify(reqs).includes("PRIVATE"));
    assert(reqs[0].lines.includes("See this page."));
    assert.equal(await page.locator("[data-gloside] i").count(),0);
    assert.equal(await page.getByRole("button",{name:"Close and restore"}).count(),0);
    await page.keyboard.press("Escape");
    await bubble.waitFor();
    assert.equal(await page.locator("[data-gloside]").count(),16);
    await click("Restore original");
    assert.equal(await page.evaluate(()=>requests.length),reqs.length);
    assert.equal(await page.locator("main").innerHTML(),original);
    assert.equal(await bubble.getAttribute("aria-label"),"Translate page");
    // One tap should translate without opening settings. Toggle back without a new request.
    await bubble.click();
    await button("Restore original").waitFor();
    assert.equal(await bubble.getAttribute("aria-pressed"),"true");
    assert.equal(await bubble.getAttribute("data-state"),"translated");
    assert.equal(await page.getByRole("combobox").count(),0);
    assert.equal(await page.locator("[data-gloside]").count(),16);
    const translatedCount = await page.evaluate(()=>requests.length);
    assert(translatedCount > reqs.length);
    await click("Restore original");
    assert.equal(await page.evaluate(()=>requests.length),translatedCount);
    assert.equal(await bubble.getAttribute("aria-pressed"),"false");
    assert.equal(await page.locator("main").innerHTML(),original);
    await page.evaluate(()=>window.hold=true);
    await bubble.click();
    await button("Cancel translation").waitFor();
    assert.equal(await bubble.getAttribute("data-state"),"working");
    await page.waitForFunction(()=>typeof window.resume === "function");
    await click("Cancel translation");
    await page.evaluate(()=>{window.resume();window.hold=false;});
    await page.evaluate(()=>new Promise(requestAnimationFrame));
    assert.equal(await page.locator("main").innerHTML(),original);
    assert.equal(await bubble.getAttribute("aria-label"),"Translate page");
    await openSettings(page);
    await page.getByRole("combobox").selectOption({index:1});
    await click("Translate page");
    await page.locator("[data-gloside][lang=en]").waitFor();
    assert.deepEqual(await page.evaluate(()=>requests.at(-1)),{lines:["新建任务"],to_english:true,provider:"offline"});
    await openSettings(page);
    const translationState = async () => ({
      direction:await page.getByRole("combobox").evaluate(el=>el.selectedIndex),
      html:await page.locator("main").innerHTML(),
      requests:await page.evaluate(()=>requests.length)
    });
    const beforeSwitch = await translationState();
    const stats = await page.getByRole("status").innerText();
    await click("简体中文");
    assert.match(await page.getByRole("status").innerText(),/已翻译 1 个文本块/);
    assert.deepEqual(await translationState(),beforeSwitch);
    await click("收起 Gloside");
    await button("恢复原文").hover();
    await page.locator(".dock small").waitFor();
    assert.equal(await page.locator(".dock small").innerText(),"恢复原文");
    await openSettings(page,"翻译设置");
    await click("English");
    assert.equal(await button("English").getAttribute("aria-pressed"),"true");
    assert.equal(await page.getByRole("status").innerText(),stats);
    assert.deepEqual(await translationState(),beforeSwitch);
    await click("Restore");
    await page.evaluate(()=>window.hold=true);
    await click("Translate page");
    assert(await page.getByRole("button", {name:"Translating…"}).isDisabled());
    assert.equal(await page.getByRole("status").getAttribute("data-state"), "working");
    const pendingCount = await page.evaluate(()=>requests.length);
    await click("简体中文");
    assert(await button("翻译中…").isDisabled());
    assert.match(await page.getByRole("status").innerText(),/翻译中.*0 \/ 1/);
    await click("跟随 Chrome");
    assert(await button("Translating…").isDisabled());
    assert.equal(await page.evaluate(()=>requests.length),pendingCount);
    await click("Collapse Gloside");
    await page.evaluate(()=>window.resume());
    await page.locator("[data-gloside][lang=en]").waitFor();
    await openSettings(page);
    assert.equal(await page.evaluate(()=>requests.length),pendingCount);
    assert.equal(await page.getByRole("status").getAttribute("data-state"),"done");
    await click("Restore");
    assert.equal(await page.locator("main").innerHTML(),original);
    await click("Translate page");
    await click("Restore");
    await page.evaluate(()=>window.resume());
    await page.evaluate(()=>new Promise(requestAnimationFrame));
    assert.equal(await page.locator("main").innerHTML(),original);
    await click("Translate page");
    await page.evaluate(()=>{[...document.querySelectorAll("main > p")].find(p=>p.textContent==="新建任务").textContent="已更改";window.resume();});
    await page.evaluate(()=>new Promise(requestAnimationFrame));
    assert.equal(await page.locator("[data-gloside]").count(),0);
    await page.evaluate(()=>window.dispatchEvent(new Event("pagehide")));
    await page.setViewportSize({width:320,height:290});
    await page.evaluate(()=>{window.chrome.i18n.getUILanguage=()=>"zh-CN";});
    await page.addScriptTag({content:source("page.js")});
    const card = page.getByRole("region",{name:"Gloside 网页翻译"});
    assert(await card.evaluate(el=>el.scrollWidth<=el.clientWidth));
    assert(await page.getByRole("button",{name:"翻译此页"}).evaluate(el=>el.matches(":focus")));
    await page.keyboard.press("Escape");
    assert.equal(await card.count(),0);
    await openSettings(page,"翻译设置");
    assert.equal(await card.locator("header > button").count(),1);
    assert.equal(await card.locator("header > button").innerText(),"−");
    await page.evaluate(()=>window.dispatchEvent(new Event("pagehide")));
    await page.setViewportSize({width:960,height:640});
    await page.evaluate(()=>{window.hold=false;});
    await page.setContent('<p style="font:11px SimSun;letter-spacing:3px;text-transform:uppercase;' +
      'text-shadow:2px 1px black;-webkit-text-stroke:1px red;color:#eee;background:#151515">测试文字</p>');
    const originalStyle = await page.locator("p").getAttribute("style");
    await page.addScriptTag({content:source("page.js")});
    await page.getByRole("combobox").selectOption({index:1});
    await click("翻译此页");
    const note = page.locator("[data-gloside]");
    await note.waitFor();
    const css = await note.evaluate(el => {
      const s = getComputedStyle(el);
      return [s.fontSize, s.letterSpacing, s.textTransform, s.textShadow, s.webkitTextStrokeWidth,
        s.opacity, s.color, s.fontFamily.includes("SimSun")];
    });
    assert.deepEqual(css,["13px","normal","none","none","0px","1","rgb(238, 238, 238)",false]);
    await openSettings(page,"翻译设置");
    await click("恢复原文");
    assert.equal(await page.locator("body p").getAttribute("style"),originalStyle);
    await page.evaluate(()=>window.dispatchEvent(new Event("pagehide")));
    await page.setContent('<header><a href="#top">SAMPLE STUDIO</a><button>中文 / EN</button></header>' +
      '<a href="#x">Explore my services <span aria-hidden="true">→</span></a>' +
      '<ul><li><a href="#y"><svg><title>PRIVATE</title></svg>Ways to work together ↓</a></li></ul>' +
      '<button>Work with me<span data-private>PRIVATE</span><span hidden>PRIVATE</span>' +
      '<span aria-hidden="true">PRIVATE</span><i style="opacity:0">PRIVATE</i></button>');
    const before = await page.locator("body").innerHTML();
    await page.addScriptTag({content:source("page.js")});
    for (const name of ["暗色", "纯白", "纸间"]) {
      await click(name);
      assert.equal(await page.getByRole("button",{name}).getAttribute("aria-pressed"),"true");
    }
    await click("翻译此页");
    await page.locator("[data-gloside]").first().waitFor();
    await openSettings(page,"翻译设置");
    await page.getByText("已翻译 3 个文本块。").waitFor();
    assert.deepEqual(await page.evaluate(()=>requests.at(-1).lines),
      ["Explore my services","Ways to work together","Work with me"]);
    await click("恢复原文");
    assert.equal(await page.locator("body").innerHTML(),before);
    // A stale lang attribute must not force the wrong direction on a quick translation.
    for (const [lang,text,toEnglish] of [["zh-CN","Read the latest updates",false],["en","欢迎查看更新内容",true]]) {
      await page.evaluate(()=>window.dispatchEvent(new Event("pagehide")));
      await page.setContent('<html lang="'+lang+'"><body><p>'+text+'</p></body></html>');
      for (const name of ["auto.js","page.js"]) await page.addScriptTag({content:source(name)});
      await click("开启网页翻译");
      await page.locator("[data-gloside]").waitFor();
      assert.deepEqual(await page.evaluate(()=>requests.at(-1)),{lines:[text],to_english:toEnglish,provider:"offline"});
      await click("恢复原文");
      assert.equal(await page.locator("[data-gloside]").count(),0);
    }
    // A long paragraph is a single reversible annotation even across several
    // messages. Inspect the exact chunks and order with the synthetic relay.
    const reset = async text => {
      await page.evaluate(()=>window.dispatchEvent(new Event("pagehide")));
      await page.setContent("<main><p></p></main>");
      await page.evaluate(t=>{
        document.querySelector("p").textContent=t;
        window.requests=[]; window.hold=false; window.resume=null;
      },text);
      for (const name of ["auto.js","page.js"]) await page.addScriptTag({content:source(name)});
      await button("开启网页翻译").waitFor();
    };
    const sentences = Array.from({length:19},(_,i)=>"第"+(i+1)+"段，请保留原文，并确认在没有独立显卡的情况下仍然可以翻译。");
    for (const [text,n] of [
      ["a".repeat(1099),1], ["b".repeat(1100),1], ["c".repeat(1101),2],
      ["d".repeat(1096)+"👩‍💻"+"e".repeat(30),2],
      ["文".repeat(367),2], [sentences.join(""),19]
    ]) {
      await reset(text);
      await click("开启网页翻译");
      await button("恢复原文").waitFor();
      const messages=await page.evaluate(()=>requests);
      const pieces=messages.flatMap(r=>r.lines);
      assert.equal(pieces.length,n);
      assert.equal(pieces.join(""),text);
      assert(pieces.every(part=>part.trim() && Buffer.byteLength(part)<=1100));
      assert(messages.every(r=>r.lines.length<=8 && r.lines.join("").length<=1500));
      if(text.includes("👩‍💻")) assert(pieces[1].startsWith("👩‍💻"));
      if(n===19) assert.deepEqual(pieces,sentences);
      assert.equal(await page.locator("[data-gloside]").count(),1);
      assert.equal(await page.locator("[data-gloside]").textContent(),
        pieces.map(s=>"<i>"+s.slice(0,12)+"</i>").join(messages[0].to_english?" ":""));
      await click("恢复原文");
      assert.equal(await page.locator("main p").textContent(),text);
    }
    await reset(sentences.join(""));
    await page.evaluate(s=>window.keep=s,sentences[8]);
    await click("开启网页翻译");
    await page.getByRole("status").filter({hasText:"保留了部分原文"}).waitFor();
    assert.equal(await page.locator("[data-gloside]").count(),1);
    await click("恢复原文");
    await page.evaluate(()=>window.keep=null);
    for (const cancel of [true,false]) {
      await reset(sentences.join(""));
      await page.evaluate(()=>window.hold=true);
      await click("开启网页翻译");
      await page.waitForFunction(()=>requests.length===1);
      await page.evaluate(()=>window.resume());
      await page.waitForFunction(()=>requests.length===2);
      assert.equal(await page.locator("[data-gloside]").count(),0);
      if(cancel) await page.locator(".bubble:visible").click();
      else await page.evaluate(()=>document.querySelector("main p").textContent="正文更新了");
      await page.evaluate(()=>window.resume());
      await page.evaluate(()=>new Promise(requestAnimationFrame));
      if(!cancel) await page.getByRole("status").filter({hasText:"跳过 1 段"}).waitFor();
      assert.equal(await page.locator("[data-gloside]").count(),0);
      assert.equal(await page.evaluate(()=>requests.length),2);
    }
    console.log("PASS: UTF-8 boundaries, whole graphemes, multi-batch paragraphs, mid-block cancellation and stale-page warning");
    assert.deepEqual(errors,[]);
    console.log("PASS: one-click translate/restore/cancel, hover settings, relay isolation, privacy, batches, rendering, drag, resize, collapse, reinjection, undo, stale replies");
  } finally { await browser.close(); }
})().catch(e=>{console.error(e);process.exitCode=1;});
