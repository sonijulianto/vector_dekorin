# vector_dekorin

**Vector Dekorin** — Cross-platform desktop vector graphics editor (macOS & Windows) built in **100% Rust**, inspired by CorelDRAW's workspace, shortcuts, and print/cutting workflow.

## Architecture
- `crates/vector-core` — Document model (mm/A4, multi-page, multi-layer), shapes, Bézier paths, shaping (Weld/Trim/Intersect/Simplify), Smart Fill, Crop, Align & Distribute, Transformations, Contour, Blend, live editable Envelope/Perspective grids, node editing, Typography, SVG/PDF/CDR/Bitmap I/O, and Print Tiling.
- `crates/vector-render` — Hybrid GPU (`vello` + `wgpu`) & CPU (`tiny-skia`) vector renderer with Wireframe view and Fountain Transparency.
- `crates/vector-desktop` — Native desktop UI (`eframe`/`egui` + `egui_dock`), Toolbox, Property Bar, Object Manager, Object Properties, Align & Distribute, Transformations, Welcome Screen, and Print Dialog.

## Build & Run
```bash
cargo test --workspace
cargo run --release -p vector-desktop
```

## Package Desktop App
- **macOS (`.app`)**: `./scripts/package_macos.sh`
- **Windows (`.exe`)**: `./scripts/package_windows.ps1`
