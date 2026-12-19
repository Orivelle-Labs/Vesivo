// One pinned runtime preparation path, with a separately reviewed phase-three file list.
process.argv.push('--phase3');
await import('../phase2/prepare-assets.mjs');
