"""
MinPDF — Liquid Glass Obsidian Brand Asset Pipeline
Generates:
  1. 1024x1024 RGBA Squircle Master Icon with 1px-equivalent directional specular rim
  2. Web / PWA favicon & icon set (public/favicon-32x32.png, apple-touch-icon.png, icon-192/512.png, favicon.ico)
  3. Exact-spec 24-bit RGB Windows Installer BMPs for NSIS & WiX:
     - src-tauri/icons/installer/nsis-sidebar.bmp (164x314)
     - src-tauri/icons/installer/nsis-header.bmp  (150x57)
     - src-tauri/icons/installer/wix-dialog.bmp   (493x312)
     - src-tauri/icons/installer/wix-banner.bmp   (493x58)
"""

from __future__ import annotations

import math
import os
import sys
from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parent.parent
SRC_TAURI_ICONS = ROOT / "src-tauri" / "icons"
INSTALLER_DIR = SRC_TAURI_ICONS / "installer"
PUBLIC_DIR = ROOT / "public"
DEFAULT_SOURCE = SRC_TAURI_ICONS / "source-concept-b.jpg"

# Liquid Glass Obsidian Palette
OBSIDIAN_VOID = (5, 7, 13)
OBSIDIAN_DEEP = (10, 16, 32)
CYBER_CYAN = (34, 211, 238)
ELECTRIC_SAPPHIRE = (59, 130, 246)
PLATINUM_CHROME = (226, 232, 240)
MUTED_CHROME = (148, 163, 184)


def make_squircle_mask(size: int, margin_ratio: float = 0.045, exponent: float = 4.6) -> Image.Image:
    """Creates a smooth anti-aliased superellipse (macOS/Windows 11 squircle) alpha mask."""
    # Render at 2x then Lanczos downsample for crisp anti-aliasing
    hi = size * 2
    mask = Image.new("L", (hi, hi), 0)
    cx = cy = (hi - 1) / 2.0
    radius = hi * (0.5 - margin_ratio)
    inv_r = 1.0 / radius

    px = mask.load()
    for y in range(hi):
        dy = abs((y - cy) * inv_r)
        dy_p = dy**exponent
        for x in range(hi):
            dx = abs((x - cx) * inv_r)
            val = dx**exponent + dy_p
            if val <= 0.96:
                px[x, y] = 255
            elif val < 1.04:
                # Smooth edge feathering across ~1.5px
                t = (1.04 - val) / 0.08
                px[x, y] = int(max(0.0, min(1.0, t)) * 255)
    return mask.resize((size, size), Image.Resampling.LANCZOS)


def make_specular_rim(size: int, margin_ratio: float = 0.045, exponent: float = 4.6) -> Image.Image:
    """Renders a crisp directional Platinum Chrome -> Cyber Cyan -> Electric Sapphire specular rim."""
    hi = size * 2
    rim = Image.new("RGBA", (hi, hi), (0, 0, 0, 0))
    cx = cy = (hi - 1) / 2.0
    radius = hi * (0.5 - margin_ratio)
    inv_r = 1.0 / radius
    band_inner = 0.942
    band_outer = 1.005

    px = rim.load()
    for y in range(hi):
        dy = abs((y - cy) * inv_r)
        dy_p = dy**exponent
        ny = y / float(hi - 1)
        for x in range(hi):
            dx = abs((x - cx) * inv_r)
            val = dx**exponent + dy_p
            if band_inner <= val <= band_outer:
                # Triangular peak across the thin specular stroke
                mid = (band_inner + band_outer) * 0.5
                half = (band_outer - band_inner) * 0.5
                strength = max(0.0, 1.0 - abs(val - mid) / half)
                # Diagonal light direction (top-left platinum -> cyan -> sapphire -> bottom-right cyan)
                nx = x / float(hi - 1)
                t = (nx + ny) * 0.5
                if t < 0.28:
                    u = t / 0.28
                    c = tuple(int(PLATINUM_CHROME[i] * (1 - u) + CYBER_CYAN[i] * u) for i in range(3))
                    alpha = int(235 * strength)
                elif t < 0.62:
                    u = (t - 0.28) / 0.34
                    c = tuple(int(CYBER_CYAN[i] * (1 - u) + ELECTRIC_SAPPHIRE[i] * u) for i in range(3))
                    alpha = int(170 * strength)
                elif t < 0.82:
                    u = (t - 0.62) / 0.20
                    c = tuple(int(ELECTRIC_SAPPHIRE[i] * (1 - u) + CYBER_CYAN[i] * u) for i in range(3))
                    alpha = int(125 * strength)
                else:
                    c = CYBER_CYAN
                    alpha = int(185 * strength)
                px[x, y] = (c[0], c[1], c[2], alpha)
    return rim.resize((size, size), Image.Resampling.LANCZOS)


def build_master_squircle(source_path: Path, size: int = 1024) -> Image.Image:
    raw = Image.open(source_path).convert("RGBA")
    # Center square crop with slight 1.08x zoom so the sculptural M fills the squircle boldly
    w, h = raw.size
    side = min(w, h)
    crop_side = int(side / 1.08)
    left = (w - crop_side) // 2
    top = (h - crop_side) // 2
    cropped = raw.crop((left, top, left + crop_side, top + crop_side)).resize(
        (size, size), Image.Resampling.LANCZOS
    )

    mask = make_squircle_mask(size, margin_ratio=0.042, exponent=4.6)
    rim = make_specular_rim(size, margin_ratio=0.042, exponent=4.6)

    # Compose subtle ambient dark shadow behind squircle + clipped artwork + specular rim
    canvas = Image.new("RGBA", (size, size), (0, 0, 0, 0))

    # Subtle outer drop shadow inside the safe margin
    shadow = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    shadow_alpha = mask.point(lambda a: int(a * 0.45))
    shadow.paste((0, 0, 0, 255), (0, int(size * 0.012)), shadow_alpha)
    shadow = shadow.filter(ImageFilter.GaussianBlur(radius=size * 0.014))
    canvas = Image.alpha_composite(canvas, shadow)

    # Clipped artwork
    clipped = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    clipped.paste(cropped, (0, 0), mask)
    canvas = Image.alpha_composite(canvas, clipped)

    # Specular 1px-equivalent rim
    canvas = Image.alpha_composite(canvas, rim)
    return canvas


def load_font(bold: bool, size: int) -> ImageFont.FreeTypeFont | ImageFont.ImageFont:
    candidates = (
        [
            PUBLIC_DIR / "fonts" / "sans-bold.ttf",
            Path(r"C:\Windows\Fonts\segoeuib.ttf"),
            Path(r"C:\Windows\Fonts\arialbd.ttf"),
        ]
        if bold
        else [
            PUBLIC_DIR / "fonts" / "sans-regular.ttf",
            Path(r"C:\Windows\Fonts\segoeui.ttf"),
            Path(r"C:\Windows\Fonts\arial.ttf"),
        ]
    )
    for path in candidates:
        if path.exists():
            try:
                return ImageFont.truetype(str(path), size)
            except OSError:
                continue
    return ImageFont.load_default()


def create_obsidian_backdrop(width: int, height: int) -> Image.Image:
    """Generates a smooth Liquid Glass Obsidian backdrop with Cyber Cyan & Sapphire caustic glow."""
    img = Image.new("RGB", (width, height), OBSIDIAN_VOID)
    px = img.load()
    for y in range(height):
        ny = y / max(1, height - 1)
        for x in range(width):
            nx = x / max(1, width - 1)
            # Soft ambient radial cyan top-left & sapphire bottom-right
            d_cyan = math.hypot((nx - 0.35) * 1.1, (ny - 0.26) * 1.1)
            d_sapphire = math.hypot((nx - 0.72) * 1.1, (ny - 0.76) * 1.1)
            g_cyan = math.exp(-(d_cyan**2) / 0.32) * 0.24
            g_sapphire = math.exp(-(d_sapphire**2) / 0.40) * 0.22
            r = int(min(255, OBSIDIAN_VOID[0] + CYBER_CYAN[0] * g_cyan + ELECTRIC_SAPPHIRE[0] * g_sapphire))
            g = int(min(255, OBSIDIAN_VOID[1] + CYBER_CYAN[1] * g_cyan + ELECTRIC_SAPPHIRE[1] * g_sapphire))
            b = int(min(255, OBSIDIAN_VOID[2] + CYBER_CYAN[2] * g_cyan + ELECTRIC_SAPPHIRE[2] * g_sapphire))
            px[x, y] = (r, g, b)
    return img


def build_obsidian_sidebar_panel(width: int, height: int, master_icon: Image.Image) -> Image.Image:
    panel = create_obsidian_backdrop(width, height).convert("RGBA")

    # Ultra-subtle architectural glass grid drawn onto a separate RGBA overlay so alpha blends smoothly
    grid_overlay = Image.new("RGBA", (width, height), (0, 0, 0, 0))
    gdraw = ImageDraw.Draw(grid_overlay, "RGBA")
    for y in range(28, height, 28):
        gdraw.line([(0, y), (width, y)], fill=(226, 232, 240, 14), width=1)
    for x in range(28, width, 28):
        gdraw.line([(x, 0), (x, height)], fill=(226, 232, 240, 14), width=1)
    panel = Image.alpha_composite(panel, grid_overlay)

    # Subtle glass card frame around icon
    icon_size = min(104, int(width * 0.64))
    icon_resized = master_icon.resize((icon_size, icon_size), Image.Resampling.LANCZOS)
    ix = (width - icon_size) // 2
    iy = int(height * 0.19)
    panel.alpha_composite(icon_resized, (ix, iy))

    draw = ImageDraw.Draw(panel, "RGBA")

    # Brand typography
    title_font = load_font(bold=True, size=22)
    sub_font = load_font(bold=False, size=9)
    tag_font = load_font(bold=False, size=9)

    title = "MinPDF"
    tb = draw.textbbox((0, 0), title, font=title_font)
    tw = tb[2] - tb[0]
    ty = iy + icon_size + 18
    draw.text(((width - tw) // 2, ty), title, font=title_font, fill=PLATINUM_CHROME + (255,))

    sub = "LIQUID GLASS OBSIDIAN"
    sb = draw.textbbox((0, 0), sub, font=sub_font)
    sw = sb[2] - sb[0]
    draw.text(((width - sw) // 2, ty + 31), sub, font=sub_font, fill=CYBER_CYAN + (230,))

    # Specular horizontal divider pill
    bar_w = int(width * 0.44)
    bar_x = (width - bar_w) // 2
    draw.line([(bar_x, ty + 52), (bar_x + bar_w, ty + 52)], fill=ELECTRIC_SAPPHIRE + (165,), width=1)

    footer = "Pro PDF Studio"
    fb = draw.textbbox((0, 0), footer, font=tag_font)
    fw = fb[2] - fb[0]
    draw.text(((width - fw) // 2, height - 28), footer, font=tag_font, fill=MUTED_CHROME + (205,))

    # 1px right-edge specular Cyber Cyan accent line
    for y in range(height):
        t = y / max(1, height - 1)
        c = tuple(int(CYBER_CYAN[i] * (1 - t) + ELECTRIC_SAPPHIRE[i] * t) for i in range(3))
        draw.point((width - 1, y), fill=c + (230,))

    return panel.convert("RGB")


def generate_installer_bitmaps(master_icon: Image.Image) -> None:
    INSTALLER_DIR.mkdir(parents=True, exist_ok=True)

    # 1. NSIS Sidebar: 164 x 314 (24-bit RGB BMP)
    nsis_sidebar = build_obsidian_sidebar_panel(164, 314, master_icon)
    nsis_sidebar.save(INSTALLER_DIR / "nsis-sidebar.bmp", format="BMP")

    # 2. NSIS Header: 150 x 57 (24-bit RGB BMP)
    nsis_header = create_obsidian_backdrop(150, 57).convert("RGBA")
    icon_h = master_icon.resize((40, 40), Image.Resampling.LANCZOS)
    nsis_header.alpha_composite(icon_h, (10, 8))
    dh = ImageDraw.Draw(nsis_header)
    f_title = load_font(bold=True, size=16)
    f_sub = load_font(bold=False, size=9)
    dh.text((56, 12), "MinPDF", font=f_title, fill=PLATINUM_CHROME + (255,))
    dh.text((57, 32), "OBSIDIAN", font=f_sub, fill=CYBER_CYAN + (235,))
    # 1px specular bottom edge
    for x in range(150):
        t = x / 149.0
        c = tuple(int(CYBER_CYAN[i] * (1 - t) + ELECTRIC_SAPPHIRE[i] * t) for i in range(3))
        dh.point((x, 56), fill=c + (230,))
    nsis_header.convert("RGB").save(INSTALLER_DIR / "nsis-header.bmp", format="BMP")

    # 3. WiX Dialog: 493 x 312 (Left 164px Obsidian visual panel, Right 329px clean #FFFFFF for black MSI text)
    wix_dialog = Image.new("RGB", (493, 312), (255, 255, 255))
    left_panel = build_obsidian_sidebar_panel(164, 312, master_icon)
    wix_dialog.paste(left_panel, (0, 0))
    wix_dialog.save(INSTALLER_DIR / "wix-dialog.bmp", format="BMP")

    # 4. WiX Banner: 493 x 58 (Clean #FFFFFF left for dark WiX header text, Obsidian emblem tile on right)
    wix_banner = Image.new("RGBA", (493, 58), (255, 255, 255, 255))
    right_tile = create_obsidian_backdrop(66, 57).convert("RGBA")
    tile_icon = master_icon.resize((42, 42), Image.Resampling.LANCZOS)
    right_tile.alpha_composite(tile_icon, (12, 7))
    wix_banner.alpha_composite(right_tile, (493 - 66, 0))
    db = ImageDraw.Draw(wix_banner)
    # 1px Cyber Cyan -> Electric Sapphire bottom hairline across full banner
    for x in range(493):
        t = x / 492.0
        c = tuple(int(ELECTRIC_SAPPHIRE[i] * (1 - t) + CYBER_CYAN[i] * t) for i in range(3))
        db.point((x, 57), fill=c + (255,))
    wix_banner.convert("RGB").save(INSTALLER_DIR / "wix-banner.bmp", format="BMP")


def generate_web_and_pwa_icons(master_icon: Image.Image) -> None:
    PUBLIC_DIR.mkdir(parents=True, exist_ok=True)
    master_icon.resize((512, 512), Image.Resampling.LANCZOS).save(
        PUBLIC_DIR / "minpdf-logo-512.png", format="PNG", optimize=True
    )
    master_icon.resize((512, 512), Image.Resampling.LANCZOS).save(
        PUBLIC_DIR / "icon-512.png", format="PNG", optimize=True
    )
    master_icon.resize((192, 192), Image.Resampling.LANCZOS).save(
        PUBLIC_DIR / "icon-192.png", format="PNG", optimize=True
    )
    master_icon.resize((180, 180), Image.Resampling.LANCZOS).save(
        PUBLIC_DIR / "apple-touch-icon.png", format="PNG", optimize=True
    )
    master_icon.resize((32, 32), Image.Resampling.LANCZOS).save(
        PUBLIC_DIR / "favicon-32x32.png", format="PNG", optimize=True
    )
    master_icon.save(
        PUBLIC_DIR / "favicon.ico",
        format="ICO",
        sizes=[(16, 16), (24, 24), (32, 32), (48, 48)],
    )


def main() -> int:
    source = Path(sys.argv[1]) if len(sys.argv) > 1 else DEFAULT_SOURCE
    if not source.exists():
        print(f"ERROR: Source master image not found: {source}", file=sys.stderr)
        return 1

    print(f"Building Liquid Glass Obsidian squircle master from: {source}")
    master = build_master_squircle(source, size=1024)
    master_out = SRC_TAURI_ICONS / "master-1024.png"
    master.save(master_out, format="PNG", optimize=True)
    print(f"  -> {master_out} ({master.size}, {master.mode})")

    generate_web_and_pwa_icons(master)
    print("  -> Exported Web/PWA icons & favicons in public/")

    generate_installer_bitmaps(master)
    print("  -> Exported 4 Windows NSIS/WiX 24-bit RGB BMPs in src-tauri/icons/installer/")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
