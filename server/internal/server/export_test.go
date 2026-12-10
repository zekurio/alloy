package server

// SetSteamGridDBBaseURL points apps built afterwards at a fake SteamGridDB
// and returns a function that restores the default.
func SetSteamGridDBBaseURL(url string) func() {
	prev := steamGridDBBaseURL
	steamGridDBBaseURL = url
	return func() { steamGridDBBaseURL = prev }
}
