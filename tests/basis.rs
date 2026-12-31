#![cfg(test)]
#![forbid(unsafe_code)]
//! Executable Terminal Basis B2 typed-morphism BFS reachability, Closure C1/C2/C4
//! enforcement, and Tier 1 irredundancy test suite (RFC-0007, Issue #39).
//!
//! Multiplexer-agnostic model (`|Tier 1| == 4`: `gauge`, `seam`, `stride`, `reel`).
//! Embeds `docs/basis/tools.toml` and `docs/basis/tasks.toml` via `include_str!` so
//! `[components.collet_tests] effects = []` stays 100% pure.
//!
//! Stage counting rule (`max_k = 3`):
//! - Every tool process in a pipeline or process substitution counts as 1 stage.
//! - Zero-fork shell glue (`cd`, `__collet_edit_loc`, `$()` passing a single selected
//!   ref/path to the consumer tool) does not add an extra tool process.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

const TOOLS_TOML: &str = include_str!("../docs/basis/tools.toml");
const TASKS_TOML: &str = include_str!("../docs/basis/tasks.toml");

const FORBIDDEN_UNTYPED_CARRIERS: &[&str] = &["None", "SchemaJSON", "Any", ""];
const ALLOWED_AUDITED_LOC_EXTRACTORS: &[&str] = &[
    "reel.locs",
    "seam.lens_rg_loc",
    "seam.lens_cargo_loc",
    "seam.lens_loc",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum MilestoneStatus {
    Shipped,
    PlannedM8,
    PlannedM9,
}

impl MilestoneStatus {
    fn parse(s: &str) -> Result<Self, String> {
        match s {
            "shipped" => Ok(Self::Shipped),
            "planned_m8" => Ok(Self::PlannedM8),
            "planned_m9" => Ok(Self::PlannedM9),
            other => Err(format!("unknown status '{other}'")),
        }
    }
}

#[derive(Debug, Clone)]
struct ToolEntry {
    id: String,
    tier: String,
    status: MilestoneStatus,
}

#[derive(Debug, Clone)]
struct OperatorEntry {
    id: String,
    tool: String,
    input: String,
    output: String,
    status: MilestoneStatus,
    scrapes_structured_prose: bool,
    requires_retype: bool,
    violates_c4: bool,
    audited_loc_extractor: bool,
}

impl OperatorEntry {
    fn satisfies_closures(&self) -> bool {
        !self.scrapes_structured_prose && !self.requires_retype && !self.violates_c4
    }
}

#[derive(Debug, Clone)]
struct TaskEntry {
    id: String,
    name: String,
    start_carrier: String,
    goal_carrier: String,
    max_k: usize,
    expected_m7_pass: bool,
    expected_m9_pass: bool,
    chain: Vec<String>,
}

type TableRow = BTreeMap<String, String>;

fn strip_comment(raw: &str) -> &str {
    let mut in_quotes = false;
    for (idx, ch) in raw.char_indices() {
        if ch == '"' {
            in_quotes = !in_quotes;
        } else if ch == '#' && !in_quotes {
            return raw.get(..idx).unwrap_or("");
        }
    }
    raw
}

fn unquote(val: &str) -> String {
    let trimmed = val.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        trimmed
            .get(1..trimmed.len().saturating_sub(1))
            .unwrap_or("")
            .to_string()
    } else {
        trimmed.to_string()
    }
}

fn parse_string_array(val: &str) -> Result<Vec<String>, String> {
    let trimmed = val.trim();
    let inner = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .ok_or_else(|| format!("expected array, got '{trimmed}'"))?
        .trim();
    if inner.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for item in inner.split(',') {
        let s = unquote(item);
        if s.is_empty() {
            return Err(format!("empty array element in '{trimmed}'"));
        }
        out.push(s);
    }
    Ok(out)
}

fn parse_toml_arrays(src: &str) -> Vec<(String, TableRow)> {
    let mut rows: Vec<(String, TableRow)> = Vec::new();
    let mut current: Option<(String, TableRow)> = None;

    for raw_line in src.lines() {
        let line = strip_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if let Some(name) = line.strip_prefix("[[").and_then(|s| s.strip_suffix("]]")) {
            if let Some(done) = current.take() {
                rows.push(done);
            }
            current = Some((name.trim().to_string(), TableRow::new()));
            continue;
        }
        if let Some((k, v)) = line.split_once('=')
            && let Some((_, ref mut map)) = current
        {
            map.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    if let Some(done) = current {
        rows.push(done);
    }
    rows
}

fn req<'a>(row: &'a TableRow, key: &str) -> Result<&'a str, String> {
    row.get(key)
        .map(String::as_str)
        .ok_or_else(|| format!("missing required key '{key}' in row {row:?}"))
}

fn req_bool(row: &TableRow, key: &str) -> bool {
    req(row, key)
        .expect("missing bool key")
        .parse::<bool>()
        .expect("invalid bool")
}

fn validate_carrier(carrier: &str, ctx: &str) {
    assert!(
        !FORBIDDEN_UNTYPED_CARRIERS.contains(&carrier),
        "{ctx}: carrier '{carrier}' is forbidden (must be a concrete domain/schema carrier)"
    );
}

fn parse_tools_manifest() -> (BTreeMap<String, ToolEntry>, BTreeMap<String, OperatorEntry>) {
    let mut tools = BTreeMap::new();
    let mut ops = BTreeMap::new();

    for (section, row) in parse_toml_arrays(TOOLS_TOML) {
        match section.as_str() {
            "tool" => {
                let id = unquote(req(&row, "id").expect("tool id"));
                let tier = unquote(req(&row, "tier").expect("tool tier"));
                let status =
                    MilestoneStatus::parse(&unquote(req(&row, "status").expect("tool status")))
                        .expect("valid tool status");
                assert!(
                    tools
                        .insert(id.clone(), ToolEntry { id, tier, status })
                        .is_none(),
                    "duplicate tool id in tools.toml"
                );
            }
            "operator" => {
                let id = unquote(req(&row, "id").expect("op id"));
                let tool = unquote(req(&row, "tool").expect("op tool"));
                let input = unquote(req(&row, "input").expect("op input"));
                let output = unquote(req(&row, "output").expect("op output"));
                validate_carrier(&input, &format!("operator {id} input"));
                validate_carrier(&output, &format!("operator {id} output"));
                let status =
                    MilestoneStatus::parse(&unquote(req(&row, "status").expect("op status")))
                        .expect("valid op status");
                let op = OperatorEntry {
                    id: id.clone(),
                    tool,
                    input,
                    output,
                    status,
                    scrapes_structured_prose: req_bool(&row, "scrapes_structured_prose"),
                    requires_retype: req_bool(&row, "requires_retype"),
                    violates_c4: req_bool(&row, "violates_c4"),
                    audited_loc_extractor: req_bool(&row, "audited_loc_extractor"),
                };
                assert!(
                    ops.insert(id, op).is_none(),
                    "duplicate operator id in tools.toml"
                );
            }
            other => panic!("unexpected section [[{other}]] in tools.toml"),
        }
    }
    (tools, ops)
}

fn parse_tasks_manifest() -> Vec<TaskEntry> {
    let mut tasks = Vec::new();
    for (section, row) in parse_toml_arrays(TASKS_TOML) {
        assert_eq!(section, "task", "unexpected section in tasks.toml");
        let id = unquote(req(&row, "id").expect("task id"));
        let name = unquote(req(&row, "name").expect("task name"));
        let start_carrier = unquote(req(&row, "start_carrier").expect("start_carrier"));
        let goal_carrier = unquote(req(&row, "goal_carrier").expect("goal_carrier"));
        validate_carrier(&start_carrier, &format!("task {id} start_carrier"));
        validate_carrier(&goal_carrier, &format!("task {id} goal_carrier"));
        assert_ne!(
            start_carrier, goal_carrier,
            "task {id} ({name}): trivial identity start == goal ('{start_carrier}') is forbidden"
        );
        let max_k = req(&row, "max_k")
            .expect("max_k")
            .parse::<usize>()
            .expect("valid max_k");
        let expected_m7_pass = req_bool(&row, "expected_m7_pass");
        let expected_m9_pass = req_bool(&row, "expected_m9_pass");
        let chain =
            parse_string_array(req(&row, "chain").expect("chain")).expect("valid chain array");
        tasks.push(TaskEntry {
            id,
            name,
            start_carrier,
            goal_carrier,
            max_k,
            expected_m7_pass,
            expected_m9_pass,
            chain,
        });
    }
    tasks
}

/// Real BFS over the directed typed morphism graph up to `max_k` stages, respecting
/// milestone horizon, C1/C2/C4 closure predicates, and optional excluded tool (for irredundancy).
fn bfs_shortest_path(
    start: &str,
    goal: &str,
    max_k: usize,
    tools: &BTreeMap<String, ToolEntry>,
    ops: &BTreeMap<String, OperatorEntry>,
    horizon: MilestoneStatus,
    exclude_tool: Option<&str>,
) -> Option<Vec<String>> {
    let mut adj: BTreeMap<&str, Vec<&OperatorEntry>> = BTreeMap::new();
    for op in ops.values() {
        let Some(tool) = tools.get(&op.tool) else {
            continue;
        };
        if exclude_tool == Some(op.tool.as_str()) {
            continue;
        }
        if tool.status > horizon || op.status > horizon {
            continue;
        }
        if !op.satisfies_closures() {
            continue;
        }
        adj.entry(op.input.as_str()).or_default().push(op);
    }

    let mut queue: VecDeque<(&str, Vec<String>)> = VecDeque::new();
    let mut best_depth: BTreeMap<&str, usize> = BTreeMap::new();
    queue.push_back((start, Vec::new()));
    best_depth.insert(start, 0);

    while let Some((node, path)) = queue.pop_front() {
        if path.len() >= max_k {
            continue;
        }
        let Some(edges) = adj.get(node) else {
            continue;
        };
        for edge in edges {
            let mut next_path = path.clone();
            next_path.push(edge.id.clone());
            if edge.output == goal {
                return Some(next_path);
            }
            let next_depth = next_path.len();
            if best_depth
                .get(edge.output.as_str())
                .is_none_or(|&d| next_depth < d)
            {
                best_depth.insert(edge.output.as_str(), next_depth);
                queue.push_back((edge.output.as_str(), next_path));
            }
        }
    }
    None
}

fn check_witness_chain(
    task: &TaskEntry,
    tools: &BTreeMap<String, ToolEntry>,
    ops: &BTreeMap<String, OperatorEntry>,
    horizon: MilestoneStatus,
) -> Result<(), String> {
    if task.chain.is_empty() || task.chain.len() > task.max_k {
        return Err(format!(
            "{}: invalid chain length {} (max_k={})",
            task.id,
            task.chain.len(),
            task.max_k
        ));
    }
    let mut cur = task.start_carrier.as_str();
    for op_id in &task.chain {
        let op = ops
            .get(op_id)
            .ok_or_else(|| format!("{}: unknown operator '{op_id}'", task.id))?;
        let tool = tools.get(&op.tool).ok_or_else(|| {
            format!(
                "{}: operator '{}' references unknown tool '{}'",
                task.id, op.id, op.tool
            )
        })?;
        if tool.status > horizon || op.status > horizon {
            return Err(format!(
                "{}: '{}' not shipped at {horizon:?}",
                task.id, op.id
            ));
        }
        if !op.satisfies_closures() {
            return Err(format!(
                "{}: '{}' violates C1/C2/C4 closure predicates",
                task.id, op.id
            ));
        }
        if op.input != cur {
            return Err(format!(
                "{}: type mismatch at '{}': expected '{cur}', got '{}'",
                task.id, op.id, op.input
            ));
        }
        cur = op.output.as_str();
    }
    if cur != task.goal_carrier {
        return Err(format!(
            "{}: final carrier '{cur}' != expected '{}'",
            task.id, task.goal_carrier
        ));
    }
    Ok(())
}

#[test]
fn basis_b2_tier1_cardinality_borrowed_giants_and_closure_audit() {
    let (tools, ops) = parse_tools_manifest();

    let tier1: BTreeSet<&str> = tools
        .values()
        .filter(|t| t.tier == "tier1")
        .map(|t| t.id.as_str())
        .collect();
    let expected_tier1: BTreeSet<&str> = ["gauge", "seam", "stride", "reel"].into_iter().collect();
    assert_eq!(tier1.len(), 4, "|Tier 1| must equal 4 (RFC-0007)");
    assert_eq!(
        tier1, expected_tier1,
        "Tier 1 must be exactly {{gauge, seam, stride, reel}}"
    );
    assert_eq!(tools["reel"].status, MilestoneStatus::PlannedM9);

    for giant in [
        "rg",
        "fd",
        "sd",
        "eza",
        "bat",
        "dust",
        "yazi",
        "jq",
        "duckdb",
        "xh",
        "watchexec",
        "hyperfine",
        "strop",
        "hx",
        "lazygit",
        "gh",
        "worktrunk",
    ] {
        assert!(
            tools.contains_key(giant),
            "missing vetted Borrowed Giant '{giant}' in docs/basis/tools.toml"
        );
    }

    for op in ops.values() {
        assert!(
            tools.contains_key(&op.tool),
            "operator '{}' references undeclared tool '{}'",
            op.id,
            op.tool
        );
        if op.audited_loc_extractor {
            assert!(
                ALLOWED_AUDITED_LOC_EXTRACTORS.contains(&op.id.as_str()),
                "unexpected audited_loc_extractor flag on '{}'",
                op.id
            );
        }
    }

    // Verify counterexample edges violating C1/C2/C4 are present AND rejected by BFS.
    assert!(ops["cut.scrape_commit_hash"].scrapes_structured_prose);
    assert!(ops["manual.retype_rg_loc"].requires_retype);
    assert!(ops["bat.man_pager_incoherent"].violates_c4);
    assert_eq!(
        bfs_shortest_path(
            "GitHistory",
            "CommitDiffView",
            3,
            &tools,
            &ops,
            MilestoneStatus::Shipped,
            Some("stride"),
        ),
        None,
        "BFS must reject C1-violating cut.scrape_commit_hash even when stride is excluded"
    );
    assert_eq!(
        bfs_shortest_path(
            "SearchQuery",
            "EditorSession",
            3,
            &tools,
            &ops,
            MilestoneStatus::Shipped,
            Some("seam"),
        ),
        None,
        "BFS must reject C2-violating manual.retype_rg_loc even when seam is excluded"
    );
    assert_eq!(
        bfs_shortest_path(
            "ManDb",
            "CoherentPagerView",
            3,
            &tools,
            &ops,
            MilestoneStatus::Shipped,
            Some("seam"),
        ),
        None,
        "BFS must reject C4-violating bat.man_pager_incoherent even when seam is excluded"
    );
}

#[test]
fn basis_b2_bfs_reachability_proves_18_at_m7_and_26_at_m9() {
    let (tools, ops) = parse_tools_manifest();
    let tasks = parse_tasks_manifest();

    assert_eq!(
        tasks.len(),
        26,
        "RFC-0007 catalogue must contain all 26 tasks"
    );

    let mut seen_ids = BTreeSet::new();
    let mut m7_pass_count: usize = 0;
    let mut m9_pass_count: usize = 0;

    for task in &tasks {
        assert!(
            seen_ids.insert(task.id.clone()),
            "duplicate task id '{}'",
            task.id
        );
        assert_eq!(task.max_k, 3, "{}: RFC-0007 locks max_k = 3", task.id);

        // 1. Verify full B2 (M9) via BOTH explicit witness chain AND independent BFS search.
        let m9_witness = check_witness_chain(task, &tools, &ops, MilestoneStatus::PlannedM9);
        let m9_bfs = bfs_shortest_path(
            &task.start_carrier,
            &task.goal_carrier,
            task.max_k,
            &tools,
            &ops,
            MilestoneStatus::PlannedM9,
            None,
        );
        assert_eq!(
            m9_witness.is_ok(),
            task.expected_m9_pass,
            "M9 witness mismatch for {} ({}): {m9_witness:?}",
            task.id,
            task.name
        );
        assert_eq!(
            m9_bfs.is_some(),
            task.expected_m9_pass,
            "M9 BFS reachability mismatch for {} ({}): {m9_bfs:?}",
            task.id,
            task.name
        );
        if m9_bfs.is_some() {
            m9_pass_count += 1;
        }

        // 2. Verify M7 active subset via BOTH witness chain AND independent BFS search.
        let m7_witness = check_witness_chain(task, &tools, &ops, MilestoneStatus::Shipped);
        let m7_bfs = bfs_shortest_path(
            &task.start_carrier,
            &task.goal_carrier,
            task.max_k,
            &tools,
            &ops,
            MilestoneStatus::Shipped,
            None,
        );
        assert_eq!(
            m7_witness.is_ok(),
            task.expected_m7_pass,
            "M7 witness mismatch for {} ({}): {m7_witness:?}",
            task.id,
            task.name
        );
        assert_eq!(
            m7_bfs.is_some(),
            task.expected_m7_pass,
            "M7 BFS reachability mismatch for {} ({}): {m7_bfs:?}",
            task.id,
            task.name
        );
        if m7_bfs.is_some() {
            m7_pass_count += 1;
        }
    }

    assert_eq!(
        m7_pass_count, 24,
        "expected exactly 24 BFS-reachable shipped tasks (M8 v0.4.0)"
    );
    assert_eq!(
        m9_pass_count, 26,
        "expected all 26 BFS-reachable tasks in full B2 (M9)"
    );
}

#[test]
fn basis_b2_tier1_irredundancy_every_tier1_tool_is_strictly_necessary() {
    let (tools, ops) = parse_tools_manifest();
    let tasks = parse_tasks_manifest();

    for tier1_tool in ["gauge", "seam", "stride", "reel"] {
        let broken: Vec<&str> = tasks
            .iter()
            .filter(|task| {
                bfs_shortest_path(
                    &task.start_carrier,
                    &task.goal_carrier,
                    task.max_k,
                    &tools,
                    &ops,
                    MilestoneStatus::PlannedM9,
                    Some(tier1_tool),
                )
                .is_none()
            })
            .map(|t| t.id.as_str())
            .collect();

        assert!(
            !broken.is_empty(),
            "Tier 1 irredundancy violated: removing '{tier1_tool}' left all 26 tasks reachable!"
        );
    }
}
