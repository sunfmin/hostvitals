use hostvitals_policy::files::{File, activity};

#[test]
fn activity_keeps_positioned_writes_and_data_events_but_skips_metadata() {
    let events = activity(
        "12:00:00 pwrite F=4 B=0x10 0.000001 app.123\n\
         12:00:01 stat /tmp/file 0.000002 app.123\n\
         12:00:02 RdData /tmp/file 0.000003 app.123\n\
         12:00:03 WrData /tmp/file 0.000004 app.123",
        &[],
    )
    .unwrap();
    let operations: Vec<_> = events.iter().map(|e| e.operation.as_str()).collect();
    assert_eq!(operations, ["pwrite", "RdData", "WrData"]);
}

#[test]
fn a_duplicated_descriptor_forgets_every_path_since_the_trace_does_not_name_its_target() {
    let open = [File {
        fd: "4".into(),
        kind: "REG".into(),
        path: "/tmp/open".into(),
    }];
    for duplicate in ["dup", "dup2", "fcntl"] {
        let events = activity(
            &format!(
                "12:00:00 read F=4 B=0x10 0.000001 app.123\n\
                 12:00:01 {duplicate} F=5 0.000001 app.123\n\
                 12:00:02 read F=4 B=0x10 0.000001 app.123"
            ),
            &open,
        )
        .unwrap();
        let paths: Vec<_> = events.iter().map(|e| e.path.as_deref()).collect();
        assert_eq!(paths, [Some("/tmp/open"), None], "{duplicate}");
    }
}
