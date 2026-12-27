# hostvitals

Only when the owner asks for a release, run `sendoff plan hostvitals`. Review the plan, then run `sendoff run <plan id>` ([ADR-0014](docs/adr/0014-sendoff-releases-hostvitals.md)).

The tap signs and notarizes the universal Mac binary and publishes the archive on `hostvitals-vX.Y.Z`. Earlier archives stay on this repository's releases.
