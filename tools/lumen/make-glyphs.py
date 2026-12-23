#!/usr/bin/env python3
"""Rebuild glyphs.js: the pictures offered for action buttons.

    uv run --with fonttools --with brotli tools/lumen/make-glyphs.py glyphnames.json

glyphnames.json is https://github.com/ryanoasis/nerd-fonts/raw/v3.5.1/glyphnames.json.
The outlines come from the Nerd Font Lumen already ships, drawn to a 24-unit
box, so a phone needs no icon font to show a few of them.
"""
import json, pathlib, sys
from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont

GROUPS = {
    "Fighting": "sword sword_cross khanda knife_military spear mace axe axe_battle bow_arrow arrow_projectile arrow_projectile_multiple hammer fa:hand_fist karate kabaddi boomerang bomb target crosshairs skull skull_crossbones fencing",
    "Defence": "shield shield_half_full shield_cross shield_sword shield_crown shield_sun shield_moon wall run_fast",
    "Magic": "magic_staff wizard_hat fa:wand_magic crystal_ball auto_fix creation fire snowflake flash water weather_lightning weather_tornado weather_hurricane weather_windy weather_night white_balance_sunny moon_waning_crescent star_four_points meteor earth atom pentagram yin_yang infinity eye brain ghost",
    "Health": "heart heart_pulse heart_broken medical_bag bandage pill flask flask_round_bottom bottle_tonic bottle_tonic_plus bottle_tonic_skull blood_bag bone tooth_outline virus biohazard sleep bed meditation yoga",
    "Creatures": "fa:dragon bat snake spider spider_web bird owl cat dog_side rabbit horse_variant bee bug fish turtle paw alien robot emoticon_devil",
    "Travel": "walk run hiking stairs_up stairs_down ladder door_open door_closed gate castle fa:dungeon home tent campfire church bridge ship_wheel sail_boat ferry anchor map map_marker compass compass_rose sign_direction flag shoe_print foot_print horseshoe",
    "Items": "treasure_chest sack bag_personal cash hand_coin gold diamond_stone ring crown key lock lock_open basket cart scale_balance fa:scroll book_open_variant feather script_text candle coach_lamp torch hook pickaxe shovel anvil hammer_wrench tools leaf flower mushroom pine_tree food_drumstick bread_slice glass_mug_variant cup dice_d20 cards_playing",
    "People": "account account_group hand_back_right handshake hand_wave hand_heart chat bullhorn thought_bubble ear_hearing drama_masks music violin guitar_acoustic bugle bell trophy podium_gold cross",
    "Signs": "play pause stop refresh repeat timer_sand clock magnify eye_off plus_thick minus_thick close_thick check_bold help alert flag_checkered cog lightning_bolt_circle arrow_up_bold arrow_down_bold arrow_left_bold arrow_right_bold",
}
HERE = pathlib.Path(__file__).resolve().parents[2] / "src/frontend/web/assets/lumen"
SIZE = 21


def outline(font, glyphs, name):
    bounds = BoundsPen(glyphs)
    glyphs[name].draw(bounds)
    x0, y0, x1, y1 = bounds.bounds
    scale = SIZE / max(x1 - x0, y1 - y0)
    pen = SVGPathPen(glyphs, ntos=lambda n: f"{round(n, 1):g}")
    glyphs[name].draw(TransformPen(pen, (scale, 0, 0, -scale, 12 - scale * (x0 + x1) / 2, 12 + scale * (y0 + y1) / 2)))
    return pen.getCommands()


def main():
    codes = json.loads(pathlib.Path(sys.argv[1]).read_text())
    font = TTFont(HERE / "fonts/0xproto-icons.woff2")
    glyphs, cmap = font.getGlyphSet(), font.getBestCmap()
    lines, missing = [], []
    for group, names in GROUPS.items():
        lines.append(f"  {json.dumps(group)}: {{")
        for full in names.split():
            family, _, name = full.rpartition(":")
            entry = codes.get(f"{family or 'md'}-{name}")
            code = entry and int(entry["code"], 16)
            if code not in cmap:
                missing.append(full)
                continue
            lines.append(f"    {json.dumps(name)}: {json.dumps(outline(font, glyphs, cmap[code]))},")
        lines.append("  },")
    (HERE / "glyphs.js").write_text(
        "/**\n * Pictures for action buttons, by group: filled outlines on a 24-unit grid.\n"
        " * Made by tools/lumen/make-glyphs.py; don't edit. From Material Design Icons\n"
        " * (Pictogrammers, Apache 2.0), and hand_fist, wand_magic, dragon,\n"
        " * dungeon and scroll from Font Awesome Free (Fonticons, CC BY 4.0), resized.\n"
        " * See fonts/0xProto-NerdFont-README.md.\n */\n"
        "export const GLYPH_GROUPS = Object.freeze({\n" + "\n".join(lines) + "\n});\n")
    print("missing:", " ".join(missing) or "none")


main()
