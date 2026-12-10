package webauthn

import (
	"bytes"
	"crypto/x509"
	"crypto/x509/pkix"
	"encoding/asn1"
	"time"
)

// Attestation statement formats.
//
// Registration asks for attestation "none", and browsers then send fmt
// "none", or "packed" self-attestation, which carries no identifying
// certificate. The legacy verifier (SimpleWebAuthn) also verified the
// "android-key", "android-safetynet", "apple" and "tpm" formats, which reach
// the server only from a client that ignores the conveyance preference; they
// are not ported and are refused. "packed" with a certificate and "fido-u2f"
// are ported with the legacy server's configuration: no trust anchors and no
// metadata service, so their certificate chains are not validated, exactly
// as before.

var oidFIDOGenCEAAGUID = asn1.ObjectIdentifier{1, 3, 6, 1, 4, 1, 45724, 1, 1, 4}

type attestationInput struct {
	stmt           cborValue
	authData       []byte
	clientDataHash []byte
	parsed         authenticatorData
	now            time.Time
}

func verifyAttestation(format string, in attestationInput) (bool, error) {
	switch format {
	case "none":
		// `attStmt.size > 0`: only a non-empty map fails, and a missing or
		// null statement throws on the property read.
		switch in.stmt.kind {
		case cborNull, cborUndefined:
			return false, verificationErrorf("None attestation had no attestation statement")
		case cborMap:
			if in.stmt.mapLen() > 0 {
				return false, verificationErrorf("None attestation had unexpected attestation statement")
			}
		}
		return true, nil
	case "packed":
		return verifyPacked(in)
	case "fido-u2f":
		return verifyFIDOU2F(in)
	}
	return false, verificationErrorf("Unsupported Attestation Format: %s", format)
}

// attStmt reads a member of the statement map; a statement that is not a
// map threw on the legacy `.get` call.
func attStmt(stmt cborValue, key string) (cborValue, error) {
	if stmt.kind != cborMap {
		return cborValue{}, verificationErrorf("Attestation statement was not a map")
	}
	v, _ := stmt.getText(key)
	return v, nil
}

func verifyPacked(in attestationInput) (bool, error) {
	sig, err := attStmt(in.stmt, "sig")
	if err != nil {
		return false, err
	}
	x5c, _ := attStmt(in.stmt, "x5c")
	alg, _ := attStmt(in.stmt, "alg")
	if !sig.truthy() {
		return false, verificationErrorf("No attestation signature provided in attestation statement (Packed)")
	}
	if !alg.truthy() {
		return false, verificationErrorf("Attestation statement did not contain alg (Packed)")
	}
	if !inEnum(alg, coseAlgs) {
		return false, verificationErrorf("Attestation statement contained invalid alg (Packed)")
	}
	if sig.kind != cborBytes {
		return false, verificationErrorf("Attestation signature was not a byte string (Packed)")
	}
	signed := concat(in.authData, in.clientDataHash)

	if !x5c.truthy() {
		// Self attestation: signed with the credential key itself.
		key, _, err := decodeCBORFirst(in.parsed.publicKey)
		if err != nil {
			return false, verificationErrorf("Credential public key was not valid CBOR")
		}
		return verifyCOSESignature(key, sig.raw, signed, alg)
	}

	leaf, err := leafCertificate(x5c)
	if err != nil {
		return false, err
	}
	subject, err := subjectAttributes(leaf.RawSubject)
	if err != nil {
		return false, err
	}
	if subject["OU"] != "Authenticator Attestation" {
		return false, verificationErrorf(`Certificate OU was not "Authenticator Attestation" (Packed|Full)`)
	}
	if subject["CN"] == "" {
		return false, verificationErrorf("Certificate CN was empty (Packed|Full)")
	}
	if subject["O"] == "" {
		return false, verificationErrorf("Certificate O was empty (Packed|Full)")
	}
	if len([]rune(subject["C"])) != 2 {
		return false, verificationErrorf("Certificate C was not two-character ISO 3166 code (Packed|Full)")
	}
	if leaf.BasicConstraintsValid && leaf.IsCA {
		return false, verificationErrorf("Certificate basic constraints CA was not `false` (Packed|Full)")
	}
	if leaf.Version != 3 {
		return false, verificationErrorf("Certificate version was not `3` (ASN.1 value of 2) (Packed|Full)")
	}
	if leaf.NotBefore.After(in.now) {
		return false, verificationErrorf("Certificate not good before %s (Packed|Full)", leaf.NotBefore)
	}
	if leaf.NotAfter.Before(in.now) {
		return false, verificationErrorf("Certificate not good after %s (Packed|Full)", leaf.NotAfter)
	}
	for _, ext := range leaf.Extensions {
		if !ext.Id.Equal(oidFIDOGenCEAAGUID) {
			continue
		}
		var value []byte
		if _, err := asn1.Unmarshal(ext.Value, &value); err != nil {
			return false, verificationErrorf("Certificate extension id-fido-gen-ce-aaguid was malformed (Packed|Full)")
		}
		if !bytes.Equal(value, in.parsed.aaguid) {
			return false, verificationErrorf("Certificate extension id-fido-gen-ce-aaguid was present but not equal to attestation statement AAGUID (Packed|Full)")
		}
		break
	}
	// No metadata statements and no trust anchors for "packed": the legacy
	// verifier skipped path validation in that case.
	return verifyCertSignature(leaf, sig.raw, signed, alg)
}

func verifyFIDOU2F(in attestationInput) (bool, error) {
	key, _, err := decodeCBORFirst(in.parsed.publicKey)
	if err != nil {
		return false, verificationErrorf("Credential public key was not valid CBOR")
	}
	x, _ := key.getInt(coseKeyX)
	y, _ := key.getInt(coseKeyY)
	if !x.truthy() {
		return false, verificationErrorf("COSE public key was missing x")
	}
	if x.kind != cborBytes || (y.truthy() && y.kind != cborBytes) {
		return false, verificationErrorf("COSE public key coordinates were not byte strings")
	}
	publicKey := []byte{0x04}
	publicKey = append(publicKey, x.raw...)
	if y.truthy() {
		publicKey = append(publicKey, y.raw...)
	}
	signed := concat([]byte{0x00}, in.parsed.rpIDHash, in.clientDataHash, in.parsed.credentialID, publicKey)

	sig, err := attStmt(in.stmt, "sig")
	if err != nil {
		return false, err
	}
	x5c, _ := attStmt(in.stmt, "x5c")
	if !x5c.truthy() {
		return false, verificationErrorf("No attestation certificate provided in attestation statement (FIDOU2F)")
	}
	if !sig.truthy() {
		return false, verificationErrorf("No attestation signature provided in attestation statement (FIDOU2F)")
	}
	if sig.kind != cborBytes {
		return false, verificationErrorf("Attestation signature was not a byte string (FIDOU2F)")
	}
	// FIDO says the AAGUID must be zero here.
	if !bytes.Equal(in.parsed.aaguid, make([]byte, 16)) {
		return false, verificationErrorf("AAGUID was not expected value")
	}
	leaf, err := leafCertificate(x5c)
	if err != nil {
		return false, err
	}
	// No trust anchors for "fido-u2f": path validation was skipped.
	return verifyCertSignature(leaf, sig.raw, signed, cborValue{kind: cborNumber, num: AlgES256})
}

func leafCertificate(x5c cborValue) (*x509.Certificate, error) {
	if x5c.kind != cborArray || len(x5c.items) == 0 || x5c.items[0].kind != cborBytes {
		return nil, verificationErrorf("Attestation certificate chain was malformed")
	}
	cert, err := x509.ParseCertificate(x5c.items[0].raw)
	if err != nil {
		return nil, verificationErrorf("Attestation certificate could not be parsed")
	}
	return cert, nil
}

// subjectAttributes reads C, O, OU and CN the way the legacy
// getCertificateInfo did: the first attribute of each RDN, later RDNs
// overwriting earlier ones.
func subjectAttributes(raw []byte) (map[string]string, error) {
	var rdns pkix.RDNSequence
	if rest, err := asn1.Unmarshal(raw, &rdns); err != nil || len(rest) > 0 {
		return nil, verificationErrorf("Certificate subject could not be parsed")
	}
	names := map[string]string{
		"2.5.4.6": "C", "2.5.4.10": "O", "2.5.4.11": "OU", "2.5.4.3": "CN",
	}
	out := map[string]string{}
	for _, rdn := range rdns {
		if len(rdn) == 0 {
			continue
		}
		if key, ok := names[rdn[0].Type.String()]; ok {
			if s, ok := rdn[0].Value.(string); ok {
				out[key] = s
			}
		}
	}
	return out, nil
}

func concat(parts ...[]byte) []byte {
	n := 0
	for _, p := range parts {
		n += len(p)
	}
	out := make([]byte, 0, n)
	for _, p := range parts {
		out = append(out, p...)
	}
	return out
}
