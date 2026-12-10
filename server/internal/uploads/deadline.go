package uploads

import (
	"time"

	"github.com/zekurio/alloy/server/internal/storage"
)

// ticketState is what the deadline rules read from an upload ticket.
type ticketState struct {
	ExpiresAt time.Time
	UsedAt    *time.Time
}

// completedUploadDeadline is the pending clip's deadline after its bytes
// were completed at usedAt.
func completedUploadDeadline(usedAt time.Time, uploadTTLSec int) time.Time {
	return usedAt.Add(time.Duration(uploadTTLSec) * time.Second)
}

// completedUploadMatches reports whether a staged object is exactly the
// upload the ticket declared.
func completedUploadMatches(object storage.Info, bytes int64, contentType string) bool {
	return object.Size == bytes && object.ContentType == contentType
}

// completedUploadPersistenceSatisfied: a terminal completion CAS may lose
// only because its exact ticket won first.
func completedUploadPersistenceSatisfied(adopted bool, refreshedUsedAt *time.Time, found bool) bool {
	return adopted || (found && refreshedUsedAt != nil)
}

type finalizationAction int

const (
	finalizeRecover finalizationAction = iota
	finalizeUsable
	finalizeExpired
)

// pendingUploadFinalizationAction decides what finalize does with a ticket.
// Exact bytes can close an unused ticket's storage-to-database crash window
// even after its original expiry. A used ticket never gets a second grace.
func pendingUploadFinalizationAction(ticket ticketState, expectedBytes int64, contentType string, object storage.Info, uploadCleanupAt *time.Time, now time.Time) finalizationAction {
	if ticket.UsedAt == nil && completedUploadMatches(object, expectedBytes, contentType) {
		return finalizeRecover
	}
	if uploadTicketCanFinalize(ticket, uploadCleanupAt, now) {
		return finalizeUsable
	}
	return finalizeExpired
}

// uploadTicketCanFinalize: an unused ticket until it expires, a used one
// until the deadline its completion extended.
func uploadTicketCanFinalize(ticket ticketState, uploadCleanupAt *time.Time, now time.Time) bool {
	if ticket.UsedAt == nil {
		return ticket.ExpiresAt.After(now)
	}
	return uploadCleanupAt != nil && uploadCleanupAt.After(now)
}

// uploadTicketCanAcceptBytes: only an unused ticket before its expiry.
func uploadTicketCanAcceptBytes(ticket ticketState, now time.Time) bool {
	return ticket.UsedAt == nil && ticket.ExpiresAt.After(now)
}

// pendingUploadCleanupStillDue re-checks, under the row lock, that the
// deadline a cleanup selected is still the clip's and has passed.
func pendingUploadCleanupStillDue(selected time.Time, current *time.Time, dueAtLock bool) bool {
	return dueAtLock && current != nil && current.Equal(selected)
}
