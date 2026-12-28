# Changes

## v0.5.3: Every stage counts

- **A level only counts for the hall of fame if you fly all of its stages.** Skip to a stage and
  that level isn't kept, and the run can't win gold or silver. The levels after it count
  again, for bronze, if you fly every stage of them.
- The pause menu (touch) and the end of the level say so.
- Fixed: pressing the number of a stage the level doesn't have no longer counts as skipping.
- Builds you make yourself can leave out skipping: compile with `TK_NO_SECTION_SKIP=1`.

## v0.5.2: Your own level codes

- **Level codes are different on every device,** so they can't be passed around. The game makes
  them at its first start and keeps them. Codes from earlier versions no longer work: finish a
  level again to see the code for the next one.
- Watching someone's run doesn't show any codes.
- Builds you make yourself have fixed codes for testing, unless compiled with `TK_RANDOM_CODES=1`.

## v0.5.1: Watch the hall of fame

- **Watch runs in the game.** Pick anyone in the world hall of fame and press fire (or tap
  WATCH): the game fetches the recording and plays it. Hold right, or a finger, to speed it up.
  When it ends you're back in the hall. O opens the run's web page.
- A run from a version with other levels or rules can't play in your copy. The game says so, and
  its web page still plays it.
- While watching with touch, the pause menu works, and no longer offers to skip sections.

## v0.5.0: Level 5, the Gallium Run

- **The last level.** You broke the enemy line, and now it has to hold. Carry five canisters
  of gallium to five forward bases and lower one onto each base's pad with the crane. The
  base's shield goes up, and your tank and shield are filled.
- 5 stages of technical flying with fewer enemies: rock gates and a winding canyon, ice
  caves with falling icicles, a lava tunnel full of crushers, a deep well with a laser
  gallery at the bottom, and Fort Karumba, which the enemy has taken. Clear its aircraft out
  before you land the last canister.
- You start with bullets, and so does each new ship, with a full shield. Shoot enemies for a
  laser: half of what they drop is one until you have it. It points straight ahead again.
- Dropped shields, lasers, lives and fuel keep clear of the land and roofs, so you can fetch
  them without crashing. An extra life in a deep cave no longer appears off the screen.
- **Diagonals and wells** (levels 3 and 5): the view starts down or up a slope only when the
  land under your ship does, and in a well it waits until there is no floor below you (or roof
  above you). On a diagonal, push forward and down (or up) to start a dive (or climb): it goes
  on when you let go, up and down move you within it, and pulling back ends it.
- Fixed: the Midge could shoot up into the roof when it landed for a crate in a low tunnel.
- Fixed: with its nose tilted, the Midge's bolts now leave its gun and go where it points, in
  dives and climbs too.
- Fighters no longer get stuck in a hill the scroll carries them into, and spinners go round
  buildings and rock walls instead of through them.
- **Lives carry over** from level to level: spare ones are kept, lost ones aren't topped up. A
  level code starts with 3.
- **Winner screen** with a medal. Gold: the whole game with no level code, 3 or more lives
  left (two players: 6), and no pilot left behind. Gold without losing a single ship
  also gets the Legendary badge. Silver: the whole game with no level code. Bronze: every level finished, with level codes.
- **Online hall of fame** for everyone who makes it to the end. After the winner screen you
  can publish your run with your name, medal, score, time and platform. On the website you can
  add your country, a social name and a link to your video, and share your medal.
- **High scores and the world hall of fame on the start menu.** Both are shown in the game, and
  the high score board opens the hall too. The game goes online only when you open the hall.
  If that fails or takes more than 5 seconds, you get the web address and a QR code instead.
- **Watch any run.** Runs are recorded as they are played (the controls, not video), and play
  back in the browser. The game keeps your highest scoring run of each level, also after
  an update, so a game finished with level codes can join the hall and be watched too.
- Fixed: names typed on the high score board didn't work in the browser version.

## v0.4.0: Level 4, Deep in Enemy Territory

- Back in the heli for 8 stages: the front line, rocket fields, the enemy airfield, the
  solar farm, the mirror works, whirler country, the shipyard and the run home. Far more
  flyers and rockets than before, and no boss.
- **Solar panels are mirrors.** They stand at every angle, alone or in farms of touching
  panels, and your laser bounces from one to the next. Bombs break them.
- **Hiding places.** Guns in bunkers and on shelves have a roof between you and them: only a
  laser shot off the mirrors gets there.
- **The gallium shield.** The gallium from level 3 makes your shield twice as strong, in a
  new colour (emerald for player 1, amber for player 2). When it breaks, the blast clears
  the enemies and shots around you.
- **Laser angle.** Before take-off Commander Rhee offers to angle your laser, up to 35° up
  or down. It lasts for level 4 only, and in level 4 a new ship always has
  the laser and a full shield.
- New music, "Solar Run", with a different lead instrument in each stage.
- Linux packages for Arch and for RPM distributions (Fedora, OpenMandriva, openSUSE), with a
  menu entry and icon. Installed this way, high scores are kept in `~/.local/share/twin-karumba/`.

## v0.3.0: Level 3, the Gallium Mines

### New: level 3
- Land at the Mars outpost at the end of level 2 for a briefing, then fly into the
  gallium mines under Mars in a new small fighter, the KX-M Midge.
- Find and bring back all 6 gallium canisters. Some sit in caches along the way and
  some at the dead ends of the mazes. Land short of 6 and you are sent back into the
  mine to find the rest (the canisters you already hold are kept).
- 10 stages: the mine head with 45° dives down the entrances, two mazes, the ore
  galleries, the security sector with roof lasers, gates and crushers, spider
  caverns, the boulder run and the gallium vault, then the narrow exit shaft and
  the flight back to the outpost, both flown right to left.
- Mazes: the scroll stops and you fly in any direction through the tunnels. Each
  maze starts its own stage, so dying there doesn't send you far back.
- New hazards and enemies: giant cave spiders and webs, rolling boulders (only the
  proton cannon stops them), falling rocks, floating mines, security lasers,
  crushers, mine carts, roof guns and tanks.
- New music for the mines, "Deep Shift", with a clarinet lead for each player.

### The Midge
- A proton cannon: hold back as you fire to shoot 25° up, forward to shoot 35° down,
  or fly level and the bolt bends toward the nearest enemy ahead.
- It's a plane, not a helicopter: holding back slows it down but never flies it
  backwards. The bomb key turns it round (an animated roll that takes under a second).
- No crane: press the crane key next to fuel or gallium and the Midge lands, the
  pilot walks out, picks it up and carries it back. All fuel in level 3 is
  collected this way, and it all comes back if you lose a life.
- Fuel matters: the mines are long, so fetch every fuel stack you pass.
- On the 45° dives the view swings in gently over about 10 seconds, and the Midge
  isn't carried down: you fly it down yourself (forward + down dips the nose 45°).
- Shot boulders crack and crumble.
- Restarting at stage 2 no longer puts you on top of the drone pad.
- More falling rocks in the mines, and a new briefing (all 6 canisters, the heli waits
  at the outpost).
- No falling rocks in the exit shaft, where you can't shoot them.
- Android: on level 3 the BOMB button shows a U-turn arrow, since it turns the Midge round.
- Forward + up or forward + down flies the Midge at a steady 45°, the angle of the
  tunnels, at the scroll's speed (the ship slows to match; the scroll doesn't speed up).
- On the way out the view doesn't start up a climb until your ship does.
- The exit shaft's lasers are gone; boulders of different sizes roll down it at you
  instead. The big ones fill the shaft, so you have to shoot them (bigger ones take
  more bolts). The shaft's fuel stacks sit in flat alcoves.
- The entrance and exit tunnels are rough rock now instead of stair steps, the vault
  is wider where you turn round, and the way up out of it has a wider mouth.
- Fixed an invisible bit of roof next to rock tips that end in a tunnel.

### All levels
- Drones steer round the land instead of flying into it.
- No shield for 45 to 60 seconds? A supply crate with your shield emblem is dropped
  on flat ground ahead for you to pick up (one each in a 2-player game).
- Smarter drops from shot enemies (as often as before): no fuel when you're over 80%
  full or there's fuel to pick up on screen, and no laser if you already have one.
  You get a shield boost instead, if your shield isn't full.

### Levels 1 and 2
- More fuel stacks in the long gaps between fuel tanks.
- Whirlers, blades, cones, panel fighters and fighters steer round hills, cave roofs
  and things on the ground (fuel tanks, tanks, towers...) instead of flying through them.

### Screenshots
![Leaving the Mars outpost](https://nelg.github.io/twin-karumba/images/l3-outpost.png)
![The pilot walks out to fetch fuel](https://nelg.github.io/twin-karumba/images/l3-fetch.png)
![A maze with a giant cave spider](https://nelg.github.io/twin-karumba/images/l3-maze.png)
![The security sector lasers](https://nelg.github.io/twin-karumba/images/l3-lasers.png)
![The boulder run](https://nelg.github.io/twin-karumba/images/l3-boulders.png)
![The narrow exit shaft](https://nelg.github.io/twin-karumba/images/l3-exit-shaft.png)

## v0.2.0: Level 2, Android and the browser
- Level 2: ice, clouds, a city and Mars, in 10 stages, with its own music (Fifth Rotor).
- Android version with touch controls.
- Play in a web browser.
- Level 1 updates: hurry the scroll by holding right, clouds, an escort home.

## v0.1.0: Level 1
- The first level for 1 or 2 players, on Windows, macOS and Linux.
