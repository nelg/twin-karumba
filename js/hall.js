// The hall of fame page: the list, one run's own page (?run=ID), and the form where its
// owner adds a country, a social name or a video.
//
// The service behind it is in the game's repository, in hall/.
"use strict";
(() => {
  // the address of the service
  const LIVE = "https://twin-karumba-hall.glen-ogilvie3276.workers.dev";
  const params = new URLSearchParams(location.search);
  const local = params.get("hall") || "";
  const HALL = /^http:\/\/localhost:\d+$/.test(local) ? local : LIVE;

  const SOCIAL = {
    youtube: ["YouTube", "https://www.youtube.com/@"],
    tiktok: ["TikTok", "https://www.tiktok.com/@"],
    instagram: ["Instagram", "https://www.instagram.com/"],
    x: ["X", "https://x.com/"],
    twitch: ["Twitch", "https://www.twitch.tv/"],
    facebook: ["Facebook", "https://www.facebook.com/"],
    github: ["GitHub", "https://github.com/"],
  };
  const COUNTRIES = ("AD AE AF AG AL AM AO AR AT AU AZ BA BB BD BE BF BG BH BI BJ BN BO BR BS BT BW BY BZ CA CD CF CG CH CI CK CL " +
    "CM CN CO CR CU CV CY CZ DE DJ DK DM DO DZ EC EE EG ER ES ET FI FJ FM FR GA GB GD GE GH GL GM GN GQ GR GT GW GY HK HN HR HT " +
    "HU ID IE IL IN IQ IR IS IT JM JO JP KE KG KH KI KM KN KP KR KW KZ LA LB LC LI LK LR LS LT LU LV LY MA MC MD ME MG MH MK ML " +
    "MM MN MO MR MT MU MV MW MX MY MZ NA NC NE NG NI NL NO NP NR NU NZ OM PA PE PF PG PH PK PL PR PS PT PW PY QA RO RS RU RW SA " +
    "SB SC SD SE SG SI SK SL SM SN SO SR SS ST SV SY SZ TD TG TH TJ TL TM TN TO TR TT TV TW TZ UA UG US UY UZ VA VC VE VN VU WS " +
    "XK YE ZA ZM ZW").split(" ");
  const country_names = new Intl.DisplayNames(["en"], { type: "region" });

  const $ = (id) => document.getElementById(id);

  // everything from the hall goes in as text, never as HTML
  function el(tag, props = {}, ...children) {
    const e = Object.assign(document.createElement(tag), props);
    e.append(...children.filter((c) => c != null));
    return e;
  }
  const link = (href, text, cls = "") => el("a", { href, className: cls, rel: "nofollow noopener" }, text);

  function time(secs) {
    const [h, m, s] = [Math.floor(secs / 3600), Math.floor(secs / 60) % 60, secs % 60].map((n) => String(n).padStart(2, "0"));
    return h == "00" ? `${m}:${s}` : `${Number(h)}:${m}:${s}`;
  }
  const names = (run) => (run.name2 ? `${run.name} + ${run.name2}` : run.name);
  const score = (run) => Math.max(run.score, run.score2 ?? 0).toLocaleString("en");
  const lives = (run) => `${run.deaths} ${run.deaths == 1 ? "ship" : "ships"} lost, ${run.earned} ${run.earned == 1 ? "life" : "lives"} earned`;
  const feats = (run) => [
    [run.codes == 0, "no level codes", "used a level code"],
    [run.deaths <= run.earned, run.deaths == 0 ? "no ships lost" : lives(run), lives(run)],
    [run.left_behind == 0, "nobody left behind", `${run.left_behind} ${run.left_behind == 1 ? "pilot" : "pilots"} left behind`],
  ];

  const MEDALS = {
    gold: "the whole game in one run without a level code, 3 or more lives left (two players: 6) and no pilot left behind",
    silver: "the whole game in one run without a level code",
    bronze: "every level finished, over several runs",
  };
  function medal(run) {
    if (run.codes) return "bronze";
    return run.deaths > run.earned || run.left_behind ? "silver" : "gold";
  }
  // gold, and not one ship lost
  const legendary = (run) => (medal(run) == "gold" && run.deaths == 0 ? el("span", { className: "legendary", title: "Gold, and not one ship lost" }, "Legendary") : null);
  const two_players = (run) => (run.name2 ? el("span", { className: "two", title: "Flown by two players together" }, "2 players") : null);
  const medal_badge = (kind) => el("span", { className: `medal ${kind}` }, `${kind[0].toUpperCase()}${kind.slice(1)}`);

  function watch_link(run, text, cls) {
    // a recording only plays on the version of the game that made it, or with the
    // same levels and rules: that version's own play page always does
    if (!/^\d+\.\d+\.\d+$/.test(run.version)) return null;
    const replay = `${HALL}/runs/${run.id}/recording`;
    return link(`play/v${run.version}/?replay=${encodeURIComponent(replay)}`, text, cls);
  }
  function social_link(run) {
    const site = SOCIAL[run.social];
    return site && run.handle ? link(site[1] + encodeURIComponent(run.handle), `${run.handle} on ${site[0]}`) : null;
  }
  const VIDEO_SITES = [
    ["YouTube", "youtube.com", "youtu.be"], ["TikTok", "tiktok.com"], ["Instagram", "instagram.com"], ["Facebook", "facebook.com", "fb.watch"],
    ["X", "x.com", "twitter.com"], ["Twitch", "twitch.tv"], ["Vimeo", "vimeo.com"], ["Reddit", "reddit.com", "redd.it"],
    ["Bluesky", "bsky.app"], ["Threads", "threads.net", "threads.com"], ["Dailymotion", "dailymotion.com"],
  ];
  /// { site, href } of a video on one of these sites (the hall has the same list), or null
  function video(text) {
    let url;
    try { url = new URL(/^https?:\/\//i.test(text) ? text : `https://${text}`); } catch { return null; }
    url.protocol = "https:";
    const site = VIDEO_SITES.find(([, ...hosts]) => hosts.some((h) => url.hostname == h || url.hostname.endsWith(`.${h}`)));
    return site && url.pathname.length > 1 ? { site: site[0], href: url.href } : null;
  }
  function video_link(run) {
    const v = run.video ? video(run.video) : null;
    return v && link(v.href, `Video on ${v.site}`);
  }

  async function ask(path, options) {
    let answer;
    try {
      answer = await fetch(HALL + path, options);
    } catch {
      throw new Error("The hall of fame can't be reached right now. Try again in a while.");
    }
    const value = await answer.json().catch(() => ({}));
    if (!answer.ok) throw new Error(value.error ? `Sorry: ${value.error}.` : "The hall of fame has a problem. Try again in a while.");
    return value;
  }

  // ---------------------------------------------------------------- the list

  function show_list(runs) {
    const platform = $("platform").value;
    const shown = runs.filter((r) => !platform || r.platform == platform);
    const place = {};
    $("rows").replaceChildren(...shown.flatMap((run) => {
      const kind = medal(run);
      const first = !place[kind];
      place[kind] = (place[kind] ?? 0) + 1;
      const who = el("td", {}, link(own_address(run.id), names(run), "pilot"));
      who.append(...[legendary(run), two_players(run)].filter(Boolean));
      if (run.country) who.append(el("span", { className: "from" }, country_names.of(run.country)));
      const links = [social_link(run), video_link(run)].filter(Boolean);
      if (links.length) who.append(el("span", { className: "links" }, ...links));
      const row = el("tr", {},
        el("td", { className: "rank" }, String(place[kind])), who, el("td", { className: "num" }, score(run)),
        el("td", { className: "num" }, String(run.deaths)), el("td", { className: "num" }, String(run.earned)), el("td", { className: "num" }, String(run.left_behind)),
        el("td", { className: "num" }, time(run.secs)), el("td", {}, run.platform == "mobile" ? "Mobile" : "PC"),
        el("td", {}, watch_link(run, "Watch")));
      return first ? [el("tr", { className: "medal-row" }, el("th", { colSpan: 9, scope: "rowgroup" }, medal_badge(kind), MEDALS[kind])), row] : [row];
    }));
    $("list").hidden = shown.length == 0;
    say(shown.length ? "" : runs.length ? "Nobody on that platform yet." : "Nobody has made it to the end yet. The first place is free.");
  }

  function say(text) {
    $("message").textContent = text;
    $("message").hidden = !text;
  }

  // ---------------------------------------------------------------- one run

  function own_address(id) {
    return `hall.html?${local && HALL == local ? `hall=${encodeURIComponent(local)}&` : ""}run=${id}`;
  }

  function show_run(run) {
    document.title = `${names(run)} in the Twin Karumba hall of fame`;
    const kind = medal(run);
    $("run-name").replaceChildren(...[names(run), medal_badge(kind), legendary(run), two_players(run)].filter(Boolean));
    $("run-facts").replaceChildren(...[
      ...feats(run).map(([yes, good, bad]) => el("li", { className: yes ? "won" : "" }, yes ? good : bad)),
    ]);
    const by_two = run.name2 ? ` (${run.name} ${run.score.toLocaleString("en")}, ${run.name2} ${run.score2.toLocaleString("en")})` : "";
    $("run-line").textContent = `${score(run)} points${by_two} in ${time(run.secs)} on ${run.platform == "mobile" ? "a phone or tablet" : "a PC"}` +
      `${run.country ? `, from ${country_names.of(run.country)}` : ""}. Version ${run.version}, ${new Date(run.at * 1000).toLocaleDateString("en", { dateStyle: "long" })}.`;
    const links = [social_link(run), video_link(run)].filter(Boolean);
    $("run-links").replaceChildren(...links);
    $("run-links").hidden = !links.length;
    const watch = watch_link(run, "Watch this run", "btn");
    $("run-buttons").replaceChildren(...[watch].filter(Boolean));
    show_share(run, kind);
    const copy = el("button", { type: "button", className: "btn secondary" }, "Copy the link");
    copy.onclick = async () => {
      try {
        await navigator.clipboard.writeText(new URL(own_address(run.id), location.href).href);
        copy.textContent = "Copied";
      } catch {
        copy.textContent = "Copy it from the address bar";
      }
      setTimeout(() => { copy.textContent = "Copy the link"; }, 2500);
    };
    $("run-buttons").append(copy);
    $("run").hidden = false;
  }

  function show_share(run, kind) {
    const here = new URL(own_address(run.id), location.href).href;
    const text = `${names(run)} won a ${kind} medal${legendary(run) ? " and the Legendary badge" : ""} in Twin Karumba with ${score(run)} points!`;
    const [u, t, both] = [here, text, `${text} ${here}`].map(encodeURIComponent);
    const places = [
      ["X", `https://x.com/intent/post?text=${t}&url=${u}`],
      ["Facebook", `https://www.facebook.com/sharer/sharer.php?u=${u}`],
      ["Reddit", `https://www.reddit.com/submit?url=${u}&title=${t}`],
      ["Bluesky", `https://bsky.app/intent/compose?text=${both}`],
      ["Threads", `https://www.threads.net/intent/post?text=${both}`],
      ["WhatsApp", `https://wa.me/?text=${both}`],
      ["Telegram", `https://t.me/share/url?url=${u}&text=${t}`],
    ].map(([name, href]) => Object.assign(link(href, name), { target: "_blank" }));
    // phones have their own share menu, with every app on it
    if (navigator.share) {
      const more = el("button", { type: "button", className: "btn secondary" }, "Share…");
      more.onclick = () => navigator.share({ title: document.title, text, url: here }).catch(() => { /* closed again */ });
      $("run-buttons").append(more);
    }
    $("run-share").replaceChildren("Share on ", ...places);
  }

  const key_name = (id) => `hall-key-${id}`;

  /// The game opens the page with #key=...: keep the key in this browser, and take it out
  /// of the address so that a copied link doesn't give it away.
  function take_key(id) {
    const key = (location.hash.match(/^#key=([a-z0-9]{24})$/) || [])[1];
    if (key) {
      try { localStorage.setItem(key_name(id), key); } catch { /* it works until the page closes */ }
      history.replaceState(null, "", location.pathname + location.search);
      return key;
    }
    try { return localStorage.getItem(key_name(id)); } catch { return null; }
  }

  function video_address(text) {
    text = text.trim();
    if (text == "") return "";
    const v = video(text);
    if (!v) throw new Error(`The video link has to be on one of these: ${VIDEO_SITES.map((s) => s[0]).join(", ")}.`);
    return v.href;
  }

  function show_form(run, key) {
    const form = $("mine");
    const auth = { Authorization: `Bearer ${key}` };
    const options = (select, pairs) => select.replaceChildren(el("option", { value: "" }, "Not shown"), ...pairs.map(([value, text]) => el("option", { value }, text)));
    options(form.country, COUNTRIES.map((c) => [c, country_names.of(c)]).sort((a, b) => a[1].localeCompare(b[1])));
    options(form.social, Object.entries(SOCIAL).map(([k, [text]]) => [k, text]));
    form.country.value = run.country ?? "";
    form.social.value = run.social ?? "";
    form.handle.value = run.handle ?? "";
    form.video.value = run.video ?? "";
    const social_changed = () => { $("handle-label").hidden = !form.social.value; form.handle.required = !!form.social.value; };
    form.social.onchange = social_changed;
    social_changed();
    const tell = (text, bad) => { $("mine-message").textContent = text; $("mine-message").className = bad ? "bad" : ""; };
    form.onsubmit = async (e) => {
      e.preventDefault();
      form.save.disabled = true;
      try {
        const social = form.social.value;
        const change = { country: form.country.value, social, handle: social ? form.handle.value.trim().replace(/^@/, "") : "", video: video_address(form.video.value) };
        await ask(`/runs/${run.id}`, { method: "PATCH", headers: { ...auth, "Content-Type": "application/json" }, body: JSON.stringify(change) });
        for (const k in change) run[k] = change[k] || null;
        show_run(run);
        tell("Saved.");
      } catch (e) {
        tell(e.message, true);
      }
      form.save.disabled = false;
    };
    // two presses, so a slip doesn't lose the run
    let sure = false;
    form.remove.onclick = async () => {
      if (!sure) {
        sure = true;
        form.remove.textContent = "Press again to remove it for good";
        setTimeout(() => { sure = false; form.remove.textContent = "Remove my run"; }, 5000);
        return;
      }
      try {
        await ask(`/runs/${run.id}`, { method: "DELETE", headers: auth });
        try { localStorage.removeItem(key_name(run.id)); } catch { /* nothing kept */ }
        $("run").hidden = true;
        say("Your run and its recording are gone from the hall.");
      } catch (e) {
        tell(e.message, true);
      }
    };
    form.hidden = false;
  }

  async function start() {
    if (!HALL) {
      say("The hall of fame opens soon.");
      return;
    }
    const id = params.get("run");
    try {
      if (id && /^[a-z0-9]{8}$/.test(id)) {
        const key = take_key(id);
        const run = await ask(`/runs/${id}`);
        show_run(run);
        if (key) show_form(run, key);
        say("");
        return;
      }
      const { runs } = await ask("/runs");
      $("platform").onchange = () => show_list(runs);
      $("filter").hidden = runs.length == 0;
      show_list(runs);
    } catch (e) {
      say(e.message);
    }
  }
  start();
})();
