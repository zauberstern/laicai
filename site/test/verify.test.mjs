// The browser's verifier against the real server: every answer the demo
// office gives must check out, and nothing altered may.
//
//   cargo build --release -p laicai && node --test site/test/*.test.mjs

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { blake3, derived, verify } from "../verify.js";

const laicai = process.env.LAICAI ?? "target/release/laicai";
const run = (args, input) => {
  const done = spawnSync(laicai, args, { input, encoding: "utf8" });
  assert.equal(done.status, 0, done.stderr);
  return done.stdout;
};

const token = run(["token", "--demo-keys", "--cell", "1"]).trim();
const asked = [
  ["nav", {}],
  ["exposure", {}],
  ["transactions", { limit: 50 }],
  ["breakdown", { by: "country" }],
  ["performance", {}],
];
const requests = asked.map(([name, args], id) =>
  JSON.stringify({ jsonrpc: "2.0", id, method: "tools/call", params: { name, arguments: args } }),
);
// The answers as text, cut out of each reply untouched: parsing them here
// would be doing the verifier's reading for it.
const answers = run(["serve", "--demo-keys", "--token", token], requests.join("\n") + "\n")
  .trim()
  .split("\n")
  .map((line) => {
    const from = line.indexOf('"structuredContent":') + '"structuredContent":'.length;
    return line.slice(from, line.lastIndexOf(',"isError"'));
  });
const notary = JSON.parse(answers[0]).receipt.notary;

test("BLAKE3 here is BLAKE3 there, at every awkward length", () => {
  // The Rust crate is held to the same file by crates/laicai-core/tests/vectors.rs.
  const vectors = JSON.parse(readFileSync(new URL("./blake3-vectors.json", import.meta.url), "utf8"));
  const leaf = derived("laicai 2026 seal leaf v1");
  const hex = (bytes) => Buffer.from(bytes).toString("hex");
  for (const { length, plain, leaf_domain } of vectors) {
    const input = Uint8Array.from({ length }, (_, i) => i % 251);
    assert.equal(hex(blake3(input)), plain, `${length} bytes`);
    assert.equal(hex(leaf(input)), leaf_domain, `${length} bytes, derived key`);
  }
});

test("every answer the server gives verifies", async () => {
  assert.equal(answers.length, asked.length);
  // Each answer is logged after the question it answers.
  for (const [i, answer] of answers.entries()) {
    assert.deepEqual(await verify(answer, notary), {
      ok: true,
      why: `entry ${2 * i + 1} of a log of ${2 * i + 2}, signed by the notary you named`,
    });
  }
});

test("one changed digit in the data fails", async () => {
  const altered = answers[0].replace("408952.96", "408952.97");
  assert.notEqual(altered, answers[0]);
  const verdict = await verify(altered, notary);
  assert.equal(verdict.ok, false);
  assert.match(verdict.why, /not in the log/);
});

test("a receipt does not vouch for another answer, or under another key", async () => {
  const [nav, exposure] = answers.map((a) => JSON.parse(a));
  const swapped = JSON.stringify({ data: nav.data, receipt: exposure.receipt });
  assert.equal((await verify(swapped, notary)).ok, false);
  const stranger = notary.replace(/^../, notary.startsWith("00") ? "01" : "00");
  assert.match((await verify(answers[0], stranger)).why, /not signed by the notary/);
});

test("what is not a receipt is said to be unreadable", async () => {
  for (const text of ["", "{}", '{"data":1.5,"receipt":{}}', answers[0].slice(0, 200)]) {
    const verdict = await verify(text, notary);
    assert.equal(verdict.ok, false);
    assert.match(verdict.why, /not a receipt that can be read/);
  }
});

test("the sample on the site is a real receipt", async () => {
  const page = readFileSync(new URL("../index.html", import.meta.url), "utf8");
  const sample = page.match(/<textarea id="receipt"[^>]*>([^<]+)<\/textarea>/)[1];
  const key = page.match(/<textarea id="notary"[^>]*>([0-9a-f]{64})</)[1];
  assert.equal((await verify(sample.replaceAll("&amp;", "&"), key)).ok, true);
  assert.equal((await verify(sample.replace("408952.96", "408952.97"), key)).ok, false);
});
