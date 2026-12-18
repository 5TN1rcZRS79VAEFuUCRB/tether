// Tether keeps no secrets in OpenClaw config: the bot device's keys live in
// its tether-cli data folder (owner-only files), so there is nothing to collect.
export const secretTargetRegistryEntries = [];
export function collectRuntimeConfigAssignments() {}
