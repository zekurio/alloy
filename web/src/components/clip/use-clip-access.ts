import type { Accessor } from "solid-js"

import { isAdmin } from "@/lib/auth-access"
import { currentSession } from "@/lib/session"

/** Owners and admins manage a clip; the server re-checks every action. */
export function useClipAccess(authorId: Accessor<string>) {
  const admin = () => isAdmin(currentSession())
  const isOwner = () => currentSession()?.user.id === authorId()
  return {
    isAdmin: admin,
    isOwner,
    canManage: () => isOwner() || admin(),
  }
}
