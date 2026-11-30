//! HUB75 output: two frame buffers in internal SRAM, linked into two
//! circular GDMA chains by the C shim (components/board_shim). Refresh
//! runs entirely in hardware; `present` swaps buffers at a frame
//! boundary. Layout and BCM schedule: fw_core::hub75.

use anyhow::{bail, Result};
use esp_idf_svc::sys;
use fw_core::hub75::{Plan, FRAME_WORDS, ROW_WORDS};
use fw_core::pins::Hub75Pins;

#[repr(C)]
struct LcdConfig {
    data_gpio: [i8; 16],
    pclk_gpio: i8,
    clk_div: u8,
    invert_clk: u8,
    invert_data: u16,
}

extern "C" {
    fn hub75_lcd_init(cfg: *const LcdConfig) -> sys::esp_err_t;
    fn hub75_lcd_set_chain(
        chain: i32,
        buffers: *const *mut core::ffi::c_void,
        n: usize,
        bytes: usize,
    ) -> sys::esp_err_t;
    fn hub75_lcd_start(chain: i32) -> sys::esp_err_t;
    fn hub75_lcd_flip(chain: i32, timeout_ms: u32) -> bool;
    fn hub75_lcd_frames() -> u32;
}

pub struct Hub75 {
    bufs: [*mut u16; 2],
    /// Index of the buffer the encoder writes (not being scanned out).
    back: usize,
    pub refresh_hz: f32,
}

// The raw buffers are only touched by the owning (display) thread.
unsafe impl Send for Hub75 {}

impl Hub75 {
    /// Allocate buffers, fill both with `blank` (a fully encoded dark
    /// frame, so the panel never shows garbage), start refresh.
    pub fn start(pins: &Hub75Pins, clk_div: u8, plan: &Plan, blank: &[u16]) -> Result<Self> {
        assert_eq!(blank.len(), FRAME_WORDS);
        let bytes = FRAME_WORDS * 2;
        let mut bufs = [core::ptr::null_mut::<u16>(); 2];
        for b in &mut bufs {
            // SAFETY: plain allocation; checked for null below.
            let p = unsafe {
                sys::heap_caps_aligned_alloc(4, bytes, sys::MALLOC_CAP_DMA | sys::MALLOC_CAP_INTERNAL)
            } as *mut u16;
            if p.is_null() {
                bail!("no internal DMA RAM for a {bytes}-byte HUB75 frame buffer");
            }
            // SAFETY: p points to FRAME_WORDS u16s we just allocated.
            unsafe { core::slice::from_raw_parts_mut(p, FRAME_WORDS) }.copy_from_slice(blank);
            *b = p;
        }

        let cfg = LcdConfig {
            data_gpio: pins.data_lines().map(|g| g.map_or(-1, |g| g as i8)),
            pclk_gpio: pins.clk as i8,
            clk_div,
            invert_clk: u8::from(matches!(option_env!("LED_HUB75_INVERT_CLK"), Some("1" | "true"))),
            invert_data: if matches!(option_env!("LED_HUB75_INVERT_OE"), Some("1" | "true")) {
                fw_core::hub75::bits::OE_N
            } else {
                0
            },
        };
        log::info!("HUB75 pins: invert CLK {}, inverted data mask {:#06x}", cfg.invert_clk, cfg.invert_data);
        // SAFETY: cfg is a valid LcdConfig for the duration of the call.
        sys::esp!(unsafe { hub75_lcd_init(&cfg) })?;
        let chain = plan.chain();
        for (i, base) in bufs.iter().enumerate() {
            let ptrs: Vec<*mut core::ffi::c_void> = chain
                .iter()
                // SAFETY: buffer index < SCAN_ROWS * PLANES, inside the allocation.
                .map(|&b| unsafe { base.add(b * ROW_WORDS) } as *mut core::ffi::c_void)
                .collect();
            // SAFETY: pointers stay valid for the program's lifetime
            // (buffers are never freed); the shim copies the array.
            sys::esp!(unsafe {
                hub75_lcd_set_chain(i as i32, ptrs.as_ptr(), ptrs.len(), ROW_WORDS * 2)
            })?;
        }
        // SAFETY: both chains are built.
        sys::esp!(unsafe { hub75_lcd_start(0) })?;
        let pclk = 160_000_000 / u32::from(clk_div);
        Ok(Self {
            bufs,
            back: 1,
            refresh_hz: plan.refresh_hz(pclk),
        })
    }

    /// The buffer to encode the next frame into.
    pub fn back_mut(&mut self) -> &mut [u16] {
        // SAFETY: the back buffer is not referenced by the active DMA
        // chain (guaranteed by `present` waiting for the flip).
        unsafe { core::slice::from_raw_parts_mut(self.bufs[self.back], FRAME_WORDS) }
    }

    /// Show the back buffer. Waits (< 1 refresh, ~4 ms) until the DMA
    /// engine has switched, so the old front can be reused.
    pub fn present(&mut self) -> bool {
        // SAFETY: plain FFI call.
        let ok = unsafe { hub75_lcd_flip(self.back as i32, 100) };
        // The shim has re-linked the chains either way; on a timeout
        // (DMA stalled) keep the bookkeeping consistent with it.
        self.back ^= 1;
        ok
    }

    /// Frames scanned out since start (for the refresh-rate log).
    pub fn scanned_frames() -> u32 {
        // SAFETY: plain FFI read.
        unsafe { hub75_lcd_frames() }
    }
}
