<img src="docs/logo.png" width="96" alt="">

# Shaper Origin SVG for SolidCraft

A [SolidCraft](https://github.com/tangency-labs/solidcraft) plugin that exports flat parts as SVG cut
files for the Shaper Origin handheld CNC router, like the Shaper Utilities add-in for Autodesk Fusion. Small disclaimer : This is my very first plugin (or even piece of code actually), so please be indulgent if you find issues. I'll be testing this "on the go", as I use the plugin with my own shaper Origin and will probably find more corner cases. If you find such cases, don't hesitate to drop a message on Github or on Solidcraft's discord (there's a thread about this plugin)

Not affiliated with or endorsed by Shaper Tools. Shaper and Origin are their trademarks.

## What it does differently

### Crossing pockets

It solves an irritating issue I had with Fusion's plugin : when a shallower cut  crosses a deeper one (two crossing slots of 5 and 10 mm, say), They were cut as
separate pieces. A round bit would therefore leave material in the corners where the pockets meet. In this version, the shallow one is cut
over its whole opening, running over the deeper cut, and the deeper one is then cut on down. 
[docs/example-cross-pockets.svg](docs/example-cross-pockets.svg) is such an export.

### Multiple bodies
If your design contains multiple bodies laid at the right distance, you should be able to export them as 1 SVG and only have to place that design on your workpiece instead of having to import and place each and every one of them. I think it can be useful for small and/or repetitive pieces. I did not test this myself in the workshop yet though ;)


## Install

1. Download `shaper-origin-svg.zip` from the [latest release](https://github.com/Lamassafa/solidcraft-shaper-origin-plugin/releases/latest) (don't unzip it).
2. In SolidCraft: **Preferences › Plugins › Install plugin…**, pick the zip and approve it.
3. Export with **File › Export › Export Shaper Origin SVG (.svg)…**.

SolidCraft offers new releases as updates on the plugin's card in **Preferences › Plugins**.
Needs SolidCraft 0.52.0 or later.

## What it writes

Seen from the side the router cuts into, each part becomes:

| Cut | In the SVG | Depth (`shaper:cutDepth`) |
|---|---|---|
| Part outline | black fill, black stroke | stock thickness |
| Through holes | white fill, black stroke | stock thickness |
| Pockets, counterbores, rabbets | grey fill | depth of the pocket floor |

Origin and Shaper Studio read the encoded depths, so you don't have to type them in.
Several bodies are laid out side by side in one file.

## Options

- **Top face**: pick the flat face the router cuts into (optional; a selected face is used).
- **Cut from**: Automatic (the side with the pockets), or +Z, −Z, +Y, −Y, +X, −X.
- **Bodies**: which bodies to export (default: every visible body).
- **Include pockets**, **Run pockets through deeper cuts** (see below), **File units** (mm or in),
  **Curve tolerance** (default 0.05 mm), **Gap between parts** (default 10 mm).

## Limits

- Arcs and circles are exported as short straight segments within the curve tolerance.
- Fillets, chamfers and sloped faces aren't flat cuts and are left out, with a note in the file.
- Features on the far side are left out with a note: export again from the other side.
- Very detailed parts (over 16,384 triangles) are exported with a coarser tolerance automatically.

Check depths in Shaper Studio or on the Origin before cutting.

## Build

Needs Rust ([rustup](https://rustup.rs)), `cargo install wasm-tools`, and `solidcraft-cli` (comes with SolidCraft).

```sh
scripts/build.sh                     # Windows: powershell -ExecutionPolicy Bypass -File scripts\build.ps1
solidcraft-cli plugin check dist/shaper-origin-svg
solidcraft-cli plugin test dist/shaper-origin-svg --require-cases
```

| Path | What it is |
|---|---|
| `plugin.json` | The manifest: id, version, options form, icon |
| `src/` | The code: `geom.rs` (mesh to cuts), `svg.rs` (Shaper SVG), `lib.rs` (SolidCraft entry) |
| `tests/` | SolidCraft test cases (`plugin test`) and their designs |
| `assets/` | The plugin icon (SolidCraft icon rules: palette colours only) |
| `wit/plugin.wit` | SolidCraft's plugin interface (0.52.0) |

Built from the [SolidCraft plugin template](https://github.com/AlpDmr/solidcraft-plugin-template).

## Release

Raise `version` in `plugin.json` and push to `main`. The workflow builds, checks and tests the plugin,
and when no release exists yet for that version it publishes `v<version>` with `shaper-origin-svg.zip`.
Pushing a tag such as `v0.3.0` works too.

## Changes

- 0.2.1: PNG logo for the Workshop listing; no change to the plugin itself.
- 0.2.0: pockets run through deeper cuts (crossing slots); faces meeting at an edge are matched
  exactly; plugin icon; template layout with CI releases.
- 0.1.0: first release.

## License

MIT, see [LICENSE](LICENSE). `wit/plugin.wit` comes from SolidCraft under MIT or Apache-2.0.
