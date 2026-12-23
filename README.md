# Block Info

A mod for [Horizon](https://github.com/horizon-rust/horizon) (Minecraft 26.3 in Rust) that shows a small box about
whatever the crosshair is on, like Jade or WAILA:

```
[icon]  Wheat Crops
        Growth: 57%
        [#########.......]
        Minecraft
```

- **Blocks**: name, icon, the tool they want with its tier (*Iron Pickaxe*), whether your held item harvests them,
  hardness, block states, coordinates, registry id and the mod they come from.
- **Crop growth**: how far a crop has grown, as a percentage and a bar, or *Mature*. Covers wheat, carrots, potatoes,
  beetroots, nether wart, sweet berries, cocoa, melon and pumpkin stems, torchflower and pitcher crops, saplings, and
  other mods' crops (anything in `#minecraft:crops` with an `age`).
- **Mobs**: name, spawn egg icon and health.

## Use

- **I** shows or hides the box. Set *Key* to *Hold to show* to see it only while the key is held.
- **O** opens the settings screen: every setting, every line on or off, and a live preview of the box.
- Both keys can be changed in **Options > Controls**.
- **Options > Mods > Block Info** has the common settings too.
- `/blockinfo` `[on|off|toggle]`, `menu`, `reload`, `reset` and `set <key> <value>`, for example
  `/blockinfo set color_tool #00FFAA`.

## Config

Everything lives in `config/block_info.cfg` in the game folder. It is written with its defaults and a comment per
setting the first time the mod runs. Edit it, then run `/blockinfo reload`. The settings screen, the page in
Options > Mods and `/blockinfo set` save to the same file. A file from version 1 is read as it is.

| Key | Values |
| --- | --- |
| `shown`, `mode` | `true`/`false`; `toggle` or `hold` |
| `position` | `top_center`, `top_left`, `top_right`, `bottom_left`, `bottom_right`, `crosshair` |
| `offset_x`, `offset_y` | GUI pixels added to the position |
| `scale` | 0.25 to 4 |
| `background` | `panel` (dark with a grey frame), `tooltip` (vanilla's frame), `flat`, `none` |
| `padding`, `line_gap`, `min_width` | GUI pixels |
| `show_icon`, `show_name`, `show_id`, `show_tool`, `show_tool_tier`, `show_harvestable`, `show_growth`, `show_hardness`, `show_states`, `show_coords`, `show_mod`, `show_entities`, `show_health` | which lines show |
| `text_shadow`, `hide_when_debug` | text shadow; hide while F3 is open |
| `color_background`, `color_border_top`, `color_border_bottom`, `color_name`, `color_label`, `color_tool`, `color_value`, `color_yes`, `color_no`, `color_info`, `color_mod`, `color_health`, `color_growth` | `#RRGGBB` or `#AARRGGBB` |
| `hidden` | ids never shown, comma separated; `mymod:*` hides a whole mod |

In a corner the box stacks with other mods' boxes and steps aside for F3.

## Install

Install it from the **Mods** page of the Horizon launcher, or download the `.hmod` from this repository's releases and
add it there. The launcher then builds the game with it.

## Multiplayer

The box works on any server and needs nothing installed there. It shows only the block or mob you are already looking
at within reach, never something behind a wall. Some servers may still disallow this kind of information, mob health
above all: check the server's rules first. *Entities* and *Entity health* can be turned off on their own.

## What it reads, writes and sends

- Reads the block or mob under the crosshair, the block's tags and properties and your held item. Mob health comes from
  the packets the server already sends the game; the mod only reads them.
- Reads and writes `config/block_info.cfg`. The game keeps the values of the page in Options > Mods in the mod's
  settings folder.
- Sends nothing, to the server or anywhere else. `/blockinfo` is run by the game itself.

## Build

With Horizon's `cargo horizon-mod` tool:

```sh
cargo horizon-mod build   # target/horizon-mod/block_info.hmod
cargo test                # the config, layout, command and packet logic
```

It uses only Horizon's mod API, no game internals.

## Tested

Built against Horizon `c666da0` (nightly-2026-12-20). The unit tests cover the config file, the box's layout, crop
growth, the command, the settings screen and page, and reading mob health from packets.
