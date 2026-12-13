//! Nodes and CPUs from Linux sysfs. On other systems, or when sysfs is missing, one node holding every CPU.

/// Parse a kernel CPU list such as `0-3,8,10-11`.
pub fn parse_cpulist(s: &str) -> Result<Vec<usize>, String> {
    let mut out = vec![];
    for part in s.trim().split(',').filter(|p| !p.is_empty()) {
        match part.split_once('-') {
            Some((a, b)) => {
                let (a, b): (usize, usize) = (a.trim().parse().map_err(|_| format!("bad number in {part:?}"))?, b.trim().parse().map_err(|_| format!("bad number in {part:?}"))?);
                if b < a {
                    return Err(format!("descending range {part:?}"));
                }
                out.extend(a..=b);
            }
            None => out.push(part.trim().parse().map_err(|_| format!("bad number in {part:?}"))?),
        }
    }
    Ok(out)
}

#[derive(Debug, PartialEq, Eq)]
pub struct Topology {
    /// CPUs of each node, by node number.
    pub nodes: Vec<Vec<usize>>,
    pub from_sysfs: bool,
}

/// Build a topology from `(node number, cpulist text)` pairs.
pub fn from_lists(lists: &[(usize, String)]) -> Result<Topology, String> {
    let mut nodes: Vec<(usize, Vec<usize>)> = vec![];
    for (n, t) in lists {
        nodes.push((*n, parse_cpulist(t)?));
    }
    nodes.sort_by_key(|x| x.0);
    Ok(Topology { nodes: nodes.into_iter().map(|x| x.1).filter(|c| !c.is_empty()).collect(), from_sysfs: true })
}

pub fn read() -> Topology {
    let mut lists = vec![];
    if let Ok(rd) = std::fs::read_dir("/sys/devices/system/node") {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if let Some(n) = name.strip_prefix("node").and_then(|x| x.parse::<usize>().ok()) {
                if let Ok(t) = std::fs::read_to_string(e.path().join("cpulist")) {
                    lists.push((n, t));
                }
            }
        }
    }
    match from_lists(&lists) {
        Ok(t) if !t.nodes.is_empty() => t,
        _ => Topology { nodes: vec![(0..std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)).collect()], from_sysfs: false },
    }
}
