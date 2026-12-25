//! QingYu's addition to wgpu-hal: windows whose background can be seen through.
//!
//! DXGI ignores the alpha of a swap chain that belongs to a window. One that is handed to the desktop
//! compositor through DirectComposition keeps it. Which windows want that is decided by the application, since
//! nothing between it and this crate would carry the wish along.

use std::sync::{
    atomic::{AtomicBool, Ordering},
    RwLock,
};
use windows::Win32::{
    Foundation::HWND,
    Graphics::{
        DirectComposition::{
            DCompositionCreateDevice2, IDCompositionDevice, IDCompositionTarget,
            IDCompositionVisual,
        },
        Dxgi::IDXGISwapChain1,
    },
};

static CHOOSE: RwLock<Option<fn(isize) -> bool>> = RwLock::new(None);
static FAILED: AtomicBool = AtomicBool::new(false);

/// From now on every new surface for a window that `choose` picks by its handle can be seen through and offers
/// `CompositeAlphaMode::PreMultiplied`. Returns `false`, and changes nothing, where Windows cannot do it.
pub fn enable(choose: fn(isize) -> bool) -> bool {
    if let Err(err) = create_device() {
        log::warn!("No DirectComposition: {err}");
        return false;
    }
    *CHOOSE.write().unwrap_or_else(|e| e.into_inner()) = Some(choose);
    true
}

/// Whether such a window had to be made an ordinary one after all: what it shows needs a ground of its own.
pub fn failed() -> bool {
    FAILED.load(Ordering::Acquire)
}

pub(super) fn set_failed() {
    FAILED.store(true, Ordering::Release);
}

/// What the compositor shows in a window. It goes when this is dropped.
pub(super) struct Composition {
    hwnd: HWND,
    visual: IDCompositionVisual,
    _target: IDCompositionTarget,
    device: IDCompositionDevice,
}

fn create_device() -> windows::core::Result<IDCompositionDevice> {
    unsafe { DCompositionCreateDevice2(None) }
}

pub(super) fn wanted(hwnd: HWND) -> Option<Composition> {
    let choose = (*CHOOSE.read().unwrap_or_else(|e| e.into_inner()))?;
    if failed() || !choose(hwnd.0 as isize) {
        return None;
    }
    Composition::new(hwnd)
        .inspect_err(|err| {
            log::error!("No see-through window: {err}");
            set_failed();
        })
        .ok()
}

impl Composition {
    fn new(hwnd: HWND) -> windows::core::Result<Self> {
        let device = create_device()?;
        unsafe {
            let target = device.CreateTargetForHwnd(hwnd, true)?;
            let visual = device.CreateVisual()?;
            target.SetRoot(&visual)?;
            Ok(Self { hwnd, visual, _target: target, device })
        }
    }

    pub(super) fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub(super) fn show(&self, chain: &IDXGISwapChain1) -> windows::core::Result<()> {
        unsafe {
            self.visual.SetContent(chain)?;
            self.device.Commit()
        }
    }
}
