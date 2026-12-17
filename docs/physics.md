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

Six more changes cut the cost of the rest of the step. Four leave its results exactly as they were. `split` keeps them up to float rounding and
`trigger_pairs` up to a breaking threshold.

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

A thread rebuilds its map when the world changes, when the body list's bounds in memory move, or when the scan finds
an id the map lacks.
An id found twice is left to the scan. An answer is taken only while that entry still holds the id.

### `manifolds`

The island manager files the step's contact manifolds in two passes. Every append and wake is the game's own.

### `split`

When the creations in a solver call fall into parts that share no body, each part is solved on its own. The answers
equal the whole problem's up to float rounding.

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
