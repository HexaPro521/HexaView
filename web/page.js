// Loads the program and shows a message if it cannot start or stops.
const note = document.getElementById("note"), text = document.getElementById("text"), again = document.getElementById("again");
let over = false;
window.hexaviewReady = () => { if (!over) note.hidden = true; };
window.hexaviewFailed = (why) => {
  if (over) return;
  over = true;
  document.getElementById("app")?.remove();
  text.textContent = why;
  note.hidden = again.hidden = false;
};
again.onclick = () => location.reload();
// Out of memory, or too deeply nested: the program ends without a word of its own.
const crashed = (e) => { if (e instanceof WebAssembly.RuntimeError || e instanceof RangeError) window.hexaviewFailed("This file was too much for HexaView in the browser. Start again, or use the app for Windows, Linux or macOS."); };
window.addEventListener("error", (e) => crashed(e.error));
window.addEventListener("unhandledrejection", (e) => crashed(e.reason));
try {
  const { default: init } = await import("./hexaview.js");
  await init({ module_or_path: "hexaview_bg.wasm" });
} catch (e) {
  console.error(e);
  window.hexaviewFailed("HexaView could not start. Use a current version of Chrome, Edge, Firefox or Safari.");
}
