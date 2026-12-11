use std::collections::{HashMap, HashSet};

use lorebay_types::{Released, Surface};

use crate::ServerConfig;

pub(crate) fn released(config: &ServerConfig, host: &[Surface]) -> (Released, Vec<Surface>) {
    let mut defaults: HashMap<_, _> = CORE_RELEASES
        .iter()
        .map(|(surface, on)| (surface.0, *on))
        .collect();
    for surface in host {
        defaults.entry(surface.0).or_insert(true);
    }
    for (name, on) in &config.release {
        if let Some(default) = defaults.get_mut(name.as_str()) {
            *default = *on;
        } else {
            tracing::warn!(
                "release.{name} is ignored: unknown surface; no release default is registered"
            );
        }
    }
    let mut seen = HashSet::new();
    let surfaces: Vec<_> = CORE_RELEASES
        .iter()
        .map(|(surface, _)| *surface)
        .chain(host.iter().copied())
        .filter(|surface| defaults[surface.0] && seen.insert(*surface))
        .collect();
    let released = Released::builder()
        .surfaces(surfaces.iter().copied().collect::<HashSet<_>>())
        .build();
    (released, surfaces)
}

const CORE_RELEASES: &[(Surface, bool)] = &[
    (Surface("mcp"), true),
    (Surface("oauth"), true),
    (Surface("web_api"), true),
    (Surface("uploads"), true),
    (Surface("api_reference"), true),
    (Surface("cli_sign_in"), true),
    (Surface("web"), true),
    (Surface("sign_in"), true),
    (Surface("sign_up"), true),
    (Surface("recovery"), true),
    (Surface("social_sign_in"), true),
    (Surface("second_step"), true),
    (Surface("sign_in_security"), false),
    (Surface("account_deletion"), false),
    (Surface("profile"), true),
    (Surface("appearance"), false),
    (Surface("single_key_shortcuts"), false),
    (Surface("tokens"), true),
    (Surface("notifications"), false),
    (Surface("unsubscribe"), false),
    (Surface("server_settings"), true),
    (Surface("inbox"), false),
    (Surface("feed"), true),
    (Surface("home"), true),
    (Surface("seen_state"), true),
    (Surface("mutes"), true),
    (Surface("me_tab"), true),
    (Surface("opened_signal"), true),
    (Surface("live"), false),
    (Surface("presence"), false),
    (Surface("short_links"), true),
    (Surface("focused_view"), true),
    (Surface("step_up"), true),
    (Surface("namespace_page"), true),
    (Surface("namespace_settings"), true),
    (Surface("members"), true),
    (Surface("audit_log"), true),
    (Surface("admin_links"), true),
    (Surface("my_agents"), true),
    (Surface("agent_view"), true),
    (Surface("agent_registry"), true),
    (Surface("connector"), true),
    (Surface("search_by_key"), true),
    (Surface("search_by_name"), true),
    (Surface("knowledge_search"), true),
    (Surface("file_search"), true),
    (Surface("comments"), true),
    (Surface("pins"), true),
    (Surface("figures"), true),
    (Surface("target_readings"), true),
    (Surface("returned_failed"), true),
    (Surface("space_pages"), true),
    (Surface("live_view"), true),
    (Surface("overview"), true),
    (Surface("files_page"), true),
    (Surface("activity"), true),
    (Surface("space_settings"), true),
    (Surface("goal_page"), true),
    (Surface("achievement_requests"), true),
    (Surface("board"), true),
    (Surface("goal_check_forms"), true),
    (Surface("copy_done_condition"), true),
    (Surface("goal_map"), true),
    (Surface("goals_timeline"), true),
    (Surface("suggestions"), true),
    (Surface("template_suggestions"), true),
    (Surface("space_looks"), true),
    (Surface("space_order"), true),
    (Surface("knowledge_view"), true),
    (Surface("library_view"), true),
    (Surface("personal_spaces"), false),
    (Surface("previews"), true),
    (Surface("rich_previews"), true),
    (Surface("web_uploads"), true),
    (Surface("trim"), true),
];
