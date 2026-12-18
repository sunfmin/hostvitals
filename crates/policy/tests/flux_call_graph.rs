// Exercise the actual parser under the source remedy established by control#98.
use hostvitals_policy::profile::summarize;

const GRAPH: &str = "Call graph:
    10 Thread_1
      10 root  (in worker) + 1
        6 work  (in worker) + 2
        4 mach_msg2_trap  (in libsystem_kernel.dylib) + 3
";

#[test]
fn loop_exit_and_stack_drain_preserve_counts_and_footer_detection() {
    for footer in [
        "",
        "Total number in stack\n",
        "Sort by top of stack\n",
        "Binary Images:\n",
    ] {
        let invalid = format!("Call graph:\n    2 root\n      3 child\n{footer}");
        assert_eq!(
            summarize(&invalid, 10).unwrap_err(),
            "child sample counts exceed parent",
            "inconsistent counts with footer {footer:?}"
        );
        if footer.is_empty() {
            let partial = summarize(GRAPH, 1).expect("graph ending at EOF");
            assert!(partial.partial);
            assert_eq!(partial.total_samples, 10);
            assert_eq!(partial.hot_paths[0].sample_count, 6);
            assert_eq!(partial.top_frames.len(), 1);
            continue;
        }
        // A footer must stop parsing: this row would otherwise be rejected.
        let report = format!("{GRAPH}\n{footer}not a graph row\n");
        let summary = summarize(&report, 10).unwrap_or_else(|e| panic!("{footer}: {e}"));
        assert!(!summary.partial, "{footer}");
        assert_eq!(summary.total_samples, 10, "{footer:?}");
        assert_eq!(summary.waiting_samples, 4, "{footer:?}");
        assert!(!summary.mostly_waiting, "{footer:?}");
        assert_eq!(summary.hot_paths.len(), 1, "{footer:?}");
        assert_eq!(
            summary.hot_paths[0].frames,
            ["root (in worker)", "work (in worker)"],
            "{footer:?}"
        );
        assert_eq!(summary.hot_paths[0].sample_count, 6, "{footer:?}");
        assert_eq!(summary.hot_paths[0].share, 0.6, "{footer:?}");
        assert_eq!(summary.top_frames.len(), 2, "{footer:?}");
        assert_eq!(
            summary.top_frames[0].frame, "work (in worker)",
            "{footer:?}"
        );
        assert_eq!(summary.top_frames[0].sample_count, 6, "{footer:?}");
        assert_eq!(
            summary.top_frames[1].frame, "mach_msg2_trap (in libsystem_kernel.dylib)",
            "{footer:?}"
        );
        assert_eq!(summary.top_frames[1].sample_count, 4, "{footer:?}");
    }
}
