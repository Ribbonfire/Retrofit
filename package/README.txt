Retrofit
========

Retrofit is a mod for Scrap Mechanic. It makes physics faster, lets
parked machines fall asleep, and adds community skins, bigger maps
and a Play button in the map editors. The version is in this folder's
name and on the first line of retrofit.log.

Retrofit replaces the game's physics solver with an exact one of its
own, so creations behave as before, only faster: with a heavy creation
about 2.5 times on Advanced and 2.2 times on Advanced (Fast). It also
turns on LuaJIT's compiler for the game's scripts, as SM-EnableJIT
does. In multiplayer every player's game computes the world, so
Retrofit speeds up whoever has it, host or guest.

The MODS button in the main menu switches Retrofit's three parts on
and off: Optimization, Outfit, and Maps and Editors.

Everything else, every setting included, is on
https://github.com/Ribbonfire/Retrofit


REQUIREMENTS
------------
- Scrap Mechanic 1.1. Retrofit was made on 1.1.0.915 and checked
  on 1.1.0.917.
- A CPU with AVX2 and FMA: Intel Core 4th generation (2013) or newer,
  or any AMD Ryzen. Without them the solver stays off.
- A subscription to Retrofit's Steam Workshop item:
  https://steamcommunity.com/sharedfiles/filedetails/?id=3857929703
  Without one, Retrofit turns itself off soon after the main menu
  appears and says why.
- SM-DLL-Injector, the loader for DLL mods of this game. The setup
  installs it. By hand, follow its page and create the folder its
  README asks for, Release\DLLModules in the game folder:
  https://github.com/QuestionableM/SM-DLL-Injector/releases/latest
- No FastPhysics. It replaces the same solver, and Retrofit leaves the
  solver to it.

After a game update Retrofit finds its places in the game's code again.
What the update left alone keeps working; a change whose code it
touched switches itself off and says so in retrofit.log.


INSTALL
-------
With the setup

Download Retrofit-<version>-setup.exe from
https://github.com/Ribbonfire/Retrofit/releases, close the game, run
it and click Install. It finds the game through Steam and keeps your
retrofit.ini when it updates.

The setup is not code-signed, so Windows may say "Windows protected
your PC". Click "More info", then "Run anyway". To check the file,
compare what PowerShell's Get-FileHash prints with the .sha256 file
published beside it.

By hand

1. Close the game.
2. In Steam, right-click the game, choose Manage, Browse local files,
   then open Release and DLLModules:
   ...\steamapps\common\Scrap Mechanic\Release\DLLModules
3. Copy everything in this package's DLLModules folder there: the file
   retrofit.dll and the folder Retrofit.
4. Start the game.

To update by hand, copy them over the old ones but keep your own
Retrofit\retrofit.ini.

Coming from VSRCore, Retrofit's former name: delete vsrcore.dll from
DLLModules. To keep your settings, copy VSRCore\vsrcore.ini over
Retrofit\retrofit.ini, then delete the VSRCore folder. The setup does
this for you.


UPDATES
-------
Retrofit updates itself from its Workshop item and installs a new
version for the next start. A version that needs a new setup is not
installed: the main menu says so and offers to open Retrofit's page.

If a new version faults, fails to reach the main menu three starts in
a row, or Windows will not load it, Retrofit goes back to the one
before. RETRY UPDATE under MODS then tries the new one again.


CHECKING THAT IT WORKS
----------------------
At the main menu, above the game's own version, Retrofit adds a line
such as "Retrofit 1.1.0. Physics speed-up: works". "Works in part"
comes in yellow, with the reason. No line at all: see TROUBLESHOOTING.


SETTINGS
--------
Retrofit's rows in the game's Options and the MODS panel cover what
most players change. They write retrofit.ini in DLLModules\Retrofit,
which you can also edit with Notepad while the game is closed. Every
key is described in docs/settings.md on the GitHub page.

Keep Advanced (Retrofit), under Physics Quality, stops the game from
dropping to Smart when a world gets heavy. Use it only for worlds that
merely lag: one far too heavy can use up the PC's memory and close the
game.

Launch options, set in Steam under the game's Properties:
-noretrofit turns Retrofit off, -noretrofitspeedup leaves out only the
speed-ups.


IF THE GAME CRASHES
-------------------
When the fault was in Retrofit's code, a file retrofit.crash appears
in DLLModules\Retrofit\<version>. The next start goes back to the
version before, or, if there is none, Retrofit stays off until you
delete retrofit.crash.

Before starting the game again, copy retrofit.crash and the two logs,
retrofit.log and retrofit.prev.log in DLLModules\Retrofit, and send
them with what you were doing. Each start moves the logs on by one.

If the game crashes and no retrofit.crash appears, try the same with
-noretrofit. If it still crashes, Retrofit is not the cause.


TROUBLESHOOTING
---------------
No retrofit.log at all
    SM-DLL-Injector is not installed, or the files are not in
    Release\DLLModules.
"off: the -noretrofit launch option", "off: enabled=0 in retrofit.ini"
    Turned off on purpose.
"off: the last session faulted in Retrofit's code"
    See IF THE GAME CRASHES.
"off: DLLModules\vsrcore.dll is VSRCore, ..."
    The old version is still installed. Run the setup, or see INSTALL.
"discovery: a game build Retrofit was not made against"
    The game was updated. The lines after it say what still works.
"solver: off, this CPU lacks AVX2 or FMA"
    See REQUIREMENTS.
"solver: off, ... FastPhysics.dll already hooked solveMLCP"
    Remove FastPhysics.dll from DLLModules.
The main menu says to restart Steam
    Steam kept an older Retrofit than its Workshop item has. Restart
    Steam; if that does not help, unsubscribe and subscribe again.

For anything else, send retrofit.log and retrofit.prev.log.


UNINSTALL
---------
Installed with the setup: run it again and click Uninstall.

Installed by hand: delete retrofit.dll and the folder Retrofit from
Release\DLLModules. Retrofit writes no other file anywhere.


FILES AND NETWORK
-----------------
Retrofit changes the game's code in memory, while the game runs. It
does not touch your saves or the game's files on disk.

It asks Steam for its Workshop item and for the skins other players
in your world wear, and downloads your subscriptions' pictures for the
MODS panel from Steam's image server; those requests carry the
picture's address and Retrofit's version, nothing about you. Players
with Retrofit in one world tell each other over Steam which skins they
wear, and nothing else.


CREDITS
-------
- Nothing Mod and Comeone (_uchstalker_) found that calling
  luaopen_jit on every new Lua state turns the JIT on, and
  SM-EnableJIT made it a mod. Retrofit does the same in its own code.
- SM-DLL-Injector by QuestionableM loads DLL mods into the game.
- Kop4eny wrote the speed-ups for big creations.
- FastPhysics by drake1ch showed that the game's solver can be
  replaced safely. Retrofit's solver and code are its own.
- Evge_шик helped with Retrofit's video:
  https://www.youtube.com/@ugashennniy


LICENCE
-------
Retrofit is free software under the GNU General Public License,
version 3 or later, and its source is at
https://github.com/Ribbonfire/Retrofit. THIRD_PARTY_NOTICES.txt
lists the licences of the third-party code in Retrofit and ends with
the full text of the GPL.
