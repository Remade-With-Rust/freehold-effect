//! Help and problem-report links (shown in Help ▸, the About dialog and the start screen); all
//! of them go to MATA's help or its problem reports.

pub const APP_NAME: &str = "Freehold Effect";
pub const APP_SLUG: &str = "freehold-effect";
pub const WEBSITE: &str = "https://mata.network/help";
pub const APP_PAGE: &str = "https://mata.network/help";
pub const GITHUB: &str = "https://mata.network/help";
pub const ISSUES: &str = "https://mata.network/help";

/// Other apps offered from Home (none in Freehold Effect: MATA offers the tools).
pub const SIBLINGS: &[(&str, &str)] = &[
];

pub fn github_of(slug: &str) -> String {
    let _ = slug;
    HELP_URL.to_string()
}
pub fn page_of(slug: &str) -> String {
    let _ = slug;
    HELP_URL.to_string()
}

/// MATA's help: where every link above goes.
const HELP_URL: &str = "https://mata.network/help";
