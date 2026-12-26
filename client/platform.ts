// Presentation only. The Rust host independently validates the window, its
// origin and capabilities. The local dev server is shared by both hosts.
export function isWindowsDesktop(origin?: string, platform?: string) {
  return origin === 'http://tauri.localhost'
    || (origin === 'http://localhost:1428' && platform === 'Win32');
}

export const isWindows = isWindowsDesktop(globalThis.location?.origin, globalThis.navigator?.platform);
