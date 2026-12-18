import { defineChannelPluginEntry } from "openclaw/plugin-sdk/channel-core";
import { tetherPlugin } from "./src/channel.js";
import { setTetherRuntime } from "./src/runtime.js";

export default defineChannelPluginEntry({
  id: "tether",
  name: "Tether",
  description: "Tether channel plugin",
  plugin: tetherPlugin,
  setRuntime: setTetherRuntime,
});
