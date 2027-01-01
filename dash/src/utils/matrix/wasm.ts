/**
 * Single shared loader for the display-core WASM renderer, with an
 * up-front capability check so browsers without WebAssembly (iOS
 * Lockdown Mode, JIT-disabled enterprise policies, CSPs without
 * wasm-unsafe-eval) go straight to the JS fallback instead of fetching
 * ~135 KB and failing.
 *
 * Append `?nowasm` to the URL to force the fallback path (handy for
 * testing the degraded experience on a normal browser).
 */

export const COLS = 64;
export const ROWS = 64;

/** Minimal type for what we use from the wasm module. */
export type WasmRenderer = {
  setSceneJson(json: string): void;
  tick(nowMs: number): Uint8Array;
  /**
   * Patch the time-of-day scenes' millisecond `now` in place (no-op for
   * other modes and while paused/off). Optional so an older cached
   * module without the export degrades to 1 Hz updates.
   */
  setLocalTime?(hour: number, minute: number, second: number, millis: number): void;
  /** Start a reaction overlay; returns its length in ms. Optional for older modules. */
  triggerOverlay?(json: string): number;
  /** Replace the doodle layer (64×64×3 RGB, black = clear) at alpha 0–255. */
  setDoodle?(rgb: Uint8Array, alpha: number): void;
  free(): void;
};
type WasmModule = { Renderer: new (w: number, h: number) => WasmRenderer };

// Smallest valid module: magic + version.
const MINIMAL_MODULE = new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00]);

let supported: boolean | null = null;

export function wasmSupported(): boolean {
  if (supported !== null) return supported;
  if (typeof window === "undefined") return true; // SSR: assume yes; client re-checks.
  try {
    if (new URLSearchParams(window.location.search).has("nowasm")) {
      supported = false;
      return supported;
    }
    supported =
      typeof WebAssembly === "object" &&
      typeof WebAssembly.validate === "function" &&
      WebAssembly.validate(MINIMAL_MODULE);
  } catch {
    supported = false;
  }
  return supported;
}

let loading: Promise<WasmModule | null> | null = null;

/** Resolves to the module, or null when WASM is unsupported / failed. */
export function loadWasm(): Promise<WasmModule | null> {
  // Browser only. The bundler drops the import from the server build on
  // this exact check; without it, Turbopack's server-side wasm loader makes
  // every page's function include all of node_modules (600 MB).
  if (typeof window === "undefined") return Promise.resolve(null);
  if (loading) return loading;
  if (!wasmSupported()) {
    loading = Promise.resolve(null);
    return loading;
  }
  loading = import("wasm-sim")
    .then((mod) => mod as unknown as WasmModule)
    .catch((err) => {
      console.error("display-core WASM failed to load; using fallback", err);
      supported = false;
      return null;
    });
  return loading;
}
