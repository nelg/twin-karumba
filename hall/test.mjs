// Tests the hall against a running one:
//   npx wrangler dev --port 8787 --var ADMIN_KEY:test      (in one terminal)
//   node test.mjs http://localhost:8787                    (in another)
// It adds runs, and takes them down again.

import assert from "node:assert/strict";
import { deflateRawSync } from "node:zlib";

const HALL = process.argv[2] ?? "http://localhost:8787";

/// A made-up recording that has the right shape: `levels` of `secs` seconds each.
function recording(levels, { secs = 2, touch = false, joined = false, seed = Math.random() * 2 ** 31 } = {}) {
    const out = [5, ...Buffer.from("0.5.0")];
    for (const level of levels) {
        const carry = level > levels[0]; // the scores from the level before
        const start = Buffer.alloc(carry ? 22 : 14);
        start[0] = level;
        start[1] = (carry ? 2 : 0) | (joined ? 4 : 0);
        start.writeUInt32LE(seed >>> 0, start.length - 8);
        out.push(...start);
        out.push(1 | 4, 120, touch ? 8 : 0, 0, 0); // 1/60 s frames; the buttons
        out.push(...Array(secs * 60 - 1).fill(0), 128);
    }
    return Buffer.concat([Buffer.from("TKR1"), deflateRawSync(Buffer.from(out))]);
}

async function call(method, path, body, key) {
    const headers = key ? { Authorization: `Bearer ${key}` } : {};
    const answer = await fetch(HALL + path, { method, body, headers });
    return { status: answer.status, json: await answer.json() };
}
const post = (file, more = "name=glen&score=1234&deaths=0&left=0") => call("POST", `/runs?${more}`, file);
const all = [1, 2, 3, 4, 5];

const file = recording(all, { touch: true });
const good = await post(file, "name=%3Cb%3Eglen%20o!&score=1234&deaths=0&left=2");
assert.equal(good.status, 201);
const { id, key } = good.json;
assert.equal((await post(file)).status, 409, "the same run twice");

const run = (await call("GET", `/runs/${id}`)).json;
assert.deepEqual(
    [run.name, run.score, run.codes, run.deaths, run.left_behind, run.platform, run.secs, run.version, run.key_hash],
    ["BGLEN O", 1234, 0, 0, 2, "mobile", 10, "0.5.0", undefined],
);
const back = Buffer.from(await (await fetch(`${HALL}/runs/${id}/recording`)).arrayBuffer());
assert.ok(back.equals(file), "the recording comes back as it was sent");

// what doesn't get in
assert.equal((await post(Buffer.from("hello"))).status, 400);
assert.equal((await post(recording([1, 2, 3]))).status, 400, "not to the end");
assert.equal((await post(recording([1, 5]))).status, 400, "a level missing");
assert.equal((await post(recording(all), "name=x&score=-5&deaths=0&left=0")).status, 400);

assert.equal((await post(recording([4, 5]))).status, 400, "part of the game");
assert.equal((await post(undefined)).status, 400, "nothing about the run");

// from a level code: no recording, and the game says the rest
const code = await post(undefined, "name=code&score=99999&deaths=0&left=0&version=0.5.0&secs=700&platform=mobile");
assert.equal(code.status, 201);
const part = (await call("GET", `/runs/${code.json.id}`)).json;
assert.deepEqual([part.codes, part.secs, part.platform, part.version, part.name2], [1, 700, "mobile", "0.5.0", null]);
assert.equal((await fetch(`${HALL}/runs/${code.json.id}/recording`)).status, 404);
assert.equal(part.recorded, 0);
// the best run of each level, joined: still bronze, but with a recording
const joined = await post(recording(all, { joined: true }), "name=joined&score=5&deaths=0&left=0");
const best = (await call("GET", `/runs/${joined.json.id}`)).json;
assert.deepEqual([best.codes, best.recorded, run.recorded], [1, 1, 1]);
assert.equal((await call("DELETE", `/runs/${joined.json.id}`, undefined, joined.json.key)).status, 200);
const gold = await post(recording(all), "name=gold&score=10&deaths=0&left=0");

// its owner fills in the rest; nobody else can
const more = JSON.stringify({ country: "NZ", social: "youtube", handle: "glen", video: "https://www.tiktok.com/@glen/video/123" });
assert.equal((await call("PATCH", `/runs/${id}`, more, "wrong")).status, 403);
assert.equal((await call("PATCH", `/runs/${id}`, more, key)).status, 200);
for (const bad of [{ country: "nz" }, { social: "evil", handle: "a" }, { social: "x", handle: "a/../b" }, { social: "x" }, { video: "javascript:alert(1)" }, { video: "http://youtu.be/a" }, { video: "https://youtu.be.evil.com/a" }, { video: "https://notx.com/a" }, { video: "https://a@x.com/a" }, { video: "https://x.com/" }]) {
    assert.equal((await call("PATCH", `/runs/${id}`, JSON.stringify(bad), key)).status, 400, JSON.stringify(bad));
}
assert.equal((await call("PATCH", `/runs/${id}`, "null", key)).status, 400);
assert.equal((await call("GET", `/runs/${id}`)).json.handle, "glen");

const list = (await call("GET", "/runs")).json.runs.map((r) => r.id);
const places = [gold.json.id, id, code.json.id].map((x) => list.indexOf(x));
assert.ok(places[0] >= 0 && places[0] < places[1] && places[1] < places[2], "gold, silver, bronze, whatever the score");
assert.equal((await call("DELETE", `/runs/${gold.json.id}`, undefined, gold.json.key)).status, 200);

// taking them down, and the limit on how many a day
assert.equal((await call("DELETE", `/runs/${id}`, undefined, "wrong")).status, 403);
assert.equal((await call("DELETE", `/runs/${id}`, undefined, key)).status, 200);
assert.equal((await call("DELETE", `/runs/${code.json.id}`, undefined, code.json.key)).status, 200);
assert.equal((await call("GET", `/runs/${id}`)).status, 404);
assert.equal((await fetch(`${HALL}/runs/${id}/recording`)).status, 404);
let last = 0;
for (let i = 0; i < 21 && last != 429; i++) {
    last = (await post(Buffer.from("hello"))).status;
}
assert.equal(last, 429, "too many in a day");
console.log("the hall works");
