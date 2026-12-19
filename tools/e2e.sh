#!/usr/bin/env bash
# In-game check for Dyson Cube Project slices 1–2: the ray receiver, its multiblock
# and the shared per-player sphere.
#
# **The game must be a launcher build of this package** (mod API 0.2):
#
#   ports/tools/gh-slice.sh prepare (hosted) dysoncubeproject --port ports/dysoncubeproject
#   eval "$(ports/tools/hosted workflow env (gh-slice.sh) dysoncubeproject)"
#   tools/e2e.sh
#
# There is no `--dev-mod` any more: a native `.hmod` carries its code *and* its
# content, and the launcher compiles it against the pinned build. Every mod command
# is typed with `ctl chat "/cmd"` because `ctl command` runs the console path and
# bypasses the native command hook.
#
# The Overworld (the only level whose tick generates sphere power upstream), high over
# the terrain: a stone platform at y=179 from x=90 to x=116, receiver A at (100,180,0)
# and receiver B at (110,180,0). `time set 1000` and `weather clear` pin the sky.
# The launch is `--offscreen` because the crafting phase opens a menu (a headless
# session has no renderer and `ctl screen` cannot read one).
#
# Default run:
#  C0 the five carried recipes craft in a crafting table, each the way it declares
#     (output id and count, and the ingredients consumed): beam x2, solar_sail,
#     beam_package, solar_sail_package, ray_receiver_controller. The bulk ingredients
#     for the package/controller crafts are given, so each recipe is exercised once;
#  A  control "wrong shape": a stone inside the 3x6x3 box refuses the placement — the
#     block stays air and no placeholder appears;
#  B  the same placement with a clear box forms: the controller and sixteen
#     `multiblock_structure` placeholders;
#  C  the readout: formed, 16/16, the placer's own UUID as the sphere id, an empty
#     sphere (beams 0, sails 0/0), no FE;
#  R  the advancement tree: the root is granted by any inventory change and the six
#     sphere-percentage milestones are fired by the mod's own triggers from the
#     sphere's progress every 200 ticks (5% grants 5 and not 15; 15% then grants 15),
#     read back with the game's /advancement replies (granting a done advancement is
#     refused) and, after a save, from the saved players/advancements/<uuid>.json;
#  D  `/dysoncubeproject set|add beams|panels <sphere> <n>`: the sail ceiling follows
#     the beams (8,333,334 beams -> 50,000,000 sails), add clamps at both ends;
#  E  one receiver: 100 sails make 2,000 FE/t into its buffer, measured over `t=`;
#  F  TWO receivers on one sphere (the same id): the pair's buffers grow at 2,000 FE/t
#     *together* — one shared reservoir, not one per receiver (two independent spheres
#     would give 4,000 FE/t);
#  F2 a stone roof over A: A stops, B alone takes the 2,000 FE/t; removing the roof
#     resumes A — the same shared sphere, gated per receiver by its own sky;
#  G  a second sphere id is independent: setting its panels leaves the receivers' sails
#     where they were;
#  H  control "night": B stops filling at t=18000 and resumes at t=1000;
#  I  the caps: 50,000,000 sails generate 1,000,000,000 FE/t, B's buffer stops at
#     100,000,000 FE and nothing leaves (no FE sink below);
#  J  persistence: `save` + quit + relaunch the same world keeps the sphere (its id,
#     beams and sails) and B's buffer — the level's `data/horizon/attachments.dat`;
#  L  the ejector: its recipe crafts, a blocked 3x3x3 box refuses the placement and a
#     clear one forms 10 placeholders;
#  M  a hopper under the ejector fills its slot, a finished bar grows the shared
#     sphere's beams (and nothing grows before one);
#  P  the operator energy form fills a controller's buffer (clamped to its
#     capacity, refused at an empty position), and one measured bar window proves
#     the ejector's cost is exactly ramp-up^2 * 40 FE a tick (the linear and the
#     no-cost models are refuted by the same equality);
#  J2 the ejector's saved-state readout: at night (bar frozen) its buffer, ramp-up
#     and slot are read, the world is saved, quit and relaunched, the menu is
#     re-opened, and the readout is the same while the data slots (which nothing
#     saves) are rebuilt by the tick as [bar, kFE];
#  N  control: a 100% sphere refuses the shot and keeps the input;
#  Q  a second player (a LAN guest) subscribes to the first player's sphere and
#     leaves it: its placed controllers store the host's id after subscribe and its
#     own id again after unsubscribe (the two GUI buttons' messages as commands);
#  K  a broken placeholder takes the controller with it; a broken controller clears
#     its placeholders.
#
# CONTROL_GAME=<a launcher build without this package> adds an in-run control leg (the
# ids are unknown there). Running the whole scenario with GAME=$CONTROL_GAME must FAIL:
# that run is the control log.
#
# SELFTEST=1 flips E's rate assertion (it must FAIL), proving the scenario can fail.
# SELFTEST=menu-data flips M2's data-slot equality instead (the family's own
# counterfactual; the workflow's selftest_name input selects it).
set -Eeuo pipefail
export LC_ALL=C

CLONE=${CLONE:-$PWD}
PORT=${PORT:-$CLONE}
# The launcher-built game carrying this package. Required.
GAME=${GAME:-}
# A launcher-built game *without* this package, for the in-run control leg (optional).
CONTROL_GAME=${CONTROL_GAME:-}
# The control client ships beside the launcher-built game; override with CTL=.
CTL=${CTL:-$(dirname "${GAME:-/nonexistent}" 2>/dev/null)/horizon-ctl}
RES=${RES:-${HORIZON_RES:-/home/adlf/Desktop/horizon/.local/horizon-client/26.3}}
SOCK=${SOCK:-${E2E_TMP:-/tmp/opencode}/dysoncubeproject-e2e.sock}
SELFTEST=${SELFTEST:-0}
KEEP=${KEEP:-0}
WORLD=DysonCubeProjectE2E
CONTROL_WORLD=DysonCubeProjectNoMod

SPHERE_CMD=dysoncubeproject
CONTROLLER_ITEM=dysoncubeproject:ray_receiver_controller
EJECTOR_ITEM=dysoncubeproject:em_railejector_controller
SHELL=dysoncubeproject:multiblock_structure

[ -n "$GAME" ] || {
    echo "missing GAME: this package needs a launcher-built game (see the header)" >&2
    exit 2
}
[ -x "$GAME" ] || { echo "missing launcher-built horizon-client: $GAME" >&2; exit 1; }
[ -x "$CTL" ] || { echo "missing horizon-ctl: $CTL (set CTL=)" >&2; exit 1; }
[ -d "$RES/assets" ] || { echo "missing prepared resources: $RES" >&2; exit 1; }

# The floor and the two receivers in the Overworld's sky: X,Y,Z is the controller's cell.
FLOOR_Y=179
AX=100
BX=110
Y=180
AZ=0
BZ=0
# The ejector, clear of both receivers' boxes (its own box is 3x3x3).
EX=96
EZ=6
# A cell inside A's 3x6x3 box (x-1..x+1, y..y+5, z-1..z+1) that is not a placeholder.
BLOCKER="$AX $((Y + 3)) $AZ"
# The crafting table, on the same platform.
CRAFT_X=95
CRAFT_Z=-3

# `/tmp/opencode` is the campaign's scratch root; the second machine starts without it.
mkdir -p "${E2E_TMP:-/tmp/opencode}"
SCRATCH=$(mktemp -d "${E2E_TMP:-/tmp/opencode}"/dysoncubeproject-home.XXXXXX)
export HORIZON_HOME=$SCRATCH/game
export HORIZON_LAUNCHER_HOME=$SCRATCH/launcher
export XDG_DATA_HOME=$SCRATCH/data
export XDG_CONFIG_HOME=$SCRATCH/config
export HORIZON_NO_AUDIO=1
mkdir -p "$(dirname "$SOCK")" "$XDG_CONFIG_HOME"
rm -f "$SOCK"
# The harness frames of this run (read-open from the exported artifact, then deleted).
SHOT=${SHOT_DIR:-$SCRATCH/shots}
mkdir -p "$SHOT"

ctl() { "$CTL" --socket "$SOCK" "$@"; }
say() { ctl chat "/$1" >/dev/null; }
fail() {
    echo "FAIL: $*" >&2
    ctl logs --lines 80 >&2 || true
    [ -n "${GSOCK:-}" ] && "$CTL" --socket "$GSOCK" logs --lines 120 >&2 || true
    exit 1
}

cleanup() {
    status=$?
    ctl quit >/dev/null 2>&1 || true
    [ -n "${GSOCK:-}" ] && "$CTL" --socket "$GSOCK" quit >/dev/null 2>&1 || true
    sleep 1
    if [ "$KEEP" = 1 ]; then
        echo "kept scratch: $SCRATCH" >&2
    else
        rm -rf "$SCRATCH" 2>/dev/null || true
    fi
    echo "EXIT:$status"
}
trap cleanup EXIT

launch() { # launch [WORLD] [GAME]
    local world=${1:-$WORLD}
    local game=${2:-$GAME}
    rm -f "$SOCK"
    cd "$SCRATCH"
    "$CTL" --socket "$SOCK" launch --game "$game" --world "$world" --seed 20261105 \
        --creative --offscreen --wait --resources "$RES" >/dev/null
    ctl wait-ready 180 >/dev/null
    ctl wait 40 >/dev/null
}

block_name() { ctl block "$1" "$2" "$3" | jq -r '.name // .block // empty'; }
count_of() { # count_of BLOCK X1 Y1 Z1 X2 Y2 Z2
    ctl blocks "$2" "$3" "$4" "$5" "$6" "$7" | jq -r --arg b "$1" '.counts[$b] // 0'
}

# A stone platform at y=179 in the Overworld's sky, clear air above it.
arena() {
    ctl command "execute in minecraft:overworld run tp @s $((AX + 2)).5 $Y $((AZ + 2)).5" >/dev/null
    local loaded=false
    for _ in $(seq 1 120); do
        ctl wait 5 >/dev/null
        if [ "$(ctl block "$AX" "$FLOOR_Y" "$AZ" | jq -r '.loaded // false')" = true ]; then
            loaded=true
            break
        fi
    done
    [ "$loaded" = true ] || fail "the arena chunk never loaded"
    ctl command "execute in minecraft:overworld run fill 88 $FLOOR_Y -8 118 $FLOOR_Y 8 minecraft:stone" >/dev/null
    ctl wait 6 >/dev/null
    ctl command "execute in minecraft:overworld run fill 88 $Y -8 118 $((Y + 10)) 8 minecraft:air" >/dev/null
    ctl wait 6 >/dev/null
    ctl command "execute in minecraft:overworld run kill @e[type=!player]" >/dev/null
    ctl command "time set 1000" >/dev/null
    ctl command "weather clear 1000000" >/dev/null
    ctl command "execute in minecraft:overworld run tp @s $((AX + 2)).5 $Y $((AZ + 2)).5" >/dev/null
    ctl wait 20
    [ "$(block_name "$AX" "$FLOOR_Y" "$AZ")" = "minecraft:stone" ] || fail "the arena floor is not stone"
    [ "$(block_name "$AX" "$Y" "$AZ")" = "minecraft:air" ] || fail "the arena air above the floor is not air"
}

# --- the crafting table -----------------------------------------------------------------
# The 3x3 grid is slots 100-108 (row by row), the result 200, and the hotbar 0-8.
# A left click picks a whole stack up, a right click drops one item of it into a cell.
hotbar() { # hotbar SLOT ITEM COUNT
    ctl command "item replace entity @s hotbar.$1 with $2 $3" >/dev/null
}
stand_at() { ctl command "execute in minecraft:overworld run tp @s $1.5 $2 $3.5" >/dev/null; ctl wait 3; }

# craft NAME RESULT COUNT H0 H1 H2 H3 H4 H5 H6 H7 H8
# Each Hn is the hotbar slot whose stack feeds that grid cell, or "-" for an empty cell.
craft() {
    local name=$1 result=$2 count=$3
    shift 3
    local grid=(100 101 102 103 104 105 106 107 108)
    local cells=("$@")
    ctl interact "$CRAFT_X" "$Y" "$CRAFT_Z" >/dev/null || fail "the crafting table did not open"
    ctl wait-for screen inventory --timeout 15 >/dev/null \
        || fail "the crafting table did not open a menu (screen=$(ctl state | jq -r '.screen // ""'))"
    local i=0 hs cell
    while [ "$i" -lt 9 ]; do
        hs=${cells[$i]:--}
        cell=${grid[$i]}
        if [ "$hs" != "-" ]; then
            ctl click-slot "$hs" >/dev/null; ctl wait 2
            ctl click-slot "$cell" right >/dev/null; ctl wait 2
            ctl click-slot "$hs" >/dev/null; ctl wait 2
        fi
        i=$((i + 1))
    done
    local result_slot
    result_slot=$(ctl screen | jq -c '[.slots[] | select(.slot == 200)][0] // {}')
    echo "  $name result slot: $result_slot"
    jq -e --arg id "$result" --argjson n "$count" \
        '.item == $id and .count == $n' <<<"$result_slot" >/dev/null \
        || fail "the $name recipe offered $result_slot, expected $count x $result"
    ctl click-slot 200 >/dev/null || fail "cannot take the crafted $name"
    ctl wait 3
    ctl click-slot 8 >/dev/null || fail "cannot store the crafted $name in the hotbar"
    ctl wait 3
    local left
    left=$(ctl screen | jq -c '[.slots[] | select(.slot >= 100 and .slot <= 108 and .item != null)]')
    [ "$left" = "[]" ] || fail "the $name grid still holds $left after the craft"
    echo "  $name: $count x $result, every ingredient consumed"
    ctl close >/dev/null 2>&1 || true
    ctl wait 4
}

craft_phase() {
    echo "== C0: the five carried recipes craft in a crafting table =="
    ctl command "execute in minecraft:overworld run setblock $CRAFT_X $Y $CRAFT_Z minecraft:crafting_table" >/dev/null
    ctl wait 4
    stand_at "$((CRAFT_X + 2))" "$Y" "$CRAFT_Z"
    # beam: NIN / BIB / NIN  (N = iron nugget, I = iron block, B = iron bars) -> 2 beams
    hotbar 0 minecraft:iron_nugget 8
    hotbar 1 minecraft:iron_block 8
    hotbar 2 minecraft:iron_bars 8
    ctl wait 6
    craft "beam" dysoncubeproject:beam 2 0 1 0 2 1 2 0 1 0
    # solar_sail: GCG / GCG / LCL  (G = glass pane, C = copper ingot, L = lapis) -> 1
    hotbar 0 minecraft:glass_pane 8
    hotbar 1 minecraft:copper_ingot 8
    hotbar 2 minecraft:lapis_lazuli 8
    ctl wait 6
    craft "solar_sail" dysoncubeproject:solar_sail 1 0 1 0 0 1 0 2 1 2
    # beam_package: " G " / "GIG" / " G "  (G = beam, I = copper block) -> 1
    hotbar 0 dysoncubeproject:beam 4
    hotbar 1 minecraft:copper_block 4
    ctl wait 6
    craft "beam_package" dysoncubeproject:beam_package 1 - 0 - 0 1 0 - 0 -
    # solar_sail_package: GGG / GIG / GGG  (G = solar sail, I = iron block) -> 1
    hotbar 0 dysoncubeproject:solar_sail 8
    hotbar 1 minecraft:iron_block 4
    ctl wait 6
    craft "solar_sail_package" dysoncubeproject:solar_sail_package 1 0 0 0 0 1 0 0 0 0
    # ray_receiver_controller: SSS / NBN / III  (S = sail, N = smooth stone slab, B = beam)
    hotbar 0 dysoncubeproject:solar_sail 3
    hotbar 1 minecraft:smooth_stone_slab 3
    hotbar 2 dysoncubeproject:beam 2
    hotbar 3 minecraft:iron_block 3
    ctl wait 6
    craft "ray_receiver_controller" dysoncubeproject:ray_receiver_controller 1 0 0 0 1 2 1 3 3 3
}

# --- the receiver --------------------------------------------------------------------
give_controller() { # give_controller: one controller item in the held hotbar slot
    ctl command "item replace entity @s hotbar.8 with $CONTROLLER_ITEM 1" >/dev/null
    ctl wait 4
}

give_item() { # give_item ITEM: one in the held hotbar slot
    ctl command "item replace entity @s hotbar.8 with $1 1" >/dev/null
    ctl wait 4
}

place_item() { # place_item ITEM X Z: place the held item at X,Z on the arena's Y
    ctl select "$1" >/dev/null || fail "the hotbar holds no $1"
    ctl wait 2
    ctl place "$2" "$Y" "$3" >/dev/null 2>&1 || true
    ctl wait 8
}

place_controller() { # place_controller X Z: place the held controller
    ctl select "$CONTROLLER_ITEM" >/dev/null || fail "the hotbar holds no controller item"
    ctl wait 2
    ctl place "$1" "$Y" "$2" >/dev/null 2>&1 || true
    ctl wait 8
}

# status X Y Z: this controller's status line, after a fresh reply arrives (the `t=`
# field makes each reply unique).
status() { # status X Y Z
    local out line before
    before=$(ctl messages 20 | jq -r '.chat[]' | grep -E "(Ray Receiver|EM Rail Ejector) at $1,$2,$3:|No controller" | head -1)
    say "$SPHERE_CMD status $1 $2 $3"
    for _ in $(seq 1 25); do
        ctl wait 4 >/dev/null
        out=$(ctl messages 20)
        line=$(jq -r '.chat[]' <<<"$out" | grep -E "(Ray Receiver|EM Rail Ejector) at $1,$2,$3:|No controller" | head -1)
        if [ -n "$line" ] && [ "$line" != "$before" ]; then
            echo "$line"
            return
        fi
    done
    echo "NO-STATUS $(jq -c '{chat,action_bar}' <<<"$out")"
}

# change FORM: send one of upstream's `set|add beams|panels <sphere> <n>` forms.
change() { # change FORM SPHERE VALUE
    say "$SPHERE_CMD $1 $2 $3"
    ctl wait 4 >/dev/null
}

buffer_of() { sed -nE 's/.* buffer ([0-9]+)\/[0-9]+ FE.*/\1/p' <<<"$1"; }
gen_of() { sed -nE 's/.* gen ([0-9]+) FE\/t.*/\1/p' <<<"$1"; }
con_of() { sed -nE 's/.* con ([0-9]+) FE\/t.*/\1/p' <<<"$1"; }
beams_of() { sed -nE 's/.* beams ([0-9]+), sails.*/\1/p' <<<"$1"; }
sails_of() { sed -nE 's/.* sails ([0-9]+)\/[0-9]+.*/\1/p' <<<"$1"; }
sail_max_of() { sed -nE 's/.* sails [0-9]+\/([0-9]+).*/\1/p' <<<"$1"; }
progress_of() { sed -nE 's/.* progress ([0-9]+)%.*/\1/p' <<<"$1"; }
sphere_of() { sed -nE "s/.* sphere '([^']*)'.*/\1/p" <<<"$1"; }
structure_of() { sed -nE 's/.* structure ([0-9]+)\/16.*/\1/p' <<<"$1"; }
down_of() { sed -nE 's/.* down ([0-9]+), t=.*/\1/p' <<<"$1"; }
tick_of() { sed -nE 's/.* t=([0-9]+).*/\1/p' <<<"$1"; }
input_of() { sed -nE 's/.* input ([^,]+), bar.*/\1/p' <<<"$1"; }
input_count() {
    local input
    input=$(input_of "$1")
    if [ "$input" = empty ]; then echo 0; else sed -E 's/.* x([0-9]+)/\1/' <<<"$input"; fi
}
bar_of() { sed -nE 's/.* bar ([0-9]+)\/[0-9]+.*/\1/p' <<<"$1"; }
rampup_of() { sed -nE 's/.* rampup ([0-9]+), power.*/\1/p' <<<"$1"; }
power_of() { sed -nE 's/.* power ([0-9]+)\/[0-9]+ FE.*/\1/p' <<<"$1"; }
data_of() { sed -nE 's/.* data (\[[0-9-]+, [0-9-]+\]).*/\1/p' <<<"$1"; }

expect_status() { # expect_status X Y Z SUBSTRING
    local line
    line=$(status "$1" "$2" "$3")
    # The progress line goes to stderr: the caller captures stdout, and a second
    # copy of the fields would make every `*_of` helper answer twice.
    echo "  status($1,$2,$3): $line" >&2
    case "$line" in
        *"$4"*) ;;
        *) fail "expected /dysoncubeproject status at $1,$2,$3 to say '$4', got '$line'" ;;
    esac
    echo "$line"
}

# The in-run control: a launcher-built game **without** this package. Neither the
# controller item nor the block ids may exist there, so the formation assertions cannot
# be met by a game that merely holds the blocks from another source.
control_leg() {
    echo "== control: a launcher-built game without this package =="
    launch "$CONTROL_WORLD" "$CONTROL_GAME"
    arena
    ctl command "item replace entity @s hotbar.8 with $CONTROLLER_ITEM 1" >/dev/null 2>&1 || true
    ctl wait 6 >/dev/null
    ctl inventory | jq -e --arg i "$CONTROLLER_ITEM" \
        '[.hotbar[], .main[] | select(.item == $i)] | length == 0' >/dev/null \
        || fail "the control game has the controller item, so it is not a game without this package"
    ctl command "execute in minecraft:overworld run setblock $AX $Y $AZ $CONTROLLER_ITEM" >/dev/null 2>&1 || true
    ctl wait 4 >/dev/null
    local name multiline
    name=$(block_name "$AX" "$Y" "$AZ")
    multiline=$(block_name "$AX" "$((Y + 2))" "$AZ")
    [ "$name" = "minecraft:air" ] || fail "the control game holds $name, so the block id was known"
    [ "$multiline" = "minecraft:air" ] || fail "the control game holds $multiline"
    echo "  without this package: no controller item, and the block id stayed $name"
    ctl quit >/dev/null 2>&1 || true
    sleep 2
}

echo "== launch (Overworld sky arena, launcher-built game with this package) =="
if [ -n "$CONTROL_GAME" ]; then control_leg; fi
launch
arena
craft_phase

echo "== A: control - a block in the box makes the placement refuse =="
ctl command "execute in minecraft:overworld run setblock $BLOCKER minecraft:stone" >/dev/null
ctl wait 4 >/dev/null
stand_at "$((AX + 2))" "$Y" "$((AZ + 2))"
place_controller "$AX" "$AZ"
[ "$(block_name "$AX" "$Y" "$AZ")" = "minecraft:air" ] \
    || fail "a controller was placed into a blocked box: $(block_name "$AX" "$Y" "$AZ")"
[ "$(count_of $SHELL $((AX - 1)) "$Y" $((AZ - 1)) $((AX + 1)) $((Y + 5)) $((AZ + 1)))" = 0 ] \
    || fail "placeholders appeared around a controller that was never placed"
echo "  with a stone at $BLOCKER: the controller stayed air and no placeholder appeared"
ctl command "execute in minecraft:overworld run setblock $BLOCKER minecraft:air" >/dev/null
ctl wait 4 >/dev/null

echo "== B: the clear box forms the multiblock =="
# The controller placed here is the one crafted in phase C0: the recipe's own product
# is what forms the multiblock.
place_controller "$AX" "$AZ"
[ "$(block_name "$AX" "$Y" "$AZ")" = "$CONTROLLER_ITEM" ] \
    || fail "the crafted controller was not placed: $(block_name "$AX" "$Y" "$AZ")"
placeholders=$(count_of $SHELL $((AX - 1)) "$Y" $((AZ - 1)) $((AX + 1)) $((Y + 5)) $((AZ + 1)))
[ "$placeholders" = 16 ] || fail "expected 16 placeholders, found $placeholders"
echo "  the crafted controller at $AX $Y $AZ formed $placeholders $SHELL placeholders"

echo "== C: the readout of a fresh receiver names its owner's sphere =="
line=$(expect_status "$AX" "$Y" "$AZ" "formed, box 3x6x3, structure 16/16")
SPHERE=$(sphere_of "$line")
echo "  the sphere id is '$SPHERE'"
printf '%s' "$SPHERE" | grep -Eq '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$' \
    || fail "the sphere id '$SPHERE' is not a UUID, so it is not the placer's"
[ "$(beams_of "$line")" = 0 ] || fail "a fresh sphere has beams: $line"
[ "$(sails_of "$line")" = 0 ] || fail "a fresh sphere has sails: $line"
[ "$(sail_max_of "$line")" = 0 ] || fail "a sphere with no beams supports sails: $line"
[ "$(buffer_of "$line")" = 0 ] || fail "a fresh receiver holds FE: $line"
[ "$(down_of "$line")" = 0 ] || fail "a fresh receiver pushed FE: $line"

echo "== R: the sphere-percentage advancements =="
# The jar's tree: a root the game grants on any inventory change, and six milestones
# whose criteria the mod fires from the sphere's progress every 200 ticks
# (`DysonCubeProject.publishAdvancements`). The game's own `/advancement` command is
# the readback: granting something already done answers "Couldn't grant advancement",
# and each command also loads the tree (the save below needs it loaded).
ADV_FILE="$SCRATCH/saves/$WORLD/players/advancements/$SPHERE.json"
MILESTONE=dysoncubeproject:main/em_railejector_controller
adv_reply() { # adv_reply ARGS... -> the command's grant/revoke feedback line
    local before out line
    # `ctl messages` is newest first (the reply's own "order" field says so).
    before=$(ctl messages 20 | jq -r '.chat[]' | head -1)
    ctl command "advancement $*" >/dev/null
    for _ in $(seq 1 25); do
        ctl wait 2 >/dev/null
        out=$(ctl messages 20)
        line=$(jq -r '.chat[]' <<<"$out" \
            | grep -E "Couldn't grant advancement|Granted the advancement|Couldn't revoke advancement|Revoked the advancement" \
            | head -1)
        if [ -n "$line" ] && [ "$line" != "$before" ]; then echo "$line"; return; fi
    done
    echo "NO-REPLY"
}
adv_expect_done() { # adv_expect_done ID WHY: granting a done advancement is refused
    local reply
    reply=$(adv_reply "grant @s only $1")
    case "$reply" in
        *"Couldn't grant advancement"*) echo "  $1 is done ($2)" ;;
        *) fail "$2: $1 is not done: $reply" ;;
    esac
}
adv_expect_open() { # adv_expect_open ID WHY: grant proves it open, then revoke restores
    local reply
    reply=$(adv_reply "grant @s only $1")
    case "$reply" in
        "Granted the advancement"*) echo "  $1 was open ($2)" ;;
        *) fail "$2: $1 was already done: $reply" ;;
    esac
    adv_reply "revoke @s only $1" >/dev/null
}
adv_file_note() { # adv_file_note: what the saved player file holds (recorded, not asserted)
    ctl save >/dev/null
    ctl wait 10 >/dev/null
    if [ -f "$ADV_FILE" ]; then
        echo "  saved player file has: $(jq -c 'keys' "$ADV_FILE" 2>/dev/null | head -c 300)"
    else
        echo "  saved player file: nothing at $ADV_FILE after a save"
        find "$SCRATCH/saves/$WORLD" -path '*players*' -type f 2>/dev/null | head -5 | sed 's/^/    /'
    fi
}
adv_expect_done dysoncubeproject:main/root "the game fired inventory_changed at join"
adv_expect_open "$MILESTONE/25" "an empty sphere has no 25% milestone (the grant/revoke read path)"
adv_expect_open "$MILESTONE/5" "an empty sphere has no 5% milestone"
adv_expect_open "$MILESTONE/15" "an empty sphere has no 15% milestone"
# 3,000,000 sails of 50,000,000 is 6%: past 5%, and the next publish tick grants it.
change "set beams" "$SPHERE" 500000
change "set panels" "$SPHERE" 3000000
ctl wait 260
adv_expect_done "$MILESTONE/5" "6% crossed 5% and a publish tick ran"
adv_expect_open "$MILESTONE/15" "6% does not grant the 15% milestone"
adv_file_note
# 9,000,000 sails is 18%: the next milestone.
change "set beams" "$SPHERE" 1500000
change "set panels" "$SPHERE" 9000000
ctl wait 260
adv_expect_done "$MILESTONE/15" "18% crossed 15%"
adv_expect_open "$MILESTONE/25" "18% does not grant the 25% milestone"

echo "== D: upstream's set beams / set panels, with their ceilings (at night, so nothing fills) =="
ctl command "time set 18000" >/dev/null
ctl wait 20
change "set beams" "$SPHERE" 8333334
line=$(expect_status "$AX" "$Y" "$AZ" "beams 8333334")
[ "$(sail_max_of "$line")" = 50000000 ] || fail "8,333,334 beams must support 50,000,000 sails: $line"
change "set panels" "$SPHERE" 100
line=$(expect_status "$AX" "$Y" "$AZ" "sails 100/50000000")
change "add panels" "$SPHERE" 100000000
line=$(expect_status "$AX" "$Y" "$AZ" "sails 50000000/50000000")
echo "  beams 8,333,334 -> 50,000,000 sails, and 100,000,000 added sails clamp to the ceiling"
change "add beams" "$SPHERE" -8333333
line=$(expect_status "$AX" "$Y" "$AZ" "beams 1")
change "set panels" "$SPHERE" 100000000
line=$(expect_status "$AX" "$Y" "$AZ" "sails 6/6")
echo "  one beam supports six sails, as BEAM_TO_SOLAR_PANEL_RATIO says"
[ "$(progress_of "$line")" = 0 ] || fail "6 of 50,000,000 sails is not 0%: $line"

echo "== E: 100 sails make 2,000 FE/t at one receiver =="
# The advancement phase above left a large sphere and a full buffer; with no FE sink
# below the receiver the buffer only fills, so empty the sphere and the buffer first.
change "set beams" "$SPHERE" 0
change "set panels" "$SPHERE" 0
say "$SPHERE_CMD energy $AX $Y $AZ 0"
ctl wait 10
ctl command "time set 1000" >/dev/null
ctl wait 20
change "set beams" "$SPHERE" 17
change "set panels" "$SPHERE" 100
line=$(expect_status "$AX" "$Y" "$AZ" "sails 100/102")
[ "$(gen_of "$line")" = 2000 ] || fail "100 sails must generate 2,000 FE/t: $line"
start_buffer=$(buffer_of "$line")
start_tick=$(tick_of "$line")
ctl wait 100
line=$(status "$AX" "$Y" "$AZ")
echo "  $line"
end_buffer=$(buffer_of "$line")
end_tick=$(tick_of "$line")
elapsed=$((end_tick - start_tick))
rate=$(awk -v a="$start_buffer" -v b="$end_buffer" -v d="$elapsed" 'BEGIN { printf "%.1f", (b - a) / d }')
echo "  $elapsed ticks: $start_buffer -> $end_buffer FE, $rate FE/t (upstream 2,000)"
if [ "$SELFTEST" = 1 ]; then
    echo "  SELFTEST: expecting a wildly wrong rate (selftest, must fail)"
    rate=1.0
fi
awk -v rate="$rate" 'BEGIN { exit !(rate > 1990 && rate < 2010) }' \
    || fail "the receiver filled at $rate FE/t, not 100 sails * 20: $line"

echo "== F: a second receiver joins the same sphere (one shared reservoir) =="
stand_at "$((BX + 2))" "$Y" "$((BZ + 2))"
give_controller
place_controller "$BX" "$BZ"
[ "$(block_name "$BX" "$Y" "$BZ")" = "$CONTROLLER_ITEM" ] \
    || fail "the second controller was not placed: $(block_name "$BX" "$Y" "$BZ")"
b_placeholders=$(count_of $SHELL $((BX - 1)) "$Y" $((BZ - 1)) $((BX + 1)) $((Y + 5)) $((BZ + 1)))
[ "$b_placeholders" = 16 ] || fail "the second multiblock has $b_placeholders placeholders"
line=$(expect_status "$BX" "$Y" "$BZ" "sails 100/102")
b_sphere=$(sphere_of "$line")
[ "$b_sphere" = "$SPHERE" ] \
    || fail "the second receiver subscribed to '$b_sphere', not the placer's '$SPHERE'"
echo "  the second receiver reads the same sphere '$SPHERE' (sails 100/102)"

# The pair's two buffers together must grow at one sphere's rate: 2,000 FE/t. Two
# independent per-receiver spheres would give 4,000 FE/t. Order-independent, because
# whichever receiver ticks first takes the tick's reservoir.
pair() { # pair -> "a b ta tb"
    # Each buffer's delta must be divided by its OWN receiver's tick delta: the two
    # status reads are several ticks apart, and mixing A's ticks with B's buffer
    # read 1973 FE/t for a true 2,000 (run 49767127166).
    local a b
    a=$(status "$AX" "$Y" "$AZ")
    b=$(status "$BX" "$Y" "$BZ")
    echo "$(buffer_of "$a") $(buffer_of "$b") $(tick_of "$a") $(tick_of "$b")"
}
read -r a1 b1 t1 _ <<<"$(pair)"
ctl wait 100
read -r a2 b2 t2 _ <<<"$(pair)"
elapsed=$((t2 - t1))
sum_rate=$(awk -v a1="$a1" -v b1="$b1" -v a2="$a2" -v b2="$b2" -v d="$elapsed" \
    'BEGIN { printf "%.1f", ((a2 + b2) - (a1 + b1)) / d }')
echo "  $elapsed ticks: A $a1 -> $a2, B $b1 -> $b2, together $sum_rate FE/t (one sphere: 2,000)"
awk -v rate="$sum_rate" 'BEGIN { exit !(rate > 1990 && rate < 2010) }' \
    || fail "the two receivers filled at $sum_rate FE/t together, not one sphere's 2,000: A $a1->$a2, B $b1->$b2"

echo "== F2: control - the roof over A moves the shared power to B =="
ctl command "execute in minecraft:overworld run setblock $AX $((Y + 5)) $AZ minecraft:stone" >/dev/null
ctl wait 20
read -r a1 b1 t1 tb1 <<<"$(pair)"
ctl wait 200
read -r a2 b2 t2 tb2 <<<"$(pair)"
echo "  under A's roof over $((t2 - t1)) ticks: A $a1 -> $a2, B $b1 -> $b2"
[ "$a2" = "$a1" ] || fail "A harvested under a stone roof: A $a1 -> $a2"
[ "$b2" -gt "$b1" ] || fail "B did not take the shared power while A was roofed: B $b1 -> $b2"
b_rate=$(awk -v a="$b1" -v b="$b2" -v d="$((tb2 - tb1))" 'BEGIN { printf "%.1f", (b - a) / d }')
echo "  B alone: $b_rate FE/t"
awk -v rate="$b_rate" 'BEGIN { exit !(rate > 1990 && rate < 2010) }' \
    || fail "B alone filled at $b_rate FE/t, not 2,000"
ctl command "execute in minecraft:overworld run setblock $AX $((Y + 5)) $AZ minecraft:air" >/dev/null
ctl wait 20
read -r a3 b3 t3 _ <<<"$(pair)"
ctl wait 40
read -r a4 b4 t4 _ <<<"$(pair)"
echo "  roof removed over 40 ticks: A $a3 -> $a4, B $b3 -> $b4"
[ "$a4" -gt "$a3" ] || fail "A did not resume without the roof: A $a3 -> $a4"

echo "== G: a second sphere id is independent of the receivers' =="
OTHER="keepalive-$(printf '%s' "$SPHERE" | cut -c1-8)"
change "set beams" "$OTHER" 10
change "set panels" "$OTHER" 60
line=$(expect_status "$BX" "$Y" "$BZ" "sails 100/102")
[ "$(sphere_of "$line")" = "$SPHERE" ] || fail "the second receiver changed spheres: $line"
[ "$(beams_of "$line")" = 17 ] || fail "the other sphere's beams reached the receivers: $line"
echo "  sphere '$OTHER' holds 10 beams / 60 sails; the receivers still read 17 beams / 100 sails"

echo "== H: control - night stops the harvest, day starts it again =="
# The pair is the unit: one sphere's reservoir, so the sum of the two buffers is what
# night stops and day resumes (the tick's power goes to whichever receiver takes it).
ctl command "time set 18000" >/dev/null
ctl wait 20
read -r a1 b1 t1 _ <<<"$(pair)"
ctl wait 60
read -r a2 b2 t2 _ <<<"$(pair)"
echo "  night over $((t2 - t1)) ticks: A $a1 -> $a2, B $b1 -> $b2"
[ "$((a2 + b2))" = "$((a1 + b1))" ] || fail "the pair harvested at night: A $a1 -> $a2, B $b1 -> $b2"
ctl command "time set 1000" >/dev/null
ctl wait 20
read -r a3 b3 t3 _ <<<"$(pair)"
ctl wait 60
read -r a4 b4 t4 _ <<<"$(pair)"
day_rate=$(awk -v a="$((a3 + b3))" -v b="$((a4 + b4))" -v d="$((t4 - t3))" 'BEGIN { printf "%.1f", (b - a) / d }')
echo "  day again over $((t4 - t3)) ticks: A $a3 -> $a4, B $b3 -> $b4, together $day_rate FE/t"
[ "$((a4 + b4))" -gt "$((a3 + b3))" ] || fail "the pair did not resume by day: A $a3 -> $a4, B $b3 -> $b4"
awk -v rate="$day_rate" 'BEGIN { exit !(rate > 1990 && rate < 2010) }' \
    || fail "the pair resumed at $day_rate FE/t, not 2,000"

echo "== I: the caps - 1,000,000,000 FE/t into a 100,000,000 FE buffer =="
change "set beams" "$SPHERE" 8333334
change "set panels" "$SPHERE" 50000000
line=$(expect_status "$BX" "$Y" "$BZ" "gen 1000000000 FE/t")
ctl wait 20
line=$(status "$BX" "$Y" "$BZ")
echo "  $line"
[ "$(buffer_of "$line")" = 100000000 ] || fail "the buffer did not stop at its 100,000,000 FE capacity: $line"
[ "$(down_of "$line")" = 0 ] || fail "FE left the receiver with no sink below: $line"
echo "  the buffer is full at 100,000,000 FE and nothing left the machine (no FE sink below it)"

echo "== J: the sphere survives a save, a quit and a relaunch =="
line=$(status "$BX" "$Y" "$BZ")
before_sails=$(sails_of "$line")
before_beams=$(beams_of "$line")
before_buffer=$(buffer_of "$line")
echo "  before: sphere '$SPHERE', beams $before_beams, sails $before_sails, buffer $before_buffer"
ctl save >/dev/null
ctl wait 20 >/dev/null
ctl quit >/dev/null 2>&1 || true
sleep 3
STORE="$SCRATCH/saves/$WORLD/dimensions/minecraft/overworld/data/horizon/attachments.dat"
[ -s "$STORE" ] || fail "the level kept no attachments file at $STORE"
gunzip -c "$STORE" 2>/dev/null | grep -a -q "dysoncubeproject" \
    || fail "the attachments file does not mention this mod: $(gunzip -c "$STORE" 2>/dev/null | head -c 200 | tr -d '\0')"
gunzip -c "$STORE" 2>/dev/null | grep -a -q "$SPHERE" \
    || fail "the attachments file does not hold the sphere '$SPHERE'"
echo "  $STORE exists and holds sphere '$SPHERE'"
# Recorded at the run that first reached this: the mid-run save writes no owner
# advancement file, the quit does. So after a clean quit the file must exist and
# carry what the in-memory readback already proved.
[ -f "$ADV_FILE" ] || fail "the quit wrote no advancement file at $ADV_FILE"
for adv in dysoncubeproject:main/root "$MILESTONE/5"; do
    jq -e --arg id "$adv" '.[$id].done == true' "$ADV_FILE" >/dev/null \
        || fail "the saved advancement file lost $adv"
done
echo "  the advancement file survived the quit: root and the 5% milestone are done"
launch
line=$(expect_status "$BX" "$Y" "$BZ" "sails $before_sails/")
[ "$(sphere_of "$line")" = "$SPHERE" ] || fail "the relaunched receiver reads a different sphere: $line"
[ "$(beams_of "$line")" = "$before_beams" ] || fail "the beams changed across the relaunch: $line"
after_buffer=$(buffer_of "$line")
echo "  after: sphere '$(sphere_of "$line")', beams $(beams_of "$line"), sails $(sails_of "$line"), buffer $after_buffer"
[ "$after_buffer" -ge "$before_buffer" ] || fail "the buffer regressed across the relaunch: $before_buffer -> $after_buffer"

echo "== L: the ejector's recipe crafts, and its 3x3x3 multiblock forms (10 placeholders) =="
ctl command "time set 1000" >/dev/null
ctl wait 10 >/dev/null
# A small sphere with room to grow: the ejector's own shots are measured on it.
change "set beams" "$SPHERE" 1
change "set panels" "$SPHERE" 0
stand_at "$((CRAFT_X + 2))" "$Y" "$CRAFT_Z"
hotbar 0 minecraft:diamond 3
hotbar 1 minecraft:redstone 6
hotbar 2 dysoncubeproject:beam 3
hotbar 3 minecraft:copper_block 2
hotbar 4 minecraft:smooth_stone_slab 3
ctl wait 6
# D R B / R C B / S S S
craft "em_railejector_controller" "$EJECTOR_ITEM" 1 0 1 2 1 3 2 4 4 4
stand_at "$((EX + 2))" "$Y" "$((EZ + 2))"
ctl command "execute in minecraft:overworld run setblock $EX $((Y + 1)) $EZ minecraft:stone" >/dev/null
ctl wait 4
place_item "$EJECTOR_ITEM" "$EX" "$EZ"
[ "$(block_name "$EX" "$Y" "$EZ")" = "minecraft:air" ] \
    || fail "an ejector was placed into a blocked box: $(block_name "$EX" "$Y" "$EZ")"
[ "$(count_of $SHELL $((EX - 1)) "$Y" $((EZ - 1)) $((EX + 1)) $((Y + 2)) $((EZ + 1)))" = 0 ] \
    || fail "placeholders appeared around an ejector that was never placed"
echo "  with a stone at $EX $((Y + 1)) $EZ: the ejector stayed air and no placeholder appeared"
ctl command "execute in minecraft:overworld run setblock $EX $((Y + 1)) $EZ minecraft:air" >/dev/null
ctl wait 4
place_item "$EJECTOR_ITEM" "$EX" "$EZ"
[ "$(block_name "$EX" "$Y" "$EZ")" = "$EJECTOR_ITEM" ] \
    || fail "the crafted ejector was not placed: $(block_name "$EX" "$Y" "$EZ")"
ejector_placeholders=$(count_of $SHELL $((EX - 1)) "$Y" $((EZ - 1)) $((EX + 1)) $((Y + 2)) $((EZ + 1)))
[ "$ejector_placeholders" = 10 ] || fail "expected 10 ejector placeholders, found $ejector_placeholders"
echo "  the crafted ejector at $EX $Y $EZ formed $ejector_placeholders $SHELL placeholders"
line=$(expect_status "$EX" "$Y" "$EZ" "formed, box 3x3x3, structure 10/10")
[ "$(input_of "$line")" = empty ] || fail "a fresh ejector has an input: $line"
[ "$(power_of "$line")" = 0 ] || fail "a fresh ejector holds FE: $line"

echo "== M: a hopper feeds the ejector, and a finished bar grows the sphere =="
before_beams=$(beams_of "$(status "$AX" "$Y" "$AZ")")
# A hopper beside the controller pushes into it (a hopper cannot face up; setblock
# over one shell cell does not run the placeholder's teardown).
ctl command "execute in minecraft:overworld run setblock $((EX + 1)) $Y $EZ minecraft:hopper[facing=west]" >/dev/null
ctl command "execute in minecraft:overworld run item replace block $((EX + 1)) $Y $EZ container.0 with dysoncubeproject:beam 3" >/dev/null
ctl wait 30
line=$(status "$EX" "$Y" "$EZ")
echo "  ejector fed by the hopper: $line"
[ "$(input_count "$line")" -gt 0 ] || fail "the hopper did not fill the ejector's slot: $line"
[ "$(bar_of "$line")" -gt 0 ] || fail "the bar did not start with an input and a clear sky: $line"
[ "$(beams_of "$(status "$AX" "$Y" "$AZ")")" = "$before_beams" ] \
    || fail "the sphere grew before a bar could finish"
ctl wait 320
line=$(status "$EX" "$Y" "$EZ")
after_beams=$(beams_of "$(status "$AX" "$Y" "$AZ")")
echo "  after one bar: $line; sphere beams $before_beams -> $after_beams"
[ "$after_beams" -gt "$before_beams" ] \
    || fail "the ejector did not grow the sphere: beams $before_beams -> $after_beams"

echo "== M2: the ejector's menu - its slot is the bar's input, and an empty hand puts nothing in =="
# The controller sits inside its shell, so the click lands on a shell cell; the
# shell forwards the use to its controller's menu (this port's placeholders are
# full cubes, where upstream's split shape leaves most side cells empty).
ctl command "execute in minecraft:overworld run item replace block $((EX + 1)) $Y $EZ container.0 with minecraft:air" >/dev/null
ctl command "execute in minecraft:overworld run item replace block $EX $Y $EZ container.0 with minecraft:air" >/dev/null
change "set beams" "$SPHERE" 1
change "set panels" "$SPHERE" 0
say "$SPHERE_CMD energy $EX $Y $EZ 400000"
ctl command "time set 1000" >/dev/null
ctl command "item replace entity @s hotbar.8 with minecraft:air" >/dev/null
ctl select 9 >/dev/null
ctl wait 50
stand_at "$((EX + 2))" "$Y" "$((EZ + 2))"
ctl interact "$EX" "$((Y + 1))" "$EZ" >/dev/null \
    || fail "the ejector's shell did not answer the right-click"
ctl wait-for screen container --timeout 15 >/dev/null \
    || fail "the ejector menu did not open (screen=$(ctl state | jq -r '.screen // ""'))"
menu=$(ctl screen)
jq -e '[.slots[] | select(.slot == 300)][0].item == null' <<<"$menu" >/dev/null \
    || fail "a fresh ejector menu's slot is not empty: $(jq -c '[.slots[] | select(.slot == 300)]' <<<"$menu")"
echo "  the ejector menu opened on the shell click; its slot is empty"
# One beam from the hotbar into the machine's slot: the menu's own slot 300.
ctl command "item replace entity @s hotbar.8 with dysoncubeproject:beam 1" >/dev/null
ctl wait 4
ctl click-slot 8 >/dev/null || fail "cannot pick the beam up from the hotbar"
ctl wait 2
ctl click-slot 300 >/dev/null || fail "cannot put the beam into the ejector slot"
ctl wait 2
slot=$(ctl screen | jq -c '[.slots[] | select(.slot == 300)][0]')
echo "  after the click the menu slot holds: $slot"
jq -e '.item == "dysoncubeproject:beam" and .count == 1' <<<"$slot" >/dev/null \
    || fail "the clicked beam is not in the ejector slot: $slot"
# The menu's data slots, read on the server while the menu is open: the client's
# own copy has no ctl read at this pin (no data field in `ctl screen`/`ctl menu`/
# `ctl ui`), so this is the server side of the same menu data.
line=$(status "$EX" "$Y" "$EZ")
bar=$(bar_of "$line"); power=$(power_of "$line"); data=$(data_of "$line")
kfe=$((power / 1000))
echo "  the menu data slots: $data (bar $bar, power $power FE -> [bar, kFE] = [$bar, $kfe])"
if [ "$SELFTEST" = menu-data ]; then
    echo "  SELFTEST: expecting the data slots to disagree (selftest: must fail)"
    [ "$data" != "[$bar, $kfe]" ] \
        || fail "the data slots still agree with the bar: $data (selftest: must fail)"
else
    [ -n "$data" ] || fail "the status line carries no data slots: $line"
    [ "$data" = "[$bar, $kfe]" ] \
        || fail "the menu data slots are '$data', not [bar, power/1000] = [$bar, $kfe]"
fi
ctl wait 20
line=$(status "$EX" "$Y" "$EZ")
bar2=$(bar_of "$line"); power2=$(power_of "$line"); data2=$(data_of "$line")
[ "$data2" = "[$bar2, $((power2 / 1000))]" ] \
    || fail "the data slots left the bar: $data2 vs bar $bar2, power $power2"
[ "$bar2" != "$bar" ] || fail "the bar did not move between the two data reads: $bar"
[ "$data2" != "$data" ] || fail "the data slots did not move with the bar: $data2"
echo "  the data slots moved with the bar: $data -> $data2"
ctl close >/dev/null 2>&1 || true
ctl wait 5
line=$(status "$EX" "$Y" "$EZ")
echo "  $line"
[ "$(input_of "$line")" = "dysoncubeproject:beam x1" ] \
    || fail "the menu slot is not the ejector's input: $line"
[ "$(bar_of "$line")" -gt 0 ] || fail "the bar did not start with an input and a clear sky: $line"
# Take the stack back out: the slot empties and so does the input.
ctl interact "$EX" "$((Y + 1))" "$EZ" >/dev/null
ctl wait-for screen container --timeout 15 >/dev/null || fail "the ejector menu did not reopen"
ctl click-slot 300 >/dev/null || fail "cannot take the beam out of the ejector slot"
ctl wait 2
carried=$(ctl screen | jq -c '.carried')
echo "  carried after the take: $carried"
jq -e '.item == "dysoncubeproject:beam"' <<<"$carried" >/dev/null \
    || fail "the take-back click carried nothing: $carried"
ctl click-slot 8 >/dev/null || fail "cannot put the beam back into the hotbar"
ctl wait 2
ctl screenshot "$SHOT/menu.png" >/dev/null 2>&1 || true
ctl close >/dev/null 2>&1 || true
ctl wait 5
line=$(status "$EX" "$Y" "$EZ")
[ "$(input_of "$line")" = empty ] || fail "taking the menu stack out left the input: $line"
# The empty-hand control: the same click with nothing in hand puts nothing in.
ctl command "item replace entity @s hotbar.8 with minecraft:air" >/dev/null
ctl select 9 >/dev/null
ctl wait 4
ctl interact "$EX" "$((Y + 1))" "$EZ" >/dev/null
ctl wait-for screen container --timeout 15 >/dev/null || fail "the ejector menu did not open for the empty hand"
ctl click-slot 300 >/dev/null || fail "cannot click the empty slot"
ctl wait 2
jq -e '[.slots[] | select(.slot == 300)][0].item == null' <<<"$(ctl screen)" >/dev/null \
    || fail "an empty hand put something into the ejector slot"
ctl close >/dev/null 2>&1 || true
ctl wait 5
line=$(status "$EX" "$Y" "$EZ")
[ "$(input_of "$line")" = empty ] || fail "the empty-hand control left an input: $line"
echo "  the beam went in by the click (the bar started), came back out, and an empty hand put nothing in"

echo "== P: the operator energy form fills the buffer, and the ramp-up cost is measured =="
# The buffer readbacks are exact only while the machine cannot consume: night stops
# the ejector (no sun), so each set is read back unchanged.
ctl command "time set 18000" >/dev/null
ctl wait 20
change "set beams" "$SPHERE" 1
change "set panels" "$SPHERE" 0
say "$SPHERE_CMD energy $EX $Y $EZ 100000"
ctl wait 6
line=$(status "$EX" "$Y" "$EZ")
[ "$(power_of "$line")" = 100000 ] || fail "the energy form did not store 100,000 FE: $line"
say "$SPHERE_CMD energy $EX $Y $EZ 999999999"
ctl wait 6
line=$(status "$EX" "$Y" "$EZ")
[ "$(power_of "$line")" = 400000 ] || fail "the energy form did not clamp to 400,000 FE: $line"
clamped=$(ctl messages 10 | jq -r '.chat[]' | grep -F "clamped from 999999999" | tail -1)
[ -n "$clamped" ] || fail "the clamp was not reported in the command's reply"
say "$SPHERE_CMD energy $EX $Y $EZ -7"
ctl wait 6
line=$(status "$EX" "$Y" "$EZ")
[ "$(power_of "$line")" = 0 ] || fail "a negative energy must clamp to 0: $line"
echo "  energy: 100000 stored, 999999999 -> 400000 ($clamped), -7 -> 0"
say "$SPHERE_CMD energy 1 2 3 100"
ctl wait 6
refused=$(ctl messages 10 | jq -r '.chat[]' | grep -F "No controller at 1, 2, 3." | tail -1)
[ -n "$refused" ] || fail "an empty position must be refused: $refused"
echo "  an empty position answers: $refused"
# The receiver takes the same form, at its own capacity (its sails are 0 now, so
# nothing harvests over the readback and 5,000 FE reads back exactly).
say "$SPHERE_CMD energy $AX $Y $AZ 5000"
ctl wait 6
line=$(status "$AX" "$Y" "$AZ")
[ "$(buffer_of "$line")" = 5000 ] || fail "the receiver's buffer did not take 5,000 FE exactly: $line"

# The measured cost: a day window in which every tick progressed (bar delta == tick
# delta) at one ramp-up. The exact drop is rampup^2 * 40 * dt: it refutes both the
# linear (rampup * 40) and the no-cost models.
ctl command "time set 1000" >/dev/null
ctl wait 20
ctl command "execute in minecraft:overworld run item replace block $((EX + 1)) $Y $EZ container.0 with dysoncubeproject:beam 64" >/dev/null
say "$SPHERE_CMD energy $EX $Y $EZ 400000"
ctl wait 10
line=""
for _ in $(seq 1 8); do
    line=$(status "$EX" "$Y" "$EZ")
    [ "$(rampup_of "$line")" -ge 2 ] && [ "$(input_count "$line")" -gt 0 ] && break
    ctl wait 120
done
[ "$(rampup_of "$line")" -ge 2 ] \
    || fail "the ejector never reached ramp-up 2 with an input and power: $line"
measured=0
for _ in $(seq 1 10); do
    l1=$(status "$EX" "$Y" "$EZ")
    ctl wait 20
    l2=$(status "$EX" "$Y" "$EZ")
    r1=$(rampup_of "$l1"); r2=$(rampup_of "$l2")
    b1=$(bar_of "$l1"); b2=$(bar_of "$l2")
    p1=$(power_of "$l1"); p2=$(power_of "$l2")
    t1=$(tick_of "$l1"); t2=$(tick_of "$l2")
    dt=$((t2 - t1))
    [ "$r1" = "$r2" ] || continue
    [ "$r1" -ge 2 ] || continue
    [ "$dt" -gt 5 ] || continue
    [ "$((b2 - b1))" = "$dt" ] || continue
    [ "$b2" -lt 120 ] || continue
    expected=$((dt * r1 * r1 * 40))
    drop=$((p1 - p2))
    echo "  ramp-up $r1 over $dt ticks (bar $b1 -> $b2): power $p1 -> $p2, drop $drop, expected $expected = dt * rampup^2 * 40"
    [ "$drop" = "$expected" ] \
        || fail "the ramp-up cost is not rampup^2 * 40: $drop FE over $dt ticks at ramp-up $r1, expected $expected"
    [ "$drop" != "$((dt * r1 * 40))" ] \
        || fail "the cost is linear in ramp-up ($drop = dt * rampup * 40), not squared"
    [ "$drop" != 0 ] || fail "the bar consumed no energy"
    measured=1
    break
done
[ "$measured" = 1 ] || fail "no clean window (same ramp-up, every tick progressing, bar below 120)"
# The frame of the formed ejector, read-open later from the exported artifact.
ctl look-at "$EX" "$Y" "$EZ" >/dev/null 2>&1 || true
ctl wait 3
ctl screenshot "$SHOT/energy.png" >/dev/null 2>&1 || true
[ -s "$SHOT/energy.png" ] && echo "  screenshot: $SHOT/energy.png" || echo "  screenshot: none written"

echo "== J2: the ejector's saved-state readout survives a save, a quit and a relaunch =="
# Night freezes the bar (no sun), so nothing consumes the buffer and the counters
# read back exactly across the reload.
ctl command "time set 18000" >/dev/null
ctl wait 20
# The hopper beside the controller still holds what phase P gave it; empty it so
# the ejector's slot is not fed while the saved state is read.
ctl command "execute in minecraft:overworld run item replace block $((EX + 1)) $Y $EZ container.0 with minecraft:air" >/dev/null
ctl wait 20
ctl command "execute in minecraft:overworld run item replace block $EX $Y $EZ container.0 with dysoncubeproject:beam 8" >/dev/null
say "$SPHERE_CMD energy $EX $Y $EZ 400000"
ctl wait 30
line=$(status "$EX" "$Y" "$EZ")
before_bar=$(bar_of "$line"); before_rampup=$(rampup_of "$line")
before_power=$(power_of "$line"); before_data=$(data_of "$line"); before_input=$(input_of "$line")
echo "  before: bar $before_bar, rampup $before_rampup, power $before_power FE, data $before_data, input $before_input"
[ "$before_power" = 400000 ] || fail "the energy form did not store 400,000 FE before the reload: $line"
[ "$before_rampup" -ge 1 ] || fail "the ejector has no ramp-up to carry across the reload: $line"
[ "$before_data" = "[$before_bar, $((before_power / 1000))]" ] \
    || fail "the pre-reload data slots are '$before_data', not [bar, power/1000] = [$before_bar, $((before_power / 1000))]"
ctl save >/dev/null
ctl wait 20
ctl quit >/dev/null 2>&1 || true
sleep 3
launch
# Re-open the menu after the reload. The data slots are not part of the saved NBT:
# the tick rebuilds them from the saved counters, which is what this readout shows.
stand_at "$((EX + 2))" "$Y" "$((EZ + 2))"
ctl interact "$EX" "$((Y + 1))" "$EZ" >/dev/null \
    || fail "the ejector's shell did not answer the right-click after the relaunch"
ctl wait-for screen container --timeout 15 >/dev/null \
    || fail "the ejector menu did not reopen after the relaunch (screen=$(ctl state | jq -r '.screen // ""'))"
line=$(status "$EX" "$Y" "$EZ")
after_bar=$(bar_of "$line"); after_rampup=$(rampup_of "$line")
after_power=$(power_of "$line"); after_data=$(data_of "$line"); after_input=$(input_of "$line")
echo "  after: bar $after_bar, rampup $after_rampup, power $after_power FE, data $after_data, input $after_input"
# The differential: a fresh ejector reads power 0 and ramp-up 0 (phase L), so the
# reloaded one reading 400,000 FE and the same ramp-up is the saved state.
[ "$after_power" = "$before_power" ] \
    || fail "the ejector's buffer did not survive the relaunch: $before_power -> $after_power FE"
[ "$after_rampup" = "$before_rampup" ] \
    || fail "the ejector's ramp-up did not survive the relaunch: $before_rampup -> $after_rampup"
[ "$after_input" = "$before_input" ] \
    || fail "the ejector's input slot did not survive the relaunch: $before_input -> $after_input"
[ -n "$after_data" ] || fail "the status line carries no data slots after the relaunch: $line"
[ "$after_data" = "[$after_bar, $((after_power / 1000))]" ] \
    || fail "the rebuilt data slots are '$after_data', not [bar, power/1000] = [$after_bar, $((after_power / 1000))]"
echo "  the saved state read back after the relaunch, and the data slots were rebuilt: $after_data"
ctl close >/dev/null 2>&1 || true
ctl wait 5

echo "== N: control - a full sphere refuses the shot and keeps the input =="
# 100% is beams at the cap and every sail they support: the panels alone clamp.
change "set beams" "$SPHERE" 8333334
change "set panels" "$SPHERE" 50000000
ctl wait 10
# Feed again while it cannot run, so there is something to hold.
ctl command "execute in minecraft:overworld run item replace block $((EX + 1)) $Y $EZ container.0 with dysoncubeproject:beam 2" >/dev/null
ctl wait 30
line=$(status "$EX" "$Y" "$EZ")
held=$(input_count "$line")
[ "$held" -gt 0 ] || fail "the hopper fed nothing to hold at a full sphere: $line"
# Nothing else may enter the slot while it is held: empty the hopper.
ctl command "execute in minecraft:overworld run item replace block $((EX + 1)) $Y $EZ container.0 with minecraft:air" >/dev/null
ctl wait 200
line=$(status "$EX" "$Y" "$EZ")
echo "  at 100% sphere: input $held -> $(input_count "$line"), bar $(bar_of "$line")"
[ "$(input_count "$line")" = "$held" ] \
    || fail "a full sphere consumed the ejector's input: $held -> $(input_count "$line")"
[ "$(bar_of "$line")" = 0 ] || fail "the bar ran against a full sphere: $line"

echo "== Q: a second player subscribes to the first player's sphere, then leaves it =="
# The two GUI buttons are messages, not commands: subscribe maps the player to a
# sphere, unsubscribe ("-") removes the map entry and returns them to their UUID.
# A LAN guest is the second player; the guest joins at permission level 0, so this
# also proves the pair is a level-0 command while the operator forms stay level 4.
LAN_PORT=$(ctl lan open 0 | jq -r '.port')
[ "$LAN_PORT" != "null" ] && [ -n "$LAN_PORT" ] || fail "the host did not open its world to LAN"
echo "  LAN port $LAN_PORT (guest commands off: the guest joins at level 0)"
GSOCK=${GSOCK:-$SCRATCH/guest.sock}
gctl() { "$CTL" --socket "$GSOCK" "$@"; }
greply() { # greply SUBSTRING: the guest's last chat line containing it
    local found=""
    for _ in $(seq 1 30); do
        found=$(gctl messages 20 2>/dev/null | jq -r '.chat[]?' 2>/dev/null | grep -F "$1" | tail -1 || true)
        [ -n "$found" ] && { echo "$found"; return; }
        sleep 1
    done
}
rm -f "$GSOCK"
GUEST_LAUNCH=$(
    cd "$SCRATCH" || exit 1
    HORIZON_HOME=$SCRATCH/guest-game HORIZON_LAUNCHER_HOME=$SCRATCH/guest-launcher \
        XDG_DATA_HOME=$SCRATCH/guest-data XDG_CONFIG_HOME=$SCRATCH/guest-config \
        HORIZON_NO_AUDIO=1 "$CTL" --socket "$GSOCK" launch \
        --game "$GAME" --headless --resources "$RES" --no-pause 2>&1
) || {
    echo "the guest launch failed: $GUEST_LAUNCH" >&2
    # The ctl writes the game's log beside its socket (guest.sock -> guest.log).
    [ -f "${GSOCK%.sock}.log" ] && tail -20 "${GSOCK%.sock}.log" >&2
    fail "the guest game did not start"
}
gctl connect "127.0.0.1:$LAN_PORT" Guest >/dev/null || fail "the guest could not connect to 127.0.0.1:$LAN_PORT"
gctl wait-for loaded --timeout 300 >/dev/null || fail "the LAN guest never joined"
ctl command "gamemode creative Guest" >/dev/null
ctl wait 5 >/dev/null
echo "  the guest joined"

# The guest stands beside each spot and places a controller; the op host reads the
# stored sphere id, which is what the player's subscription decided at placement.
GX1=90; GX2=96; GX3=102; GZ=-6
gplace() { # gplace X -> the sphere id stored in the placed controller
    ctl command "tp Guest $(($1 + 2)).5 $Y $((GZ + 2)).5" >/dev/null
    ctl wait 20 >/dev/null
    ctl command "item replace entity Guest hotbar.8 with $CONTROLLER_ITEM 1" >/dev/null
    ctl wait 10 >/dev/null
    placed=""
    for attempt in 1 2 3; do
        placed=$(gctl place "$1" "$Y" "$GZ" --item "$CONTROLLER_ITEM" 2>&1 || true)
        ctl wait 10 >/dev/null
        now=$(block_name "$1" "$Y" "$GZ")
        guest_now=$(gctl block "$1" "$Y" "$GZ" 2>/dev/null | jq -r '.name // .block // empty' 2>/dev/null || true)
        held=$(gctl inventory 2>/dev/null | jq -c '[.hotbar[] | select(.item != null)]' 2>/dev/null || true)
        srv_held=$(ctl command "data get entity Guest SelectedItem" | jq -r '.chat[]?' 2>/dev/null | tail -1 || true)
        srv_pos=$(ctl command "data get entity Guest Pos" | jq -r '.chat[]?' 2>/dev/null | tail -1 || true)
        echo "  attempt $attempt at $1 $Y $GZ: host '$now' ($(ctl block "$1" "$Y" "$GZ" | jq -c '{name:.name,block:.block,loaded:.loaded}' 2>/dev/null)), guest '$guest_now' at $(gctl status 2>/dev/null | jq -c '.player.pos' 2>/dev/null), held $held" >&2
        echo "    server sees: held ${srv_held:-?} pos ${srv_pos:-?}" >&2
        echo "    reply: $(tr -d '\n' <<<"$placed" | head -c 240)" >&2
        [ "$now" = "$CONTROLLER_ITEM" ] && break
        echo "    nearby controllers: $(ctl blocks $(($1 - 3)) "$Y" $((GZ - 3)) $(($1 + 3)) $((Y + 6)) $((GZ + 3)) | jq -c '.counts' 2>/dev/null || true)" >&2
        ctl wait 10 >/dev/null
    done
    ctl wait 10 >/dev/null
    [ "$(block_name "$1" "$Y" "$GZ")" = "$CONTROLLER_ITEM" ] \
        || fail "the guest's controller was not placed at $1 $Y $GZ: $(block_name "$1" "$Y" "$GZ") ($placed)"
    ctl command "data get block $1 $Y $GZ dysonSphereId" | jq -r '.chat[]?' \
        | grep -oE '[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}' | tail -1
}

G_OWN1=$(gplace "$GX1")
echo "  the guest's own sphere: $G_OWN1"
[ -n "$G_OWN1" ] || fail "the guest's first controller stored no sphere id"
[ "$G_OWN1" != "$SPHERE" ] || fail "the guest's own sphere is the host's: $G_OWN1"

gctl chat "/$SPHERE_CMD subscribe $SPHERE" >/dev/null
SUB_REPLY=$(greply "Subscribed to sphere '$SPHERE'.")
echo "  subscribe reply: ${SUB_REPLY:-<none>}"
[ -n "$SUB_REPLY" ] || fail "the guest's subscribe was not answered"
G_SUB=$(gplace "$GX2")
echo "  after subscribe the guest's controller reads: $G_SUB"
[ "$G_SUB" = "$SPHERE" ] || fail "after subscribe the guest reads '$G_SUB', not the host's '$SPHERE'"

gctl chat "/$SPHERE_CMD unsubscribe" >/dev/null
UNSUB_REPLY=$(greply "Unsubscribed; your own sphere is '$G_OWN1'.")
echo "  unsubscribe reply: ${UNSUB_REPLY:-<none>}"
[ -n "$UNSUB_REPLY" ] || fail "the guest's unsubscribe was not answered"
G_OWN2=$(gplace "$GX3")
echo "  after unsubscribe the guest's controller reads: $G_OWN2"
[ "$G_OWN2" = "$G_OWN1" ] \
    || fail "after unsubscribe the guest reads '$G_OWN2', not its own '$G_OWN1' again"

gctl quit >/dev/null 2>&1 || true
ctl lan close >/dev/null 2>&1 || true
ctl wait 10 >/dev/null

echo "== K: a broken placeholder takes the controller with it =="
stand_at "$((BX + 2))" "$Y" "$((BZ + 2))"
# The placeholder above the controller is reachable from outside the shell; breaking it
# must take the controller (MultiblockStructureBlock.onRemove).
ctl look-at "$BX" "$((Y + 1))" "$BZ" >/dev/null
ctl break "$BX" "$((Y + 1))" "$BZ" >/dev/null 2>&1 || true
ctl wait 6 >/dev/null
[ "$(block_name "$BX" "$Y" "$BZ")" = "minecraft:air" ] \
    || fail "breaking a placeholder left the controller: $(block_name "$BX" "$Y" "$BZ")"
left=$(count_of $SHELL $((BX - 1)) "$Y" $((BZ - 1)) $((BX + 1)) $((Y + 5)) $((BZ + 1)))
echo "  after breaking a placeholder: the controller is gone, $left placeholders left"

echo "== K2: a broken controller clears its placeholders =="
stand_at "$((AX + 2))" "$Y" "$((AZ + 2))"
ctl command "execute in minecraft:overworld run setblock $((AX + 1)) $Y $AZ minecraft:air" >/dev/null
ctl wait 4 >/dev/null
ctl look-at "$AX" "$Y" "$AZ" >/dev/null
ctl break "$AX" "$Y" "$AZ" >/dev/null 2>&1 || true
ctl wait 6 >/dev/null
[ "$(block_name "$AX" "$Y" "$AZ")" = "minecraft:air" ] || fail "the controller did not break"
after_placeholders=$(count_of $SHELL $((AX - 1)) "$Y" $((AZ - 1)) $((AX + 1)) $((Y + 5)) $((AZ + 1)))
[ "$after_placeholders" = 0 ] || fail "the broken controller left $after_placeholders placeholders"
echo "  after breaking the controller: 0 placeholders left"

echo "PASS: the five carried recipes crafted in a table (output and consumption), the 3x6x3 box refused a blocked placement and formed when clear (16 placeholders), a receiver subscribed to its placer's UUID and set|add beams|panels clamped by sphere id, 100 sails filled at 2,000 FE/t, two receivers shared one reservoir at 2,000 FE/t together and the roof over one moved that power to the other, a second sphere stayed independent, night stopped the harvest and day resumed it, 50,000,000 sails generated 1,000,000,000 FE/t into a 100,000,000 FE buffer that held and pushed nothing, the level's attachments.dat kept the sphere across a relaunch, a broken placeholder took the controller with it, and a broken controller cleared its placeholders, and the ejector's recipe crafted, its 3x3x3 multiblock formed (10 placeholders), a hopper fed its slot and a finished bar grew the shared sphere's beams, its menu opened from a shell click and its slot carried the beam the click put in (the bar started, the take-back emptied it, an empty hand put nothing in), its saved-state readout survived a save, a quit and a relaunch (its buffer, ramp-up and slot read back, and its menu data was rebuilt as [bar, kFE] after the menu reopened), a full sphere refused the shot, and the operator energy form filled both buffers (clamped) while the ejector's measured bar cost exactly ramp-up^2 * 40 FE a tick, and a second player subscribed to the first player's sphere (its placed controller stored the host's id, then its own id again after unsubscribe), and the advancement tree's root was done while the 5% and 15% milestones were fired from the sphere's progress only once it crossed them (the game's own grant refusals and the saved player file are the readback)"
