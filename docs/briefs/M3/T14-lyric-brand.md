# Brief M3/T14: Lyric, the face of Beast Studio

**Repo:** `E:\patternhaus`. Work in the worktree `local/wt/brand` on branch `m3/t14-brand` (from the rename branch; main is merged in once the rename lands), with `CARGO_TARGET_DIR=E:\patternhaus\target\wt\brand`. Never use the shared `target/`.

## Owner decisions (2026-11-27)
- **Lyric is Beast Studio's mascot and face.** She is the third of the Fluffy Beast Productions sisters, and her theme is **Neon Red**.
- Her **main look is the age-11 ("kid") edition**. The art is in `C:\Users\conno\OneDrive\Desktop\Claude Workshop\Beast Karaoke brand handoff\from-astra-lyric\kid\`; read its `HANDOFF.txt`. You only read and copy from that folder; never change it.
- **Brand art is all rights reserved.** It lives only under `brand/` (with `brand/LICENSE-BRAND.md`, which already exists) and is not covered by the MIT/Apache code licence. `xtask` provenance/notices and `cargo deny` already treat `brand/` as outside the code licence; keep it that way.

## Source art (kid edition)
- `03-icon-master.png`: 1024², RGBA, the detailed badge (a rounded tile with a neon-red rim).
- `04-icon-small.png`: 1024², RGBA, the simplified mark for small sizes. `icon-checks/` holds the artist's native 16/32/48 px versions of both; prefer those for 16/32/48.
- `05-notebook-bust.png` and `06-host-pose.png`: 2048², RGBA character art.
- `07-expression-*.png`: small expressions (cheering, laughing, wink).
- `08-idle-writing.png`: 1017×1402.
- `01-notebook-and-palette.png`: the palette swatches. Sampled: `#101010 #f4f4f6 #d8dce6 #e8434f #a82634 #ff3b5c #c21f3d #ff8a3b #0d0a0c #21191e`.
- `02-sisters-A.png`, `09-three-sisters.png` and `01-design-A.png`: family/design sheets. **Don't** ship these.

## Scope
1. **Brand assets in `brand/`.** Write a script `brand/build.py` (Python + Pillow, re-runnable, reading from the source folder above) that makes downscaled copies, and commit its output. Keep the total under ~1.5 MB; the binary embeds some of these files.
   - `brand/icons/`: `beast-studio-{16,32,48,64,128,256}.png` and `beast-studio.ico` (all six sizes). 16/32/48 come from the small mark (the artist's native checks where they exist); 64 and up come from the master badge.
   - `brand/lyric/`: `splash.png` (from 05 or 06, about 640 px on its long side) and `about.png` (about 256 px, from an expression or the bust).
   - Update `brand/README.md` with what each file is, where it came from, and how to regenerate it.
2. **The icon.**
   - The `.exe` icon (`crates/ph-app/build.rs`, `tests/exe_icon.rs`), the runtime window icon (`ph_ui::icon::viewport_icon`) and the packaged icons (`packaging/package.sh`, the `packaging/icons/` folder) all use `brand/icons/`.
   - The procedural mark in `ph_ui::icon` and `ph_ui::brand` is retired as the app icon. Keep the procedural code only if something else still draws it in the UI; otherwise remove it, its `app_icons` writer test and `packaging/icons/`.
   - Decode the PNG for the window icon with a crate already in the tree if one is (check `Cargo.lock`). If not, use a small permissive decoder (`png`), and keep `deny` and notices passing.
3. **Splash and About.**
   - The splash shows Lyric (`brand/lyric/splash.png`, embedded with `include_bytes!` and loaded as an egui texture) beside the Beast Studio wordmark, on the deepest surface. Keep the existing timing, skip and reduced-motion behaviour.
   - The About window shows `about.png` next to the version and licence text, and adds one line: "Lyric and the Beast Studio name and art © Fluffy Beast Productions, not covered by the code licence."
   - Both must still lay out at the minimum window size. The long-name and screens UI tests must stay green.
4. **The Neon Red theme.**
   - Add `crates/ph-ui/themes/neon-red.toml` (id `neon-red`, name "Neon Red"), built from Lyric's palette: near-black surfaces with a slight warm/plum cast (`#0d0a0c`, `#101010`, `#21191e` and steps between), text `#f4f4f6`, dim `#d8dce6`-based, accent `#ff3b5c`, a deeper accent from `#c21f3d`/`#a82634`, and `#ff8a3b` as the warm second colour.
   - It must be clearly distinct from the existing **Red Line** theme (compare their tomls). It must also pass the theme contrast checks: run whatever tests and validators exist for themes, and read `docs/theming.md`.
   - **Make Neon Red the default theme** for new installs (`Theme::default_theme`). A user who has saved another theme keeps it. Update the docs and tests that name the default.
5. **The wordmark.**
   - If the wordmark is drawn from text, render "BEAST STUDIO" in **Chakra Petch** (SIL OFL 1.1; Google Fonts). Add the font file under `assets/fonts/` with its OFL licence text and a provenance entry, the same way Barlow and Share Tech Mono are recorded; the font is code-licence-compatible, so it does not go in `brand/`.
   - Use it only for the wordmark (splash, About, and the title area if one exists), not for UI text.
   - If fetching the font is not possible, stop and report; don't substitute another font silently.
6. **Docs.**
   - `docs/theming.md`: Neon Red is the default; list the themes.
   - README: one line under the title naming Lyric as the mascot, and point the Trademarks section at `brand/`.
   - A CHANGELOG `[Unreleased]` entry.
   - A contract-log row in AGENTS.md: the asset paths, the default-theme change, and any removed procedural icon API.

## Rules
- Never open visible windows or real devices. UI checks are headless (`egui_kittest`).
- **On Linux CI the UI tests run with `PH_NO_GPU=1`.** Any new test that probes wgpu must use `common::gpu_disabled()`.
- You can't compile Linux or macOS locally, so look hard for `cfg`-specific dead code.
- Use at most 4 compile jobs and `--test-threads 2`.
- Write one **review sheet**, `local/reports/brand-review.png`, in the git-ignored `local/` folder: the icon at every size on dark and light backgrounds, the splash and the About window rendered headless, and a Neon Red screenshot of the main workspace. The owner will look at it.
- **Full checks:** fmt, `clippy -D warnings`, `test --workspace --no-fail-fast`, `xtask check`, `xtask notices --check` and `cargo deny check`.
- **Commits:** commit increments with `git commit -s` and the trailer `Co-Authored-By: Claude Sonnet 5.5 <noreply@anthropic.com>`. Don't merge or push.

## Report back
- the asset list with sizes;
- what replaced what for the icon;
- the theme colours, and Neon Red vs Red Line;
- the font provenance;
- the path of the review sheet;
- the commit list.
