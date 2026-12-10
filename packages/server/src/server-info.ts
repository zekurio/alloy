import type { ServerInfo } from "@alloy/contracts"

import packageJson from "../../../package.json" with { type: "json" }
import { configStore } from "./config/store"

/** Public, unauthenticated server metadata. */
export function buildServerInfo(): ServerInfo {
  return {
    version: packageJson.version,
    uploadLimits: configStore.get("uploadLimits"),
  }
}
