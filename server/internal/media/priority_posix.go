//go:build linux || darwin || freebsd

package media

import "syscall"

func setPriority(pid, niceness int) error {
	return syscall.Setpriority(syscall.PRIO_PROCESS, pid, niceness)
}
