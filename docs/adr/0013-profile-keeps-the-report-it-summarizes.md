# Profile keeps the report it summarizes

Profile's raw `sample` report is the one exception to "only observe, create nothing" (ADR-0003), authorized by the operator's **RETAIN** ruling in [sunfmin/control#57](https://github.com/sunfmin/control/issues/57#issuecomment-6406527660). It is the measurement's own output for its caller to read, not a report history.

Each invocation keeps a distinct owner-only report under `$TMPDIR/hostvitals/`, summarizes those same bytes, and returns its path even when useful observations are partial. Its summary uses those same bytes; progress output is never a second observation. Reports are owner-only (0600) inside owner-only directories (0700), remain readable after exit, and may be purged by macOS; the caller removes the returned report's directory when finished.

Doctor still discards sample's report, and no other command saves one. The exception changes artifact retention only, and leaves the observation-only Process contract intact.
