use serde_json::Value;
use serde_json::json;
use std::process::Command;
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

static NEXT: AtomicUsize = AtomicUsize::new(0);
struct Lab(PathBuf);
impl Lab {
    fn new(before: String, after: String) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "hostvitals-now-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(dir.join("bin")).unwrap();
        let lab = Self(dir);
        let standin = PathBuf::from(env!("CARGO_BIN_EXE_hostvitals"))
            .parent()
            .unwrap()
            .join("examples/probe-cli");
        assert!(standin.exists(), "cargo build --example probe-cli first");
        std::os::unix::fs::symlink(&standin, lab.0.join("bin/ps")).unwrap();
        std::os::unix::fs::symlink(&standin, lab.0.join("bin/nettop")).unwrap();
        for tool in ["ioreg", "df"] {
            std::os::unix::fs::symlink(&standin, lab.0.join("bin").join(tool)).unwrap();
        }
        let energy_rows: String = after
            .lines()
            .filter_map(|l| l.split_whitespace().next())
            .map(|pid| format!("{pid} 0.0\n"))
            .collect();
        let gpu_rows: String = after
            .lines()
            .filter_map(|l| l.split_whitespace().next())
            .map(|pid| format!("process {pid} 0.0 0.0 0.0\n"))
            .collect();
        for tool in ["top", "pmset", "powermetrics", "notifyutil"] {
            std::os::unix::fs::symlink(&standin, lab.0.join("bin").join(tool)).unwrap();
        }
        lab.write(
            "notifyutil",
            json!({"stdout":include_str!("../../policy/tests/fixtures/notifyutil-thermal-pressure.txt")}),
        );
        lab.write(
            "ioreg-IOAccelerator",
            json!({"stdout":include_str!("fixtures/ioreg-accelerator.xml")}),
        );
        lab.write(
            "top",
            json!({"stdout":format!("PID POWER\n{energy_rows}PID POWER\n{energy_rows}")}),
        );
        lab.write("pmset",json!({"stdout_readings":["Now drawing from 'AC Power'\n","Note: No CPU power status has been recorded\n"]}));
        lab.write("powermetrics",json!({"calls":[],"stdout":format!("*** Sampled system activity (1000.00ms elapsed) ***\nName ID CPU ms/s User% GPU ms/s\n{gpu_rows}\n")}));
        lab.write("now-power",json!({"status":"available","data":{"window_seconds":1.0,"energy":[{"name":"CPU Energy","unit":"mJ","value":0},{"name":"GPU Energy","unit":"mJ","value":0},{"name":"ANE Energy","unit":"mJ","value":0}],"gpu_states":[["OFF",100]]}}));
        // Stand-ins on a loaded test host start slowly; only the bound's own tests keep the real allowance.
        lab.write(
            "now-collection-seconds",
            json!({"status":"available","data":60}),
        );
        lab.write("ps", json!({"stdout_readings":[before,after]}));
        lab.write("nettop", json!({"stdout":",bytes_in,bytes_out,\n"}));
        lab.write(
            "ioreg",
            json!({"stdout":registry(&[(1, Some(100), Some(200))])}),
        );
        lab.write("df", json!({"stdout":"Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/disk1 1000 500 500 50% /\n"}));
        for (i, ticks) in [[100, 200, 300, 0], [130, 210, 360, 0]]
            .into_iter()
            .enumerate()
        {
            lab.write(&format!("now-host-{i}"), json!({"status":"available","data":{"euid":501,"cpu_ticks":ticks,"logical_cores":8,"physical_cores":4,"load_average":[2.0,3.0,4.0],"memory":{"total_bytes":51539607552u64,"free_percent":12,"pressure_level":{"status":"available","data":2},"swap_used_bytes":8568459428u64,"swap_total_bytes":9663676416u64,"compressed_bytes":3221225472u64}}}));
        }
        lab
    }
    /// Restores `now`'s own allowance of `--seconds` plus NOW_COLLECTION_SECONDS.
    fn real_bound(&self) {
        fs::remove_file(self.0.join("now-collection-seconds.json")).unwrap();
    }
    fn write(&self, name: &str, value: Value) {
        fs::write(self.0.join(format!("{name}.json")), value.to_string()).unwrap();
    }
    fn process(&self, pid: u32, app: u32) {
        self.write(
            &format!("now-responsibility-{pid}"),
            json!({"status":"available","data":{"pid":pid,"app_pid":app}}),
        );
        self.write(&format!("now-rusage-{pid}"),json!({"status":"available","data":{"resident_bytes":999,"footprint_bytes":1000,"peak_footprint_bytes":2000,"read_bytes":0,"written_bytes":0,"energy_nj":0}}));
        self.write(&format!("now-rusage-before-{pid}"),json!({"status":"available","data":{"resident_bytes":999,"footprint_bytes":1000,"peak_footprint_bytes":2000,"read_bytes":0,"written_bytes":0,"energy_nj":0}}));
    }
    fn healthy_memory(&self, total_bytes: u64) {
        for i in 0..2 {
            let path = self.0.join(format!("now-host-{i}.json"));
            let mut value: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            value["data"]["memory"] = json!({
                "total_bytes":total_bytes, "free_percent":50, "pressure_level":{"status":"available","data":1},
                "swap_used_bytes":800, "swap_total_bytes":1000, "compressed_bytes":0
            });
            fs::write(path, value.to_string()).unwrap();
        }
    }
    fn run(&self, args: &[&str]) -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_hostvitals"))
            .args(args)
            .env("HOSTVITALS_PROBE_FIXTURES", &self.0)
            .env("TMPDIR", &self.0)
            .env("PATH", self.0.join("bin"))
            .output()
            .unwrap()
    }
    fn answer(&self) -> Value {
        let out = self.run(&["now", "--seconds", "1", "--top", "2"]);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stdout)
        );
        assert!(String::from_utf8_lossy(&out.stderr).contains("fixtures"));
        serde_json::from_slice(&out.stdout).unwrap()
    }
}
impl Drop for Lab {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}
fn row(pid: u32, uid: u32, cpu: &str, rss: u64, name: &str) -> String {
    format!(
        "{pid} 1 {uid} {} {cpu} {rss} Mon Oct 12 17:34:33 2026 {name}\n",
        if uid == 0 { "root" } else { "owner" }
    )
}

fn registry(entries: &[(u64, Option<u64>, Option<u64>)]) -> String {
    let mut xml = String::from("<?xml version=\"1.0\"?><plist version=\"1.0\"><array>");
    for (id, read, written) in entries {
        xml += &format!(
            "<dict><key>IOObjectClass</key><string>IOBlockStorageDriver</string><key>IORegistryEntryID</key><integer>{id}</integer><key>Statistics</key><dict>"
        );
        for (key, value) in [("Bytes (Read)", read), ("Bytes (Write)", written)] {
            if let Some(value) = value {
                xml += &format!("<key>{key}</key><integer>{value}</integer>");
            }
        }
        xml += "</dict></dict>";
    }
    xml + "</array></plist>"
}

#[test]
fn inventory_requests_kernel_process_names_instead_of_mutable_titles() {
    let rows = row(1572, 501, "0:04.55", 68, "wmexternal");
    let lab = Lab::new(rows.clone(), rows);
    lab.process(1572, 1572);
    let answer = lab.answer();
    assert_eq!(answer["processes"][0]["name"], "wmexternal");
    let state: Value = serde_json::from_slice(&fs::read(lab.0.join("ps.json")).unwrap()).unwrap();
    for call in state["calls"].as_array().unwrap() {
        assert_eq!(call[2], "pid=,ppid=,uid=,user=,time=,rss=,lstart=,ucomm=");
    }
}

#[test]
fn inventory_reads_nobodys_negative_uid_as_the_kernel_stores_it() {
    // macOS ps prints uid_t signed: nobody (4294967294) is -2.
    let rows = format!(
        "{}588 1 -2 nobody 1:21.59 1040 Sat Dec  5 02:12:12 2026 distnoted\n",
        row(1572, 501, "0:04.55", 68, "wmexternal")
    );
    let lab = Lab::new(rows.clone(), rows);
    lab.process(1572, 1572);
    lab.process(588, 588);
    let answer = lab.answer();
    let names: Vec<_> = answer["processes"]
        .as_array()
        .map(|ps| ps.iter().map(|p| p["name"].clone()).collect())
        .unwrap_or_default();
    assert_eq!(names.len(), 2, "{answer}");
    assert!(names.contains(&json!("distnoted")), "{answer}");
}

#[test]
fn disk_reports_directional_host_rates_using_its_actual_interval() {
    let rows = row(1, 501, "0:00.00", 1, "/one");
    let lab = Lab::new(rows.clone(), rows);
    lab.process(1, 1);
    lab.write(
        "ioreg",
        json!({"delay_ms":200,"stdout_readings":[
            registry(&[(2, Some(u64::MAX-5), Some(100)),(1, Some(100), Some(200))]),
            registry(&[(1, Some(400), Some(600)),(2, Some(u64::MAX), Some(100))])
        ]}),
    );
    let a = lab.answer();
    let disk = &a["host"]["disk"];
    let seconds = disk["window_seconds"]
        .as_f64()
        .expect("actual disk interval");
    assert!(seconds >= 1.2);
    assert!((disk["read_bytes_per_second"].as_f64().unwrap() * seconds - 305.0).abs() < 0.001);
    assert!((disk["written_bytes_per_second"].as_f64().unwrap() * seconds - 400.0).abs() < 0.001);
    let state: Value =
        serde_json::from_slice(&fs::read(lab.0.join("ioreg.json")).unwrap()).unwrap();
    assert_eq!(
        state["calls"],
        json!([
            ["-a", "-r", "-c", "IOBlockStorageDriver", "-d", "1"],
            ["-a", "-r", "-c", "IOBlockStorageDriver", "-d", "1"]
        ])
    );
}

#[test]
fn disk_invalid_inventories_and_source_failures_skip_host_without_losing_other_measurements() {
    let good = registry(&[(1, Some(100), Some(200))]);
    let bad = [
        String::new(),
        "permission denied".into(),
        registry(&[]),
        good.trim_end_matches("</plist>").into(),
        registry(&[(1, Some(110), Some(220)), (1, Some(110), Some(220))]),
        registry(&[(2, Some(110), Some(220))]),
        registry(&[(1, Some(110), Some(220)), (2, Some(0), Some(0))]),
        good.replace("IORegistryEntryID", "MissingIdentity"),
        good.replace("IOBlockStorageDriver", "OtherClass"),
        good.replace(
            "<integer>1</integer>",
            "<integer>1</integer><key>IORegistryEntryID</key><integer>2</integer>",
        ),
        good.replace(
            "</plist>",
            "</plist><plist version=\"1.0\"><array/></plist>",
        ),
    ];
    for text in bad {
        let rows = row(1, 501, "0:00.00", 1, "/one");
        let lab = Lab::new(rows.clone(), rows);
        lab.process(1, 1);
        lab.write("ioreg", json!({"stdout_readings":[good,text]}));
        let a = lab.answer();
        assert!(a["host"]["disk"]["read_bytes_per_second"].is_null());
        assert!(a["host"]["disk"]["written_bytes_per_second"].is_null());
        assert_eq!(a["processes"][0]["disk"]["written_bytes"], 0);
        assert_eq!(a["processes"][0]["cpu_percent"], 0.0);
        assert!(a["volumes"].is_array());
        assert!(
            a["skipped"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s["measurement"] == "host.disk"
                    && s["count"] == 1
                    && s["fix"].as_str().unwrap().contains("hostvitals doctor"))
        );
    }
    for state in [
        json!({"exit_code":77,"stderr":"denied"}),
        json!({"stdout":"x".repeat(32*1024*1024+1)}),
    ] {
        let rows = row(1, 501, "0:00.00", 1, "/one");
        let lab = Lab::new(rows.clone(), rows);
        lab.process(1, 1);
        lab.write("ioreg", state);
        let a = lab.answer();
        assert!(a["host"]["disk"]["window_seconds"].is_null());
        assert!(a["host"]["disk"]["read_bytes_per_second"].is_null());
        assert!(
            a["skipped"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s["measurement"] == "host.disk"
                    && !s["reason"].as_str().unwrap().is_empty())
        );
    }
}

#[test]
fn disk_partial_regressed_and_overflowed_directions_retain_independent_rates() {
    let cases = [
        (
            registry(&[(1, Some(100), Some(200))]),
            registry(&[(1, None, Some(220))]),
        ),
        (
            registry(&[(1, Some(100), Some(200))]),
            registry(&[(1, Some(99), Some(220))]),
        ),
        (
            registry(&[(1, Some(100), Some(200))]),
            registry(&[(1, Some(110), Some(220))])
                .replace("<integer>110</integer>", "<string>110</string>"),
        ),
        (
            registry(&[(1, Some(100), Some(200))]),
            registry(&[(1, Some(110), Some(220))]).replace(
                "<integer>110</integer>",
                "<integer>18446744073709551616</integer>",
            ),
        ),
        (
            registry(&[(1, Some(0), Some(0)), (2, Some(0), Some(0))]),
            registry(&[(1, Some(u64::MAX), Some(10)), (2, Some(1), Some(10))]),
        ),
    ];
    for (before, after) in cases {
        let rows = row(1, 501, "0:00.00", 1, "/one");
        let lab = Lab::new(rows.clone(), rows);
        lab.process(1, 1);
        lab.write("ioreg", json!({"stdout_readings":[before,after]}));
        let a = lab.answer();
        let disk = &a["host"]["disk"];
        assert!(disk["read_bytes_per_second"].is_null(), "{disk}");
        assert!(
            (disk["written_bytes_per_second"].as_f64().unwrap()
                * disk["window_seconds"].as_f64().unwrap()
                - 20.0)
                .abs()
                < 0.001
        );
        assert!(
            a["skipped"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s["measurement"] == "host.disk.read_bytes_per_second" && s["count"] == 1)
        );
    }
}

#[test]
fn disk_never_sums_descendant_statistics() {
    let rows = row(1, 501, "0:00.00", 1, "/one");
    let lab = Lab::new(rows.clone(), rows);
    lab.process(1, 1);
    let xml = include_str!("fixtures/ioreg.xml");
    lab.write("ioreg",json!({"stdout_readings":[xml,xml.replace("<integer>1000</integer>","<integer>1100</integer>").replace("<integer>9999999</integer>","<integer>19999999</integer>")]}));
    let a = lab.answer();
    let disk = &a["host"]["disk"];
    assert!(
        (disk["read_bytes_per_second"].as_f64().unwrap()
            * disk["window_seconds"].as_f64().unwrap()
            - 100.0)
            .abs()
            < 0.001
    );
    assert_eq!(disk["written_bytes_per_second"], 0.0);
}

#[test]
fn process_disk_uses_two_readings_and_ranks_complete_apps_by_window_writes() {
    let rows = row(10, 501, "0:00.00", 1, "/App")
        + &row(11, 501, "0:00.00", 1, "/helper")
        + &row(20, 501, "0:00.00", 1, "/tie")
        + &row(30, 501, "0:00.00", 1, "/zero")
        + &row(40, 0, "0:00.00", 1, "/root");
    let lab = Lab::new(rows.clone(), rows);
    for (pid, app, read, written) in [
        (10, 10, 50, 600),
        (11, 10, 60, 700),
        (20, 20, 0, 700),
        (30, 30, 0, 0),
        (40, 10, 999, 9999),
    ] {
        lab.process(pid, app);
        lab.write(&format!("now-rusage-before-{pid}"), json!({"status":"available","data":{"resident_bytes":999,"footprint_bytes":1000,"peak_footprint_bytes":2000,"read_bytes":9000,"written_bytes":8000,"energy_nj":0}}));
        lab.write(&format!("now-rusage-{pid}"), json!({"status":"available","data":{"resident_bytes":999,"footprint_bytes":3000,"peak_footprint_bytes":4000,"read_bytes":9000+read,"written_bytes":8000+written,"energy_nj":0}}));
    }
    let a = lab.answer();
    assert_eq!(a["processes"][0]["disk"]["read_bytes"], 50);
    assert_eq!(a["processes"][0]["disk"]["written_bytes"], 600);
    // Measured between the two rusage readings; the first is taken beside the wait, so a
    // slow first ps may leave it under --seconds (ADR 0009).
    let disk_window = a["processes"][0]["disk"]["window_seconds"]
        .as_f64()
        .unwrap();
    assert!(disk_window > 0.0 && disk_window != 1.0, "{disk_window}");
    assert_eq!(a["processes"][0]["footprint_bytes"], 3000);
    assert_eq!(a["processes"][4]["disk"]["written_bytes"], Value::Null);
    assert_eq!(a["rankings"]["processes_by_disk_written"][0]["pid"], 11);
    assert_eq!(a["rankings"]["processes_by_disk_written"][1]["pid"], 20);
    assert_eq!(a["rankings"]["apps_by_disk_written"][0]["app_pid"], 20);
    assert_eq!(a["rankings"]["apps_by_disk_written"][1]["app_pid"], 30);
    assert_eq!(
        a["rankings"]["apps_by_disk_written"][1]["disk"]["written_bytes"],
        0
    );
    assert!(a["apps"][0]["disk"]["written_bytes"].is_null());
    assert!(
        a["skipped"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["measurement"] == "disk"
                && s["count"] == 1
                && s["fix"] == "sudo hostvitals now")
    );
}

#[test]
fn process_disk_identity_failed_baselines_and_regressions_never_invent_activity() {
    let before = row(1, 501, "0:00.00", 1, "/reused")
        + &row(2, 501, "0:00.00", 1, "/regressed")
        + &row(3, 501, "0:00.00", 1, "/failed baseline")
        + &row(4, 501, "0:00.00", 1, "/failed final");
    let after = row(1, 501, "0:00.00", 1, "/reused").replace("Oct 12", "Oct 25")
        + &row(2, 501, "0:00.00", 1, "/regressed")
        + &row(3, 501, "0:00.00", 1, "/failed baseline")
        + &row(4, 501, "0:00.00", 1, "/failed final")
        + &row(5, 501, "0:00.00", 1, "/new");
    let lab = Lab::new(before, after);
    for pid in 1..=5 {
        lab.process(pid, 1);
        lab.write(&format!("now-rusage-before-{pid}"),json!({"status":"available","data":{"resident_bytes":1,"footprint_bytes":1,"peak_footprint_bytes":1,"read_bytes":100,"written_bytes":100,"energy_nj":0}}));
        lab.write(&format!("now-rusage-{pid}"),json!({"status":"available","data":{"resident_bytes":1,"footprint_bytes":200,"peak_footprint_bytes":300,"read_bytes":99,"written_bytes":120,"energy_nj":0}}));
    }
    lab.write(
        "now-rusage-before-3",
        json!({"status":"unavailable","reason":"baseline denied"}),
    );
    lab.write(
        "now-rusage-4",
        json!({"status":"unavailable","reason":"process exited"}),
    );
    let a = lab.answer();
    for index in [0, 2, 3, 4] {
        assert!(a["processes"][index]["disk"]["read_bytes"].is_null());
        assert!(a["processes"][index]["disk"]["written_bytes"].is_null());
        assert!(a["processes"][index]["disk"]["window_seconds"].is_null());
    }
    assert!(a["processes"][1]["disk"]["read_bytes"].is_null());
    assert_eq!(a["processes"][1]["disk"]["written_bytes"], 20);
    assert_eq!(a["processes"][2]["footprint_bytes"], 200);
    assert_eq!(
        a["rankings"]["processes_by_disk_written"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(a["rankings"]["processes_by_disk_written"][0]["pid"], 2);
    assert_eq!(a["rankings"]["apps_by_disk_written"], json!([]));
    assert!(
        a["skipped"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["measurement"] == "disk.written_bytes"
                && s["count"] == 4
                && s["reason"].as_str().unwrap().contains("baseline denied"))
    );
}

#[test]
fn app_disk_checks_its_sum_without_hiding_the_independent_direction_or_host() {
    let rows = row(1, 501, "0:00.00", 1, "/App") + &row(2, 501, "0:00.00", 1, "/helper");
    let lab = Lab::new(rows.clone(), rows);
    for (pid, writes) in [(1, 10), (2, 20)] {
        lab.process(pid, 1);
        lab.write(&format!("now-rusage-{pid}"),json!({"status":"available","data":{"resident_bytes":1,"footprint_bytes":100,"peak_footprint_bytes":200,"read_bytes":u64::MAX,"written_bytes":writes,"energy_nj":0}}));
    }
    let a = lab.answer();
    assert_eq!(a["processes"][0]["disk"]["read_bytes"], u64::MAX);
    assert!(a["apps"][0]["disk"]["read_bytes"].is_null());
    assert_eq!(a["apps"][0]["disk"]["written_bytes"], 30);
    assert_eq!(
        a["rankings"]["apps_by_disk_written"][0]["disk"]["written_bytes"],
        30
    );
    assert_eq!(a["host"]["disk"]["read_bytes_per_second"], 0.0);
    assert!(
        a["skipped"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["measurement"] == "apps.disk.read_bytes"
                && s["count"] == 1
                && s["reason"].as_str().unwrap().contains("overflow"))
    );
}

#[test]
fn missing_directional_source_is_explicit_and_never_uses_process_bytes_as_host_traffic() {
    let rows = row(1, 501, "0:00.00", 1, "/one");
    let lab = Lab::new(rows.clone(), rows);
    lab.process(1, 1);
    fs::remove_file(lab.0.join("bin/ioreg")).unwrap();
    let a = lab.answer();
    assert!(a["host"]["disk"]["read_bytes_per_second"].is_null());
    assert!(a["host"]["disk"]["written_bytes_per_second"].is_null());
    assert_eq!(a["processes"][0]["disk"]["written_bytes"], 0);
    assert!(
        a["skipped"].as_array().unwrap().iter().any(
            |s| s["measurement"] == "host.disk" && s["fix"].as_str().unwrap().contains("PATH=")
        )
    );
}

#[test]
fn malformed_failed_or_missing_volume_reports_are_unknown_not_empty_inventories() {
    for text in [
        "",
        "not df",
        "Filesystem 1024-blocks Used Available Capacity Mounted on\n",
        "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/a 1000 500 500 50% /\ntruncated",
        "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/a 1000 500 500 50% /\n/dev/a 1000 500 500 50% /\n",
    ] {
        let rows = row(1, 501, "0:00.00", 1, "/one");
        let lab = Lab::new(rows.clone(), rows);
        lab.process(1, 1);
        lab.write("df", json!({"stdout":text}));
        let a = lab.answer();
        assert!(a["volumes"].is_null());
        assert_eq!(a["host"]["disk"]["written_bytes_per_second"], 0.0);
        assert!(
            a["skipped"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s["measurement"] == "volumes"
                    && s["count"] == 1
                    && s["fix"].as_str().unwrap().contains("df -a -l -k -P"))
        );
    }
    let rows = row(1, 501, "0:00.00", 1, "/one");
    let lab = Lab::new(rows.clone(), rows);
    lab.process(1, 1);
    lab.write("df", json!({"exit_code":77,"stderr":"volume inaccessible"}));
    let a = lab.answer();
    assert!(a["volumes"].is_null());
    assert!(a["skipped"].as_array().unwrap().iter().any(|s| {
        s["measurement"] == "volumes"
            && s["reason"]
                .as_str()
                .unwrap()
                .contains("volume inaccessible")
    }));
}

#[test]
fn a_filesystem_name_with_spaces_keeps_every_volume() {
    // Xcode's CoreDevice mounts a devicefs whose name has spaces; it once
    // dropped the whole volume inventory and gated main red (sunfmin/control#855).
    let rows = row(1, 501, "0:00.00", 1, "/one");
    let lab = Lab::new(rows.clone(), rows);
    lab.process(1, 1);
    lab.write("df",json!({"stdout":"Filesystem                                                                                        1024-blocks      Used  Available Capacity  Mounted on\n/dev/disk3s1s1                                                                                      482797652  13759480   49446476    22%    /\ndevices -- file:///Users/someone/Library/Containers/com.apple.CoreDevice.CoreDeviceService/Data/  1073741824         0 1073741824     0%    /Users/someone/Library/Developer/CoreDevice/DeviceFS\nmy disk 2 1000 500 500 50% /Volumes/my disk 2\n"}));
    let a = lab.answer();
    let volumes = a["volumes"]
        .as_array()
        .expect("mounted local volume inventory");
    assert_eq!(volumes.len(), 3);
    assert_eq!(volumes[0]["filesystem"], "/dev/disk3s1s1");
    assert_eq!(volumes[0]["mount_point"], "/");
    assert_eq!(volumes[0]["free_bytes"], 49446476u64 * 1024);
    assert_eq!(
        volumes[1],
        json!({"filesystem":"devices -- file:///Users/someone/Library/Containers/com.apple.CoreDevice.CoreDeviceService/Data/","mount_point":"/Users/someone/Library/Developer/CoreDevice/DeviceFS","size_bytes":1099511627776u64,"free_bytes":1099511627776u64,"free_share":1.0})
    );
    assert_eq!(volumes[2]["filesystem"], "my disk 2");
    assert_eq!(volumes[2]["mount_point"], "/Volumes/my disk 2");
    assert_eq!(volumes[2]["free_bytes"], 512000);
    assert!(
        !a["skipped"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["measurement"] == "volumes")
    );
}

#[test]
fn every_local_volume_has_capacity_and_only_strictly_low_free_space_suggests_diskreap() {
    let rows = row(1, 501, "0:00.00", 1, "/one");
    let lab = Lab::new(rows.clone(), rows);
    lab.process(1, 1);
    lab.healthy_memory(1024000);
    lab.write("df",json!({"stdout":"Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/shared1 1000 800 90 90% /Volumes/low space\n/dev/shared2 1000 800 90 90% /Volumes/shared capacity\n/dev/exact 1000 800 100 89% /\n/dev/above 1000 800 110 88% /Volumes/above\n/dev/zero 0 0 0 100% /Volumes/zero\n/dev/unknown - - - - /Volumes/unknown\n"}));
    // An executable suggestion must remain untouched even when it is on PATH.
    use std::os::unix::fs::PermissionsExt;
    fs::write(
        lab.0.join("bin/diskreap"),
        "#!/bin/sh\n: > \"$HOSTVITALS_PROBE_FIXTURES/diskreap-called\"\n",
    )
    .unwrap();
    fs::set_permissions(
        lab.0.join("bin/diskreap"),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    let a = lab.answer();
    let volumes = a["volumes"]
        .as_array()
        .expect("mounted local volume inventory");
    assert_eq!(volumes.len(), 6);
    assert_eq!(
        volumes[0],
        json!({"filesystem":"/dev/shared1","mount_point":"/Volumes/low space","size_bytes":1024000,"free_bytes":92160,"free_share":0.09})
    );
    assert_eq!(volumes[1]["free_bytes"], 92160);
    assert_eq!(volumes[4]["size_bytes"], 0);
    assert!(volumes[4]["free_share"].is_null());
    assert!(volumes[5]["size_bytes"].is_null());
    let findings = a["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 2);
    assert_eq!(
        findings[0],
        json!({"rule":"volume_free","subject":{"kind":"volume","filesystem":"/dev/shared1","mount_point":"/Volumes/low space"},"measured":{"size_bytes":1024000,"free_bytes":92160,"free_share":0.09},"threshold":{"comparison":"<","percent":10},"next_command":"diskreap scan"})
    );
    assert_eq!(findings[1]["next_command"], "diskreap scan");
    assert!(!lab.0.join("diskreap-called").exists());
    let state: Value = serde_json::from_slice(&fs::read(lab.0.join("df.json")).unwrap()).unwrap();
    assert_eq!(state["calls"], json!([["-a", "-l", "-k", "-P"]]));
    assert!(
        a["skipped"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["measurement"] == "volumes" && s["count"] == 2)
    );
}

#[test]
fn volumes_read_a_captured_df_report_whose_filesystem_names_have_spaces() {
    let rows = row(1, 501, "0:00.00", 1, "/one");
    let lab = Lab::new(rows.clone(), rows);
    lab.process(1, 1);
    let report = include_str!("fixtures/df-coredevice.txt").to_owned()
        + "//someone@nas/Shared Media  2000  1000  1000    50%    /Volumes/Shared Media\n";
    lab.write("df", json!({"stdout": report}));
    let a = lab.answer();
    let volumes = a["volumes"]
        .as_array()
        .expect("mounted local volume inventory");
    assert_eq!(volumes.len(), 16);
    assert!(volumes.iter().any(|v| v["mount_point"] == "/"));
    assert!(volumes.contains(&json!({
        "filesystem": "devices -- file:///Users/someone/Library/Containers/com.apple.CoreDevice.CoreDeviceService/Data/",
        "mount_point": "/Users/someone/Library/Developer/CoreDevice/DeviceFS",
        "size_bytes": 1099511627776u64,
        "free_bytes": 1099511627776u64,
        "free_share": 1.0
    })));
    assert!(volumes.contains(&json!({
        "filesystem": "//someone@nas/Shared Media",
        "mount_point": "/Volumes/Shared Media",
        "size_bytes": 2048000,
        "free_bytes": 1024000,
        "free_share": 0.5
    })));
}

#[test]
fn disk_help_describes_measurements_completeness_ranking_and_the_authoritative_threshold() {
    let out = Command::new(env!("CARGO_BIN_EXE_hostvitals"))
        .args(["now", "--help"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let help = String::from_utf8(out.stdout).unwrap();
    for term in [
        "host.disk",
        "read_bytes_per_second",
        "written_bytes_per_second",
        "block-device accounting",
        "virtual",
        "disk.window_seconds",
        "processes_by_disk_written",
        "apps_by_disk_written",
        "mount_point",
        "filesystem",
        "size_bytes",
        "free_bytes",
        "free_share",
        "diskreap scan",
        "shared",
        "null",
    ] {
        assert!(help.contains(term), "missing {term}");
    }
    assert!(help.contains(&format!(
        "free < {}%",
        hostvitals_policy::disk::VOLUME_FREE_PERCENT
    )));
    assert!(!help.contains("{const:"));
}

#[test]
fn energy_impact_includes_every_user_and_ranks_complete_responsible_apps() {
    let rows = row(10, 0, "0:00.00", 1, "/daemon")
        + &row(20, 501, "0:00.00", 1, "/App")
        + &row(21, 501, "0:00.00", 1, "/helper");
    let lab = Lab::new(rows.clone(), rows);
    for (pid, app) in [(10, 10), (20, 20), (21, 20)] {
        lab.process(pid, app);
    }
    lab.write("top", json!({"stdout":"Processes: 3 total\nPID POWER\n10 0.0\n20 0.0\n21 0.0\nProcesses: 3 total\nPID POWER\n10 12.5\n20 8.0\n21 7.0\n"}));
    let a = lab.answer();
    assert_eq!(a["processes"][0]["energy_impact"], 12.5);
    assert_eq!(a["processes"][1]["energy_impact"], 8.0);
    assert_eq!(a["processes"][2]["energy_impact"], 7.0);
    assert_eq!(a["apps"][1]["energy_impact"], 15.0);
    assert_eq!(a["rankings"]["processes_by_energy"][0]["pid"], 10);
    assert_eq!(
        a["rankings"]["processes_by_energy"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(a["rankings"]["apps_by_energy"][0]["app_pid"], 20);
    let state: Value = serde_json::from_slice(&fs::read(lab.0.join("top.json")).unwrap()).unwrap();
    assert_eq!(
        state["calls"][0],
        json!(["-l", "2", "-s", "1", "-stats", "pid,power"])
    );
}

#[test]
fn battery_and_thermal_report_charge_source_time_and_cpu_limiting() {
    for (battery, expected) in [
        (
            "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1)\t64%; discharging; 3:45 remaining present: true\n",
            json!({"present":true,"charge_percent":64,"charging":false,"state":"discharging","power_source":"Battery Power","time_remaining_minutes":225}),
        ),
        (
            "Now drawing from 'AC Power'\n -InternalBattery-0 (id=1)\t99%; charging; (no estimate) present: true\n",
            json!({"present":true,"charge_percent":99,"charging":true,"state":"charging","power_source":"AC Power","time_remaining_minutes":null}),
        ),
        (
            "Now drawing from 'AC Power'\n",
            json!({"present":false,"charge_percent":null,"charging":null,"state":null,"power_source":"AC Power","time_remaining_minutes":null}),
        ),
    ] {
        let rows = row(10, 501, "0:00.00", 1, "/App");
        let lab = Lab::new(rows.clone(), rows);
        lab.process(10, 10);
        lab.write("pmset", json!({"stdout_readings":[battery,"CPU_Speed_Limit = 75\nCPU_Scheduler_Limit = 90\nCPU_Available_CPUs = 6\n"]}));
        let a = lab.answer();
        assert_eq!(a["host"]["battery"], expected);
        assert_eq!(
            a["host"]["thermal"],
            json!({"pressure":"nominal","cpu_speed_limit_percent":75,"cpu_scheduler_limit_percent":90,"available_cpus":6,"cpu_throttled":true})
        );
        let finding = a["findings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["rule"] == "cpu_throttled")
            .unwrap();
        assert_eq!(finding["subject"], json!({"kind":"host"}));
        assert_eq!(finding["measured"]["cpu_speed_limit_percent"], 75);
        assert_eq!(
            finding["threshold"],
            json!({"comparison":"<","cpu_speed_limit_percent":100})
        );
        assert_eq!(finding["next_command"], "hostvitals now --top 20");
    }
}

#[test]
fn component_power_uses_ioreport_units_elapsed_window_and_gpu_residency_without_root() {
    let rows = row(10, 501, "0:00.00", 1, "/App");
    let lab = Lab::new(rows.clone(), rows);
    lab.process(10, 10);
    lab.write(
        "now-power",
        json!({"status":"available","data":{"window_seconds":1.5,"energy":[
        {"name":"DIE_0_CPU Energy","unit":"mJ","value":2000},
        {"name":"DIE_1_CPU Energy","unit":"mJ","value":1000},
        {"name":"GPU Energy","unit":"uJ","value":600000},
        {"name":"ANE0 Energy","unit":"nJ","value":300000000}],
        "gpu_states":[["OFF",750],["IDLE",0],["P1",100],["P2",150]]}}),
    );
    let a = lab.answer();
    assert_eq!(
        a["host"]["power"],
        json!({"window_seconds":1.5,"cpu_watts":2.0,"gpu_watts":0.4,"ane_watts":0.2,"gpu_active_share":0.25})
    );
}

#[test]
fn gpu_time_is_skipped_without_root_and_read_over_the_window_with_root() {
    for euid in [501, 0] {
        let rows = row(10, 501, "0:00.00", 1, "/App") + &row(20, 0, "0:00.00", 1, "/daemon");
        let lab = Lab::new(rows.clone(), rows);
        lab.process(10, 10);
        lab.process(20, 20);
        for i in 0..2 {
            let path = lab.0.join(format!("now-host-{i}.json"));
            let mut h: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            h["data"]["euid"] = json!(euid);
            fs::write(path, h.to_string()).unwrap();
        }
        lab.write("powermetrics",json!({"calls":[],"stdout":"*** Sampled system activity (Mon Oct 26 2026) (1250.00ms elapsed) ***\n\nName ID CPU ms/s User% GPU ms/s\nApp with spaces 10 5.0 20.0 40.0\ndaemon 20 0.0 0.0 0.0\n\n"}));
        let a = lab.answer();
        let state: Value =
            serde_json::from_slice(&fs::read(lab.0.join("powermetrics.json")).unwrap()).unwrap();
        if euid == 0 {
            assert_eq!(a["processes"][0]["gpu_time_ms"], 50.0);
            assert_eq!(a["processes"][1]["gpu_time_ms"], 0.0);
            assert_eq!(a["host"]["gpu_time_window_seconds"], 1.25);
            assert_eq!(
                state["calls"],
                json!([[
                    "-n",
                    "1",
                    "-i",
                    "1000",
                    "--samplers",
                    "tasks",
                    "--show-process-gpu"
                ]])
            );
        } else {
            assert_eq!(state["calls"], json!([]));
            assert!(a["processes"][0]["gpu_time_ms"].is_null());
            let skipped = a["skipped"]
                .as_array()
                .unwrap()
                .iter()
                .find(|s| s["measurement"] == "gpu_time_ms")
                .unwrap();
            assert!(skipped["reason"].as_str().unwrap().contains("root"));
            assert_eq!(skipped["fix"], "sudo hostvitals now --seconds 1 --top 2");
        }
    }
}

#[test]
fn healthy_findings_are_first_and_app_sums_do_not_create_process_findings() {
    let before = row(10, 501, "1000:00.00", 1, "/App") + &row(11, 501, "1000:00.00", 1, "/helper");
    let after = row(10, 501, "1000:00.60", 1, "/App") + &row(11, 501, "1000:00.60", 1, "/helper");
    let lab = Lab::new(before, after);
    lab.healthy_memory(10240);
    lab.process(10, 10);
    lab.process(11, 10);
    let out = lab.run(&["now", "--seconds", "1", "--top", "1"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(String::from_utf8_lossy(&out.stdout).starts_with("{\"findings\":[],"));
    let a: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(a["findings"], json!([]));
    assert_eq!(a["skipped"].as_array().unwrap().len(), 1);
    assert_eq!(a["skipped"][0]["measurement"], "gpu_time_ms");
    assert_eq!(a["apps"][0]["resident_bytes"], 2048);
    let window = a["window_seconds"].as_f64().unwrap();
    assert!((a["apps"][0]["cpu_percent"].as_f64().unwrap() * window - 120.0).abs() < 0.001);
}

#[test]
fn ioreport_failure_retains_every_other_energy_observation() {
    let rows = row(10, 501, "0:00.00", 1, "/App");
    let lab = Lab::new(rows.clone(), rows);
    lab.process(10, 10);
    lab.write(
        "now-power",
        json!({"status":"unavailable","reason":"IOReport private symbol removed by fixture"}),
    );
    let a = lab.answer();
    assert_eq!(a["processes"][0]["energy_impact"], 0.0);
    assert_eq!(a["apps"][0]["energy_impact"], 0.0);
    assert_eq!(a["host"]["battery"]["present"], false);
    assert_eq!(a["host"]["thermal"]["cpu_throttled"], false);
    assert_eq!(a["processes"][0]["cpu_percent"], 0.0);
    assert_eq!(a["host"]["network"]["bytes_in_per_second"], 0.0);
    let power = &a["host"]["power"];
    for key in [
        "window_seconds",
        "cpu_watts",
        "gpu_watts",
        "ane_watts",
        "gpu_active_share",
    ] {
        assert!(power[key].is_null());
    }
    let skipped = a["skipped"].as_array().unwrap();
    assert_eq!(skipped.len(), 2);
    let power_skip = skipped
        .iter()
        .find(|s| s["measurement"] == "power")
        .unwrap();
    assert!(
        power_skip["reason"]
            .as_str()
            .unwrap()
            .contains("symbol removed")
    );
    assert!(
        power_skip["fix"]
            .as_str()
            .unwrap()
            .contains("hostvitals doctor")
    );
}

#[test]
fn incomplete_energy_and_reused_process_ids_never_form_complete_app_scores() {
    let before = row(10, 501, "0:00.00", 1, "/App")
        + &row(11, 501, "0:00.00", 1, "/helper")
        + &row(12, 501, "0:00.00", 1, "/old");
    let after = before.replace("/old", "/replacement").replace(
        "12 1 501 owner 0:00.00 1 Mon Oct 12",
        "12 1 501 owner 0:00.00 1 Mon Oct 25",
    );
    let lab = Lab::new(before, after);
    for pid in [10, 11, 12] {
        lab.process(pid, 10);
    }
    lab.write(
        "top",
        json!({"stdout":"PID POWER\n10 0.0\nPID POWER\n10 10.0\n12 30.0\n"}),
    );
    let a = lab.answer();
    assert_eq!(a["processes"][0]["energy_impact"], 10.0);
    assert!(a["processes"][1]["energy_impact"].is_null());
    assert!(a["processes"][2]["energy_impact"].is_null());
    assert!(a["apps"][0]["energy_impact"].is_null());
    assert_eq!(a["rankings"]["apps_by_energy"], json!([]));
    assert_eq!(
        a["rankings"]["processes_by_energy"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(
        a["skipped"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["measurement"] == "energy_impact" && s["count"] == 2)
    );
}

#[test]
fn overflowing_app_energy_totals_are_unknown_and_excluded_from_rankings() {
    let rows = row(10, 501, "0:00.00", 1, "/App") + &row(11, 501, "0:00.00", 1, "/helper");
    let lab = Lab::new(rows.clone(), rows);
    lab.process(10, 10);
    lab.process(11, 10);
    lab.write(
        "top",
        json!({"stdout":"PID POWER\n10 0\n11 0\nPID POWER\n10 1e308\n11 1e308\n"}),
    );
    let a = lab.answer();
    assert!(a["apps"][0]["energy_impact"].is_null());
    assert_eq!(a["rankings"]["apps_by_energy"], json!([]));
    assert_eq!(
        a["rankings"]["processes_by_energy"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn zero_accumulated_or_regressed_energy_counters_are_unknown_while_valid_idle_is_zero() {
    let rows = row(10, 501, "0:00.00", 1, "/App");
    let lab = Lab::new(rows.clone(), rows);
    lab.process(10, 10);
    lab.write("now-power",json!({"status":"available","data":{"window_seconds":1.0,"energy":[
        {"name":"CPU Energy","unit":"mJ","value":0,"counter_before":0,"counter_after":0},
        {"name":"GPU Energy","unit":"mJ","value":0,"counter_before":100,"counter_after":100},
        {"name":"ANE Energy","unit":"mJ","value":0,"counter_before":100,"counter_after":99}],"gpu_states":[["OFF",100]]}}));
    let a = lab.answer();
    assert!(a["host"]["power"]["cpu_watts"].is_null());
    assert!(a["host"]["power"]["ane_watts"].is_null());
    assert_eq!(a["host"]["power"]["gpu_watts"], 0.0);
    assert_eq!(a["host"]["power"]["gpu_active_share"], 0.0);
    for key in ["power.cpu_watts", "power.ane_watts"] {
        assert!(
            a["skipped"]
                .as_array()
                .unwrap()
                .iter()
                .any(|s| s["measurement"] == key)
        );
    }
}

#[test]
fn frozen_cpu_energy_never_appears_as_zero_watt_cpu_power() {
    let rows = row(10, 501, "0:00.00", 1, "/App");
    let lab = Lab::new(rows.clone(), rows);
    lab.process(10, 10);
    lab.write("now-power",json!({"status":"available","data":{"window_seconds":1.0,"energy":[
        {"name":"CPU Energy","unit":"mJ","value":0,"counter_before":100,"counter_after":100},
        {"name":"GPU Energy","unit":"mJ","value":10,"counter_before":100,"counter_after":110},
        {"name":"ANE Energy","unit":"mJ","value":0,"counter_before":100,"counter_after":100}],"gpu_states":[["OFF",100]]}}));
    let a = lab.answer();
    assert!(a["host"]["power"]["cpu_watts"].is_null());
    assert!(a["host"]["power"]["ane_watts"].is_null());
    assert_eq!(a["host"]["power"]["gpu_watts"], 0.01);
    assert!(
        a["skipped"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["measurement"] == "power.cpu_watts")
    );
}

#[test]
fn optional_energy_cli_failures_leave_cpu_memory_network_and_power_answered() {
    let rows = row(10, 501, "0:00.00", 1, "/App");
    let lab = Lab::new(rows.clone(), rows);
    lab.process(10, 10);
    for i in 0..2 {
        let path = lab.0.join(format!("now-host-{i}.json"));
        let mut h: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        h["data"]["euid"] = json!(0);
        fs::write(path, h.to_string()).unwrap();
    }
    for tool in ["top", "pmset", "powermetrics"] {
        lab.write(
            tool,
            json!({"exit_code":77,"stderr":"fixture denied this source"}),
        );
    }
    let a = lab.answer();
    assert_eq!(a["processes"][0]["cpu_percent"], 0.0);
    assert_eq!(a["processes"][0]["resident_bytes"], 1024);
    assert_eq!(a["host"]["network"]["bytes_out_per_second"], 0.0);
    assert_eq!(a["host"]["power"]["cpu_watts"], 0.0);
    assert!(a["host"]["battery"].is_null());
    assert_eq!(
        a["host"]["thermal"],
        json!({"pressure":"nominal","cpu_speed_limit_percent":null,"cpu_scheduler_limit_percent":null,"available_cpus":null,"cpu_throttled":null})
    );
    assert!(a["processes"][0]["energy_impact"].is_null());
    assert!(a["processes"][0]["gpu_time_ms"].is_null());
    assert_eq!(a["rankings"]["processes_by_energy"], json!([]));
    for key in [
        "battery",
        "thermal.cpu_limits",
        "gpu_time_ms",
        "energy_impact",
    ] {
        let skipped = a["skipped"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["measurement"] == key)
            .unwrap();
        assert!(
            skipped["reason"]
                .as_str()
                .unwrap()
                .contains("fixture denied")
        );
        assert!(skipped["fix"].as_str().unwrap().contains("PATH="));
    }
}

#[test]
fn sustained_cpu_and_resident_findings_cover_processes_outside_rankings() {
    let before = row(10, 501, "1000:00.00", 300, "/App")
        + &row(20, 501, "2000:00.00", 200, "/helper")
        + &row(30, 501, "0:00.00", 1, "/brief work");
    let after = row(10, 501, "1010:00.00", 300, "/App")
        + &row(20, 501, "2005:00.00", 200, "/helper")
        + &row(30, 501, "0:01.00", 1, "/brief work");
    let lab = Lab::new(before, after);
    lab.healthy_memory(1024000);
    for pid in [10, 20, 30] {
        lab.process(pid, 10);
    }
    lab.write(
        "nettop",
        json!({"delay_ms":200,"stdout":",bytes_in,bytes_out,\n"}),
    );
    let standin = fs::read_link(lab.0.join("bin/ps")).unwrap();
    std::os::unix::fs::symlink(standin, lab.0.join("bin/sample")).unwrap();
    lab.write(
        "sample",
        json!({"report":include_str!("../../policy/tests/fixtures/sample-busy.txt"),"calls":[]}),
    );
    let out = lab.run(&["now", "--seconds", "1", "--top", "1"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.starts_with("{\"findings\":"));
    let a: Value = serde_json::from_str(&text).unwrap();
    // The Window is measured between the two process tables, never assumed to be --seconds.
    let window = a["window_seconds"].as_f64().unwrap();
    assert!(window > 1.0, "{window}");
    assert!(a["processes"][2]["cpu_percent"].as_f64().unwrap() < 100.0);
    let findings = a["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 4, "{findings:?}");
    for (i, (pid, resident, percent, hundredths, name)) in [
        (10, 307200, 30.0, 60000, "App"),
        (20, 204800, 20.0, 30000, "helper"),
    ]
    .into_iter()
    .enumerate()
    {
        let subject = json!({"kind":"process", "pid":pid, "started_at":"Mon Oct 12 17:34:33 2026", "name":name});
        assert_eq!(
            findings[i * 2],
            json!({
                "rule":"process_resident", "subject":subject,
                "measured":{"resident_bytes":resident,"host_memory_bytes":1024000,"percent":percent},
                "threshold":{"comparison":">","percent":10},
                "next_command":format!("hostvitals memory {pid}")
            })
        );
        let cpu = &findings[i * 2 + 1];
        assert_eq!(cpu["rule"], "process_cpu");
        assert_eq!(cpu["subject"], subject);
        assert_eq!(cpu["threshold"], json!({"comparison":">=","cores":1}));
        assert_eq!(cpu["next_command"], format!("hostvitals profile {pid}"));
        assert_eq!(cpu["measured"]["cpu_hundredths"], hundredths);
        assert_eq!(cpu["measured"]["window_seconds"], a["window_seconds"]);
        let nanos = cpu["measured"]["window_nanoseconds"].as_u64().unwrap();
        assert!((nanos as f64 / 1e9 - window).abs() < 1e-9);
        let reported = cpu["measured"]["cpu_percent"].as_f64().unwrap();
        assert!(reported >= 100.0);
        assert!((reported * window - hundredths as f64).abs() < 0.001);
        assert_eq!(
            cpu["measured"]["cpu_percent"],
            a["processes"][i]["cpu_percent"]
        );
    }
    for key in ["processes_by_cpu", "processes_by_memory"] {
        assert_eq!(a["rankings"][key].as_array().unwrap().len(), 1);
        assert_eq!(a["rankings"][key][0]["pid"], 10);
    }
    assert_eq!(a["apps"].as_array().unwrap().len(), 1);
    let sample: Value =
        serde_json::from_slice(&fs::read(lab.0.join("sample.json")).unwrap()).unwrap();
    assert_eq!(
        sample["calls"],
        json!([]),
        "now only suggests investigation"
    );
    let next: Vec<_> = findings[3]["next_command"]
        .as_str()
        .unwrap()
        .split_whitespace()
        .collect();
    let out = lab.run(&next[1..]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let profile: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(profile["pid"], 20);
    assert_eq!(profile["status"], "available");
    assert_eq!(profile["total_samples"], 200);
    assert!(PathBuf::from(profile["report_path"].as_str().unwrap()).is_file());
}

#[test]
fn unmeasured_cpu_never_fabricates_findings_from_lifetime_or_zero_baselines() {
    let before = row(10, 501, "1000:00.00", 1, "/old")
        + &row(11, 501, "1000:00.00", 1, "/regressed")
        + &row(13, 501, "1000:00.00", 1, "/idle");
    let after = row(10, 501, "2000:00.00", 1, "/replacement").replace("Oct 12", "Oct 25")
        + &row(11, 501, "500:00.00", 1, "/regressed")
        + &row(12, 501, "1000:00.00", 1, "/new")
        + &row(13, 501, "1000:00.00", 1, "/idle");
    let lab = Lab::new(before, after);
    lab.healthy_memory(1024000);
    for pid in [10, 11, 12, 13] {
        lab.process(pid, 13);
    }
    let a = lab.answer();
    assert_eq!(a["findings"], json!([]));
    for p in &a["processes"].as_array().unwrap()[..3] {
        assert!(p["cpu_percent"].is_null(), "{p}");
    }
    assert_eq!(a["processes"][3]["cpu_percent"], 0.0);
    assert!(a["apps"][0]["cpu_percent"].is_null());
    assert_eq!(a["rankings"]["apps_by_cpu"], json!([]));
    assert_eq!(
        a["rankings"]["processes_by_cpu"].as_array().unwrap().len(),
        1
    );
    assert!(
        a["skipped"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["measurement"] == "cpu_percent" && s["count"] == 3)
    );
}

#[test]
fn network_rates_include_root_and_rank_processes_and_complete_apps_without_dns() {
    let rows = row(10, 0, "0:00.00", 1, "/root daemon")
        + &row(20, 501, "0:00.00", 1, "/App")
        + &row(21, 501, "0:00.00", 1, "/helper")
        + &row(30, 501, "0:00.00", 1, "/idle");
    let lab = Lab::new(rows.clone(), rows);
    for (pid, app) in [(10, 10), (20, 20), (21, 20), (30, 30)] {
        lab.process(pid, app);
    }
    lab.write("nettop", json!({"stdout_readings":[
        ",bytes_in,bytes_out,\nroot daemon.10,9000000000,8000000000,\nApp.20,10000,20000,\nhelper,with.dots.21,30000,40000,\n",
        ",bytes_in,bytes_out,\nroot daemon.10,9000000600,8000000100,\nApp.20,10400,20500,\nhelper,with.dots.21,30300,40600,\n"
    ]}));
    let a = lab.answer();
    let seconds = a["host"]["network"]["window_seconds"].as_f64().unwrap();
    assert!(seconds >= 1.0);
    for (key, expected) in [
        ("bytes_in_per_second", 1300.0),
        ("bytes_out_per_second", 1200.0),
    ] {
        assert!((a["host"]["network"][key].as_f64().unwrap() * seconds - expected).abs() < 0.001);
    }
    let root = &a["processes"][0];
    assert_eq!(root["uid"], 0);
    assert!(
        (root["network"]["bytes_in_per_second"].as_f64().unwrap() * seconds - 600.0).abs() < 0.001
    );
    assert_eq!(a["processes"][3]["network"]["bytes_in_per_second"], 0.0);
    assert_eq!(a["rankings"]["processes_by_network_in"][0]["pid"], 10);
    assert_eq!(a["rankings"]["processes_by_network_out"][0]["pid"], 21);
    for key in [
        "processes_by_network_in",
        "processes_by_network_out",
        "apps_by_network_in",
        "apps_by_network_out",
    ] {
        assert_eq!(a["rankings"][key].as_array().unwrap().len(), 2);
    }
    let app = &a["rankings"]["apps_by_network_in"][0];
    assert_eq!(app["app_pid"], 20);
    assert_eq!(app["process_count"], 2);
    assert!(
        (app["network"]["bytes_in_per_second"].as_f64().unwrap() * seconds - 700.0).abs() < 0.001
    );
    assert_eq!(a["rankings"]["apps_by_network_out"][0]["app_pid"], 20);
    let state: Value =
        serde_json::from_slice(&fs::read(lab.0.join("nettop.json")).unwrap()).unwrap();
    let calls = state["calls"].as_array().unwrap();
    assert_eq!(calls.len(), 2);
    for call in calls {
        let args = call.as_array().unwrap();
        for flag in ["-n", "-P", "-x"] {
            assert!(args.contains(&json!(flag)), "{call}");
        }
        assert!(
            args.windows(2)
                .any(|pair| pair == [json!("-J"), json!("bytes_in,bytes_out")])
        );
        assert!(
            !args.contains(&json!("-p")),
            "must include every user: {call}"
        );
        assert!(
            !args.contains(&json!("-d")),
            "must read cumulative counters: {call}"
        );
    }
}

#[test]
fn now_measures_the_window_and_ranks_root_memory_and_responsible_apps() {
    let mut before = row(100, 0, "20000:00.00", 10380902, "/usr/libexec/fseventsd");
    before += &row(101, 0, "0:00.00", 20, "/root/idle then busy");
    for pid in 200..231 {
        before += &row(pid, 501, "0:01.00", 138685, "/opt/claude");
    }
    let mut after = row(100, 0, "20000:00.00", 10380902, "/usr/libexec/fseventsd");
    after += &row(101, 0, "0:01.00", 20, "/root/idle then busy");
    for pid in 200..231 {
        after += &row(pid, 501, "0:01.01", 138685, "/opt/claude");
    }
    let lab = Lab::new(before, after);
    lab.process(100, 100);
    lab.process(101, 101);
    for pid in 200..231 {
        lab.process(pid, 200);
    }
    let a = lab.answer();
    assert_eq!(a["source"], "fixtures");
    let findings = a["findings"]
        .as_array()
        .expect("now judges its observations");
    assert_eq!(findings.len(), 3, "{findings:?}");
    assert_eq!(
        findings[0],
        json!({
            "rule":"memory_pressure", "subject":{"kind":"host"},
            "measured":{"pressure":"warn"},
            "threshold":{"comparison":">=","pressure":"warn"},
            "next_command":"hostvitals now --top 20"
        })
    );
    assert_eq!(findings[1]["rule"], "swap_used");
    assert_eq!(findings[1]["subject"], json!({"kind":"host"}));
    assert_eq!(findings[1]["measured"]["used_bytes"], 8568459428u64);
    assert_eq!(findings[1]["measured"]["total_bytes"], 9663676416u64);
    assert!((findings[1]["measured"]["percent"].as_f64().unwrap() - 88.66666327748).abs() < 1e-9);
    assert_eq!(
        findings[1]["threshold"],
        json!({"comparison":">","percent":80})
    );
    assert_eq!(findings[1]["next_command"], "hostvitals now --top 20");
    assert_eq!(findings[2]["rule"], "process_resident");
    assert_eq!(
        findings[2]["subject"],
        json!({
            "kind":"process","pid":100,"started_at":"Mon Oct 12 17:34:33 2026","name":"fseventsd"
        })
    );
    assert_eq!(findings[2]["measured"]["resident_bytes"], 10630043648u64);
    assert_eq!(findings[2]["measured"]["host_memory_bytes"], 51539607552u64);
    assert!((findings[2]["measured"]["percent"].as_f64().unwrap() - 20.624999205271).abs() < 1e-9);
    assert_eq!(
        findings[2]["threshold"],
        json!({"comparison":">","percent":10})
    );
    assert_eq!(findings[2]["next_command"], "hostvitals memory 100");
    assert_eq!(a["processes"].as_array().unwrap().len(), 33);
    assert_eq!(a["host"]["cpu"]["user_percent"], 30.0);
    assert_eq!(a["host"]["cpu"]["system_percent"], 10.0);
    assert_eq!(a["host"]["cpu"]["idle_percent"], 60.0);
    assert_eq!(a["host"]["memory"]["total_bytes"], 51539607552u64);
    assert_eq!(a["host"]["memory"]["pressure"], "warn");
    let memory = &a["rankings"]["processes_by_memory"];
    assert_eq!(memory[0]["name"], "fseventsd");
    assert_eq!(memory[0]["user"], "root");
    assert_eq!(memory[0]["resident_bytes"], 10630043648u64);
    assert_eq!(memory[0]["cpu_percent"], 0.0);
    assert_eq!(memory[0]["started_at"], "Mon Oct 12 17:34:33 2026");
    assert!(memory[0]["footprint_bytes"].is_null());
    assert!(memory[0]["peak_footprint_bytes"].is_null());
    let busy = &a["rankings"]["processes_by_cpu"][0];
    assert_eq!(busy["pid"], 101);
    let window = a["window_seconds"].as_f64().unwrap();
    assert!(window >= 1.0);
    assert!((busy["cpu_percent"].as_f64().unwrap() * window - 100.0).abs() < 0.01);
    let claude = &a["rankings"]["apps_by_memory"][1];
    assert_eq!(claude["name"], "claude");
    assert_eq!(claude["process_count"], 31);
    assert_eq!(claude["resident_bytes"], 4402416640u64);
    assert_eq!(claude["footprint_bytes"], 31000);
    assert_eq!(claude["peak_footprint_bytes"], 62000);
    for key in [
        "processes_by_cpu",
        "processes_by_memory",
        "apps_by_cpu",
        "apps_by_memory",
    ] {
        assert_eq!(a["rankings"][key].as_array().unwrap().len(), 2, "{key}");
    }
    assert_eq!(a["rankings"]["apps_by_cpu"][0]["app_pid"], 101);
    assert_eq!(a["rankings"]["apps_by_cpu"][1]["app_pid"], 200);
    assert!(
        (a["rankings"]["apps_by_cpu"][1]["cpu_percent"]
            .as_f64()
            .unwrap()
            * window
            - 31.0)
            .abs()
            < 0.01
    );
    let skipped = a["skipped"].as_array().unwrap();
    assert_eq!(skipped.len(), 5, "{skipped:?}");
    for measurement in [
        "footprint",
        "disk",
        "apps.disk.read_bytes",
        "apps.disk.written_bytes",
    ] {
        let record = skipped
            .iter()
            .find(|s| s["measurement"] == measurement)
            .unwrap();
        assert_eq!(record["count"], 2);
        assert!(
            record["fix"]
                .as_str()
                .unwrap()
                .starts_with("sudo hostvitals now")
        );
    }
    let gpu = skipped
        .iter()
        .find(|s| s["measurement"] == "gpu_time_ms")
        .unwrap();
    assert_eq!(gpu["count"], 33);
    assert_eq!(gpu["fix"], "sudo hostvitals now --seconds 1 --top 2");
    assert_eq!(skipped[0]["count"], 2);
    assert_eq!(skipped[0]["fix"], "sudo hostvitals now");
}

#[test]
fn now_rejects_invalid_limits_and_explains_every_answer_key() {
    for flag in ["--seconds", "--top"] {
        for value in ["0", "-1", "1.5", "abc", "+2", "18446744073709551616"] {
            let out = Command::new(env!("CARGO_BIN_EXE_hostvitals"))
                .args(["now", flag, value])
                .output()
                .unwrap();
            assert!(!out.status.success());
            let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
            let error = answer["error"].as_str().unwrap();
            assert!(error.contains("whole number at least 1"), "{error}");
            assert!(
                error.contains(&format!("hostvitals now {flag} 1")),
                "{error}"
            );
        }
    }
    let out = Command::new(env!("CARGO_BIN_EXE_hostvitals"))
        .args(["now", "--help"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let help = String::from_utf8(out.stdout).unwrap();
    for key in [
        "energy_impact",
        "gpu_time_ms",
        "gpu_time_window_seconds",
        "processes_by_energy",
        "apps_by_energy",
        "battery",
        "present",
        "charge_percent",
        "charging",
        "state",
        "power_source",
        "time_remaining_minutes",
        "thermal",
        "cpu_speed_limit_percent",
        "cpu_scheduler_limit_percent",
        "available_cpus",
        "cpu_throttled",
        "gpu",
        "registry_id",
        "utilization_percent",
        "power",
        "cpu_watts",
        "gpu_watts",
        "ane_watts",
        "gpu_active_share",
        "findings",
        "rule",
        "subject",
        "kind",
        "measured",
        "threshold",
        "comparison",
        "percent",
        "next_command",
        "used_bytes",
        "host_memory_bytes",
        "cpu_hundredths",
        "window_nanoseconds",
        "cores",
        "source",
        "window_seconds",
        "host",
        "processes",
        "apps",
        "rankings",
        "skipped",
        "cpu",
        "user_percent",
        "system_percent",
        "idle_percent",
        "logical_cores",
        "physical_cores",
        "load_average",
        "memory",
        "total_bytes",
        "free_percent",
        "pressure",
        "swap_used_bytes",
        "swap_total_bytes",
        "compressed_bytes",
        "pid",
        "parent_pid",
        "uid",
        "user",
        "name",
        "started_at",
        "cpu_percent",
        "resident_bytes",
        "footprint_bytes",
        "peak_footprint_bytes",
        "app_pid",
        "process_count",
        "processes_by_cpu",
        "processes_by_memory",
        "apps_by_cpu",
        "apps_by_memory",
        "network",
        "bytes_in_per_second",
        "bytes_out_per_second",
        "processes_by_network_in",
        "processes_by_network_out",
        "apps_by_network_in",
        "apps_by_network_out",
        "measurement",
        "count",
        "reason",
        "fix",
    ] {
        assert!(help.contains(key), "missing {key}: {help}");
    }
    use hostvitals_policy::findings;
    for rule in [
        format!("CPU speed limit < {}%", findings::CPU_SPEED_LIMIT_PERCENT),
        format!(
            "pressure at {} or worse",
            findings::memory_pressure_threshold().name()
        ),
        format!("swap used > {}%", findings::SWAP_USED_PERCENT),
        format!("Resident > {}%", findings::PROCESS_RESIDENT_PERCENT),
        format!("CPU >= {} core", findings::PROCESS_CPU_CORES),
    ] {
        assert!(help.contains(&rule), "missing {rule}: {help}");
    }
    assert!(!help.contains("{const:"));
}

#[test]
fn network_churn_and_regressions_are_null_and_do_not_form_partial_app_or_host_rates() {
    let before = row(10, 501, "0:00.00", 1, "/App")
        + &row(11, 501, "0:00.00", 1, "/reused")
        + &row(12, 501, "0:00.00", 1, "/regressed")
        + &row(13, 501, "0:00.00", 1, "/exited")
        + &row(15, 501, "0:00.00", 1, "/lost socket")
        + &row(16, 501, "0:00.00", 1, "/gained socket");
    let after = row(10, 501, "0:00.00", 1, "/App")
        + &row(11, 501, "0:00.00", 1, "/reused").replace("Oct 12", "Oct 25")
        + &row(12, 501, "0:00.00", 1, "/regressed")
        + &row(14, 501, "0:00.00", 1, "/new")
        + &row(15, 501, "0:00.00", 1, "/lost socket")
        + &row(16, 501, "0:00.00", 1, "/gained socket");
    let lab = Lab::new(before, after);
    for pid in [10, 11, 12, 14, 15, 16] {
        lab.process(pid, if pid == 12 { 12 } else { 10 });
    }
    lab.write("nettop", json!({"stdout_readings":[
        ",bytes_in,bytes_out,\nApp.10,100,200,\nreused.11,500,600,\nregressed.12,1000,1000,\nexited.13,50,60,\nlost.15,100,200,\n",
        ",bytes_in,bytes_out,\nApp.10,150,260,\nreused.11,700,800,\nregressed.12,500,1100,\nnew.14,100,200,\ngained.16,100,200,\n"
    ]}));
    let a = lab.answer();
    let processes = a["processes"].as_array().unwrap();
    for pid in [11, 14, 15, 16] {
        let p = processes.iter().find(|p| p["pid"] == pid).unwrap();
        assert!(p["network"]["bytes_in_per_second"].is_null(), "{p}");
        assert!(p["network"]["bytes_out_per_second"].is_null(), "{p}");
    }
    let regressed = processes.iter().find(|p| p["pid"] == 12).unwrap();
    assert!(regressed["network"]["bytes_in_per_second"].is_null());
    assert!(
        regressed["network"]["bytes_out_per_second"]
            .as_f64()
            .unwrap()
            > 0.0
    );
    let app = a["apps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["app_pid"] == 10)
        .unwrap();
    assert!(app["network"]["bytes_in_per_second"].is_null());
    assert!(app["network"]["bytes_out_per_second"].is_null());
    assert_eq!(a["rankings"]["apps_by_network_in"], json!([]));
    assert_eq!(a["rankings"]["apps_by_network_out"][0]["app_pid"], 12);
    assert_eq!(
        a["rankings"]["processes_by_network_in"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(a["host"]["network"]["bytes_in_per_second"].is_null());
    assert!(a["host"]["network"]["bytes_out_per_second"].is_null());
    let skipped = a["skipped"].as_array().unwrap();
    assert!(
        skipped
            .iter()
            .any(|s| s["measurement"] == "network.bytes_in_per_second" && s["count"] == 5)
    );
    assert!(
        skipped
            .iter()
            .any(|s| s["measurement"] == "host.network.bytes_out_per_second" && s["count"] == 1)
    );
}

#[test]
fn network_failures_skip_only_network_and_never_accept_a_partial_or_invented_report() {
    for text in [
        "",
        "permission denied",
        ",bytes_in,bytes_out,\none.1,10,20,\nbroken\n",
        ",bytes_in,bytes_out,\none.1,10,20,\none.1,10,20,\n",
        ",bytes_in,bytes_out,\none.1,18446744073709551616,20,\n",
        ",bytes_in,bytes_out,\none.1,-1,20,\n",
        ",bytes_in,bytes_out,\none.1,+1,20,\n",
        ",bytes_in,bytes_out,\none.1,1 KiB,20,\n",
        ",bytes_in,bytes_out,\none.1,10,\n",
        ",bytes_in,bytes_out,\none.4294967296,10,20,\n",
        ",bytes_in,other,\none.1,10,20,\n",
    ] {
        let rows = row(1, 501, "0:00.00", 1, "/one");
        let lab = Lab::new(rows.clone(), rows);
        lab.process(1, 1);
        lab.write(
            "nettop",
            json!({"stdout_readings":[",bytes_in,bytes_out,\none.1,10,20,\n",text]}),
        );
        let a = lab.answer();
        assert!(a["host"]["network"]["window_seconds"].is_null(), "{text}");
        assert!(
            a["processes"][0]["network"]["bytes_in_per_second"].is_null(),
            "{text}"
        );
        assert_eq!(a["rankings"]["processes_by_network_in"], json!([]));
        assert_eq!(a["processes"][0]["cpu_percent"], 0.0);
        let skipped = a["skipped"].as_array().unwrap();
        let network = skipped
            .iter()
            .find(|s| s["measurement"] == "network")
            .unwrap();
        assert_eq!(network["count"], 2);
        assert!(network["reason"].as_str().unwrap().contains("nettop"));
        assert!(
            network["fix"]
                .as_str()
                .unwrap()
                .contains("hostvitals doctor")
        );
    }
    let rows = row(1, 501, "0:00.00", 1, "/one");
    let lab = Lab::new(rows.clone(), rows);
    lab.process(1, 1);
    lab.write(
        "nettop",
        json!({"exit_code":77,"stderr":"permission denied"}),
    );
    let a = lab.answer();
    assert!(
        a["skipped"][0]["reason"]
            .as_str()
            .unwrap()
            .contains("permission denied")
    );
    fs::remove_file(lab.0.join("bin/nettop")).unwrap();
    lab.write("ps", json!({"stdout":row(1, 501, "0:00.00", 1, "/one")}));
    let a = lab.answer();
    assert!(a["skipped"][0]["fix"].as_str().unwrap().contains("PATH="));
    assert!(a["host"]["network"]["bytes_out_per_second"].is_null());
}

#[test]
fn network_uses_elapsed_time_handles_column_order_and_breaks_ties_by_pid() {
    let rows = row(1, 501, "0:00.00", 1, "/one") + &row(2, 501, "0:00.00", 1, "/two");
    let lab = Lab::new(rows.clone(), rows);
    lab.process(1, 1);
    lab.process(2, 2);
    lab.write("nettop", json!({"delay_ms":200,"stdout_readings":[
        ",bytes_out,bytes_in,\ntwo.2,18446744073709551610,100,\none.1,18446744073709551610,100,\n",
        ",bytes_in,bytes_out\none.1,400,18446744073709551615\ntwo.2,400,18446744073709551615\n"
    ]}));
    let a = lab.answer();
    let seconds = a["host"]["network"]["window_seconds"].as_f64().unwrap();
    assert!(seconds >= 1.2);
    assert!(
        (a["host"]["network"]["bytes_in_per_second"]
            .as_f64()
            .unwrap()
            * seconds
            - 600.0)
            .abs()
            < 0.001
    );
    assert!(
        (a["host"]["network"]["bytes_out_per_second"]
            .as_f64()
            .unwrap()
            * seconds
            - 10.0)
            .abs()
            < 0.001
    );
    for key in ["processes_by_network_in", "processes_by_network_out"] {
        assert_eq!(a["rankings"][key][0]["pid"], 1);
        assert_eq!(a["rankings"][key][1]["pid"], 2);
    }
    for key in ["apps_by_network_in", "apps_by_network_out"] {
        assert_eq!(a["rankings"][key][0]["app_pid"], 1);
        assert_eq!(a["rankings"][key][1]["app_pid"], 2);
    }
}

#[test]
fn network_host_total_overflow_skips_only_the_affected_direction() {
    let rows = row(1, 501, "0:00.00", 1, "/one") + &row(2, 501, "0:00.00", 1, "/two");
    let lab = Lab::new(rows.clone(), rows);
    lab.process(1, 1);
    lab.process(2, 2);
    lab.write(
        "nettop",
        json!({"stdout_readings":[
            ",bytes_in,bytes_out,\none.1,0,0,\ntwo.2,0,0,\n",
            ",bytes_in,bytes_out,\none.1,18446744073709551615,10,\ntwo.2,18446744073709551615,20,\n"
        ]}),
    );
    let a = lab.answer();
    let seconds = a["host"]["network"]["window_seconds"].as_f64().unwrap();
    assert!(a["host"]["network"]["bytes_in_per_second"].is_null());
    assert!(
        (a["host"]["network"]["bytes_out_per_second"]
            .as_f64()
            .unwrap()
            * seconds
            - 30.0)
            .abs()
            < 0.001
    );
    assert_eq!(
        a["rankings"]["processes_by_network_in"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        a["rankings"]["apps_by_network_in"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let skipped = a["skipped"].as_array().unwrap();
    assert_eq!(skipped.len(), 2);
    assert_eq!(skipped[1]["measurement"], "gpu_time_ms");
    assert_eq!(
        skipped[0]["measurement"],
        "host.network.bytes_in_per_second"
    );
}

#[test]
fn churn_and_missing_native_reads_remain_explicit_and_never_become_zeroes() {
    let before = row(10, 501, "1-00:00:00.00", 100, "/App Parent")
        + &row(11, 501, "10:00:00.00", 200, "/child")
        + &row(12, 501, "1:00.00", 300, "/regressed")
        + &row(13, 501, "0:00.00", 400, "/exited");
    let after = row(10, 501, "1-00:00:02.00", 100, "/App Parent")
        + &row(11, 501, "0:00.00", 200, "/replacement").replace("Oct 12", "Oct 25")
        + &row(12, 501, "0:00.00", 300, "/regressed")
        + &row(14, 501, "0:00.00", 500, "/new")
        + &row(15, 501, "0:00.00", 100, "/no app");
    let lab = Lab::new(before, after);
    for pid in [10, 11, 12, 14, 15] {
        lab.process(pid, 10);
    }
    fs::remove_file(lab.0.join("now-rusage-12.json")).unwrap();
    lab.write(
        "now-responsibility-15",
        json!({"status":"unavailable","reason":"symbol removed"}),
    );
    let a = lab.answer();
    let processes = a["processes"].as_array().unwrap();
    assert_eq!(processes.len(), 5);
    assert!(processes.iter().all(|p| p["pid"] != 13));
    for pid in [11, 12, 14, 15] {
        let p = processes.iter().find(|p| p["pid"] == pid).unwrap();
        assert!(p["cpu_percent"].is_null(), "{p}");
    }
    assert!(processes.iter().find(|p| p["pid"] == 12).unwrap()["footprint_bytes"].is_null());
    assert!(processes.iter().find(|p| p["pid"] == 15).unwrap()["app_pid"].is_null());
    assert_eq!(
        a["rankings"]["processes_by_cpu"].as_array().unwrap().len(),
        1
    );
    assert_eq!(a["rankings"]["processes_by_cpu"][0]["pid"], 10);
    assert!(
        a["rankings"]["processes_by_cpu"][0]["cpu_percent"]
            .as_f64()
            .unwrap()
            > 100.0
    );
    assert_eq!(a["apps"][0]["process_count"], 4);
    assert!(a["apps"][0]["cpu_percent"].is_null());
    assert!(a["apps"][0]["footprint_bytes"].is_null());
    assert_eq!(a["apps"][0]["resident_bytes"], 1126400);
    assert_eq!(a["rankings"]["apps_by_cpu"], json!([]));
    let skipped = a["skipped"].as_array().unwrap();
    assert!(
        skipped
            .iter()
            .any(|s| s["measurement"] == "cpu_percent" && s["count"] == 4)
    );
    assert!(
        skipped
            .iter()
            .any(|s| s["measurement"] == "app_pid" && s["reason"] == "symbol removed")
    );
}

#[test]
fn root_reads_other_users_footprints_and_ties_are_ordered_by_pid() {
    let rows = row(2, 0, "0:01.00", 20, "/two") + &row(1, 501, "0:01.00", 20, "/one");
    let lab = Lab::new(rows.clone(), rows);
    lab.process(1, 88);
    lab.process(2, 88);
    for i in 0..2 {
        let path = lab.0.join(format!("now-host-{i}.json"));
        let mut value: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        value["data"]["euid"] = json!(0);
        fs::write(path, value.to_string()).unwrap();
    }
    let a = lab.answer();
    assert_eq!(a["skipped"], json!([]));
    assert_eq!(a["rankings"]["processes_by_cpu"][0]["pid"], 1);
    assert_eq!(a["rankings"]["processes_by_memory"][0]["pid"], 1);
    assert_eq!(a["apps"][0]["footprint_bytes"], 2000);
    assert_eq!(a["apps"][0]["app_pid"], 88);
    assert!(a["apps"][0]["name"].is_null());
    assert!(a["apps"][0]["started_at"].is_null());
}

// An unreadable process table skips the Processes, never a partial inventory, and the
// machine-wide readings are still answered (sunfmin/control#1083).
fn processes_skipped(lab: &Lab, seconds: &str) -> String {
    let out = lab.run(&["now", "--seconds", seconds]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let a: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(a["processes"].is_null() && a["apps"].is_null());
    assert!(a["rankings"]["processes_by_cpu"].is_null());
    assert_eq!(a["host"]["memory"]["swap_used_bytes"], 8568459428u64);
    let skipped = skip(&a, "processes");
    assert_eq!(skipped["fix"], "hostvitals doctor && hostvitals now");
    skipped["reason"].as_str().unwrap().to_owned()
}

#[test]
fn malformed_or_failed_process_tables_skip_processes_instead_of_returning_partial_inventory() {
    for text in [
        "",
        "oops\n",
        "1 1 501 me bad-cpu 20 Mon Oct 12 00:00:00 2026 /bad\n",
    ] {
        let lab = Lab::new(text.into(), text.into());
        assert!(processes_skipped(&lab, "1").contains("hostvitals doctor"));
    }
    let rows = row(1, 501, "0:00.00", 1, "/one");
    let lab = Lab::new(rows.clone(), rows);
    lab.write("ps", json!({"exit_code":77,"stderr":"permission denied"}));
    assert!(processes_skipped(&lab, "1").contains("permission denied"));
    fs::remove_file(lab.0.join("bin/ps")).unwrap();
    assert!(processes_skipped(&lab, "1").contains("PATH="));
}

#[test]
fn host_fixture_failure_never_falls_back_and_tick_wrap_includes_nice_time() {
    let rows = row(1, 501, "0:00.00", 1, "/one");
    let lab = Lab::new(rows.clone(), rows);
    lab.process(1, 1);
    for (i, ticks) in [[4294967290u32, 0, 0, 0], [4, 10, 60, 20]]
        .into_iter()
        .enumerate()
    {
        let path = lab.0.join(format!("now-host-{i}.json"));
        let mut value: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        value["data"]["cpu_ticks"] = json!(ticks);
        fs::write(path, value.to_string()).unwrap();
    }
    let a = lab.answer();
    assert_eq!(a["host"]["cpu"]["user_percent"], 30.0);
    assert_eq!(a["host"]["cpu"]["system_percent"], 10.0);
    assert_eq!(a["host"]["cpu"]["idle_percent"], 60.0);
    // Reset the CLI state before a separate invocation.
    lab.write(
        "ps",
        json!({"stdout_readings":[row(1,501,"0:00.00",1,"/one")]}),
    );
    fs::remove_file(lab.0.join("now-host-0.json")).unwrap();
    let out = lab.run(&["now", "--seconds", "1"]);
    assert!(!out.status.success());
    let a: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(a["error"].as_str().unwrap().contains("fixture now-host-0"));
}

#[test]
fn live_now_reads_host_and_every_user_without_root() {
    let out = Command::new(env!("CARGO_BIN_EXE_hostvitals"))
        .args(["now", "--seconds", "1", "--top", "3"])
        .env_remove("HOSTVITALS_PROBE_FIXTURES")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    let a: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(a["source"], "host");
    // On a crowded host the answer's bound can stop any read (ADR-0009), so each reading is
    // either valid or named in `skipped` — never invented, never silently missing.
    let skipped_measurement = |name: &str| {
        a["skipped"].as_array().unwrap().iter().any(|s| {
            let m = s["measurement"].as_str().unwrap();
            m == name
                || m.strip_prefix(name)
                    .is_some_and(|rest| rest.starts_with('.'))
        })
    };
    let disk = &a["host"]["disk"];
    for field in ["read_bytes_per_second", "written_bytes_per_second"] {
        assert!(disk.get(field).is_some());
        match disk[field].as_f64() {
            Some(rate) => assert!(rate.is_finite() && rate >= 0.0),
            None => assert!(skipped_measurement("host.disk"), "{a}"),
        }
    }
    match disk["window_seconds"].as_f64() {
        Some(seconds) => assert!(seconds >= 1.0),
        None => assert!(skipped_measurement("host.disk"), "{a}"),
    }
    match a["volumes"].as_array() {
        Some(volumes) => {
            assert!(volumes.iter().any(|v| v["mount_point"] == "/"));
            for v in volumes {
                assert!(!v["filesystem"].as_str().unwrap().is_empty());
                assert!(v["mount_point"].as_str().unwrap().starts_with('/'));
                if let Some(share) = v["free_share"].as_f64() {
                    assert!((0.0..=1.0).contains(&share));
                }
            }
        }
        None => assert!(skipped_measurement("volumes"), "{a}"),
    }
    assert!(
        a["host"]["battery"]["present"].is_boolean() || skipped_measurement("battery"),
        "{a}"
    );
    assert!(
        a["host"]["thermal"]["cpu_throttled"].is_boolean()
            || skipped_measurement("thermal.cpu_limits"),
        "{a}"
    );
    let thermal_pressure = &a["host"]["thermal"]["pressure"];
    assert!(
        ["nominal", "moderate", "heavy", "trapping", "sleeping"]
            .contains(&thermal_pressure.as_str().unwrap_or_default())
            || (thermal_pressure.is_null() && skipped_measurement("thermal.pressure")),
        "{a}"
    );
    match a["host"]["gpu"].as_array() {
        Some(devices) => {
            assert!(!devices.is_empty());
            for device in devices {
                assert!(!device["name"].as_str().unwrap().is_empty());
                assert!(device["registry_id"].as_u64().unwrap() > 0);
                match device["utilization_percent"].as_u64() {
                    Some(percent) => assert!(percent <= 100),
                    None => assert!(skipped_measurement("gpu.utilization_percent")),
                }
            }
        }
        None => assert!(skipped_measurement("gpu"), "{a}"),
    }
    for key in ["cpu_watts", "gpu_watts", "ane_watts", "gpu_active_share"] {
        let power = &a["host"]["power"];
        if let Some(value) = power[key].as_f64() {
            assert!(value.is_finite() && value >= 0.0);
            if key == "gpu_active_share" {
                assert!(value <= 1.0);
            }
        } else {
            assert!(skipped_measurement("power"), "{a}");
        }
    }
    match a["host"]["network"]["window_seconds"].as_f64() {
        Some(seconds) => assert!(seconds >= 1.0),
        None => assert!(skipped_measurement("network"), "{a}"),
    }
    // CPU and memory come from libproc and Mach, which the bound never stops.
    let cpu = &a["host"]["cpu"];
    let mut total = 0.0;
    for key in ["user_percent", "system_percent", "idle_percent"] {
        let percent = cpu[key].as_f64().unwrap();
        assert!((0.0..=100.0).contains(&percent));
        total += percent;
    }
    assert!((total - 100.0).abs() < 0.001);
    assert!(cpu["logical_cores"].as_u64().unwrap() >= cpu["physical_cores"].as_u64().unwrap());
    assert!(a["host"]["memory"]["total_bytes"].as_u64().unwrap() > 0);
    assert!(
        ["normal", "warn", "critical"].contains(&a["host"]["memory"]["pressure"].as_str().unwrap())
    );
    assert!(a["host"]["memory"].get("pressure_level").is_none());
    assert!(
        a["host"]["memory"]["swap_used_bytes"].as_u64().unwrap()
            <= a["host"]["memory"]["swap_total_bytes"].as_u64().unwrap()
    );
    let Some(processes) = a["processes"].as_array() else {
        assert!(skipped_measurement("processes"), "{a}");
        assert!(a["rankings"]["processes_by_memory"].is_null());
        return;
    };
    assert!(
        processes
            .iter()
            .any(|p| p["uid"] == 0 && p["energy_impact"].as_f64().is_some_and(|s| s >= 0.0))
            || skipped_measurement("energy_impact"),
        "{a}"
    );
    for direction in ["bytes_in_per_second", "bytes_out_per_second"] {
        assert!(
            processes.iter().any(
                |p| p["uid"] == 0 && p["network"][direction].as_f64().is_some_and(|n| n >= 0.0)
            ) || skipped_measurement("network"),
            "root network unreadable: {a}"
        );
        for p in processes {
            if let Some(rate) = p["network"][direction].as_f64() {
                assert!(rate.is_finite() && rate >= 0.0);
            }
        }
    }
    assert!(
        processes
            .iter()
            .any(|p| p["uid"] == 0 && p["resident_bytes"].as_u64().unwrap() > 0)
    );
    assert!(
        processes
            .iter()
            .any(|p| p["name"] == "hostvitals"
                && p["footprint_bytes"].as_u64().is_some_and(|n| n > 0))
    );
    assert!(
        processes
            .iter()
            .all(|p| p["started_at"].as_str().is_some_and(|s| !s.is_empty()))
    );
    assert_eq!(
        a["rankings"]["processes_by_memory"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
}

#[test]
fn snapshot_keeps_processes_with_unusable_accounting_names() {
    let rows = [
        row(11, 501, "0:00.00", 1, "wmexternal"),
        row(12, 501, "0:00.00", 1, ""),
        row(13, 501, "0:00.00", 1, "/"),
        row(14, 501, "0:00.00", 1, "App with spaces"),
    ]
    .concat();
    let lab = Lab::new(rows.clone(), rows);
    for pid in 11..=14 {
        lab.process(pid, pid);
    }
    let answer = lab.answer();
    let processes = answer["processes"].as_array().unwrap();
    for (pid, name) in [
        (11, "wmexternal"),
        (12, "unknown"),
        (13, "unknown"),
        (14, "App with spaces"),
    ] {
        assert_eq!(
            processes.iter().find(|p| p["pid"] == pid).unwrap()["name"],
            name
        );
    }
    let state: Value = serde_json::from_slice(&fs::read(lab.0.join("ps.json")).unwrap()).unwrap();
    assert!(
        state["calls"]
            .as_array()
            .unwrap()
            .iter()
            .all(|call| call[2] == "pid=,ppid=,uid=,user=,time=,rss=,lstart=,ucomm=")
    );
}

fn skip<'a>(a: &'a Value, measurement: &str) -> &'a Value {
    a["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["measurement"] == measurement)
        .unwrap_or_else(|| panic!("no {measurement} in {a}"))
}

fn set_pressure_level(lab: &Lab, reading: Value) {
    for i in 0..2 {
        let path = lab.0.join(format!("now-host-{i}.json"));
        let mut h: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        h["data"]["memory"]["pressure_level"] = reading.clone();
        fs::write(path, h.to_string()).unwrap();
    }
}

#[test]
fn unreadable_or_unknown_memory_pressure_is_missing_with_its_reason_and_judges_nothing() {
    for (reading, reason) in [
        (
            json!({"status":"unavailable","reason":"kern.memorystatus_vm_pressure_level: Operation not permitted"}),
            "Operation not permitted",
        ),
        (
            json!({"status":"available","data":3}),
            "unknown kern.memorystatus_vm_pressure_level 3",
        ),
    ] {
        let rows = row(10, 501, "0:00.00", 1, "/App");
        let lab = Lab::new(rows.clone(), rows);
        lab.process(10, 10);
        set_pressure_level(&lab, reading);
        let a = lab.answer();
        assert!(a["host"]["memory"]["pressure"].is_null(), "{a}");
        assert_eq!(a["host"]["memory"]["total_bytes"], 51539607552u64);
        assert_eq!(a["host"]["memory"]["swap_used_bytes"], 8568459428u64);
        assert!(a["host"]["cpu"]["user_percent"].is_number());
        let skipped = skip(&a, "host.memory.pressure");
        assert_eq!(skipped["count"], 1);
        assert!(
            skipped["reason"].as_str().unwrap().contains(reason),
            "{skipped}"
        );
        assert_eq!(skipped["fix"], "hostvitals doctor && hostvitals now");
        let rules: Vec<_> = a["findings"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["rule"].as_str().unwrap())
            .collect();
        assert!(!rules.contains(&"memory_pressure"), "{rules:?}");
        assert!(rules.contains(&"swap_used"), "{rules:?}");
    }
}

#[test]
fn every_kernel_pressure_level_is_named_in_the_answer() {
    for (level, name) in [(1, "normal"), (2, "warn"), (4, "critical")] {
        let rows = row(10, 501, "0:00.00", 1, "/App");
        let lab = Lab::new(rows.clone(), rows);
        lab.process(10, 10);
        set_pressure_level(&lab, json!({"status":"available","data":level}));
        let a = lab.answer();
        assert_eq!(a["host"]["memory"]["pressure"], name);
        assert!(a["host"]["memory"].get("pressure_level").is_none());
    }
}

#[test]
fn thermal_pressure_reads_notifyutil_without_root_and_survives_its_failure() {
    let rows = row(10, 501, "0:00.00", 1, "/App");
    let lab = Lab::new(rows.clone(), rows.clone());
    lab.process(10, 10);
    lab.write(
        "notifyutil",
        json!({"stdout":"com.apple.system.thermalpressurelevel 2\n"}),
    );
    let a = lab.answer();
    assert_eq!(a["host"]["thermal"]["pressure"], "heavy");
    let state: Value =
        serde_json::from_slice(&fs::read(lab.0.join("notifyutil.json")).unwrap()).unwrap();
    assert_eq!(
        state["calls"],
        json!([["-g", "com.apple.system.thermalpressurelevel"]])
    );
    for failure in [
        json!({"exit_code":1,"stderr":"notify failure"}),
        json!({"stdout":"com.apple.system.thermalpressurelevel 9\n"}),
    ] {
        lab.write(
            "ps",
            json!({"stdout_readings":[rows.clone(), rows.clone()]}),
        );
        lab.write(
            "pmset",
            json!({"stdout_readings":["Now drawing from 'AC Power'\n","CPU_Speed_Limit = 75\n"]}),
        );
        lab.write("notifyutil", failure);
        let a = lab.answer();
        assert_eq!(
            a["host"]["thermal"],
            json!({"pressure":null,"cpu_speed_limit_percent":75,"cpu_scheduler_limit_percent":null,"available_cpus":null,"cpu_throttled":true})
        );
        let skipped = skip(&a, "thermal.pressure");
        assert!(
            skipped["reason"]
                .as_str()
                .unwrap()
                .starts_with("notifyutil")
        );
        assert!(skipped["fix"].as_str().unwrap().contains("PATH="));
    }
    fs::remove_file(lab.0.join("bin/notifyutil")).unwrap();
    lab.write(
        "ps",
        json!({"stdout_readings":[rows.clone(), rows.clone()]}),
    );
    let a = lab.answer();
    assert!(a["host"]["thermal"]["pressure"].is_null());
    assert!(
        skip(&a, "thermal.pressure")["reason"]
            .as_str()
            .unwrap()
            .contains("not found")
    );
}

#[test]
fn gpu_utilization_reads_the_recorded_accelerator_registry_without_root() {
    let rows = row(10, 501, "0:00.00", 1, "/App");
    let lab = Lab::new(rows.clone(), rows);
    lab.process(10, 10);
    let a = lab.answer();
    assert_eq!(
        a["host"]["gpu"],
        json!([{"name":"AGXAcceleratorG16X","registry_id":4294968669u64,"utilization_percent":1}])
    );
    let state: Value =
        serde_json::from_slice(&fs::read(lab.0.join("ioreg-IOAccelerator.json")).unwrap()).unwrap();
    assert_eq!(
        state["calls"],
        json!([["-a", "-r", "-c", "IOAccelerator", "-d", "1"]])
    );
    // The block-storage reads keep their own state and readings.
    let disk: Value = serde_json::from_slice(&fs::read(lab.0.join("ioreg.json")).unwrap()).unwrap();
    assert_eq!(disk["calls"].as_array().unwrap().len(), 2);
}

fn accelerator(id: u64, class: &str, utilization: Option<&str>) -> String {
    format!(
        "<dict><key>IOObjectClass</key><string>{class}</string><key>IORegistryEntryID</key><integer>{id}</integer><key>PerformanceStatistics</key><dict>{}<key>Renderer Utilization %</key><integer>7</integer></dict></dict>",
        utilization
            .map(|u| format!("<key>Device Utilization %</key><integer>{u}</integer>"))
            .unwrap_or_default()
    )
}

#[test]
fn every_accelerator_is_reported_and_an_unreadable_utilization_is_missing_not_zero() {
    let rows = row(10, 501, "0:00.00", 1, "/App");
    let lab = Lab::new(rows.clone(), rows.clone());
    lab.process(10, 10);
    let report = format!(
        "<?xml version=\"1.0\"?><plist version=\"1.0\"><array>{}{}{}{}</array></plist>",
        accelerator(7, "IntelAccelerator", Some("0")),
        accelerator(
            8,
            "AMDRadeonX6000_AMDNavi10GraphicsAccelerator",
            Some("100")
        ),
        accelerator(9, "NoStatistics", None),
        accelerator(10, "OutOfRange", Some("101")),
    );
    lab.write("ioreg-IOAccelerator", json!({"stdout":report}));
    let a = lab.answer();
    assert_eq!(
        a["host"]["gpu"],
        json!([
            {"name":"IntelAccelerator","registry_id":7,"utilization_percent":0},
            {"name":"AMDRadeonX6000_AMDNavi10GraphicsAccelerator","registry_id":8,"utilization_percent":100},
            {"name":"NoStatistics","registry_id":9,"utilization_percent":null},
            {"name":"OutOfRange","registry_id":10,"utilization_percent":null}
        ])
    );
    let skipped = skip(&a, "gpu.utilization_percent");
    assert_eq!(skipped["count"], 2);
    assert!(
        skipped["reason"]
            .as_str()
            .unwrap()
            .contains("Device Utilization %")
    );
    assert_eq!(a["host"]["memory"]["pressure"], "warn");
}

#[test]
fn failed_empty_or_malformed_accelerator_reports_skip_only_the_gpu() {
    let duplicate = format!(
        "<?xml version=\"1.0\"?><plist version=\"1.0\"><array>{}{}</array></plist>",
        accelerator(7, "A", Some("1")),
        accelerator(7, "B", Some("2")),
    );
    for (state, reason) in [
        (json!({"stdout":""}), "no IOAccelerator"),
        (
            json!({"exit_code":1,"stderr":"ioreg denied"}),
            "ioreg denied",
        ),
        (json!({"stdout":"<plist><array>"}), "ioreg"),
        (json!({"stdout":duplicate}), "duplicate registry identity"),
        (
            json!({"stdout":"<?xml version=\"1.0\"?><plist version=\"1.0\"><array><dict><key>IOObjectClass</key><string>A</string></dict></array></plist>"}),
            "registry identity",
        ),
    ] {
        let rows = row(10, 501, "0:00.00", 1, "/App");
        let lab = Lab::new(rows.clone(), rows);
        lab.process(10, 10);
        lab.write("ioreg-IOAccelerator", state);
        let a = lab.answer();
        assert!(a["host"]["gpu"].is_null(), "{a}");
        let skipped = skip(&a, "gpu");
        assert!(
            skipped["reason"].as_str().unwrap().contains(reason),
            "{skipped}"
        );
        assert!(skipped["fix"].as_str().unwrap().contains("PATH="));
        assert!(a["host"]["disk"]["read_bytes_per_second"].is_number());
        assert_eq!(a["host"]["thermal"]["pressure"], "nominal");
    }
}

#[test]
fn a_crowded_process_table_still_answers_machine_wide_readings_within_the_bound() {
    // sunfmin/control#1083: about 3,000 booting Simulator Processes made ps take past 8 s.
    let rows: String = (1..=5000)
        .map(|pid| row(pid, 501, "0:00.00", 1, "/launchd_sim"))
        .collect();
    let lab = Lab::new(rows.clone(), rows.clone());
    lab.real_bound();
    lab.write(
        "ps",
        json!({"delay_ms":12000,"stdout_readings":[rows.clone(), rows]}),
    );
    let start = std::time::Instant::now();
    let out = lab.run(&["now", "--seconds", "1", "--top", "2"]);
    let elapsed = start.elapsed();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    // The whole now answers within --seconds plus its collection allowance.
    assert!(
        elapsed < std::time::Duration::from_secs(1 + 5 + 1),
        "now took {elapsed:?}"
    );
    let a: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(a["host"]["cpu"]["idle_percent"], 60.0);
    assert_eq!(a["host"]["memory"]["pressure"], "warn");
    assert_eq!(a["host"]["memory"]["swap_used_bytes"], 8568459428u64);
    assert_eq!(a["volumes"][0]["mount_point"], "/");
    assert_eq!(a["host"]["thermal"]["pressure"], "nominal");
    assert!(a["host"]["disk"]["window_seconds"].is_f64());
    assert!(
        a["findings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["rule"] == "swap_used")
    );
    // The per-process part is missing, never an empty inventory.
    for section in ["processes", "apps", "window_seconds"] {
        assert!(a[section].is_null(), "{section}: {}", a[section]);
    }
    // Rankings keep their shape, each one unknown.
    let rankings = a["rankings"].as_object().unwrap();
    assert_eq!(rankings.len(), 12);
    assert!(rankings.values().all(Value::is_null), "{rankings:?}");
    let skipped = skip(&a, "processes");
    let reason = skipped["reason"].as_str().unwrap();
    assert!(reason.contains("ps"), "{reason}");
    assert!(reason.contains("seconds"), "{reason}");
    let fix = skipped["fix"].as_str().unwrap();
    assert!(fix.contains("hostvitals doctor"), "{fix}");
    assert!(!fix.contains("sudo"), "{fix}");
}

#[test]
fn a_fixture_directory_widens_the_bound_so_slow_stand_ins_are_still_read() {
    // A loaded test host starts stand-ins slowly; logic tests must not depend on its speed.
    let rows = row(1, 501, "0:00.00", 1, "/one");
    let lab = Lab::new(rows.clone(), rows.clone());
    lab.process(1, 1);
    lab.write(
        "ps",
        json!({"delay_ms":7000,"stdout_readings":[rows.clone(), rows]}),
    );
    let a = lab.answer();
    assert_eq!(a["processes"][0]["pid"], 1, "{}", a["skipped"]);
    assert!(
        a["skipped"]
            .as_array()
            .unwrap()
            .iter()
            .all(|s| s["measurement"] != "processes")
    );
}

#[test]
fn a_read_stopped_at_the_bound_names_the_allowance_it_was_given() {
    let rows = row(1, 501, "0:00.00", 1, "/one");
    let lab = Lab::new(rows.clone(), rows.clone());
    lab.write(
        "now-collection-seconds",
        json!({"status":"available","data":2}),
    );
    lab.write(
        "ps",
        json!({"delay_ms":5000,"stdout_readings":[rows.clone(), rows]}),
    );
    let a = lab.answer();
    let reason = skip(&a, "processes")["reason"].as_str().unwrap().to_owned();
    assert!(reason.contains("--seconds plus 2 seconds"), "{reason}");
}

#[test]
fn slow_window_snapshots_never_push_the_answer_past_its_bound() {
    // sunfmin/control#1083, on the Hub at load 220-550: nettop's first snapshot took 5 s and
    // the whole Window was slept after it, so `now --seconds 3` answered in 9-10 s.
    let rows = row(1, 501, "0:00.00", 1, "/one");
    let lab = Lab::new(rows.clone(), rows);
    lab.process(1, 1);
    lab.real_bound();
    lab.write(
        "nettop",
        json!({"delay_ms":5000,"stdout":",bytes_in,bytes_out,\n"}),
    );
    lab.write(
        "ioreg",
        json!({"delay_ms":1000,"stdout":registry(&[(1, Some(100), Some(200))])}),
    );
    let start = std::time::Instant::now();
    let out = lab.run(&["now", "--seconds", "3", "--top", "2"]);
    let elapsed = start.elapsed();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(
        elapsed < std::time::Duration::from_secs(3 + 5),
        "now took {elapsed:?}"
    );
    let a: Value = serde_json::from_slice(&out.stdout).unwrap();
    // The disk Window ran beside nettop's, so it still closed in time.
    assert!(
        a["host"]["disk"]["window_seconds"]
            .as_f64()
            .is_some_and(|s| s >= 3.0),
        "{a}"
    );
    // The network Window could not close before the bound: skipped, never shortened.
    assert!(a["host"]["network"]["window_seconds"].is_null(), "{a}");
    let reason = skip(&a, "network")["reason"].as_str().unwrap().to_owned();
    assert!(reason.contains("bound"), "{reason}");
    assert_eq!(a["processes"][0]["pid"], 1, "{}", a["skipped"]);
}
