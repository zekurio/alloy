//go:build !(linux || darwin || freebsd)

package media

func setPriority(pid, niceness int) error { return nil }
