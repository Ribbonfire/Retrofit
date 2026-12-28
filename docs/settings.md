# Settings

Retrofit reads `retrofit.ini` from `DLLModules\Retrofit` once, when the game starts. Every key is optional and keys
ignore case. Anything after `;` or `#` is a comment. Notepad's UTF-8 and "Unicode" encodings both work.

An update keeps the file you have, so keys added since then are not in it and run at their defaults. To change one, add
its line yourself, for example `lift_aim=off`.

A switch takes `1` or `0`, and also `on`/`off`, `yes`/`no` or `true`/`false`. A line Retrofit cannot read is named in
`retrofit.log` and the key keeps the value it had before that line. An `editor_draw_distance` out of range is
clamped.

| Key | Default | Values |
| --- | --- | --- |
| [`enabled`](#enabled) | `1` | `1`, `0` |
| [`optimization`](#optimization-outfit-and-maps) | `1` | `1`, `0` |
| [`outfit`](#optimization-outfit-and-maps) | `1` | `1`, `0` |
| [`maps`](#optimization-outfit-and-maps) | `1` | `1`, `0` |
| [`mode`](#mode) | `full` | `full`, `safe`, `verify` |
| [`body`](#body) | `on` | `on`, `check`, `off` |
| [`split`](#split) | `on` | `on`, `check`, `off` |
| [`manifolds`](#manifolds) | `on` | `on`, `check`, `off` |
| [`tree_pairs`](#tree_pairs) | `on` | `on`, `check`, `off` |
| [`trigger_contacts`](#trigger_contacts) | `on` | `on`, `check`, `off` |
| [`trigger_pairs`](#trigger_pairs) | `on` | `on`, `check`, `off` |
| [`body_index`](#body_index) | `on` | `on`, `check`, `off` |
| [`impulse_queue`](#impulse_queue) | `on` | `on`, `check`, `off` |
| [`trigger_walk`](#trigger_walk) | `on` | `on`, `check`, `off` |
| [`trigger_once`](#trigger_once) | `on` | `on`, `check`, `off` |
| [`part_cull`](#part_cull) | `on` | `on`, `check`, `off` |
| [`buoyancy`](#buoyancy) | `on` | `on`, `check`, `off` |
| [`tree_insert`](#tree_insert) | `on` | `on`, `check`, `off` |
| [`sensor_keep`](#sensor_keep) | `on` | `on`, `check`, `off` |
| [`lift_aim`](#lift_aim) | `on` | `on`, `check`, `off` |
| [`lift_place`](#lift_place) | `on` | `on`, `check`, `off` |
| [`ignored_touch`](#ignored_touch) | `on` | `on`, `check`, `off` |
| [`cell_search`](#cell_search) | `on` | `on`, `check`, `off` |
| [`thruster_ray`](#thruster_ray) | `on` | `on`, `check`, `off` |
| [`texture_mark`](#texture_mark) | `on` | `on`, `check`, `off` |
| [`light_place`](#light_place) | `on` | `on`, `check`, `off` |
| [`weld_aim`](#weld_aim) | `on` | `on`, `check`, `off` |
| [`row_solve`](#row_solve) | `on` | `on`, `check`, `off` |
| [`hold`](#hold) | `on` | `on`, `measure`, `off` |
| [`lua_jit`](#lua_jit) | `1` | `1`, `0` |
| [`physics_level`](#physics_level) | `auto` | `auto`, `keep` |
| [`community_skins`](#community_skins) | `1` | `1`, `0` |
| [`seen_skins`](#seen_skins) | `1` | `1`, `0` |
| [`gender_toggle`](#gender_toggle) | `1` | `1`, `0` |
| [`backpack_none`](#backpack_none) | `1` | `1`, `0` |
| [`big_maps`](#big_maps) | `1` | `1`, `0` |
| [`editor_draw_distance`](#editor_draw_distance) | `4000` | `1000` to `16384` |
| [`editor_play`](#editor_play) | `1` | `1`, `0` |
| [`tile_builder`](#tile_builder) | `1` | `1`, `0` |
| [`tile_play`](#tile_play) | `1` | `1`, `0` |
| [`performance_readout`](#performance_readout) | `off` | `off`, `simple`, `detailed` |
| [`auto_update`](#auto_update) | `1` | `1`, `0` |
| [`update_source`](#update_source) | `workshop` | `workshop`, `http` |

## Retrofit and its parts

### `enabled`

`0` turns Retrofit off. The DLL still loads and writes its log.

### `optimization`, `outfit` and `maps`

Retrofit has three parts, and each of these keys switches one of them as a whole. `0` leaves the part out, whatever
its own keys say. `1` leaves each of its features to its own key. All three are read at start, and the cards of the
[MODS panel](mods-panel.md) write them.

`optimization` is the speed-ups and the physics level: `physics_level`, `mode`, `body`, `split`, `manifolds`,
`tree_pairs`, `trigger_contacts`, `trigger_pairs`, `body_index`, `impulse_queue`, `trigger_walk`, `trigger_once`,
`part_cull`, `buoyancy`, `tree_insert`, `sensor_keep`, `lift_aim`, `lift_place`, `ignored_touch`, `cell_search`,
`thruster_ray`, `texture_mark`, `light_place`, `weld_aim`, `row_solve`, `hold` and `lua_jit`. With `0` the Keep
Advanced and Physics speed-up rows go too.

`outfit` is the character menu: `community_skins`, `seen_skins`, `gender_toggle` and `backpack_none`. With `0` the
Community Skins row goes too, and every character wears vanilla items.

`maps` is big maps and the editors: `big_maps`, `editor_draw_distance`, `editor_play`, `tile_builder` and
`tile_play`. With `0` the World Builder no longer opens a world past 64 cells a side, and a world past 32 x 32 loads
whole when played.

## Optimization

How each of these works is in [the physics changes](physics.md). The `check` and `measure` values are for
diagnostics: the game's own code keeps answering, and Retrofit only compares or counts in `retrofit.log`.

### `mode`

With `full`, Retrofit's solver answers from the Jacobian form and the game skips building its matrix. This is the
fastest. `safe` has Retrofit's solver answer on the game's own matrix, which is slower. `verify` lets the game's
solver answer and compares Retrofit's with it. It is slow.

### `body`

The body-space solve, used only with `mode=full`. With `on`, a solver call of 144 rows or more is solved in body
space. Smaller calls, and any call the body path cannot take, go to the dense path. `check` lets the dense path answer
and compares the body path's answer with it. `off` always uses the dense path.

### `split`

Solving the independent parts of a call one by one, used only with `mode=full`. `on` solves each part on its own.
`check` solves the call whole and compares the parts' answer with it. `off` always solves the whole call.

### `manifolds`

Filing the step's contact manifolds in two passes. `on` uses it. `check` leaves the game's filing standing and
compares Retrofit's with it. `off` installs nothing.

### `tree_pairs`

The tree-pair traversal. `on` tests each pair of boxes when it is pushed. `check` leaves the game's traversal
answering and compares Retrofit's with it. `off` installs nothing.

### `trigger_contacts`

The contact points between a body and water or another trigger area. `on` skips the game's material lookup for those
points. `check` lets the lookup run and counts the points where it changed more than friction and restitution. `off`
installs nothing. The log's counts trail by fewer than 4096 points per physics thread.

### `trigger_pairs`

The narrowphase test of a creation's part against the water. `on` skips the test while the part's own manifold still
holds a point after the step's refresh. `check` runs the test on every call and counts the calls Retrofit would have
skipped where the game's call left no point. `off` installs nothing. The log's counts trail by fewer than 4096 calls
per physics thread.

### `body_index`

Finding a body by its id. `on` answers from a map of the world's bodies, and the game's scan still runs for an id the
map does not hold. `check` lets the scan answer every lookup and counts the lookups where the map would have given
another entry. `off` installs nothing. The log's counts trail by fewer than 4096 lookups per thread.

### `impulse_queue`

How the impulses queued during a tick, such as the water's push on every part, get to the next one. `on` passes the
whole queue on. `check` lets the game copy it and counts the ticks where the impulses differ from Retrofit's. `off`
installs nothing.

### `trigger_walk`

The walk over a creation's parts against the water. `on` leaves out the parts whose manifold still holds a point, which
`trigger_pairs` would skip a moment later. `check` lets the game walk every part and counts the walks where the rest of
the parts, or their order, differ from Retrofit's. `off` installs nothing. Needs `trigger_pairs=on`.

### `trigger_once`

A creation of 64 parts or more against the water. The game computes this contact twice a tick, once in the physics step
and once for the water's own list, and uses only the second. `on` skips the first, and can also skip the second while a
part of the creation is well under water. `check` lets the game compute both. It counts how often the game reads the
first one's points, and the creations that should have touched the water but did not. `off` installs nothing.

### `part_cull`

The test of each part of a creation against the views of the camera and the shadow maps. `on` tests four parts at once.
`check` lets the game test them one by one and counts the lists that differ from Retrofit's in content or order. `off`
installs nothing.

### `buoyancy`

The water's push on every part of the creations in it. `on` computes it in Retrofit's own loop with the game's
arithmetic and queues the same impulses. `check` lets the game compute it and counts the pushes that differ in any bit.
`off` installs nothing. A creation whose push cannot be computed this way is left to the game.

### `tree_insert`

Adding or removing a block, after which the game rebuilds the creation's collision shape. `on` finds each part's place
in the shape's tree without waiting for memory on every level. `check` also runs the game's search and counts the places
that differ. `off` installs nothing.

### `sensor_keep`

What each sensor sees, worked out every tick. With `on`, a sensor repeats its last result while the creations near it
are the same and none of them has moved or changed. Sensors near a character or terrain are left to the game. `check`
lets the game work out all of them and counts the results that differ. `off` installs nothing.

### `lift_aim`

The lift pointed at a big creation, or carrying one. Every frame its script checks whether each part can be lifted. With
`on` it gets one part of each kind to check. `check` gives it all of them and counts the times the short list would have
led to another answer. `off` installs nothing. If a mod has changed how the lift's script goes through the parts, the
script gets the full list.

### `lift_place`

A big creation placed on the lift, or changed while it stands there, which can freeze the picture for seconds. For each
of its bodies the game searches all parts for one that is on the lift. `on` tries the part found last time first and
speeds up the search. `check` lets the game search every time and counts the answers that differ. `off` installs
nothing.

### `ignored_touch`

A big creation carried by the lift close to where it was picked up. Every frame the game tests what it would touch, and
computes the contacts with its old body only to ignore them. `on` skips objects that are going to be ignored. `check`
computes them and counts the answers this would have changed. `off` installs nothing.

### `cell_search`

A big creation placed on the lift. The game adds every part to a list for the square of ground below it, after searching
that list for a duplicate. `on` compares four entries at once. `check` runs both searches and counts the differences.
`off` installs nothing.

### `thruster_ray`

The ray every creative thruster casts along its flame each tick to place the dust effect, even when it is not firing.
`on` skips it for a thruster with no flame and no dust. `check` casts every ray and counts the skipped ones after which
the effect did show. `off` installs nothing.

### `texture_mark`

The marks that tell the game which meshes and textures are in use and at what detail, written for every part in sight in
every view. `on` marks a model once per view, and again only for a part that shows it larger. `check` lets the game mark
every part and compares. `off` installs nothing.

### `light_place`

The position of every lamp's light, computed each frame. `on` skips a lamp if neither it nor its body has moved since
the last frame. `check` lets the game compute every lamp and compares. `off` installs nothing.

### `weld_aim`

The weld tool pointed at a big creation. Every frame the game checks whether each part can be welded. With `on`, one
part of each kind in a body is checked and stands for the rest. `check` has all of them checked and counts the bodies
where the answer differs. `off` installs nothing.

### `row_solve`

The solver that goes over joints and contacts row by row. The Simple physics levels use it for every creation, Smart for
one with very many contacts. `on` runs the same arithmetic without writing the rows that change nothing. It needs a CPU
with AVX2 and FMA. `check` lets the game solve and counts the results that differ from Retrofit's. `off` installs
nothing.

### `hold`

The motor hold. `on` drops the wakes of holding joints. `measure` judges and counts them in the log but drops none.
`off` installs nothing.

### `lua_jit`

`1` turns on LuaJIT's compiler for the game's scripts. `0` leaves it off, as the game ships it.

### `physics_level`

`auto` lets the game drop Physics Quality from Advanced to Smart, and from Advanced (Fast) to Smart (Fast), when the
physics falls behind. `keep` holds both Advanced levels, and a world too heavy for them lags instead. The Keep
Advanced row under Physics Quality writes this key.

### The Physics speed-up row

The "Physics speed-up (Retrofit)" row sits under Keep Advanced on the Gameplay page. It is there only when the
speed-ups were on at start. Off turns every speed-up off in the running world, and On turns them back on. No restart
is needed.

The row has no key in `retrofit.ini`. It is kept per world instead. A world left with it Off starts Off the next time,
after a restart too. Every other world, and the main menu, starts On. `speed-up-off-worlds.txt` in
`DLLModules\Retrofit` lists those worlds' saves, one path a line. The saves themselves are left alone. A world with
no save on this PC, such as a friend's game or the editors' Play, keeps the setting until you leave it.

While the row is Off, Lua states made in that time run without the JIT until the next world, and the Detailed readout
says "Physics speed-up: Off". Once Retrofit has given way because you are not subscribed (see
[Notices](#notices)), On does not bring the speed-ups back.

To turn the speed-ups off everywhere, use the Optimization card of the MODS panel or `-noretrofitspeedup`.

## Outfit

### `community_skins`

Community skins are outfit pieces that players publish as Steam Workshop items of their own. How to make one is in
the [skin guide](skins/README.md).

The skin items you are subscribed to are read as the game starts. Their pieces appear in the character menu, and they
are seen on every character that wears them, in your save and on other players.

A piece is worn over the slot's vanilla pick, not in its place. The pick keeps the game's yellow frame and the piece's
tile gets the same frame in blue. Clicking the blue tile takes the piece off. Every slot can wear a piece from a
different skin item.

The character file and the network carry the vanilla pick, with a tag in the colour words the game does not read.
Those words can name five items. What a character wears past that is kept in `worn-skins.txt` in Retrofit's folder,
and other players' Retrofit asks the wearer's for it over Steam's network.

`0` shows every character in the vanilla items under the pieces. The skins stay loaded, pickable and saved, so `1`
shows them again. The "Community Skins (Retrofit)" row at the bottom of the Display page and the Outfit card of the
MODS panel switch this at once and write the key. The row is there in a world too.

### `seen_skins`

When a player in your world wears a skin you are not subscribed to, Steam downloads its Workshop item and the skin
appears on them a few seconds later. Items come one at a time, with these limits:

| | Items | Size |
| --- | --- | --- |
| One player | 8 | 128 MB |
| One game | 64 | 512 MB |

You are not subscribed to such an item and get no tile for it. Steam keeps its files in its Workshop folder. The
item goes through the same checks and crash quarantine as a skin you chose.

`0` downloads nothing. Such a player then shows in the vanilla items under the skin.

### `gender_toggle`

The character menu opens with your character's gender selected: its Male or Female button framed and its icon lit.
The game's own menu picks a button before it has loaded the character, so it can show Male selected for a female
character until you click one. `0` leaves the buttons as the game ships them.

### `backpack_none`

Adds a "None" tile to the Backpack grid of the character menu, as Hats and Facial Hair have. Picking it takes the
backpack off and leaves the slot empty, the way the game does for no hat. It is saved like any other pick. `0` leaves
the grid as the game ships it.

### Skins under SM RTX

Under SM RTX, pieces show only with the builds Retrofit was checked against: Beta 3, 3.5 and 3.75, known by the PDB
signature of their `dxgi.dll`. With those, a skin new to the disk appears the next time you enter a world.

Under any other build the pieces are missing and the character shows a floating head. Other players' skins are not
downloaded either. The log's `outfit under SM RTX:` line says the build is not one Retrofit was checked against.

## Maps and editors

### `big_maps`

The world editor opens worlds up to 256 x 256 cells. The game's own editor makes worlds up to 32 x 32 and opens them
up to 64 x 64.

The editor's scene holds 64 x 64 cells, so a world wider than 64 cells cannot be drawn whole. Its ground and objects
load around what the camera looks at instead, the way the game loads a world around a player, as far as
[`editor_draw_distance`](#editor_draw_distance) reaches. A world that fits is drawn whole, as the game draws it. Only
the drawing follows the camera. The map and its file stay whole.

The New World window takes your own size, 1 to 256 cells, under the game's sizes. Worlds are square only: a number
typed in one field shows in the other at once.

When you play a World Builder world bigger than 32 x 32 cells, its ground loads around the players, as Survival's
does, instead of every cell at once. An empty 256 x 256 world takes about 4 GB this way, not 15. Anything built far
from every player stops until someone comes near, as in Survival.

A world of any size plays in a game without Retrofit, 256 x 256 included. Only the game's own editor will not open one
past 64 cells a side.

`0` leaves the editor and the worlds as the game ships them.

### `editor_draw_distance`

How far, in metres, a big world's ground and objects load around the editor's camera. It goes from `1000` to `16384`,
which reaches the far side of the largest world from its corner.

Objects stop at 4000 m whatever the number. Past that the game's renderer runs out of room for them and objects go
missing. Only the editor's big worlds use this key. The game's own worlds load as far as the graphics setting
reaches.

### `editor_play`

Adds a Play button to the world editor's toolbar, after Redo. It saves the world as File > Save does and starts a
Creative game of it with no save file. Your character stands on the ground under the editor's camera, facing where
the camera looked. A camera outside the world puts you just inside its edge.

The game's Exit brings you back to the editor. It opens the same world again, with the camera where it was, as long as
the editor's AutoOpenLastFile setting is on. It is on by default.

An unsaved world gets the game's Save As first. Press Play again once it is saved. No game starts if the
game could not write the world to its file, or if the world is not one of your own. A popup says why, and the log has
the details.

`0` leaves the toolbar as the game ships it. It also leaves the editors' sky under SM RTX as SM RTX leaves it: empty.
F9 shows the game's picture.

### `tile_builder`

The Tile Builder's New Tile window names its five sizes by what they make, `1 x 1` to `16 x 16`. Under them it takes
your own size, 1 to 64 cells, with a Create button.

Tiles are square only. The game's tile loader reads a tile that is not square wrong, and one taller than wide crashes
the game when it opens. The World Builder also places every tile as a square of its width. A number typed in one field
shows in the other at once. A size past 64, or under 1, makes no tile: both fields take the nearer end, and a note
under Create says so.

The Tile Builder's camera can see the whole of a big tile. The game's stops 1500 m from it.

`0` leaves the Tile Builder as the game ships it.

### `tile_play`

Adds a Play button to the Tile Builder's toolbar, after the clutter tool, drawn like the world editor's. It saves the
tile as File > Save does and starts a Creative game on it with no save file. Retrofit writes a world of that one tile,
centred, to `tile_play.world` in its folder. The World Browser does not list it.

You start on the ground under the Tile Builder's camera, facing where it looks. When the camera is off the tile, you
start at its nearest edge. The game's Exit brings you back to the Tile Builder with the tile open and the camera where
it was.

An unsaved tile gets the game's Save As first. Press Play again once it is saved. No game starts for a
tile outside the game's Tiles folders, or one the game could not write. A popup says why, and the log has the details.

`tile_play` needs `editor_play=1`, whose parts it uses. `0` leaves the toolbar as the game ships it.

## The readout and updates

### `performance_readout`

Counters at the top left of the HUD in a world. They hide whenever the game hides its HUD. The "Performance Readout
(Retrofit)" row near the bottom of Options > Display changes this at once and writes the key.

`off` shows nothing. `simple` shows frames and the game's ticks per second. The game runs at 40 ticks, and the
number turns yellow below 40 and red below 30. `detailed` adds frame times, the 1 % low over 20 s, the physics level,
graphs of the last 20 s, and the speed-up's state on a line of its own.

That line reads "Physics speed-up: On", "Partial" with the reason from the menu line, or "Off". Partial and Off
are yellow, and the line is in the game's language. It is left out while the MODS panel's card has the speed-ups off.

### `auto_update`

With `1`, Retrofit reads `retrofit-update.txt` and its signature while the game runs, from wherever
[`update_source`](#update_source) points. When they name a newer version, it downloads that version's core and checks
the signature, the size and the SHA-256. It installs the core for the next start and says so in a world's alert line
or at the main menu.

A newer version built for another loader is not downloaded. The main menu says once that it needs a new setup (see
[Notices](#notices)).

`0` turns the updater off. A build with no signature key says so in its log and installs nothing.

### `update_source`

Where `auto_update` looks.

`workshop` reads the folder of Retrofit's Workshop item right after the start and then every five minutes. Each time
it first asks Steam to fetch the item, because Steam does not check by itself while the game runs. It looks only while
you are subscribed, and sends nothing else.

`http` is reserved for the day the Workshop item is gone, and does nothing in public builds. A build bound to the
Workshop item uses the item whatever this key says, and any other build says in its log that it has no source. The
default `retrofit.ini` leaves this key out.

## Launch options

Set these in Steam under Properties, Launch Options. Both are read only at start, and `-noretrofit` wins when both are
given.

`-noretrofit` turns Retrofit off without touching any file.

`-noretrofitspeedup` leaves out only the speed-ups: the solver with its body path and split, `manifolds`, `tree_pairs`,
`trigger_contacts`, `trigger_pairs`, `body_index`, `impulse_queue`, `trigger_walk`, `trigger_once`, `part_cull`,
`buoyancy`, `tree_insert`, `sensor_keep`, `lift_aim`, `lift_place`, `ignored_touch`, `cell_search`, `thruster_ray`,
`texture_mark`, `light_place`, `weld_aim`, `row_solve`, the motor hold and LuaJIT. Everything else runs. That includes
the options rows (except Physics speed-up, which is not there then), the performance readout, the Backpack "None" tile,
big maps, the notices and the updater. With the readout on, the same counters can measure the game with and without the
speed-ups. Detailed then says "Physics speed-up: Off".

Other DLL mods stay on with either option. A mod that changes the same code as a speed-up may take its place while
Retrofit's stays out. FastPhysics, SM-EnableJIT and the standalone hold (`vsr_hold.dll`) are such mods.

## The log and the crash marker

Each session writes `retrofit.log` in `DLLModules\Retrofit` and keeps the one before as `retrofit.prev.log`. Where to
look for a setting:

| Setting | Log line |
| --- | --- |
| `tree_pairs`, `trigger_contacts`, `trigger_pairs`, `body_index`, `impulse_queue`, `trigger_walk`, `trigger_once`, `part_cull`, `buoyancy`, `tree_insert`, `sensor_keep`, `lift_aim`, `lift_place`, `ignored_touch`, `cell_search`, `thruster_ray`, `texture_mark`, `light_place`, `weld_aim`, `row_solve`, `manifolds`, `split`, `body` | `stack:` |
| `physics_level` | `physics level:` |
| `backpack_none` | `backpack none:` |
| `gender_toggle` | `gender toggle:` |
| `big_maps` | `big maps:` |
| `editor_play` | `editor play:` |
| `tile_builder` | `tile builder:` |
| `tile_play` | `tile play:` |
| `seen_skins` | `seen skins:` |

If SM-EnableJIT is installed too, Retrofit leaves the JIT to it and says so in the log. Any other mod already hooked
into the same place is left alone, and the log names it. If Retrofit's own code fails, the log says where, and the
game carries on with what that code was doing.

`retrofit.dll` is the only file Retrofit keeps directly in `DLLModules`. Each version has its own folder,
`DLLModules\Retrofit\<version>\`.

### When a version fails

A crash in Retrofit's code leaves `retrofit.crash` in that version's folder. If the version before it is
still there, the next start goes back to it and the log says so. With no version before it, the marker keeps Retrofit
off at every start until you delete it.

A version whose core no longer matches `slots.txt`, or which Windows will not load in a release, also gives way to
the version before it, even if that older version faulted once. The new version gets a marker file with the reason
inside and is kept off by it, and the updater keeps looking for a version that fixes both. When the
cause may pass, such as another program holding the file or memory running short, the older version runs for that
start only and the new one is tried again at the next.

A new version is on trial until the main menu, or a world entered past it, has been up with it for two seconds.
`retrofit.starting` in its folder counts the starts that ended before that. After three in a row it gives way too,
because the game hangs or crashes on the way and nothing else would report it. Closing the game by hand that early
counts as well.

A start where Retrofit is off does not count (`-noretrofit`, `enabled=0`, no subscription to its Workshop item,
VSRCore in `DLLModules`), and neither does one where it could not follow the main menu. Nor does the way a later
session ends.

### RETRY UPDATE

Retrofit does not try such a version again by itself, but you can. The main menu then has a RETRY UPDATE button under
MODS. Clicking it puts the version back in `slots.txt` as a new one, so the next start runs it, with three more starts
and the same way back.

The button goes away once clicked, or when the updater finds a newer version. That one is tried by itself, or the main
menu says it needs a new setup. There is no button after a fault in Retrofit's code, a damaged core, or a core Windows
will not load.

## Notices

At most once a launch, a second after the main menu opens, Retrofit shows a notice in the game's own message box,
in the game's language. A notice says one of these:

- Retrofit is off because you are not subscribed to its Workshop item.
- Retrofit is off because Steam's copy fails the check.
- Retrofit is off because VSRCore, its former name, is still in `DLLModules`.
- Retrofit is off after a fault in its own code (once per marker).
- The main speed-up is off on a game version new to it.
- The main speed-up is off because another mod changes the same code.
- Retrofit was updated.
- An update gave way to the version before, and whether RETRY UPDATE can try it again.

`retrofit.notice` in the version's folder holds the notice's words until you press OK. A notice goes away only
through its OK. If the game closed or crashed over one, it is shown again, first, at the next start of that version,
and the log says so. That does not happen when another version ran in between.

### The subscription check

A build bound to a Workshop item starts from the item's folder, because the game has not started Steam yet when
Retrofit starts. Once the main menu is up, Retrofit asks Steam whether you are subscribed.

If Steam says no three times, two seconds apart, Retrofit steps back for the rest of the session. While Steam has not
listed any of your subscriptions yet, it waits half a minute between them instead. Every speed-up
gives way to the game's own, Keep Advanced gives the level back to the game, and community skins, the Backpack "None"
tile and the editor changes go. The main menu shows the "not subscribed" notice. If Steam does not answer, Retrofit
keeps running. The log says when Steam answered and what.

### Updates

An update Retrofit downloaded shows in the game's alert line, for example "Retrofit 1.1.0 downloaded, applies after a
restart." It appears three seconds after a world's loading screen lifts, once no other alert is showing. If you visit
the main menu first, it shows there instead, at more length, in a message box.

A newer version that needs a new setup is announced at the main menu once per version. The game's YES/NO popup asks
whether to open Retrofit's page. YES opens it in the Steam overlay, or in the browser when the overlay is off. Without
that popup, or in a build bound to no Workshop item, a plain message box tells it. `retrofit.told` in the running
version's folder remembers the version announced. It is written once you have answered.

If the game's HUD is not what Retrofit found at the start, because another mod changed it, the log has a
`world notice: none` line and the main menu tells the update instead. If the game's popup manager has changed, the log
has a `menu notice:` line saying the notice was not shown, and only a world's alert line can tell what it has.

### When Steam keeps an old copy

When Steam keeps an older copy of Retrofit than the version its Workshop item names, the log says so at every start,
with how long it has been. After an hour the main menu says, once a start, to restart Steam and, if that does not
help, to unsubscribe and subscribe again. Retrofit does not touch the subscription itself. `retrofit.steam-behind` in
`DLLModules\Retrofit` remembers when it began, so the hour counts across starts. The file goes once Steam has the
version.

### The main menu line

At the main menu Retrofit puts its own line just above the game's version line at the foot of the screen. It uses the
same small white text and the game's language: "Retrofit 1.1.0. Physics speed-up: works".

"works in part" shows in yellow, with the reason, while some speed-ups run but Retrofit's solver does not. The reasons
are a CPU without AVX2/FMA3, a game version Retrofit does not know, another mod in its place, an error of its own, or
`mode=verify`.

The line names only Retrofit and its version while the speed-ups are off. That happens through the Physics speed-up
row, the MODS panel's card or `-noretrofitspeedup`, and also when Retrofit is off because you are not subscribed or
Steam's copy fails the check.

There is no line with `-noretrofit`, with `enabled=0`, or after a fault in Retrofit's code. If the main menu is not
what Retrofit expects, because another mod or a game update changed it, the log says "main menu line: off for this
run" and why, and the menu shows only the game's line.
