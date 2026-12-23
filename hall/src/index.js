// The online hall of fame for Twin Karumba.
//
//   GET    /runs                 everyone in the hall, best first (JSON)
//   GET    /runs/<id>            one of them
//   GET    /runs/<id>/recording  the recording, for ?replay= on the play page
//   POST   /runs?name=...        a finished run. The body is the recording (or empty, for
//                                a run from a level code). Answers { id, key }: the key
//                                lets its owner change the entry
//   PATCH  /runs/<id>            its owner adds a country, social name or video (JSON)
//   DELETE /runs/<id>            its owner takes it down; so can the admin key
//
// Medals: gold is the whole game with no level code, no ships lost and no pilot left
// behind, silver the whole game with no level code, bronze everyone else who got to the
// end. A bronze recording is the player's best run of each level, joined by the game. If
// the player's device doesn't have them all, the entry has no recording.
//
// What the server can see in the recording (levels, touch, two players, time) it takes
// from there. Score, ships lost and pilots left behind are what the game says; the
// recording is public, so anyone can watch and check.

import { BadRecording, read_recording } from "./recording.js";

const LAST_LEVEL = 5;
const MAX_FILE = 1_500_000; // a D1 row holds 2 MB
const PER_PERSON = 20; // runs a day from one address
const PER_DAY = 400; // from everyone
const MAX_NAME = 10;

// where a player's video may be: these sites and their subdomains
const VIDEO_SITES = [
    "youtube.com", "youtu.be", "tiktok.com", "instagram.com", "facebook.com", "fb.watch", "x.com", "twitter.com",
    "twitch.tv", "vimeo.com", "reddit.com", "redd.it", "bsky.app", "threads.net", "threads.com", "dailymotion.com",
];

const SOCIAL = ["youtube", "tiktok", "instagram", "x", "twitch", "facebook", "github"];

const TABLES = [
    `CREATE TABLE IF NOT EXISTS runs (
        id TEXT PRIMARY KEY, at INTEGER NOT NULL, key_hash TEXT NOT NULL, file_hash TEXT NOT NULL UNIQUE,
        version TEXT NOT NULL, name TEXT NOT NULL, name2 TEXT, score INTEGER NOT NULL, score2 INTEGER,
        secs INTEGER NOT NULL, codes INTEGER NOT NULL, deaths INTEGER NOT NULL, left_behind INTEGER NOT NULL,
        platform TEXT NOT NULL, country TEXT, social TEXT, handle TEXT, video TEXT)`,
    `CREATE TABLE IF NOT EXISTS recordings (id TEXT PRIMARY KEY, data BLOB NOT NULL)`,
    `CREATE TABLE IF NOT EXISTS sent (day TEXT NOT NULL, who TEXT NOT NULL, n INTEGER NOT NULL, PRIMARY KEY (day, who))`,
];
let tables_made = false;

class Refused extends Error {
    constructor(status, message) {
        super(message);
        this.status = status;
    }
}

const CORS = {
    "Access-Control-Allow-Origin": "*",
    "Access-Control-Allow-Methods": "GET, POST, PATCH, DELETE, OPTIONS",
    "Access-Control-Allow-Headers": "Authorization, Content-Type",
    "Access-Control-Max-Age": "86400",
};

function json(value, status = 200, headers = {}) {
    return new Response(JSON.stringify(value), {
        status,
        headers: { "Content-Type": "application/json; charset=utf-8", "X-Content-Type-Options": "nosniff", "Cache-Control": "no-store", ...CORS, ...headers },
    });
}

function hex(bytes) {
    return [...new Uint8Array(bytes)].map((b) => b.toString(16).padStart(2, "0")).join("");
}

async function sha256(data) {
    return hex(await crypto.subtle.digest("SHA-256", typeof data == "string" ? new TextEncoder().encode(data) : data));
}

function random(chars) {
    // no letters that look alike
    const abc = "abcdefghjkmnpqrstuvwxyz23456789";
    return [...crypto.getRandomValues(new Uint8Array(chars))].map((b) => abc[b % abc.length]).join("");
}

/// The game's own letters: capitals, digits, space, - and .
function clean_name(text) {
    return (text ?? "").toUpperCase().replace(/[^A-Z0-9 .\-]/g, "").replace(/ +/g, " ").trim().slice(0, MAX_NAME).trim();
}

function number(params, name, most) {
    const text = params.get(name) ?? "";
    const n = Number(text);
    if (!/^\d{1,9}$/.test(text) || n > most) {
        throw new Refused(400, `bad ${name}`);
    }
    return n;
}

/// The address of a video on one of the known sites, tidied up, or null.
function video_address(text) {
    let url;
    try {
        url = new URL(text);
    } catch {
        return null;
    }
    const known = VIDEO_SITES.some((site) => url.hostname == site || url.hostname.endsWith("." + site));
    const plain = url.protocol == "https:" && !url.username && !url.password && !url.port;
    return known && plain && url.pathname.length > 1 && url.href.length <= 300 ? url.href : null;
}

/// What the game says about a run that has no recording.
function told(params) {
    const version = params.get("version") ?? "";
    if (!/^\d{1,3}\.\d{1,3}\.\d{1,3}$/.test(version)) {
        throw new Refused(400, "bad version");
    }
    return { version, two: params.has("name2"), touch: params.get("platform") == "mobile", secs: number(params, "secs", 999_999) };
}

/// A few runs a day per address. Addresses aren't kept: only a hash that changes every day.
async function count_sent(env, request) {
    const day = new Date().toISOString().slice(0, 10);
    const who = (await sha256(`${day} ${request.headers.get("CF-Connecting-IP") ?? ""} ${env.ADMIN_KEY ?? ""}`)).slice(0, 24);
    const add = "INSERT INTO sent (day, who, n) VALUES (?1, ?2, 1) ON CONFLICT (day, who) DO UPDATE SET n = n + 1 RETURNING n";
    const [, mine, all] = await env.DB.batch([
        env.DB.prepare("DELETE FROM sent WHERE day < ?1").bind(day),
        env.DB.prepare(add).bind(day, who),
        env.DB.prepare(add).bind(day, "all"),
    ]);
    if (mine.results[0].n > PER_PERSON || all.results[0].n > PER_DAY) {
        throw new Refused(429, "too many runs today, try again tomorrow");
    }
}

async function post_run(request, env, params) {
    if (Number(request.headers.get("Content-Length") ?? 0) > MAX_FILE) {
        throw new Refused(413, "the recording is too big");
    }
    await count_sent(env, request);
    const file = new Uint8Array(await request.arrayBuffer());
    if (file.length > MAX_FILE) {
        throw new Refused(413, "the recording is too big");
    }
    const recorded = file.length > 0;
    const run = recorded ? await read_recording(file) : told(params);
    if (recorded && !(run.levels.length == LAST_LEVEL && run.levels.every((level, i) => level == i + 1))) {
        throw new Refused(400, "a recording has to be the whole game, from level 1 to the end");
    }
    const id = random(8);
    const key = random(24);
    const entry = {
        id,
        at: Math.floor(Date.now() / 1000),
        key_hash: await sha256(key),
        file_hash: recorded ? await sha256(file) : `none ${id}`,
        version: run.version,
        name: clean_name(params.get("name")) || "PILOT",
        name2: run.two ? clean_name(params.get("name2")) || "PLAYER 2" : null,
        score: number(params, "score", 99_999_999),
        score2: run.two ? number(params, "score2", 99_999_999) : null,
        secs: run.secs,
        codes: recorded && run.one_go ? 0 : 1,
        deaths: number(params, "deaths", 9999),
        left_behind: number(params, "left", 99),
        platform: run.touch ? "mobile" : "pc",
    };
    const names = Object.keys(entry);
    try {
        await env.DB.batch([
            env.DB.prepare(`INSERT INTO runs (${names.join(", ")}) VALUES (${names.map((_, i) => "?" + (i + 1)).join(", ")})`).bind(...Object.values(entry)),
            ...(recorded ? [env.DB.prepare("INSERT INTO recordings (id, data) VALUES (?1, ?2)").bind(id, file.buffer)] : []),
        ]);
    } catch (e) {
        if (String(e).includes("UNIQUE")) {
            throw new Refused(409, "this run is in the hall already");
        }
        throw e;
    }
    return json({ id, key }, 201);
}

const SHOWN = "id, at, version, name, name2, score, score2, secs, codes, deaths, left_behind, platform, country, social, handle, video, EXISTS (SELECT 1 FROM recordings WHERE recordings.id = runs.id) AS recorded";

async function may_change(request, env, id, admin_too) {
    const key = (request.headers.get("Authorization") ?? "").replace(/^Bearer /, "");
    if (admin_too && env.ADMIN_KEY && (await sha256(key)) == (await sha256(env.ADMIN_KEY))) {
        return;
    }
    const row = await env.DB.prepare("SELECT key_hash FROM runs WHERE id = ?1").bind(id).first();
    if (!row) {
        throw new Refused(404, "no such run");
    }
    if (row.key_hash != (await sha256(key))) {
        throw new Refused(403, "that isn't the key for this run");
    }
}

async function patch_run(request, env, id) {
    await may_change(request, env, id, false);
    const text = await request.text();
    let ask = null;
    try {
        ask = text.length < 2000 ? JSON.parse(text) : null;
    } catch { }
    if (ask === null || typeof ask != "object") {
        throw new Refused(400, "expected JSON");
    }
    // empty clears it. Links only go to the sites on the lists above.
    const field = (name, rule, what) => {
        const value = String(ask[name] ?? "").trim();
        if (value != "" && !rule(value)) {
            throw new Refused(400, what);
        }
        return value || null;
    };
    const country = field("country", (v) => /^[A-Z]{2}$/.test(v), "the country is a two letter code");
    const social = field("social", (v) => SOCIAL.includes(v), "that site isn't on the list");
    const handle = field("handle", (v) => /^[A-Za-z0-9._\-]{1,40}$/.test(v), "the profile name has letters, digits, . _ and - only");
    const video = video_address(field("video", video_address, "the video has to be a https link on YouTube, TikTok, Instagram, Facebook, X, Twitch or another of the common sites") ?? "");
    if ((social === null) != (handle === null)) {
        throw new Refused(400, "pick the site and give your name on it");
    }
    await env.DB.prepare("UPDATE runs SET country = ?2, social = ?3, handle = ?4, video = ?5 WHERE id = ?1").bind(id, country, social, handle, video).run();
    return json({ ok: true });
}

async function answer(request, env) {
    const url = new URL(request.url);
    if (!tables_made) {
        await env.DB.batch(TABLES.map((sql) => env.DB.prepare(sql)));
        tables_made = true;
    }
    const method = request.method == "HEAD" ? "GET" : request.method;
    if (url.pathname == "/runs") {
        if (method == "POST") {
            return post_run(request, env, url.searchParams);
        }
        if (method == "GET") {
            // gold, silver, bronze, then the score (the better of the two players)
            const { results } = await env.DB.prepare(
                `SELECT ${SHOWN} FROM runs
                 ORDER BY codes, (codes = 0 AND deaths = 0 AND left_behind = 0) DESC, MAX(score, COALESCE(score2, 0)) DESC, at LIMIT 500`,
            ).all();
            return json({ runs: results }, 200, { "Cache-Control": "public, max-age=30" });
        }
    }
    const match = url.pathname.match(/^\/runs\/([a-z0-9]{8})(\/recording)?$/);
    if (match) {
        const [, id, recording] = match;
        if (recording && method == "GET") {
            const row = await env.DB.prepare("SELECT data FROM recordings WHERE id = ?1").bind(id).first();
            if (!row) {
                throw new Refused(404, "no such run");
            }
            return new Response(new Uint8Array(row.data), {
                headers: { "Content-Type": "application/octet-stream", "X-Content-Type-Options": "nosniff", "Cache-Control": "public, max-age=3600", ...CORS },
            });
        }
        if (!recording && method == "GET") {
            const row = await env.DB.prepare(`SELECT ${SHOWN} FROM runs WHERE id = ?1`).bind(id).first();
            if (!row) {
                throw new Refused(404, "no such run");
            }
            return json(row);
        }
        if (!recording && method == "PATCH") {
            return patch_run(request, env, id);
        }
        if (!recording && method == "DELETE") {
            await may_change(request, env, id, true);
            await env.DB.batch(["runs", "recordings"].map((t) => env.DB.prepare(`DELETE FROM ${t} WHERE id = ?1`).bind(id)));
            return json({ ok: true });
        }
    }
    throw new Refused(404, "nothing here");
}

export default {
    async fetch(request, env) {
        if (request.method == "OPTIONS") {
            return new Response(null, { status: 204, headers: CORS });
        }
        try {
            return await answer(request, env);
        } catch (e) {
            if (e instanceof Refused) {
                return json({ error: e.message }, e.status);
            }
            if (e instanceof BadRecording) {
                return json({ error: e.message }, 400);
            }
            console.error(e);
            return json({ error: "the hall has a problem, try again later" }, 500);
        }
    },
};
