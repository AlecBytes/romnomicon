"""Original pixel pictograms for the web demo. Run with Pillow from the root."""
from pathlib import Path
from PIL import Image, ImageDraw

out = Path("src/demo/system-icons")
out.mkdir(exist_ok=True)
groups = {
    "handheld": "gb gbc gba gg nds 3ds psp psvita switch",
    "cartridge": "atari2600 atari800 megadrive nes snes sega32x sms n64 pce",
    "disc": "dreamcast gamecube psx ps2 saturn segacd wii xbox xbox360",
    "cabinet": "arcade",
}
colors = ["#41a6f6", "#ef7d57", "#a7f070", "#b48ead", "#ffcd75", "#73eff7"]
ink, white = "#1a1c2c", "#f4f4f4"
for shape, systems in groups.items():
    for i, system in enumerate(systems.split()):
        accent = colors[i % len(colors)]
        im = Image.new("RGBA", (26, 16))
        d = ImageDraw.Draw(im)
        if shape == "handheld":
            d.rounded_rectangle((1, 1, 24, 14), 3, accent, ink)
            d.rectangle((7, 3, 18, 12), ink)
            d.rectangle((8, 4, 17, 10), white)
            d.polygon([(8, 10), (11, 6), (14, 9), (16, 7), (17, 10)], accent)
            d.line((3, 7, 5, 7), ink)
            d.line((4, 6, 4, 8), ink)
            d.point([(20, 8), (22, 6)], ink)
        elif shape == "cartridge":
            d.polygon([(4, 1), (19, 1), (22, 4), (22, 13), (4, 13)], accent, ink)
            d.rectangle((7, 3, 18, 9), ink)
            d.rectangle((8, 4, 17, 8), white)
            d.line((8, 7, 17, 7), accent)
            d.rectangle((7, 12, 19, 15), ink)
            for x in range(9, 19, 2):
                d.line((x, 13, x, 14), "#ffcd75")
        elif shape == "disc":
            d.ellipse((5, 0, 20, 15), accent, ink)
            d.pieslice((6, 1, 19, 14), 208, 241, white)
            d.pieslice((6, 1, 19, 14), 28, 61, white)
            d.ellipse((10, 5, 15, 10), white, ink)
            d.rectangle((12, 7, 13, 8), ink)
        else:
            d.polygon([(6, 0), (19, 0), (18, 10), (20, 12), (19, 15),
                       (6, 15), (5, 12), (7, 10)], accent, ink)
            d.rectangle((8, 3, 16, 9), ink)
            d.line((9, 12, 11, 12), ink)
            d.point([(15, 12), (17, 12)], white)
        im.resize((104, 64), Image.Resampling.NEAREST).save(out / (system + ".png"))
