use std::collections::{HashMap, HashSet};

use lorebay_core::{
    ACHIEVEMENT_REQUESTS_SURFACE, ACTIVITY_SURFACE, FEED_SURFACE, FIGURES_SURFACE,
    FILE_SEARCH_SURFACE, HOME_SURFACE, KNOWLEDGE_SEARCH_SURFACE, MUTES_SURFACE,
    OPENED_SIGNAL_SURFACE, OVERVIEW_SURFACE, PINS_SURFACE, PREVIEWS_SURFACE,
    RETURNED_FAILED_SURFACE, RICH_PREVIEWS_SURFACE, SEARCH_BY_KEY_SURFACE, SEARCH_BY_NAME_SURFACE,
    SEEN_STATE_SURFACE, STEP_UP_SURFACE, SUGGESTIONS_SURFACE, TRIM_SURFACE, UPLOADS_SURFACE,
};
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

pub(crate) const CORE_RELEASES: &[(Surface, bool)] = &[
    (Surface("mcp"), true),
    (Surface("oauth"), true),
    (Surface("web_api"), true),
    (Surface("tokens"), true),
    (UPLOADS_SURFACE, true),
    (TRIM_SURFACE, true),
    (Surface("api_reference"), true),
    (Surface("cli_sign_in"), true),
    (Surface("web"), true),
    (Surface("sign_in"), true),
    (Surface("sign_up"), true),
    (Surface("recovery"), true),
    (Surface("social_sign_in"), true),
    (Surface("second_step"), true),
    (Surface("sign_in_security"), true),
    (Surface("account_deletion"), true),
    (Surface("profile"), true),
    (Surface("appearance"), true),
    (Surface("single_key_shortcuts"), true),
    (Surface("notifications"), true),
    (Surface("unsubscribe"), true),
    (Surface("server_settings"), true),
    (Surface("inbox"), true),
    (Surface("me_tab"), true),
    (Surface("live"), true),
    (Surface("live_view"), true),
    (Surface("presence"), true),
    (Surface("short_links"), true),
    (Surface("focused_view"), true),
    (Surface("namespace_page"), true),
    (Surface("namespace_settings"), true),
    (Surface("members"), true),
    (Surface("audit_log"), true),
    (Surface("my_agents"), true),
    (Surface("agent_view"), true),
    (Surface("agent_registry"), true),
    (Surface("connector"), true),
    (Surface("space_pages"), true),
    (Surface("board"), true),
    (Surface("files_page"), true),
    (FILE_SEARCH_SURFACE, true),
    (Surface("space_settings"), true),
    (Surface("goal_page"), true),
    (Surface("goal_check_forms"), true),
    (Surface("copy_done_condition"), true),
    (Surface("comments"), true),
    (PINS_SURFACE, true),
    (SEARCH_BY_KEY_SURFACE, true),
    (SEARCH_BY_NAME_SURFACE, true),
    (KNOWLEDGE_SEARCH_SURFACE, true),
    (Surface("personal_spaces"), false),
    (FEED_SURFACE, true),
    (ACTIVITY_SURFACE, true),
    (MUTES_SURFACE, true),
    (SEEN_STATE_SURFACE, true),
    (FIGURES_SURFACE, true),
    (RETURNED_FAILED_SURFACE, true),
    (HOME_SURFACE, true),
    (OVERVIEW_SURFACE, true),
    (SUGGESTIONS_SURFACE, true),
    (PREVIEWS_SURFACE, true),
    (RICH_PREVIEWS_SURFACE, true),
    (OPENED_SIGNAL_SURFACE, true),
    (ACHIEVEMENT_REQUESTS_SURFACE, true),
    (STEP_UP_SURFACE, true),
    (Surface("web_uploads"), true),
];
