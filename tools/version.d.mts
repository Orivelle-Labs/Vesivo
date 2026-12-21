export const frontendEntries: readonly string[];
export function resolveVersion(cwd?:string): {commit:string; tag:string|null; buildNumber:string; version:string; label:string};
