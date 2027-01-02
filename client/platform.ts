// Presentation only. The Rust host independently validates the window, its
// origin and capabilities. The local dev server is shared by both hosts.
export function isWindowsDesktop(origin?: string, platform?: string) {
  return origin === 'http://tauri.localhost'
    || (origin === 'http://localhost:1428' && platform === 'Win32');
}

export const isWindows = isWindowsDesktop(globalThis.location?.origin, globalThis.navigator?.platform);

// The overlay title bar needs the whole header, including nested text and SVGs.
// Tauri's deep mode stops at controls. A bare attribute only hits the element itself.
export const macDragRegion = isWindows ? undefined : 'deep';
