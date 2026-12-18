# Making a skin for Retrofit

A skin is a Steam Workshop item of your own that adds outfit pieces to Scrap Mechanic's character menu: a hat, a
jacket, boots, anything that has a slot there. Players who have Retrofit and subscribe to your item can pick the
pieces and wear them, and other players with Retrofit see them worn. Everyone else sees the vanilla item the player
picked under your piece, so nobody sees a broken character.

This guide covers the files, the rules Retrofit checks them by, and how to test an item before you publish it.

## What players see

A piece shows up in the character menu in its slot, with your icon and name. It is framed in blue when worn.

Pieces go over a vanilla pick, and the pick stays underneath. A player without Retrofit sees that vanilla item. If
nothing is under the piece, they see your piece's template (below).

Every slot can wear a piece from a different skin item. When a character wears more than five items at once, other
players see the sixth and later ones a moment late, once their Retrofit has asked the wearer's.

A player with Retrofit who is not subscribed to your item still sees your pieces on someone else. Steam downloads the
item for them by itself, usually within seconds. This works for an item of up to 128 MB that Steam shows to everyone,
and for up to 128 MB of one player's skins together. Past that, or with `seen_skins=0`, they see the vanilla item. The
smaller your item, the sooner they see it.

Subscribing during a session takes effect at the next start of the game, as with other Workshop content.

Under SM RTX, pieces show only with the builds Retrofit was checked against, Beta 3, 3.5 and 3.75. Under any other
build the pieces are missing, and a character wearing them shows a floating head.

## The item folder

```
<your item>/
  description.json      the game's own file for a Workshop item (the Mod Tool writes it)
  retrofit_skin.json    makes the item a skin: the list of pieces
  helmet.rend           one rend per piece (and one more for a male version, if you make one)
  helmet.dae            the mesh
  helmet_dif.tga        textures
  helmet_asg.tga
  helmet_nor.tga
  icons/helmet.png      the menu tile
```

Any layout inside the folder is fine. Every path is written relative to the item's root, with forward slashes.

`description.json` gives the item's `localId`. Retrofit reads it as written, and your rends refer to your own files
through it (see [Rends](#rends)).

## retrofit_skin.json

```json
{
  "version": 1,
  "pieces": [
    {
      "slot": "hat",
      "name": "Brass helmet",
      "names": { "German": "Messinghelm" },
      "female": "helmet.rend",
      "male": "helmet_male.rend",
      "icon": "icons/helmet.png",
      "template": "char_female_outfit_golf_hat.rend"
    }
  ]
}
```

| Field      | Required | What it is |
|------------|----------|------------|
| `version`  | yes      | `1`. |
| `pieces`   | yes      | 1 to 16 pieces. |
| `slot`     | yes      | `hair`, `facial_hair`, `torso`, `gloves`, `shoes`, `legs`, `hat` or `backpack`. Faces cannot be skinned. |
| `name`     | yes      | The English name under the tile, 1 to 40 characters, one line. |
| `names`    | no       | The name in other languages, keyed by the game's language folder name (`German`, `Brazilian`, ...); up to 32. |
| `female`   | yes      | The rend a female character wears. |
| `male`     | no       | The rend a male character wears. Without one, a male character wears the template. |
| `icon`     | yes      | The menu tile, a square PNG of 64 to 512 pixels a side. |
| `template` | yes      | The file name of the rend the vanilla item your piece copies gives a female character, such as `char_female_outfit_golf_hat.rend`. |

### The template

The template is the vanilla item your piece stands in for. It must be an item of your piece's slot. Your piece takes
over its preview angle in the menu and its rules about the other slots, so a hat whose template hides the hair hides
the hair too. Choose a template that behaves the way your piece should. It is also what a player without Retrofit sees
when nothing is under your piece.

Most vanilla items give a female character a `char_female_` rend. Many items that both bodies wear, most backpacks
among them, have one `char_shared_` rend. Facial hair and a few hair styles give a female character the `char_male_`
rend. Many of the rends are in the game folder under `Data/Character/` and `Survival/Character/`, and the rest are
packed in the game's own files. The template needs only the file name.

### Mistakes and later versions

Retrofit passes over a field it does not know, with a remark, so a file written for a later version still loads. A
piece with a mistake is left out and named, and the others still load.

### Do not reorder published pieces

A piece's place in the list is part of its identity. Saved characters and other players' games name your pieces by
it. Add new pieces at the end. To retire a piece, leave its entry where it is.

## Rends

A rend is the game's JSON for one wearable mesh: the mesh, then the textures for each of its materials. Write your
own files as `$CONTENT_<localId>/<path>`, with the `localId` exactly as `description.json` has it:

```json
{
  "lodList": [
    {
      "mesh": "$CONTENT_0a1b2c3d-4e5f-6789-abcd-ef0123456789/helmet.dae",
      "subMeshMap": {
        "helmet": {
          "material": "DifAsgNor",
          "textureList": [
            "$CONTENT_0a1b2c3d-4e5f-6789-abcd-ef0123456789/helmet_dif.tga",
            "$CONTENT_0a1b2c3d-4e5f-6789-abcd-ef0123456789/helmet_asg.tga",
            "$CONTENT_0a1b2c3d-4e5f-6789-abcd-ef0123456789/helmet_nor.tga"
          ]
        }
      }
    }
  ]
}
```

A `subMeshMap` key is the name of a material in your mesh. A `subMeshList`, matched by order, works too.

Your own files can be `.dae` meshes and `.tga`, `.dds` or `.png` textures. You can also use the game's files under
`$GAME_DATA/`, `$SURVIVAL_DATA/`, `$CUSTOMIZATION_DATA/` and `$CHALLENGE_DATA/`, the folders vanilla character rends
use. Files of other mods, other variables and paths without a variable are refused, and so is any path that leaves
its folder.

Use `$CUSTOMIZATION_DATA/` for textures only. Its files are packed inside the game, and the game draws nothing for a
skin whose mesh comes from there, so Retrofit leaves such a piece out. The game meshes you can reuse are the `.dae`
files under `Data/Character/` (`$GAME_DATA/Character/`) and `Survival/Character/` (`$SURVIVAL_DATA/Character/`).

Most vanilla pieces use the material `DifAsgNor` with three textures: colour (dif), the asg map and the normal map.
The game's materials are listed in `Data/Render/Materials/character_materials.json` in the game folder.

## Meshes

The game loads meshes through its own copy of Assimp, and Collada (`.dae`) is the format Retrofit accepts.

### Skeleton

A piece that moves with the body is skinned to the game's character skeleton, bound in the T-pose. The game binds
joints by name, so their order does not matter. The bind pose is in the game folder at
`Data/Character/Char_Male/Animations/Animationrefs/aniref_char_male_tpose.dae`, and the female bind pose matches it.
`Data/Character/Char_Classic/` holds whole vanilla meshes to compare against.

### Vertices

Keep each material's part under about 59,000 vertices. The game indexes a part with 16 bits, and its compile adds
roughly 10 %. Past 65,535 the part splits and its bone weights come out wrong.

### Back faces

Back faces are culled, so a surface seen from behind is invisible. Cuffs, collars and hems need an inside.

### Budgets

Vanilla pieces have about 500 to 3,200 triangles and 1024-pixel textures:

| Piece | Triangles | Textures |
| --- | --- | --- |
| Hats | 500 to 2,450 | 1024 px |
| Jackets | 1,700 to 3,200 | 1024 px |
| Shoes | 850 to 1,900 | 512 px |

More is allowed within the [limits](#limits), but every player who sees your piece pays for it.

### Exporting from Blender

Blender 5.0 dropped its built-in Collada exporter. Blender 4.5 LTS is the last release that has it, and add-ons bring
it back to 5.x. No Blender exporter has been tried against the game yet, so check the result in the game.

## Icons

A square PNG, 64 to 512 pixels a side, at most 1 MB. The menu draws it in a tile like the vanilla icons, so a piece
rendered from the front on a transparent background fits in best.

## Limits

| What | Limit |
|------|-------|
| Pieces per item | 16 |
| `retrofit_skin.json`, `description.json` | 64 KB each |
| A rend | 256 KB |
| A mesh | 32 MB |
| A texture | 32 MB, 4096 px a side, one picture in the file, a TGA without a palette |
| An icon | 1 MB, square, 64 to 512 px |
| Different files an item's pieces use | 256 |
| Their bytes together | 256 MB (for players not subscribed, 128 MB for all the items one player wears) |
| Their textures' pixels together | 67 million: 4 textures of 4096 x 4096, or 64 of 1024 x 1024 |

A texture's contents must match its file name: a PNG renamed to `.tga` is refused.

An item with more than 16 pieces, or with a `retrofit_skin.json` or `description.json` over its size, is refused
whole. A piece whose own files would take the item past a limit is left out, and the log gives the reason.

## Checking an item before you publish it

`retrofit-skin-check` runs the same checks Retrofit runs on a Workshop item when the game starts. Build it from
Retrofit's source with [Rust](https://rustup.rs), in the folder that holds `Cargo.toml`:

```
cargo run --release -p retrofit_skins --bin retrofit-skin-check -- <item folder> [--item <Workshop id>]
```

It lists each piece that will load, with its files and the uuid it gets. Then it lists every remark: a piece left out
and why, a field passed over. Before the item has a Workshop id, the uuids are shown for id 0.

| Exit code | Meaning |
| --- | --- |
| 0 | Retrofit loads the item |
| 1 | the item is refused, or is not a skin |
| 2 | the arguments are wrong, or the path is not a folder |

Some things only the game can check: that each template is an item of its piece's slot, and that the game files your
rends name exist.

Without the tool, put the item's folder where Steam keeps the game's Workshop items, start the game and read the
`skins:` lines of `retrofit.log`. They say the same.

## Trying an item in the game before you publish it

Retrofit also reads skins from `Release/DLLModules/Retrofit/skins_dev/` in the game folder. Nothing you publish goes
there. Copy your item's folder in under a number of your own choosing instead of a Workshop id, such as
`skins_dev/1001/`. Use digits only, not starting with 0.

Start the game and your pieces are in the character menu. The log says what was loaded or left out. Changes take
effect at the next start.

Saved characters name a piece by the number of the folder it came from, so a piece worn from `skins_dev/1001` is a
different piece from the published one. If you are also subscribed to your own item, the menu shows the copy in
`skins_dev`, which has the same `localId`.

## When a skin crashes the game

Retrofit cannot make the game's mesh loader safe. If the game ends while it is loading a piece of your item, Retrofit
notes that, and at the next start your item is left out for that player. `retrofit.log` in
`Release/DLLModules/Retrofit/` says so.

The item comes back once its files change, which means an update you publish. It also comes back when the player
deletes its line from `skins-quarantine.txt` in the same folder. For a player who is not subscribed to the item, only
deleting the line brings it back.
