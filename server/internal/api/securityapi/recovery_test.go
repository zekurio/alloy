package securityapi_test

import (
	"net/url"
	"testing"
	"time"

	"github.com/zekurio/alloy/server/internal/spectest"
)

func TestRecoveryKey(t *testing.T) {
	f := newFixture(t)
	m := f.member()

	status := func(t *testing.T) *string {
		t.Helper()
		res := spectest.Check(t, m.client.Get("/api/v1/me/recovery-key").Expect(t, 200), "getMyRecoveryKey")
		var body struct {
			CreatedAt *string `json:"createdAt"`
		}
		res.JSON(t, &body)
		return body.CreatedAt
	}
	type newKey struct {
		RecoveryKey string `json:"recoveryKey"`
		CreatedAt   string `json:"createdAt"`
	}
	rotate := func(t *testing.T) newKey {
		t.Helper()
		res := spectest.Check(t, m.client.Do("POST", "/api/v1/me/recovery-key", nil).Expect(t, 200), "rotateMyRecoveryKey")
		var key newKey
		res.JSON(t, &key)
		return key
	}

	if got := status(t); got != nil {
		t.Fatalf("createdAt %q without a key", *got)
	}
	old := rotate(t)
	if got := status(t); got == nil || *got != old.CreatedAt {
		t.Fatalf("createdAt %v, want %s", got, old.CreatedAt)
	}
	if _, err := f.identity.StartRecovery(f.ctx, m.user.Username, old.RecoveryKey); err != nil {
		t.Fatalf("first key does not open the account: %v", err)
	}

	time.Sleep(2 * time.Millisecond)
	current := rotate(t)
	if current.RecoveryKey == old.RecoveryKey {
		t.Fatal("rotation kept the key")
	}
	if got := status(t); got == nil || *got != current.CreatedAt {
		t.Fatalf("createdAt %v, want %s", got, current.CreatedAt)
	}
	if _, err := f.identity.StartRecovery(f.ctx, m.user.Username, old.RecoveryKey); err == nil {
		t.Fatal("the replaced key still opens the account")
	}
	if _, err := f.identity.StartRecovery(f.ctx, m.user.Username, current.RecoveryKey); err != nil {
		t.Fatalf("the new key does not open the account: %v", err)
	}

	// Listed regardless, refused to rotate while passkeys are off.
	f.settings.set(func(s *fakeSettings) { s.passkeyEnabled = false })
	status(t)
	res := m.client.Do("POST", "/api/v1/me/recovery-key", nil)
	expectCode(t, spectest.Check(t, res, "rotateMyRecoveryKey"), 400, "passkeys_disabled")

	expectCode(t, spectest.Check(t, f.anon.Get("/api/v1/me/recovery-key"), "getMyRecoveryKey"), 401, "unauthorized")
	expectCode(t, spectest.Check(t, f.anon.Do("POST", "/api/v1/me/recovery-key", nil), "rotateMyRecoveryKey"), 401, "unauthorized")
}

type linkedAccount struct {
	ID        string `json:"id"`
	AccountID string `json:"accountId"`
}

func (m member) linkedAccounts(t *testing.T) []linkedAccount {
	t.Helper()
	res := spectest.Check(t, m.client.Get("/api/v1/me/accounts").Expect(t, 200), "listMyLinkedAccounts")
	var body struct{ Items []linkedAccount }
	res.JSON(t, &body)
	return body.Items
}

func TestListMyLinkedAccounts(t *testing.T) {
	f := newFixture(t)
	m := f.member()
	if got := m.linkedAccounts(t); len(got) != 0 {
		t.Fatalf("accounts %+v", got)
	}
	f.link(m.user.ID, "first")
	f.link(m.user.ID, "second")
	f.link(f.member().user.ID, "foreign")
	// Listed while the provider is off.
	got := m.linkedAccounts(t)
	if len(got) != 2 || got[0].AccountID != "first" || got[1].AccountID != "second" {
		t.Fatalf("accounts %+v", got)
	}
	expectCode(t, spectest.Check(t, f.anon.Get("/api/v1/me/accounts"), "listMyLinkedAccounts"), 401, "unauthorized")
}

func TestUnlinkMyAccount(t *testing.T) {
	f := newFixture(t)
	f.settings.set(func(s *fakeSettings) { s.oidcUsable = true })
	m := f.member()
	accountID := "user|42 /x"
	f.link(m.user.ID, accountID)
	path := "/api/v1/me/accounts/" + url.PathEscape(accountID)

	// The only sign-in method stays. The check runs before the existence
	// check, so a user with no method is refused even for an unknown id.
	expectCode(t, spectest.Check(t, m.client.Do("DELETE", path, nil), "unlinkMyAccount"), 400, "last_sign_in_method")
	expectCode(t, spectest.Check(t, f.member().client.Do("DELETE", "/api/v1/me/accounts/unknown", nil), "unlinkMyAccount"), 400, "last_sign_in_method")
	// A passkey counts only while passkeys are on.
	f.storedPasskey(m.user.ID)
	f.settings.set(func(s *fakeSettings) { s.passkeyEnabled = false })
	expectCode(t, spectest.Check(t, m.client.Do("DELETE", path, nil), "unlinkMyAccount"), 400, "last_sign_in_method")
	f.settings.set(func(s *fakeSettings) { s.passkeyEnabled = true })

	expectCode(t, spectest.Check(t, m.client.Do("DELETE", "/api/v1/me/accounts/unknown", nil), "unlinkMyAccount"), 404, "not_found")
	expectCode(t, spectest.Check(t, m.client.Do("DELETE", "/api/v1/me/accounts/%20%09", nil), "unlinkMyAccount"), 400, "validation_failed")

	// Surrounding whitespace is trimmed.
	res := m.client.Do("DELETE", "/api/v1/me/accounts/"+url.PathEscape("  "+accountID+" "), nil)
	spectest.Check(t, res.Expect(t, 204), "unlinkMyAccount")
	if got := m.linkedAccounts(t); len(got) != 0 {
		t.Fatalf("accounts %+v", got)
	}

	// Another user's identity is not found and stays linked.
	other := f.member()
	f.link(other.user.ID, "theirs")
	expectCode(t, spectest.Check(t, m.client.Do("DELETE", "/api/v1/me/accounts/theirs", nil), "unlinkMyAccount"), 404, "not_found")
	if got := other.linkedAccounts(t); len(got) != 1 {
		t.Fatalf("other's accounts %+v", got)
	}

	expectCode(t, spectest.Check(t, f.anon.Do("DELETE", path, nil), "unlinkMyAccount"), 401, "unauthorized")
}
