// Writes assets/themes.json from the web app's bundled theme presets, so the
// native app offers the same themes with the same colors. Run after changing
// packages/ui/src/lib/theme-presets*.ts:
//
//   pnpm --filter @alloy/i18n exec tsx ../desktop/app/scripts/generate-themes.ts
import { writeFileSync } from "node:fs"
import { dirname, join } from "node:path"
import { fileURLToPath } from "node:url"

import { BUILTIN_THEMES } from "../../../ui/src/lib/theme-presets"

const here = dirname(fileURLToPath(import.meta.url))
const themes = BUILTIN_THEMES.map((family) => ({
  id: family.id,
  label: family.label,
  variants: family.variants.map((variant) => ({
    id: variant.id,
    label: variant.label,
    appearance: variant.appearance,
    colors: variant.colors,
  })),
}))
const out = join(here, "../assets/themes.json")
writeFileSync(out, `${JSON.stringify(themes, null, 2)}\n`)
process.stdout.write(`wrote ${themes.length} themes to ${out}\n`)
