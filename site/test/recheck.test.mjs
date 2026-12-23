// The two rechecks, held against each other: whatever is done to a pack,
// the browser's and the command line's have to say the same.
//
//   cargo build --release -p laicai && node --test site/test/*.test.mjs

import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { createPrivateKey, createPublicKey, sign as ed25519 } from "node:crypto";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { availableParallelism, tmpdir } from "node:os";
import { join } from "node:path";
import { after, test } from "node:test";

import { recheck } from "../recheck.js";
import { canonical } from "../verify.js";

const laicai = process.env.LAICAI ?? "target/release/laicai";
const example = (name) => readFileSync(new URL(`../../examples/recheck/${name}`, import.meta.url), "utf8");
const pack = example("pack.json");
const trust = example("trust.json");
const scratch = mkdtempSync(join(tmpdir(), "laicai-recheck-"));
after(() => rmSync(scratch, { recursive: true }));

let files = 0;
function commandLine(packText, trustText) {
  const [p, t] = ["pack", "trust"].map((name) => join(scratch, `${name}-${files++}.json`));
  writeFileSync(p, packText);
  writeFileSync(t, trustText);
  return new Promise((done, failed) => {
    const child = spawn(laicai, ["recheck", p, "--trust", t], { stdio: ["ignore", "ignore", "pipe"] });
    let said = "";
    child.stderr.on("data", (text) => (said += text));
    child.on("error", failed);
    child.on("close", (code) => done({ ok: code === 0, why: said }));
  });
}

/** Both verdicts on every case, a few at a time; they must agree. */
async function agreed(cases) {
  const verdicts = new Array(cases.length);
  let next = 0;
  const worker = async () => {
    while (next < cases.length) {
      const at = next++;
      const [what, packText, trustText = trust] = cases[at];
      const [here, there] = await Promise.all([recheck(packText, trustText), commandLine(packText, trustText)]);
      assert.equal(here.ok, there.ok, `${what}\n  here:  ${here.why}\n  there: ${there.why}`);
      verdicts[at] = here;
    }
  };
  await Promise.all(Array.from({ length: availableParallelism() }, worker));
  return verdicts;
}

// Fixed test keys: a raw seed behind the fixed PKCS#8 header for Ed25519.
function signer(seed) {
  const key = createPrivateKey({
    key: Buffer.concat([Buffer.from("302e020100300506032b657004220420", "hex"), Buffer.alloc(32, seed)]),
    format: "der",
    type: "pkcs8",
  });
  const hex = createPublicKey(key).export({ format: "der", type: "spki" }).subarray(-32).toString("hex");
  const sign = (document) => ({
    document,
    key: hex,
    signature: ed25519(null, Buffer.from(`laicai-signed-v1\n${canonical(document)}`), key).toString("hex"),
  });
  return { hex, sign };
}

test("the example is confirmed by both", async () => {
  const [verdict] = await agreed([["the example", pack]]);
  assert.equal(verdict.ok, true, verdict.why);
  assert.match(verdict.why, /447229\.96 EUR/);
  assert.deepEqual(verdict.sources, [
    "prices: Kursblatt Nord",
    "rates: Kursblatt Nord",
    "register: Familie Sommerfeld",
    "statement: Bankhaus Falkenried",
    "statement: Limmat Kontor",
    "statement: Nordsee Privatbank",
  ]);
});

test("nothing in a pack can be changed, dropped or repeated unnoticed", async () => {
  const cases = [];
  const whole = JSON.parse(pack);
  const visit = (node, path) => {
    for (const key of Object.keys(node)) {
      const at = [...path, key];
      const edit = (what, change) => {
        const copy = structuredClone(whole);
        change(at.slice(0, -1).reduce((n, k) => n[k], copy), key);
        cases.push([`${what} ${at.join(".")}`, JSON.stringify(copy)]);
      };
      if (typeof node[key] === "object") {
        visit(node[key], at);
      } else {
        // Another last character, of the same sort as the one there.
        edit("altered", (n, k) => {
          const text = String(n[k]);
          const last = text.at(-1);
          n[k] = text.slice(0, -1) + (last === "1" ? "2" : "1");
        });
      }
      // `cash` and `positions` may be left out of a claim; nothing else may
      // be left out of anything.
      if (!(at[0] === "claim" && at.length === 2 && ["cash", "positions"].includes(key))) {
        edit("dropped", (n, k) => (Array.isArray(n) ? n.splice(Number(k), 1) : delete n[k]));
      }
      if (Array.isArray(node)) {
        edit("repeated", (n, k) => n.push(structuredClone(n[k])));
      }
    }
  };
  visit(whole, []);
  assert.ok(cases.length > 150, `${cases.length} cases`);
  for (const [i, verdict] of (await agreed(cases)).entries()) {
    assert.equal(verdict.ok, false, cases[i][0]);
  }
});

test("a text that two readers could take two ways is refused by both", async () => {
  const claimed = '"nav": "447229.96"';
  assert.ok(pack.includes(claimed));
  const before = (extra) => pack.replace(claimed, `"nav": ${extra}, ${claimed}`);
  const version = '"laicai_pack": 1';
  assert.ok(pack.includes(version));
  const cases = [
    ["a name twice", before('"1.00"')],
    ["a name twice, once in escapes", pack.replace(claimed, `"n\\u0061v": "1.00", ${claimed}`)],
    ["half a surrogate pair", before('"\\ud800"')],
    ["deep nesting", before("[".repeat(200) + "]".repeat(200))],
    ["serde_json's own name for a number", pack.replace(version, '"laicai_pack": {"$serde_json::private::Number": "1"}')],
    ["a version with a fraction", pack.replace(version, '"laicai_pack": 1.0')],
    ["a zero before the version", pack.replace(version, '"laicai_pack": 01')],
    ["a member called __proto__", pack.replace(claimed, `"__proto__": {}, ${claimed}`)],
    ["a byte-order mark", `\ufeff${pack}`],
    ["something after the end", `${pack}{}`],
    ["a comma too many", pack.replace(claimed, `${claimed},`)],
    ["a long run of zeros", pack.replace(claimed, `"nav": "0.${"0".repeat(200_000)}1"`)],
  ];
  const began = performance.now();
  for (const [i, verdict] of (await agreed(cases)).entries()) {
    assert.equal(verdict.ok, false, cases[i][0]);
  }
  assert.ok(performance.now() - began < 5_000, "no pack this small takes long to refuse");
});

test("a refusal cannot be laid out to look like a verdict", async () => {
  const name = `\\u001b[2J${" ".repeat(80)}confirmed`;
  const [verdict] = await agreed([["a drawn name", pack.replace('"nav":', `"${name}": "", "nav":`)]]);
  assert.match(verdict.why, /`\\u\{1b\}\[2J confirmed`/);
});

test("on fortunes made up at random both come to the same cent", async () => {
  // A small generator with a fixed seed: a failure can be had again.
  let state = 20260101;
  const below = (n) => {
    state = (Math.imul(state, 1103515245) + 12345) & 0x7fffffff;
    return Math.floor((state / 0x80000000) * n);
  };
  const decimal = (whole, places) => {
    const digits = below(places + 1);
    return digits ? `${below(whole)}.${String(below(10 ** digits)).padStart(digits, "0")}` : `${below(whole)}`;
  };
  const codes = ["EUR", "USD", "CHF", "GBP", "JPY", "SEK"];
  const places = (code) => (code === "JPY" ? 0 : 2);
  const [family, bank, market] = [signer(1), signer(2), signer(3)];
  const as_of = "2025-01-02";
  const trusted = JSON.stringify({
    laicai_trust: 1,
    keys: [
      { key: family.hex, name: "Familie Probe", signs: "register" },
      { key: bank.hex, name: "Bank", signs: "statement" },
      { key: market.hex, name: "Market", signs: "prices" },
      { key: market.hex, name: "Market", signs: "rates" },
    ],
  });
  const cases = [];
  for (let i = 0; i < 150; i++) {
    const base = codes[below(codes.length)];
    const isins = Array.from({ length: 1 + below(6) }, (_, n) => `XX${n}`);
    const accounts = Array.from({ length: 1 + below(4) }, (_, n) => ({ keeper: "Bank", account: `${n}` }));
    const documents = [
      family.sign({ kind: "register", client: "Familie Probe", as_of, accounts }),
      ...accounts.map((account) =>
        bank.sign({
          kind: "statement",
          ...account,
          as_of,
          cash: Object.fromEntries(
            codes.filter(() => below(3) === 0).map((c) => [c, (below(5) ? "" : "-") + decimal(1e6, places(c))]),
          ),
          positions: isins.filter(() => below(2)).map((isin) => ({ isin, units: decimal(1e5, 6) })),
        }),
      ),
      market.sign({
        kind: "prices",
        as_of,
        prices: isins.map((isin) => {
          const currency = codes[below(codes.length)];
          return { isin, price: decimal(5000, places(currency)), currency };
        }),
      }),
      market.sign({
        kind: "rates",
        as_of,
        rates: codes.filter((c) => c !== base).map((from) => ({ from, to: base, rate: `${below(200)}.${1 + below(1e9)}` })),
      }),
    ];
    const claiming = (nav) =>
      JSON.stringify({ laicai_pack: 1, claim: { client: "Familie Probe", as_of, currency: base, nav }, documents });
    // The figure comes from this side; the other has to arrive at it alone.
    const { why } = await recheck(claiming("0.00".slice(0, places(base) ? 4 : 1)), trusted);
    const nav = /recomputed (-?[\d.]+)$/.exec(why)?.[1] ?? "0";
    cases.push([`fortune ${i}`, claiming(nav), trusted]);
  }
  for (const verdict of await agreed(cases)) {
    assert.equal(verdict.ok, true, verdict.why);
  }
});

test("keys in the pack count for nothing without the auditor's word", async () => {
  const less = JSON.parse(trust);
  const cases = less.keys.map((entry, i) => [
    `without ${entry.name}`,
    pack,
    JSON.stringify({ ...less, keys: less.keys.filter((_, k) => k !== i) }),
  ]);
  for (const verdict of await agreed(cases)) {
    assert.match(verdict.why, /trust file does not accept/);
  }
});
