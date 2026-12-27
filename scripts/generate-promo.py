"""Render the README preview from the checked-in application screenshot.

Requires Pillow. Run from any directory with python scripts/generate-promo.py.
"""

from pathlib import Path
from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = Path(__file__).resolve().parents[1]
BRAND = ROOT / "docs" / "brand"
PRODUCT = "FL Rust Plugin Manager"


def font(size, bold=False):
    candidates = [
        Path("C:/Windows/Fonts") / ("segoeuib.ttf" if bold else "segoeui.ttf"),
        Path("/usr/share/fonts/truetype/dejavu") / ("DejaVuSans-Bold.ttf" if bold else "DejaVuSans.ttf"),
    ]
    for path in candidates:
        if path.exists():
            return ImageFont.truetype(str(path), size)
    return ImageFont.load_default(size=size)


def main():
    width, height = 1280, 640
    canvas = Image.new("RGB", (width, height))
    pixels = canvas.load()
    for y in range(height):
        for x in range(width):
            t = (x / width + y / height) / 2
            pixels[x, y] = (int(13 + 8*t), int(25 + 23*t), int(36 + 20*t))
    draw = ImageDraw.Draw(canvas)
    for x in range(0, width, 32):
        draw.line((x, 0, x, height), fill="#20343e")
    for y in range(0, height, 32):
        draw.line((0, y, width, y), fill="#20343e")
    for radius in (90, 145, 200, 255, 310):
        draw.ellipse((1120-radius, 310-radius, 1120+radius, 310+radius), outline="#29474b", width=2)

    logo = Image.open(BRAND / "logo.png").convert("RGBA").resize((64, 64), Image.Resampling.LANCZOS)
    canvas.paste(logo, (48, 48), logo)
    draw.text((124, 58), "AUDIO TOOLS", font=font(17, True), fill="#68e4c9")
    draw.text((124, 82), "WINDOWS / RUST", font=font(14), fill="#a8bec4")
    title = font(37, True)
    if draw.textlength(PRODUCT, font=title) > 470:
        title = font(32, True)
    draw.text((46, 173), PRODUCT, font=title, fill="#f2f7f6")
    draw.text((48, 250), "Your plugin library,", font=font(28), fill="#c6d9db")
    draw.text((48, 287), "in focus.", font=font(28), fill="#c6d9db")
    for y, label in ((373, "VST2 / VST3 discovery"), (423, "Offline catalog"), (473, "FL Studio bridge")):
        draw.ellipse((49, y+7, 61, y+19), fill="#5be4c5")
        draw.text((76, y), label, font=font(22), fill="#e1edec")

    screenshot = Image.open(ROOT / "docs" / "screenshots" / "options.jpg").convert("RGB")
    screenshot = screenshot.resize((706, 448), Image.Resampling.LANCZOS)
    shadow = Image.new("RGBA", canvas.size)
    sd = ImageDraw.Draw(shadow)
    sd.rounded_rectangle((538, 113, 1260, 577), radius=16, fill=(0, 0, 0, 155))
    shadow = shadow.filter(ImageFilter.GaussianBlur(12))
    canvas = Image.alpha_composite(canvas.convert("RGBA"), shadow)
    draw = ImageDraw.Draw(canvas)
    draw.rounded_rectangle((536, 102, 1252, 560), radius=12, fill="#344c55", outline="#517078", width=2)
    mask = Image.new("L", screenshot.size)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, 705, 447), radius=7, fill=255)
    canvas.paste(screenshot, (541, 107), mask)
    draw.text((542, 579), "APPLICATION PREVIEW  /  DEMO CATALOG", font=font(14, True), fill="#a8bec4")
    canvas.convert("RGB").save(BRAND / "preview.png", optimize=True)

    banner = Image.new("RGB", (1200, 400), "#10232e")
    draw = ImageDraw.Draw(banner)
    for radius in range(160, 321, 40):
        draw.ellipse((998-radius, 200-radius, 998+radius, 200+radius), outline="#29474b")
    mark = Image.open(BRAND / "logo.png").convert("RGBA")
    banner.paste(mark, (870, 72), mark)
    draw.text((64, 56), "AUDIO TOOLS  /  WINDOWS", font=font(18, True), fill="#65e4c8")
    draw.text((60, 105), PRODUCT, font=font(55, True), fill="#f2f7f6")
    draw.text((64, 197), "Your plugin library, in focus.", font=font(27), fill="#c4d5d8")
    draw.text((64, 279), "VST2 / VST3      Offline      Rust", font=font(18, True), fill="#a8f4df")
    draw.text((64, 345), "Independent plugin catalog for FL Studio", font=font(15), fill="#8fa9ad")
    banner.save(BRAND / "promo.png", optimize=True)


if __name__ == "__main__":
    main()
