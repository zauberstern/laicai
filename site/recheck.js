// Works a net asset value out again from what the banks signed.
//
// The second telling of crates/laicai-proof, in another language, so that
// an auditor need not take one program's word for it. The format and the
// rules are in docs/concepts/recheck.md. No dependency: integers are
// BigInt and Ed25519 is the browser's own (or Node's).
//
//   import { recheck } from "./recheck.js";
//   const verdict = await recheck(packText, trustText);

import { canonical, Digits, unhex } from "./verify.js";

const EXPONENT = { EUR: 2, USD: 2, CHF: 2, GBP: 2, JPY: 0, SEK: 2 };
const UNITS = 6;
const RATE = 10;
const LIMIT = 2n ** 127n;

const fail = (why) => {
  throw new Error(why);
};
const ten = (n) => 10n ** BigInt(n);
/** The Rust checker stops where a 128-bit integer does, and so does this one. */
const fit = (n) => (n < LIMIT && n >= -LIMIT ? n : fail("an amount is too large to work with"));

/**
 * Reads the part of JSON the format uses, and only one way: objects,
 * lists, text and whole numbers, no name twice in an object, no half of a
 * surrogate pair, nothing nested deeper than sixteen.
 */
function read(text) {
  let at = 0;
  const wrong = (what) => fail(`${what}, at character ${at}`);
  const space = () => {
    while (at < text.length && " \t\n\r".includes(text[at])) {
      at += 1;
    }
  };
  const take = (wanted) => {
    space();
    const found = text[at] === wanted;
    at += found ? 1 : 0;
    return found;
  };
  const string = () => {
    text[at] === '"' || wrong("expected text in quotes");
    let end = at + 1;
    while (text[end] !== '"') {
      end < text.length || wrong("text without an end");
      end += text[end] === "\\" ? 2 : 1;
    }
    const value = JSON.parse(text.slice(at, end + 1));
    /\p{Surrogate}/u.test(value) && wrong("text that is not Unicode");
    at = end + 1;
    return value;
  };
  const listed = (close, item) => {
    at += 1;
    if (take(close)) {
      return;
    }
    do {
      item();
      if (take(close)) {
        return;
      }
    } while (take(","));
    wrong(`expected a comma or \`${close}\``);
  };
  const value = (depth) => {
    depth <= 16 || wrong("this is nested too deeply");
    space();
    if (text[at] === "{") {
      const object = Object.create(null);
      listed("}", () => {
        space();
        const name = string();
        take(":") || wrong("expected a colon");
        Object.hasOwn(object, name) && wrong(`\`${name}\` is given twice in one object`);
        object[name] = value(depth + 1);
      });
      return object;
    }
    if (text[at] === "[") {
      const list = [];
      listed("]", () => list.push(value(depth + 1)));
      return list;
    }
    if (text[at] === '"') {
      return string();
    }
    const digits = /(?:0|[1-9][0-9]*)(?![0-9])/y;
    digits.lastIndex = at;
    const [number] = digits.exec(text) ?? wrong("expected an object, a list, text or a whole number");
    at += number.length;
    return new Digits(number);
  };
  const whole = value(0);
  space();
  at === text.length || wrong("something follows the end");
  return whole;
}

/** Somebody else's text, fit to be shown: see `plain` in crates/laicai-proof. */
function plain(text) {
  const shown = [...text.slice(0, 640)];
  const cut = shown.length > 160 ? [...shown.slice(0, 160), "…"] : shown;
  return cut
    .join("")
    .replace(/[\p{Cc}\u00ad\u061c\u200b-\u200f\u202a-\u202e\u2060-\u206f\ufeff]/gu, (c) => `\\u{${c.codePointAt(0).toString(16)}}`)
    .replace(/\s+/gu, " ");
}

function members(value, what, known) {
  if (value === null || typeof value !== "object" || Array.isArray(value) || value instanceof Digits) {
    fail(`${what} is not an object`);
  }
  for (const name of Object.keys(value)) {
    known.includes(name) || fail(`${what} has a member \`${name}\` that means nothing here`);
  }
  const get = (name) => (Object.hasOwn(value, name) ? value[name] : fail(`${what} has no \`${name}\``));
  return {
    get,
    has: (name) => Object.hasOwn(value, name),
    text: (name) => (typeof get(name) === "string" ? get(name) : fail(`\`${name}\` in ${what} is not text`)),
    list: (name) => (Array.isArray(get(name)) ? get(name) : fail(`\`${name}\` in ${what} is not a list`)),
    version: (name) => {
      const v = get(name);
      (v instanceof Digits && v.source === "1") || fail(`\`${name}\` is not 1`);
    },
  };
}

/** A plain decimal as an integer scaled by ten to the `scale`: no exponent, no rounding. */
function scaled(text, scale) {
  const [, sign, whole, given = ""] = /^(-?)([0-9]*)(?:\.([0-9]*))?$/.exec(text) ?? fail(`\`${text}\` is not an amount`);
  if (whole === "" && given === "") {
    fail(`\`${text}\` is not an amount`);
  }
  // Not a regular expression: /0+$/ takes the square of a long run's time.
  let end = given.length;
  while (given[end - 1] === "0") {
    end -= 1;
  }
  const fraction = given.slice(0, end);
  if (fraction.length > scale) {
    fail(`\`${text}\` has too many decimal places`);
  }
  const n = fit(BigInt(whole + fraction.padEnd(scale, "0") || "0"));
  return sign ? -n : n;
}

const currency = (code) => (Object.hasOwn(EXPONENT, code) ? code : fail(`\`${code}\` is not a currency known here`));
const money = (text, code) => scaled(text, EXPONENT[currency(code)]);

/** Division by a positive number, half to even. */
function halfEven(n, d) {
  let q = n / d;
  let r = n % d;
  if (r < 0n) {
    q -= 1n;
    r += d;
  }
  const twice = 2n * r;
  return twice > d || (twice === d && q % 2n !== 0n) ? q + 1n : q;
}

function show(minor, code) {
  const places = EXPONENT[code];
  const digits = String(minor < 0n ? -minor : minor).padStart(places + 1, "0");
  const cut = digits.length - places;
  return `${minor < 0n ? "-" : ""}${digits.slice(0, cut)}${places ? `.${digits.slice(cut)}` : ""}`;
}

/** Sets a key that may be set only once. */
function once(map, key, value, why) {
  map.has(key) && fail(why);
  map.set(key, value);
}

const pair = (a, b) => JSON.stringify([a, b]);

async function signedBy(document, key, signature) {
  const message = new TextEncoder().encode(`laicai-signed-v1\n${canonical(document)}`);
  const signer = await crypto.subtle.importKey("raw", key, { name: "Ed25519" }, false, ["verify"]);
  return crypto.subtle.verify("Ed25519", signer, signature, message);
}

const KINDS = {
  register: ["kind", "as_of", "client", "accounts"],
  statement: ["kind", "as_of", "keeper", "account", "cash", "positions"],
  prices: ["kind", "as_of", "prices"],
  rates: ["kind", "as_of", "rates"],
};

/** What the signed documents come to, whatever was claimed. */
async function recompute(client, asOf, base, documents, trusted) {
  let register = null;
  const statements = new Map();
  const cash = [];
  const units = new Map();
  const prices = new Map();
  const rates = new Map();
  const sources = new Set();

  const read = {
    register(at) {
      at.text("client") === client || fail(`the register is ${at.text("client")}'s`);
      register === null || fail("there are two registers");
      register = new Set(
        at.list("accounts").map((account) => {
          const a = members(account, "a registered account", ["keeper", "account"]);
          return pair(a.text("keeper"), a.text("account"));
        }),
      );
    },
    statement(at) {
      const account = pair(at.text("keeper"), at.text("account"));
      once(statements, account, true, `there are two statements for ${account}`);
      const balances = at.get("cash");
      const codes = members(balances, "`cash`", Object.keys(balances ?? {}));
      for (const code of Object.keys(balances)) {
        cash.push([code, money(codes.text(code), code)]);
      }
      for (const position of at.list("positions")) {
        const p = members(position, "a position", ["isin", "units"]);
        const held = scaled(p.text("units"), UNITS);
        held >= 0n || fail("a bank states less than nothing of a holding");
        units.set(p.text("isin"), fit((units.get(p.text("isin")) ?? 0n) + held));
      }
    },
    prices(at) {
      for (const price of at.list("prices")) {
        const p = members(price, "a price", ["isin", "price", "currency"]);
        const each = money(p.text("price"), p.text("currency"));
        each >= 0n || fail("a price is negative");
        once(prices, p.text("isin"), [p.text("currency"), each], `${p.text("isin")} is priced twice`);
      }
    },
    rates(at) {
      for (const rate of at.list("rates")) {
        const r = members(rate, "a rate", ["from", "to", "rate"]);
        const [from, to] = [currency(r.text("from")), currency(r.text("to"))];
        const value = scaled(r.text("rate"), RATE);
        value > 0n || fail("a rate is not positive");
        once(rates, pair(from, to), value, `the rate from ${from} to ${to} is given twice`);
      }
    },
  };

  for (const entry of documents) {
    const { document, key, signature } = entry;
    const kind = document?.kind;
    Object.hasOwn(KINDS, kind ?? "") || fail("a document is of no known kind");
    if (!(await signedBy(document, unhex(key, 32), unhex(signature, 64)))) {
      fail(`the signature on the ${kind} document does not fit what it says`);
    }
    const at = members(document, kind, KINDS[kind]);
    const speaker = kind === "register" ? at.text("client") : kind === "statement" ? at.text("keeper") : null;
    const source =
      trusted.find((t) => t.key === key.toLowerCase() && t.signs === kind && (speaker === null || t.name === speaker)) ??
      fail(`the ${kind} document is signed with a key the trust file does not accept for it`);
    at.text("as_of") === asOf || fail(`the ${kind} document is for ${at.text("as_of")}, and the claim for ${asOf}`);
    sources.add(`${kind}: ${source.name}`);
    read[kind](at);
  }

  register ?? fail("no register says which accounts there are");
  for (const account of register) {
    statements.has(account) || fail(`there is no statement for ${account}`);
  }
  for (const account of statements.keys()) {
    register.has(account) || fail(`${client} does not list ${account}`);
  }

  const convert = (minor, from) => {
    if (from === base || minor === 0n) {
      return minor;
    }
    const rate = rates.get(pair(from, base)) ?? fail(`nobody gave a rate from ${from} to ${base}`);
    return halfEven(fit(fit(minor * rate) * ten(EXPONENT[base])), ten(EXPONENT[from]) * ten(RATE));
  };
  const total = cash.reduce((sum, [code, minor]) => fit(sum + convert(minor, code)), 0n);
  const positions = new Map();
  let nav = total;
  for (const [isin, held] of units) {
    if (held === 0n) {
      continue;
    }
    const [code, price] = prices.get(isin) ?? fail(`nobody priced ${isin}`);
    const value = convert(halfEven(fit(held * price), ten(UNITS)), code);
    positions.set(isin, value);
    nav = fit(nav + value);
  }
  return { nav, cash: total, positions, sources: [...sources].sort() };
}

/**
 * Whether the claim in a pack is what its signed documents come to,
 * accepting each document only from whom the trust file says it may come.
 *
 * @param {string} packText the pack, as JSON text
 * @param {string} trustText the auditor's trust file, as JSON text
 * @returns {Promise<{ ok: boolean, why: string, sources: string[] }>}
 */
export async function recheck(packText, trustText) {
  try {
    const trust = members(read(trustText), "the trust file", ["laicai_trust", "keys"]);
    trust.version("laicai_trust");
    const trusted = trust.list("keys").map((entry) => {
      const t = members(entry, "a trusted key", ["key", "name", "signs"]);
      unhex(t.text("key"), 32);
      Object.hasOwn(KINDS, t.text("signs")) || fail(`nobody can be trusted to sign \`${t.text("signs")}\``);
      return { key: t.text("key").toLowerCase(), name: t.text("name"), signs: t.text("signs") };
    });
    const pack = members(read(packText), "the pack", ["laicai_pack", "claim", "documents"]);
    pack.version("laicai_pack");
    const documents = pack.list("documents").map((entry) => {
      const d = members(entry, "a signed document", ["document", "key", "signature"]);
      return { document: d.get("document"), key: d.text("key"), signature: d.text("signature") };
    });
    const claim = members(pack.get("claim"), "the claim", ["client", "as_of", "currency", "nav", "cash", "positions"]);
    const base = currency(claim.text("currency"));
    const found = await recompute(claim.text("client"), claim.text("as_of"), base, documents, trusted);

    const compare = (figure, claimed, recomputed) =>
      claimed === recomputed ||
      fail(
        `${figure}: claimed ${claimed === undefined ? "nothing" : show(claimed, base)}, ` +
          `recomputed ${recomputed === undefined ? "nothing" : show(recomputed, base)}`,
      );
    compare("nav", money(claim.text("nav"), base), found.nav);
    if (claim.has("cash")) {
      compare("cash", money(claim.text("cash"), base), found.cash);
    }
    if (claim.has("positions")) {
      const claimed = new Map();
      for (const line of claim.list("positions")) {
        const p = members(line, "a claimed position", ["isin", "value"]);
        once(claimed, p.text("isin"), money(p.text("value"), base), `${p.text("isin")} is claimed twice`);
      }
      for (const isin of new Set([...claimed.keys(), ...found.positions.keys()])) {
        compare(isin, claimed.get(isin), found.positions.get(isin));
      }
    }
    const { client, as_of: day } = pack.get("claim");
    return {
      ok: true,
      why: `${plain(client)} on ${plain(day)} is worth ${show(found.nav, base)} ${base}, if these signed the truth`,
      sources: found.sources,
    };
  } catch (problem) {
    return { ok: false, why: plain(problem.message), sources: [] };
  }
}
