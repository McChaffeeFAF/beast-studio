# Brand assets

Brand assets: Lyric (the third Fluffy Beast Productions sister, Beast Studio's mascot, age-11
edition, theme Neon Red) and the app icon.

| File | What it is | Made from (artist's `kid` folder) |
|---|---|---|
| `icons/beast-studio-{16,32,48}.png` | the small mark | `icon-checks/04-icon-small-{16,32}.png` (native); 48 is `04-icon-small.png` scaled |
| `icons/beast-studio-{64,128,256}.png` | the detailed badge | `03-icon-master.png` scaled |
| `icons/beast-studio.ico` | all six sizes, PNG entries | the six PNGs above |
| `lyric/splash.png` | the splash screen's Lyric (about 640 px) | `05-notebook-bust.png`, trimmed and scaled |
| `lyric/about.png` | the About window's Lyric (256 px) | `07-expression-cheering.png`, trimmed and scaled |

The app embeds these (the `.exe` icon, the window icon, the splash, About and the title area).
To regenerate them, run `python brand/build.py [SOURCE_DIR]` (Python 3 and Pillow); the source
folder is only read, and the default is the kid edition in the owner's brand handoff folder.
The family and design sheets (`01-`, `02-`, `09-`) are not shipped.

Everything in this folder is © Fluffy Beast Productions, all rights reserved, and is **not**
covered by the repository's MIT OR Apache-2.0 licence. See [LICENSE-BRAND.md](LICENSE-BRAND.md).

The repository's code checks (`cargo xtask check`, `cargo deny`, the third-party notices)
treat this folder as outside the code licence: its files are never listed as MIT/Apache
content. Forks must use a different name and must not ship these assets.
