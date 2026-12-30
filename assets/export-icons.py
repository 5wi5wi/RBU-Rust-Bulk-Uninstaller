"""Regenerate RBU production icons from the deployed v2 Foldline R SVG sources."""

from __future__ import annotations

import io
import re
import shutil
import struct
import subprocess
import tempfile
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[1]
ASSETS = ROOT / "assets"
MAIN_SVG = ASSETS / "rbu-icon.svg"
CUT_SVG = ASSETS / "rbu-icon-16.svg"
ICO_PATH = ASSETS / "rbu.ico"
VERIFY_PNG = ROOT / "design" / "logo-concepts" / "set-4" / "polished-v2" / "ico-verify.png"
EXPECTED_SIZES = (16, 24, 32, 48, 64, 256)
PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"


def edge_binary() -> Path:
    candidates = [
        Path(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"),
        Path(r"C:\Program Files\Microsoft\Edge\Application\msedge.exe"),
    ]
    for candidate in candidates:
        if candidate.is_file():
            return candidate
    found = shutil.which("msedge") or shutil.which("msedge.exe")
    if found:
        return Path(found)
    raise SystemExit("Microsoft Edge not found; cannot rasterize icon sources.")


def render_batch(jobs: list[tuple[Path, Path, int]]) -> None:
    """Render SVGs at exact pixel sizes in one Edge launch, as in polished-v2."""
    edge = edge_binary()
    cell = 512
    cols = min(4, len(jobs))
    rows = (len(jobs) + cols - 1) // cols
    cells: list[str] = []
    for index, (svg_path, _, size) in enumerate(jobs):
        row, col = divmod(index, cols)
        raw = svg_path.read_text(encoding="utf-8").replace("c1-", f"j{index}-c1-")
        raw = re.sub(r'width="\d+"', f'width="{size}"', raw, count=1)
        raw = re.sub(r'height="\d+"', f'height="{size}"', raw, count=1)
        cells.append(
            f'<div style="position:absolute;left:{col * cell}px;top:{row * cell}px;'
            f'width:{cell}px;height:{cell}px;overflow:hidden;">{raw}</div>'
        )
    html = (
        "<!doctype html><html><head><meta charset='utf-8'><style>"
        f"html,body{{margin:0;padding:0;background:transparent;width:{cols * cell}px;height:{rows * cell}px;overflow:hidden}}"
        "svg{display:block}*{box-sizing:border-box}</style></head><body>"
        + "".join(cells)
        + "</body></html>"
    )
    with tempfile.TemporaryDirectory(prefix="rbu-icon-edge-") as tmp:
        tmp_dir = Path(tmp)
        html_path = tmp_dir / "sprite.html"
        png_path = tmp_dir / "sprite.png"
        html_path.write_text(html, encoding="utf-8")
        cmd = [
            str(edge),
            "--headless=new",
            "--disable-gpu",
            "--hide-scrollbars",
            "--force-device-scale-factor=1",
            "--default-background-color=00000000",
            "--no-first-run",
            f"--user-data-dir={tmp_dir / 'edge-profile'}",
            f"--window-size={cols * cell + 100},{rows * cell + 200}",
            f"--screenshot={png_path}",
            html_path.as_uri(),
        ]
        result = subprocess.run(
            cmd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, timeout=180
        )
        if result.returncode != 0:
            lines = result.stderr.decode("utf-8", "replace").strip().splitlines()
            detail = lines[-1] if lines else f"exit code {result.returncode}"
            raise SystemExit(f"Edge rasterization failed: {detail}")
        with Image.open(png_path) as sheet:
            sheet = sheet.convert("RGBA")
            for index, (_, out_path, size) in enumerate(jobs):
                row, col = divmod(index, cols)
                crop = sheet.crop(
                    (col * cell, row * cell, col * cell + size, row * cell + size)
                )
                assert crop.mode == "RGBA" and crop.size == (size, size)
                assert crop.getchannel("A").getbbox() is not None
                out_path.parent.mkdir(parents=True, exist_ok=True)
                crop.save(out_path, format="PNG")


def pack_ico(frames: dict[int, bytes]) -> None:
    sizes = sorted(frames)
    assert tuple(sizes) == EXPECTED_SIZES
    header = struct.pack("<HHH", 0, 1, len(sizes))
    entries: list[bytes] = []
    offset = 6 + 16 * len(sizes)
    for size in sizes:
        data = frames[size]
        assert data[:8] == PNG_SIGNATURE
        dimension = 0 if size == 256 else size
        entries.append(
            struct.pack(
                "<BBBBHHII", dimension, dimension, 0, 0, 1, 32, len(data), offset
            )
        )
        offset += len(data)
    ICO_PATH.write_bytes(header + b"".join(entries) + b"".join(frames[s] for s in sizes))


def inspect_ico() -> list[dict]:
    raw = ICO_PATH.read_bytes()
    reserved, kind, count = struct.unpack_from("<HHH", raw, 0)
    assert reserved == 0 and kind == 1 and count == len(EXPECTED_SIZES)
    entries: list[dict] = []
    for index in range(count):
        width, height, _, _, planes, bit_count, length, offset = struct.unpack_from(
            "<BBBBHHII", raw, 6 + 16 * index
        )
        width = 256 if width == 0 else width
        height = 256 if height == 0 else height
        assert width == height and width in EXPECTED_SIZES
        assert planes == 1 and bit_count == 32
        assert offset + length <= len(raw)
        payload = raw[offset : offset + length]
        assert payload[:8] == PNG_SIGNATURE
        png_width, png_height, depth, color_type = struct.unpack(">IIBB", payload[16:26])
        assert png_width == width and png_height == height
        assert depth == 8 and color_type == 6
        with Image.open(io.BytesIO(payload)) as frame:
            frame.load()
            assert frame.mode == "RGBA" and frame.size == (width, height)
            alpha = frame.getchannel("A")
            bounds = alpha.getbbox()
            histogram = alpha.histogram()
            nonzero = width * height - histogram[0]
            assert bounds is not None and nonzero > 0
            entries.append(
                {
                    "width": width,
                    "height": height,
                    "planes": planes,
                    "bit_count": bit_count,
                    "png_depth": depth,
                    "png_color_type": color_type,
                    "alpha_bounds": bounds,
                    "alpha_pixels": nonzero,
                    "image": frame.copy(),
                }
            )
    assert {entry["width"] for entry in entries} == set(EXPECTED_SIZES)
    return entries


def load_font(size: int, bold: bool = False) -> ImageFont.FreeTypeFont | ImageFont.ImageFont:
    names = ("segoeuib.ttf", "arialbd.ttf") if bold else ("segoeui.ttf", "arial.ttf")
    fonts = Path(r"C:\Windows\Fonts")
    for name in names:
        path = fonts / name
        if path.is_file():
            try:
                return ImageFont.truetype(str(path), size)
            except OSError:
                pass
    return ImageFont.load_default()


def write_contact_sheet(entries: list[dict]) -> None:
    cell_w, cell_h, well, gap, margin, header = 300, 328, 272, 16, 24, 86
    cols, rows = 3, 2
    sheet_w = margin * 2 + cols * cell_w + (cols - 1) * gap
    sheet_h = header + margin + rows * cell_h + (rows - 1) * gap + margin
    sheet = Image.new("RGB", (sheet_w, sheet_h), (15, 23, 42))
    draw = ImageDraw.Draw(sheet)
    title_font = load_font(24, bold=True)
    subtitle_font = load_font(14)
    label_font = load_font(16)
    draw.text((margin, 16), "RBU - Foldline R v2: frames extracted from assets/rbu.ico", font=title_font, fill=(241, 245, 249))
    draw.text(
        (margin, 52),
        "Decoded from packed ICO payloads; smaller frames shown with nearest-neighbor scaling.",
        font=subtitle_font,
        fill=(148, 163, 184),
    )
    for index, entry in enumerate(sorted(entries, key=lambda item: -item["width"])):
        row, col = divmod(index, cols)
        x = margin + col * (cell_w + gap)
        y = header + row * (cell_h + gap)
        draw.rounded_rectangle(
            (x, y, x + cell_w - 1, y + cell_h - 1), radius=16, fill=(30, 41, 59)
        )
        well_x, well_y = x + 14, y + 14
        for checker_y in range(0, well, 16):
            for checker_x in range(0, well, 16):
                tile = ((checker_x // 16 + checker_y // 16) % 2) == 0
                color = (214, 223, 235) if tile else (236, 241, 247)
                draw.rectangle(
                    (
                        well_x + checker_x,
                        well_y + checker_y,
                        min(well_x + checker_x + 15, well_x + well - 1),
                        min(well_y + checker_y + 15, well_y + well - 1),
                    ),
                    fill=color,
                )
        size = entry["width"]
        scale = 256 // size
        scaled = entry["image"].resize(
            (size * scale, size * scale), Image.Resampling.NEAREST
        )
        px = well_x + (well - scaled.width) // 2
        py = well_y + (well - scaled.height) // 2
        sheet.paste(scaled, (px, py), scaled)
        draw.rectangle(
            (well_x - 1, well_y - 1, well_x + well, well_y + well),
            outline=(71, 85, 105),
            width=1,
        )
        label = f"{size} x {size} | 32-bit RGBA | {scale}x nearest"
        draw.text((x + cell_w // 2, y + well + 27), label, font=label_font, fill=(226, 232, 240), anchor="ma")
    VERIFY_PNG.parent.mkdir(parents=True, exist_ok=True)
    sheet.save(VERIFY_PNG, format="PNG")


def main() -> None:
    for source in (MAIN_SVG, CUT_SVG):
        if not source.is_file():
            raise SystemExit(f"Missing canonical SVG source: {source}")
    with tempfile.TemporaryDirectory(prefix="rbu-icon-export-") as tmp:
        frames_dir = Path(tmp)
        jobs = [
            (MAIN_SVG, frames_dir / "512.png", 512),
            (MAIN_SVG, frames_dir / "256.png", 256),
            (MAIN_SVG, frames_dir / "64.png", 64),
            (MAIN_SVG, frames_dir / "48.png", 48),
            (MAIN_SVG, frames_dir / "32.png", 32),
            (MAIN_SVG, frames_dir / "24.png", 24),
            (CUT_SVG, frames_dir / "16.png", 16),
        ]
        render_batch(jobs)
        for size in (512, 256, 64):
            shutil.copyfile(frames_dir / f"{size}.png", ASSETS / f"rbu-{size}.png")
        pack_ico({size: (frames_dir / f"{size}.png").read_bytes() for size in EXPECTED_SIZES})
    entries = inspect_ico()
    write_contact_sheet(entries)
    print(f"Wrote {ICO_PATH.relative_to(ROOT)}: {len(entries)} PNG-compressed RGBA frames")
    for entry in entries:
        print(
            f"  {entry['width']}x{entry['height']} directory={entry['bit_count']}-bit "
            f"png_depth={entry['png_depth']} png_color_type={entry['png_color_type']} "
            f"alpha_bounds={entry['alpha_bounds']} alpha_pixels={entry['alpha_pixels']}"
        )
    print("Wrote assets/rbu-512.png, assets/rbu-256.png, assets/rbu-64.png")
    print(f"Wrote {VERIFY_PNG.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
