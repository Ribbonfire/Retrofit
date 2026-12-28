# The physics changes

This page explains what Retrofit's Optimization part changes in the game's physics step, and why the results stay the
game's own. Each change has a key in [`retrofit.ini`](settings.md#optimization).

## The solver

Every physics step, the game builds a dense matrix for each group of touching bodies and solves it. It uses Bullet's
`btMLCPSolver` with the Dantzig solver. Retrofit solves the same problem exactly from its Jacobian form, so the game
can skip building the matrix.

A solver call of 144 rows or more is solved in body space first. Let W be each body's inverse mass matrix, as the
Jacobian form carries it. The call's matrix J W J^T is then factored over each body's six directions (a Woodbury block
Cholesky) instead of row by row, with the same active-set rules.

On solver calls captured from large creations, the body path took 0.31 to 0.54 of the dense solve's time. It also
answered calls the dense solve gives up on, and it met the same error bound against the game's answers. Under 144
rows the dense solve is faster, so it keeps those calls.

Some calls go back to the dense path. The body path cannot take a call with no positive CFM, rows that are not
finite, or a mass matrix that is not semi-definite. It cannot finish one whose set it cannot factor, or one that does
not converge. The log counts each reason in the `body` part of its `stack:` line.

## The motor hold

Every bearing and piston motor wakes its bodies on every tick. That keeps a parked creation as expensive as a moving
one. The motor hold drops the wake for a joint that has stood still under an unchanged command for 80 ticks (2 s).
Bullet's own deactivation can then put the creation to sleep, as it does a welded one.

On a gentle slope, the hold's rule lets a creation come to rest where the game would let it creep. That is intended.

## The rest of the step

The changes below make the rest of the step cheaper, along with some work the game does per part outside it. The results
stay as they were, with three exceptions: `split` matches up to float rounding, `trigger_pairs` up to a breaking
threshold, and `row_solve` has two small differences described in its section.

Each has a `check` mode that leaves the game's result standing and counts in the log what it can compare. For
`trigger_pairs` that is whether the refresh kept the point the skip relies on, not how that point differs.

### `tree_pairs`

Two compounds' AABB trees are walked against each other. Each pair of boxes is tested when it is pushed instead of
when it is popped. The game's leaf callback gets the same pairs in the same order.

### `trigger_contacts`

Water and the game's other trigger areas are no-response objects. They touch every part inside them each step,
sleeping ones too. For every new contact point, the game looks up friction and restitution with a sphere query over
the creation's parts. Only the solver reads those two values, and a no-response pair does not reach the solver. So
these points skip the lookup.

### `trigger_pairs`

Each step, the compound algorithm refreshes the parts' manifolds, which drops a point whose bodies moved apart. Then
it runs convex-convex GJK/EPA for every part against the water.

A part whose own manifold still holds a point skips that test. A part whose point was dropped is tested in the same
step. So a part touches the water whenever it does in the game's own run, up to the breaking threshold. The kept
point is the first one found, not the newest.

Only the water's trigger counts. A character is a no-response object too and reads these points. The other trigger
areas were not measured.

### `body_index`

Buoyancy queues an impulse for each part in the water. The game finds each part's body by its id, with a scan over
every body in the world. With this change a map from id to the body's entry answers instead, one map on each thread
that looks up.

A thread rebuilds its map when the world changes, when the body list's bounds in memory move, or when the scan finds an
id the map lacks. An id found twice is left to the scan. An answer is taken only while that entry still holds the id.

### `impulse_queue`

The water's push on a part is queued as an impulse and applied in the next tick. To move the queue on, the game frees
every impulse it has applied, then allocates and copies each queued one. With this change the two queues swap their
memory blocks. The physics step reads the same impulses in the same order.

The game still copies when a queue is not laid out as expected or has no room for the impulses already waiting.

### `trigger_walk`

After the refresh the compound algorithm walks the tree of the creation's parts. For every part whose box overlaps the
water's it computes the part's transform and both boxes and looks up the pair, all before the call that `trigger_pairs`
skips. This change leaves the parts that still hold a point out of the walk. The rest, and the tree nodes above them,
are tested against the water's box as before and reach the game's leaf function in the same order.

Only the water is handled this way, and only while at least half of the parts keep a point.

### `trigger_once`

An area trigger is a Bullet ghost object with its own list of the bodies inside it. The physics step computes the
contacts of every pair in the world, creations against the water included. Once the bodies have moved, the game
computes the water's own list again, with separate algorithms and points.

Only the second result is used, because the solver and the islands ignore pairs with a no-response object. For a
creation of 64 parts or more, `trigger_once` skips the first one. It looks the creation up in the water's list and lets
that list's algorithm run.

The game needs one fact from the second result: whether any point is closer than 0. It stops reading at the first such
point, but by then it has computed every part. A pair that is not recomputed keeps its points. So `trigger_once` picks
an anchor: the creation's deepest box, if its centre is at least 5 cm inside every face of the water, together with a
part that holds a point below 0. While the box stays that deep and the point is there, the creation is certainly in the
water, and the pair is not computed at all.

If the anchor is lost, or the creation is edited, the game computes the pair again and a new anchor is picked. Without
an anchor the pair is left to the game, so nothing changes at the surface. The points between two boxes are kept by an
algorithm `trigger_once` does not read, so a creation made only of box-shaped parts never gets an anchor. The water has
to be a box too, and a trigger that also reports the shapes inside it is left to the game, since that needs the point's
position.

### `buoyancy`

Every tick the game loops over the parts of each creation in the water. For each part it looks up the creation, the
part's position and rotation and its density, sorts the eight corners of its box by height, computes the push and
queues an impulse. Most of that is the same for the whole creation or for every part of one kind.

`buoyancy` makes the game's loop skip the creation and runs its own loop instead. Shared values are read once, the next
parts are prefetched, and corners are rotated four at a time. The arithmetic and its order are the game's, so the push
matches to the last bit. The three functions behind it are tested against the game's own on 256 boxes before the first
use, and `check` compares every whole push.

On its own it barely changes a ship's frame rate. The frame then waits for the ship's collision with the water, which
runs on another thread at the same time. Together with `trigger_once` both get shorter.

### `tree_insert`

Adding or removing a block makes the game rebuild the body's collision shape. Each part is inserted into an AABB tree by
walking down from the root to the nearest box, and in big creations that tree is 20 to 50 levels deep. The game picks
the child with arithmetic, so the CPU waits for memory on every level. `tree_insert` computes the same distances but
branches on them, which lets the CPU predict the path and load ahead. The game's own code then inserts the part at the
same place.

### `sensor_keep`

Every tick each sensor sweeps a small box through the world. Finding the bodies along the way is quick, testing the box
against their parts is not. `sensor_keep` runs only the first half. If it finds the same bodies, with the same parts at
exactly the same transforms as last time, the sensor gets its last result again. Otherwise the full sweep runs. The
colour of the part a sensor sees is still read every time.

### `lift_aim`

This is not physics, but every frame waits for it. While the lift points at a creation, its script lists all the parts
and checks whether each can be lifted. The answer depends only on the rigid body a part belongs to and on the kind of
part. When the lift's script asks for the list, `lift_aim` returns one part of each kind. All other scripts get the full
list. The lift's loop is recognised by its source, read from the game's folder at start; if that has changed,
`lift_aim` does nothing.

### `lift_place`

When the bodies of a creation on the lift change, for example when it is first placed there, the game checks for each
body whether any part of the creation is still in the four by four blocks above the lift. If not, the lift lets go. The
check goes through the parts of every body until it finds one, looking up each part's kind and rotating its box, and
starts over for the next body.

`lift_place` tries the part that was found last time first. If it has moved away, the search runs over the boxes in
integer coordinates and calls the game's own functions only for the close ones.

### `ignored_touch`

The game often tests whether something would touch anything at a given place. A creation carried by the lift is tested
every frame. The test comes with a list of objects to ignore, such as the creation itself, which still stands where it
was picked up. Bullet computes the contacts with those objects anyway and the callback throws them away one by one.
`ignored_touch` checks the list first and skips such a pair.

### `cell_search`

The game keeps a list of the parts above each large square of the ground. When a body is created, as it is when a
creation goes on the lift, every part is added to that list after a search through all of it for a duplicate. A building
with thousands of parts in one square makes that quadratic. `cell_search` compares four entries at a time. The lists and
their order do not change.

### `thruster_ray`

Every creative thruster casts a ray along its flame each tick; the upgradeable ones of Survival do not. The hit is used
only to place and scale the dust effect, which starts only while the flame is burning. The thrust does not depend on it.
`thruster_ray` skips the ray when there is no flame and no effect still fading out.

### `texture_mark`

The game streams mesh and texture detail. For each part in sight it stores, in the buffers and textures of the part's
model, the frame they were last used in and the largest size they were needed at. Those are atomic writes, and the
threads that list the views fight over the same cache lines. `texture_mark` remembers what it has marked while one list
is built. A part whose model is already marked at the same or a larger size is skipped, and a mark that would not
change is not written. The game lowers a size only between frames, never while a list is being built.

### `light_place`

Every frame each lamp fetches its body, the body's transform and its own transform inside the body, multiplies the two
and passes the result to its light. `light_place` stores the inputs and the result. A lamp is skipped if every input is
the same to the last bit and the light still has that transform. To compare, `light_place` reads each body's transform
once a frame, not once a lamp.

### `weld_aim`

While the weld tool points at a creation, the game checks every frame whether each of its parts can be welded, up to the
first one that cannot. As with the lift, the answer depends on the body and the kind of part. When the check reaches a
new body, `weld_aim` tests one part of each kind and uses the result for the rest. What the tool then welds is worked
out by the game.

### `manifolds`

The island manager files the step's contact manifolds in two passes. Every append and wake is the game's own.

### `split`

When the creations in a solver call fall into parts that share no body, each part is solved on its own. The answers
equal the whole problem's up to float rounding.

## The parts in sight

`part_cull` is about drawing, not physics. For every frame, and again for every shadow map, the game lists the parts of
each creation that are in view. It tests one part at a time: a sphere around it against the six planes of the view, then
the eight corners of its box. A large building can be a single group of parts, handled by a single thread.

`part_cull` tests four parts at once with the same arithmetic, and checks only the farthest corner instead of all eight.
The lists come out the same and in the same order. Parts with coordinates too large for this are tested the game's way.

Under SM RTX, `part_cull`, `texture_mark` and `light_place` have nothing to do, because it draws the game by itself.

## Joints and contacts row by row

The Simple levels solve every creation with Bullet's sequential impulses. Each joint and contact becomes a few rows, and
the solver goes over all rows many times. Smart does this only for a creation with very many contacts and gives the
others to the direct solver. On Smart, a dump truck of 59 bodies needs 1440 iterations over 3100 rows each tick. That
takes 40 ms, and a tick has 25.

About half of those rows change nothing, for example a contact that carries no load. The game still stores their bodies'
velocities, and the next row has to wait for the stores. `row_solve` does the same arithmetic in the same order and
leaves those stores out. Velocities and impulses match to the last bit, except that a zero may have the other sign.

There is one more difference. If a contact's normal is NaN, the game's solver corrupts the velocity of its bodies
even when the contact carries no load. `row_solve` does not.

## LuaJIT

The game ships LuaJIT with its compiler turned off. `lua_jit` turns it on for every Lua state. Calling `luaopen_jit` on
each new state was found by Nothing Mod and by Comeone (_uchstalker_), and SM-EnableJIT made it a mod. Retrofit does
the same in its own code, so one DLL covers both.

## Keep Advanced

The game drops Physics Quality from Advanced to Smart, and from Advanced (Fast) to Smart (Fast), by itself. It does
this when one step takes over 4 s, or when four in a row average over 1 s ("Physics hung!").

`physics_level=keep` holds both Advanced levels. Two places make the drop: the world's switch in the physics step,
and the setting's switch in the game tick. Both jump to a stub that takes the game's own path for any level that is
not Advanced. The world lags instead of dropping.

A world far too heavy for Advanced can use up the PC's memory this way, and then the game closes. In a test world
piled up several scenes deep, the game took 20 GB in a minute with `keep`. With `auto` it turned Smart within 15 s and
stayed at 11 to 12 GB. So `keep` is for worlds that only lag, and `auto` is the default.

The same switch is the "Keep Advanced (Retrofit)" row that Retrofit adds under Physics Quality on the Gameplay page.
It is an On/Off row of the game's own kind, in the game's language. A click applies at once and is saved in
`retrofit.ini`. No game file or game setting is written.

### In multiplayer

A player who joins a game gets the Gameplay page too, which the game leaves out of a client's Options. The host sets
the physics, so three rows show the host's values, greyed out the way the game shows a closed row:

| Row | Shows |
| --- | --- |
| Physics Quality | the level the client's world runs at, which is the host's |
| Multiplayer | "Set by host" |
| Keep Advanced | what the host's Retrofit reports |

The host's Retrofit sends a short Steam message every 5 s, and at once on a change. Until the first one arrives,
neither button is set. The message rides on the Outfit part's tick, so it needs the Outfit part on at both ends.

The Physics speed-up row below stays live. A client simulates its world too, so the speed-up works there.

## The Physics speed-up row

Under Keep Advanced, Retrofit adds "Physics speed-up (Retrofit)". It is there only when the speed-ups were on at
start. Off turns all of them off in the running game, and On turns them back on, with no restart.

While it is Off, the changes on this page run as the game's own code. The solver hands its calls back to the game's,
the motor hold keeps every wake, and Lua states made in that time get no JIT until the next world. The setting is kept
per world. The details, and the ways to turn the speed-ups off everywhere, are in
[the settings](settings.md#the-physics-speed-up-row).
