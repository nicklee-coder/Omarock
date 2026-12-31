use std::collections::HashSet;

use crate::model::Station;

/// A genre in OmaRock's curated taxonomy.
///
/// `query_tags` are the raw Radio Browser tags used to fetch candidates;
/// `match_tags` are normalised aliases used to classify a station locally.
#[derive(Clone, Copy, Debug)]
pub struct GenreDef {
    pub id: &'static str,
    pub name: &'static str,
    /// Immediate parent for display and classification.
    pub parent: Option<&'static str>,
    /// Extra top-level groups a subgenre also belongs to.
    pub also: &'static [&'static str],
    pub default_enabled: bool,
    pub query_tags: &'static [&'static str],
    pub match_tags: &'static [&'static str],
}

const GROUPS: &[&str] = &["rock", "metal", "alternative", "progressive"];

/// Ordered so a group is immediately followed by its subgenres.
pub static GENRES: &[GenreDef] = &[
    // ── Rock ──────────────────────────────────────────────────────────────
    GenreDef {
        id: "rock",
        name: "Rock",
        parent: None,
        also: &[],
        default_enabled: true,
        query_tags: &["rock"],
        match_tags: &["rock", "rock music", "rock and roll"],
    },
    GenreDef {
        id: "classic-rock",
        name: "Classic Rock",
        parent: Some("rock"),
        also: &[],
        default_enabled: false,
        query_tags: &["classic rock"],
        match_tags: &["classic rock", "classic rock radio"],
    },
    GenreDef {
        id: "hard-rock",
        name: "Hard Rock",
        parent: Some("rock"),
        also: &[],
        default_enabled: false,
        query_tags: &["hard rock"],
        match_tags: &["hard rock", "hardrock"],
    },
    GenreDef {
        id: "punk-rock",
        name: "Punk Rock",
        parent: Some("rock"),
        also: &[],
        default_enabled: false,
        query_tags: &["punk rock", "punk"],
        match_tags: &["punk", "punk rock"],
    },
    GenreDef {
        id: "garage-rock",
        name: "Garage Rock",
        parent: Some("rock"),
        also: &[],
        default_enabled: false,
        query_tags: &["garage rock"],
        match_tags: &["garage rock", "garage"],
    },
    GenreDef {
        id: "southern-rock",
        name: "Southern Rock",
        parent: Some("rock"),
        also: &[],
        default_enabled: false,
        query_tags: &["southern rock"],
        match_tags: &["southern rock"],
    },
    GenreDef {
        id: "psychedelic-rock",
        name: "Psychedelic Rock",
        parent: Some("rock"),
        also: &["progressive"],
        default_enabled: false,
        query_tags: &["psychedelic rock"],
        match_tags: &["psychedelic rock", "neo psychedelic", "neo-psychedelic"],
    },
    GenreDef {
        id: "surf-rock",
        name: "Surf Rock",
        parent: Some("rock"),
        also: &[],
        default_enabled: false,
        query_tags: &["surf rock"],
        match_tags: &["surf rock", "surf"],
    },
    GenreDef {
        id: "rockabilly",
        name: "Rockabilly",
        parent: Some("rock"),
        also: &[],
        default_enabled: false,
        query_tags: &["rockabilly"],
        match_tags: &["rockabilly"],
    },
    // ── Metal ─────────────────────────────────────────────────────────────
    GenreDef {
        id: "metal",
        name: "Metal",
        parent: None,
        also: &[],
        default_enabled: true,
        query_tags: &["metal"],
        match_tags: &["metal", "heavy metal", "metal music"],
    },
    GenreDef {
        id: "heavy-metal",
        name: "Heavy Metal",
        parent: Some("metal"),
        also: &[],
        default_enabled: false,
        query_tags: &["heavy metal"],
        match_tags: &["heavy metal", "traditional metal", "classic metal"],
    },
    GenreDef {
        id: "thrash-metal",
        name: "Thrash Metal",
        parent: Some("metal"),
        also: &[],
        default_enabled: false,
        query_tags: &["thrash metal", "thrash"],
        match_tags: &["thrash metal", "thrash", "thrashcore"],
    },
    GenreDef {
        id: "death-metal",
        name: "Death Metal",
        parent: Some("metal"),
        also: &[],
        default_enabled: false,
        query_tags: &["death metal"],
        match_tags: &[
            "death metal",
            "melodic death metal",
            "technical death metal",
        ],
    },
    GenreDef {
        id: "black-metal",
        name: "Black Metal",
        parent: Some("metal"),
        also: &[],
        default_enabled: false,
        query_tags: &["black metal"],
        match_tags: &[
            "black metal",
            "atmospheric black metal",
            "symphonic black metal",
        ],
    },
    GenreDef {
        id: "doom-metal",
        name: "Doom Metal",
        parent: Some("metal"),
        also: &[],
        default_enabled: false,
        query_tags: &["doom metal", "doom"],
        match_tags: &["doom metal", "doom", "stoner doom", "sludge"],
    },
    GenreDef {
        id: "power-metal",
        name: "Power Metal",
        parent: Some("metal"),
        also: &[],
        default_enabled: false,
        query_tags: &["power metal"],
        match_tags: &["power metal"],
    },
    GenreDef {
        id: "symphonic-metal",
        name: "Symphonic Metal",
        parent: Some("metal"),
        also: &[],
        default_enabled: false,
        query_tags: &["symphonic metal"],
        match_tags: &["symphonic metal", "gothic metal", "epic metal"],
    },
    GenreDef {
        id: "folk-metal",
        name: "Folk Metal",
        parent: Some("metal"),
        also: &[],
        default_enabled: false,
        query_tags: &["folk metal", "viking metal"],
        match_tags: &["folk metal", "pagan metal", "viking metal"],
    },
    GenreDef {
        id: "metalcore",
        name: "Metalcore",
        parent: Some("metal"),
        also: &[],
        default_enabled: false,
        query_tags: &["metalcore"],
        match_tags: &["metalcore", "metal core", "deathcore"],
    },
    GenreDef {
        id: "industrial-metal",
        name: "Industrial Metal",
        parent: Some("metal"),
        also: &[],
        default_enabled: false,
        query_tags: &["industrial metal", "industrial rock"],
        match_tags: &["industrial metal", "industrial rock"],
    },
    GenreDef {
        id: "nu-metal",
        name: "Nu Metal",
        parent: Some("metal"),
        also: &[],
        default_enabled: false,
        query_tags: &["nu metal", "nu-metal"],
        match_tags: &["nu metal", "nu-metal", "rap metal"],
    },
    GenreDef {
        id: "alternative-metal",
        name: "Alternative Metal",
        parent: Some("metal"),
        also: &["alternative"],
        default_enabled: false,
        query_tags: &["alternative metal", "alt metal"],
        match_tags: &["alternative metal", "alt metal"],
    },
    // ── Alternative ───────────────────────────────────────────────────────
    GenreDef {
        id: "alternative",
        name: "Alternative",
        parent: None,
        also: &[],
        default_enabled: true,
        query_tags: &["alternative"],
        match_tags: &["alternative", "alternative rock", "alt rock", "alt"],
    },
    GenreDef {
        id: "indie-rock",
        name: "Indie Rock",
        parent: Some("alternative"),
        also: &[],
        default_enabled: false,
        query_tags: &["indie rock", "indie"],
        match_tags: &["indie rock", "indie", "indie music"],
    },
    GenreDef {
        id: "indie-pop",
        name: "Indie Pop",
        parent: Some("alternative"),
        also: &[],
        default_enabled: false,
        query_tags: &["indie pop"],
        match_tags: &["indie pop", "twee pop"],
    },
    GenreDef {
        id: "grunge",
        name: "Grunge",
        parent: Some("alternative"),
        also: &[],
        default_enabled: false,
        query_tags: &["grunge"],
        match_tags: &["grunge", "grunge rock"],
    },
    GenreDef {
        id: "shoegaze",
        name: "Shoegaze",
        parent: Some("alternative"),
        also: &[],
        default_enabled: false,
        query_tags: &["shoegaze"],
        match_tags: &["shoegaze", "dream pop", "dreamgaze"],
    },
    GenreDef {
        id: "post-punk",
        name: "Post-Punk",
        parent: Some("alternative"),
        also: &[],
        default_enabled: false,
        query_tags: &["post-punk", "post punk"],
        match_tags: &["post punk", "post-punk"],
    },
    GenreDef {
        id: "new-wave",
        name: "New Wave",
        parent: Some("alternative"),
        also: &[],
        default_enabled: false,
        query_tags: &["new wave", "newwave"],
        match_tags: &["new wave", "newwave", "synth pop"],
    },
    GenreDef {
        id: "britpop",
        name: "Britpop",
        parent: Some("alternative"),
        also: &[],
        default_enabled: false,
        query_tags: &["britpop"],
        match_tags: &["britpop"],
    },
    GenreDef {
        id: "emo",
        name: "Emo",
        parent: Some("alternative"),
        also: &[],
        default_enabled: false,
        query_tags: &["emo"],
        match_tags: &["emo", "emocore", "emo rock", "midwest emo"],
    },
    GenreDef {
        id: "college-rock",
        name: "College Rock",
        parent: Some("alternative"),
        also: &[],
        default_enabled: false,
        query_tags: &["college rock"],
        match_tags: &["college rock", "campus radio"],
    },
    GenreDef {
        id: "gothic-rock",
        name: "Gothic Rock",
        parent: Some("alternative"),
        also: &[],
        default_enabled: false,
        query_tags: &["gothic rock", "darkwave"],
        match_tags: &["gothic rock", "goth rock", "goth", "darkwave", "dark wave"],
    },
    // ── Progressive ───────────────────────────────────────────────────────
    GenreDef {
        id: "progressive",
        name: "Progressive",
        parent: None,
        also: &[],
        default_enabled: true,
        query_tags: &[
            "progressive rock",
            "progressive metal",
            "prog rock",
            "prog metal",
        ],
        match_tags: &[
            "progressive",
            "progressive rock",
            "progressive metal",
            "prog rock",
            "prog metal",
            "prog",
        ],
    },
    GenreDef {
        id: "prog-rock",
        name: "Prog Rock",
        parent: Some("progressive"),
        also: &["rock"],
        default_enabled: false,
        query_tags: &["progressive rock", "prog rock"],
        match_tags: &["prog rock", "progressive rock", "symphonic prog"],
    },
    GenreDef {
        id: "progressive-metal",
        name: "Progressive Metal",
        parent: Some("progressive"),
        also: &["metal"],
        default_enabled: false,
        query_tags: &["progressive metal", "prog metal"],
        match_tags: &["prog metal", "progressive metal", "djent"],
    },
    GenreDef {
        id: "art-rock",
        name: "Art Rock",
        parent: Some("progressive"),
        also: &["rock"],
        default_enabled: false,
        query_tags: &["art rock"],
        match_tags: &["art rock"],
    },
    GenreDef {
        id: "krautrock",
        name: "Krautrock",
        parent: Some("progressive"),
        also: &["rock"],
        default_enabled: false,
        query_tags: &["krautrock", "kosmische"],
        match_tags: &["krautrock", "kosmische", "kosmische musik"],
    },
    GenreDef {
        id: "space-rock",
        name: "Space Rock",
        parent: Some("progressive"),
        also: &["rock"],
        default_enabled: false,
        query_tags: &["space rock"],
        match_tags: &["space rock", "stoner rock", "psych space rock"],
    },
    GenreDef {
        id: "math-rock",
        name: "Math Rock",
        parent: Some("progressive"),
        also: &["rock"],
        default_enabled: false,
        query_tags: &["math rock"],
        match_tags: &["math rock", "mathrock"],
    },
    GenreDef {
        id: "post-rock",
        name: "Post-Rock",
        parent: Some("progressive"),
        also: &["rock"],
        default_enabled: false,
        query_tags: &["post-rock", "post rock"],
        match_tags: &["post rock", "post-rock"],
    },
    GenreDef {
        id: "psychedelic",
        name: "Psychedelic",
        parent: Some("progressive"),
        also: &[],
        default_enabled: false,
        query_tags: &["psychedelic", "psychedelic rock"],
        match_tags: &[
            "psychedelic",
            "psychedelia",
            "neo psychedelic",
            "neo-psychedelic",
        ],
    },
    // ── Other genres (available to switch on) ─────────────────────────────
    GenreDef {
        id: "blues",
        name: "Blues",
        parent: None,
        also: &[],
        default_enabled: false,
        query_tags: &["blues"],
        match_tags: &["blues"],
    },
    GenreDef {
        id: "delta-blues",
        name: "Delta Blues",
        parent: Some("blues"),
        also: &[],
        default_enabled: false,
        query_tags: &["delta blues"],
        match_tags: &["delta blues", "acoustic blues"],
    },
    GenreDef {
        id: "electric-blues",
        name: "Electric Blues",
        parent: Some("blues"),
        also: &[],
        default_enabled: false,
        query_tags: &["electric blues"],
        match_tags: &["electric blues"],
    },
    GenreDef {
        id: "blues-rock",
        name: "Blues Rock",
        parent: Some("blues"),
        also: &["rock"],
        default_enabled: false,
        query_tags: &["blues rock"],
        match_tags: &["blues rock"],
    },
    GenreDef {
        id: "jazz",
        name: "Jazz",
        parent: None,
        also: &[],
        default_enabled: false,
        query_tags: &["jazz"],
        match_tags: &["jazz"],
    },
    GenreDef {
        id: "smooth-jazz",
        name: "Smooth Jazz",
        parent: Some("jazz"),
        also: &[],
        default_enabled: false,
        query_tags: &["smooth jazz"],
        match_tags: &["smooth jazz", "smoothjazz"],
    },
    GenreDef {
        id: "bebop",
        name: "Bebop",
        parent: Some("jazz"),
        also: &[],
        default_enabled: false,
        query_tags: &["bebop", "bop"],
        match_tags: &["bebop", "bop"],
    },
    GenreDef {
        id: "jazz-fusion",
        name: "Jazz Fusion",
        parent: Some("jazz"),
        also: &[],
        default_enabled: false,
        query_tags: &["jazz fusion", "fusion"],
        match_tags: &["jazz fusion", "fusion", "jazz rock"],
    },
    GenreDef {
        id: "electronic",
        name: "Electronic",
        parent: None,
        also: &[],
        default_enabled: false,
        query_tags: &["electronic"],
        match_tags: &["electronic", "electronica", "edm"],
    },
    GenreDef {
        id: "house",
        name: "House",
        parent: Some("electronic"),
        also: &[],
        default_enabled: false,
        query_tags: &["house"],
        match_tags: &["house", "deep house", "tech house"],
    },
    GenreDef {
        id: "techno",
        name: "Techno",
        parent: Some("electronic"),
        also: &[],
        default_enabled: false,
        query_tags: &["techno"],
        match_tags: &["techno", "minimal techno"],
    },
    GenreDef {
        id: "trance",
        name: "Trance",
        parent: Some("electronic"),
        also: &[],
        default_enabled: false,
        query_tags: &["trance"],
        match_tags: &["trance", "psytrance", "uplifting trance"],
    },
    GenreDef {
        id: "synthwave",
        name: "Synthwave",
        parent: Some("electronic"),
        also: &[],
        default_enabled: false,
        query_tags: &["synthwave", "retrowave"],
        match_tags: &["synthwave", "retrowave", "outrun"],
    },
    GenreDef {
        id: "ambient",
        name: "Ambient",
        parent: Some("electronic"),
        also: &[],
        default_enabled: false,
        query_tags: &["ambient"],
        match_tags: &["ambient", "drone", "downtempo"],
    },
    GenreDef {
        id: "drum-and-bass",
        name: "Drum & Bass",
        parent: Some("electronic"),
        also: &[],
        default_enabled: false,
        query_tags: &["drum and bass", "dnb"],
        match_tags: &["drum and bass", "drum n bass", "dnb", "d&b"],
    },
    GenreDef {
        id: "folk",
        name: "Folk",
        parent: None,
        also: &[],
        default_enabled: false,
        query_tags: &["folk"],
        match_tags: &["folk", "folk music"],
    },
    GenreDef {
        id: "celtic",
        name: "Celtic",
        parent: Some("folk"),
        also: &[],
        default_enabled: false,
        query_tags: &["celtic"],
        match_tags: &["celtic", "irish folk", "celtic folk"],
    },
    GenreDef {
        id: "singer-songwriter",
        name: "Singer-Songwriter",
        parent: Some("folk"),
        also: &[],
        default_enabled: false,
        query_tags: &["singer-songwriter", "singer songwriter"],
        match_tags: &["singer songwriter", "singer-songwriter", "songwriter"],
    },
    GenreDef {
        id: "folk-rock",
        name: "Folk Rock",
        parent: Some("folk"),
        also: &["rock"],
        default_enabled: false,
        query_tags: &["folk rock"],
        match_tags: &["folk rock"],
    },
    GenreDef {
        id: "country",
        name: "Country",
        parent: None,
        also: &[],
        default_enabled: false,
        query_tags: &["country"],
        match_tags: &["country", "country music"],
    },
    GenreDef {
        id: "americana",
        name: "Americana",
        parent: Some("country"),
        also: &[],
        default_enabled: false,
        query_tags: &["americana"],
        match_tags: &["americana", "alt country", "alt-country"],
    },
    GenreDef {
        id: "bluegrass",
        name: "Bluegrass",
        parent: Some("country"),
        also: &[],
        default_enabled: false,
        query_tags: &["bluegrass"],
        match_tags: &["bluegrass"],
    },
    GenreDef {
        id: "outlaw-country",
        name: "Outlaw Country",
        parent: Some("country"),
        also: &[],
        default_enabled: false,
        query_tags: &["outlaw country"],
        match_tags: &["outlaw country", "texas country"],
    },
    GenreDef {
        id: "country-rock",
        name: "Country Rock",
        parent: Some("country"),
        also: &["rock"],
        default_enabled: false,
        query_tags: &["country rock"],
        match_tags: &["country rock", "cowpunk"],
    },
    GenreDef {
        id: "reggae",
        name: "Reggae",
        parent: None,
        also: &[],
        default_enabled: false,
        query_tags: &["reggae"],
        match_tags: &["reggae"],
    },
    GenreDef {
        id: "roots-reggae",
        name: "Roots Reggae",
        parent: Some("reggae"),
        also: &[],
        default_enabled: false,
        query_tags: &["roots reggae"],
        match_tags: &["roots reggae", "roots"],
    },
    GenreDef {
        id: "dub",
        name: "Dub",
        parent: Some("reggae"),
        also: &[],
        default_enabled: false,
        query_tags: &["dub"],
        match_tags: &["dub", "dub reggae"],
    },
    GenreDef {
        id: "dancehall",
        name: "Dancehall",
        parent: Some("reggae"),
        also: &[],
        default_enabled: false,
        query_tags: &["dancehall"],
        match_tags: &["dancehall", "ragga"],
    },
    GenreDef {
        id: "hip-hop",
        name: "Hip-Hop",
        parent: None,
        also: &[],
        default_enabled: false,
        query_tags: &["hip hop", "hip-hop"],
        match_tags: &["hip hop", "hip-hop", "hiphop"],
    },
    GenreDef {
        id: "rap",
        name: "Rap",
        parent: Some("hip-hop"),
        also: &[],
        default_enabled: false,
        query_tags: &["rap"],
        match_tags: &["rap", "rap music"],
    },
    GenreDef {
        id: "old-school-hip-hop",
        name: "Old School Hip-Hop",
        parent: Some("hip-hop"),
        also: &[],
        default_enabled: false,
        query_tags: &["old school hip hop", "old school rap"],
        match_tags: &["old school hip hop", "old school rap", "golden age hip hop"],
    },
    GenreDef {
        id: "trap",
        name: "Trap",
        parent: Some("hip-hop"),
        also: &[],
        default_enabled: false,
        query_tags: &["trap"],
        match_tags: &["trap", "trap music"],
    },
    GenreDef {
        id: "classical",
        name: "Classical",
        parent: None,
        also: &[],
        default_enabled: false,
        query_tags: &["classical"],
        match_tags: &["classical", "classical music"],
    },
    GenreDef {
        id: "baroque",
        name: "Baroque",
        parent: Some("classical"),
        also: &[],
        default_enabled: false,
        query_tags: &["baroque"],
        match_tags: &["baroque", "baroque music"],
    },
    GenreDef {
        id: "opera",
        name: "Opera",
        parent: Some("classical"),
        also: &[],
        default_enabled: false,
        query_tags: &["opera"],
        match_tags: &["opera", "operatic"],
    },
    GenreDef {
        id: "orchestral",
        name: "Orchestral",
        parent: Some("classical"),
        also: &[],
        default_enabled: false,
        query_tags: &["orchestral", "symphony"],
        match_tags: &["orchestral", "orchestra", "symphony", "symphonic"],
    },
    GenreDef {
        id: "soul-funk",
        name: "Soul & Funk",
        parent: None,
        also: &[],
        default_enabled: false,
        query_tags: &["soul", "funk"],
        match_tags: &["soul", "funk", "soul music", "funk music"],
    },
    GenreDef {
        id: "soul",
        name: "Soul",
        parent: Some("soul-funk"),
        also: &[],
        default_enabled: false,
        query_tags: &["soul"],
        match_tags: &["soul", "northern soul", "southern soul"],
    },
    GenreDef {
        id: "funk",
        name: "Funk",
        parent: Some("soul-funk"),
        also: &[],
        default_enabled: false,
        query_tags: &["funk"],
        match_tags: &["funk", "p funk"],
    },
    GenreDef {
        id: "r-and-b",
        name: "R&B",
        parent: Some("soul-funk"),
        also: &[],
        default_enabled: false,
        query_tags: &["r&b", "rnb"],
        match_tags: &["r&b", "rnb", "rhythm and blues"],
    },
    GenreDef {
        id: "motown",
        name: "Motown",
        parent: Some("soul-funk"),
        also: &[],
        default_enabled: false,
        query_tags: &["motown"],
        match_tags: &["motown"],
    },
    GenreDef {
        id: "world",
        name: "World",
        parent: None,
        also: &[],
        default_enabled: false,
        query_tags: &["world music", "world"],
        match_tags: &["world", "world music", "worldbeat"],
    },
    GenreDef {
        id: "latin",
        name: "Latin",
        parent: Some("world"),
        also: &[],
        default_enabled: false,
        query_tags: &["latin", "latin music"],
        match_tags: &["latin", "latin music", "salsa", "cumbia", "bachata"],
    },
    GenreDef {
        id: "afrobeat",
        name: "Afrobeat",
        parent: Some("world"),
        also: &[],
        default_enabled: false,
        query_tags: &["afrobeat", "afrobeats"],
        match_tags: &["afrobeat", "afrobeats", "african music"],
    },
    GenreDef {
        id: "bollywood",
        name: "Bollywood",
        parent: Some("world"),
        also: &[],
        default_enabled: false,
        query_tags: &["bollywood"],
        match_tags: &["bollywood", "hindi", "filmi"],
    },
    GenreDef {
        id: "balkan",
        name: "Balkan",
        parent: Some("world"),
        also: &[],
        default_enabled: false,
        query_tags: &["balkan"],
        match_tags: &["balkan", "balkan music", "turbofolk"],
    },
    GenreDef {
        id: "k-pop",
        name: "K-Pop",
        parent: Some("world"),
        also: &[],
        default_enabled: false,
        query_tags: &["k-pop", "kpop"],
        match_tags: &["k-pop", "kpop", "korean pop"],
    },
    GenreDef {
        id: "j-pop",
        name: "J-Pop",
        parent: Some("world"),
        also: &[],
        default_enabled: false,
        query_tags: &["j-pop", "jpop"],
        match_tags: &["j-pop", "jpop", "japanese pop"],
    },
    GenreDef {
        id: "ska",
        name: "Ska",
        parent: None,
        also: &[],
        default_enabled: false,
        query_tags: &["ska"],
        match_tags: &["ska"],
    },
    GenreDef {
        id: "two-tone",
        name: "2 Tone",
        parent: Some("ska"),
        also: &[],
        default_enabled: false,
        query_tags: &["2 tone", "2-tone"],
        match_tags: &["2 tone", "2-tone", "two tone"],
    },
    GenreDef {
        id: "ska-punk",
        name: "Ska Punk",
        parent: Some("ska"),
        also: &[],
        default_enabled: false,
        query_tags: &["ska punk"],
        match_tags: &["ska punk", "skate punk"],
    },
];

pub fn genre_by_id(id: &str) -> Option<&'static GenreDef> {
    GENRES.iter().find(|g| g.id == id)
}

pub fn genre_name(id: &str) -> &str {
    genre_by_id(id).map(|g| g.name).unwrap_or(id)
}

pub fn default_enabled() -> Vec<String> {
    GENRES
        .iter()
        .filter(|g| g.default_enabled)
        .map(|g| g.id.to_string())
        .collect()
}

/// Normalise a raw tag for alias matching. Radio Browser tags are inconsistent
/// about case, punctuation and whitespace.
pub fn normalize_tag(value: &str) -> String {
    let mut out = String::new();
    let mut last_space = false;
    for ch in value.trim().to_lowercase().chars() {
        let c = if ch == '-' || ch == '_' || ch == '&' {
            ' '
        } else if ch.is_alphanumeric() || ch == '+' {
            ch
        } else if ch == ' ' {
            ' '
        } else {
            continue;
        };
        if c == ' ' {
            if !last_space && !out.is_empty() {
                out.push(' ');
            }
            last_space = true;
        } else {
            out.push(c);
            last_space = false;
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
fn match_tag_is_known(tag: &str) -> bool {
    GENRES
        .iter()
        .any(|g| g.match_tags.iter().any(|m| normalize_tag(m) == tag))
}

pub fn split_tags(raw: &str) -> Vec<String> {
    raw.split(|c| c == ',' || c == ';')
        .map(normalize_tag)
        .filter(|t| !t.is_empty())
        .collect()
}

/// Classify raw tags into canonical genre ids, adding parent groups and groups
/// that a subgenre also belongs to. Results follow catalog order.
pub fn classify_tags(raw_tags: &str) -> Vec<String> {
    let tags = split_tags(raw_tags);
    if tags.is_empty() {
        return Vec::new();
    }

    let mut matched = vec![false; GENRES.len()];
    for (index, def) in GENRES.iter().enumerate() {
        for tag in &tags {
            let hit = def.match_tags.iter().any(|alias| {
                let alias = normalize_tag(alias);
                &alias == tag
            });
            if hit {
                matched[index] = true;
                break;
            }
        }
    }

    // Close over parents and extra groups. Repeat because adding a parent can
    // bring in that parent's own parent or extras.
    loop {
        let mut changed = false;
        for index in 0..GENRES.len() {
            if !matched[index] {
                continue;
            }
            let def = &GENRES[index];
            if let Some(parent) = def.parent
                && let Some(pidx) = GENRES.iter().position(|g| g.id == parent)
                && !matched[pidx]
            {
                matched[pidx] = true;
                changed = true;
            }
            for extra in def.also {
                if let Some(eidx) = GENRES.iter().position(|g| g.id == *extra)
                    && !matched[eidx]
                {
                    matched[eidx] = true;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }

    GENRES
        .iter()
        .enumerate()
        .filter(|(i, _)| matched[*i])
        .map(|(_, g)| g.id.to_string())
        .collect()
}

pub fn reclassify_station(station: &mut Station) {
    station.genres = classify_tags(&station.tags);
}

/// Filter and deduplicate a stored enabled-genre list against the catalog.
/// An explicitly empty list stays empty (the user may switch every genre off).
pub fn validate_enabled<I, S>(ids: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut set = HashSet::new();
    let mut cleaned = Vec::new();
    for id in ids {
        let id = id.as_ref();
        if genre_by_id(id).is_some() && set.insert(id.to_string()) {
            cleaned.push(id.to_string());
        }
    }
    // Return in catalog order so menus and saved files are stable.
    GENRES
        .iter()
        .filter(|g| cleaned.iter().any(|id| id == g.id))
        .map(|g| g.id.to_string())
        .collect()
}

/// Raw directory query tags for a set of canonical genres, deduplicated while
/// preserving order.
pub fn query_tags_for(enabled: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut tags = Vec::new();
    for def in GENRES {
        if enabled.iter().any(|id| id == def.id) {
            for tag in def.query_tags {
                let tag = tag.to_string();
                if seen.insert(tag.clone()) {
                    tags.push(tag);
                }
            }
        }
    }
    tags
}

pub fn station_matches(station: &Station, enabled: &[String]) -> bool {
    station
        .genres
        .iter()
        .any(|g| enabled.iter().any(|e| e == g))
}

/// True when a subgenre's parent is also enabled, used to indent the sidebar.
pub fn show_indented(id: &str, enabled: &[String]) -> bool {
    genre_by_id(id)
        .and_then(|g| g.parent)
        .is_some_and(|parent| enabled.iter().any(|e| e == parent))
}

pub fn is_group(id: &str) -> bool {
    GROUPS.contains(&id)
}

/// Display list for the genre manager: groups in catalog order, each followed
/// by its children.
pub fn catalog_rows() -> Vec<(&'static GenreDef, bool)> {
    GENRES.iter().map(|g| (g, g.parent.is_some())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_has_unique_ids_and_valid_parents() {
        let mut ids = HashSet::new();
        for def in GENRES {
            assert!(ids.insert(def.id), "duplicate genre {}", def.id);
            if let Some(parent) = def.parent {
                assert!(genre_by_id(parent).is_some(), "missing parent {parent}");
            }
            for extra in def.also {
                assert!(genre_by_id(extra).is_some(), "missing extra group {extra}");
            }
            assert!(!def.query_tags.is_empty());
            assert!(!def.match_tags.is_empty());
            for tag in def.match_tags {
                assert!(match_tag_is_known(&normalize_tag(tag)));
            }
        }
    }

    #[test]
    fn defaults_are_the_four_groups() {
        assert_eq!(
            default_enabled(),
            vec!["rock", "metal", "alternative", "progressive"]
        );
    }

    #[test]
    fn classifying_a_subgenre_adds_parents() {
        let genres = classify_tags("Classic Rock, classic-rock, 80s");
        assert_eq!(genres, vec!["rock", "classic-rock"]);
    }

    #[test]
    fn progressive_metal_belongs_to_two_groups() {
        let genres = classify_tags("progressive metal");
        assert_eq!(genres, vec!["metal", "progressive", "progressive-metal"]);
    }

    #[test]
    fn tags_are_normalised_before_matching() {
        assert_eq!(normalize_tag("  Prog-Rock!! "), "prog rock");
        assert_eq!(normalize_tag("R&B"), "r b");
        assert_eq!(normalize_tag("Drum & Bass"), "drum bass");
        assert_eq!(normalize_tag("post_punk"), "post punk");
    }

    #[test]
    fn unknown_tags_are_ignored() {
        assert!(classify_tags("polka, yodeling, test").is_empty());
        assert!(classify_tags("").is_empty());
    }

    #[test]
    fn explicitly_empty_enabled_list_stays_empty() {
        let cleaned = validate_enabled(Vec::<String>::new());
        assert!(cleaned.is_empty());
    }

    #[test]
    fn validate_enabled_orders_by_catalog_and_drops_unknown() {
        let cleaned = validate_enabled(["metal", "nope", "rock", "rock"]);
        assert_eq!(cleaned, vec!["rock", "metal"]);
    }

    #[test]
    fn query_tags_deduplicate() {
        let tags = query_tags_for(&["rock".into(), "prog-rock".into()]);
        assert_eq!(tags, vec!["rock", "progressive rock", "prog rock"]);
    }

    #[test]
    fn station_matches_any_enabled_genre() {
        let mut station = Station {
            tags: "classic rock".into(),
            ..Default::default()
        };
        reclassify_station(&mut station);
        assert!(station_matches(&station, &["rock".into()]));
        assert!(station_matches(&station, &["classic-rock".into()]));
        assert!(!station_matches(&station, &["metal".into()]));
    }
}
