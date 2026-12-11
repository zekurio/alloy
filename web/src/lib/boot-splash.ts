/**
 * index.html paints a boot splash until the app can show something real.
 * The root layout removes it once the first route has rendered (guards and
 * the route's code included), so the shell never appears empty and then
 * pops in.
 */
export function removeBootSplash(): void {
  const splash = document.getElementById("boot-splash")
  if (!splash || "done" in splash.dataset) return
  splash.dataset.done = ""
  // Matches the splash's fade-out transition in index.html.
  window.setTimeout(() => splash.remove(), 300)
}
