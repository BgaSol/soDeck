use super::{common::*, *};
mod procfs;
pub(super) use procfs::mounts;
pub fn command(group: &str, paths: &[String]) -> String {
    match group{
 "identity"=>"s system uname -srm; s architecture uname -m; s hostname cat /proc/sys/kernel/hostname; s os cat /etc/os-release; s cpuinfo cat /proc/cpuinfo; s model cat /sys/firmware/devicetree/base/model".into(),
 "dynamic"=>"s cpu cat /proc/stat; s memory cat /proc/meminfo; s network cat /proc/net/dev; s disk cat /proc/diskstats; s uptime cat /proc/uptime; s boot cat /proc/sys/kernel/random/boot_id".into(),
 "topology"=>"s load cat /proc/loadavg; s mounts cat /proc/self/mountinfo; s interfaces sh -c 'for p in /sys/class/net/*; do [ -d \"$p\" ] || continue; printf \"%s|\" \"${p##*/}\"; for f in ifindex address operstate; do tr -d \"\\n\" < \"$p/$f\"; printf \"|\"; done; printf \"\\n\"; done'; s addresses ip -o addr show".into(),
 "uptime"=>"s uptime cat /proc/uptime; s boot cat /proc/sys/kernel/random/boot_id".into(),
 "capacity"=>paths.iter().take(16).enumerate().map(|(i,p)|format!("s fs{i} df -Pk {}",quote(p))).collect::<Vec<_>>().join("; "),_=>unreachable!()}
}
pub fn meminfo(language: Language, text: &str) -> std::collections::HashMap<String, u64> {
    text.lines()
        .filter_map(|s| {
            let (k, v) = s.split_once(':')?;
            Some((
                k.into(),
                number(language, v.split_whitespace().next()?)
                    .ok()?
                    .checked_mul(1024)?,
            ))
        })
        .collect()
}
fn interfaces(language: Language, s: &Sections) -> Result<Vec<Device>, String> {
    let text = required(language, s, "interfaces")?;
    let addresses = required(language, s, "addresses").unwrap_or("");
    let mut rows = Vec::new();
    for line in text.lines() {
        let f: Vec<_> = line.split('|').collect();
        if f.len() < 4 {
            return Err(t(
                language,
                "collector.interfaceInvalid",
                json!({}),
                "接口记录无效",
            ));
        }
        let ips = addresses
            .lines()
            .filter(|l| {
                l.split_whitespace()
                    .nth(1)
                    .is_some_and(|s| s.trim_end_matches(':') == f[0])
            })
            .filter_map(|l| l.split_whitespace().nth(3))
            .map(|s| limited(s, 128))
            .take(64)
            .collect();
        rows.push(Device {
            id: format!("{}:{}:{}", f[0], f[1], f[2]),
            name: limited(f[0], 128),
            state: Some(f[3].into()),
            addresses: ips,
            counter_instance: false,
        });
        if rows.len() > 256 {
            return Err(t(
                language,
                "collector.interfaceBudget",
                json!({}),
                "接口超过预算",
            ));
        }
    }
    Ok(rows)
}
pub fn decode(group: &str, s: &Sections, ctx: &DecodeContext) -> Sample {
    let language = ctx.language;
    match group {
        "identity" => {
            let mut v = identity(language, s, false);
            if let Ok(v) = &mut v {
                let cpu = required(language, s, "cpuinfo").unwrap_or("");
                v.system = required(language, s, "os")
                    .ok()
                    .and_then(|s| s.lines().find_map(|s| s.strip_prefix("PRETTY_NAME=")))
                    .map(|s| s.trim_matches(['\"', '\'']).to_string())
                    .unwrap_or_else(|| v.system.clone());
                v.cpu_model = cpu
                    .lines()
                    .filter_map(|s| s.split_once(':'))
                    .find(|(k, _)| ["model name", "Hardware", "Processor"].contains(&k.trim()))
                    .map(|(_, s)| limited(s.trim(), 256))
                    .unwrap_or_else(|| v.cpu_model.trim_matches('\0').into());
                let n = cpu
                    .lines()
                    .filter(|s| {
                        s.split_once(':')
                            .is_some_and(|(k, _)| k.trim() == "processor")
                    })
                    .count();
                v.cores = (n > 0).then_some(n as u64);
            }
            Sample::Identity(v.into())
        }
        "dynamic" => {
            let cpu = required(language, s, "cpu").and_then(|s| {
                let l = s.lines().find(|s| s.starts_with("cpu ")).ok_or(t(
                    language,
                    "collector.cpuMissing",
                    json!({}),
                    "缺少 CPU 总计",
                ))?;
                let n = l
                    .split_whitespace()
                    .skip(1)
                    .take(8)
                    .map(|value| number(language, value))
                    .collect::<Result<Vec<_>, _>>()?;
                if n.len() < 4 {
                    return Err(t(
                        language,
                        "collector.cpuIncomplete",
                        json!({}),
                        "CPU 计数缺项",
                    ));
                }
                let total = n.iter().try_fold(0u64, |a, b| a.checked_add(*b)).ok_or(t(
                    language,
                    "collector.cpuOverflow",
                    json!({}),
                    "CPU 计数溢出",
                ))?;
                let idle = n[3].checked_add(n.get(4).copied().unwrap_or(0)).ok_or(t(
                    language,
                    "collector.cpuIdleOverflow",
                    json!({}),
                    "CPU idle 溢出",
                ))?;
                Ok(Cpu::Counter(total, idle))
            });
            let m = required(language, s, "memory").map(|value| meminfo(language, value));
            let memory = m.as_ref().map_err(Clone::clone).and_then(|m| {
                let total = *m.get("MemTotal").ok_or(t(
                    language,
                    "collector.memoryTotalMissing",
                    json!({}),
                    "缺少内存总量",
                ))?;
                let available = m
                    .get("MemAvailable")
                    .copied()
                    .or_else(|| {
                        Some(
                            m.get("MemFree")?
                                .saturating_add(*m.get("Buffers")?)
                                .saturating_add(*m.get("Cached")?)
                                .saturating_add(m.get("SReclaimable").copied().unwrap_or(0))
                                .saturating_sub(m.get("Shmem").copied().unwrap_or(0)),
                        )
                    })
                    .ok_or(t(
                        language,
                        "collector.memoryAvailableMissing",
                        json!({}),
                        "缺少可用内存",
                    ))?;
                memory(
                    language,
                    total,
                    available,
                    !m.contains_key("MemAvailable"),
                    "procfs",
                    String::new(),
                )
            });
            let network = required(language, s, "network")
                .and_then(|text| procfs::network(language, text, ctx.interfaces));
            let disks =
                required(language, s, "disk").and_then(|value| procfs::disks(language, value));
            let up = required(language, s, "uptime")
                .ok()
                .and_then(|s| s.split_whitespace().next())
                .and_then(|s| finite(language, s).ok());
            let swap = m
                .ok()
                .map(|m| (m.get("SwapTotal").copied(), m.get("SwapFree").copied()));
            Sample::Dynamic(Dynamic {
                cpu: cpu.into(),
                memory: memory.into(),
                network: network.into(),
                disks: disks.into(),
                boot: required(language, s, "boot").unwrap_or("").trim().into(),
                remote_seconds: up,
                uptime: up.map(|seconds| Uptime {
                    seconds,
                    estimated: false,
                }),
                estimated: false,
                swap,
            })
        }
        "topology" => Sample::Topology(Topology {
            interfaces: interfaces(language, s).into(),
            mounts: required(language, s, "mounts")
                .map(|value| mounts(language, value))
                .into(),
            load: required(language, s, "load")
                .and_then(|s| {
                    s.split_whitespace()
                        .take(3)
                        .map(|value| finite(language, value))
                        .collect::<Result<Vec<_>, _>>()
                })
                .and_then(|v| {
                    v.try_into()
                        .map(Load::Values)
                        .map_err(|_| t(language, "collector.loadIncomplete", json!({}), "负载缺项"))
                })
                .into(),
        }),
        "capacity" => {
            let mut rows = Vec::new();
            let mut failures = Vec::new();
            for (i, path) in ctx.paths.iter().take(16).enumerate() {
                match required(language, s, &format!("fs{i}"))
                    .and_then(|value| capacities(language, value))
                {
                    Ok(v) => {
                        if v.len() == 1 && v[0].path == *path {
                            rows.extend(v);
                        } else {
                            failures.push((
                                path.clone(),
                                t(
                                    language,
                                    "collector.capacityTargetMismatch",
                                    json!({}),
                                    "容量路径与目标不一致",
                                ),
                            ));
                        }
                    }
                    Err(e) => failures.push((path.clone(), e)),
                }
            }
            Sample::Capacity(Read::Value(CapacitySample { rows, failures }))
        }
        "uptime" => Sample::Uptime(
            required(language, s, "uptime")
                .and_then(|s| finite(language, s.split_whitespace().next().unwrap_or("")))
                .map(|seconds| Uptime {
                    seconds,
                    estimated: false,
                })
                .into(),
        ),
        _ => unreachable!(),
    }
}
