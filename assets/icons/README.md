# Stillshift icons

Original artwork created for Stillshift, distributed under the repository's MIT license. No other product's mark was used.

`main.svg` is the full application mark: two overlapping landscape tiles, rounded corners and a circular sun. `main.ico` embeds 16, 20, 24, 32, 40, 48, 64, 128 and 256 pixel images.

The tray mark uses a thin frame, two simple peaks and a small sun. Each of the 16, 20, 24 and 32 pixel grids has its own SVG, with straight frame edges on whole pixels and antialiased diagonals. Light and dark describe the taskbar background; each icon has a transparent background. Windows settings-change messages select the variant, and taskbar DPI selects the size.

Regenerate the committed ICO files with Python 3 (standard library only):

```sh
python3 scripts/build-icons.py
# Optional comparison image, kept outside the repository:
python3 scripts/build-icons.py /tmp/stillshift-icons.png
```
