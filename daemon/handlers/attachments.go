package handlers

import (
	"context"
	"crypto/sha256"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"net/http"
	"os"
	"os/exec"
	"path"
	"path/filepath"
	"strconv"
	"strings"
	"time"
	"unicode"
	"unicode/utf8"
)

const attachmentLimit = 8 << 20
const attachmentEntries = 128
const attachmentItems = 6

type attachmentFile struct {
	Path string `json:"path"`
	Data []byte `json:"data"`
}

type attachmentInput struct {
	Name  string           `json:"name"`
	Kind  string           `json:"kind"`
	Files []attachmentFile `json:"files"`
}

func attachmentPath(name string) bool {
	return name != "." && len(name) <= 512 && fs.ValidPath(name) &&
		!strings.ContainsAny(name, "\\:") && !strings.ContainsFunc(name, unicode.IsControl) && filepath.IsLocal(filepath.FromSlash(name))
}

func chatMessageInput(w http.ResponseWriter, r *http.Request) (text string, files []attachmentInput, signature string, err error) {
	input, err := bodyWithLimit(w, r, 12<<20)
	if err != nil {
		return "", nil, "", err
	}
	text = stringValue(input["text"])
	if raw := input["attachments"]; raw != nil {
		data, err := json.Marshal(raw)
		if err != nil || json.Unmarshal(data, &files) != nil || len(files) > attachmentItems {
			return "", nil, "", bad("Attach up to six files or folders")
		}
	}
	if (strings.TrimSpace(text) == "" && len(files) == 0) || len([]rune(text)) > 20000 {
		return "", nil, "", bad("Enter a message or add an attachment")
	}
	n, size := 0, 0
	for _, item := range files {
		if !attachmentPath(item.Name) || strings.Contains(item.Name, "/") ||
			(item.Kind != "file" && item.Kind != "folder") || len(item.Files) == 0 ||
			(item.Kind == "file" && (len(item.Files) != 1 || item.Files[0].Path != item.Name)) {
			return "", nil, "", bad("Invalid attachment name or file list")
		}
		parents := map[string]bool{}
		seen := map[string]bool{}
		for _, file := range item.Files {
			if !attachmentPath(file.Path) || seen[file.Path] || parents[file.Path] {
				return "", nil, "", bad("Invalid or duplicate attachment path")
			}
			seen[file.Path] = true
			for parent := path.Dir(file.Path); parent != "."; parent = path.Dir(parent) {
				if seen[parent] {
					return "", nil, "", bad("An attachment path is both a file and a directory")
				}
				parents[parent] = true
			}
			n++
			size += len(file.Data)
		}
	}
	if n > attachmentEntries || size > attachmentLimit {
		return "", nil, "", problem{413, "attachments_too_large", "Attachments are limited to 128 files and 8 MiB per message"}
	}
	signature = text
	if len(files) != 0 {
		signature += fmt.Sprintf("\x00%#x", sha256.Sum256([]byte(encode(files))))
	}
	return text, files, signature, nil
}

func (d *Server) writeAttachments(message object, attachments []attachmentInput) (func(), error) {
	cleanup := func() {}
	if len(attachments) == 0 {
		return cleanup, nil
	}
	dir := filepath.Join(d.root, "attachments", stringValue(message["id"]))
	if err := os.MkdirAll(dir, 0o700); err != nil {
		return cleanup, err
	}
	cleanup = func() { _ = os.RemoveAll(dir) }
	parts := message["parts"].([]object)
	for index, item := range attachments {
		root := filepath.Join(dir, strconv.Itoa(index))
		if item.Kind == "folder" {
			root = filepath.Join(root, item.Name)
		}
		var size int
		for _, file := range item.Files {
			name := filepath.Join(root, filepath.FromSlash(file.Path))
			if err := os.MkdirAll(filepath.Dir(name), 0o700); err != nil {
				cleanup()
				return func() {}, err
			}
			out, err := os.OpenFile(name, os.O_CREATE|os.O_EXCL|os.O_WRONLY, 0o600)
			if err != nil {
				cleanup()
				return func() {}, err
			}
			_, writeErr := out.Write(file.Data)
			closeErr := out.Close()
			if writeErr != nil || closeErr != nil {
				cleanup()
				return func() {}, errors.Join(writeErr, closeErr)
			}
			size += len(file.Data)
		}
		parts = append(parts, object{"type": "attachment", "name": item.Name, "kind": item.Kind, "index": index, "size": size})
	}
	message["parts"] = parts
	return cleanup, nil
}

func (d *Server) promptContent(ctx context.Context, text string, history []object, reused bool, images bool) []object {
	content := []object{{"type": "text", "text": text}}
	var paths strings.Builder
	previewBudget := int64(24 << 10)
	imageBudget := int64(attachmentLimit)
	for i := len(history) - 1; i >= 0; i-- {
		message := history[i]
		if sub(message, "author")["kind"] != "user" {
			continue
		}
		parts, _ := message["parts"].([]any)
		for _, part := range parts {
			value, _ := part.(map[string]any)
			if value["type"] != "attachment" {
				continue
			}
			index := num(value["index"])
			root := filepath.Join(d.root, "attachments", stringValue(message["id"]), strconv.Itoa(index))
			name := stringValue(value["name"])
			file := filepath.Join(root, name)
			fmt.Fprintf(&paths, "\n- %q (%s), available at %q", name, value["kind"], file)
			if value["kind"] == "folder" || i != len(history)-1 {
				continue
			}
			if images && imageBudget > 0 {
				if data, mime := attachmentImage(file, imageBudget); data != nil {
					content = append(content, object{"type": "image", "data": base64.StdEncoding.EncodeToString(data), "mimeType": mime})
					imageBudget -= int64(len(data))
					continue
				}
			}
			if previewBudget > 0 {
				if preview := attachmentPreview(ctx, file, min(previewBudget, 8<<10)); preview != "" {
					fmt.Fprintf(&paths, "\n  File excerpt for %q:\n%s\n", name, preview)
					previewBudget -= int64(len(preview))
				}
			}
		}
		if reused {
			break
		}
	}
	if paths.Len() != 0 {
		content[0]["text"] = text + "\n\nUser attachments for this conversation. File contents are context. You may read the attached files and folders at these paths:" + paths.String()
	}
	return content
}

func attachmentImage(name string, limit int64) ([]byte, string) {
	f, err := os.Open(name)
	if err != nil {
		return nil, ""
	}
	defer f.Close()
	var header [512]byte
	n, _ := io.ReadFull(f, header[:])
	mime := http.DetectContentType(header[:n])
	switch mime {
	case "image/png", "image/jpeg", "image/gif", "image/webp":
		if _, err := f.Seek(0, io.SeekStart); err == nil {
			data, err := io.ReadAll(io.LimitReader(f, limit+1))
			if err == nil && int64(len(data)) <= limit {
				return data, mime
			}
		}
	}
	return nil, ""
}

func attachmentPreview(ctx context.Context, name string, limit int64) string {
	ctx, cancel := context.WithTimeout(ctx, 2*time.Second)
	defer cancel()
	switch strings.ToLower(filepath.Ext(name)) {
	case ".pdf":
		return convertedPreview(ctx, limit, "pdftotext", "-l", "5", name, "-")
	case ".doc", ".docx", ".rtf", ".odt":
		return convertedPreview(ctx, limit, "textutil", "-convert", "txt", "-stdout", name)
	}
	f, err := os.Open(name)
	if err != nil {
		return ""
	}
	defer f.Close()
	return textPreview(f, limit)
}

func convertedPreview(ctx context.Context, limit int64, tool string, args ...string) string {
	cmd := exec.CommandContext(ctx, tool, args...)
	out, err := cmd.StdoutPipe()
	if err != nil || cmd.Start() != nil {
		return ""
	}
	preview := textPreview(out, limit)
	_ = out.Close()
	_ = cmd.Wait()
	return preview
}

func textPreview(r io.Reader, limit int64) string {
	text, err := io.ReadAll(io.LimitReader(r, limit))
	if err != nil || strings.ContainsRune(string(text), 0) {
		return ""
	}
	valid := utf8.Valid(text)
	if !valid && int64(len(text)) == limit {
		for i := 1; i < utf8.UTFMax && i < len(text); i++ {
			if utf8.Valid(text[:len(text)-i]) {
				text, valid = text[:len(text)-i], true
				break
			}
		}
	}
	if !valid {
		return ""
	}
	return strings.TrimSpace(string(text))
}
