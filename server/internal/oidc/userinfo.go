package oidc

import (
	"context"
	"fmt"
	"net/http"
	"regexp"
)

// bearerToken is visible ASCII only (an RFC 7230 header value without
// whitespace). The legacy server checked this because Node's Headers threw
// an error quoting the whole Authorization header; Go would send it, but a
// token that is not a valid header value is a broken provider either way.
var bearerToken = regexp.MustCompile(`^[\x21-\x7E]+$`)

// userInfo calls the userinfo endpoint. With the openid scope it is the
// OpenID request (discovered endpoint, JSON or signed JWT response, sub
// required and matched against the ID token's); without it, a plain OAuth
// GET of Settings.UserInfoURL whose JSON object, if any, is taken as is.
// expectedSubject "" skips the subject match.
func (c *Client) userInfo(ctx context.Context, meta *metadata, accessToken, expectedSubject string) (map[string]any, error) {
	const stage = StageUserInfo
	if !bearerToken.MatchString(accessToken) {
		return nil, failf(stage, msgMalformedToken, "access token has characters outside visible ASCII")
	}
	if c.s.usesOpenID() {
		return c.openIDUserInfo(ctx, meta, accessToken, expectedSubject)
	}
	if c.s.UserInfoURL == "" {
		return map[string]any{}, nil
	}
	req, err := http.NewRequest(http.MethodGet, c.s.UserInfoURL, nil)
	if err != nil {
		return nil, fail(stage, GenericMessage, err)
	}
	req.Header.Set("Authorization", "Bearer "+accessToken)
	res, err := do(ctx, stage, c.follow, req, c.userInfoTimeout)
	if err != nil {
		if e, ok := err.(*Error); ok && e.Message == msgTimeout {
			// A plain fetch timeout was not an openid-client error, so the
			// browser saw the generic message.
			e.Message = GenericMessage
		}
		return nil, err
	}
	if res.status < 200 || res.status > 299 {
		return nil, failf(stage, fmt.Sprintf("OAuth provider user info request failed with HTTP %d.", res.status), "userinfo answered HTTP %d", res.status)
	}
	var body any
	if err := decodeJSON(res.body, &body); err != nil {
		return nil, fail(stage, GenericMessage, err)
	}
	if obj, ok := body.(map[string]any); ok {
		return obj, nil
	}
	return map[string]any{}, nil
}

func (c *Client) openIDUserInfo(ctx context.Context, meta *metadata, accessToken, expectedSubject string) (map[string]any, error) {
	const stage = StageUserInfo
	endpoint, err := meta.endpoint(stage, "userinfo_endpoint")
	if err != nil {
		return nil, err
	}
	req, err := http.NewRequest(http.MethodGet, endpoint.String(), nil)
	if err != nil {
		return nil, fail(stage, GenericMessage, err)
	}
	req.Header.Set("Accept", "application/json, application/jwt")
	req.Header.Set("Authorization", "Bearer "+accessToken)
	res, err := do(ctx, stage, c.manual, req, c.timeout)
	if err != nil {
		return nil, err
	}
	if hasChallenge(res) {
		return nil, failf(stage, GenericMessage, "userinfo answered HTTP %d with a WWW-Authenticate challenge", res.status)
	}
	if res.status != http.StatusOK {
		return nil, failf(stage, msgStatus, "userinfo answered HTTP %d", res.status)
	}
	var claims map[string]any
	if res.contentType() == "application/jwt" {
		t, err := parseJWT(stage, string(res.body), algChecker(stage, meta, "userinfo_signing_alg_values_supported", ""), c.now().Unix())
		if err != nil {
			return nil, err
		}
		if _, ok := t.claims["aud"]; ok {
			if err := c.checkAudience(stage, t.claims); err != nil {
				return nil, err
			}
		}
		if _, ok := t.claims["iss"]; ok {
			if err := c.checkIssuer(stage, meta, t.claims); err != nil {
				return nil, err
			}
		}
		if err := c.verifySignature(ctx, stage, meta, t); err != nil {
			return nil, err
		}
		claims = t.claims
	} else {
		if claims, err = jsonObject(stage, res, "application/json"); err != nil {
			return nil, err
		}
	}
	sub, ok := claims["sub"].(string)
	if !ok || sub == "" {
		return nil, failf(stage, msgInvalid, "userinfo response has no sub")
	}
	if expectedSubject != "" && sub != expectedSubject {
		return nil, failf(stage, msgAttribute, "userinfo sub does not match the ID token")
	}
	return claims, nil
}
