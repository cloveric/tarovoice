# vendor

`wgpu-hal` is [wgpu-hal 24.0.4](https://crates.io/crates/wgpu-hal/24.0.4) (MIT or Apache-2.0, licences in its folder) with one addition: on DX12 a window can be made see-through. QingYu needs that for the ball, the bar and the launcher, which stand on the desktop without a card behind them.

What differs from the published crate, all of it marked `QingYu` or named `see_through`:

- `src/dx12/see_through.rs` is new. It hands the swap chain of the chosen windows to the desktop compositor through DirectComposition. DXGI ignores the alpha of a swap chain made for a window.
- `src/dx12/mod.rs`, `instance.rs` and `adapter.rs` have a matching `SurfaceTarget`, and offer `PreMultiplied` for it.
- `src/auxil/dxgi/conv.rs` passes that alpha mode on.
- `Cargo.toml` has no examples, and is quiet about warnings in code that is not ours.

Every other window goes the usual way. When Windows refuses, the window becomes an ordinary one, and `see_through::failed()` tells the app to draw its card again.

wgpu can do this itself from version 27 on (`Dx12SwapchainKind::DxgiFromVisual`). Drop this folder and the `[patch.crates-io]` entry in `windows/Cargo.toml` when egui is updated that far.
