const http = require("node:http");
const fs = require("node:fs");

const suffix = process.argv[2] || "x";

function getJson(url) {
  return new Promise((resolve, reject) => {
    http.get(url, (res) => {
      let data = "";
      res.on("data", (c) => (data += c));
      res.on("end", () => {
        try { resolve(JSON.parse(data)); } catch (e) { reject(e); }
      });
    }).on("error", reject);
  });
}

async function main() {
  const list = await getJson("http://127.0.0.1:9223/json/list");
  const page = list.find((t) => t.type === "page");
  if (!page) { console.log("NO PAGE TARGET", JSON.stringify(list)); process.exit(1); }
  console.log("TARGET", page.url);
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  let id = 0;
  const pending = new Map();
  const send = (method, params = {}) =>
    new Promise((resolve) => {
      const mid = ++id;
      pending.set(mid, resolve);
      ws.send(JSON.stringify({ id: mid, method, params }));
    });
  await new Promise((r) => (ws.onopen = r));
  ws.onmessage = (ev) => {
    const msg = JSON.parse(ev.data);
    if (msg.id && pending.has(msg.id)) { pending.get(msg.id)(msg); pending.delete(msg.id); }
  };
  await send("Runtime.enable");
  const evalRes = await send("Runtime.evaluate", {
    expression: `(function(){
      var root = document.getElementById('root');
      var first = root && root.firstElementChild;
      return {
        readyState: document.readyState,
        href: location.href,
        rootChildren: root ? root.children.length : -1,
        rootHTMLLen: root ? root.innerHTML.length : -1,
        bodyBg: getComputedStyle(document.body).backgroundColor,
        htmlBg: getComputedStyle(document.documentElement).backgroundColor,
        firstBg: first ? getComputedStyle(first).backgroundColor : 'none',
        firstRect: first ? JSON.stringify(first.getBoundingClientRect()) : 'none',
        size: [innerWidth, innerHeight],
        dpr: devicePixelRatio,
        visibility: document.visibilityState,
        hasFocus: document.hasFocus()
      };
    })()`,
    returnByValue: true,
  });
  console.log("EVAL", JSON.stringify(evalRes.result || evalRes).slice(0, 800));
  try {
    const shot = await send("Page.captureScreenshot", { format: "png" });
    if (shot.result && shot.result.data) {
      fs.writeFileSync("C:\\Users\\mccsjs\\AppData\\Local\\Temp\\cdp_shot_" + suffix + ".png", Buffer.from(shot.result.data, "base64"));
      console.log("CDP_SCREENSHOT SAVED", suffix);
    } else {
      console.log("SCREENSHOT FAILED", JSON.stringify(shot).slice(0, 400));
    }
  } catch (e) { console.log("SCREENSHOT ERROR", e.message); }
  ws.close();
  process.exit(0);
}
main().catch((e) => { console.error("ERR", e); process.exit(1); });
