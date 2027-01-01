// Colours JSON, and sets it out over lines where it came as one.
//
//   <pre class="json">{"nav": "1.00"}</pre>     coloured when the page loads
//   paint(text)                                 the same, as HTML
//
// It reads text and never runs it. What is not JSON is only escaped, so a
// half-edited receipt keeps every character it had.

const escape = (text) => text.replace(/[&<>]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;" })[c]);
const TOKEN = /("(?:[^"\\\n]|\\.)*")(\s*:)?|(-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?)|\b(true|false|null)\b/g;

export function paint(text) {
  let html = "", from = 0;
  for (const found of text.matchAll(TOKEN)) {
    const [all, string, colon, number] = found;
    html += escape(text.slice(from, found.index));
    if (string) html += `<span class="${colon ? "k" : "s"}">${escape(string)}</span>${colon ?? ""}`;
    else html += `<span class="${number ? "n" : "w"}">${all}</span>`;
    from = found.index + all.length;
  }
  return html + escape(text.slice(from));
}

/** Two spaces to a level, or the text as it was if it is not JSON. */
export function pretty(text) {
  try {
    return JSON.stringify(JSON.parse(text), null, 2);
  } catch {
    return text;
  }
}

if (typeof document !== "undefined") {
  for (const block of document.querySelectorAll("pre.json")) block.innerHTML = paint(block.textContent);
}
