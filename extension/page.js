(() => {
  "use strict";
  const key = Symbol.for("gloside.panel");
  if (globalThis[key]?.isConnected) {
    globalThis[key].hidden = false;
    return;
  }
  const zh = chrome.i18n.getUILanguage().startsWith("zh");
  const label = (en, cn) => zh ? cn : en;
  const panel = document.createElement("aside");
  globalThis[key] = panel;
  const root = panel.attachShadow({ mode: "closed" });
  panel.style.cssText = "all:initial!important;position:fixed!important;inset:auto 16px 16px auto!important;z-index:2147483647!important";
  const style = document.createElement("style");
  style.textContent = [
    "section{box-sizing:border-box;width:min(322px,calc(100vw - 32px));background:#fff;color:#18314d;border:1px solid #ccd8e7;border-radius:16px;padding:15px;font:14px/1.5 system-ui,sans-serif;box-shadow:0 6px 26px #102b511f}",
    "header,div{display:flex;align-items:center;justify-content:space-between;gap:8px}",
    "strong{font-size:17px}button,select{font:inherit;border:1px solid #c7d4e2;background:white;color:inherit;border-radius:8px;padding:7px 10px;cursor:pointer}",
    "select{margin:10px 0;width:100%}button{flex:1}header button{flex:none;border:0;font-size:19px;line-height:1}",
    "div button:first-child{background:#1459c4;color:white;border-color:#1459c4}button:disabled{opacity:.55;cursor:default}",
    "button:focus-visible,select:focus-visible{outline:3px solid #4387de;outline-offset:2px}p{font-size:13px;color:#4a637d;margin:10px 0 0}"
  ].join("");
  root.append(style);
  function add(parent, kind, text = "") {
    const node = document.createElement(kind);
    node.textContent = text;
    parent.append(node);
    return node;
  }
  const card = add(root, "section");
  card.lang = zh ? "zh-CN" : "en";
  const heading = add(card, "header");
  add(heading, "strong", "Gloside");
  const close = add(heading, "button", "×");
  close.setAttribute("aria-label", label("Close and restore", "关闭并恢复原文"));
  const direction = add(card, "select");
  direction.setAttribute("aria-label", label("Translation direction", "翻译方向"));
  add(direction, "option", "English → 简体中文");
  add(direction, "option", "简体中文 → English");
  direction.selectedIndex = document.documentElement.lang.toLowerCase().startsWith("zh") ? 1 : 0;
  const buttons = add(card, "div");
  const start = add(buttons, "button", label("Translate page", "翻译此页"));
  const undo = add(buttons, "button", label("Restore", "恢复原文"));
  const status = add(card, "p", label("Uses Gloside on this PC. Keep the desktop app running.",
    "使用本机 Gloside 翻译，请保持桌面应用运行。"));
  status.setAttribute("role", "status");
  document.documentElement.append(panel);
  start.focus({ preventScroll: true });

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

  function read(element) {
    if (!element.isConnected || element.isContentEditable || element.closest(excluded) ||
        element.querySelector(excluded) || !element.getClientRects().length) return "";
    if (!element.checkVisibility?.({ checkOpacity: true, checkVisibilityCSS: true }) &&
        element.checkVisibility) return "";
    const css = getComputedStyle(element);
    if (css.visibility !== "visible" || css.webkitTextSecurity && css.webkitTextSecurity !== "none") return "";
    // Skip containers with hidden descendants instead of falling back to textContent.
    for (const child of element.querySelectorAll("*")) {
      if (child.checkVisibility && !child.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true })) return "";
    }
    return element.innerText?.replace(/\s+/g, " ").trim() ?? "";
  }

  function collect(toEnglish) {
    const list = [];
    const seen = new Set();
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    let skipped = 0;
    while (walker.nextNode()) {
      const node = walker.currentNode;
      const parent = node.parentElement;
      if (!parent || parent.closest(excluded) || !node.data.trim()) continue;
      const el = parent.closest(blocks) || parent.closest("a,button,label") || parent;
      if (!(el instanceof HTMLElement) || seen.has(el) || el === document.body) continue;
      seen.add(el);
      if (el.querySelector(blocks) || (!el.matches(blocks + ",a,button,label") && el.childElementCount)) continue;
      const text = read(el);
      if (!(toEnglish ? /\p{Script=Han}/u : /[A-Za-z]/).test(text)) continue;
      if (new TextEncoder().encode(text).length > 1100) { skipped++; continue; }
      list.push({ el, text });
    }
    return { list, skipped };
  }

  function finish(message) {
    const old = job;
    job = null;
    if (old) {
      clearTimeout(old.timer);
      old.port.disconnect();
      old.list.length = 0;
    }
    direction.disabled = start.disabled = false;
    status.textContent = message;
  }
  function restore() {
    finish(label("Original text restored.", "已恢复原文。"));
    for (const node of live) node.remove();
    live.clear();
  }
  function fail() {
    finish(label("Translation stopped. Check the desktop app, model and native host.",
      "翻译已停止，请检查桌面应用、模型和本机连接。"));
  }

  function next(task) {
    if (task !== job) return;
    const batch = [];
    let size = 0;
    while (task.index < task.list.length && batch.length < 8) {
      const item = task.list[task.index];
      if (size + item.text.length > 1500) break;
      task.index++;
      if (read(item.el) !== item.text) { task.skipped++; continue; }
      batch.push(item);
      size += item.text.length;
    }
    if (!batch.length) {
      const skipped = task.skipped ? label(" Skipped " + task.skipped + " changed or long blocks.",
        " 跳过 " + task.skipped + " 个已变化或超长的文本块。") : "";
      finish(label("Translated " + live.size + " blocks.", "已翻译 " + live.size + " 个文本块。") + skipped);
      return;
    }
    task.batch = batch;
    status.textContent = label("Translating… ", "翻译中… ") + live.size + " / " + task.list.length;
    task.timer = setTimeout(() => { if (job === task) fail(); }, 90000);
    try { task.port.postMessage({ lines: batch.map(x => x.text), to_english: task.toEnglish }); }
    catch { fail(); }
  }

  function translate() {
    restore();
    const toEnglish = direction.selectedIndex === 1;
    const { list, skipped } = collect(toEnglish);
    if (!list.length) {
      status.textContent = skipped ? label("Blocks exceed 1,100 UTF-8 bytes.", "文本块超过 1100 个 UTF-8 字节。")
        : label("No matching text. Check the direction.", "未找到匹配文字，请检查翻译方向。");
      return;
    }
    start.disabled = direction.disabled = true;
    let port;
    try { port = chrome.runtime.connect({ name: "gloside-local" }); }
    catch { fail(); return; }
    const task = job = { port, list, skipped, toEnglish, index: 0 };
    port.onDisconnect.addListener(() => {
      void chrome.runtime.lastError;
      if (job === task) fail();
    });
    port.onMessage.addListener((reply) => {
      if (job !== task) return;
      clearTimeout(task.timer);
      if (!Array.isArray(reply?.translations) || reply.translations.length !== task.batch.length) {
        fail();
        return;
      }
      requestAnimationFrame(() => {
        if (job !== task) return;
        for (const [i, { el, text }] of task.batch.entries()) {
          if (read(el) !== text) { task.skipped++; continue; }
          const note = document.createElement("span");
          note.dataset.gloside = "";
          note.translate = false;
          note.lang = toEnglish ? "en" : "zh-CN";
          note.textContent = reply.translations[i];
          const inline = el.matches("a,button,label,summary,span") || text.length < 24;
          note.style.cssText = (inline ? "display:inline;margin-inline-start:.55em;" : "display:block;margin-block-start:.25em;") +
            "font:inherit;color:inherit;opacity:.92;overflow-wrap:anywhere;text-decoration:underline dotted #6295ce;text-underline-offset:.22em";
          el.append(note);
          live.add(note);
        }
        next(task);
      });
    });
    next(task);
  }

  function dismiss() {
    restore();
    panel.remove();
    window.removeEventListener("pagehide", dismiss);
  }
  start.addEventListener("click", e => { if (e.isTrusted) translate(); });
  undo.addEventListener("click", restore);
  close.addEventListener("click", dismiss);
  window.addEventListener("pagehide", dismiss, { once: true });
})();
