//! Localized and punctuation-variant genre key unification for DJ planning and retrieval.

/// Canonical folded key for a genre tag so localized / spacing / plural variants match as one.
pub fn key(raw: &str) -> String {
    let f = crate::identity::fold(raw);
    match f.as_str() {
        "アニメ" | "anime" => "anime".into(),
        "サウンドトラック" | "soundtracks" | "soundtrack" | "ost" => "soundtrack".into(),
        "テレビゲーム" | "ゲーム" | "videogame" | "videogames" | "game" | "games" => "videogame".into(),
        "jpop" | "japanesepop" => "jpop".into(),
        "jrock" | "japaneserock" => "jrock".into(),
        "kpop" | "koreanpop" => "kpop".into(),
        "altrock" | "alternativerock" => "alternativerock".into(),
        "poprock" => "poprock".into(),
        _ => f,
    }
}

#[cfg(test)]
mod tests {
    use super::key;

    #[test]
    fn unifies_localized_and_spaced_genres() {
        assert_eq!(key("J-Pop"), "jpop");
        assert_eq!(key("JPop"), "jpop");
        assert_eq!(key("アニメ"), "anime");
        assert_eq!(key("Anime"), "anime");
        assert_eq!(key("サウンドトラック"), "soundtrack");
        assert_eq!(key("Soundtracks"), "soundtrack");
        assert_eq!(key("テレビゲーム"), "videogame");
        assert_eq!(key("Video Game"), "videogame");
        assert_eq!(key("Alt Rock"), "alternativerock");
        assert_eq!(key("Alternative Rock"), "alternativerock");
    }
}
