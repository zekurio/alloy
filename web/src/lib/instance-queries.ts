import { query } from "@solidjs/router"

import { api } from "@/api/client"

/**
 * The public instance info (`getInstance`): version, effective upload limits
 * and whether upload-time game identification is available. Revalidate
 * `getInstanceInfo.key` after an admin changes the limits.
 */
export const getInstanceInfo = query(() => api.getInstance(), "instance")
