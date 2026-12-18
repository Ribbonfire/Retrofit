# Changelog

## 1.0.1 - 2026-12-18

### Fixed
- On a PC with several Steam accounts the setup could call Retrofit's Workshop item subscribed when only another
  account was. It now asks Steam about the account you are logged in with, and offers to subscribe if you are not.
- Without a subscription Retrofit kept running for over a minute before it turned itself off. Now it takes a few
  seconds after the main menu appears.

## 1.0.0 - 2026-12-18

First public release.

### Physics
- Exact replacement for the game's MLCP constraint solver: about 2.5x faster physics on Advanced and 2.2x on
  Advanced Fast on a heavy creation, with the same results.
- Motor and piston hold, so creations at rest can fall asleep.
- Cheaper water.
- LuaJIT's compiler for game scripts.
- Keep Advanced: stops the game from lowering Physics Quality on its own.
- A "Physics speed-up (Retrofit)" switch on the Gameplay page.

### Skins
- Community skins: outfit pieces published as Workshop items, worn over the vanilla picks and visible to other
  Retrofit players in multiplayer.
- `retrofit-skin-check` for skin authors.

### Maps and editors
- Worlds up to 256 x 256 cells in the World Builder, tiles up to 64 x 64 in the Tile Builder.
- Play in both editors.

### Everything else
- The MODS panel in the main menu, with each part's switch and the Workshop list.
- A performance readout over the HUD.
- In multiplayer, a joining player sees the host's physics settings on the Gameplay page.
- Self-update through the Workshop item, with rollback when a new version fails to start.
- A setup that installs, updates, repairs and uninstalls Retrofit and SM-DLL-Injector.
- Migration from VSRCore, Retrofit's former name.
