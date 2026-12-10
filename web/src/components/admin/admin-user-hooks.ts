import { t } from "@alloy/i18n"
import { revalidate } from "@solidjs/router"
import { action, createMemo, createSignal, type Accessor } from "solid-js"

import { api } from "@/api/client"
import { createInfiniteList } from "@/lib/infinite-list"
import { invalidateStorageUsage } from "@/lib/user-queries"

import {
  adminUserFieldChanges,
  adminUserIsBanned,
  getAdminUsersPage,
  type AdminUserEditableFields,
  type AdminUserRow,
} from "./admin-user-data"

/**
 * The user list for one search. `users()` and `total()` are async until the
 * first page lands: read them under a `<Loading>`, with an `<Errored>` for a
 * failed load.
 */
function useAdminUsersQuery(search: Accessor<string>) {
  const list = createInfiniteList({
    page: (cursor) => getAdminUsersPage(search(), cursor),
    id: (user) => user.id,
  })
  // The same query as the list's first page, so it shares that request.
  const firstPage = createMemo(() => getAdminUsersPage(search(), null))

  return {
    list,
    users: list.items,
    total: () => firstPage().total,
    hasNextPage: list.hasMore,
    isFetchingNextPage: list.loadingMore,
    fetchNextPage: list.loadMore,
  }
}

/**
 * The writes on one user row. Each reports the row it is working on, so
 * that row's menu stays disabled until it settles.
 */
function useAdminUserMutations(
  currentUserId: Accessor<string>,
  list: ReturnType<typeof useAdminUsersQuery>["list"],
) {
  const [busyId, setBusyId] = createSignal<string | null>(null)

  const onRow = async (user: AdminUserRow, write: () => Promise<void>) => {
    setBusyId(user.id)
    try {
      await write()
    } finally {
      setBusyId((current) => (current === user.id ? null : current))
    }
  }

  // Deleting changes the list's members and total, so it starts over.
  const remove = action(async function* (user: AdminUserRow) {
    await api.deleteAdminUser({ path: { userId: user.id } })
    yield
    revalidate(getAdminUsersPage.key)
  })

  // Role, status and quota changes keep the row where it is: the server's
  // answer replaces it in place.
  const update = action(async function* (
    user: AdminUserRow,
    changes: Partial<AdminUserEditableFields> & {
      status?: "active" | "disabled"
    },
  ) {
    const updated = await api.updateAdminUser({
      path: { userId: user.id },
      body: changes,
    })
    yield
    list.patch(user.id, updated)
    if (user.id === currentUserId() && "storageQuotaBytes" in changes) {
      invalidateStorageUsage()
    }
  })

  const onUpdate = (
    user: AdminUserRow,
    next: AdminUserEditableFields,
  ): Promise<void> => {
    const changes = adminUserFieldChanges(user, next)
    if (!changes) return Promise.resolve()

    if (user.id === currentUserId() && changes.role === "user") {
      return Promise.reject(
        new Error(
          t(
            "Demote yourself from the profile page after promoting another admin first.",
          ),
        ),
      )
    }

    return onRow(user, () => update(user, changes))
  }

  return {
    busyId,
    onDelete: (user: AdminUserRow) => onRow(user, () => remove(user)),
    onToggleStatus: (user: AdminUserRow) =>
      onRow(user, () =>
        update(user, {
          status: adminUserIsBanned(user) ? "active" : "disabled",
        }),
      ),
    onUpdate,
  }
}

export function useAdminUsers(
  currentUserId: Accessor<string>,
  search: Accessor<string>,
) {
  const users = useAdminUsersQuery(search)
  return { ...users, ...useAdminUserMutations(currentUserId, users.list) }
}
