// Writes assets/i18n/<locale>.json from @alloy/i18n's catalogs, so the
// native app translates with the web app's messages. Run after changing a
// catalog:
//
//   pnpm --filter @alloy/i18n exec tsx ../desktop/app/scripts/generate-catalogs.ts
import { mkdirSync, writeFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { fileURLToPath } from "node:url"

import { LOCALES } from "../../../i18n/src/locales"

const here = dirname(fileURLToPath(import.meta.url))
const out = join(here, "../assets/i18n")
mkdirSync(out, { recursive: true })
for (const [locale, { languageTag, label, messages }] of Object.entries(
  LOCALES,
)) {
  if (Object.keys(messages).length === 0) continue
  const sorted = Object.fromEntries(
    Object.entries(messages).sort(([a], [b]) => a.localeCompare(b)),
  )
  const catalog = { label, languageTag, messages: sorted }
  writeFileSync(
    join(out, `${locale}.json`),
    `${JSON.stringify(catalog, null, 2)}\n`,
  )
  process.stdout.write(
    `wrote ${Object.keys(sorted).length} ${locale} messages\n`,
  )
}
