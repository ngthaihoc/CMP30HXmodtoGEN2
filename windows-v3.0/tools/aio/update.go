package main

import (
	"context"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"os"
	"path/filepath"
	"regexp"
	"strconv"
	"strings"
	"sync"
	"time"
)

const (
	defaultReleasesAPIURL = "https://api.github.com/repos/ngthaihoc/CMP30HXmodtoGEN2/releases?per_page=100"
	defaultUpdateTimeout  = 5 * time.Second
	maxUpdatePageBytes    = 2 << 20 // 2 MiB per page
	maxUpdatePages        = 20
)

var (
	releaseTagPattern    = regexp.MustCompile(`^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-rc([1-9][0-9]*))?$`)
	linkNextPattern      = regexp.MustCompile(`<([^>]+)>\s*;\s*rel="next"`)
	dismissUpdateSaveMu  sync.Mutex
	errInvalidDismissTag = errors.New("invalid dismissed update tag")
)

// UpdateCheckResult is returned to the Wails and web fallback UI when checking for a newer release.
type UpdateCheckResult struct {
	CurrentVersion string `json:"currentVersion"`
	Available      bool   `json:"available"`
	LatestVersion  string `json:"latestVersion,omitempty"`
	IsPrerelease   bool   `json:"isPrerelease,omitempty"`
}

type githubRelease struct {
	TagName    string `json:"tag_name"`
	Draft      bool   `json:"draft"`
	Prerelease bool   `json:"prerelease"`
}

type parsedVersion struct {
	major int
	minor int
	patch int
	isRC  bool
	rcNum int
}

func parseReleaseTag(tag string) (parsedVersion, bool) {
	m := releaseTagPattern.FindStringSubmatch(tag)
	if m == nil {
		return parsedVersion{}, false
	}
	major, err1 := strconv.Atoi(m[1])
	minor, err2 := strconv.Atoi(m[2])
	patch, err3 := strconv.Atoi(m[3])
	if err1 != nil || err2 != nil || err3 != nil {
		return parsedVersion{}, false
	}
	v := parsedVersion{major: major, minor: minor, patch: patch}
	if m[4] != "" {
		rcNum, err := strconv.Atoi(m[4])
		if err != nil || rcNum <= 0 {
			return parsedVersion{}, false
		}
		v.isRC = true
		v.rcNum = rcNum
	}
	return v, true
}

func compareVersions(a, b parsedVersion) int {
	if a.major != b.major {
		if a.major < b.major {
			return -1
		}
		return 1
	}
	if a.minor != b.minor {
		if a.minor < b.minor {
			return -1
		}
		return 1
	}
	if a.patch != b.patch {
		if a.patch < b.patch {
			return -1
		}
		return 1
	}
	if a.isRC != b.isRC {
		// Stable release ranks higher than any RC with the same X.Y.Z.
		if a.isRC {
			return -1
		}
		return 1
	}
	if a.rcNum != b.rcNum {
		if a.rcNum < b.rcNum {
			return -1
		}
		return 1
	}
	return 0
}

func selectUpdateRelease(currentTag, dismissedTag string, releases []githubRelease) UpdateCheckResult {
	res := UpdateCheckResult{CurrentVersion: currentTag}
	currentVer, ok := parseReleaseTag(currentTag)
	if !ok {
		return res
	}
	dismissedVer, hasDismissed := parseReleaseTag(dismissedTag)

	var bestVer parsedVersion
	var bestTag string
	var bestIsRC bool
	found := false

	for _, rel := range releases {
		if rel.Draft {
			continue
		}
		candVer, ok := parseReleaseTag(rel.TagName)
		if !ok {
			continue
		}
		if rel.Prerelease != candVer.isRC {
			continue
		}
		// Users on stable builds only receive stable notifications.
		if !currentVer.isRC && candVer.isRC {
			continue
		}
		if compareVersions(candVer, currentVer) <= 0 {
			continue
		}
		if hasDismissed && compareVersions(candVer, dismissedVer) <= 0 {
			continue
		}
		if !found || compareVersions(candVer, bestVer) > 0 {
			bestVer = candVer
			bestTag = rel.TagName
			bestIsRC = candVer.isRC
			found = true
		}
	}

	if !found {
		return res
	}
	res.Available = true
	res.LatestVersion = bestTag
	res.IsPrerelease = bestIsRC
	return res
}

func dismissedUpdateFilePath() string {
	base := strings.TrimSpace(os.Getenv("LOCALAPPDATA"))
	if base == "" {
		if uc, err := os.UserCacheDir(); err == nil && uc != "" {
			base = uc
		} else {
			base = os.TempDir()
		}
	}
	return filepath.Join(base, "40HXUnlock", "dismissed_update.txt")
}

func readDismissedUpdateTag(path string) string {
	if strings.TrimSpace(path) == "" {
		return ""
	}
	raw, err := os.ReadFile(path)
	if err != nil || len(raw) == 0 || len(raw) > 128 {
		return ""
	}
	s := strings.TrimPrefix(string(raw), "\xEF\xBB\xBF")
	s = strings.TrimRight(s, "\r\n \t")
	s = strings.TrimLeft(s, " \t")
	if _, ok := parseReleaseTag(s); !ok {
		return ""
	}
	return s
}

func saveDismissedUpdateTag(path, tag string) error {
	if _, ok := parseReleaseTag(tag); !ok {
		return fmt.Errorf("%w: %q", errInvalidDismissTag, tag)
	}
	if strings.TrimSpace(path) == "" {
		return fmt.Errorf("empty dismissed update file path")
	}

	dismissUpdateSaveMu.Lock()
	defer dismissUpdateSaveMu.Unlock()

	dir := filepath.Dir(path)
	if err := os.MkdirAll(dir, 0o755); err != nil {
		return err
	}
	tmp, err := os.CreateTemp(dir, ".dismissed_update.*.tmp")
	if err != nil {
		return err
	}
	tmpName := tmp.Name()
	cleanupTmp := func() {
		_ = os.Remove(tmpName)
	}
	if _, err := tmp.WriteString(tag + "\n"); err != nil {
		_ = tmp.Close()
		cleanupTmp()
		return err
	}
	if err := tmp.Sync(); err != nil {
		_ = tmp.Close()
		cleanupTmp()
		return err
	}
	if err := tmp.Close(); err != nil {
		cleanupTmp()
		return err
	}
	if err := os.Rename(tmpName, path); err != nil {
		cleanupTmp()
		return err
	}
	return nil
}

func parseNextReleaseURL(linkHeader string, baseURL *url.URL) (string, bool, error) {
	if linkHeader == "" {
		return "", false, nil
	}
	m := linkNextPattern.FindStringSubmatch(linkHeader)
	if m == nil {
		return "", false, nil
	}
	nextRaw := strings.TrimSpace(m[1])
	nextURL, err := url.Parse(nextRaw)
	if err != nil || nextURL.Host == "" || nextURL.Scheme != baseURL.Scheme || nextURL.Host != baseURL.Host {
		return "", false, errors.New("invalid pagination next link")
	}
	return nextURL.String(), true, nil
}

func fetchAllGitHubReleases(ctx context.Context, client *http.Client, startURL string) ([]githubRelease, error) {
	baseURL, err := url.Parse(startURL)
	if err != nil || baseURL.Host == "" {
		return nil, errors.New("invalid releases url")
	}
	if client == nil {
		client = &http.Client{}
	}

	var all []githubRelease
	nextURL := startURL

	for page := 0; page < maxUpdatePages; page++ {
		req, err := http.NewRequestWithContext(ctx, http.MethodGet, nextURL, nil)
		if err != nil {
			return nil, err
		}
		req.Header.Set("Accept", "application/vnd.github+json")
		req.Header.Set("User-Agent", "CMP-Unlock-AIO")

		resp, err := client.Do(req)
		if err != nil {
			return nil, err
		}
		body, readErr := io.ReadAll(io.LimitReader(resp.Body, maxUpdatePageBytes+1))
		_ = resp.Body.Close()

		if resp.StatusCode != http.StatusOK || readErr != nil || len(body) > maxUpdatePageBytes {
			return nil, errors.New("releases fetch failed")
		}

		var pageReleases []githubRelease
		if err := json.Unmarshal(body, &pageReleases); err != nil {
			return nil, err
		}
		all = append(all, pageReleases...)

		next, hasNext, err := parseNextReleaseURL(resp.Header.Get("Link"), baseURL)
		if err != nil {
			return nil, err
		}
		if !hasNext {
			return all, nil
		}
		nextURL = next
	}
	return nil, errors.New("releases pagination incomplete")
}

func (a *App) currentAppVersionForUpdate() string {
	if a.updateVersionFn != nil {
		return a.updateVersionFn()
	}
	return a.GetAppVersion()
}

func (a *App) dismissedPathForUpdate() string {
	if a.updateDismissPathFn != nil {
		return a.updateDismissPathFn()
	}
	return dismissedUpdateFilePath()
}

func (a *App) effectiveUpdateResultLocked(res UpdateCheckResult) UpdateCheckResult {
	if res.Available && a.updateDismissed != "" && res.LatestVersion == a.updateDismissed {
		return UpdateCheckResult{CurrentVersion: res.CurrentVersion}
	}
	return res
}

// CheckForUpdate checks GitHub Releases at most once per AIO GUI process and returns an available update if newer.
func (a *App) CheckForUpdate() UpdateCheckResult {
	current := a.currentAppVersionForUpdate()
	if !a.isWails && !a.isWebFallback {
		return UpdateCheckResult{CurrentVersion: current}
	}

	for {
		a.updateMu.Lock()
		if a.updateDone {
			res := a.effectiveUpdateResultLocked(a.updateResult)
			a.updateMu.Unlock()
			return res
		}
		if ch := a.updateInFlight; ch != nil {
			a.updateMu.Unlock()
			<-ch
			continue
		}
		ch := make(chan struct{})
		a.updateInFlight = ch
		targetURL := a.updateReleasesURL
		if targetURL == "" {
			targetURL = defaultReleasesAPIURL
		}
		client := a.updateHTTPClient
		timeout := a.updateTimeout
		if timeout <= 0 {
			timeout = defaultUpdateTimeout
		}
		dismissPath := a.dismissedPathForUpdate()
		a.updateMu.Unlock()

		res := UpdateCheckResult{CurrentVersion: current}
		if _, ok := parseReleaseTag(current); ok {
			ctx, cancel := context.WithTimeout(context.Background(), timeout)
			releases, err := fetchAllGitHubReleases(ctx, client, targetURL)
			cancel()
			if err == nil {
				dismissed := readDismissedUpdateTag(dismissPath)
				res = selectUpdateRelease(current, dismissed, releases)
			}
		}

		a.updateMu.Lock()
		a.updateResult = res
		if res.Available {
			a.updateOfferedTag = res.LatestVersion
		}
		a.updateDone = true
		close(ch)
		a.updateInFlight = nil
		finalRes := a.effectiveUpdateResultLocked(res)
		a.updateMu.Unlock()
		return finalRes
	}
}

// DismissUpdateNotification remembers the offered release tag as dismissed for the current user.
func (a *App) DismissUpdateNotification(tag string) error {
	clean := strings.TrimSpace(tag)
	if _, ok := parseReleaseTag(clean); !ok {
		return fmt.Errorf("%w: %q", errInvalidDismissTag, tag)
	}

	a.updateMu.Lock()
	offered := a.updateOfferedTag
	if offered == "" || clean != offered {
		a.updateMu.Unlock()
		return fmt.Errorf("%w: %q", errInvalidDismissTag, tag)
	}
	a.updateDismissed = clean
	dismissPath := a.dismissedPathForUpdate()
	a.updateMu.Unlock()

	return saveDismissedUpdateTag(dismissPath, clean)
}
