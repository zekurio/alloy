interface ClientLogger {
  warn(...args: unknown[]): void
  error(...args: unknown[]): void
}

type ClientLogLevel = keyof ClientLogger

// The one place the app writes to the console (`no-console` is on
// everywhere else), so a later change of sink touches one file.
function write(level: ClientLogLevel, args: unknown[]): void {
  const sink = globalThis.console?.[level]
  if (!sink) return
  sink.apply(globalThis.console, args)
}

export const clientLogger: ClientLogger = {
  warn(...args) {
    write("warn", args)
  },
  error(...args) {
    write("error", args)
  },
}
