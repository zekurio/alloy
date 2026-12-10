import { t, tp } from "@alloy/i18n"
import { createSignal, Errored, latest, Loading, Show } from "solid-js"

import { ListEmpty } from "@/components/feedback/empty-state"
import { publicConfig } from "@/lib/public-config"
import { useDebouncedValue } from "@/lib/use-debounced-value"
import { Button } from "@/ui/components/button"
import {
  InputGroup,
  InputGroupAddon,
  InputGroupButton,
  InputGroupInput,
} from "@/ui/components/input-group"
import { LoadingState } from "@/ui/components/loading-state"
import { Spinner } from "@/ui/components/spinner"
import { SearchIcon, XIcon } from "@/ui/icons"

import { adminLoadError } from "./admin-load-error"
import { InviteDialog } from "./admin-passkey-link"
import { useAdminUsers } from "./admin-user-hooks"
import { UsersList } from "./admin-user-list"

export function AdminUsersCard(props: { currentUserId: string }) {
  const [search, setSearch] = createSignal("")
  // The list follows the box once typing pauses, so the box itself never
  // waits on a request.
  const normalizedSearch = useDebouncedValue(() => search().trim(), 250)
  const adminUsers = useAdminUsers(() => props.currentUserId, normalizedSearch)
  // A new search has no rows yet; the previous ones would answer the wrong
  // question, so a spinner stands in until it lands. Revalidating the same
  // search keeps the rows on screen.
  const searching = () => latest(normalizedSearch) !== normalizedSearch()

  return (
    // Search and revalidation keep the controls mounted after the first load.
    <Loading fallback={<LoadingState variant="panel" />}>
      <div class="flex flex-col gap-3">
        <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
          <span class="text-foreground-muted text-sm tabular-nums">
            <Errored fallback={null}>
              {adminUsers.total()} {tp(adminUsers.total(), "user", "users")}
            </Errored>
          </span>
          <div class="flex w-full items-center gap-2 sm:w-auto">
            <InputGroup class="w-full sm:max-w-xs">
              <InputGroupAddon>
                <SearchIcon />
              </InputGroupAddon>
              <InputGroupInput
                value={search()}
                onInput={(event) => setSearch(event.currentTarget.value)}
                placeholder={t("Search users")}
                aria-label={t("Search users")}
              />
              <Show when={search()}>
                <InputGroupAddon align="inline-end">
                  <InputGroupButton
                    size="icon-xs"
                    variant="ghost"
                    aria-label={t("Clear search")}
                    onClick={() => setSearch("")}
                  >
                    <XIcon />
                  </InputGroupButton>
                </InputGroupAddon>
              </Show>
            </InputGroup>
            {/* An invite makes a passkey account. With passkeys off, people
                join by signing in with the provider. */}
            <Show when={publicConfig().passkeyEnabled}>
              <InviteDialog />
            </Show>
          </div>
        </div>
        <Errored fallback={adminLoadError(t("Failed to load users"))}>
          <Show
            when={!searching()}
            fallback={
              <div class="text-foreground-muted grid place-items-center py-3">
                <Spinner class="size-4" />
              </div>
            }
          >
            <Show
              when={adminUsers.users().length > 0}
              fallback={
                <ListEmpty
                  title={
                    normalizedSearch() ? t("No users found") : t("No users yet")
                  }
                />
              }
            >
              <UsersList
                users={adminUsers.users()}
                currentUserId={props.currentUserId}
                busyId={adminUsers.busyId()}
                onUpdate={adminUsers.onUpdate}
                onToggleStatus={adminUsers.onToggleStatus}
                onDelete={adminUsers.onDelete}
              />
              <Show when={adminUsers.hasNextPage()}>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  class="self-center"
                  disabled={adminUsers.isFetchingNextPage()}
                  onClick={() => void adminUsers.fetchNextPage()}
                >
                  {adminUsers.isFetchingNextPage()
                    ? t("Loading…")
                    : t("Load more")}
                </Button>
              </Show>
            </Show>
          </Show>
        </Errored>
      </div>
    </Loading>
  )
}
