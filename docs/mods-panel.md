# The MODS panel

Retrofit puts a MODS button on the main menu where EXIT GAME was, and EXIT GAME moves one step down. While an update
can be tried again, RETRY UPDATE sits under MODS (see [RETRY UPDATE](settings.md#retry-update)).

MODS opens a panel from the right with two sections: RETROFIT, Retrofit's three parts, and WORKSHOP, your Steam
Workshop subscriptions, newest first.

## Finding things

The mouse wheel scrolls the list, and the search field filters both sections by name. The WORKSHOP button beside it
opens the game's Workshop in the Steam overlay.

The SHOW menu hides either section and sorts the subscriptions by subscription date, last update, popularity, rating
or name. A dot on its button means the view is not the default. When Steam gives no list, RETRY asks again.

ESC closes the SHOW menu first, then the panel. CLOSE does the same.

## Retrofit's parts

Each part has a card with an On/Off switch: Optimization, Outfit, and Maps and Editors. Off leaves nothing of the
part, its rows in the game's options included. A change takes effect at the next start, and until then the card says
ON AFTER RESTART or OFF AFTER RESTART. DEFAULT turns every part back on. The switches are saved in `retrofit.ini`
(`optimization`, `outfit`, `maps`).

The Outfit card also shows or hides community skins on every character at once, like the "Community Skins
(Retrofit)" row on the Display page.

## Workshop items

An item's card shows its author, dates, size, rating and description. LIKE and DISLIKE vote on it. OPEN IN WORKSHOP
opens its page in the Steam overlay, or asks you to turn the overlay on.

UNSUBSCRIBE asks once more: only CONFIRM UNSUBSCRIBE unsubscribes. Steam removes the files when the game quits.

Rows and cards show each item's preview picture. Retrofit downloads each one once and keeps it in
`DLLModules\Retrofit\pictures`; past 128 MB, the ones unused the longest are deleted at a start.

`-noretrofit` and `enabled=0` leave the button out along with everything else.
