package webauthn

import (
	"crypto"
	"crypto/ecdsa"
	"crypto/ed25519"
	"crypto/elliptic"
	"crypto/rsa"
	"crypto/sha1"
	"crypto/sha256"
	"crypto/sha512"
	"crypto/x509"
	"encoding/asn1"
	"math/big"
	"slices"
)

// COSE key parameters and algorithm identifiers
// (https://www.iana.org/assignments/cose/cose.xhtml).
const (
	coseKeyKty = 1
	coseKeyAlg = 3
	coseKeyCrv = -1 // also RSA n and AKP pub
	coseKeyX   = -2 // also RSA e
	coseKeyY   = -3

	coseKtyOKP = 1
	coseKtyEC2 = 2
	coseKtyRSA = 3
	coseKtyAKP = 7

	coseCrvP256    = 1
	coseCrvP384    = 2
	coseCrvP521    = 3
	coseCrvEd25519 = 6

	AlgES256   = -7
	AlgEdDSA   = -8
	AlgES384   = -35
	AlgES512   = -36
	AlgPS256   = -37
	AlgPS384   = -38
	AlgPS512   = -39
	AlgES256K  = -47
	AlgMLDSA44 = -48
	AlgMLDSA65 = -49
	AlgMLDSA87 = -50
	AlgRS256   = -257
	AlgRS384   = -258
	AlgRS512   = -259
	AlgRS1     = -65535
)

// SupportedAlgorithms are the credential algorithms offered at registration
// and accepted in a new credential, in order of preference.
//
// The legacy server offered SimpleWebAuthn's default: EdDSA, ES256 and
// RS256, with ML-DSA-44 first when the Node runtime could verify it (Node 24
// can). The Go standard library has no ML-DSA, so it is not offered here.
var SupportedAlgorithms = []int{AlgEdDSA, AlgES256, AlgRS256}

// coseAlgs and coseCrvs are the values SimpleWebAuthn's isCOSEAlg and
// isCOSECrv accept. Those test membership in Object.values() of a numeric
// TypeScript enum, which holds the member names as well as the numbers, so a
// name given as a text string passes the test too.
var coseAlgs = map[float64]string{
	AlgES256: "ES256", AlgEdDSA: "EdDSA", AlgES384: "ES384", AlgES512: "ES512",
	AlgPS256: "PS256", AlgPS384: "PS384", AlgPS512: "PS512", AlgES256K: "ES256K",
	AlgMLDSA44: "ML_DSA_44", AlgMLDSA65: "ML_DSA_65", AlgMLDSA87: "ML_DSA_87",
	AlgRS256: "RS256", AlgRS384: "RS384", AlgRS512: "RS512", AlgRS1: "RS1",
}

var coseCrvs = map[float64]string{
	coseCrvP256: "P256", coseCrvP384: "P384", coseCrvP521: "P521",
	coseCrvEd25519: "ED25519", 8: "SECP256K1",
}

func inEnum(v cborValue, enum map[float64]string) bool {
	switch v.kind {
	case cborNumber:
		_, ok := enum[v.num]
		return ok
	case cborText:
		for _, name := range enum {
			if name == string(v.raw) {
				return true
			}
		}
	}
	return false
}

func isNumber(v cborValue, n float64) bool { return v.kind == cborNumber && v.num == n }

// coseHash maps an algorithm to its hash (mapCoseAlgToWebCryptoHashAlgName).
func coseHash(alg cborValue) (crypto.Hash, error) {
	if alg.kind == cborNumber {
		switch alg.num {
		case AlgRS1:
			return crypto.SHA1, nil
		case AlgES256, AlgPS256, AlgRS256:
			return crypto.SHA256, nil
		case AlgES384, AlgPS384, AlgRS384:
			return crypto.SHA384, nil
		case AlgES512, AlgPS512, AlgRS512, AlgEdDSA:
			return crypto.SHA512, nil
		}
	}
	return 0, verificationErrorf("Could not map COSE alg value to a hash algorithm")
}

type rsaScheme uint8

const (
	rsaPKCS1 rsaScheme = iota + 1
	rsaPSS
)

// coseRSAScheme maps an algorithm to its key algorithm
// (mapCoseAlgToWebCryptoKeyAlgName), keeping the two RSA schemes and
// reporting the others as a non-RSA algorithm.
func coseRSAScheme(alg cborValue) (rsaScheme, error) {
	if alg.kind == cborNumber {
		switch alg.num {
		case AlgRS256, AlgRS384, AlgRS512, AlgRS1:
			return rsaPKCS1, nil
		case AlgPS256, AlgPS384, AlgPS512:
			return rsaPSS, nil
		case AlgEdDSA, AlgES256, AlgES384, AlgES512, AlgES256K, AlgMLDSA44, AlgMLDSA65, AlgMLDSA87:
			return 0, verificationErrorf("Unexpected RSA key algorithm")
		}
	}
	return 0, verificationErrorf("Could not map COSE alg value to a key algorithm")
}

func digest(h crypto.Hash, data []byte) []byte {
	switch h {
	case crypto.SHA1:
		sum := sha1.Sum(data)
		return sum[:]
	case crypto.SHA256:
		sum := sha256.Sum256(data)
		return sum[:]
	case crypto.SHA384:
		sum := sha512.Sum384(data)
		return sum[:]
	default:
		sum := sha512.Sum512(data)
		return sum[:]
	}
}

// coseKeyAlgorithm returns the alg of a stored or new COSE public key, which
// must be a number.
func coseKeyAlgorithm(key cborValue) (float64, error) {
	alg, ok := key.getInt(coseKeyAlg)
	if !ok || alg.kind != cborNumber {
		return 0, verificationErrorf("Credential public key was missing numeric alg")
	}
	return alg.num, nil
}

// verifyCOSESignature ports SimpleWebAuthn's isoCrypto.verify for a COSE
// public key. override is the hash algorithm of a packed attestation
// statement, or a zero value when there is none.
func verifyCOSESignature(key cborValue, signature, data []byte, override cborValue) (bool, error) {
	if key.kind != cborMap {
		return false, verificationErrorf("Credential public key was not a map")
	}
	kty, _ := key.getInt(coseKeyKty)
	switch {
	case isNumber(kty, coseKtyEC2):
		return verifyCOSEEC2(key, signature, data, override)
	case isNumber(kty, coseKtyRSA):
		return verifyCOSERSA(key, signature, data, override)
	case isNumber(kty, coseKtyOKP):
		return verifyCOSEOKP(key, signature, data)
	case isNumber(kty, coseKtyAKP):
		alg, _ := key.getInt(coseKeyAlg)
		pub, _ := key.getInt(coseKeyCrv)
		if !alg.truthy() {
			return false, verificationErrorf("Public key was missing alg (AKP)")
		}
		if !inEnum(alg, coseAlgs) {
			return false, verificationErrorf("Public key had invalid alg (AKP)")
		}
		if !pub.truthy() {
			return false, verificationErrorf("Public key was missing pub (AKP)")
		}
		return false, verificationErrorf("ML-DSA public keys are not supported")
	}
	return false, verificationErrorf("Signature verification with public key of this kty is not supported")
}

func verifyCOSEEC2(key cborValue, signature, data []byte, override cborValue) (bool, error) {
	crv, _ := key.getInt(coseKeyCrv)
	if !inEnum(crv, coseCrvs) {
		return false, verificationErrorf("unknown COSE curve")
	}
	var curve elliptic.Curve
	var size int
	switch {
	case isNumber(crv, coseCrvP256):
		curve, size = elliptic.P256(), 32
	case isNumber(crv, coseCrvP384):
		curve, size = elliptic.P384(), 48
	case isNumber(crv, coseCrvP521):
		curve, size = elliptic.P521(), 66
	default:
		return false, verificationErrorf("Unexpected COSE crv value (EC2)")
	}
	r, s, err := unwrapEC2Signature(signature, size)
	if err != nil {
		return false, err
	}
	alg, _ := key.getInt(coseKeyAlg)
	x, _ := key.getInt(coseKeyX)
	y, _ := key.getInt(coseKeyY)
	if !alg.truthy() {
		return false, verificationErrorf("Public key was missing alg (EC2)")
	}
	if !x.truthy() {
		return false, verificationErrorf("Public key was missing x (EC2)")
	}
	if !y.truthy() {
		return false, verificationErrorf("Public key was missing y (EC2)")
	}
	if x.kind != cborBytes || y.kind != cborBytes {
		return false, verificationErrorf("Public key coordinates were not byte strings (EC2)")
	}
	point := make([]byte, 0, 1+len(x.raw)+len(y.raw))
	point = append(append(append(point, 0x04), x.raw...), y.raw...)
	pub, err := ecdsa.ParseUncompressedPublicKey(curve, point)
	if err != nil {
		return false, verificationErrorf("Public key was not a valid point (EC2)")
	}
	hashAlg := alg
	if override.truthy() {
		hashAlg = override
	}
	h, err := coseHash(hashAlg)
	if err != nil {
		return false, err
	}
	return ecdsa.Verify(pub, digest(h, data), r, s), nil
}

func verifyCOSERSA(key cborValue, signature, data []byte, override cborValue) (bool, error) {
	alg, _ := key.getInt(coseKeyAlg)
	n, _ := key.getInt(coseKeyCrv)
	e, _ := key.getInt(coseKeyX)
	if !alg.truthy() {
		return false, verificationErrorf("Public key was missing alg (RSA)")
	}
	if !inEnum(alg, coseAlgs) {
		return false, verificationErrorf("Public key had invalid alg (RSA)")
	}
	if !n.truthy() {
		return false, verificationErrorf("Public key was missing n (RSA)")
	}
	if !e.truthy() {
		return false, verificationErrorf("Public key was missing e (RSA)")
	}
	if n.kind != cborBytes || e.kind != cborBytes {
		return false, verificationErrorf("Public key parameters were not byte strings (RSA)")
	}
	scheme, err := coseRSAScheme(alg)
	if err != nil {
		return false, err
	}
	// The key's own hash must map even when the override replaces it.
	h, err := coseHash(alg)
	if err != nil {
		return false, err
	}
	if override.truthy() {
		if h, err = coseHash(override); err != nil {
			return false, err
		}
	}
	pub, err := rsaPublicKey(n.raw, e.raw)
	if err != nil {
		return false, err
	}
	return verifyRSA(pub, scheme, h, signature, data)
}

func rsaPublicKey(n, e []byte) (*rsa.PublicKey, error) {
	exp := new(big.Int).SetBytes(e)
	if !exp.IsInt64() || exp.Int64() < 2 || exp.Int64() > 1<<31-1 {
		return nil, verificationErrorf("Public key exponent was not usable (RSA)")
	}
	return &rsa.PublicKey{N: new(big.Int).SetBytes(n), E: int(exp.Int64())}, nil
}

func verifyRSA(pub *rsa.PublicKey, scheme rsaScheme, h crypto.Hash, signature, data []byte) (bool, error) {
	if scheme == rsaPSS {
		// The salt is as long as the hash. WebCrypto could not import a PSS
		// key with SHA-1, so that pairing fails as it did.
		if h == crypto.SHA1 {
			return false, verificationErrorf("Unexpected RSA-PSS hash (RSA)")
		}
		err := rsa.VerifyPSS(pub, h, digest(h, data), signature, &rsa.PSSOptions{SaltLength: h.Size(), Hash: h})
		return err == nil, nil
	}
	return rsa.VerifyPKCS1v15(pub, h, digest(h, data), signature) == nil, nil
}

func verifyCOSEOKP(key cborValue, signature, data []byte) (bool, error) {
	alg, _ := key.getInt(coseKeyAlg)
	crv, _ := key.getInt(coseKeyCrv)
	x, _ := key.getInt(coseKeyX)
	if !alg.truthy() {
		return false, verificationErrorf("Public key was missing alg (OKP)")
	}
	if !inEnum(alg, coseAlgs) {
		return false, verificationErrorf("Public key had invalid alg (OKP)")
	}
	if !crv.truthy() {
		return false, verificationErrorf("Public key was missing crv (OKP)")
	}
	if !x.truthy() {
		return false, verificationErrorf("Public key was missing x (OKP)")
	}
	if !isNumber(crv, coseCrvEd25519) {
		return false, verificationErrorf("Unexpected COSE crv value (OKP)")
	}
	if x.kind != cborBytes || len(x.raw) != ed25519.PublicKeySize {
		return false, verificationErrorf("Public key was not a valid Ed25519 key (OKP)")
	}
	return ed25519.Verify(ed25519.PublicKey(x.raw), data, signature), nil
}

// verifyCertSignature verifies a signature with the public key of an
// attestation certificate (convertX509PublicKeyToCOSE, then verify). The
// override is always present on this path.
func verifyCertSignature(cert *x509.Certificate, signature, data []byte, override cborValue) (bool, error) {
	switch pub := cert.PublicKey.(type) {
	case *ecdsa.PublicKey:
		var size int
		switch pub.Curve {
		case elliptic.P256():
			size = 32
		case elliptic.P384():
			size = 48
		default:
			return false, verificationErrorf("Certificate public key contained unexpected namedCurve (EC2)")
		}
		r, s, err := unwrapEC2Signature(signature, size)
		if err != nil {
			return false, err
		}
		h, err := coseHash(override)
		if err != nil {
			return false, err
		}
		return ecdsa.Verify(pub, digest(h, data), r, s), nil
	case *rsa.PublicKey:
		// The certificate's key is treated as RS256, so the scheme is
		// always PKCS #1 v1.5 and only the hash follows the override.
		h, err := coseHash(override)
		if err != nil {
			return false, err
		}
		return verifyRSA(pub, rsaPKCS1, h, signature, data)
	}
	return false, verificationErrorf("Certificate public key contained unexpected algorithm ID")
}

// unwrapEC2Signature splits an ASN.1 ECDSA-Sig-Value into r and s, padding or
// trimming each to the curve's component size the way SimpleWebAuthn did
// before handing the raw signature to WebCrypto.
func unwrapEC2Signature(signature []byte, size int) (*big.Int, *big.Int, error) {
	var sig struct{ R, S asn1.RawValue }
	// Bytes after the SEQUENCE are ignored, as the legacy ASN.1 parser did.
	if _, err := asn1.Unmarshal(signature, &sig); err != nil {
		return nil, nil, verificationErrorf("Signature was not a valid ASN.1 ECDSA signature")
	}
	r, err := normalizeComponent(sig.R, size)
	if err != nil {
		return nil, nil, err
	}
	s, err := normalizeComponent(sig.S, size)
	if err != nil {
		return nil, nil, err
	}
	return new(big.Int).SetBytes(r), new(big.Int).SetBytes(s), nil
}

func normalizeComponent(v asn1.RawValue, size int) ([]byte, error) {
	if v.Class != asn1.ClassUniversal || v.Tag != asn1.TagInteger || v.IsCompound {
		return nil, verificationErrorf("Signature was not a valid ASN.1 ECDSA signature")
	}
	b := v.Bytes
	switch {
	case len(b) <= size:
		// Shorter components are left-padded, which SetBytes does.
		return b, nil
	case len(b) == size+1 && b[0] == 0 && b[1]&0x80 != 0:
		return b[1:], nil
	}
	return nil, verificationErrorf("Invalid signature component length %d, expected %d", len(b), size)
}

// isSupportedAlgorithm reports whether a new credential's alg is offered.
func isSupportedAlgorithm(alg float64) bool {
	return slices.ContainsFunc(SupportedAlgorithms, func(a int) bool { return float64(a) == alg })
}
