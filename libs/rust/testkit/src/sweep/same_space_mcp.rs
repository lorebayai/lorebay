use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::{OrgHandle, RunningServer, TokenHandle, TwoTenants};

use super::mcp::{rpc, tool};
use super::routes::{Target, provision_agent, read};
use super::text;

struct SweepCtx<'a> {
    server: &'a RunningServer,
    fixture: &'a TwoTenants,
    org: &'a OrgHandle,
    target: &'a Target,
    pc: &'a str,
    space_id: &'a str,
    ben_agent: &'a TokenHandle,
    ana_agent_2: &'a TokenHandle,
    ana_proposal_id: &'a str,
}

pub async fn run(
    server: &RunningServer,
    fixture: &TwoTenants,
    org: &OrgHandle,
    (target, pc): (&Target, &str),
    ben_agent: &TokenHandle,
) -> Result<()> {
    let ana_before = read(server, pc, &fixture.alice.browser).await?;
    let ana_rev = text(&ana_before, "revision")?.to_owned();
    let ana_proposal_id = ana_before["proposals"][0]["id"]
        .as_str()
        .context("Ana proposal id")?
        .to_owned();
    let space_id = text(&target.space, "id")?;
    let (ana_agent_2, _, ana_join) =
        provision_agent(server, &fixture.alice, org, &target.space, "ana-agent-2").await?;
    let ctx = SweepCtx {
        server,
        fixture,
        org,
        target,
        pc,
        space_id,
        ben_agent,
        ana_agent_2: &ana_agent_2,
        ana_proposal_id: &ana_proposal_id,
    };
    check_ana_views(&ctx, &ana_join).await?;
    check_ben_views(&ctx).await?;
    check_refusals(&ctx, &ana_before, &ana_rev).await?;
    check_ben_write_isolation(&ctx).await?;
    Ok(())
}

fn assert_no_ana_markers(value: &Value, ana_proposal_id: &str, label: &str) -> Result<()> {
    let s = value.to_string();
    for marker in ["ana-private-marker", "ana-proposal-marker", ana_proposal_id] {
        ensure!(!s.contains(marker), "{label} leaked {marker}: {value}");
    }
    Ok(())
}

fn assert_no_proposal_leak(value: &Value, ana_proposal_id: &str, label: &str) -> Result<()> {
    let s = value.to_string();
    ensure!(
        !s.contains("ana-proposal-marker") && !s.contains(ana_proposal_id),
        "{label} leaked proposal: {value}"
    );
    Ok(())
}

fn assert_pc_rendered_and_structured(value: &Value, expected: &str, label: &str) -> Result<()> {
    ensure!(
        value["personal_context"]["text"] == expected,
        "{label} structured PC: {value}"
    );
    let quoted = format!("\"{expected}\"");
    ensure!(
        value["text"].as_str().is_some_and(|t| t.contains(&quoted)),
        "{label} rendered PC: {value}"
    );
    Ok(())
}

async fn call_raw(
    ctx: &SweepCtx<'_>,
    token: &TokenHandle,
    name: &str,
    arguments: Value,
) -> Result<Value> {
    rpc(
        ctx.server,
        ctx.org,
        token,
        "tools/call",
        json!({"name": name, "arguments": arguments}),
    )
    .await
}

async fn check_ana_views(ctx: &SweepCtx<'_>, ana_join: &Value) -> Result<()> {
    assert_pc_rendered_and_structured(ana_join, "ana-private-marker", "join")?;
    assert_no_proposal_leak(ana_join, ctx.ana_proposal_id, "join")?;
    let args = json!({"space_id": ctx.space_id, "session_id": "same-space-mcp-ana-2"});
    let first = call_raw(ctx, ctx.ana_agent_2, "get_personal_context", args).await?;
    ensure!(first["isError"] == false, "ana-2 first-work: {first}");
    let structured = &first["structuredContent"];
    ensure!(
        structured["text"] == "ana-private-marker" && structured.get("proposals").is_none(),
        "ana-2 structured PC: {first}"
    );
    let attached = structured
        .get("space_context")
        .or_else(|| structured.get("session_start"))
        .context("ana-2 attached delivery")?;
    assert_pc_rendered_and_structured(attached, "ana-private-marker", "ana-2 attached")?;
    let blocks = first["content"].as_array().context("ana-2 content array")?;
    ensure!(
        blocks.len() == 2
            && blocks[1]["text"]
                .as_str()
                .is_some_and(|t| t.contains("\"ana-private-marker\"")),
        "ana-2 content blocks: {first}"
    );
    assert_no_proposal_leak(&first, ctx.ana_proposal_id, "ana-2 first-work")?;
    let start = tool(
        ctx.server,
        ctx.org,
        ctx.ana_agent_2,
        "get_session_start",
        json!({"space_id": ctx.space_id}),
    )
    .await?;
    assert_pc_rendered_and_structured(&start, "ana-private-marker", "ana-2 session_start")?;
    assert_no_proposal_leak(&start, ctx.ana_proposal_id, "ana-2 session_start")?;
    Ok(())
}

async fn check_ben_views(ctx: &SweepCtx<'_>) -> Result<()> {
    let args = json!({"space_id": ctx.space_id, "session_id": "same-space-mcp-ben"});
    let first = call_raw(ctx, ctx.ben_agent, "get_personal_context", args).await?;
    ensure!(first["isError"] == false, "ben first-work: {first}");
    let structured = &first["structuredContent"];
    ensure!(
        structured["text"].is_null(),
        "ben first-work leaked text: {first}"
    );
    let attached = structured
        .get("space_context")
        .or_else(|| structured.get("session_start"))
        .context("ben attached delivery")?;
    ensure!(
        attached.get("personal_context").is_none(),
        "ben attached leaked PC: {first}"
    );
    let blocks = first["content"].as_array().context("ben content array")?;
    ensure!(blocks.len() == 2, "ben content blocks: {first}");
    assert_no_ana_markers(&first, ctx.ana_proposal_id, "ben first-work")?;
    let start = tool(
        ctx.server,
        ctx.org,
        ctx.ben_agent,
        "get_session_start",
        json!({"space_id": ctx.space_id}),
    )
    .await?;
    ensure!(
        start.get("personal_context").is_none(),
        "ben session_start leaked PC: {start}"
    );
    assert_no_ana_markers(&start, ctx.ana_proposal_id, "ben session_start")?;
    Ok(())
}

async fn refused_pair(
    ctx: &SweepCtx<'_>,
    name: &str,
    (args_a, args_b): (Value, Value),
    (expected_code, expected_message): (&str, Option<&str>),
) -> Result<()> {
    let first = call_raw(ctx, ctx.ben_agent, name, args_a).await?;
    let second = call_raw(ctx, ctx.ben_agent, name, args_b).await?;
    ensure!(
        first["isError"] == true && second["isError"] == true,
        "{name} expected error: {first} / {second}"
    );
    ensure!(
        first["structuredContent"]["code"] == expected_code,
        "{name} code mismatch: {first}"
    );
    if let Some(message) = expected_message {
        ensure!(
            first["structuredContent"]["detail"] == message,
            "{name} detail mismatch: {first}"
        );
    }
    ensure!(
        first["content"] == second["content"]
            && first["structuredContent"] == second["structuredContent"],
        "{name} refusal results differ: {first} vs {second}"
    );
    Ok(())
}

async fn check_refusals(ctx: &SweepCtx<'_>, ana_before: &Value, ana_rev: &str) -> Result<()> {
    let ben_pc = tool(
        ctx.server,
        ctx.org,
        ctx.ben_agent,
        "get_personal_context",
        json!({"space_id": ctx.space_id}),
    )
    .await?;
    let ben_rev = text(&ben_pc, "revision")?;
    let fresh = Uuid::now_v7().to_string();
    let nil_rev = Uuid::nil().to_string();
    let selector = Some("Choose a space. Personal context always belongs to you.");
    let sid = ctx.space_id;
    let pairs = [
        (
            "get_personal_context",
            json!({"space_id": sid, "person_id": ctx.target.person_id}),
            json!({"space_id": sid, "person_id": fresh}),
            ("validation.failed", selector),
        ),
        (
            "set_personal_context",
            json!({"space_id": sid, "revision": ben_rev, "text": "probe", "person_id": ctx.target.person_id, "idempotency_key": Uuid::now_v7().to_string()}),
            json!({"space_id": sid, "revision": ben_rev, "text": "probe", "person_id": fresh, "idempotency_key": Uuid::now_v7().to_string()}),
            ("validation.failed", selector),
        ),
        (
            "set_personal_context",
            json!({"space_id": sid, "revision": ana_rev, "text": "probe", "idempotency_key": Uuid::now_v7().to_string()}),
            json!({"space_id": sid, "revision": nil_rev, "text": "probe", "idempotency_key": Uuid::now_v7().to_string()}),
            ("knowledge.context_changed", None),
        ),
        (
            "propose_personal_context",
            json!({"space_id": sid, "revision": ana_rev, "text": "probe", "idempotency_key": Uuid::now_v7().to_string()}),
            json!({"space_id": sid, "revision": nil_rev, "text": "probe", "idempotency_key": Uuid::now_v7().to_string()}),
            ("knowledge.context_changed", None),
        ),
        (
            "set_personal_context",
            json!({"space_id": sid, "revision": ben_rev, "text": "probe", "proposal_id": ctx.ana_proposal_id, "idempotency_key": Uuid::now_v7().to_string()}),
            json!({"space_id": sid, "revision": ben_rev, "text": "probe", "proposal_id": fresh, "idempotency_key": Uuid::now_v7().to_string()}),
            ("not_found.generic", None),
        ),
    ];
    for (name, args_a, args_b, expected) in pairs {
        refused_pair(ctx, name, (args_a, args_b), expected).await?;
    }
    ensure!(
        &read(ctx.server, ctx.pc, &ctx.fixture.alice.browser).await? == ana_before,
        "MCP refusals mutated Ana's Personal context"
    );
    Ok(())
}

async fn check_ben_write_isolation(ctx: &SweepCtx<'_>) -> Result<()> {
    let ben_before = tool(
        ctx.server,
        ctx.org,
        ctx.ben_agent,
        "get_personal_context",
        json!({"space_id": ctx.space_id}),
    )
    .await?;
    let ben_rev = text(&ben_before, "revision")?;
    tool(
        ctx.server,
        ctx.org,
        ctx.ben_agent,
        "set_personal_context",
        json!({"space_id": ctx.space_id, "revision": ben_rev, "text": "ben-mcp-marker", "idempotency_key": Uuid::now_v7().to_string()}),
    )
    .await?;
    let ben_pc = tool(
        ctx.server,
        ctx.org,
        ctx.ben_agent,
        "get_personal_context",
        json!({"space_id": ctx.space_id}),
    )
    .await?;
    ensure!(
        ben_pc["text"] == "ben-mcp-marker",
        "ben PC after write: {ben_pc}"
    );
    let ben_start = tool(
        ctx.server,
        ctx.org,
        ctx.ben_agent,
        "get_session_start",
        json!({"space_id": ctx.space_id}),
    )
    .await?;
    assert_pc_rendered_and_structured(&ben_start, "ben-mcp-marker", "ben session_start")?;
    assert_no_ana_markers(&ben_pc, ctx.ana_proposal_id, "ben PC after write")?;
    assert_no_ana_markers(
        &ben_start,
        ctx.ana_proposal_id,
        "ben session_start after write",
    )?;
    let ana_pc = tool(
        ctx.server,
        ctx.org,
        ctx.ana_agent_2,
        "get_personal_context",
        json!({"space_id": ctx.space_id}),
    )
    .await?;
    ensure!(
        ana_pc["text"] == "ana-private-marker" && !ana_pc.to_string().contains("ben-mcp-marker"),
        "ana-2 PC after ben write: {ana_pc}"
    );
    Ok(())
}
