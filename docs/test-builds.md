# Test builds

Retrofit can be built for a single tester before a version goes public. Such a build runs on one Steam account,
updates from a closed Workshop item, and stops working for anyone taken off that item's access list. This page is
for maintainers; players never need it.

Everything here is signed with the DEV key. `cargo xtask keygen` creates it once, in
`%USERPROFILE%\.vsrcore-keys\dev.key`; its public half is `keys\dev.pub`, compiled in by the `dev-key` feature.

## A build for one tester

```
cargo xtask installer --dev <item> --tester <name> --steam-id <SteamID64>
```

This builds `Retrofit-<version>-dev-setup-for-<name>.exe`. The setup carries `README-TEST-BUILD.txt`, a notice
naming the item and the account, signed with the DEV key. `cargo xtask tester` writes the same notice into a
folder without building a setup. A `--dev` setup with no tester is refused.

The setup's header says "Test build for <name> · do not share" in the Windows display language. The notice
itself, `README-TEST-BUILD.txt`, is in English with a Ukrainian translation after it.

## What the core checks

At every start the core checks the notice. If it is missing, unsigned or made for another item, Retrofit stays
off and says so at the main menu.

Once the main menu is up, the core asks Steam which account is running. On any other account Retrofit gives way
to the game's own code and shows a notice. Before asking, it checks that `steam_api64.dll` and
`steamclient64.dll` carry Valve's Authenticode signature, because a Steam emulator would answer for any account.
An unsigned Steam turns Retrofit off the same way. A genuine Steam that does not answer leaves it on.

Every signature covers a purpose prefix (`retrofit-manifest-v1`, `retrofit-notice-v1`, `retrofit-access-v1`), so a
manifest signature can never pass as a notice's. The core strips a byte-order mark and bare LFs an editor may have
added to the notice before checking it.

## The access list

The DEV item carries `retrofit-access.txt`, one `member <SteamID64>` line per tester, signed with the DEV key. The
core reads it from the item at every start, so even an old core follows today's list: a tester taken off is off
from the next start, and one put back is on again. A list that is missing, unsigned, for another item, or older
than the newest one this PC has seen keeps Retrofit off for that run. The newest `issued` time is kept in
`DLLModules\Retrofit\retrofit-access.seen`.

A test build always updates from its item: `auto_update=0` and `update_source=http` are ignored, and the updater
keeps running while the list holds Retrofit off, so a list that lets the tester back in can arrive.

The notice belongs to the setup, so cores the item brings later keep it. Uninstalling removes it, as does
installing a setup without one over it. `cargo xtask deploy --dev` writes a notice for the maintainer's own
account.

## Staging the Workshop item

```
cargo xtask workshop --dev <item> --access <tester list>
```

This stages the item in `dist\workshop\Retrofit-<version>-dev\`: `description.json`, the core as
`retrofit_core-<version>.dll`, the licences, the manifest `retrofit-update.txt` and its signature, and the access
list. The tester list is one SteamID64 a line, with an optional note after it. Each access list is issued later
than the previous one whatever the clock says; the last time is kept in `<tester list>.issued`. A list over the
16 KiB a core reads is refused, and so is any staged file that holds the DEV private key.

A core installs from the item only when the item's version is higher than its own, so a rebuild needs a version
bump to reach testers.

`cargo xtask workshop --release <item>` stages the public item the same way, signed with the primary release key
and without an access list.

## Builds that never ship

- `forced-fault` faults on purpose at the first solver call, to test the crash marker in the game.
- `local-feed` takes updates from `http://127.0.0.1:8765/`, checked against the `test-key` feature's key (RFC
  8032's first test key, whose private half is public).

Every task that ships a file refuses both builds, and any file that carries the test key.
