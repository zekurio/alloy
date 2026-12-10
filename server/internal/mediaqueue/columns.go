package mediaqueue

import (
	"fmt"
	"strings"
)

// ClearedStageSQL clears a clip's encode stage labels. It is an assignment
// list for an `update clip set` statement, for callers outside the queue
// that reset a clip's encode state.
const ClearedStageSQL = `encode_stage = null, encode_tier = null, encode_tier_index = null, encode_tier_count = null`

// publishedAtSQL is the write-once publish stamp: only public rows get one,
// and the first transition to ready and public wins, so a privacy round
// trip cannot bump a clip's feed position.
const publishedAtSQL = `published_at = coalesce(published_at, case when privacy = 'public' then now() end)`

// keepReadyStatusSQL keeps ready rows ready across a reprocess run, so
// stream access (gated on status = 'ready') keeps serving the committed
// assets meanwhile.
const keepReadyStatusSQL = `status = case when status = 'ready' then 'ready' else 'processing' end`

// completeRequestSQL settles the request a run served, given the
// placeholder of its id: the queue fields reset only when the row still
// carries that request, so a request made during the run survives it.
func completeRequestSQL(requestID string) string {
	owns := "encode_request_id = " + requestID + "::uuid"
	return fmt.Sprintf(`encode_request_id = case when %[1]s then null else encode_request_id end,
		encode_request_force = case when %[1]s then false else encode_request_force end,
		encode_requested_at = case when %[1]s then null else encode_requested_at end,
		encode_run_after = case when %[1]s then null else encode_run_after end,
		encode_priority = case when %[1]s then 90 else encode_priority end,
		encode_claimed_request_id = null`, owns)
}

// update builds an `update clip set ...` statement with numbered arguments.
type update struct {
	assigns []string
	args    []any
}

// arg adds an argument and returns its placeholder.
func (u *update) arg(v any) string {
	u.args = append(u.args, v)
	return fmt.Sprintf("$%d", len(u.args))
}

// set assigns an argument to a column.
func (u *update) set(column string, v any) {
	u.assigns = append(u.assigns, column+" = "+u.arg(v))
}

// raw adds a literal assignment list.
func (u *update) raw(assignments string) {
	u.assigns = append(u.assigns, assignments)
}

// ownedByRun renders the statement guarded by the run's lease.
func (u *update) ownedByRun(clipID, runID string) string {
	return "update clip set " + strings.Join(u.assigns, ", ") +
		" where id = " + u.arg(clipID) + " and encode_run_id = " + u.arg(runID) + " returning id"
}
