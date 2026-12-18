import { defineSetupPluginEntry } from "openclaw/plugin-sdk/channel-core";
import { tetherPlugin } from "./src/channel.js";

export default defineSetupPluginEntry(tetherPlugin);
