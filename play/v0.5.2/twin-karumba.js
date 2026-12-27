// Twin Karumba in the browser: the page's side of src/platform.rs and src/audio.rs.
//
// macroquad's loader (mq_js_bundle.js) runs the game's WebAssembly and gives it
// WebGL and input. This file adds what the game needs on top of that:
// - sound: the game mixes 44.1 kHz stereo itself and hands over chunks to play,
// - the high score, kept in local storage,
// - the test switches, read from the page address (?play=1&start_section=4),
// - a few keyboard and mouse fixes for a game running inside a page.
//
// It must load after mq_js_bundle.js and before load("twin-karumba.wasm").

"use strict";

(function () {
    const RATE = 44100;
    const STORE_PREFIX = "twin-karumba.";
    const canvas = document.querySelector("#glcanvas");

    // ---------------------------------------------------------------- sound

    // Browsers only let a page make sound after a key press or click, so the
    // audio context is made on the first one. Until then the game is told the
    // queue is full, and it mixes nothing (the title song starts on that key).
    let ctx = null;
    let next_time = 0; // when the next chunk starts, in the context's clock

    function unlock_audio() {
        if (!ctx) {
            const AudioContext = window.AudioContext || window.webkitAudioContext;
            if (!AudioContext) {
                return;
            }
            try {
                // the game's own rate, so chunks aren't resampled one by one
                ctx = new AudioContext({ sampleRate: RATE, latencyHint: "interactive" });
            } catch (e) {
                ctx = new AudioContext();
            }
        }
        if (ctx.state == "suspended") {
            ctx.resume();
        }
    }
    for (const type of ["keydown", "mousedown", "touchstart"]) {
        window.addEventListener(type, unlock_audio, true);
    }

    function audio_queued() {
        if (!ctx || ctx.state != "running") {
            return 1.0;
        }
        return Math.max(0, next_time - ctx.currentTime);
    }

    function audio_push(ptr, len) {
        if (!ctx || ctx.state != "running") {
            return;
        }
        const frames = len >> 1;
        const samples = new Float32Array(wasm_memory.buffer, ptr, len);
        const buffer = ctx.createBuffer(2, frames, RATE);
        const left = buffer.getChannelData(0);
        const right = buffer.getChannelData(1);
        for (let i = 0; i < frames; i++) {
            left[i] = samples[i * 2];
            right[i] = samples[i * 2 + 1];
        }
        const node = ctx.createBufferSource();
        node.buffer = buffer;
        node.connect(ctx.destination);
        // chunks play back to back; after a gap (first chunk, or the tab was
        // hidden) start again a moment from now
        const now = ctx.currentTime;
        if (next_time < now + 0.005) {
            next_time = now + 0.03;
        }
        node.start(next_time);
        next_time += frames / RATE;
    }

    // ---------------------------------------------------------------- options

    // TK_START_SECTION is ?start_section=4 (or ?TK_START_SECTION=4). A switch
    // with no value (?god) counts as set.
    function option(name_ptr, name_len, out_ptr, cap) {
        const name = new TextDecoder().decode(new Uint8Array(wasm_memory.buffer, name_ptr, name_len));
        const params = new URLSearchParams(window.location.search);
        const short_name = name.replace(/^TK_/, "").toLowerCase();
        const value = params.has(short_name) ? params.get(short_name) : params.get(name);
        if (value === null) {
            return -1;
        }
        const bytes = new TextEncoder().encode(value).subarray(0, cap);
        new Uint8Array(wasm_memory.buffer, out_ptr, cap).set(bytes);
        return bytes.length;
    }

    // ---------------------------------------------------------------- save files

    // a save file (such as hiscores.txt) is a local storage entry
    function store_get(name_ptr, name_len, out_ptr, cap) {
        const name = new TextDecoder().decode(new Uint8Array(wasm_memory.buffer, name_ptr, name_len));
        let value = null;
        try {
            value = window.localStorage.getItem(STORE_PREFIX + name);
        } catch (e) { } // storage is turned off
        if (value === null) {
            return -1;
        }
        const bytes = new TextEncoder().encode(value).subarray(0, cap);
        new Uint8Array(wasm_memory.buffer, out_ptr, cap).set(bytes);
        return bytes.length;
    }

    function store_set(name_ptr, name_len, text_ptr, text_len) {
        const dec = new TextDecoder();
        const name = dec.decode(new Uint8Array(wasm_memory.buffer, name_ptr, name_len));
        const text = dec.decode(new Uint8Array(wasm_memory.buffer, text_ptr, text_len));
        try {
            window.localStorage.setItem(STORE_PREFIX + name, text);
        } catch (e) { }
    }

    // ---------------------------------------------------------------- hall of fame

    let hall_answer = null; // { status, bytes }, once it's there
    let hall_asked = 0; // counts the requests: only the last one's answer matters

    function text_at(ptr, len) {
        return new TextDecoder().decode(new Uint8Array(wasm_memory.buffer, ptr, len));
    }

    function hall_request(url, options, secs) {
        const mine = ++hall_asked;
        const stop = new AbortController();
        const timer = setTimeout(() => stop.abort(), secs * 1000);
        hall_answer = null;
        fetch(url, { ...options, signal: stop.signal })
            .then(async (r) => ({ status: r.status, bytes: new Uint8Array(await r.arrayBuffer()) }))
            .catch(() => ({ status: 0, bytes: new Uint8Array(0) }))
            .then((answer) => {
                clearTimeout(timer);
                if (mine == hall_asked) {
                    hall_answer = answer;
                }
            });
    }

    function hall_send(url_ptr, url_len, file_ptr, file_len, secs) {
        const body = new Uint8Array(wasm_memory.buffer, file_ptr, file_len).slice();
        hall_request(text_at(url_ptr, url_len), { method: "POST", body }, secs);
    }

    function hall_get(url_ptr, url_len, secs) {
        hall_request(text_at(url_ptr, url_len), {}, secs);
    }

    function hall_poll(status_ptr, out_ptr, cap) {
        if (!hall_answer) {
            return -1;
        }
        const bytes = hall_answer.bytes.subarray(0, cap);
        new Uint32Array(wasm_memory.buffer, status_ptr, 1)[0] = hall_answer.status;
        new Uint8Array(wasm_memory.buffer, out_ptr, cap).set(bytes);
        hall_answer = null;
        return bytes.length;
    }

    function open_page(url_ptr, url_len) {
        const url = text_at(url_ptr, url_len);
        if (url.startsWith("https://")) {
            window.open(url, "_blank", "noopener");
        }
    }

    // ---------------------------------------------------------------- input

    function modifiers(event) {
        return (event.shiftKey ? 1 : 0) | (event.ctrlKey ? 2 : 0) | (event.altKey ? 4 : 0);
    }

    // Runs before macroquad's own key handler (capture phase).
    canvas.addEventListener("keydown", function (event) {
        // Alt+Enter: full screen. It has to be asked for here, inside the key event.
        if (event.code == "Enter" && event.altKey && !event.repeat) {
            if (document.fullscreenElement) {
                document.exitFullscreen();
            } else if (canvas.requestFullscreen) {
                canvas.requestFullscreen();
            }
        }
        // Keep game keys from also doing browser things (/ and ' are quick find in
        // Firefox, Alt opens the menu, Tab leaves the game). Browser shortcuts with
        // Ctrl or Cmd, and F5, F11 and F12, are left alone.
        const browser_key = event.ctrlKey || event.metaKey || ["F5", "F11", "F12"].includes(event.code);
        if (!browser_key) {
            event.preventDefault();
            // that also stops the browser's keypress event, so typed letters (names on the
            // high score board) are passed on here. The loader does space, ' and / itself.
            if (wasm_exports && event.key.length == 1 && !" '/".includes(event.key)) {
                wasm_exports.key_press(event.key.codePointAt(0));
            }
        }
        // macroquad's loader sends the wrong code for the / key, so send the right one
        if (event.code == "Slash" && wasm_exports) {
            wasm_exports.key_down(47, modifiers(event), event.repeat);
        }
    }, true);
    canvas.addEventListener("keyup", function (event) {
        if (event.code == "Slash" && wasm_exports) {
            wasm_exports.key_up(47, modifiers(event));
        }
    }, true);

    // right button is the bomb and middle is the crane: no menu, no scroll mode
    canvas.addEventListener("contextmenu", function (event) { event.preventDefault(); });
    canvas.addEventListener("mousedown", function (event) {
        if (event.button == 1) {
            event.preventDefault();
        }
        canvas.focus();
    });
    // keys go to the canvas, so give it the keyboard back when the page has it
    window.addEventListener("keydown", function () {
        if (document.activeElement != canvas) {
            canvas.focus();
        }
    }, true);
    canvas.focus();

    // ---------------------------------------------------------------- loading

    function ready() {
        const loading = document.querySelector("#loading");
        if (loading) {
            loading.remove();
        }
    }

    // the functions the game imports (declared in src/platform.rs)
    Object.assign(importObject.env, {
        tk_audio_queued: audio_queued,
        tk_audio_push: audio_push,
        tk_option: option,
        tk_store_get: store_get,
        tk_store_set: store_set,
        tk_ready: ready,
        tk_hall_send: hall_send,
        tk_hall_get: hall_get,
        tk_hall_poll: hall_poll,
        tk_open: open_page,
    });
})();
