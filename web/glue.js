// What the web version of HexaView needs from the browser. Called from src/web.rs.
// Files never leave the computer: they are read by the page itself.

export const pause = () => new Promise((r) => setTimeout(r, 20));

// ---------------------------------------------------------------- opening
export function pick(folder, done) {
  const i = document.createElement("input");
  i.type = "file";
  if (folder) i.webkitdirectory = true; else i.multiple = true;
  i.style.display = "none";
  document.body.append(i);
  i.onchange = () => { i.remove(); send([...i.files].map((f) => ["/" + (f.webkitRelativePath || f.name), f]), done); };
  i.oncancel = () => i.remove();
  i.click();
}
function send(list, done) { if (list.length) done(list.map((x) => x[0]), list.map((x) => x[1]), list.map((x) => x[1].size), list.map((x) => x[1].lastModified)); }

async function walk(entry, path, out) {
  if (out.length >= 20000) return;
  if (entry.isFile) {
    const f = await new Promise((r) => entry.file(r, () => r(null)));
    if (f) out.push([path + entry.name, f]);
  } else {
    const reader = entry.createReader();
    for (;;) {
      const part = await new Promise((r) => reader.readEntries(r, () => r([])));
      if (!part.length) break;
      for (const e of part) await walk(e, path + entry.name + "/", out);
    }
  }
}
// Handled here rather than by egui, which reads every dropped file whole and knows no folders.
export function drops(hover, done) {
  const on = (n, f) => window.addEventListener(n, (e) => { e.preventDefault(); e.stopImmediatePropagation(); f(e); }, true);
  on("dragenter", () => {});
  on("dragover", () => hover(true));
  on("dragleave", (e) => { if (!e.relatedTarget) hover(false); });
  on("drop", async (e) => {
    hover(false);
    const items = [...e.dataTransfer.items].filter((i) => i.kind === "file").map((i) => [i.webkitGetAsEntry?.(), i.getAsFile()]);
    const out = [];
    for (const [entry, file] of items) { if (entry) await walk(entry, "/", out); else if (file) out.push(["/" + file.name, file]); }
    send(out, done);
  });
}

// ---------------------------------------------------------------- reading
export async function read(file, from, to) { return new Uint8Array(await file.slice(from, to).arrayBuffer()); }
export const blob = (bytes, type) => new Blob([bytes], { type });
// Decodes a picture with the browser, scaled to fit `most` pixels. Resolves to [width, height, RGBA].
export async function decode(file, most) {
  let b = await createImageBitmap(file);
  const k = Math.min(1, most / Math.max(b.width, b.height));
  const w = Math.max(1, Math.round(b.width * k)), h = Math.max(1, Math.round(b.height * k));
  const c = new OffscreenCanvas(w, h).getContext("2d", { willReadFrequently: true });
  c.imageSmoothingQuality = "high";
  c.drawImage(b, 0, 0, w, h);
  b.close();
  return [w, h, new Uint8Array(c.getImageData(0, 0, w, h).data.buffer)];
}
export function download(name, data) {
  const a = document.createElement("a"), u = URL.createObjectURL(data);
  a.href = u;
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(u), 60000);
}

// ---------------------------------------------------------------- sound and video
export function film(file, changed) {
  const v = document.createElement("video");
  v.playsInline = true;
  v.preload = "auto";
  v.src = URL.createObjectURL(file);
  for (const n of ["loadedmetadata", "loadeddata", "seeked", "play", "pause", "ended", "error", "durationchange"]) v.addEventListener(n, () => changed());
  return v;
}
// Without a click first, browsers refuse to play sound. Then it simply stays paused.
export function play(v) { v.play().catch(() => {}); }
export function stop(v) {
  const u = v.src;
  v.pause();
  v.removeAttribute("src");
  v.load();
  URL.revokeObjectURL(u);
}

// ---------------------------------------------------------------- the page
export const calm = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
export const is_full = () => !!document.fullscreenElement;
export function full(on) { (on ? document.documentElement.requestFullscreen?.() : document.exitFullscreen?.())?.catch?.(() => {}); }
export function title(s) { document.title = s; }
export const stored = () => { try { return localStorage.getItem("settings") ?? ""; } catch { return ""; } };
export function store(s) { try { localStorage.setItem("settings", s); } catch {} }
// Shortcuts of the app that browsers use for something else. F5 stays with the browser.
export function keys() {
  window.addEventListener("keydown", (e) => {
    const c = e.ctrlKey || e.metaKey, k = e.key.toLowerCase();
    if (["F1", "F4", "F9", "F11"].includes(e.key) && !e.altKey || c && "foh".includes(k) || e.altKey && e.key === "ArrowLeft") e.preventDefault();
  }, true);
}
export function ready() { window.hexaviewReady?.(); }
export function failed(why) { window.hexaviewFailed?.(why); }
