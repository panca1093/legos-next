# Legos Studio agent lineup

This is a standalone 2.5D character animation concept for Legos Studio. The supplied minifigure photos guided the proportions, yellow faces, C-shaped hands, and molded plastic look. The four characters have original outfits and props inspired by the Studio's agents.

| Agent | Character | Motion |
| --- | --- | --- |
| Codex | Indigo mechanic with a cap and one orange boot | Waves a wrench |
| Claude Code | Terracotta workshop planner with round glasses | Raises a blueprint |
| Antigravity | Purple flight suit and helmet with teal accents | Hovers over its base |
| pi | Green beanie and apron | Presents a small brick module |

## Start here

- View `preview.png` for the lineup and `legos-studio-agent-lineup.gif` for the 5.4-second loop.
- `icons/` holds one 512 × 512 transparent bust icon per agent (`codex.png`, `claude-code.png`, `antigravity.png`, `pi.png`) and `sheet.png`, which shows them at 128, 64 and 32 px.
- The two reference photos (official LEGO product images) stay outside the repo, which is public; ask the owner for them.
- Edit `source/lineup.py` for poses, accessories, outfits, and timing. Its `CAST` table defines the lineup. `source/base.py` handles projection, shading, and geometry.
- This packet contains the standalone artwork. If the next request is to integrate it into Legos Studio, check the repo's `AGENTS.md` and confirm where the characters belong in the UI before coding.

## Reproduce

The render was verified with Python, NumPy 2.4.4, Pillow 12.2.0, and FFmpeg. The label font is Avenir Next on macOS with a Pillow fallback elsewhere. Run from this folder.

```sh
python3 -m venv .venv
.venv/bin/python -m pip install -r requirements.txt
.venv/bin/python source/lineup.py preview
```

Every render is drawn at `K` times the size and averaged down, so edges are anti-aliased (`K = 3` for the lineup, `8` for icons). The preview command writes four PNGs into `source/`.

```sh
.venv/bin/python source/lineup.py icons
```

The icons command renders each agent alone at rest, crops head and shoulders, and writes `icons/`.

```sh
.venv/bin/python source/lineup.py animate
```

The animate command renders each agent's 5.4-second loop on the same crop as its icon and writes `icons/<agent>.webp` (256 px, 10 fps). It takes several minutes. The app uses the loops and the stills at 320 px from `docs/design-system/assets/Agents/`: move them there as Mechanic (Codex), Planner (Claude Code), Flyer (Antigravity) and Maker (pi). To regenerate the animation, render the source frames and encode them as a GIF.

```sh
.venv/bin/python source/lineup.py render
ffmpeg -framerate 20 -i source/frames-final/%03d.png -filter_complex_threads 1 \
  -filter_complex '[0:v]scale=1200:475:flags=lanczos,split[art][ref];[ref]palettegen=max_colors=256[palette];[art][palette]paletteuse=dither=bayer:bayer_scale=3:diff_mode=rectangle' \
  -loop 0 legos-studio-agent-lineup-new.gif
```

The supplied export is 1200 × 475 pixels with 108 frames at 20 fps. Check each gesture at its peak and play the loop through the seam after changing poses or framing.
