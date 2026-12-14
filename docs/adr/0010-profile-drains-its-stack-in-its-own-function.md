# Profile's parser drains its stack in its own function

`hostvitals_policy::profile::summarize` drains the pending call-graph stack in a helper, `finish_graph`, rather than in a loop after the graph-reading loop in its own body. Each function then has its own control-flow graph, and Flux checks both with nothing trusted or ignored. The helper completes the same pending frames, mutates the same collections and propagates the same errors before ranking.

The reason is a defect of the Flux checker on valid Rust, found at Flux b2f3e31e17727ffe08c2efee1e7aa0bc4f0a66f9 on nightly-2026-09-25 ([sunfmin/control#98](https://github.com/sunfmin/control/issues/98)). Two consecutive loops, the first with a conditional `break`, crash it with `internal compiler error: crates/flux-refineck/src/checker.rs:2453:28: impossible case reached`. The smallest reproduction needs no strings, allocation or refinements:

```rust
pub fn summarize(mut first: bool, mut second: bool) {
    while first {
        if second {
            break;
        }
        first = false;
    }
    while second {
        second = false;
    }
}
```

Removing the `break` or the second loop makes it check. In the MIR the first loop's exits meet in a block holding only `StorageDead` and a `goto` to the second loop's header, which it dominates. `check_goto` skips such a dummy join, so it never gets a marker; `marker_at_dominator`, asked for the second header's dominator, unwraps that missing marker.

Inlining the drain into `summarize` again crashes `./verify.sh profile`. The `flux_call_graph` tests in `crates/policy/tests/` call the public summarizer for each footer exit, EOF, pending-frame counts, waiting samples, rankings, and an error raised while draining. Flux now comes unpinned from `sunfmin/tap/flux-toolchain`; whether a later Flux still has the defect has not been checked, so the helper stays.
