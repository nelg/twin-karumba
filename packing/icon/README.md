# Window icon

`icon-16.rgba`, `icon-32.rgba` and `icon-64.rgba` are raw RGBA pixels scaled down from the
Android icon, `android/res/mipmap-xxxhdpi/ic_launcher.png`. The game packs them in for its
window (`conf()` in `src/app.rs`). If that icon changes, remake them (needs Pillow):

```python
from PIL import Image
im = Image.open("android/res/mipmap-xxxhdpi/ic_launcher.png").convert("RGBA")
for n in (16, 32, 64):
    open(f"packing/icon/icon-{n}.rgba", "wb").write(im.resize((n, n), Image.LANCZOS).tobytes())
```
