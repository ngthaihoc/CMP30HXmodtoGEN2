package main

import (
	"encoding/json"
	"errors"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"sync/atomic"
	"testing"
	"time"
)

func TestUpdateSelectRelease(t *testing.T) {
	tests := []struct {
		name           string
		current        string
		dismissed      string
		releases       []githubRelease
		wantAvailable  bool
		wantLatest     string
		wantPrerelease bool
	}{
		{
			name:    "stable ignores older and rc",
			current: "v3.5.0",
			releases: []githubRelease{
				{TagName: "v3.5.0"},
				{TagName: "v3.4.9"},
				{TagName: "v3.6.0-rc1", Prerelease: true},
			},
			wantAvailable: false,
		},
		{
			name:    "stable picks newer stable over higher rc",
			current: "v3.5.0",
			releases: []githubRelease{
				{TagName: "v3.6.0-rc1", Prerelease: true},
				{TagName: "v3.5.1"},
			},
			wantAvailable:  true,
			wantLatest:     "v3.5.1",
			wantPrerelease: false,
		},
		{
			name:    "rc picks matching stable over newer rc",
			current: "v3.5.0-rc1",
			releases: []githubRelease{
				{TagName: "v3.5.0-rc2", Prerelease: true},
				{TagName: "v3.5.0"},
			},
			wantAvailable:  true,
			wantLatest:     "v3.5.0",
			wantPrerelease: false,
		},
		{
			name:    "rc compares rc number numerically",
			current: "v3.5.0-rc2",
			releases: []githubRelease{
				{TagName: "v3.5.0-rc10", Prerelease: true},
			},
			wantAvailable:  true,
			wantLatest:     "v3.5.0-rc10",
			wantPrerelease: true,
		},
		{
			name:    "numeric minor comparison skips draft and invalid tag",
			current: "v3.9.0",
			releases: []githubRelease{
				{TagName: "v3.10.0"},
				{TagName: "v3.11.0", Draft: true},
				{TagName: "bad-tag"},
			},
			wantAvailable:  true,
			wantLatest:     "v3.10.0",
			wantPrerelease: false,
		},
		{
			name:      "dismissed version suppressed until newer version exists",
			current:   "v3.5.0",
			dismissed: "v3.5.1",
			releases: []githubRelease{
				{TagName: "v3.5.1"},
			},
			wantAvailable: false,
		},
		{
			name:      "newer version after dismissed is shown",
			current:   "v3.5.0",
			dismissed: "v3.5.1",
			releases: []githubRelease{
				{TagName: "v3.5.1"},
				{TagName: "v3.5.2"},
			},
			wantAvailable:  true,
			wantLatest:     "v3.5.2",
			wantPrerelease: false,
		},
		{
			name:    "rejects mismatched prerelease flags",
			current: "v3.5.0-rc1",
			releases: []githubRelease{
				{TagName: "v3.5.1", Prerelease: true},
				{TagName: "v3.5.2-rc1", Prerelease: false},
			},
			wantAvailable: false,
		},
		{
			name:    "unparseable current version returns none",
			current: "dev-build",
			releases: []githubRelease{
				{TagName: "v9.9.9"},
			},
			wantAvailable: false,
		},
		{
			name:    "order independent highest valid tag wins",
			current: "v3.5.0",
			releases: []githubRelease{
				{TagName: "v3.7.0"},
				{TagName: "v3.5.1"},
				{TagName: "v3.6.2"},
			},
			wantAvailable:  true,
			wantLatest:     "v3.7.0",
			wantPrerelease: false,
		},
		{
			name:    "rejects malformed leading zero rc0 and whitespace tags",
			current: "v3.5.0-rc1",
			releases: []githubRelease{
				{TagName: "v03.6.0"},
				{TagName: "v3.6.0-rc0", Prerelease: true},
				{TagName: "v3.6.0-rc01", Prerelease: true},
				{TagName: " v3.6.0 "},
				{TagName: "3.6.0"},
				{TagName: "v3.6"},
				{TagName: "v3.6.0-beta1", Prerelease: true},
			},
			wantAvailable: false,
		},
		{
			name:      "dismissed tag higher than candidate suppresses lower candidate",
			current:   "v3.5.0",
			dismissed: "v3.5.2",
			releases: []githubRelease{
				{TagName: "v3.5.1"},
				{TagName: "v3.5.2"},
			},
			wantAvailable: false,
		},
	}

	for _, tc := range tests {
		t.Run(tc.name, func(t *testing.T) {
			got := selectUpdateRelease(tc.current, tc.dismissed, tc.releases)
			if got.CurrentVersion != tc.current {
				t.Fatalf("CurrentVersion = %q, want %q", got.CurrentVersion, tc.current)
			}
			if got.Available != tc.wantAvailable {
				t.Fatalf("Available = %v, want %v (got %+v)", got.Available, tc.wantAvailable, got)
			}
			if got.LatestVersion != tc.wantLatest {
				t.Fatalf("LatestVersion = %q, want %q", got.LatestVersion, tc.wantLatest)
			}
			if got.IsPrerelease != tc.wantPrerelease {
				t.Fatalf("IsPrerelease = %v, want %v", got.IsPrerelease, tc.wantPrerelease)
			}
		})
	}
}

func TestUpdateParseReleaseTag(t *testing.T) {
	valid := []struct {
		tag     string
		major   int
		minor   int
		patch   int
		isRC    bool
		rcNum   int
	}{
		{"v0.0.0", 0, 0, 0, false, 0},
		{"v3.5.0", 3, 5, 0, false, 0},
		{"v3.5.0-rc1", 3, 5, 0, true, 1},
		{"v3.10.2-rc10", 3, 10, 2, true, 10},
	}
	for _, tc := range valid {
		v, ok := parseReleaseTag(tc.tag)
		if !ok {
			t.Fatalf("parseReleaseTag(%q) failed unexpectedly", tc.tag)
		}
		if v.major != tc.major || v.minor != tc.minor || v.patch != tc.patch || v.isRC != tc.isRC || v.rcNum != tc.rcNum {
			t.Fatalf("parseReleaseTag(%q) = %+v, want major=%d minor=%d patch=%d isRC=%v rcNum=%d",
				tc.tag, v, tc.major, tc.minor, tc.patch, tc.isRC, tc.rcNum)
		}
	}

	invalid := []string{
		"", "3.5.0", "v3.5", "v3.5.0.1", "v3.5.0-rc0", "v3.5.0-rc01",
		"v3.5.0-RC1", "v3.5.0-alpha1", "v03.5.0", "v3.05.0", "v3.5.00",
		" v3.5.0", "v3.5.0\n", "v3.5.0+meta", "v3.5.0-rc",
	}
	for _, tag := range invalid {
		if _, ok := parseReleaseTag(tag); ok {
			t.Fatalf("parseReleaseTag(%q) succeeded, want false", tag)
		}
	}
}

func TestUpdateDismissedPersistence(t *testing.T) {
	tmp := t.TempDir()
	t.Setenv("LOCALAPPDATA", tmp)

	path := dismissedUpdateFilePath()
	wantSuffix := filepath.Join("40HXUnlock", "dismissed_update.txt")
	if !strings.HasSuffix(path, wantSuffix) {
		t.Fatalf("dismissedUpdateFilePath() = %q, want suffix %q", path, wantSuffix)
	}

	if got := readDismissedUpdateTag(path); got != "" {
		t.Fatalf("readDismissedUpdateTag on missing file = %q, want empty", got)
	}

	if err := saveDismissedUpdateTag(path, "v3.5.1"); err != nil {
		t.Fatalf("saveDismissedUpdateTag failed: %v", err)
	}
	if got := readDismissedUpdateTag(path); got != "v3.5.1" {
		t.Fatalf("readDismissedUpdateTag = %q, want %q", got, "v3.5.1")
	}

	// Corrupt/invalid content ignored safely.
	if err := os.WriteFile(path, []byte("not-a-tag\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if got := readDismissedUpdateTag(path); got != "" {
		t.Fatalf("readDismissedUpdateTag on corrupt file = %q, want empty", got)
	}

	// Oversized content ignored safely.
	if err := os.WriteFile(path, []byte(strings.Repeat("v", 300)), 0o644); err != nil {
		t.Fatal(err)
	}
	if got := readDismissedUpdateTag(path); got != "" {
		t.Fatalf("readDismissedUpdateTag on oversized file = %q, want empty", got)
	}

	// Invalid tag rejected by save.
	if err := saveDismissedUpdateTag(path, "invalid"); err == nil {
		t.Fatalf("saveDismissedUpdateTag accepted invalid tag")
	}
}

func newTestUpdateApp(t *testing.T, serverURL string, currentVer string) (*App, string) {
	t.Helper()
	tmp := t.TempDir()
	t.Setenv("CMP_DIAG_ROOT", filepath.Join(tmp, "diagnostics"))
	t.Setenv("CMP_LOGS_ROOT", filepath.Join(tmp, "logs"))
	t.Setenv("LOCALAPPDATA", filepath.Join(tmp, "local"))
	dismissPath := filepath.Join(tmp, "local", "40HXUnlock", "dismissed_update.txt")

	app := NewApp()
	t.Cleanup(app.closeLogFile)
	app.isWails = true
	app.updateReleasesURL = serverURL
	app.updateTimeout = 2 * time.Second
	app.updateVersionFn = func() string { return currentVer }
	app.updateDismissPathFn = func() string { return dismissPath }
	return app, dismissPath
}

func TestUpdateCheckPaginationAndPrivacy(t *testing.T) {
	var hits atomic.Int32
	var mu sync.Mutex
	var seenHeaders []http.Header
	var seenURLs []string

	var srv *httptest.Server
	srv = httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		hits.Add(1)
		mu.Lock()
		seenHeaders = append(seenHeaders, r.Header.Clone())
		seenURLs = append(seenURLs, r.URL.String())
		mu.Unlock()

		w.Header().Set("Content-Type", "application/json")
		if r.URL.Query().Get("page") == "2" {
			_ = json.NewEncoder(w).Encode([]githubRelease{
				{TagName: "v3.6.0"},
			})
			return
		}
		w.Header().Set("Link", `<`+srv.URL+`/releases?per_page=100&page=2>; rel="next", <`+srv.URL+`/releases?per_page=100&page=2>; rel="last"`)
		_ = json.NewEncoder(w).Encode([]githubRelease{
			{TagName: "v3.5.1"},
			{TagName: "v3.7.0-rc1", Prerelease: true},
		})
	}))
	defer srv.Close()

	app, _ := newTestUpdateApp(t, srv.URL+"/releases?per_page=100", "v3.5.0")

	// Concurrent calls must share a single HTTP fetch sequence per process.
	var wg sync.WaitGroup
	results := make([]UpdateCheckResult, 4)
	for i := range results {
		wg.Add(1)
		go func(idx int) {
			defer wg.Done()
			results[idx] = app.CheckForUpdate()
		}(i)
	}
	wg.Wait()

	for i, res := range results {
		if !res.Available || res.LatestVersion != "v3.6.0" || res.IsPrerelease || res.CurrentVersion != "v3.5.0" {
			t.Fatalf("result[%d] = %+v, want v3.6.0 stable available", i, res)
		}
	}
	if hits.Load() != 2 {
		t.Fatalf("HTTP hits = %d, want 2 (1 per page, single check)", hits.Load())
	}

	// Subsequent call (e.g., web fallback reload) reuses cached result with 0 extra hits.
	again := app.CheckForUpdate()
	if again != results[0] || hits.Load() != 2 {
		t.Fatalf("reload call = %+v hits=%d, want cached with 2 hits", again, hits.Load())
	}

	// Privacy checks: no token, no version/machine/GPU info leaked.
	mu.Lock()
	defer mu.Unlock()
	for i, h := range seenHeaders {
		if h.Get("Authorization") != "" {
			t.Fatalf("request %d sent Authorization header", i)
		}
		if strings.Contains(strings.ToLower(h.Get("User-Agent")), "v3.5.0") {
			t.Fatalf("request %d leaked current version in User-Agent: %q", i, h.Get("User-Agent"))
		}
	}
	for i, u := range seenURLs {
		if strings.Contains(u, "v3.5.0") {
			t.Fatalf("request %d leaked current version in URL: %q", i, u)
		}
	}
}

func TestUpdateCheckSkipsInCLIMode(t *testing.T) {
	var hits atomic.Int32
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		hits.Add(1)
		_ = json.NewEncoder(w).Encode([]githubRelease{{TagName: "v9.9.9"}})
	}))
	defer srv.Close()

	app, _ := newTestUpdateApp(t, srv.URL, "v3.5.0")
	app.isWails = false
	app.isWebFallback = false

	got := app.CheckForUpdate()
	if got.Available || got.CurrentVersion != "v3.5.0" {
		t.Fatalf("CLI mode result = %+v, want unavailable", got)
	}
	if hits.Load() != 0 {
		t.Fatalf("CLI mode made %d HTTP requests, want 0", hits.Load())
	}
}

func TestUpdateCheckFailureModesReturnUnavailable(t *testing.T) {
	cases := []struct {
		name    string
		timeout time.Duration
		handler func(w http.ResponseWriter, r *http.Request)
		rawURL  string
	}{
		{
			name:   "offline connection refused",
			rawURL: "http://127.0.0.1:1/releases?per_page=100",
		},
		{
			name:    "timeout exceeded",
			timeout: 80 * time.Millisecond,
			handler: func(w http.ResponseWriter, r *http.Request) {
				select {
				case <-time.After(400 * time.Millisecond):
					_ = json.NewEncoder(w).Encode([]githubRelease{{TagName: "v9.0.0"}})
				case <-r.Context().Done():
				}
			},
		},
		{
			name: "http 403 rate limit",
			handler: func(w http.ResponseWriter, _ *http.Request) {
				w.WriteHeader(http.StatusForbidden)
			},
		},
		{
			name: "http 429 too many requests",
			handler: func(w http.ResponseWriter, _ *http.Request) {
				w.WriteHeader(http.StatusTooManyRequests)
			},
		},
		{
			name: "http 500 server error",
			handler: func(w http.ResponseWriter, _ *http.Request) {
				w.WriteHeader(http.StatusInternalServerError)
			},
		},
		{
			name: "malformed json",
			handler: func(w http.ResponseWriter, _ *http.Request) {
				_, _ = w.Write([]byte("{not valid json"))
			},
		},
		{
			name: "oversized response body",
			handler: func(w http.ResponseWriter, _ *http.Request) {
				w.Header().Set("Content-Type", "application/json")
				_, _ = w.Write([]byte(`[` + strings.Repeat(" ", maxUpdatePageBytes+16) + `]`))
			},
		},
		{
			name: "incomplete pagination cross host link",
			handler: func(w http.ResponseWriter, _ *http.Request) {
				w.Header().Set("Link", `<https://evil.example/releases?page=2>; rel="next"`)
				_ = json.NewEncoder(w).Encode([]githubRelease{{TagName: "v4.0.0"}})
			},
		},
		{
			name: "exceeds max pages",
			handler: func(w http.ResponseWriter, r *http.Request) {
				w.Header().Set("Link", `<http://`+r.Host+`/releases?per_page=100&page=2>; rel="next"`)
				_ = json.NewEncoder(w).Encode([]githubRelease{{TagName: "v4.0.0"}})
			},
		},
	}

	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			urlStr := tc.rawURL
			if tc.handler != nil {
				srv := httptest.NewServer(http.HandlerFunc(tc.handler))
				defer srv.Close()
				urlStr = srv.URL + "/releases?per_page=100"
			}
			app, _ := newTestUpdateApp(t, urlStr, "v3.5.0")
			if tc.timeout > 0 {
				app.updateTimeout = tc.timeout
			}
			got := app.CheckForUpdate()
			if got.Available || got.LatestVersion != "" || got.CurrentVersion != "v3.5.0" {
				t.Fatalf("got = %+v, want unavailable with CurrentVersion=v3.5.0", got)
			}
		})
	}
}

func TestUpdateDismissValidationAndPersistenceFailure(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		_ = json.NewEncoder(w).Encode([]githubRelease{{TagName: "v3.5.1"}})
	}))
	defer srv.Close()

	app, dismissPath := newTestUpdateApp(t, srv.URL+"/releases?per_page=100", "v3.5.0")

	// Rejects dismiss before any tag is offered.
	if err := app.DismissUpdateNotification("v3.5.1"); !errors.Is(err, errInvalidDismissTag) {
		t.Fatalf("dismiss before check err = %v, want errInvalidDismissTag", err)
	}

	got := app.CheckForUpdate()
	if !got.Available || got.LatestVersion != "v3.5.1" {
		t.Fatalf("CheckForUpdate = %+v, want v3.5.1", got)
	}

	// Rejects invalid or non-offered tags.
	for _, bad := range []string{"", "not-a-tag", "v3.5.2", "v3.5.0"} {
		if err := app.DismissUpdateNotification(bad); !errors.Is(err, errInvalidDismissTag) {
			t.Fatalf("dismiss(%q) err = %v, want errInvalidDismissTag", bad, err)
		}
	}

	// Accepts offered tag and persists it.
	if err := app.DismissUpdateNotification("v3.5.1"); err != nil {
		t.Fatalf("dismiss offered tag failed: %v", err)
	}
	if persisted := readDismissedUpdateTag(dismissPath); persisted != "v3.5.1" {
		t.Fatalf("persisted dismissed tag = %q, want v3.5.1", persisted)
	}
	after := app.CheckForUpdate()
	if after.Available {
		t.Fatalf("CheckForUpdate after dismiss = %+v, want unavailable", after)
	}

	// If persistence fails (path is an existing directory), still dismisses in-memory for current session.
	app2, _ := newTestUpdateApp(t, srv.URL+"/releases?per_page=100", "v3.5.0")
	dirPath := t.TempDir()
	app2.updateDismissPathFn = func() string { return dirPath }
	if got2 := app2.CheckForUpdate(); !got2.Available {
		t.Fatalf("app2 CheckForUpdate = %+v, want available", got2)
	}
	if err := app2.DismissUpdateNotification("v3.5.1"); err == nil {
		t.Fatalf("expected persistence error when path is directory")
	}
	if after2 := app2.CheckForUpdate(); after2.Available {
		t.Fatalf("app2 CheckForUpdate after failed save = %+v, want dismissed in-memory", after2)
	}
}

func TestUpdateFallbackRoutesShareCacheAndPreference(t *testing.T) {
	var hits atomic.Int32
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, _ *http.Request) {
		hits.Add(1)
		_ = json.NewEncoder(w).Encode([]githubRelease{{TagName: "v3.5.1"}})
	}))
	defer srv.Close()

	app, dismissPath := newTestUpdateApp(t, srv.URL+"/releases?per_page=100", "v3.5.0")
	app.isWails = false
	app.isWebFallback = true

	mux := http.NewServeMux()
	registerFallbackDiagnosticRoutes(mux, app)
	handler := fallbackMutationGuardForApp(app, mux)

	post := func(path string, body string) *httptest.ResponseRecorder {
		t.Helper()
		r := httptest.NewRequest(http.MethodPost, "http://127.0.0.1:40100"+path, strings.NewReader(body))
		r.Header.Set("Origin", "http://127.0.0.1:40100")
		r.Header.Set("Content-Type", "application/json")
		w := httptest.NewRecorder()
		handler.ServeHTTP(w, r)
		return w
	}

	// GET without POST/Origin must be blocked by fallbackMutationGuardForApp.
	badReq := httptest.NewRequest(http.MethodGet, "http://127.0.0.1:40100/api/check-update", nil)
	badW := httptest.NewRecorder()
	handler.ServeHTTP(badW, badReq)
	if badW.Code != http.StatusForbidden {
		t.Fatalf("GET /api/check-update status = %d, want 403", badW.Code)
	}

	// First POST checks server; second POST (reload) and direct Go call share cached result.
	w1 := post("/api/check-update", "")
	var r1 UpdateCheckResult
	if w1.Code != http.StatusOK || json.Unmarshal(w1.Body.Bytes(), &r1) != nil || !r1.Available || r1.LatestVersion != "v3.5.1" {
		t.Fatalf("POST /api/check-update status=%d body=%s", w1.Code, w1.Body.String())
	}
	w2 := post("/api/check-update", "")
	var r2 UpdateCheckResult
	if w2.Code != http.StatusOK || json.Unmarshal(w2.Body.Bytes(), &r2) != nil || r2 != r1 {
		t.Fatalf("reload POST /api/check-update status=%d body=%s", w2.Code, w2.Body.String())
	}
	if direct := app.CheckForUpdate(); direct != r1 {
		t.Fatalf("direct CheckForUpdate = %+v, want %+v", direct, r1)
	}
	if hits.Load() != 1 {
		t.Fatalf("HTTP hits = %d, want 1", hits.Load())
	}

	// Rejects wrong tag and bad JSON.
	if w := post("/api/dismiss-update", `{"tag":"v9.9.9"}`); w.Code != http.StatusBadRequest {
		t.Fatalf("dismiss wrong tag status = %d, want 400", w.Code)
	}
	if w := post("/api/dismiss-update", `{"tag":"v3.5.1","extra":1}`); w.Code != http.StatusBadRequest {
		t.Fatalf("dismiss extra field status = %d, want 400", w.Code)
	}

	// Accepts offered tag and persists to shared file.
	if w := post("/api/dismiss-update", `{"tag":"v3.5.1"}`); w.Code != http.StatusOK {
		t.Fatalf("dismiss valid tag status = %d, body=%s", w.Code, w.Body.String())
	}
	if got := readDismissedUpdateTag(dismissPath); got != "v3.5.1" {
		t.Fatalf("persisted tag = %q, want v3.5.1", got)
	}

	// Subsequent check (via web or Wails) returns unavailable.
	if after := app.CheckForUpdate(); after.Available {
		t.Fatalf("CheckForUpdate after web dismiss = %+v, want unavailable", after)
	}

	// Returns 500 when persistence fails.
	app2, _ := newTestUpdateApp(t, srv.URL+"/releases?per_page=100", "v3.5.0")
	app2.isWails = false
	app2.isWebFallback = true
	app2.updateDismissPathFn = func() string { return t.TempDir() }
	mux2 := http.NewServeMux()
	registerFallbackDiagnosticRoutes(mux2, app2)
	h2 := fallbackMutationGuardForApp(app2, mux2)
	rInit := httptest.NewRequest(http.MethodPost, "http://127.0.0.1:40100/api/check-update", nil)
	rInit.Header.Set("Origin", "http://127.0.0.1:40100")
	wInit := httptest.NewRecorder()
	h2.ServeHTTP(wInit, rInit)
	rFail := httptest.NewRequest(http.MethodPost, "http://127.0.0.1:40100/api/dismiss-update", strings.NewReader(`{"tag":"v3.5.1"}`))
	rFail.Header.Set("Origin", "http://127.0.0.1:40100")
	rFail.Header.Set("Content-Type", "application/json")
	wFail := httptest.NewRecorder()
	h2.ServeHTTP(wFail, rFail)
	if wFail.Code != http.StatusInternalServerError {
		t.Fatalf("dismiss persistence failure status = %d, want 500", wFail.Code)
	}
}
