"""Reproducible native resource icon, matching assets/mark.svg."""
from pathlib import Path
from PIL import Image, ImageDraw

image = Image.new("RGBA", (1024, 1024))
draw = ImageDraw.Draw(image)
scale = 4
draw.rounded_rectangle((32, 32, 992, 992), radius=192, fill="#1558ac")
points = [(128,42),(202,70),(202,127),(195,155),(173,181),(128,215),(83,181),(61,155),(54,127),(54,70),(128,42)]
draw.line([(x*scale,y*scale) for x,y in points], fill="white", width=56, joint="curve")
for x1,y,x2 in [(90,114,166),(90,144,140)]:
    draw.line((x1*scale,y*scale,x2*scale,y*scale), fill="white", width=56)
    for x in (x1,x2): draw.ellipse(((x-7)*scale,(y-7)*scale,(x+7)*scale,(y+7)*scale),fill="white")
target = Path(__file__).resolve().parents[1]/"src-tauri"/"icons"/"icon.ico"
target.parent.mkdir(parents=True, exist_ok=True)
image.save(target, sizes=[(16,16),(24,24),(32,32),(48,48),(64,64),(128,128),(256,256)])
print(target)
