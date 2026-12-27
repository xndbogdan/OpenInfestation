#!/usr/bin/env python3
"""Preview the Android RetroTouch layouts without a phone.

Reads android/assets/controls.json (the same file GameActivity loads) and
renders each layout to a PNG, optionally over a background screenshot. Button
shapes, positions, colours and labels follow the RetroTouch defaults used by
GameActivity; custom Lucide icons are shown by their action label so the
preview stays dependency-free beyond Pillow.
"""

from __future__ import annotations

import argparse
import json
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_MANIFEST = ROOT / "android" / "assets" / "controls.json"
DEFAULT_OUT = ROOT / ".tmp" / "controls-preview"
DEFAULT_SIZE = (2400, 1080)

# Shared look from GameActivity.colors(Color.rgb(border)).
FILL = (14, 20, 26)
TEXT = (232, 243, 248)
ICON = (230, 242, 247)
OPACITY = 0.58
BORDER_FRACTION = 0.055
ICON_BORDER_FRACTION = 0.07
DP_HEIGHT = 411.43  # Android dp height of the 2400x1080 reference phone.
# GameActivity.stickColors: knob, knob while held, ring border.
STICK_KNOB = (38, 68, 96)
STICK_OPACITY = 0.45
FONTS = (
    Path("C:/Windows/Fonts/segoeuib.ttf"),
    Path("C:/Windows/Fonts/arialbd.ttf"),
    Path("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"),
)


def load_font(size: int) -> ImageFont.FreeTypeFont:
    for path in FONTS:
        if path.exists():
            return ImageFont.truetype(str(path), max(8, int(round(size))))
    return ImageFont.load_default()


def background(size: tuple[int, int], path: Path | None) -> Image.Image:
    if path is not None:
        image = Image.open(path).convert("RGB")
        if image.size != size:
            image = image.resize(size, Image.Resampling.LANCZOS)
        return image
    width, height = size
    image = Image.new("RGB", size, (22, 31, 42))
    draw = ImageDraw.Draw(image)
    for y in range(height):
        shade = 26 + int(22 * y / max(1, height - 1))
        draw.line((0, y, width, y), fill=(shade, shade + 8, shade + 16))
    return image


def arrow_points(direction: str, cx: float, cy: float, diameter: float) -> list[tuple[float, float]]:
    """The built-in filled ARROW_* triangle, at RetroTouch's 0.55 icon box."""
    half_w = 0.1604 * diameter
    half_h = 0.1375 * diameter
    if direction == "up":
        return [(cx, cy - half_h), (cx + half_w, cy + half_h), (cx - half_w, cy + half_h)]
    if direction == "down":
        return [(cx, cy + half_h), (cx + half_w, cy - half_h), (cx - half_w, cy - half_h)]
    if direction == "left":
        return [(cx - half_h, cy), (cx + half_h, cy - half_w), (cx + half_h, cy + half_w)]
    return [(cx + half_h, cy), (cx - half_h, cy - half_w), (cx - half_h, cy + half_w)]


def fit_font(draw: ImageDraw.ImageDraw, label: str, round_button: bool,
             width: float, height: float, size: tuple[int, int]) -> ImageFont.FreeTypeFont:
    dp = size[1] / DP_HEIGHT
    radius = width * 0.5 if round_button else 0.0
    if round_button:
        font_size = max(8 * dp, min(16 * dp, radius * 0.34))
        max_width, max_height = radius * 1.55, radius * 1.40
    else:
        font_size = max(8 * dp, min(16 * dp, height * 0.42))
        max_width, max_height = width * 0.84, height * 0.80
    while font_size > 6:
        font = load_font(font_size)
        lines = label.split("\n")
        box_width = 0.0
        box_height = 0.0
        for line in lines:
            box = draw.textbbox((0, 0), line, font=font)
            box_width = max(box_width, box[2] - box[0])
            box_height += box[3] - box[1]
        if len(lines) > 1:
            box_height += (len(lines) - 1) * font_size * 0.3
        if box_width <= max_width and box_height <= max_height:
            return font
        font_size *= 0.9
    return load_font(font_size)


def draw_stick(draw: ImageDraw.ImageDraw, control: dict, size: tuple[int, int]) -> None:
    width_px, height_px = size
    diameter = float(control["size"]) * min(width_px, height_px)
    radius = diameter * 0.5
    cx = float(control["x"]) * width_px
    cy = float(control["y"]) * height_px
    rgb = tuple(control.get("color", [120, 170, 225]))
    alpha = round(255 * STICK_OPACITY)
    knob_radius = radius * 0.42
    border = BORDER_FRACTION * knob_radius * 2.0
    base = tuple(round(channel * 0.30) for channel in STICK_KNOB)
    draw.ellipse((cx - radius, cy - radius, cx + radius, cy + radius),
                 fill=base + (round(alpha * 0.55),))
    inset = border * 0.5
    draw.ellipse((cx - radius + inset, cy - radius + inset,
                  cx + radius - inset, cy + radius - inset),
                 outline=rgb + (alpha,), width=max(1, round(border)))
    draw.ellipse((cx - knob_radius, cy - knob_radius, cx + knob_radius, cy + knob_radius),
                 fill=STICK_KNOB + (alpha,))
    draw.ellipse((cx - knob_radius + inset, cy - knob_radius + inset,
                  cx + knob_radius - inset, cy + knob_radius - inset),
                 outline=rgb + (alpha,), width=max(1, round(border)))


def draw_control(overlay: Image.Image, action: dict | None, control: dict,
                 size: tuple[int, int]) -> None:
    draw = ImageDraw.Draw(overlay)
    if control.get("type") == "stick":
        draw_stick(draw, control, size)
        return
    width_px, height_px = size
    diameter = float(control["size"]) * min(width_px, height_px)
    shape = control.get("shape", "round")
    aspect = float(control.get("aspect", 1.0))
    if shape == "capsule":
        box_w, box_h = diameter * aspect, diameter
        radius = box_h * 0.5
    else:
        box_w = box_h = diameter
        radius = diameter * 0.5
    cx = float(control["x"]) * width_px
    cy = float(control["y"]) * height_px
    rect = (cx - box_w * 0.5, cy - box_h * 0.5, cx + box_w * 0.5, cy + box_h * 0.5)
    border_rgb = tuple(action["color"])
    border = BORDER_FRACTION * min(box_w, box_h)
    alpha = round(255 * OPACITY)

    draw.rounded_rectangle(rect, radius=radius, fill=FILL + (alpha,))
    inset = border * 0.5
    draw.rounded_rectangle(
        (rect[0] + inset, rect[1] + inset, rect[2] - inset, rect[3] - inset),
        radius=max(0.0, radius - inset),
        outline=border_rgb + (alpha,),
        width=max(1, round(border)),
    )

    icon = action.get("icon")
    # RetroTouch labels a control from its registered action, not the layout's.
    label = action.get("label", control.get("label", ""))
    if icon in ("ARROW_UP", "ARROW_DOWN", "ARROW_LEFT", "ARROW_RIGHT"):
        direction = icon.rsplit("_", 1)[1].lower()
        draw.polygon(arrow_points(direction, cx, cy, diameter), fill=ICON + (alpha,))
        return
    round_button = shape == "round"
    font = fit_font(draw, label, round_button, box_w, box_h, size)
    if "\n" in label:
        draw.multiline_text((cx, cy), label, font=font, fill=TEXT + (alpha,),
                            anchor="mm", align="center", spacing=font.size * 0.3)
    else:
        draw.text((cx, cy), label, font=font, fill=TEXT + (alpha,), anchor="mm")


def render_layout(layout: dict, actions: dict, size: tuple[int, int],
                  bg_path: Path | None) -> Image.Image:
    image = background(size, bg_path)
    overlay = Image.new("RGBA", size, (0, 0, 0, 0))
    for control in layout["controls"]:
        action = None
        if control.get("type") != "stick":
            action = actions[control["action"]]
        draw_control(overlay, action, control, size)
    return Image.alpha_composite(image.convert("RGBA"), overlay).convert("RGB")


def parse_size(text: str) -> tuple[int, int]:
    parts = text.lower().split("x")
    if len(parts) != 2:
        raise argparse.ArgumentTypeError("size must look like 2400x1080")
    return int(parts[0]), int(parts[1])


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--manifest", type=Path, default=DEFAULT_MANIFEST,
                        help="controls JSON (default: android/assets/controls.json)")
    parser.add_argument("--out-dir", type=Path, default=DEFAULT_OUT,
                        help="output directory (default: .tmp/controls-preview)")
    parser.add_argument("--size", type=parse_size, default=DEFAULT_SIZE,
                        help="canvas size WxH for layouts without a background")
    parser.add_argument("--background", action="append", default=[],
                        metavar="LAYOUT=PATH",
                        help="use a screenshot as the background of one layout (repeatable)")
    parser.add_argument("--layout", action="append", default=[],
                        help="render only this layout (repeatable)")
    args = parser.parse_args()

    manifest = json.loads(args.manifest.read_text(encoding="utf-8"))
    actions = manifest["actions"]
    layouts = manifest["layouts"]
    backgrounds: dict[str, Path] = {}
    for item in args.background:
        if "=" not in item:
            parser.error(f"background must be LAYOUT=PATH, got {item!r}")
        name, path = item.split("=", 1)
        backgrounds[name] = Path(path)
    unknown = set(backgrounds) - set(layouts)
    if unknown:
        parser.error(f"unknown layout in --background: {', '.join(sorted(unknown))}")
    selected = args.layout or list(layouts)
    unknown = set(selected) - set(layouts)
    if unknown:
        parser.error(f"unknown layout: {', '.join(sorted(unknown))}")

    args.out_dir.mkdir(parents=True, exist_ok=True)
    for name in selected:
        bg_path = backgrounds.get(name)
        canvas_size = Image.open(bg_path).size if bg_path else args.size
        image = render_layout(layouts[name], actions, canvas_size, bg_path)
        output = args.out_dir / f"{name}.png"
        image.save(output)
        suffix = f" over {bg_path}" if bg_path else ""
        print(f"{name}: {output} ({canvas_size[0]}x{canvas_size[1]}{suffix})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
