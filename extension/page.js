(() => {
  "use strict";
  const auto = globalThis[Symbol.for("gloside.auto")] === true;
  delete globalThis[Symbol.for("gloside.auto")];
  const key = Symbol.for("gloside.panel");
  if (globalThis[key]?.panel?.isConnected) {
    if (!auto) globalThis[key].expand();
    return;
  }
  let zh, languageRevision = 0;
  const label = (en, cn) => zh ? cn : en;
  const panel = document.createElement("aside");
  const root = panel.attachShadow({ mode: "closed" });
  panel.style.cssText = "all:initial!important;position:fixed!important;inset:auto 16px 16px auto!important;z-index:2147483647!important";
  const style = document.createElement("style");
  style.textContent = `
    *{box-sizing:border-box}
    [hidden]{display:none!important}
    section,.dock{--paper:#fbfaf6;--ink:#193931;--muted:#53675e;--line:#d9dfd6;--surface:#fffefa;
      --soft:#e9f1eb;--main:#175c49;--hover:#124c3c;--on:#fff;--alert:#9b440f;--logo:#185e4c;--leaf:#b9e7cc;
      width:min(368px,calc(100vw - 32px));max-height:calc(100vh - 32px);overflow:auto;
      background:var(--paper);color:var(--ink);color-scheme:light;border:1px solid var(--line);border-radius:18px;
      padding:18px;font:15px/1.5 "HarmonyOS Sans SC","Segoe UI Variable Text","Segoe UI","Microsoft YaHei UI","Noto Sans SC",system-ui,sans-serif;
      box-shadow:0 12px 40px #123e3326,0 2px 6px #123e3312;overflow-wrap:anywhere}
    [data-theme=white]{--paper:#fff;--ink:#17283b;--muted:#50627a;--line:#d3dfea;--surface:#fff;
      --soft:#eaf3fc;--main:#235f9f;--hover:#174e87;--logo:#245f9d;--leaf:#c2e4ff}
    [data-theme=dark]{color-scheme:dark;--paper:#151d22;--ink:#e1ecee;--muted:#b3c5c8;--line:#394a51;
      --surface:#1e292f;--soft:#2b4145;--main:#86d5c3;--hover:#9ae3d1;--on:#0d302d;--alert:#ffba88;--logo:#266b61;--leaf:#9ee4d1}
    header,div,nav{display:flex;align-items:center;gap:9px;flex-wrap:wrap}
    strong{font-size:20px;letter-spacing:-.5px;font-weight:700}
    svg{width:31px;height:31px;border-radius:30%;background:var(--logo);pointer-events:none}
    header,.bubble{touch-action:none;user-select:none}
    header{cursor:grab}
    header:active,.bubble:active{cursor:grabbing}
    .dock{display:block;position:relative;width:44px;height:44px;max-height:none;overflow:visible;
      padding:0;border:0;background:none;box-shadow:none;direction:ltr}
    .dock::before{content:"";position:absolute;inset:2px;background:var(--surface);border:1px solid var(--line);
      border-radius:22px;box-shadow:0 3px 14px #0c302d28,0 1px 3px #0c302d19}
    .dock[data-open][data-side=left]::before{left:-36px}
    .dock[data-open][data-side=right]::before{right:-36px}
    .dock button{display:grid;place-items:center;position:absolute;inset:4px;width:36px;height:36px;
      min-height:0;padding:0;border-radius:50%;border:0;background:transparent;color:var(--ink)}
    .dock .settings{left:-33px;color:var(--muted)}
    .dock[data-side=right] .settings{left:41px}
    .dock svg{width:21px;height:21px;background:none;border-radius:0;stroke:currentColor;fill:none;
      stroke-width:1.7;stroke-linecap:round;stroke-linejoin:round}
    .dock .settings svg{width:18px;height:18px}
    .dock .bubble[data-state=translated]{background:var(--main);color:var(--on)}
    .bubble[data-state=translated]::after{content:"";position:absolute;right:-2px;bottom:-1px;width:13px;height:13px;
      background:var(--main);border:2px solid var(--surface);border-radius:50%}
    .bubble[data-state=translated]::before{content:"";position:absolute;right:2px;bottom:6px;z-index:1;
      width:7px;height:3px;border:solid var(--on);border-width:0 0 2px 2px;transform:rotate(-45deg)}
    .bubble[data-state=working]::after{content:"";position:absolute;inset:0;
      border:2px solid var(--soft);border-top-color:var(--main);border-radius:50%;animation:spin .85s linear infinite}
    @keyframes spin{to{transform:rotate(1turn)}}
    @media(prefers-reduced-motion:reduce){.bubble[data-state=working]::after{animation:none;border-color:var(--main)}}
    .dock .bubble[data-state=error]{color:var(--alert)}
    .dock small{position:absolute;top:50%;transform:translateY(-50%);right:90px;pointer-events:none;
      white-space:nowrap;background:#19251fef;color:white;border-radius:8px;padding:6px 10px;font-size:12px}
    .dock[data-side=right] small{right:auto;left:90px}
    .dock:not([data-open]) small{display:none}
    button,select{font:inherit;font-weight:500;border:1px solid var(--line);background:var(--surface);color:inherit;
      border-radius:10px;min-height:42px;padding:8px 12px;cursor:pointer}
    select{margin:17px 0 12px;width:100%}
    button:hover:enabled,select:hover:enabled{border-color:var(--main);background:var(--soft)}
    header>button{color:var(--muted);border:0;font:22px/1 "Segoe UI",sans-serif;
      min-height:30px;width:26px;padding:0;background:transparent}
    nav{margin-left:auto;background:var(--soft);border-radius:10px;gap:1px;padding:3px}
    nav button{font-size:12px;background:transparent;min-height:26px;padding:3px 7px;border:0;
      color:var(--muted);border-radius:7px}
    nav button[aria-pressed=true],nav button:hover:enabled{background:var(--surface);color:var(--main)}
    footer{display:flex;align-items:center;flex-wrap:wrap;gap:6px;margin-top:14px;color:var(--muted);font-size:13px}
    footer nav{margin-left:auto}
    footer button{white-space:nowrap}
    footer button[aria-pressed=true]{box-shadow:0 1px 3px #123e3314}
    div button{flex:1 1 auto}
    div button:first-child{background:var(--main);color:var(--on);border-color:var(--main);flex-grow:2;font-weight:600}
    div button:first-child:hover:enabled{background:var(--hover)}
    button:disabled,select:disabled{cursor:default;opacity:.65}
    button:focus-visible,select:focus-visible{outline:2px solid var(--main);outline-offset:2px}
    p{font-size:13px;color:var(--muted);margin:14px 0 0}
    p[role=status]{border-top:1px solid var(--line);padding-top:12px;display:flex;align-items:baseline;gap:8px}
    p[role=status]::before{content:"";flex:none;width:7px;height:7px;border-radius:50%;background:currentColor;align-self:center}
    p[data-state=working],p[data-state=done]{color:var(--main)}
    p[data-state=error]{color:var(--alert)}
    header{gap:6px}
    @media(max-width:395px){nav{order:1;width:100%;margin-top:4px}nav button{flex:1}header>button:first-of-type{margin-left:auto}}
  `;
  root.append(style);
  function add(parent, kind, text = "") {
    const node = document.createElement(kind);
    node.textContent = text;
    parent.append(node);
    return node;
  }
  const card = add(root, "section");
  card.dir = "ltr";
  const heading = add(card, "header");
  // Draw the desktop mark inside the shadow root without exposing extension files to sites.
  const logo = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  logo.setAttribute("viewBox", "0 0 40 40");
  logo.setAttribute("aria-hidden", "true");
  for (const [fill, d] of [
    ["#fffdf2", "M7.5 10q7-.7 11 3v18q-5-3.6-11-3Z"],
    ["var(--leaf)", "M21 13q4-3.7 11-3v17q-6-.6-11 4Z"],
    ["var(--logo)", "M20 11q6 2 8 0l-2 6-6 4Z"],
    ["#fffdf2", "M28 3c.6 6 1.5 6.8 7 7.5-5.5 1-6.4 2-7 7.5-.8-5.6-1.6-6.5-7-7.5 5.4-.8 6-1.5 7-7.5Z"]
  ]) {
    const path = document.createElementNS(logo.namespaceURI, "path");
    path.setAttribute("d", d);
    path.setAttribute("fill", fill);
    logo.append(path);
  }
  heading.append(logo);
  const dock = add(root, "span");
  dock.className = "dock";
  dock.hidden = true;
  const bubble = add(dock, "button");
  bubble.className = "bubble";
  const settings = add(dock, "button");
  settings.className = "settings";
  settings.hidden = true;
  const hint = add(dock, "small");
  hint.setAttribute("aria-hidden", "true");
  function icon(button, d) {
    const svg = logo.cloneNode(false);
    svg.setAttribute("viewBox", "0 0 24 24");
    const path = document.createElementNS(logo.namespaceURI, "path");
    path.setAttribute("d", d);
    svg.append(path);
    button.append(svg);
  }
  icon(bubble, "M2 5h12M8 2v3m4 0Q10 13 3 16M5 8q2 4 6 6m1 7 5-12 5 12m-8-4h6");
  icon(settings, "M3 7h3m5 0h10M3 17h10m5 0h3M11 7a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0M18 17a2.5 2.5 0 1 1-5 0 2.5 2.5 0 1 1 5 0");
  let hoverTimer, quickPending = false;
  function updateBubble() {
    const busy = !!job || quickPending;
    const action = busy ? label("Cancel translation", "取消翻译") : live.size
      ? label("Restore original", "恢复原文") : label("Translate page", "开启网页翻译");
    bubble.dataset.state = busy ? "working" : live.size ? "translated" :
      status.dataset.state === "error" ? "error" : "idle";
    bubble.setAttribute("aria-label", action);
    bubble.setAttribute("aria-pressed", String(!!live.size && !busy));
    hint.textContent = settings.matches(":hover") ? settings.getAttribute("aria-label") : action;
  }
  function showSettings(show) {
    clearTimeout(hoverTimer);
    dock.toggleAttribute("data-open", show);
    settings.hidden = !show;
    hint.textContent = bubble.getAttribute("aria-label");
  }
  dock.addEventListener("pointerenter", e => {
    if (e.pointerType !== "touch" && !drag)
      hoverTimer = setTimeout(() => showSettings(true), 250);
  });
  dock.addEventListener("pointerleave", () => {
    if (!root.activeElement?.matches(":focus-visible")) showSettings(false);
  });
  dock.addEventListener("focusin", e => {
    if (e.target.matches(":focus-visible")) showSettings(true);
  });
  dock.addEventListener("focusout", e => {
    if (!dock.contains(e.relatedTarget)) showSettings(false);
  });
  settings.addEventListener("pointerenter", () => { hint.textContent = settings.getAttribute("aria-label"); });
  settings.addEventListener("pointerleave", () => { hint.textContent = bubble.getAttribute("aria-label"); });
  settings.addEventListener("click", expand);
  add(heading, "strong", "Gloside");
  const themes = add(heading, "nav");
  const themeOptions = [["paper", "Paper", "纸间"], ["white", "White", "纯白"], ["dark", "Dark", "暗色"]];
  for (const [name] of themeOptions) {
    const choice = add(themes, "button");
    choice.setAttribute("aria-pressed", String(name === "paper"));
    choice.addEventListener("click", () => {
      card.dataset.theme = dock.dataset.theme = name;
      for (const item of themes.children) item.setAttribute("aria-pressed", String(item === choice));
    });
  }
  const minimize = add(heading, "button", "−");
  const direction = add(card, "select");
  const enToZh = add(direction, "option");
  const zhToEn = add(direction, "option");
  enToZh.value = "en-zh";
  zhToEn.value = "zh-en";
  direction.selectedIndex = document.documentElement.lang.toLowerCase().startsWith("zh") ? 1 : 0;
  let manualDirection = false;
  direction.addEventListener("change", () => { manualDirection = true; });
  const buttons = add(card, "div");
  const start = add(buttons, "button");
  const undo = add(buttons, "button");
  const notice = add(card, "p");
  notice.hidden = true;
  const status = add(card, "p");
  const retry = add(card, "button");
  retry.hidden = true;
  retry.addEventListener("click", () => refreshProvider(true));
  const footer = add(card, "footer");
  const languageLabel = add(footer, "span");
  const languages = add(footer, "nav");
  languages.setAttribute("role", "group");
  for (const [value, text] of [["auto", ""], ["zh-CN", "简体中文"], ["en", "English"]]) {
    const button = add(languages, "button", text);
    button.value = value;
    if (value !== "auto") button.lang = value;
    button.addEventListener("click", async () => {
      applyLanguage(value);
      try { await chrome.storage.local.set({glosideLanguage:value}); }
      catch { /* Keep the selection in this tab if storage is unavailable. */ }
    });
  }
  // Keep only UI strings and counts. Changing language never repeats a translation.
  let statusCopy = ["", ""];
  function setStatus(en, cn) {
    statusCopy = [en, cn];
    status.textContent = label(en, cn);
  }
  function applyLanguage(value) {
    ++languageRevision;
    const mode = value === "en" || value === "zh-CN" ? value : "auto";
    zh = mode === "auto" ? chrome.i18n.getUILanguage().toLowerCase().startsWith("zh") : mode === "zh-CN";
    card.lang = dock.lang = zh ? "zh-CN" : "en";
    card.setAttribute("aria-label", label("Gloside page translation", "Gloside 网页翻译"));
    settings.setAttribute("aria-label", label("Translation settings", "翻译设置"));
    themes.setAttribute("aria-label", label("Theme", "配色"));
    themeOptions.forEach(([, en, cn], i) => { themes.children[i].textContent = label(en, cn); });
    minimize.title = label("Collapse Gloside", "收起 Gloside");
    minimize.setAttribute("aria-label", minimize.title);
    direction.setAttribute("aria-label", label("Translation direction", "翻译方向"));
    enToZh.textContent = label("English → Simplified Chinese", "English → 简体中文");
    zhToEn.textContent = label("Simplified Chinese → English", "简体中文 → English");
    start.textContent = job ? label("Translating…", "翻译中…") : label("Translate page", "翻译此页");
    undo.textContent = label("Restore", "恢复原文");
    notice.textContent = label("Page text will be sent to Microsoft for translation.", "网页文字将发送给微软进行翻译。");
    retry.textContent = label("Reconnect", "重新连接");
    languageLabel.textContent = label("UI language", "界面语言");
    languages.setAttribute("aria-label", languageLabel.textContent);
    languages.firstElementChild.textContent = label("Follow Chrome", "跟随 Chrome");
    for (const button of languages.children) button.setAttribute("aria-pressed", String(button.value === mode));
    status.textContent = label(...statusCopy);
    updateBubble();
  }
  let provider, checking = false, queryId = 0;
  async function refreshProvider(focus = false, quick = false) {
    if ((card.hidden && !quick) || job) return;
    const id = ++queryId;
    const previous = provider;
    checking = true;
    if (focus) minimize.focus({preventScroll:true});
    start.disabled = true;
    retry.hidden = true;
    if (!previous) setStatus("Checking desktop engine…", "正在查询桌面端引擎…");
    let reply;
    try { reply = await chrome.runtime.sendMessage({type:"provider"}); }
    catch { /* Extension reloaded or host unavailable. */ }
    if (id !== queryId || !panel.isConnected) return;
    checking = false;
    const value = reply?.provider;
    provider = value === "offline" || value === "microsoft" ? value : null;
    notice.hidden = provider !== "microsoft";
    retry.hidden = !!provider;
    start.disabled = checking || !provider;
    if (!provider) {
      status.dataset.state = "error";
      setStatus("Start the Gloside desktop app and reconnect.", "请启动 Gloside 桌面应用后重新连接。");
    } else if (previous !== provider || !status.dataset.state) {
      status.dataset.state = "idle";
      if (provider === "offline") setStatus("Offline · On this device", "本地离线 · 仅在本机处理");
      else setStatus("Cloud translation", "云端翻译");
    }
    place();
    if (focus && !card.hidden && root.activeElement === minimize)
      (provider ? start : retry).focus({preventScroll:true});
    if (quick) {
      quickPending = false;
      updateBubble();
      if (!provider || (previous === "offline" && provider === "microsoft")) openCard();
      else translate();
    }
  }
  function onFocus() { void refreshProvider(); }
  status.setAttribute("role", "status");
  document.documentElement.append(panel);
  // The bubble is the anchor. Opening a large card near an edge must not move it.
  const clamp = (v, max) => Math.max(8, Math.min(v, max - 8));
  const viewport = () => [document.documentElement.clientWidth, window.innerHeight];
  let anchor = [1, .62];
  function applyAnchor(value) {
    if (drag || !Array.isArray(value) || value.length !== 2 ||
        !value.every(v => Number.isFinite(v) && v >= 0 && v <= 1)) return;
    anchor = value;
    place();
  }
  async function loadPreferences() {
    const initial = anchor;
    const revision = languageRevision;
    try {
      const saved = await chrome.storage.local.get(["glosideAnchor", "glosideLanguage"]);
      if (revision === languageRevision) applyLanguage(saved.glosideLanguage);
      if (anchor === initial) applyAnchor(saved.glosideAnchor);
    } catch { /* Use the default if storage is unavailable. */ }
  }
  async function saveAnchor() {
    anchor = anchor.map(v => Math.max(0, Math.min(1, v)));
    try { await chrome.storage.local.set({glosideAnchor:anchor}); }
    catch { /* Still draggable in this document. */ }
  }
  function onStorage(changes, area) {
    if (area !== "local") return;
    if (changes.glosideLanguage) applyLanguage(changes.glosideLanguage.newValue);
    if (changes.glosideAnchor) applyAnchor(changes.glosideAnchor.newValue);
  }
  function place() {
    const [w, h] = viewport();
    const x = anchor[0] * (w - 44), y = anchor[1] * (h - 44);
    const { width, height } = panel.getBoundingClientRect();
    const left = clamp(x - (width - 44) * anchor[0], w - width);
    const top = clamp(y - (height - 44) * anchor[1], h - height);
    dock.dataset.side = left > (w - 44) / 2 ? "left" : "right";
    hint.hidden = Math.max(left, w - left - 44) < 195;
    panel.style.setProperty("inset", Math.round(top) + "px auto auto " + Math.round(left) + "px", "important");
  }
  function collapse() {
    const focused = !!root.activeElement;
    card.hidden = true;
    dock.hidden = false;
    updateBubble();
    place();
    if (focused) bubble.focus({preventScroll:true});
  }
  function openCard() {
    showSettings(false);
    dock.hidden = true;
    card.hidden = false;
    place();
    (job ? minimize : retry.hidden ? start : retry).focus({preventScroll:true});
  }
  function expand() {
    openCard();
    if (!job && !quickPending) void refreshProvider(true);
  }
  globalThis[key] = {panel, expand};
  minimize.addEventListener("click", collapse);
  let drag, suppressClick = false;
  for (const grip of [bubble, heading]) {
    grip.addEventListener("pointerdown", e => {
      if (!e.isPrimary || e.button !== 0 || (grip === heading && e.target.closest("button,nav"))) return;
      suppressClick = false;
      const rect = panel.getBoundingClientRect();
      drag = {id:e.pointerId, x:e.clientX, y:e.clientY, rect};
      grip.setPointerCapture(e.pointerId);
    });
    grip.addEventListener("pointermove", e => {
      if (drag?.id !== e.pointerId) return;
      const dx = e.clientX - drag.x, dy = e.clientY - drag.y;
      if (!suppressClick && Math.hypot(dx, dy) < 4) return;
      suppressClick = true;
      if (grip === bubble) showSettings(false);
      const [w, h] = viewport();
      const r = drag.rect;
      anchor = [clamp(r.left + dx, w - r.width) / Math.max(1,w - r.width),
        clamp(r.top + dy, h - r.height) / Math.max(1,h - r.height)];
      place();
    });
    grip.addEventListener("lostpointercapture", e => {
      if (drag?.id !== e.pointerId) return;
      drag = null;
      if (suppressClick) void saveAnchor();
    });
  }
  bubble.addEventListener("click", e => {
    const ignore = suppressClick && e.detail;
    suppressClick = false;
    if (!e.isTrusted || ignore) return;
    if (quickPending || job || live.size) {
      restore();
      return;
    }
    quickPending = true;
    updateBubble();
    void refreshProvider(false, true);
  });
  bubble.addEventListener("keydown", e => {
    const delta = {ArrowLeft:[-1,0], ArrowRight:[1,0], ArrowUp:[0,-1], ArrowDown:[0,1]}[e.key];
    if (!delta) return;
    e.preventDefault();
    const rect = dock.getBoundingClientRect();
    anchor = viewport().map((size,i) => clamp((i ? rect.top : rect.left) + delta[i]*16, size-44) / Math.max(1,size-44));
    place();
    void saveAnchor();
  });
  const sizeObserver = new ResizeObserver(place);
  sizeObserver.observe(panel);
  window.addEventListener("resize", place);

  const excluded = [
    "script", "style", "noscript", "iframe", "form", "input", "textarea", "select", "option",
    "pre", "code", "kbd", "samp", "svg", "math", "canvas", "template", "audio", "video",
    "[hidden]", "[inert]", "[aria-hidden=true]", "[contenteditable]", "[role=textbox]",
    "[role=searchbox]", "[role=combobox]", "[autocomplete]", "[data-private]",
    "[data-sensitive]", "[translate=no]", ".notranslate", "[data-gloside]"
  ].join(",");
  const blocks = "h1,h2,h3,h4,h5,h6,p,li,dt,dd,figcaption,blockquote,td,th,summary";
  const live = new Set();
  let job;
  chrome.storage.onChanged.addListener(onStorage);
  window.addEventListener("focus", onFocus);
  applyLanguage("auto");
  void loadPreferences();
  if (auto) collapse();
  else expand();

  // Read only visible label nodes. Never clone or temporarily expose hidden text.
  function controlLabel(el) {
    const chunks = [];
    function visit(parent) {
      for (const node of parent.childNodes) {
        if (node.nodeType === Node.TEXT_NODE) {
          chunks.push(node.data);
          continue;
        }
        if (node.nodeType !== Node.ELEMENT_NODE) continue;
        if (node.matches(excluded + ",img,picture,br") || !node.getClientRects().length ||
            node.checkVisibility?.({checkOpacity:true, checkVisibilityCSS:true}) === false ||
            getComputedStyle(node).visibility !== "visible" ||
            !["", "none"].includes(getComputedStyle(node).webkitTextSecurity ?? "")) {
          chunks.push(" ");
          continue;
        }
        visit(node);
      }
    }
    visit(el);
    return chunks.join("").replace(/\s+/g, " ").trim().replace(/\s*[→←↑↓↗↘›»]+$/u, "").trim();
  }

  function read(element) {
    if (!element.isConnected || element.isContentEditable || element.closest(excluded) ||
        !element.getClientRects().length) return "";
    if (!element.checkVisibility?.({ checkOpacity: true, checkVisibilityCSS: true }) &&
        element.checkVisibility) return "";
    const css = getComputedStyle(element);
    if (css.visibility !== "visible" || css.webkitTextSecurity && css.webkitTextSecurity !== "none") return "";
    if (element.matches("a,button,summary")) return controlLabel(element);
    if (element.querySelector(excluded)) return "";
    // Skip containers with hidden descendants instead of falling back to textContent.
    for (const child of element.querySelectorAll("*")) {
      if (child.checkVisibility && !child.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true })) return "";
    }
    return element.innerText?.replace(/\s+/g, " ").trim() ?? "";
  }

  // The native host accepts 1,100 UTF-8 bytes per line. Keep short blocks
  // intact and split only oversized prose, before constructing relay batches.
  const encoder = new TextEncoder();
  const maxBytes = 1100;
  function splitBlock(text, toEnglish) {
    if (encoder.encode(text).length <= maxBytes) return [text];
    const locale = toEnglish ? "zh" : "en";
    const sentences = new Intl.Segmenter(locale, { granularity: "sentence" });
    const graphemes = new Intl.Segmenter(locale, { granularity: "grapheme" });
    const parts = [];
    for (const {segment} of sentences.segment(text)) {
      const sentence = segment.trim();
      if (!sentence) continue;
      if (encoder.encode(sentence).length <= maxBytes) {
        parts.push(sentence);
        continue;
      }
      // A single sentence can exceed the limit. Prefer a word or clause
      // boundary, and never tear apart an emoji or combining sequence.
      let start = 0, bytes = 0, cut = 0, remainder = 0;
      for (const {segment: glyph, index} of graphemes.segment(sentence)) {
        const length = encoder.encode(glyph).length;
        if (length > maxBytes) return [];
        if (bytes + length > maxBytes) {
          const end = cut > start && remainder + length <= maxBytes ? cut : index;
          const part = sentence.slice(start, end).trim();
          if (part) parts.push(part);
          bytes = end === index ? 0 : remainder;
          start = end;
        }
        bytes += length;
        remainder += length;
        if (/^[\s,;:，；：、]$/u.test(glyph)) {
          cut = index + glyph.length;
          remainder = 0;
        }
      }
      const tail = sentence.slice(start).trim();
      if (tail) parts.push(tail);
    }
    return parts;
  }

  function collect(toEnglish) {
    const list = [];
    const seen = new Set();
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    while (walker.nextNode()) {
      const node = walker.currentNode;
      const parent = node.parentElement;
      if (!parent || parent.closest(excluded) || !node.data.trim()) continue;
      const block = parent.closest(blocks);
      const control = parent.closest("a,button,label");
      // A menu item often wraps a single icon link. Keep normal paragraphs intact.
      const el = block && control && block.contains(control) && block.querySelector(excluded)
        ? control : block || control || parent;
      if (!(el instanceof HTMLElement) || seen.has(el) || el === document.body) continue;
      seen.add(el);
      if (el.querySelector(blocks) || (!el.matches(blocks + ",a,button,label") && el.childElementCount)) continue;
      const text = read(el);
      // Preserve site identity and language controls, including a wordmark linking home.
      if (el.matches("a[rel~=home],a.brand,a.logo,a[itemprop=name],a[class*=wordmark]") ||
          (el.matches('a[href="#top"],a[href="/"]') && el.closest("header,footer") &&
            /^[A-Z][A-Z0-9 .&-]{1,39}$/.test(text) && !/^(HOME|BACK TO TOP)$/.test(text)) ||
          /^(中文|简体中文|繁體中文|EN|English)\s*[/|·]\s*(中文|简体中文|繁體中文|EN|English)$/i.test(text)) continue;
      if (toEnglish === null ? !/[A-Za-z\p{Script=Han}]/u.test(text)
        : !(toEnglish ? /\p{Script=Han}/u : /[A-Za-z]/).test(text)) continue;
      list.push({ el, text });
    }
    return list;
  }

  function finish(message, state = "done") {
    const old = job;
    job = null;
    if (old) {
      clearTimeout(old.timer);
      old.port.disconnect();
      old.list.length = 0;
    }
    direction.disabled = false;
    start.disabled = checking || !provider;
    start.textContent = label("Translate page", "翻译此页");
    status.dataset.state = state;
    setStatus(...message);
    updateBubble();
    if (state === "error" && card.hidden) openCard();
  }
  function restore() {
    if (quickPending) {
      ++queryId;
      quickPending = checking = false;
    }
    finish(["Original text restored.", "已恢复原文。"]);
    for (const node of live) node.remove();
    live.clear();
    updateBubble();
  }
  function fail() {
    finish(["Translation stopped after " + live.size + " blocks. Check the desktop app and try again.",
      "翻译中断，已显示 " + live.size + " 段译文。请检查桌面端后重试。"], "error");
  }

  function next(task) {
    if (task !== job) return;
    const batch = [];
    let size = 0;
    while (task.index < task.list.length && batch.length < 8) {
      const item = task.list[task.index];
      if (read(item.el) !== item.text) {
        task.skipped++;
        task.index++;
        continue;
      }
      if (!item.parts) {
        item.parts = splitBlock(item.text, task.toEnglish);
        item.answers = [];
        if (!item.parts.length) {
          task.skipped++;
          task.index++;
          continue;
        }
      }
      let offset = item.answers.length;
      while (offset < item.parts.length && batch.length < 8) {
        const part = item.parts[offset];
        if (size + part.length > 1500) break;
        batch.push({ item, part });
        size += part.length;
        offset++;
      }
      if (offset < item.parts.length) break;
      task.index++;
    }
    if (!batch.length) {
      const { kept, skipped, mixed } = task;
      const elapsed = " · " + ((performance.now() - task.started) / 1000).toFixed(2) + " s";
      if (skipped || mixed) {
        finish([
          "Translation incomplete. " +
            (skipped ? "Skipped " + skipped + " changed or oversized blocks. " : "") +
            (mixed ? "Unchanged passages in " + mixed + " long blocks. " : "") +
            "Check the page and retry.",
          "翻译未完成。" + (skipped ? "跳过 " + skipped + " 段已变化或无法拆分的内容。" : "") +
            (mixed ? "有 " + mixed + " 个长段落保留了部分原文。" : "") + "请检查页面后重试。"
        ], "error");
        return;
      }
      finish([
        "Translated " + live.size + (live.size === 1 ? " block." : " blocks.") +
          (kept ? " Unchanged: " + kept + "." : "") + elapsed,
        "已翻译 " + live.size + " 个文本块。" + (kept ? " 保留 " + kept + " 个原文。" : "") + elapsed
      ]);
      if (!card.hidden) collapse();
      return;
    }
    task.batch = batch;
    const progress = (live.size + task.kept + task.skipped) + " / " + task.list.length;
    setStatus("Translating… " + progress, "翻译中… " + progress);
    task.timer = setTimeout(() => { if (job === task) fail(); }, 90000);
    try { task.port.postMessage({ lines: batch.map(x => x.part), to_english: task.toEnglish, provider: task.provider }); }
    catch { fail(); }
  }

  function translate() {
    if (!provider || job || start.disabled) return;
    const started = performance.now();
    restore();
    let toEnglish = direction.selectedIndex === 1;
    const autoDirection = card.hidden && !manualDirection;
    let list = collect(autoDirection ? null : toEnglish);
    if (autoDirection) {
      // Prefer the visible language over a stale or missing HTML lang attribute.
      let han = 0, latin = 0;
      for (const {text} of list.slice(0, 80)) {
        han += text.match(/\p{Script=Han}/gu)?.length ?? 0;
        latin += text.match(/[A-Za-z]/g)?.length ?? 0;
      }
      if (han || latin) toEnglish = han * 3 > latin;
      direction.selectedIndex = Number(toEnglish);
      const pattern = toEnglish ? /\p{Script=Han}/u : /[A-Za-z]/;
      list = list.filter(item => pattern.test(item.text));
    }
    if (!list.length) {
      finish(["No matching text. Check the direction.", "未找到匹配文字，请检查翻译方向。"], "error");
      return;
    }
    start.disabled = direction.disabled = true;
    start.textContent = label("Translating…", "翻译中…");
    status.dataset.state = "working";
    let port;
    try { port = chrome.runtime.connect({ name: "gloside-local" }); }
    catch { fail(); return; }
    const task = job = { port, provider, list, skipped: 0, mixed: 0, toEnglish, index: 0, kept: 0, started };
    updateBubble();
    port.onDisconnect.addListener(() => {
      void chrome.runtime.lastError;
      if (job === task) fail();
    });
    port.onMessage.addListener((reply) => {
      if (job !== task) return;
      clearTimeout(task.timer);
      if (reply?.error === "provider_changed") {
        finish(["Engine changed. Review and translate again.", "引擎已切换，请确认后重新翻译。"], "error");
        void refreshProvider();
        return;
      }
      if (!Array.isArray(reply?.translations) || reply.translations.length !== task.batch.length) {
        fail();
        return;
      }
      requestAnimationFrame(() => {
        if (job !== task) return;
        for (const [i, { item }] of task.batch.entries()) {
          item.answers.push(reply.translations[i].trim());
          if (item.answers.length !== item.parts.length) continue;
          const { el, text, parts, answers } = item;
          if (read(el) !== text) { task.skipped++; continue; }
          const unchanged = answers.filter((answer, j) => answer === parts[j]).length;
          if (unchanged && parts.length > 1) task.mixed++;
          if (unchanged === parts.length) { task.kept++; continue; }
          const note = document.createElement("span");
          note.dataset.gloside = "";
          note.translate = false;
          note.lang = toEnglish ? "en" : "zh-CN";
          note.textContent = answers.join(toEnglish ? " " : "");
          const compact = el.matches("a,button,label,summary");
          const inline = compact || el.matches("span") || text.length < 24;
          // Keep the page's hierarchy and contrast, without its display effects or bitmap fonts.
          note.style.cssText = (inline ? "display:inline;margin-inline-start:" + (compact ? ".35em;" : ".55em;") : "display:block;margin-block-start:.25em;") +
            'font:inherit;font-family:"HarmonyOS Sans SC","Segoe UI","Microsoft YaHei UI","Noto Sans SC",system-ui,sans-serif;' +
            (compact ? "font-size:max(.9em,13px);line-height:1.25;" : "font-size:max(1em,13px);line-height:1.45;") +
            "letter-spacing:normal;word-spacing:normal;text-transform:none;" +
            "text-shadow:none;-webkit-text-stroke:0;opacity:1;color:inherit;overflow-wrap:anywhere;" +
            "text-decoration:underline dotted color-mix(in srgb,currentColor 42%,transparent);text-underline-offset:.22em";
          el.append(note);
          live.add(note);
        }
        next(task);
      });
    });
    next(task);
  }

  function onShow(event) {
    if (event.persisted) {
      void loadPreferences();
      void refreshProvider();
    }
  }
  function dismiss(event) {
    if (event.persisted) {
      if (job) fail();
      return;
    }
    window.removeEventListener("pageshow", onShow);
    window.removeEventListener("focus", onFocus);
    chrome.storage.onChanged.removeListener(onStorage);
    restore();
    sizeObserver.disconnect();
    window.removeEventListener("resize", place);
    delete globalThis[key];
    panel.remove();
    window.removeEventListener("pagehide", dismiss);
  }
  start.addEventListener("click", e => { if (e.isTrusted) translate(); });
  undo.addEventListener("click", restore);
  card.addEventListener("keydown", event => {
    if (event.key === "Escape" && event.target !== direction) {
      event.stopPropagation();
      collapse();
    }
  });
  window.addEventListener("pageshow", onShow);
  window.addEventListener("pagehide", dismiss);
})();
