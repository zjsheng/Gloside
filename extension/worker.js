"use strict";

chrome.action.onClicked.addListener(async (tab) => {
  if (!Number.isInteger(tab.id)) return;
  const tabId = tab.id;
  try {
    await chrome.action.setBadgeText({ tabId, text: "" });
    await chrome.action.setTitle({ tabId, title: "Gloside · Translate this page / 翻译此页" });
    await chrome.scripting.executeScript({ target: { tabId }, files: ["page.js"] });
  } catch {
    // Chrome blocks scripts on its internal pages and the Web Store.
    try {
      await chrome.action.setBadgeText({ tabId, text: "!" });
      await chrome.action.setTitle({ tabId, title: "Cannot access this page / 此页不支持翻译" });
    } catch { /* The tab closed. */ }
  }
});

const validProvider = value => value === "offline" || value === "microsoft";

chrome.runtime.onMessage.addListener((message, sender, respond) => {
  if (message?.type !== "provider" || sender.id !== chrome.runtime.id ||
      !sender.tab || sender.frameId !== 0) return false;
  async function query() {
    try {
      const reply = await chrome.runtime.sendNativeMessage("com.gloside.translate", {type:"provider"});
      if (validProvider(reply?.provider)) return respond({provider:reply.provider});
    } catch { /* Missing bridge or desktop app. */ }
    respond({error:"host"});
  }
  void query();
  return true;
});

// Each top-level document owns a connection. Jobs are sequential within a
// connection, so replies can never be consumed by another document or batch.
chrome.runtime.onConnect.addListener((page) => {
  if (page.name !== "gloside-local" || page.sender?.id !== chrome.runtime.id ||
      !page.sender.tab || page.sender.frameId !== 0) {
    page.disconnect();
    return;
  }
  let host, pending = 0, closed = false;

  function finish(error) {
    if (closed) return;
    closed = true;
    host?.disconnect();
    if (error) {
      try { page.postMessage({ error }); } catch { /* Page navigated. */ }
    }
    page.disconnect();
  }

  page.onDisconnect.addListener(() => finish());
  page.onMessage.addListener((message) => {
    const { lines, to_english, provider } = message ?? {};
    if (closed) return;
    if (pending || !validProvider(provider) || typeof to_english !== "boolean" || !Array.isArray(lines) ||
        !lines.length || lines.length > 8 || lines.some(s => typeof s !== "string" ||
          !s.trim() || /[\r\n]/.test(s)) || lines.join("").length > 1500) {
      return finish("invalid");
    }
    try {
      if (!host) {
        host = chrome.runtime.connectNative("com.gloside.translate");
        host.onDisconnect.addListener(() => {
          void chrome.runtime.lastError;
          finish("host");
        });
        host.onMessage.addListener((reply) => {
          if (closed) return;
          if (reply?.error === "provider_changed") return finish("provider_changed");
          const answers = reply?.translations;
          if (!pending || reply?.error || !Array.isArray(answers) ||
              answers.length !== pending || answers.some(t => typeof t !== "string" || !t.trim())) {
            return finish("translation");
          }
          pending = 0;
          try { page.postMessage({ translations: answers }); } catch { finish(); }
        });
      }
      pending = lines.length;
      host.postMessage({ lines, to_english, provider });
    } catch { finish("host"); }
  });
});
