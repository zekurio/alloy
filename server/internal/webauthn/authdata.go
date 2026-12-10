package webauthn

import (
	"bytes"
	"encoding/binary"
)

// Authenticator data flag bits (WebAuthn §6.1).
const (
	flagUserPresent    = 1 << 0
	flagUserVerified   = 1 << 2
	flagBackupEligible = 1 << 3
	flagBackupState    = 1 << 4
	flagAttestedData   = 1 << 6
	flagExtensionData  = 1 << 7
)

// authenticatorData is parsed authenticator data. The slices alias the input.
type authenticatorData struct {
	rpIDHash []byte
	flags    byte
	counter  uint32
	// Present only with the attested-credential-data flag.
	aaguid       []byte
	credentialID []byte
	// publicKey is the credential public key as the legacy parser produced
	// it: decoded and re-encoded, so it may differ from the input bytes.
	publicKey []byte
	hasAttest bool
}

func (a authenticatorData) up() bool { return a.flags&flagUserPresent != 0 }
func (a authenticatorData) uv() bool { return a.flags&flagUserVerified != 0 }
func (a authenticatorData) be() bool { return a.flags&flagBackupEligible != 0 }
func (a authenticatorData) bs() bool { return a.flags&flagBackupState != 0 }

// firefoxBadEdDSAKey is the start of the COSE key Firefox 117 wrote for
// EdDSA credentials: a map header of 3 entries where there are 4, and text
// labels "OKP" and "Ed25519" where integers belong. The legacy parser patched
// the header to 4 entries before decoding, and so does this one.
var firefoxBadEdDSAKey = []byte{0xa3, 0x01, 0x63, 0x4f, 0x4b, 0x50, 0x03, 0x27, 0x20, 0x67, 0x45, 0x64, 0x32, 0x35, 0x35, 0x31, 0x39}

// parseAuthenticatorData ports SimpleWebAuthn's parseAuthenticatorData.
func parseAuthenticatorData(data []byte) (authenticatorData, error) {
	var out authenticatorData
	if len(data) < 37 {
		return out, verificationErrorf("Authenticator data was %d bytes, expected at least 37 bytes", len(data))
	}
	out.rpIDHash = data[0:32]
	out.flags = data[32]
	out.counter = binary.BigEndian.Uint32(data[33:37])
	pointer := 37

	if out.flags&flagAttestedData != 0 {
		if len(data)-pointer < 18 {
			return out, verificationErrorf("Authenticator data was too short for attested credential data")
		}
		out.hasAttest = true
		out.aaguid = data[pointer : pointer+16]
		pointer += 16
		idLen := int(binary.BigEndian.Uint16(data[pointer:]))
		pointer += 2
		if idLen > len(data)-pointer {
			return out, verificationErrorf("Credential ID ran past the end of authenticator data")
		}
		out.credentialID = data[pointer : pointer+idLen]
		pointer += idLen

		rest := data[pointer:]
		if bytes.HasPrefix(rest, firefoxBadEdDSAKey) {
			// Decode a patched copy; the input stays as signed.
			patched := bytes.Clone(rest)
			patched[0] = 0xa4
			rest = patched
		}
		key, _, err := decodeCBORFirst(rest)
		if err != nil {
			return out, verificationErrorf("Credential public key was not valid CBOR")
		}
		out.publicKey = encodeCBOR(key)
		// Advance by the re-encoded length, as the legacy parser did. An
		// item whose encoding was not the one tiny-cbor writes leaves the
		// pointer misaligned, which normally fails below. The pointer can
		// also end up past the end (a half-precision float re-encodes
		// longer); the legacy parser accepted that unless extension data
		// followed, and so does this one.
		pointer += len(out.publicKey)
	}

	if out.flags&flagExtensionData != 0 {
		if pointer >= len(data) {
			return out, verificationErrorf("Error decoding authenticator extensions: no data")
		}
		ext, _, err := decodeCBORFirst(data[pointer:])
		if err != nil {
			return out, verificationErrorf("Error decoding authenticator extensions: %v", err)
		}
		encoded := encodeCBOR(ext)
		if err := checkExtensionShape(ext); err != nil {
			return out, err
		}
		pointer += len(encoded)
	}

	// The pointer must land exactly at the end, otherwise too much data was
	// sent.
	if len(data) > pointer {
		return out, verificationErrorf("Leftover bytes detected while parsing authenticator data")
	}
	return out, nil
}

// checkExtensionShape reproduces which extension values the legacy
// convertMapToObjectDeep accepted: it ran `for (const [key, value] of input)`,
// which needs an iterable whose elements are themselves iterable.
func checkExtensionShape(ext cborValue) error {
	switch ext.kind {
	case cborMap, cborText:
		return nil
	case cborArray:
		for _, item := range ext.items {
			switch item.kind {
			case cborArray, cborText, cborMap, cborBytes:
			default:
				return verificationErrorf("Authenticator extension data was not a map")
			}
		}
		return nil
	}
	return verificationErrorf("Authenticator extension data was not a map")
}
