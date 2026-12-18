# The setup

`Retrofit-<version>-setup.exe` is a single file. It carries Retrofit, its default `retrofit.ini` and SM-DLL-Injector
v1.8.

It finds Scrap Mechanic through Steam, in whichever library holds it. To use another folder, pass
`--game "<folder>"`. The window shows what the game's `Release` folder holds and offers to install, update, repair or
uninstall Retrofit there. It refuses while the game is running.

## What it changes

The setup changes the `Release` folder only, and only plain files and folders in it. A junction or a link in the way
stops it.

Install copies the game's `vcruntime140_1.dll` to `vcruntime140_1_.dll` and puts SM-DLL-Injector in its place, unless
a loader is there already. It writes the loader, `retrofit.dll`, into `DLLModules`. Everything else goes into
`DLLModules\Retrofit`:

- `retrofit.ini`
- the core, in its version's folder
- `slots.txt`
- `THIRD_PARTY_NOTICES.txt`, the licences of the code in them

`DLLModules\Retrofit\retrofit-install.txt` lists each file the setup wrote, with its SHA-256. Two are left out:
`slots.txt`, which the loader rewrites, and the licences, which are known by their name.

When something fails halfway, the setup undoes the steps before it. If only administrators may change the game
folder, it offers to start again as administrator.

## Updates

An update keeps your `retrofit.ini`. An install over VSRCore, Retrofit's former name, removes it and carries its
settings over where Retrofit has none yet.

A new version can be sent back to the one before it, the same way as a version the updater fetched. That happens
after a fault in the new core's own code, or after three starts in a row that never reached the main menu or a world.
How a session ends does not count. In a release, a core that Windows will not load is also sent back, at that very
start. A test build stays off instead, and its log says why.

A setup older than the installed version goes back to its own version. Updates then skip every version up to the one
it went back from. Only the running version and the one before it are kept.

## Uninstall

Uninstall deletes:

- the files `retrofit-install.txt` lists
- the versions `slots.txt` names
- the licences
- the logs and `slots.txt`
- the Workshop pictures
- the skins' copies and lists
- the map editors' Play icon, and the tile world with the game's cache of it
- a new version's start counts, the crash markers and the notices
- `retrofit.steam-behind`, which remembers since when Steam has had an older copy than the Workshop item

It moves the game's runtime back, unless another mod in `DLLModules` still needs the injector.

Some files are left alone: a file that changed after the setup wrote it, other mods in `DLLModules`, and files in
`DLLModules\Retrofit` the setup did not write. The window names them all. A copy of Retrofit put there by hand is left
alone too, until you choose "Take over this copy".

## The Workshop item

A setup bound to a Steam Workshop item shows the item as a fourth row. Release builds are bound to Retrofit's
Workshop item, and so are [test builds](test-builds.md). The row says whether you are subscribed, whether the item is
being downloaded, or whether the setup refuses the copy Steam has.

Steam keeps the item beside the game's library, so the setup looks for it through the library's path. That works for
a game moved out with a junction too. Steam keeps that folder while any account on the PC is subscribed, so the setup
also asks Steam whether the account logged in is. Running as administrator, it goes by the folder alone.

When Retrofit is installed and Steam does not have the item, the setup offers "Subscribe on Steam". It opens the
item's page in Steam and carries on by itself once Steam has it. "Skip for now" finishes with a reminder that Retrofit
stays off until you subscribe.

With the item in place, the last page offers once to rate it on Steam. Enter does not press either of these buttons.
When the setup runs as administrator it opens nothing in Steam and shows the page's address instead.

## SmartScreen and checking the file

The setup is not code-signed. On a new unsigned file Windows SmartScreen says "Windows protected your PC". Click
"More info", then "Run anyway".

To check that the file is the one that was built, compare its SHA-256 with the `.sha256` file published beside it:

```
Get-FileHash .\Retrofit-1.0.1-setup.exe
```
