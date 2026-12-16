//! Converts independent energy observations to the public answer without hiding other sources.
use crate::direct::{Reading, ioreport};
use crate::tools::{notifyutil, pmset};
use hostvitals_policy::findings;
use serde_json::{Value, json};

pub(crate) fn power(reading: Reading<ioreport::Power>, skipped: &mut Vec<Value>) -> Value {
    let empty = json!({"window_seconds":null,"cpu_watts":null,"gpu_watts":null,"ane_watts":null,"gpu_active_share":null});
    match reading {
        Reading::Unavailable { reason } => {
            skipped.push(json!({"measurement":"power","count":1,"reason":reason,"fix":"brew upgrade sunfmin/tap/hostvitals && hostvitals doctor && hostvitals now"}));
            empty
        }
        Reading::Available { data } => {
            if !data.window_seconds.is_finite() || data.window_seconds <= 0.0 {
                return power(
                    Reading::Unavailable {
                        reason: "IOReport returned an invalid window".into(),
                    },
                    skipped,
                );
            }
            let mut answer = empty;
            answer["window_seconds"] = json!(data.window_seconds);
            let cpu_counters: Vec<_> = data
                .energy
                .iter()
                .filter(|c| c.name.ends_with("CPU Energy"))
                .collect();
            let cpu_stalled = !cpu_counters.is_empty()
                && cpu_counters
                    .iter()
                    .all(|c| c.counter_before.is_some() && c.value == 0);
            for key in ["cpu_watts", "gpu_watts", "ane_watts"] {
                let channels: Vec<_> = data
                    .energy
                    .iter()
                    .filter(|c| match key {
                        "cpu_watts" => c.name.ends_with("CPU Energy"),
                        "gpu_watts" => c.name == "GPU Energy",
                        _ => c.name.starts_with("ANE"),
                    })
                    .collect();
                let mut total = if channels.is_empty() {
                    None
                } else {
                    channels.iter().try_fold(0.0, |sum, c| {
                        hostvitals_policy::energy::counter_watts(
                            c.value,
                            c.counter_before,
                            c.counter_after,
                            &c.unit,
                            data.window_seconds,
                        )
                        .and_then(|v| hostvitals_policy::add_rates(Some(sum), Some(v)))
                    })
                };
                if cpu_stalled && (key == "cpu_watts" || (key == "ane_watts" && total == Some(0.0)))
                {
                    total = None;
                }
                answer[key] = json!(total);
                if total.is_none() {
                    power_skip(skipped, key);
                }
            }
            let active = hostvitals_policy::energy::gpu_active_share(&data.gpu_states);
            answer["gpu_active_share"] = json!(active);
            if active.is_none() {
                power_skip(skipped, "gpu_active_share");
            }
            answer
        }
    }
}
fn power_skip(skipped: &mut Vec<Value>, key: &str) {
    skipped.push(json!({"measurement":format!("power.{key}"),"count":1,"reason":"IOReport channel absent or invalid: unknown unit, regressed/inconsistent counters, no accumulated energy, CPU energy not advancing (zero ANE energy is also unverified while CPU counters stall), or invalid GPU residency","fix":"brew upgrade sunfmin/tap/hostvitals && hostvitals doctor && hostvitals now"}));
}

pub(crate) fn battery(skipped: &mut Vec<Value>) -> Value {
    match pmset::battery() {
        Ok(b) => {
            json!({"present":b.present,"charge_percent":b.charge_percent,"charging":b.charging,"state":b.state,"power_source":b.power_source,"time_remaining_minutes":b.time_remaining_minutes})
        }
        Err(reason) => {
            skip(skipped, "battery", reason);
            Value::Null
        }
    }
}
/// Thermal pressure and pmset's CPU limits are independent sources; either can be missing alone.
pub(crate) fn thermal(skipped: &mut Vec<Value>, judgements: &mut Vec<Value>) -> Value {
    let pressure = match notifyutil::thermal_pressure() {
        Ok(pressure) => Some(pressure.name()),
        Err(reason) => {
            skip(skipped, "thermal.pressure", reason);
            None
        }
    };
    let mut answer = json!({"pressure":pressure,"cpu_speed_limit_percent":null,"cpu_scheduler_limit_percent":null,"available_cpus":null,"cpu_throttled":null});
    match pmset::thermal() {
        Ok(t) => {
            let throttled = t
                .cpu_speed_limit_percent
                .is_some_and(findings::cpu_throttled);
            if throttled {
                judgements.push(json!({"rule":"cpu_throttled","subject":{"kind":"host"},
                    "measured":{"cpu_speed_limit_percent":t.cpu_speed_limit_percent},
                    "threshold":{"comparison":"<","cpu_speed_limit_percent":findings::CPU_SPEED_LIMIT_PERCENT},
                    "next_command":"hostvitals now --top 20"}));
            }
            answer["cpu_speed_limit_percent"] = json!(t.cpu_speed_limit_percent);
            answer["cpu_scheduler_limit_percent"] = json!(t.cpu_scheduler_limit_percent);
            answer["available_cpus"] = json!(t.available_cpus);
            answer["cpu_throttled"] = json!(throttled);
        }
        Err(reason) => skip(skipped, "thermal.cpu_limits", reason),
    }
    answer
}
fn skip(skipped: &mut Vec<Value>, measurement: &str, reason: String) {
    skipped.push(json!({"measurement":measurement,"count":1,"reason":reason,"fix":"PATH=/usr/bin:/bin:/usr/sbin:/sbin:$PATH hostvitals doctor && hostvitals now"}));
}

#[cfg(test)]
mod tests {
    use super::power;
    use crate::direct::{Reading, ioreport::Power};
    use serde_json::json;

    #[test]
    fn an_invalid_ioreport_window_is_skipped_power_not_a_rate() {
        for window_seconds in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let mut skipped = Vec::new();
            let answer = power(
                Reading::Available {
                    data: Power {
                        window_seconds,
                        energy: Vec::new(),
                        gpu_states: Vec::new(),
                    },
                },
                &mut skipped,
            );
            assert_eq!(
                answer,
                json!({"window_seconds":null,"cpu_watts":null,"gpu_watts":null,"ane_watts":null,"gpu_active_share":null}),
                "{window_seconds}"
            );
            assert_eq!(skipped.len(), 1, "{window_seconds}");
            assert_eq!(skipped[0]["measurement"], "power");
            assert_eq!(skipped[0]["reason"], "IOReport returned an invalid window");
        }
    }
}
