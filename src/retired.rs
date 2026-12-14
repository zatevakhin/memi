//! The replacement map for names retired by the knowledge-access cutover. Used only to explain
//! a refusal; no retired name is accepted or translated.

/// The replacement for a retired CLI command, from its first words.
pub(crate) fn command(words: &[&str]) -> Option<&'static str> {
    Some(match *words.first()? {
        "remember" => "`memi write [TEXT]`",
        "update" => "`memi write --id ID [TEXT]`",
        "supersede" => "`memi write --supersede ID [TEXT]`",
        "list" => "`memi query`",
        "scopes" => "`memi catalog --scopes`",
        "used" | "consolidate" | "invalidate" | "restore" | "forget" | "purge"
        | "describe-scope" => {
            return Some(match *words.first()? {
                "used" => "`memi maintenance used`",
                "consolidate" => "`memi maintenance consolidate`",
                "invalidate" => "`memi maintenance invalidate`",
                "restore" => "`memi maintenance restore`",
                "forget" => "`memi maintenance forget`",
                "purge" => "`memi maintenance purge`",
                _ => "`memi maintenance describe-scope`",
            });
        }
        "package" => match words.get(1) {
            Some(&"show") | Some(&"list") => "`memi catalog [--package P] [--search TEXT]`",
            _ => return None,
        },
        _ => return None,
    })
}

/// The replacement for a retired MCP tool.
pub(crate) fn tool(name: &str) -> Option<&'static str> {
    Some(match name {
        "memory_remember" | "memory_update" | "memory_supersede" => "memory_write",
        "memory_list" => "memory_query",
        "memory_scopes" => "memory_catalog with section \"scopes\"",
        _ => return None,
    })
}
