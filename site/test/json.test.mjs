import test from "node:test";
import assert from "node:assert/strict";
import { paint, pretty } from "../json.js";

const bare = (html) => html.replace(/<[^>]*>/g, "").replaceAll("&lt;", "<").replaceAll("&gt;", ">").replaceAll("&amp;", "&");

test("colouring changes no character", () => {
  for (const text of ['{"a": "b", "n": -1.5e3, "t": [true, null]}', '{"a": "half', '<b>&amp;</b> "x\\"y": 1', ""]) {
    assert.equal(bare(paint(text)), text);
  }
});

test("keys, texts, numbers and words are told apart", () => {
  assert.equal(paint('{"a": "b", "c": 1, "d": true}'),
    '{<span class="k">"a"</span>: <span class="s">"b"</span>, <span class="k">"c"</span>: <span class="n">1</span>, <span class="k">"d"</span>: <span class="w">true</span>}');
});

test("markup in a memo stays text", () => {
  assert.ok(!paint('{"memo": "<img src=x onerror=alert(1)>"}').includes("<img"));
});

test("one line becomes many, and what is not JSON is left alone", () => {
  assert.equal(pretty('{"a":[1]}'), '{\n  "a": [\n    1\n  ]\n}');
  assert.equal(pretty("not json"), "not json");
});
