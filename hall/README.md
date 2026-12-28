# The online hall of fame

A small web service for players who finish the game: a Cloudflare Worker (`src/index.js`) and
its D1 database. Both fit in Cloudflare's free plan, with no card needed.

## Put it online

You need a free account at <https://dash.cloudflare.com/sign-up> and Node.js 22.19 or newer.
In this folder:

```sh
npx wrangler login      # opens the browser once, to connect to your account
npx wrangler deploy     # makes the database and puts the service online
```

`wrangler.jsonc` puts the service on `karumba-hall.elm.nz`, which only works on the Cloudflare
account that has that domain. On another account, change or remove the `routes` line first.

The first deploy may ask you to pick a name for your `workers.dev` address. It ends with the
service's address, such as `https://twin-karumba-hall.<your name>.workers.dev`. Then:

1. Open `<address>/runs`. It should say `{"runs":[]}`.
2. The game and the website already point at the hall of nelg/twin-karumba. For another one, put its
   address in `assets/tuning.json` (`hall.url`) and at the top of the website's
   `js/hall.js` (`LIVE`).

If the deploy says the database is missing, run `npx wrangler d1 create twin-karumba-hall`, add
the `database_id` it prints to the `DB` entry in `wrangler.jsonc`, and deploy again.

## Look after it

To be able to take down any run, make up a long password and store it with
`npx wrangler secret put ADMIN_KEY`. Then:

```sh
curl -X DELETE -H "Authorization: Bearer <password>" <address>/runs/<id>
```

The id is in the address of the run's page (`hall.html?run=<id>`). To update the service after
a change, run `npx wrangler deploy` again; the runs stay.

- **Medals:** gold is the whole game with no level code, no more ships lost than lives
  earned (so 3 or more left at the end, or 6 for two players), and no pilot left behind. The page adds a Legendary badge to gold without a single
  ship lost. Silver is the whole game with no level code. Bronze is every level finished with
  the help of level codes. Within a medal, the highest score comes first.
- **Bronze recordings:** the game keeps the highest scoring run of each level on the player's
  device, and joins them into one recording. Nobody gets in without a finished run of every
  level. A level where the player skipped to a stage isn't kept. Kept runs survive updates, unless the level or the rules of the game change.
- **What it keeps:** name, score, ships lost, lives earned, pilots left behind, time, platform, date and the recording, and the
  country, social name and video that the player adds. All of it is public. It doesn't keep
  addresses: to limit runs per day it counts a hash that changes daily.
- **Limits:** 20 runs a day from one address, 400 a day in all, 1.5 MB a recording.
- **Trust:** whether a level code was used comes from the recording, and so do time and
  platform. Score, ships lost, lives earned and pilots left behind are what the game reports, so someone
  could fake them. The recording is there for anyone to check.
- **Video links:** only to the sites in `VIDEO_SITES` in `src/index.js` (the same list is in
  the website's `js/hall.js`).
- **New last level:** change `LAST_LEVEL` in `src/index.js`.

## Test it

```sh
npx wrangler dev --port 8787 --var ADMIN_KEY:test    # a local copy, with its own database
node test.mjs http://localhost:8787                  # in another terminal
```

`TK_HALL=http://localhost:8787` points the game at the local copy (`?hall=...` in the browser
and on `hall.html`), and lets it take runs made with test switches.
