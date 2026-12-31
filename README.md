# voxel

A small block-building game written from scratch in Rust, with an endless world,
explosions, and a key that rewinds time.

![A small house with a glass roof is built, time rewinds, and a see-through figure builds it again and walks in through the door](docs/houses.webp)

![A tree is felled, a sapling grows in the rain, snow falls on a mountain, and an explosion rewinds until the first tree stands again](docs/weather.webp)

![Torches light a cave full of crystals, the sun sets over a lake, an explosion throws sheep and its crater floods, then it all rewinds](docs/tour.webp)

## Features

- **Time travel.** Hold R and everything you have built or destroyed plays backwards,
  all the way to your first block. Debris flies back into place, explosions are heard in
  reverse and the sun moves backwards. Hold T to go forward again.
- **Your past self.** When you rewind, a see-through figure walks back along the path you took, for
  up to five minutes. Let go, and it does everything again beside you, while you do something else.
- **Time bubbles.** Hold B to rewind only the area you are looking at, while the rest of the
  world stays in the present.
- **Explosions** with flying debris, light and a shockwave that throws you back.
- **An endless world** of plains, forests, lakes and mountains, generated from a seed as you
  explore.
- **Sheep** that wander over the grass. They walk backwards when you rewind, for up to a
  minute, and explosions throw them but don't hurt them.
- **Water** you can swim in and look through. It pours into holes you make next to it.
- **Caves** under the hills, dark except near the entrances. You carry a lantern that lights
  up what is close to you.
- **Torches** to light up caves and houses. They stand on the floor or hang on walls, and
  their light goes around corners but not through walls.
- **Houses** with glass that lets light in and keeps rain out, and doors that open and close with a
  right click. Opening a door is part of the timeline too.
- **Ores** hidden in the stone: coal and iron, gold further down, and crystals that light up
  the deepest caves.
- **Collecting blocks.** You keep the blocks you break and build with what you have. When you
  are out of torches, coal turns into four of them. Glass is made from stone, and a door from two wood. Blocks destroyed by explosions are gone, and
  rewinding takes back what you collected. Press C to build without limits instead.
- **Falling trees.** Cut the trunk and the tree topples over, away from you, and you get its wood.
  When you rewind, it stands up again. Wood you placed yourself stays where it is.
- **Saplings.** Trees you cut often leave one or two. Plant them on grass or earth, and each grows
  into a tree in five minutes, or faster while you hold N. Rewinding shrinks it back into the
  ground.
- **Sounds** of wind, rain, lapping water, footsteps, splashes and sheep, which play backwards when
  time does.
- **As many worlds as you like**, each with its own landscape. Press Esc and choose Worlds.
- **Weather.** Showers pass by, with snow on high ground, and saplings grow faster in them. When you
  rewind, the drops rise back into the clouds.
- **Day and night**, with sunsets, stars and a moon.
- **Walking and flying**, with gravity and collision.
- **Automatic saving** of every change, your place in the timeline, and where you are.

![A house is blown up, then time runs backwards and it reassembles itself](docs/rewind.webp)

There are no image or sound files: every texture and sound is computed in code.

| Day | Sunset | Night |
|---|---|---|
| ![Hills and trees by day](docs/day.jpg) | ![An orange sunset behind trees](docs/sunset.jpg) | ![The moon and stars](docs/night.jpg) |

## Download

For 64-bit Linux from about 2022 or later: get the `.tar.gz` file from the
[latest release](https://github.com/bhaktaravin/voxel/releases/latest), unpack it, and run
`./voxel` in the folder that comes out. You need working Vulkan or OpenGL drivers.

## Building it yourself

You need a recent stable [Rust](https://rustup.rs) toolchain and a graphics card that
[wgpu](https://wgpu.rs) supports.

```sh
cargo run --release
```

The game is developed and tested on Linux. Sound needs PipeWire or PulseAudio and is only
implemented for Linux. Other systems have not been tried.

## Controls

Click the window to capture the mouse. Esc pauses the game and opens a menu with the settings
and this list. Switching to another window does the same.

| Input | Action |
|---|---|
| Mouse | Look around |
| W A S D | Move |
| Space | Jump, or go up while flying or swimming |
| Left Shift | Go down while flying or swimming |
| Left Ctrl | Move faster |
| F | Switch between walking and flying |
| Left click | Break a block |
| Right click | Place the selected block, or open and close a door |
| Mouse wheel | Select the next or previous block |
| 1 – 9, 0, -, =, Backspace | Select stone, dirt, grass, wood, leaves, torches, crystal, coal, iron, gold, saplings, glass or doors |
| C | Switch between collecting blocks and unlimited building |
| E | Set off an explosion where you are looking |
| R (hold) | Rewind time |
| T (hold) | Go forward in time again |
| B (hold) | Open a time bubble: rewind only the area you are looking at |
| N (hold) | Make the day pass faster, along with the weather and saplings |
| Esc | Pause and open the menu, or go back to the game |

If you change something after rewinding, that starts a new timeline and the old future is
gone. Using a time bubble counts as a change too, so R can rewind it.
Saplings wait with becoming trees while there is a future to go to, so they can't erase it.
A bubble can't put back a block you collected and have already used elsewhere.

## Your worlds

The Worlds page of the menu lists all worlds and makes new ones. The game starts in the one you
played last.

Changes are saved as you make them to `~/.local/share/voxel/seed-<seed>.txt`, or under
`$XDG_DATA_HOME` if that is set. It is a plain text file with one change per line. Where
you are, the time of day, the weather, the selected block and the age of saplings are kept next to it in `seed-<seed>-player.txt`.
The menu shows the seed of each world. Worlds can't be deleted in the menu: close the game and
delete both files. To play the landscape of a certain seed, make an empty file with its name.

Only your changes are stored, not the land itself. After changing the terrain, cave
or tree settings, existing buildings may end up buried or floating.

## Settings

Mouse sensitivity, view distance and volume are in the menu (Esc), and are kept in
`settings.txt` next to your worlds. The rest are constants at the top of the source files:

| Setting | Where |
|---|---|
| How far you can reach | `src/main.rs` |
| Walking and flying speed, gravity, jump strength | `src/player.rs` |
| How many sheep there are | `src/sheep.rs` |
| Height of plains, mountains and water | `src/terrain.rs` |
| Size and number of caves | `src/caves.rs` |
| How common each ore is, and how deep | `src/ores.rs` |
| How many trees there are | `src/trees.rs` |
| Size of explosions | `src/explosion.rs` |
| Length of a day | `src/daylight.rs` |

## How it works

| File | What it does |
|---|---|
| `main.rs` | Window, input, and what happens each frame |
| `world.rs`, `chunk.rs` | Stores blocks in chunks of 16 × 256 × 16, and finds the block you point at |
| `terrain.rs`, `caves.rs`, `ores.rs`, `trees.rs` | Decide what the land looks like, from the seed and position alone |
| `loader.rs` | Loads chunks around you, nearest first, a little each frame |
| `door.rs` | How doors look, stand and swing |
| `water.rs` | Decides which holes water pours into |
| `mesh.rs` | Turns chunks into triangles, leaving out faces nobody can see |
| `skylight.rs` | Works out how much daylight reaches under roofs and into caves |
| `blocklight.rs` | Spreads the light of torches and crystals from block to block |
| `renderer.rs`, `*.wgsl` | Drawing, with wgpu |
| `daylight.rs`, `textures.rs`, `hotbar.rs`, `camera.rs` | The sky, block textures, hotbar and view |
| `ui.rs`, `font.rs`, `menu.rs` | Drawing flat shapes and text, and the menu |
| `trouble.rs` | Explains what is wrong when the game can't start or has to stop |
| `settings.rs` | Stores what you choose in the menu |
| `worlds.rs` | Finds, names and makes worlds |
| `player.rs` | Movement and collision |
| `sheep.rs` | What sheep do, and their way back in time |
| `ghost.rs` | Remembers how you moved, and shows your past self |
| `inventory.rs` | Counts the blocks you have |
| `history.rs`, `save.rs` | The timeline of changes, and storing it |
| `session.rs` | Stores where you are, to carry on from there |
| `weather.rs` | Decides when it rains or snows, and where each drop is |
| `garden.rs` | Lets saplings grow |
| `timber.rs` | Decides which part of a tree falls, and how |
| `explosion.rs`, `debris.rs` | Things that go boom |
| `sound.rs`, `noises.rs` | Computes and mixes the sounds, and decides when you hear steps, wind and water |

Time travel works because the world is always the generated land plus an ordered list of
changes. Going back undoes the last change on the list. A piece of debris is positioned by
its age alone and sounds are plain arrays of samples, so both can simply run backwards.

Run the tests with `cargo test`.

## Known limits

- Movement becomes unreliable roughly 16,000 blocks from the start, because positions are
  stored as 32-bit floats.
- Sheep are not saved. They are back where they started the next time you play, or when you
  return from far away.
- Water only flows into holes you make, so opening up a cave next to a lake doesn't flood it.
- Your past self isn't saved either, and only remembers what you did since you started playing.

## Licence

[MIT](LICENSE)
