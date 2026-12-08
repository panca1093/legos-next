package handlers

import (
	"crypto/rand"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"math/big"
	"strings"
	"time"

	"factory/internal/store"
)

type object = store.Object

func newID(prefix string) string {
	const alphabet = "0123456789ABCDEFGHJKMNPQRSTVWXYZ"
	var raw [16]byte
	millis := uint64(time.Now().UnixMilli())
	for i := 5; i >= 0; i-- {
		raw[i] = byte(millis)
		millis >>= 8
	}
	if _, err := rand.Read(raw[6:]); err != nil {
		panic(err)
	}
	n := new(big.Int).SetBytes(raw[:])
	var encoded [26]byte
	for i := len(encoded) - 1; i >= 0; i-- {
		encoded[i] = alphabet[n.Uint64()&31]
		n.Rsh(n, 5)
	}
	return prefix + "_" + string(encoded[:])
}

func secret(size int) string {
	data := make([]byte, size)
	if _, err := rand.Read(data); err != nil {
		panic(err)
	}
	return base64.RawURLEncoding.EncodeToString(data)
}

func timestamp() string { return time.Now().UTC().Format("2006-01-02T15:04:05.000Z") }

func encode(v any) string {
	data, err := json.Marshal(v)
	if err != nil {
		panic(err)
	}
	return string(data)
}

func stringValue(v any) string {
	s, _ := v.(string)
	return s
}

var errBadInput = errors.New("invalid input")

func parseList(value any) ([]string, error) {
	raw, ok := value.([]any)
	if value == nil {
		return nil, nil
	}
	if !ok {
		return nil, errBadInput
	}
	values := make([]string, 0, len(raw))
	for _, item := range raw {
		s, ok := item.(string)
		if !ok || strings.TrimSpace(s) == "" {
			return nil, fmt.Errorf("%w: expected a list of strings", errBadInput)
		}
		values = append(values, s)
	}
	return values, nil
}
