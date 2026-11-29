/* tslint:disable */
/* eslint-disable */

export class Renderer {
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Create a renderer for a `width × height` matrix. Sized to match
     * the panel (default 64×64).
     */
    constructor(width: number, height: number);
    /**
     * Replace the doodle layer: 64×64×3 RGB bytes (black =
     * transparent) at `alpha` 0–255. An empty slice or zero alpha
     * hides it.
     */
    setDoodle(rgb: Uint8Array, alpha: number): void;
    /**
     * Patch the injected local wall-clock time of the active scene
     * without a JSON round-trip. The time-of-day scenes (tetris,
     * aquarium, city) read `now` — tetris animates its drop sequence
     * off `millis` — so call this every frame, before `tick`, with
     * the browser's local `Date` (hours/minutes/seconds/ms). A no-op
     * for other modes, and while the panel is paused/off (the frame
     * freezes, mirroring the driver's freeze-on-pause).
     */
    setLocalTime(hour: number, minute: number, second: number, millis: number): void;
    /**
     * Replace the renderable state (entries + panel scroll/pause/flash).
     * Pass a JSON string; we parse here so the JS shape is whatever
     * `serde` accepts on `Scene`.
     */
    setSceneJson(json: string): void;
    /**
     * Render the current frame into the pixel buffer and return the
     * RGBA bytes. `now_ms` is the caller's monotonic clock — pass the
     * requestAnimationFrame timestamp (or `performance.now()`); steps
     * advance from elapsed time unless the panel is paused/off, so
     * animations resume exactly where they froze. JS wraps the result
     * as a Uint8ClampedArray and feeds it to ImageData; wasm-bindgen
     * copies the bytes once on return — 16KiB at rAF is negligible.
     */
    tick(now_ms: number): Uint8Array;
    /**
     * Start a reaction overlay (`display_core::overlay::OverlayEvent`
     * JSON — the same payload broadcast to the panel). Replaces any
     * overlay already playing. Returns its length in milliseconds so
     * the caller knows how long to keep the render loop running.
     */
    triggerOverlay(json: string): number;
}

export function init(): void;
