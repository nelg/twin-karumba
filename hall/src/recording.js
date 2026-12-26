// Reads a recording made by the game (src/replay.rs) far enough to know that it is one,
// and what it says about the run. The game itself is not played here.

const MAX_RAW = 12_000_000;

export class BadRecording extends Error { }

async function unpack(file) {
    const magic = new TextDecoder().decode(file.subarray(0, 4));
    if (magic != "TKR1") {
        throw new BadRecording("not a Twin Karumba recording");
    }
    const stream = new Blob([file.subarray(4)]).stream().pipeThrough(new DecompressionStream("deflate-raw"));
    const parts = [];
    let size = 0;
    try {
        for await (const part of stream) {
            size += part.length;
            if (size > MAX_RAW) {
                break;
            }
            parts.push(part);
        }
    } catch {
        throw new BadRecording("the recording is damaged");
    }
    if (size > MAX_RAW) {
        throw new BadRecording("the recording is too long");
    }
    const raw = new Uint8Array(size);
    let at = 0;
    for (const part of parts) {
        raw.set(part, at);
        at += part.length;
    }
    return raw;
}

/// { version, levels: [1, 2, ...], one_go, two, touch, secs }. `one_go`: the levels were
/// played one after the other, and not joined from several runs
export async function read_recording(file) {
    const raw = await unpack(file);
    let at = 0;
    const need = (n) => {
        if (at + n > raw.length) {
            throw new BadRecording("the recording is cut short");
        }
        at += n;
        return at - n;
    };
    const version_len = raw[need(1)];
    const version = new TextDecoder().decode(raw.subarray(need(version_len), at));
    if (!/^\d+\.\d+\.\d+$/.test(version)) {
        throw new BadRecording("the recording has no version");
    }
    need(1); // the rules it was played by
    const run = { version, levels: [], one_go: true, two: false, touch: false, secs: 0 };
    let ticks_all = 0;
    while (at < raw.length) {
        run.levels.push(raw[need(1)]);
        const bits = raw[need(1)];
        run.two ||= (bits & 1) != 0;
        // 4: joined from another run. In one go, every level after the first has scores (2)
        run.one_go &&= !(bits & 4) && (run.levels.length == 1 || (bits & 2) != 0);
        need(8 + (bits & 2 ? 8 : 0) + (bits & 8 ? 2 : 0) + 8); // hash of the map, high score, scores and lives carried over, random seed
        let ticks = 0;
        for (; ;) {
            const flags = raw[need(1)];
            if (flags & 128) {
                break; // end of the level
            }
            if (flags & 64) {
                need(4); // checksum
            }
            if (flags & 1) {
                ticks = raw[need(1)];
            }
            if (flags & 2 && raw[need(1)] & 2) {
                run.two = true; // player 2 dropped in
            }
            for (const player of [4, 8]) {
                if (flags & player) {
                    const buttons = raw[need(3)];
                    run.touch ||= player == 4 && (buttons & 8) != 0; // the touch crane
                }
            }
            if (flags & 16) {
                need(2);
            }
            if (flags & 32) {
                need(4);
            }
            ticks_all += ticks;
        }
    }
    run.secs = Math.round(ticks_all / 7200);
    return run;
}
