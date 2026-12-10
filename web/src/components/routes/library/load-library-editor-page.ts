/** Loads the full-screen upload editor chunk, for the app shell and the web upload flow. */
export async function loadLibraryEditorPage() {
  const module = await import("./library-editor-page")
  return { default: module.LibraryEditorPage }
}
