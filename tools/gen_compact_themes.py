"""Generate the compact Claude Code themes in src/themes.

Every visible layer is emitted twice, for dark and light taskbars, because
layer colours are static. Run: python tools/gen_compact_themes.py
"""

import json
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "src" / "themes"

PALETTE = {
    "dark": {
        "text": "#F0F0F0FF", "dim": "#A0A0A0FF", "track": "#FFFFFF2E", "chip": "#FFFFFF14",
        "divider": "#505050FF",
        "low": "#4493F8FF", "mid": "#D29922FF", "high": "#F85149FF",
        "low_t": "#79C0FFFF", "mid_t": "#E3B341FF", "high_t": "#FF7B72FF",
        "s1": "#8B949EFF", "s2": "#7EE787FF", "s3": "#E3B341FF", "s4": "#FF7B72FF",
    },
    "light": {
        "text": "#1A1A1AFF", "dim": "#5A5A5AFF", "track": "#0000001F", "chip": "#0000000F",
        "divider": "#C8C8C8FF",
        "low": "#0969DAFF", "mid": "#BF8700FF", "high": "#CF222EFF",
        "low_t": "#0969DAFF", "mid_t": "#9A6700FF", "high_t": "#CF222EFF",
        "s1": "#6E7781FF", "s2": "#1A7F37FF", "s3": "#9A6700FF", "s4": "#CF222EFF",
    },
}
MODES = {"dark": "system.dark", "light": "!system.dark"}
LEVELS = {
    "low": "{p} < 50",
    "mid": "{p} >= 50 && {p} < 80",
    "high": "{p} >= 80",
}
WINDOWS = {"5h": "claude.session", "7d": "claude.weekly"}


class Theme:
    def __init__(self, theme_id, name, width):
        self.id, self.name, self.width = theme_id, name, width
        self.layers = []

    def add(self, layer_id, x, y, w, h, render="1", content=None, background=None,
            parent=None, radius="0"):
        for mode, condition in MODES.items():
            colours = PALETTE[mode]
            layer = {
                "id": f"{layer_id}-{mode}",
                "name": f"{layer_id} {mode}",
                "render": f"({condition}) && ({render})",
                "x": str(x), "y": str(y), "width": str(w), "height": str(h),
                "corner_radius": str(radius),
            }
            if parent:
                layer["parent"] = f"{parent}-{mode}"
            if content:
                layer["content"] = content(colours)
            if background:
                layer["background"] = {"type": "colour", "colour": {"color": colours[background]}}
            self.layers.append(layer)

    def text(self, layer_id, x, y, w, h, template, colour="text", size=12,
             weight="medium", align="left", render="1", font="Segoe UI"):
        icon = font == "Segoe Fluent Icons"
        self.add(layer_id, x, y, w, h, render, lambda c: {
            "type": "text", "template": template, "font_family": font,
            "font_size": str(size), "weight": weight,
            "rendering": "antialiased" if icon else "clear_type", "contrast": "1",
            "align": align, "color": {"color": c[colour]},
        })

    def status_icon(self, layer_id, x, y, w=14, h=16, size=11):
        for level in range(1, 5):
            self.text(f"{layer_id}-{level}", x, y, w, h, "{cc.focus.icon}", f"s{level}",
                      size, "regular", "center", f"cc.focus.status == {level}",
                      "Segoe Fluent Icons")

    def usage_value(self, layer_id, window, x, y, w, h, size=12, align="left"):
        """`74% · 30m`, coloured by how much of the window is used."""
        prefix = WINDOWS[window]
        for level, rule in LEVELS.items():
            self.text(f"{layer_id}-{level}", x, y, w, h, "{%s.display:usage_line}" % prefix,
                      f"{level}_t", size, "medium", align,
                      rule.format(p=f"{prefix}.percentage"))

    def usage_bar(self, layer_id, window, x, y, w, h=4):
        prefix = WINDOWS[window]
        for level, rule in LEVELS.items():
            self.add(f"{layer_id}-{level}", x, y, w, h, rule.format(p=f"{prefix}.percentage"),
                     lambda c, level=level: {
                         "type": "progress", "value": f"{prefix}.display",
                         "direction": "left_to_right", "fill": {"color": c[level]},
                         "track": {"color": c["track"]}, "corner_radius": "2",
                         "segments": 0, "segment_gap": "0",
                     })

    def divider(self, layer_id, x, y=11, h=24):
        self.add(layer_id, x, y, 1, h, background="divider")

    def write(self):
        theme = {
            "schema_version": 1,
            "id": self.id,
            "name": self.name,
            "surfaces": [{
                "id": "main",
                "name": self.name,
                "tooltip": "usage_summary",
                "render": "1",
                "visibility": "100",
                "placement": {
                    "reference": {"region": "system_tray", "display": 0},
                    "nest": "taskbar", "horizontal": "left", "vertical": "bottom",
                    "surface_horizontal": "right", "surface_vertical": "bottom",
                    "offset_x": -6, "offset_y": 0,
                },
                "width": str(self.width),
                "height": "46",
                "background": {"type": "none"},
                "border": None,
                "mouse_events": {
                    "double_click": "open_task(0)",
                    "right_click": "show_context_menu(\"classic-v1\")",
                },
                "corner_radius": "0",
                "layout": "freeform",
                "align": "start",
                "gap": "0",
                "content": {"type": "none"},
                "children": self.layers,
            }],
        }
        path = OUT / f"{self.id}.json"
        path.write_text(json.dumps(theme, indent=2) + "\n", encoding="utf-8")
        print(f"{path.name}: {len(self.layers)} layers")


def pulse():
    """Two lines: what the focused session is doing, then limits and tokens."""
    t = Theme("claude-pulse", "Claude Pulse", 312)
    t.status_icon("icon", 0, 4)
    t.text("step", 17, 4, 295, 17, "{cc.focus.project} · {cc.focus.step}")
    t.text("l5", 0, 25, 16, 15, "5h", "dim", 11)
    t.usage_value("v5", "5h", 17, 25, 68, 15, 11)
    t.text("l7", 88, 25, 16, 15, "7d", "dim", 11)
    t.usage_value("v7", "7d", 105, 25, 68, 15, 11)
    t.text("tok", 176, 25, 136, 15, "{cc.focus.ctx} ctx · {cc.focus.out} out", "dim", 11,
           "regular")
    return t


def mini_bars():
    """Smallest: two limit bars and the focused session's status and context."""
    t = Theme("claude-mini-bars", "Claude Mini Bars", 176)
    for row, (window, y) in enumerate((("5h", 6), ("7d", 25))):
        t.text(f"l{window}", 0, y, 16, 15, window, "dim", 11)
        t.usage_bar(f"b{window}", window, 19, y + 6, 54)
        t.usage_value(f"v{window}", window, 77, y, 66, 15, 11)
    t.divider("div", 145)
    t.status_icon("icon", 149, 5, 27, 18, 12)
    t.text("ctx", 149, 25, 27, 15, "{cc.focus.ctx}", "dim", 9, "regular", "center",
           "cc.active")
    return t


def ticker():
    """One centred line with everything, for wide taskbars."""
    t = Theme("claude-ticker", "Claude Ticker", 520)
    y, h = 14, 18
    t.status_icon("icon", 0, y + 1)
    t.text("step", 17, y, 222, h, "{cc.focus.project}: {cc.focus.step}")
    t.divider("d1", 244)
    t.text("l5", 252, y, 16, h, "5h", "dim")
    t.usage_value("v5", "5h", 270, y, 72, h)
    t.text("l7", 344, y, 16, h, "7d", "dim")
    t.usage_value("v7", "7d", 362, y, 72, h)
    t.divider("d2", 436)
    t.text("tok", 444, y, 76, h, "{cc.focus.ctx} ctx", "dim", 12, "regular")
    return t


def agent_deck():
    """Sessions and subagents first, limits as bars on the right."""
    t = Theme("claude-agent-deck", "Claude Agent Deck", 360)
    t.status_icon("icon", 0, 4)
    t.text("summary", 17, 4, 200, 17, "{cc.summary}")
    t.text("agent", 17, 25, 200, 15, "{cc.focus.agent}", "dim", 11, "regular",
           render="cc.focus.agents > 0")
    t.text("noagent", 17, 25, 200, 15,
           "{cc.focus.project} · {cc.focus.ctx} ctx · {cc.focus.out} out", "dim", 11,
           "regular", render="cc.focus.agents == 0")
    t.divider("div", 222)
    for window, y in (("5h", 6), ("7d", 25)):
        t.text(f"l{window}", 230, y, 16, 15, window, "dim", 11)
        t.usage_bar(f"b{window}", window, 249, y + 6, 40)
        t.usage_value(f"v{window}", window, 293, y, 67, 15, 11)
    return t


def focus_card():
    """A tinted card: step on top, both limits as bars with values below."""
    t = Theme("claude-focus-card", "Claude Focus Card", 268)
    t.add("card", 0, 3, 268, 40, background="chip", radius=6)
    t.status_icon("icon", 6, 6)
    t.text("step", 23, 6, 192, 16, "{cc.focus.step}")
    t.text("model", 216, 6, 46, 16, "{cc.focus.ctx}", "dim", 11, "regular", "right")
    for window, x in (("5h", 6), ("7d", 137)):
        t.text(f"l{window}", x, 25, 15, 15, window, "dim", 10)
        t.usage_bar(f"b{window}", window, x + 18, 31, 42)
        t.usage_value(f"v{window}", window, x + 64, 25, 62, 15, 10)
    return t


if __name__ == "__main__":
    for build in (pulse, mini_bars, ticker, agent_deck, focus_card):
        build().write()
