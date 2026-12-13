//! Generate a short utterance and a matching gesture from a moment in a pet's life.
#![no_std]
#![forbid(unsafe_code)]

/// What the pet is reacting to, or remembering.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Context {
    Hello,
    Cuddle,
    Walk,
    Rock,
    Balance,
    Stars,
    Berry,
    Bloom,
    Firefly,
    Moth,
    Friend,
    Snack,
    Wash,
    Hop,
    Sleep,
}

/// One observation from the game.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Input {
    pub context: Context,
    /// Shy (0), affectionate (1) or playful (2).
    pub temperament: u8,
    /// Growth stage, from 0 to 4.
    pub stage: u8,
    /// The pet's accumulated bond.
    pub bond: u16,
    /// A repeatable sampling seed.
    pub variant: u32,
    /// Set only when the pet has a memory of this event.
    pub recall: bool,
}

/// An action to animate alongside the utterance.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Gesture {
    Wave,
    Bounce,
    Nuzzle,
    Nod,
}

/// A complete utterance with one gesture.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Thought {
    line: [u8; 37],
    len: u8,
    gesture: Gesture,
}

impl Thought {
    const EMPTY: Self = Self {
        line: [0; 37],
        len: 0,
        gesture: Gesture::Nod,
    };

    fn append(&mut self, word: usize, next: usize) {
        let start = usize::from(self.len);
        let end = start + WORDS[word].len();
        self.line[start..end].copy_from_slice(WORDS[word].as_bytes());
        self.line[end] = ENDINGS.get(next).copied().unwrap_or(b' ');
        self.len = (end + 1) as u8;
    }

    /// Uppercase ASCII that fits two 18-character rows with word wrapping.
    pub fn text(&self) -> &str {
        core::str::from_utf8(&self.line[..usize::from(self.len)]).expect("all tokens are ASCII")
    }

    /// The gesture chosen for this line.
    pub fn gesture(&self) -> Gesture {
        self.gesture
    }
}

/// The speech dictionary in model order. Sentence punctuation is separate.
pub const WORDS: &[&str] = &[
    "A", "AGAIN", "AND", "AS", "BACK", "BALANCE", "BATH", "BELLY", "BERRIES", "BERRY", "BIG",
    "BITE", "BLOOM", "BOOP", "BUBBLE", "CAN", "CATCH", "COME", "CUDDLE", "DREAM", "EARS",
    "FAVORITE", "FEEL", "FEET", "FIREFLY", "FIT", "FLY", "FOR", "FOUND", "FOUR", "FRIEND", "FROM",
    "GETS", "GLOW", "GO", "GOOD", "HAS", "HAT", "HELPS", "HERE", "HI", "HOP", "I", "IS", "IT'S",
    "JUST", "KEEP", "LET'S", "LIGHT", "LIKE", "LITTLE", "LOOK", "MAY", "ME", "MELT", "MOON",
    "MORE", "MOTH", "MY", "NAP", "NEED", "NIGHT", "NO", "NOSE", "OH", "ON", "ONE", "OUR", "PAWS",
    "PLEASE", "QUIET", "REMEMBER", "RIGHT", "ROCK", "ROCKS", "ROOM", "SAVED", "SAYS", "SHARE",
    "SLEEP", "SNACK", "SO", "SOFT", "SPLASH", "SPOT", "STAR", "STARS", "STAY", "STEADY", "STEPS",
    "STILL", "SWAY", "TAIL", "TAP", "THAT", "THE", "THIS", "TILT", "TINY", "TO", "TOGETHER", "TOO",
    "TWO", "UP", "US", "WALK", "WANT", "WANTS", "WARM", "WARMUP", "WAS", "WE", "WEAR", "WINGS",
    "WITH", "WOBBLE", "YES", "YOU", "YOURS",
];

mod features;
mod network;

use features::{ENDINGS, GESTURES, MAX_CHOICES, PARAMETERS, START, features, root};
use network::Network;

static MODEL: &[u8] = include_bytes!("model.bin");

/// Compose a line one word at a time, then choose a gesture from the completed line.
///
/// Replaying an input always reproduces the same thought. Give a new visit a
/// different [`Input::variant`] to sample another possible response.
///
/// ```
/// use familiar_mind::{Context, Input, think};
///
/// let thought = think(Input {
///     context: Context::Walk,
///     temperament: 2,
///     stage: 1,
///     bond: 8,
///     variant: 12,
///     recall: true,
/// });
/// assert!(thought.text().is_ascii());
/// println!("{} {:?}", thought.text(), thought.gesture());
/// ```
pub fn think(input: Input) -> Thought {
    let grammar = &MODEL[PARAMETERS..];
    let mut cursor = offset(grammar, root(input));
    let mut sampler = Sampler {
        input,
        first: START,
        last: START,
    };
    let mut thought = Thought::EMPTY;
    while cursor >= ENDINGS.len() {
        let count = usize::from(grammar[cursor]);
        let edges = &grammar[cursor + 1..][..count * 3];
        let choice = sampler.choose(count, |i| usize::from(edges[3 * i]));
        let word = usize::from(edges[3 * choice]);
        cursor = offset(edges, 3 * choice + 1);
        thought.append(word, cursor);
        if sampler.first == START {
            sampler.first = word;
        }
        sampler.last = word;
    }
    let gestures = [
        Gesture::Wave,
        Gesture::Bounce,
        Gesture::Nuzzle,
        Gesture::Nod,
    ];
    thought.gesture = gestures[sampler.choose(GESTURES, |i| WORDS.len() + i)];
    thought
}

/// Sample a reply with up to three retries to avoid repeating the last
/// line. Each retry changes only the variant, keeping the event fixed.
pub fn respond(mut input: Input, last: Option<&Thought>) -> Thought {
    let mut reply = think(input);
    for _ in 0..3 {
        if last.is_none_or(|previous| previous.text() != reply.text()) {
            break;
        }
        input.variant = input.variant.wrapping_add(1);
        reply = think(input);
    }
    reply
}

/// Visit every allowed sentence for asset baking. Multiple scenes may share a line.
pub fn visit_sentences(mut visit: impl FnMut(&str)) {
    let grammar = &MODEL[PARAMETERS..];
    for index in 0..features::CONTEXTS * 2 {
        visit_node(
            grammar,
            offset(grammar, index * 2),
            Thought::EMPTY,
            &mut visit,
        );
    }
}

fn visit_node(grammar: &[u8], cursor: usize, prefix: Thought, visit: &mut impl FnMut(&str)) {
    if cursor < ENDINGS.len() {
        visit(prefix.text());
        return;
    }
    let count = usize::from(grammar[cursor]);
    for edge in grammar[cursor + 1..][..count * 3].as_chunks::<3>().0 {
        let mut line = prefix;
        let next = offset(edge, 1);
        line.append(usize::from(edge[0]), next);
        visit_node(grammar, next, line, visit);
    }
}

fn offset(bytes: &[u8], position: usize) -> usize {
    usize::from(u16::from_le_bytes([bytes[position], bytes[position + 1]]))
}

struct Sampler {
    input: Input,
    first: usize,
    last: usize,
}

impl Sampler {
    fn choose(&mut self, count: usize, token: impl Fn(usize) -> usize) -> usize {
        if count == 1 {
            return 0;
        }
        let network = Network(MODEL);
        let active = features(self.input, self.first, self.last);
        let mut scores = [0; MAX_CHOICES];
        let scores = &mut scores[..count];
        let total = network.distribution(active, scores, token);
        // Mix adjacent visit numbers before drawing from the distribution.
        self.input.variant = self.input.variant.wrapping_add(0x9e37_79b9);
        let mut bits = self.input.variant;
        bits = (bits ^ (bits >> 16)).wrapping_mul(0x7feb_352d);
        bits = (bits ^ (bits >> 15)).wrapping_mul(0x846c_a68b);
        let mut draw = ((bits ^ (bits >> 16)) % total as u32) as i32;
        for (index, weight) in scores.iter().enumerate() {
            draw -= weight;
            if draw < 0 {
                return index;
            }
        }
        unreachable!("positive weights span every draw")
    }
}
