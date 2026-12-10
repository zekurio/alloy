import { query } from "@solidjs/router"

import { api } from "@/api/client"
import type { AdminUser, AdminUserPage } from "@/api/schema.gen"

import { normalizeRole } from "./admin-user-role"

export type AdminUserRow = AdminUser

export type AdminUserEditableFields = {
  role: "admin" | "user"
  storageQuotaBytes: number | null
}

/**
 * One page of the admin user list. `search` is the trimmed username filter
 * ("" for none); `cursor` is null for the first page, which also carries the
 * `total` of every matching user.
 */
export const getAdminUsersPage = query(
  (search: string, cursor: string | null): Promise<AdminUserPage> =>
    api.listAdminUsers({
      query: { search: search || undefined, cursor: cursor ?? undefined },
    }),
  "adminUsers",
)

function adminUserEditableFields(user: AdminUserRow): AdminUserEditableFields {
  return {
    role: normalizeRole(user.role),
    storageQuotaBytes: user.storageQuotaBytes,
  }
}

/** The edited fields that differ from the stored user, or null if none do. */
export function adminUserFieldChanges(
  user: AdminUserRow,
  next: AdminUserEditableFields,
): Partial<AdminUserEditableFields> | null {
  const current = adminUserEditableFields(user)
  const changes: Partial<AdminUserEditableFields> = {}
  if (current.role !== next.role) changes.role = next.role
  if (current.storageQuotaBytes !== next.storageQuotaBytes) {
    changes.storageQuotaBytes = next.storageQuotaBytes
  }
  return Object.keys(changes).length > 0 ? changes : null
}

export function adminUserIsBanned(user: AdminUserRow): boolean {
  return user.adminSuspendedAt !== null
}
