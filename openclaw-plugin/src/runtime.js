import { createPluginRuntimeStore } from "openclaw/plugin-sdk/runtime-store";

export const {
  setRuntime: setTetherRuntime,
  getRuntime: getTetherRuntime,
  tryGetRuntime: getOptionalTetherRuntime,
} = createPluginRuntimeStore({ pluginId: "tether", errorMessage: "Tether runtime not initialized" });
