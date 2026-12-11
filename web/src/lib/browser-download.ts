import { clientLogger } from "./client-log"

interface BrowserDownloadOptions {
  filename?: string
  rel?: string
}

export function startBrowserDownload(
  url: string,
  options: BrowserDownloadOptions = {},
): boolean {
  try {
    const anchor = document.createElement("a")
    anchor.href = url
    if (options.filename) anchor.download = options.filename
    // "external" keeps the router's document click handler off this anchor;
    // without `download` it would treat a same-origin API URL as a page and
    // navigate the app to it.
    anchor.rel = options.rel ? `${options.rel} external` : "external"
    anchor.style.display = "none"
    document.body.append(anchor)
    anchor.click()
    anchor.remove()
    return true
  } catch (cause) {
    clientLogger.warn("[download] Failed to start browser download.", cause)
    return false
  }
}
