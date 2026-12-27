# Sharpness and first frames at 125%

Windows 11, one 1920×1200 screen at 120 DPI. Smooth motion on, Windows animations off.

## Window pictures

The full-size shared visual broke up fine strokes when DirectComposition reduced it.
In `compose/src/thumbs.rs`, DWM now takes the visible crop and the final integer destination size.
The page translates at 1×, with the rounded clip in destination pixels. Tiny sources keep the old magnification path.
Switcher, bar previews and carried windows share this path. No frame readback, extra registration or timer in the app.

Run `cargo test -p smooth-compose --profile fast --target-dir target compare_live -- --ignored --nocapture`.
`thumbs/compare.rs` draws text and one-pixel lines into its own non-activating windows at the back for about 1 s.
`target/net/<width>x<height>.bmp` shows old, new and exact area average of the source, left to right.
RMS error on the green channel (0–255), omitting 20×20 corner squares. Lower is better.

| Picture in px | Old | New | Directly at grown size |
| --- | ---: | ---: | ---: |
| 380×238 | 93.01 | 15.51 | |
| 262×164 | 91.09 | 24.37 | |
| 240×150 | 88.77 | 26.51 | |
| 396×248 selected | 90.49 | 25.22 | 14.62 |
| 254×159 selected | 95.74 | 34.30 | 25.81 |

At 380 and 240 wide, explicit linear filtering, hard borders and nested half scales tied the old result.
Snapping alone scored 91.73 and 90.37. These measurements cannot identify the driver's sampler or mip levels.
Selection still scales a little. Resizing a shared handle returned E_INVALIDARG, so we kept the spring and avoided
registering pictures again on each selection. Reduced motion now sets selection before the first show in `overlay.rs`.
The first committed capture had rounded corners. Moving 4×3 px reused the handle and the source update appeared live.
Both a 180×1000 and a 1600×260 source filled all four edges, as did a 96 DPI window at 120 DPI.
Minimised windows already use static cards. `views/mod.rs` now refreshes the switcher on window-list changes,
so a newly minimised window loses its old surface. Checked invalidation and demo cards, without minimising user windows.

## Other changes and evidence

- `painter.rs` snaps the bitmap origin at 1×. With a 10 DIP inset, alternating screenshot lines went from 127/128 grey to black/white.
- `clips.rs` and `overlay.rs` use the same rounding for a held image and its grip. A 200×125 DIP example used 250×157 on 250×156 with a 134.16 px grip. Now both heights are 156 and the grip is 134.
- `platform/src/image.rs` and `jobs.rs` use the disk decoder's WIC Fant filter for the first screenshot preview on the worker.
  Uneven integer bins gave 85 total absolute error for 8→3 striped pixels, now 42. A 1920→720 shrink took about 5.4→5.5 ms.
- `wallpaper.rs` filters before cropping. A 640×360 stripe pattern sampled every other column and went black. At 320×180 it now reads 127–128.
- `views/start.rs` and `icons.rs` request the selected search card separately when needed. Task Manager supplied 64→128 px for 73 px. Grid sizes stay put and the existing trim drops previews.
- `painter.rs` positions cached weather glyphs on pixels. Fractional column offsets caused 13 rasterisations for 8 distinct images. Now 8. First Weather open was 54.1→32.1 ms and can still hitch.
- `app.rs` stops querying power plans on unrelated Quick pages. Main asks only if mode is unavailable. Mode and plans took 0.5 ms median together, mode alone under 0.1 ms on this machine.
- `input.rs` and `views/mod.rs` separate slit hover from panel changes. The same wallpaper was painted on every switch. Across 32 steps total paints fell from 64 to 32.

## Limits and checks

`--render bench scale=1.25`, fast builds, hidden overlay, zero listed windows. Median UI ms before the first frame, excluding cold open.
Alt+Tab 2.1→1.2, Win+Tab 1.6→1.2, next 1.0→0.4, previews 2.3→1.6, Start 7.0→4.4, Quick 6.1→3.7, Home 8.0→6.2,
Clips 6.7→5.1, Settings 8.3→6.6, app hover 0.2→0.1. Timings vary and exclude presentation and real app preparation.
Private working set after trim was 33.4→32.8 MiB. No new idle work. No live keyboard, drag, desktop reveal or multi-monitor trial.
Reviewed bar sprites, hover and drag, Start, raised titles, settled panel text, tray, covers, faces and wallpaper choices.
Found no further repeatable fault. Low-resolution source art can still look soft. The veil already translates 1× and animates its clip.
Rendered dark, light and Polish samples under `target/net`. Static renders use placeholders for live windows.
Workspace tests passed (246 passed, 4 ignored by default), the separate live test passed, and all-target Clippy was clean.
