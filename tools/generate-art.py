"""Rebuild original pixel motifs with Pillow. No source images or fonts."""
import json
from pathlib import Path
from PIL import Image, ImageDraw

palette = ['#ef7d57', '#ffcd75', '#a7f070', '#38b764', '#41a6f6', '#73eff7', '#b48ead', '#f7768e']
ink, light = '#1a1c2c', '#f4f4f4'
covers = Path('src/demo/covers')
covers.mkdir(exist_ok=True)
systems = sorted({entry['path'].split('/')[0] for entry in json.loads(Path('src/demo/seed/library.json').read_text())['entries']})
for folder in map(Path, ['Imgs/logos', 'core/minui-defaults/menu', 'core/minui-defaults/systems', covers]):
    names = [covers / (s + '.png') for s in systems] if folder == covers else sorted(folder.glob('*.png'))
    for i, path in enumerate(names, 1):
        color = palette[i % 8]
        cover = folder == covers
        im = Image.new('RGBA', (32, 40 if cover else 32), ink if cover else (0,0,0,0))
        draw = ImageDraw.Draw(im)
        if cover:
            draw.ellipse((6, 5, 25, 24), color)
            for y in range(15, 26, 3):
                draw.line((0, y, 31, y), ink)
            for x in range(32):
                height = (x * (i + 1) + x*x) % 10
                draw.line((x, 34-height, x, 36), palette[(i+3) % 8])
            draw.line((2, 2, 8, 2), light)
        else:
            draw.rounded_rectangle((2, 3, 29, 28), 4, fill=ink, outline=color, width=2)
            draw.rectangle((8, 4, 23, 6), color)
            for bit in range(5):
                x = 7 + bit * 4
                h = 10 if i & (1 << bit) else 4
                draw.rectangle((x, 20-h, x+1, 19), light if h == 10 else color)
            draw.rectangle((10, 24, 21, 27), color)
        scale = 6 if cover else 4 if folder.name == 'logos' else 12
        im.resize((im.width*scale, im.height*scale), Image.Resampling.NEAREST).save(path)
