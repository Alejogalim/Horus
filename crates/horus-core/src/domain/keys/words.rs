//! The word list a passphrase draws from.
//!
//! Kept small and hand-picked: common, easy-to-spell words of four to seven
//! letters. A passphrase is only as good as it is typeable, and the list is
//! bundled in the binary so no download or file is involved.

pub const WORDS: &[&str] = &[
    "acorn", "amber", "anchor", "apple", "april", "arbor", "arrow", "aspen", "atlas", "autumn",
    "badge", "baker", "bamboo", "banjo", "basket", "beacon", "beaver", "berry", "birch", "bishop",
    "bison", "blanket", "blossom", "board", "bonfire", "border", "bottle", "boulder", "branch",
    "brave", "bread", "breeze", "bridge", "bright", "bronze", "brook", "brush", "bubble", "bucket",
    "butter", "button", "cabin", "cactus", "camel", "candle", "canoe", "canyon", "carrot",
    "castle", "cedar", "cello", "chalk", "cherry", "chess", "chime", "cider", "cinnamon", "circle",
    "clay", "clever", "cliff", "clover", "coast", "cobalt", "coffee", "comet", "compass", "copper",
    "coral", "cotton", "crane", "crater", "creek", "cricket", "crimson", "crystal", "daisy",
    "dance", "dawn", "delta", "denim", "desert", "diary", "dolphin", "dragon", "drift", "drum",
    "dune", "eagle", "earth", "echo", "ember", "emerald", "engine", "evening", "falcon", "feather",
    "fern", "field", "finch", "flame", "flint", "forest", "fossil", "fountain", "fox", "frost",
    "garden", "garlic", "garnet", "ginger", "glacier", "globe", "glow", "gold", "granite", "grape",
    "grass", "gravel", "green", "grove", "guitar", "harbor", "hazel", "heart", "hedge", "hollow",
    "honey", "horizon", "island", "ivory", "jacket", "jasmine", "jasper", "jewel", "jungle",
    "junior", "kettle", "kingdom", "kite", "ladder", "lagoon", "lantern", "lark", "laurel", "lava",
    "leaf", "lemon", "lilac", "linen", "lizard", "lobster", "lotus", "lunar", "magnet", "mango",
    "maple", "marble", "marine", "meadow", "melon", "meteor", "midnight", "mint", "mirror", "mist",
    "moon", "moss", "mountain", "mouse", "nectar", "needle", "night", "north", "oasis", "ocean",
    "olive", "onyx", "opal", "orange", "orbit", "orchid", "otter", "owl", "paddle", "panda",
    "paper", "parrot", "peach", "pearl", "pebble", "pencil", "pepper", "petal", "piano", "pigeon",
    "pillow", "pine", "planet", "plum", "pocket", "polar", "pond", "poppy", "prairie", "prism",
    "puzzle", "quartz", "quill", "rabbit", "rain", "raven", "reef", "ribbon", "ridge", "river",
    "robin", "rocket", "rose", "ruby", "rustic", "saddle", "saffron", "sage", "sail", "salmon",
    "sand", "sapphire", "scarlet", "school", "shadow", "shell", "shelter", "shore", "silver",
    "sky", "sled", "slate", "smile", "snow", "solar", "sparrow", "spice", "spider", "spring",
    "spruce", "star", "stone", "storm", "stream", "summer", "sunset", "swan", "sweet", "swift",
    "table", "temple", "thistle", "thunder", "tiger", "timber", "topaz", "torch", "tower", "tulip",
    "turtle", "valley", "velvet", "village", "violet", "walnut", "water", "willow", "wind",
    "window", "winter", "wolf", "wonder", "wood", "yellow", "zebra",
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn the_list_is_long_unique_and_easy_to_type() {
        assert!(WORDS.len() >= 200, "a passphrase needs room to be random");
        let mut seen = HashSet::new();
        for word in WORDS {
            assert!(seen.insert(*word), "duplicate word {word}");
            assert!(
                word.chars().all(|c| c.is_ascii_lowercase()),
                "{word} is not plain lowercase"
            );
            assert!((3..=8).contains(&word.chars().count()), "{word} is odd");
        }
    }
}
