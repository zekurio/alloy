import type { UploadLimits } from "./upload-limits"

/** Public server metadata returned by `/api/server-info`. */
export interface ServerInfo {
  /** Informational application SemVer. */
  version: string
  uploadLimits: UploadLimits
}
