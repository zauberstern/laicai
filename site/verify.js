// Checks a laicai receipt with nothing but a public key.
//
// This is the client's half of the bargain, written out a second time in
// a second language so that it does not share a bug with the server. It
// needs no build step and no dependency: BLAKE3 is below, and Ed25519 is
// the browser's own (or Node's).
//
//   import { verify } from "./verify.js";
//   const verdict = await verify(resultText, notaryHex);
//
// `resultText` is the JSON of a tool result's `structuredContent`, as
// text: `{ "data": ..., "receipt": ... }`.

// --- BLAKE3, after the reference implementation ----------------------------

const IV = [
  0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];
const PERMUTATION = [2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8];
const CHUNK_START = 1, CHUNK_END = 2, PARENT = 4, ROOT = 8;
const DERIVE_KEY_CONTEXT = 32, DERIVE_KEY_MATERIAL = 64;
const BLOCK = 64, CHUNK = 1024;

const rotr = (x, n) => (x >>> n) | (x << (32 - n));

function g(s, a, b, c, d, mx, my) {
  s[a] = (s[a] + s[b] + mx) | 0;
  s[d] = rotr(s[d] ^ s[a], 16);
  s[c] = (s[c] + s[d]) | 0;
  s[b] = rotr(s[b] ^ s[c], 12);
  s[a] = (s[a] + s[b] + my) | 0;
  s[d] = rotr(s[d] ^ s[a], 8);
  s[c] = (s[c] + s[d]) | 0;
  s[b] = rotr(s[b] ^ s[c], 7);
}

function compress(cv, words, counter, length, flags) {
  const s = Int32Array.of(...cv, IV[0], IV[1], IV[2], IV[3], counter, 0, length, flags);
  let m = words;
  for (let round = 0; round < 7; round++) {
    g(s, 0, 4, 8, 12, m[0], m[1]);
    g(s, 1, 5, 9, 13, m[2], m[3]);
    g(s, 2, 6, 10, 14, m[4], m[5]);
    g(s, 3, 7, 11, 15, m[6], m[7]);
    g(s, 0, 5, 10, 15, m[8], m[9]);
    g(s, 1, 6, 11, 12, m[10], m[11]);
    g(s, 2, 7, 8, 13, m[12], m[13]);
    g(s, 3, 4, 9, 14, m[14], m[15]);
    m = PERMUTATION.map((from) => m[from]);
  }
  for (let i = 0; i < 8; i++) {
    s[i] ^= s[i + 8];
    s[i + 8] ^= cv[i];
  }
  return s;
}

/** A block of up to 64 bytes as sixteen little-endian words, zero-padded. */
function wordsOf(bytes) {
  const padded = new Uint8Array(BLOCK);
  padded.set(bytes);
  const view = new DataView(padded.buffer);
  return Array.from({ length: 16 }, (_, i) => view.getInt32(i * 4, true));
}

/** What is needed to finish a chunk or a parent either as a node or as the root. */
const output = (cv, words, counter, length, flags) => ({
  chain: () => Array.from(compress(cv, words, counter, length, flags).subarray(0, 8)),
  root: () => {
    const out = new Uint8Array(32);
    const view = new DataView(out.buffer);
    compress(cv, words, 0, length, flags | ROOT)
      .subarray(0, 8)
      .forEach((word, i) => view.setInt32(i * 4, word, true));
    return out;
  },
});

function chunkOutput(key, bytes, counter, flags) {
  let cv = key;
  let at = 0;
  let start = CHUNK_START;
  while (bytes.length - at > BLOCK) {
    cv = Array.from(
      compress(cv, wordsOf(bytes.subarray(at, at + BLOCK)), counter, BLOCK, flags | start).subarray(0, 8),
    );
    start = 0;
    at += BLOCK;
  }
  const last = bytes.subarray(at);
  return output(cv, wordsOf(last), counter, last.length, flags | start | CHUNK_END);
}

const parent = (left, right, key, flags) =>
  output(key, [...left, ...right], 0, BLOCK, flags | PARENT);

function hashWith(key, flags, bytes) {
  const stack = [];
  let counter = 0;
  let at = 0;
  // Every chunk but the last is known not to be the root.
  while (bytes.length - at > CHUNK) {
    let cv = chunkOutput(key, bytes.subarray(at, at + CHUNK), counter, flags).chain();
    counter += 1;
    for (let total = counter; (total & 1) === 0; total >>= 1) {
      cv = parent(stack.pop(), cv, key, flags).chain();
    }
    stack.push(cv);
    at += CHUNK;
  }
  let out = chunkOutput(key, bytes.subarray(at), counter, flags);
  while (stack.length > 0) {
    out = parent(stack.pop(), out.chain(), key, flags);
  }
  return out.root();
}

const utf8 = (text) => new TextEncoder().encode(text);

/** BLAKE3 in key-derivation mode under `context`: one of laicai's domains. */
export function derived(context) {
  const key = wordsOf(hashWith(IV, DERIVE_KEY_CONTEXT, utf8(context))).slice(0, 8);
  return (bytes) => hashWith(key, DERIVE_KEY_MATERIAL, bytes);
}

/** A domain's hash of several parts, each prefixed with its length so that no two splits collide. */
function framed(context) {
  const hash = derived(context);
  return (...parts) => {
    const all = new Uint8Array(parts.reduce((n, part) => n + 8 + part.length, 0));
    let at = 0;
    for (const part of parts) {
      new DataView(all.buffer).setBigUint64(at, BigInt(part.length), true);
      all.set(part, at + 8);
      at += 8 + part.length;
    }
    return hash(all);
  };
}

export const blake3 = (bytes) => hashWith(IV, 0, bytes);

const LEAF = framed("laicai 2026 seal leaf v1");
const NODE = framed("laicai 2026 seal node v1");
const FRESH = framed("laicai 2026 seal freshness v1");
const FORK = framed("laicai 2026 seal freshness node v2");
const HEAD = framed("laicai 2026 seal tree head v1");

// --- Canonical JSON: RFC 8785, integers only -------------------------------

/** A number kept as the digits it arrived in, since a double may not hold them. */
export class Digits {
  constructor(source) {
    this.source = source;
  }
}

/** Parses JSON without letting a 64-bit integer pass through a double. */
export function parseExactly(text) {
  return JSON.parse(text, (_, value, context) =>
    typeof value === "number" ? new Digits(context ? context.source : String(value)) : value,
  );
}

export function canonical(value) {
  if (value instanceof Digits) {
    if (!/^-?\d+$/.test(value.source)) {
      throw new Error(`number ${value.source} is not an integer`);
    }
    return value.source === "-0" ? "0" : value.source;
  }
  if (value === null || typeof value !== "object") {
    return JSON.stringify(value);
  }
  if (Array.isArray(value)) {
    return `[${value.map(canonical).join(",")}]`;
  }
  // The default sort compares UTF-16 code units, which is the order asked for.
  const members = Object.keys(value).sort();
  return `{${members.map((name) => `${JSON.stringify(name)}:${canonical(value[name])}`).join(",")}}`;
}

// --- The receipt ------------------------------------------------------------

export function unhex(text, length) {
  if (typeof text !== "string" || text.length !== length * 2 || /[^0-9a-f]/i.test(text)) {
    throw new Error(`expected ${length} bytes of hex`);
  }
  return Uint8Array.from(text.match(/../g) ?? [], (pair) => parseInt(pair, 16));
}

function whole(value, name) {
  const n = value instanceof Digits ? Number(value.source) : NaN;
  if (!Number.isSafeInteger(n) || n < 0) {
    throw new Error(`${name} is not a count`);
  }
  return n;
}

const u64 = (n) => {
  const out = new Uint8Array(8);
  new DataView(out.buffer).setBigUint64(0, BigInt(n), true);
  return out;
};

const same = (a, b) => a.length === b.length && a.every((byte, i) => byte === b[i]);

/** Walks an audit path from a leaf to the root: RFC 9162, section 2.1.3.2. */
function includes(leaf, index, size, path, root) {
  if (index >= size) {
    return false;
  }
  // Counts in a log outgrow 32 bits long before they outgrow a double,
  // so the halving is done by division and not by shifting.
  let f = index;
  let s = size - 1;
  let r = leaf;
  for (const sibling of path) {
    if (s === 0) {
      return false;
    }
    if (f % 2 === 1 || f === s) {
      r = NODE(sibling, r);
      while (f % 2 === 0 && f !== 0) {
        f = Math.floor(f / 2);
        s = Math.floor(s / 2);
      }
    } else {
      r = NODE(r, sibling);
    }
    f = Math.floor(f / 2);
    s = Math.floor(s / 2);
  }
  return s === 0 && same(r, root);
}

/**
 * Walks from a key's entry in the freshness map up to the map's root. Each
 * fork parts the keys below it on one bit; nearer the root, on an earlier one.
 */
function isLatest(key, index, bits, path, root) {
  if (bits.length !== path.length) {
    return false;
  }
  let below = 256;
  let r = FRESH(key, u64(index));
  for (const [i, bit] of bits.entries()) {
    if (bit >= below) {
      return false;
    }
    below = bit;
    const one = (key[bit >> 3] >> (7 - (bit & 7))) & 1;
    r = one ? FORK(Uint8Array.of(bit), path[i], r) : FORK(Uint8Array.of(bit), r, path[i]);
  }
  return same(r, root);
}

/**
 * Checks that the notary signed a log holding exactly this answer, and
 * nothing newer for the same question when it signed.
 *
 * @param {string} resultText a tool result's `structuredContent`, as JSON text
 * @param {string} notaryHex the notary's public key, 64 hex digits
 * @returns {Promise<{ ok: boolean, why: string }>}
 */
export async function verify(resultText, notaryHex) {
  try {
    const { data, receipt } = parseExactly(resultText);
    const notary = unhex(notaryHex.trim(), 32);
    const key = unhex(receipt.key, 32);
    const root = unhex(receipt.root, 32);
    const freshRoot = unhex(receipt.fresh_root, 32);
    const index = whole(receipt.index, "index");
    const size = whole(receipt.tree_size, "tree_size");
    const paths = (hexes) => hexes.map((hex) => unhex(hex, 32));

    const leaf = LEAF(key, utf8(canonical(data)));
    if (!includes(leaf, index, size, paths(receipt.inclusion), root)) {
      return { ok: false, why: "this answer is not in the log the notary signed" };
    }
    const bits = receipt.fresh.bits.map((bit) => whole(bit, "bit"));
    if (!isLatest(key, index, bits, paths(receipt.fresh.path), freshRoot)) {
      return { ok: false, why: "a newer answer to the same question was already logged" };
    }
    const message = HEAD(u64(size), root, freshRoot, u64(whole(receipt.issued_at, "issued_at")));
    const signer = await crypto.subtle.importKey("raw", notary, { name: "Ed25519" }, false, ["verify"]);
    const signed = await crypto.subtle.verify("Ed25519", signer, unhex(receipt.signature, 64), message);
    return signed
      ? { ok: true, why: `entry ${index} of a log of ${size}, signed by the notary you named` }
      : { ok: false, why: "the log's head was not signed by the notary you named" };
  } catch (problem) {
    return { ok: false, why: `this is not a receipt that can be read: ${problem.message}` };
  }
}
