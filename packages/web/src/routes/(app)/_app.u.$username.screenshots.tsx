import { createFileRoute, redirect } from "@tanstack/react-router"

import { parseProfileClipSearch } from "@/lib/profile-all-search"

// Screenshots are part of the profile's Posts view now; old links land
// there with the Screenshots filter on.
export const Route = createFileRoute("/(app)/_app/u/$username/screenshots")({
  validateSearch: parseProfileClipSearch,
  beforeLoad: ({ params, search }) => {
    throw redirect({
      to: "/u/$username/all",
      params: { username: params.username },
      search: { ...search, media: "image" },
      replace: true,
    })
  },
})
