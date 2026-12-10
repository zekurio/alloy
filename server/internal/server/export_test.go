package server

import "github.com/zekurio/alloy/server/internal/httpx"

// SetTimeouts replaces the client stall deadlines of handlers built
// afterwards.
func (a *App) SetTimeouts(t httpx.Timeouts) { a.timeouts = &t }

// SetSteamGridDBBaseURL points apps built afterwards at a fake SteamGridDB
// and returns a function that restores the default.
func SetSteamGridDBBaseURL(url string) func() {
	prev := steamGridDBBaseURL
	steamGridDBBaseURL = url
	return func() { steamGridDBBaseURL = prev }
}
