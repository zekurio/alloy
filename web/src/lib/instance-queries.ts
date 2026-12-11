import { query } from "@solidjs/router"

import { api } from "@/api/client"

/**
 * The public instance info (`getInstance`): version and effective upload
 * limits. Revalidate `getInstanceInfo.key` after an admin changes the limits.
 */
export const getInstanceInfo = query(() => api.getInstance(), "instance")
