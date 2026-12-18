use hostvitals_policy::files::activity;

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
