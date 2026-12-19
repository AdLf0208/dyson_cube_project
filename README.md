# Dyson Cube Project for Horizon — the ray receiver and its shared sphere

One flat Horizon mod package (`.hmod`, mod API `0.2`): the Rust in `src/`, the mod's
own blocks, items, models, textures, lang, recipes, loot and tags in `assets/` and
`data/`. **One file** installs the blocks, the items and the behaviour.

Ported from **Dyson Cube Project 1.0.5** (`InnovativeOnlineIndustries/Dyson-Cube-Project`),
the exact ATM10 jar `dysoncubeproject-1.0.5.jar`, which declares `license = "MIT"`.
This is a clean-room Rust rewrite from the upstream behaviour and the mod's own
data files; see [`FINDINGS.md`](FINDINGS.md) for what was read and
[`notes.md`](notes.md) for the slice boundary, the deviations and the gaps.

## What it does

- **The multiblock.** `dysoncubeproject:ray_receiver_controller` may only be
  placed where its **3×6×3** box is empty (`MultiblockStructure.validateSpace`).
  A blocked box refuses the placement outright — no block, no item spent. A clear
  box forms: the sixteen `dysoncubeproject:multiblock_structure` placeholders are
  written around the controller, a broken placeholder takes the controller with
  it, and a broken controller clears the placeholders.
- **The shared sphere.** The level keeps every sphere and who subscribed to which
  (`DysonSphereProgressSavedData`, here one level attachment saved as
  `data/horizon/attachments.dat` inside the dimension). A controller subscribes
  its placer on placement and uses that player's sphere — their own UUID until
  they subscribe to another. Beams support six sails each, a sphere holds at most
  50,000,000 sails, and one sail makes **20 FE** each tick — all from the mod's
  own `Config`.
- **The receiver.** The level tick generates for every sphere once, so several
  receivers on one sphere share it. While it is day, it is not raining and it can
  see the sky, a receiver pulls up to **50,000,000 FE** a tick from that sphere
  into its **100,000,000 FE** buffer, then offers the same amount to the block
  below. The buffer is the declared `horizon:energy` capability, drainable
  through the machine's bottom face only, as upstream registers it.
- **The EM Rail Ejector.** The second controller: a **3×3×3** multiblock (ten
  placeholders), a **400,000 FE** fill-only buffer, one input slot served through
  the item capability, and a 120-tick bar that costs `ramp-up² × 40` FE a tick
  and, when it finishes, consumes up to `ramp-up` beam or solar-sail components
  and adds their sails and beams to the shared sphere (sail 1, sail package 8,
  beam 1, beam package 4). Right-clicking its shell opens its **menu**: the
  machine's one slot and the player's inventory, so a player can put a component
  in or take it out by hand (the slot refuses anything else), and its two **data
  slots** publish the bar and the buffer (in kFE, since a data slot is 16-bit on
  the wire as vanilla's) for the screen to read. Upstream's custom
  screen look, its readout widgets and its subscribe/unsubscribe buttons are not
  drawn yet; the buttons' messages are the commands below.
- **The advancement tree.** The jar's seven advancements are carried: the root
  (granted by any inventory change) and the six sphere-percentage milestones
  (5, 15, 25, 50, 75 and 100 %). Every 200 ticks each online player's
  subscribed sphere is checked and each reached milestone is fired through the
  mod's own criterion trigger, as upstream's `publishAdvancements` awards them.
- **The readout and the commands.** `/dysoncubeproject status <x> <y> <z>` prints
  what upstream's `DysonProgressGuiAddon` shows (the sphere it reads, progress,
  power gen, power con, beams, sails) plus the buffer or the ejector's bar, and
  upstream's own `/dysoncubeproject set|add beams|panels <sphere> <n>` change a
  sphere by id at permission level 4. An operator form,
  `/dysoncubeproject energy <x> <y> <z> <value>`, fills either controller's FE
  buffer in game (clamped to its capacity) so the buffer's cost can be measured;
  it is the in-game energy source the pin's own content does not provide. The
  pair `/dysoncubeproject subscribe <sphere>` and `/dysoncubeproject unsubscribe`
  is what the GUI's two buttons send, as level-0 commands: a player joins another
  player's sphere, or returns to their own, without an operator.

## What it does not do (yet)

The **client half** (both block-entity renderers, the hologram, the sky
replacement, the ejector's custom screen look and its readout widgets, the
shaders, the sounds) and the beam/sail **data components** are not ported. The
ejector's menu and its slot are ported (right-click the shell); the buttons' own
messages are available as the `subscribe`/`unsubscribe` commands, but the
widgets that send them are not. [`notes.md`](notes.md) lists them all, and why
each is a gap rather than a shortcut.

## Build and check

Builds and tests run hosted, on the author repo's
`test/github-actions-dysoncubeproject` branch: the pipeline compiles the
package against the pinned SDK, runs `cargo fmt --check`, `cargo test`, clippy,
`cargo horizon-mod check`/`fits` and the in-game scenario, then deploys the
built `.hmod`:

```sh
ports/tools/gh-slice.sh prepare  dysoncubeproject
ports/tools/gh-slice.sh dispatch dysoncubeproject   # RUN_ID
ports/tools/gh-slice.sh watch-bg dysoncubeproject <run-id>
ports/tools/gh-slice.sh await    dysoncubeproject <run-id>
ports/tools/gh-slice.sh mirror   dysoncubeproject <run-id>
```

The package is packed by the launcher's `cargo-horizon-mod`, which fetches the
pinned SDK into `.horizon/sdk/` (git-ignored) on first use; the native compile
is the launcher's `horizon-launcher native-build . --trust-native-code`.
`tools/e2e.sh` is the in-game scenario the hosted workflow runs; earlier runs
(and their gaps) are recorded in [`VALIDATION.md`](VALIDATION.md).

## Licence

MIT, © 2025 Innovative Online Industries (the original) and © 2026 the Horizon
port authors. [`LICENSE`](LICENSE) travels inside the `.hmod`;
[`LICENSE-NOTICE.md`](LICENSE-NOTICE.md) records where the licence was read from.
Local-only until the maintainer approves publishing (`ARCHITECTURE.md` §8).
