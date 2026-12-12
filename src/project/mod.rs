// Connects project modules; this file supplies declarations only.
// For project configuration setup, see `src/project/setup.rs`.
pub(crate) mod agent_context;
pub(crate) mod agent_display;
pub(crate) mod agent_rules;
pub(crate) mod architecture;
mod binding_location;
pub(crate) mod capabilities;
pub(crate) mod commands;
pub(crate) mod context;
pub(crate) mod git_preflight;
pub(crate) mod layout;
pub(crate) mod layout_types;
pub(crate) mod managed_files;
pub(crate) mod native_profiles;
pub(crate) mod onboarding;
pub(crate) mod path;
pub(crate) mod portability;
pub(crate) mod private_write;
pub(crate) mod product_context;
pub(crate) mod readiness;
pub(crate) mod setup;
pub(crate) mod skill_assets;
pub(crate) mod skills;
pub(crate) mod specialists;
pub(crate) mod starter_profiles;

pub(crate) mod continuation;
