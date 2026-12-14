# Fixtures replace only what a test names

Tests run the real hostvitals binary against recorded readings, so a test means the same on every Mac. Two seams take them. `HOSTVITALS_PROBE_FIXTURES` names a directory of native readings, one JSON file per read (`{"status":"available","data":...}` or `{"status":"unavailable","reason":"..."}`), for doctor, now and process; memory and profile read only the CLIs on `PATH`. The cargo example `probe-cli` stands in for each Apple CLI on `PATH`, answering from one JSON state file per tool. The tests' own helpers write both, and are where their fields are read.

A fixture run says so: doctor warns on stderr and labels its answer `source: "fixtures"`. With the variable set, malformed or missing native fixtures never fall back to live reads, so a test cannot pass on the host's own measurement. They never replace the process's own effective user in a live invocation.

A fixture named now-collection-seconds.json may widen `NOW_COLLECTION_SECONDS` for one run, so stand-ins started slowly on a loaded test host are not stopped (ADR-0009); the tests of the bound itself omit it, and a live run never reads it.

`process-arguments.bin` is a synthetic `KERN_PROCARGS2` buffer; no real argument buffer or environment is ever recorded as a fixture. The native reader bounds and sanitizes these fixtures through the same parser as live arguments; missing/malformed fixtures never fall back to live reads.
