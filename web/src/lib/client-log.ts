export const clientLogger = {
  warn(...args: unknown[]): void {
    globalThis.console?.warn?.(...args)
  },
}
