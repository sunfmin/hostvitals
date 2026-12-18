use hostvitals_policy::findings::{Finding, Host, Pressure, Process, judge};

fn host() -> Host {
    Host {
        pressure: Some(Pressure::Normal),
        memory_bytes: 1_000,
        swap_used_bytes: 0,
        swap_total_bytes: 1_000,
    }
}

#[test]
fn host_findings_require_warn_or_higher_pressure_or_swap_above_eighty_percent() {
    let h = host();
    for (pressure, expected) in [
        (None, false),
        (Some(Pressure::Normal), false),
        (Some(Pressure::Warn), true),
        (Some(Pressure::Critical), true),
    ] {
        let findings = judge(&Host { pressure, ..h }, &[], 1_000_000_000);
        if expected {
            assert!(
                matches!(findings.as_slice(), [Finding::MemoryPressure { pressure: actual }] if Some(*actual) == pressure),
                "pressure={pressure:?}"
            );
        } else {
            assert!(findings.is_empty(), "pressure={pressure:?}");
        }
    }
    for (used, expected) in [(799, false), (800, false), (801, true)] {
        let host = Host {
            swap_used_bytes: used,
            ..h
        };
        let findings = judge(&host, &[], 1_000_000_000);
        assert_eq!(findings.len(), usize::from(expected), "swap used={used}");
    }
}

#[test]
fn process_findings_require_resident_above_ten_percent_or_at_least_one_core() {
    let h = host();
    for (resident_bytes, cpu_hundredths, nanoseconds, expected) in [
        (99, None, 1_000_000_000, false),
        (100, None, 1_000_000_000, false),
        (101, None, 1_000_000_000, true),
        (1, Some(99), 1_000_000_000, false),
        (1, Some(100), 1_000_000_000, true),
        (1, Some(101), 1_000_000_000, true),
        (1, Some(100), 1_000_000_001, false),
        (1, Some(300), 3_000_000_000, true),
        (1, Some(299), 3_000_000_000, false),
        (1, None, 1_000_000_000, false),
        (1, Some(100), 0, false),
    ] {
        let process = Process {
            pid: 42,
            resident_bytes,
            cpu_hundredths,
        };
        let findings = judge(&h, &[process], nanoseconds);
        assert_eq!(
            findings.len(),
            usize::from(expected),
            "resident={resident_bytes}, cpu={cpu_hundredths:?}, window={nanoseconds}"
        );
    }
}

#[test]
fn zero_denominators_and_extreme_counters_never_overflow_or_invent_ratios() {
    let mut h = Host {
        pressure: Some(Pressure::Normal),
        memory_bytes: 0,
        swap_used_bytes: u64::MAX,
        swap_total_bytes: 0,
    };
    let processes = [Process {
        pid: 42,
        resident_bytes: u64::MAX,
        cpu_hundredths: Some(u64::MAX),
    }];
    assert!(judge(&h, &processes, 0).is_empty());
    assert!(judge(&h, &processes, u128::MAX).is_empty());
    h.memory_bytes = u64::MAX;
    h.swap_total_bytes = u64::MAX;
    let findings = judge(&h, &processes, u128::MAX);
    assert!(matches!(
        findings.as_slice(),
        [
            Finding::SwapUsed {
                used_bytes: u64::MAX,
                total_bytes: u64::MAX
            },
            Finding::ProcessResident {
                pid: 42,
                resident_bytes: u64::MAX,
                total_bytes: u64::MAX
            }
        ]
    ));
    h.swap_used_bytes = 0;
    h.memory_bytes = 0;
    assert!(matches!(
        judge(&h, &processes, 1).as_slice(),
        [Finding::ProcessCpu {
            pid: 42,
            cpu_hundredths: u64::MAX,
            window_nanoseconds: 1
        }]
    ));
}

#[test]
fn kernel_pressure_levels_map_only_darwins_three_values() {
    // sys/kern_memorystatus.h: kVMPressureNormal 1, kVMPressureWarning 2, kVMPressureCritical 4.
    assert_eq!(Pressure::from_kernel_level(1), Some(Pressure::Normal));
    assert_eq!(Pressure::from_kernel_level(2), Some(Pressure::Warn));
    assert_eq!(Pressure::from_kernel_level(4), Some(Pressure::Critical));
    for unknown in [i32::MIN, -1, 0, 3, 5, 8, i32::MAX] {
        assert_eq!(Pressure::from_kernel_level(unknown), None, "{unknown}");
    }
}
