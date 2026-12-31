//! HUB75 output: two frame buffers in internal SRAM, linked into two
//! circular GDMA chains by the C shim (components/board_shim). Refresh
//! runs entirely in hardware; `present` swaps buffers at a frame
//! boundary. Layout and BCM schedule: fw_core::hub75.

use anyhow::{bail, Result};
use esp_idf_svc::sys;
use fw_core::hub75::{dwell_buffers, Plan, Seg, DATA_WORDS, DWELL_STRIDE, DWELL_TOTAL, FRAME_WORDS, LEAD_WORDS};
use fw_core::pins::Hub75Pins;

#[repr(C)]
struct LcdConfig {
    data_gpio: [i8; 16],
    pclk_gpio: i8,
    clk_div: u8,
    invert_clk: u8,
    invert_data: u16,
    drive: u8,
}

/// GPIO drive strength for the HUB75 lines (0 ~5 mA .. 3 ~40 mA).
/// At 3, a full-brightness 1-pixel checkerboard (all six colour lines
/// toggling every clock) crashed a DevKitC behind jumpers and the Bonnet
/// within a second: IllegalInstruction on a flash fetch, i.e. switching
/// noise corrupting the flash bus. 1 is clean and still crisp at 16 MHz.
/// Override with `LED_HUB75_DRIVE` at build time.
const DEFAULT_DRIVE: u8 = 1;

extern "C" {
    fn hub75_lcd_init(cfg: *const LcdConfig) -> sys::esp_err_t;
    fn hub75_lcd_set_chain(
        chain: i32,
        buffers: *const *mut core::ffi::c_void,
        lens: *const u16,
        n: usize,
    ) -> sys::esp_err_t;
    fn hub75_lcd_start(chain: i32) -> sys::esp_err_t;
    fn hub75_lcd_flip(chain: i32, timeout_ms: u32) -> bool;
    fn hub75_lcd_frames() -> u32;
}

pub struct Hub75 {
    bufs: [*mut u16; 2],
    /// Index of the buffer the encoder writes (not being scanned out).
    back: usize,
    /// One buffer only: encoding happens in the live one.
    single: bool,
    pub refresh_hz: f32,
}

// The raw buffers are only touched by the owning (display) thread.
unsafe impl Send for Hub75 {}

impl Hub75 {
    /// Allocate buffers, fill both with `blank` (a fully encoded dark
    /// frame, so the panel never shows garbage), start refresh.
    pub fn start(pins: &Hub75Pins, clk_div: u8, plan: &Plan, fill: impl Fn(&mut [u16])) -> Result<Self> {
        let bytes = FRAME_WORDS * 2;
        // Without PSRAM a second buffer + chain (51 KB) doesn't fit next to
        // Wi-Fi and TLS: encode in place and accept tearing (`encode`
        // writes each word once, so it never shows a dark frame).
        // SAFETY: plain heap query.
        let single = unsafe { sys::heap_caps_get_total_size(sys::MALLOC_CAP_SPIRAM) } == 0;
        let count = if single { 1 } else { 2 };
        let mut bufs = [core::ptr::null_mut::<u16>(); 2];
        for b in &mut bufs[..count] {
            // SAFETY: plain allocation; checked for null below.
            let p = unsafe {
                sys::heap_caps_aligned_alloc(4, bytes, sys::MALLOC_CAP_DMA | sys::MALLOC_CAP_INTERNAL)
            } as *mut u16;
            if p.is_null() {
                bail!("no internal DMA RAM for a {bytes}-byte HUB75 frame buffer");
            }
            // SAFETY: p points to FRAME_WORDS u16s we just allocated.
            fill(unsafe { core::slice::from_raw_parts_mut(p, FRAME_WORDS) });
            *b = p;
        }
        if single {
            bufs[1] = bufs[0];
            log::info!("HUB75: no PSRAM, single frame buffer");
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
            drive: option_env!("LED_HUB75_DRIVE").and_then(|v| v.parse().ok()).unwrap_or(DEFAULT_DRIVE),
        };
        log::info!(
            "HUB75 pins: invert CLK {}, inverted data mask {:#06x}, drive {}",
            cfg.invert_clk,
            cfg.invert_data,
            cfg.drive
        );
        // SAFETY: cfg is a valid LcdConfig for the duration of the call.
        sys::esp!(unsafe { hub75_lcd_init(&cfg) })?;
        // Shared dwell buffers ("address r, OE on"), written once.
        let dwell_bytes = DWELL_TOTAL * 2;
        // SAFETY: plain allocation; checked for null below.
        let dwell = unsafe {
            sys::heap_caps_aligned_alloc(4, dwell_bytes, sys::MALLOC_CAP_DMA | sys::MALLOC_CAP_INTERNAL)
        } as *mut u16;
        if dwell.is_null() {
            bail!("no internal DMA RAM for the HUB75 dwell buffers");
        }
        // SAFETY: dwell points to DWELL_TOTAL u16s we just allocated.
        unsafe { core::slice::from_raw_parts_mut(dwell, DWELL_TOTAL) }.copy_from_slice(&dwell_buffers());
        let chain = plan.chain();
        for (i, base) in bufs[..count].iter().enumerate() {
            let mut ptrs = Vec::with_capacity(chain.len());
            let mut lens = Vec::with_capacity(chain.len());
            for seg in &chain {
                // SAFETY: offsets stay inside their allocations (checked
                // by fw-core's layout constants and tests).
                let (p, words) = unsafe {
                    match *seg {
                        Seg::Data(b) => (base.add(b * DATA_WORDS), DATA_WORDS),
                        Seg::Dwell { row, len } => (dwell.add(row * DWELL_STRIDE), LEAD_WORDS + len),
                    }
                };
                ptrs.push(p as *mut core::ffi::c_void);
                lens.push((words * 2) as u16);
            }
            // SAFETY: pointers stay valid for the program's lifetime
            // (buffers are never freed); the shim copies the arrays.
            sys::esp!(unsafe { hub75_lcd_set_chain(i as i32, ptrs.as_ptr(), lens.as_ptr(), ptrs.len()) })?;
        }
        // SAFETY: both chains are built.
        sys::esp!(unsafe { hub75_lcd_start(0) })?;
        let pclk = 160_000_000 / u32::from(clk_div);
        Ok(Self {
            bufs,
            back: count - 1,
            single,
            refresh_hz: plan.refresh_hz(pclk),
        })
    }

    /// The buffer to encode the next frame into.
    pub fn back_mut(&mut self) -> &mut [u16] {
        // SAFETY: the back buffer is not referenced by the active DMA
        // chain (guaranteed by `present` waiting for the flip), or, when
        // `single`, the DMA engine only reads it (tearing, no UB: no
        // other Rust reference exists).
        unsafe { core::slice::from_raw_parts_mut(self.bufs[self.back], FRAME_WORDS) }
    }

    /// Show the back buffer. Waits (< 1 refresh, ~4 ms) until the DMA
    /// engine has switched, so the old front can be reused.
    pub fn present(&mut self) -> bool {
        if self.single {
            return true;
        }
        // SAFETY: plain FFI call.
        let ok = unsafe { hub75_lcd_flip(self.back as i32, 200) };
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
