import { t } from "@/i18n"
import { UNCATEGORISED_GAME_ID } from "@/lib/contracts"

export function gameDisplayName(game: { id: string; name: string }): string {
  return game.id === UNCATEGORISED_GAME_ID ? t("Uncategorised") : game.name
}
