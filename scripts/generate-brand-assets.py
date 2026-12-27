"""
MinPDF — Editorial Craft (Warm Ochre + Espresso Slate) Brand Asset Pipeline
Generates:
  1. 1024x1024 RGBA Master Icon (preserves MinLogo v2.0 alpha if already transparent RGBA)
  2. Web / PWA favicon & icon set (public/favicon-32x32.png, apple-touch-icon.png, icon-192/512.png, favicon.ico)
  3. Exact-spec 24-bit RGB Windows Installer BMPs for NSIS & WiX:
     - src-tauri/icons/installer/nsis-sidebar.bmp (164x314)
     - src-tauri/icons/installer/nsis-header.bmp  (150x57)
     - src-tauri/icons/installer/wix-dialog.bmp   (493x312)
     - src-tauri/icons/installer/wix-banner.bmp   (493x58)
"""

from __future__ import annotations

import sys
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent.parent
SRC_TAURI_ICONS = ROOT / "src-tauri" / "icons"
INSTALLER_DIR = SRC_TAURI_ICONS / "installer"
PUBLIC_DIR = ROOT / "public"
DEFAULT_SOURCE = SRC_TAURI_ICONS / "master-1024.png"

# Editorial Reading Craft — Espresso Slate Dark & Warm Ochre Palette
ESPRESSO_TL = (27, 22, 17)      # #1B1611
ESPRESSO_MID = (20, 18, 16)     # #141210
SLATE_BR = (18, 22, 29)         # #12161D
WARM_OCHRE = (212, 147, 62)     # #D4933E
MUTED_SLATE = (111, 132, 163)   # #6F84A3
WARM_IVORY = (244, 241, 236)    # #F4F1EC
CHROME_MUTED = (171, 164, 155)  # #ABA49B


def lerp_rgb(a: tuple[int, int, int], b: tuple[int, int, int], t: float) -> tuple[int, int, int]:
    t = max(0.0, min(1.0, t))
    return (
        int(a[0] + (b[0] - a[0]) * t),
        int(a[1] + (b[1] - a[1]) * t),
        int(a[2] + (b[2] - a[2]) * t),
    )


def load_master_icon(source_path: Path, size: int = 1024) -> Image.Image:
    raw = Image.open(source_path).convert("RGBA")
    if raw.size == (size, size):
        return raw
    w, h = raw.size
    side = min(w, h)
    left = (w - side) // 2
    top = (h - side) // 2
    return raw.crop((left, top, left + side, top + side)).resize(
        (size, size), Image.Resampling.LANCZOS
    )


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


def create_editorial_backdrop(width: int, height: int) -> Image.Image:
    """Generates a calm 2-tone diagonal Espresso Slate -> Muted Slate editorial wash."""
    img = Image.new("RGB", (width, height), ESPRESSO_MID)
    px = img.load()
    for y in range(height):
        ny = y / max(1, height - 1)
        for x in range(width):
            nx = x / max(1, width - 1)
            diag = (nx * 0.45 + ny * 0.55)
            if diag < 0.52:
                base = lerp_rgb(ESPRESSO_TL, ESPRESSO_MID, diag / 0.52)
            else:
                base = lerp_rgb(ESPRESSO_MID, SLATE_BR, (diag - 0.52) / 0.48)
            # Subtle warm ochre top-left wash & slate bottom-right wash
            w_ochre = max(0.0, 1.0 - (nx + ny) * 0.9) * 0.08
            w_slate = max(0.0, (nx + ny) * 0.6 - 0.35) * 0.075
            r = int(min(255, base[0] + WARM_OCHRE[0] * w_ochre + MUTED_SLATE[0] * w_slate))
            g = int(min(255, base[1] + WARM_OCHRE[1] * w_ochre + MUTED_SLATE[1] * w_slate))
            b = int(min(255, base[2] + WARM_OCHRE[2] * w_ochre + MUTED_SLATE[2] * w_slate))
            px[x, y] = (r, g, b)
    return img


def build_editorial_sidebar_panel(width: int, height: int, master_icon: Image.Image) -> Image.Image:
    panel = create_editorial_backdrop(width, height).convert("RGBA")

    # Quiet editorial hairline border frame
    icon_size = min(98, int(width * 0.60))
    icon_resized = master_icon.resize((icon_size, icon_size), Image.Resampling.LANCZOS)
    ix = (width - icon_size) // 2
    iy = int(height * 0.19)
    panel.alpha_composite(icon_resized, (ix, iy))

    draw = ImageDraw.Draw(panel, "RGBA")

    title_font = load_font(bold=True, size=21)
    sub_font = load_font(bold=False, size=9)
    tag_font = load_font(bold=False, size=9)

    title = "MinPDF"
    tb = draw.textbbox((0, 0), title, font=title_font)
    tw = tb[2] - tb[0]
    ty = iy + icon_size + 18
    draw.text(((width - tw) // 2, ty), title, font=title_font, fill=WARM_IVORY + (255,))

    sub = "EDITORIAL PDF STUDIO"
    sb = draw.textbbox((0, 0), sub, font=sub_font)
    sw = sb[2] - sb[0]
    draw.text(((width - sw) // 2, ty + 30), sub, font=sub_font, fill=WARM_OCHRE + (235,))

    bar_w = int(width * 0.42)
    bar_x = (width - bar_w) // 2
    draw.line([(bar_x, ty + 50), (bar_x + bar_w, ty + 50)], fill=WARM_OCHRE + (140,), width=1)

    footer = "Rust Native Core"
    fb = draw.textbbox((0, 0), footer, font=tag_font)
    fw = fb[2] - fb[0]
    draw.text(((width - fw) // 2, height - 28), footer, font=tag_font, fill=CHROME_MUTED + (210,))

    # 1px right-edge Warm Ochre -> Muted Slate editorial hairline
    for y in range(height):
        t = y / max(1, height - 1)
        c = lerp_rgb(WARM_OCHRE, MUTED_SLATE, t)
        draw.point((width - 1, y), fill=c + (220,))

    return panel.convert("RGB")


def generate_installer_bitmaps(master_icon: Image.Image) -> None:
    INSTALLER_DIR.mkdir(parents=True, exist_ok=True)

    # 1. NSIS Sidebar: 164 x 314 (24-bit RGB BMP)
    nsis_sidebar = build_editorial_sidebar_panel(164, 314, master_icon)
    nsis_sidebar.save(INSTALLER_DIR / "nsis-sidebar.bmp", format="BMP")

    # 2. NSIS Header: 150 x 57 (24-bit RGB BMP)
    nsis_header = create_editorial_backdrop(150, 57).convert("RGBA")
    icon_h = master_icon.resize((40, 40), Image.Resampling.LANCZOS)
    nsis_header.alpha_composite(icon_h, (10, 8))
    dh = ImageDraw.Draw(nsis_header)
    f_title = load_font(bold=True, size=15)
    f_sub = load_font(bold=False, size=8)
    dh.text((56, 12), "MinPDF", font=f_title, fill=WARM_IVORY + (255,))
    dh.text((57, 32), "EDITORIAL", font=f_sub, fill=WARM_OCHRE + (235,))
    for x in range(150):
        t = x / 149.0
        c = lerp_rgb(WARM_OCHRE, MUTED_SLATE, t)
        dh.point((x, 56), fill=c + (220,))
    nsis_header.convert("RGB").save(INSTALLER_DIR / "nsis-header.bmp", format="BMP")

    # 3. WiX Dialog: 493 x 312 (Left 164px Espresso panel, Right 329px clean #FFFFFF for black MSI text)
    wix_dialog = Image.new("RGB", (493, 312), (255, 255, 255))
    left_panel = build_editorial_sidebar_panel(164, 312, master_icon)
    wix_dialog.paste(left_panel, (0, 0))
    wix_dialog.save(INSTALLER_DIR / "wix-dialog.bmp", format="BMP")

    # 4. WiX Banner: 493 x 58 (Clean #FFFFFF left for dark WiX header text, Espresso emblem tile on right)
    wix_banner = Image.new("RGBA", (493, 58), (255, 255, 255, 255))
    right_tile = create_editorial_backdrop(66, 57).convert("RGBA")
    tile_icon = master_icon.resize((42, 42), Image.Resampling.LANCZOS)
    right_tile.alpha_composite(tile_icon, (12, 7))
    wix_banner.alpha_composite(right_tile, (493 - 66, 0))
    db = ImageDraw.Draw(wix_banner)
    for x in range(493):
        t = x / 492.0
        c = lerp_rgb(MUTED_SLATE, WARM_OCHRE, t)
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
    installer_only = "--installer-only" in sys.argv
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    source = Path(args[0]) if args else DEFAULT_SOURCE
    if not source.exists():
        print(f"ERROR: Source master image not found: {source}", file=sys.stderr)
        return 1

    print(f"Building Editorial Craft brand assets from: {source}")
    master = load_master_icon(source, size=1024)
    if not installer_only:
        master_out = SRC_TAURI_ICONS / "master-1024.png"
        if source.resolve() != master_out.resolve():
            master.save(master_out, format="PNG", optimize=True)
            print(f"  -> {master_out} ({master.size}, {master.mode})")
        generate_web_and_pwa_icons(master)
        print("  -> Exported Web/PWA icons & favicons in public/")

    generate_installer_bitmaps(master)
    print("  -> Exported 4 Windows NSIS/WiX 24-bit RGB BMPs in src-tauri/icons/installer/")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
