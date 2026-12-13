package syncclient

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"strings"
)

var (
	ErrChanged      = errors.New("VD_CHANGED")
	ErrSpaceMissing = errors.New("VD_SPACE_MISSING")
)

// Read the bounded response before decoding to distinguish a broken HTTP body
// from a complete response with invalid JSON. Only the latter invalidates an index.
func readResponseJSON(body io.Reader, limit int64, dst any) error {
	data, err := io.ReadAll(io.LimitReader(body, limit+1))
	defer clear(data)
	if err != nil {
		return ErrOffline
	}
	if int64(len(data)) > limit || json.Unmarshal(data, dst) != nil {
		return ErrProtocol
	}
	return nil
}

func (p *Profile) request(c *http.Client, method, route string, body io.Reader) (*http.Response, error) {
	return p.requestContext(context.Background(), c, method, route, body)
}

func (p *Profile) requestContext(ctx context.Context, c *http.Client, method, route string, body io.Reader) (*http.Response, error) {
	return p.requestHeaders(ctx, c, method, route, body, nil)
}

func (p *Profile) requestHeaders(ctx context.Context, c *http.Client, method, route string, body io.Reader, headers http.Header) (*http.Response, error) {
	var mode string
	path, _, _ := strings.Cut(route, "?")
	catalog := path == "/v1/projects" || strings.HasPrefix(path, "/v1/projects/")
	management := catalog && (method == http.MethodPatch || method == http.MethodDelete)
	devices := path == "/v1/devices" || strings.HasPrefix(path, "/v1/devices/")
	scoped := p.ProjectID != "" && !catalog && !devices
	if scoped {
		if !ValidID(p.ProjectID) || !strings.HasPrefix(route, "/v1/") {
			return nil, ErrCode
		}
		// A legacy server ignores unknown headers. A distinct path prevents
		// any write to its default store if the server is rolled back.
		route = "/v1/projects/" + p.ProjectID + "/" + strings.TrimPrefix(route, "/v1/")
	}
	req, err := http.NewRequestWithContext(traceSyncTransport(ctx, &mode), method, p.Address+route, body)
	if err != nil {
		return nil, ErrCode
	}
	if headers != nil {
		req.Header = headers.Clone()
	}
	req.Header.Set("Authorization", "Bearer "+p.Token)
	if path == "/v1/index" {
		req.Header.Set("X-Videron-Catalog-Version", "2")
	}
	if scoped {
		req.Header.Set("X-Videron-Project", p.ProjectID)
	}
	if method == "PUT" {
		req.Header.Set("If-None-Match", "*")
		req.Header.Set("X-Videron-Lineage", p.Lineage)
		req.Header.Set("Content-Type", "application/octet-stream")
	} else if catalog && body != nil {
		req.Header.Set("Content-Type", "application/json")
	}
	res, err := c.Do(req)
	if err != nil {
		return nil, connectionError(err)
	}
	if res.StatusCode >= 200 && res.StatusCode < 300 {
		if scoped && res.Header.Get("X-Videron-Project") != p.ProjectID {
			res.Body.Close()
			return nil, ErrProtocol
		}
		if mode != "" {
			p.Transport = mode
		}
		// Response.TLS describes the actual (possibly pooled) origin
		// connection that carried this request, including inside the tunnel.
		p.observeOrigin(res.TLS)
		return res, nil
	}
	res.Body.Close()
	if path == "/v1/backups" {
		switch res.StatusCode {
		case http.StatusNotFound, http.StatusMethodNotAllowed:
			if res.Header.Get("X-Videron-Backups-API") != "1" {
				return nil, ErrBackupsUnsupported
			}
			return nil, ErrBackupMissing
		case http.StatusInsufficientStorage:
			return nil, ErrServerBackups
		}
	}
	if path == "/v1/protect" {
		switch res.StatusCode {
		case http.StatusInsufficientStorage:
			return nil, ErrServerBackups
		case http.StatusServiceUnavailable:
			// A backup commit interrupted after publication may require
			// recovery on the server. Keep the client's encrypted stage.
			return nil, ErrOffline
		}
	}
	if devices {
		switch res.StatusCode {
		case http.StatusForbidden:
			return nil, ErrDeviceRelogin
		case http.StatusNotFound, http.StatusMethodNotAllowed:
			return nil, ErrDeviceUnsupported
		case http.StatusConflict:
			return nil, ErrDeviceCurrent
		}
	}
	switch res.StatusCode {
	case 401, 403:
		return nil, ErrAuth
	case http.StatusGone:
		if res.Header.Get("X-Videron-Project-Deleted") == "1" && res.Header.Get("X-Videron-Project") == p.ProjectID {
			return nil, ErrProjectDeleted
		}
		return nil, ErrProtocol
	case 412:
		if management {
			return nil, ErrProjectChanged
		}
		return nil, ErrChanged
	case 409:
		if management {
			return nil, ErrProjectExists
		}
		// Our writes use If-None-Match: *. Only a 412 means another peer
		// published this record first. A 409 rejects the target lineage.
		if method == http.MethodPut && (path == "/v1/main" || path == "/v1/file") {
			return nil, ErrSpace
		}
		return nil, ErrChanged
	case http.StatusMethodNotAllowed:
		if management {
			return nil, ErrProjectManagementUnsupported
		}
		return nil, fmt.Errorf("VD_SERVER_RESPONSE|HTTP %d", res.StatusCode)
	case 404:
		return nil, ErrSpaceMissing
	}
	return nil, fmt.Errorf("VD_SERVER_RESPONSE|HTTP %d", res.StatusCode)
}

// WaitChange waits for the server to broadcast a cursor newer than the caller's.
func (p *Profile) WaitChange(c *http.Client, cursor string) (string, error) {
	return p.WaitChangeContext(context.Background(), c, cursor)
}

func (p *Profile) WaitChangeContext(ctx context.Context, c *http.Client, cursor string) (string, error) {
	resp, err := p.requestContext(ctx, c, http.MethodGet, "/v1/events?since="+url.QueryEscape(cursor), nil)
	if err != nil {
		return "", err
	}
	defer resp.Body.Close()
	var event struct {
		Cursor string `json:"cursor"`
	}
	if err := readResponseJSON(resp.Body, 4096, &event); err != nil {
		return "", err
	}
	if event.Cursor == "" {
		return "", ErrProtocol
	}
	return event.Cursor, nil
}
