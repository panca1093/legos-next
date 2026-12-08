package store

import (
	"crypto/rand"
	"crypto/sha256"
	"encoding/base64"
	"time"
)

const PairingTTL = 10 * time.Minute

// NewPairingCode stores only the code's digest; the plaintext is returned once.
func (s *Store) NewPairingCode(createdBy string) (string, time.Time, error) {
	raw := make([]byte, 12)
	if _, err := rand.Read(raw); err != nil {
		return "", time.Time{}, err
	}
	code, expires := base64.RawURLEncoding.EncodeToString(raw), time.Now().Add(PairingTTL)
	digest := sha256.Sum256([]byte(code))
	if _, err := s.Exec("DELETE FROM pairing_codes WHERE expires_at<?", time.Now().Unix()); err != nil {
		return "", time.Time{}, err
	}
	_, err := s.Exec("INSERT INTO pairing_codes(digest,expires_at,created_by) VALUES(?,?,?)", digest[:], expires.Unix(), createdBy)
	return code, expires, err
}
