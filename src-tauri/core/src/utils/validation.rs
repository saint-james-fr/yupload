// Limits from https://developers.google.com/youtube/v3/docs/videos, counted in
// characters (not bytes), so that accents and non-Latin scripts are not penalised.
const MAX_TITLE_CHARS: usize = 100;
const MAX_DESCRIPTION_CHARS: usize = 5000;
const MAX_TAGS_CHARS: usize = 500;

/// A title is required and limited to 100 characters.
pub fn validate_youtube_title(title: &str) -> Result<(), String> {
    if title.trim().is_empty() {
        return Err("Title cannot be empty".to_string());
    }
    if title.chars().count() > MAX_TITLE_CHARS {
        return Err("Title cannot exceed 100 characters".to_string());
    }
    refuse_angle_brackets("Title", title)?;
    Ok(())
}

/// A description is limited to 5000 characters.
pub fn validate_youtube_description(description: &str) -> Result<(), String> {
    if description.chars().count() > MAX_DESCRIPTION_CHARS {
        return Err("Description cannot exceed 5000 characters".to_string());
    }
    refuse_angle_brackets("Description", description)
}

/// YouTube refuses both characters, with an error that does not say so.
fn refuse_angle_brackets(field: &str, text: &str) -> Result<(), String> {
    if text.contains(['<', '>']) {
        return Err(format!("{field} cannot contain < or >"));
    }
    Ok(())
}

/// YouTube makes a video public at once when its scheduled date is in the past.
pub fn validate_publish_date(publish_at: &str) -> Result<(), String> {
    let date = chrono::DateTime::parse_from_rfc3339(publish_at)
        .map_err(|_| format!("Invalid scheduled date: {publish_at}"))?;
    if date <= chrono::Utc::now() {
        return Err("The scheduled date is in the past: choose a later one".to_string());
    }
    Ok(())
}

/// Tags share a 500-character budget, with no limit per tag. YouTube counts the separator
/// between two tags, and the quotes it puts around a tag that contains a space.
pub fn validate_youtube_tags(tags: &[String]) -> Result<(), String> {
    let separators = tags.len().saturating_sub(1);
    let total: usize = separators
        + tags
            .iter()
            .map(|tag| tag.chars().count() + if tag.contains(' ') { 2 } else { 0 })
            .sum::<usize>();
    if total > MAX_TAGS_CHARS {
        return Err(format!(
            "Total tags length ({total} characters) exceeds YouTube limit of {MAX_TAGS_CHARS}"
        ));
    }
    Ok(())
}

/// Validate search query
///
/// Prevents abuse and ensures reasonable query length:
/// - Query cannot be empty (after trimming)
/// - Query cannot exceed 200 characters
///
/// Returns Ok(()) if valid, Err with message if invalid
pub fn validate_search_query(query: &str) -> Result<(), String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Err("Search query cannot be empty".to_string());
    }
    if query.chars().count() > 200 {
        return Err("Search query cannot exceed 200 characters".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_validate_youtube_title() {
        // Valid title
        assert!(validate_youtube_title("My Video Title").is_ok());

        // Empty title
        assert!(validate_youtube_title("").is_err());
        assert!(validate_youtube_title("   ").is_err());

        // Too long title
        let long_title = "a".repeat(101);
        assert!(validate_youtube_title(&long_title).is_err());

        // Exactly 100 characters (should be valid)
        let exact_title = "a".repeat(100);
        assert!(validate_youtube_title(&exact_title).is_ok());
    }

    #[test]
    fn test_validate_youtube_description() {
        // Valid description
        assert!(validate_youtube_description("My description").is_ok());
        assert!(validate_youtube_description("").is_ok()); // Empty is allowed

        // Too long description
        let long_desc = "a".repeat(5001);
        assert!(validate_youtube_description(&long_desc).is_err());

        // Exactly 5000 characters (should be valid)
        let exact_desc = "a".repeat(5000);
        assert!(validate_youtube_description(&exact_desc).is_ok());
    }

    #[test]
    fn test_validate_search_query() {
        // Valid query
        assert!(validate_search_query("test query").is_ok());

        // Empty query
        assert!(validate_search_query("").is_err());
        assert!(validate_search_query("   ").is_err());

        // Too long query
        let long_query = "a".repeat(201);
        assert!(validate_search_query(&long_query).is_err());

        // Exactly 200 characters (should be valid)
        let exact_query = "a".repeat(200);
        assert!(validate_search_query(&exact_query).is_ok());
    }

    #[test]
    fn test_validate_youtube_tags() {
        let tags = |values: &[&str]| values.iter().map(|v| v.to_string()).collect::<Vec<_>>();
        assert!(validate_youtube_tags(&[]).is_ok());
        // No per-tag limit, only the shared budget.
        assert!(validate_youtube_tags(&["a".repeat(500)]).is_ok());
        assert!(validate_youtube_tags(&["a".repeat(501)]).is_err());
        // The separator counts: 250 + 1 + 249 = 500.
        assert!(validate_youtube_tags(&["a".repeat(250), "b".repeat(249)]).is_ok());
        assert!(validate_youtube_tags(&["a".repeat(250), "b".repeat(250)]).is_err());
        // A tag with a space is quoted by YouTube: two more characters.
        let spaced = format!("a {}", "b".repeat(496));
        assert!(validate_youtube_tags(&tags(&[&spaced])).is_ok());
        assert!(validate_youtube_tags(&tags(&[&format!("{spaced}b")])).is_err());
    }

    #[test]
    fn a_scheduled_date_must_be_in_the_future() {
        let in_hours = |hours| (chrono::Utc::now() + chrono::Duration::hours(hours)).to_rfc3339();
        assert!(validate_publish_date(&in_hours(1)).is_ok());
        assert!(validate_publish_date(&in_hours(-1)).is_err());
        assert!(validate_publish_date("tomorrow").is_err());
    }

    #[test]
    fn angle_brackets_are_refused_with_a_clear_message() {
        assert_eq!(validate_youtube_title("A <3 B").unwrap_err(), "Title cannot contain < or >");
        assert!(validate_youtube_description("a -> b").is_err());
    }

    #[test]
    fn limits_count_characters_not_bytes() {
        for unit in ["é", "曲", "🎵"] {
            assert!(validate_youtube_title(&unit.repeat(100)).is_ok(), "{unit}");
            assert!(validate_youtube_title(&unit.repeat(101)).is_err(), "{unit}");
            assert!(validate_youtube_description(&unit.repeat(5000)).is_ok(), "{unit}");
            assert!(validate_youtube_description(&unit.repeat(5001)).is_err(), "{unit}");
            assert!(validate_youtube_tags(&[unit.repeat(500)]).is_ok(), "{unit}");
            // Used to panic while building the error message.
            assert!(validate_youtube_tags(&[unit.repeat(501)]).is_err(), "{unit}");
            assert!(validate_search_query(&unit.repeat(200)).is_ok(), "{unit}");
        }
    }
}
