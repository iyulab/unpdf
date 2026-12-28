//! Whether a line break between two Hangul syllables falls inside a word, read from the words
//! themselves.
//!
//! Korean puts spaces between words and may break a line at any syllable, so where the
//! producer leaves no space at the break -- a browser drops it from the page altogether, at
//! the end of a word as inside one -- the page says nothing by its shape. No specification or
//! reader decides it either: the readers that keep the lines never have to. Two things in the
//! text do decide it:
//!
//! - **What the next line starts with.** A particle is written onto the word before it
//!   (Korean orthography, article 41), and so is an ending. Neither ever starts a word.
//! - **What the page writes elsewhere.** The two halves joined begin a word that stands whole
//!   in the middle of another line.
//! - **What ends words.** Many syllables and endings (`적으로`, `도록`, `려`) are the end of a word
//!   hundreds of times for once that they are one. In a line that had no room for the next
//!   syllable they are taken for that.
//!
//! Neither settles every break. The rest keeps its space, as before.
//!
//! Measured on 2,700 paragraphs of 254 public Korean documents, broken at every 22nd and 37th
//! character and read a page at a time: of 4,151 breaks these two called inside a word 34 were
//! not (all of them compounds the page writes both ways), and they found 40 in 100 of those
//! that were. A particle was never wrong. With the ends of words, on text the lists were not drawn
//! from -- 1,872 breaks in answers to questions and 33,173 in news and reviews -- of 9,330 breaks called
//! inside a word 25 were not, and 37 to 45 in 100 were found where particles and endings alone found 23 to 29.

use super::layout::{is_hangul_char, TextSpan};

/// Particles that are no word of their own (`이`, also «this», is left out).
const PARTICLES: &[&str] = &[
    "가",
    "과",
    "까지",
    "는",
    "도",
    "라고",
    "라는",
    "로",
    "로서",
    "로써",
    "를",
    "부터",
    "에",
    "에게",
    "에게는",
    "에는",
    "에도",
    "에서",
    "에서는",
    "에서도",
    "와",
    "으로",
    "으로는",
    "으로서",
    "으로써",
    "은",
    "을",
    "의",
    "이나",
    "이라",
    "이라고",
    "이라는",
    "이며",
];

/// Endings, and the forms of the particle `이다`, that close a sentence. `다` by itself is one
/// only after a predicate (see [`takes_da`]).
const SENTENCE_ENDINGS: &[&str] = &[
    "니다",
    "습니다",
    "입니다",
    "이다",
    "었다",
    "았다",
    "였다",
    "요",
];

/// Syllables that end a word far more often than they are one: the last of a noun, an adverb or a
/// verb's stem. Those that also stand alone (`수`, `등`, `문`, `준`) are left out.
const LAST_SYLLABLES: &str = "\
    객격견결경고관교권규균급기긴께눔느능닌담던델득라락란람래램략량러럼려력련령례록론료루류률른름리린릴림립며무범변별봇부브서석션스습승식심써액야어업여용욱운울움율융음응익인임입작쟁적절접족존즈증지찰창처철체쳐축춘출충춰취츠측칙친켜태택터털템토트티포폼품풍학합항행헌험화환활황회획훈희히";

/// What ends a word after its first syllable or two: endings, and the last syllable of a noun with
/// its particle.
const WORD_ENDS: &str = "\
    거나 격적으로 격적인 견을 계가 계를 계의 계적으로 계적인 \
    고자 과를 급한 는지 능한 다고 다는 다며 도록 도록은 들과 \
    들에게 들의 들이 라며 량과 량을 량이 러한 려운 려하여 력과 \
    력을 력의 력이 련되는 련된 련하여 련한 례를 로운 롭게 료를 \
    료의 류를 률을 리고 리적으로 면서 므로 밀한 석한 성과 성에 \
    성을 성의 성이 속적으로 속적인 수한 술적 았고 았으며 양한 \
    어지는 어진 업과 업을 업의 업이 었고 었던 었으며 었지만 \
    여하고 여하는 여한 여할 였고 였던 였으며 였지만 영하고 \
    영하여 요한 용되는 용된 용하고 용하는 용하여 용한 용할 \
    울러 유하고 유하는 유한 으나 으며 의하는 의하여 이고 \
    자에게 자의 적으로 적이 적이고 적인 정적으로 정적인 제적 \
    제적으로 지만 진하고 질적인 처럼 체적으로 체적인 탕으로 \
    합적으로 화를 화에 화와 화하고 화하기 화하는 회를 획을";

/// As [`WORD_ENDS`], where a sentence closes after it.
const CLOSING_WORD_ENDS: &str = "\
    겠다 겠습니다 겼다 긴다 꼈다 는다 능하다 련됐다 련된다 \
    렸다 른다 린다 았습니다 었습니다 였습니다 요하다 용한다 \
    의하였다 의한다 정이다 졌다 진다 침이다 켰다 킨다 표한다 \
    혔다 획이다";

/// Whether `next` starts with the end of a word, by what is hardly ever a word itself.
///
/// This is weaker than [`starts_with_a_word_part`]: it holds for a line that had no room for more.
fn starts_with_a_word_end(next: &str) -> bool {
    let part = leading_hangul(next);
    let after = next[part.len()..].chars().next();
    let mut syllables = part.chars();
    if let (Some(one), None) = (syllables.next(), syllables.next()) {
        // `라.` and `사)` number an item.
        return LAST_SYLLABLES.contains(one) && !matches!(after, Some('.' | ')'));
    }
    let among = |words: &str| !part.is_empty() && words.split(' ').any(|word| word == part);
    after != Some(')')
        && (among(WORD_ENDS) || matches!(after, Some('.' | '?' | '!')) && among(CLOSING_WORD_ENDS))
}

/// Whether `next` starts with a particle or an ending, which is part of the word that ends
/// `prev`.
pub(crate) fn starts_with_a_word_part(prev: &str, next: &str) -> bool {
    let attaches = prev.chars().last().is_some_and(|c| {
        c.is_alphanumeric() || matches!(c, ')' | ']' | '」' | '』' | '’' | '”' | '%' | '℃')
    });
    if !attaches {
        return false;
    }
    let part = leading_hangul(next);
    let after = next[part.len()..].chars().next();
    if part == "다" {
        return after == Some('.') && prev.chars().last().is_some_and(takes_da);
    }
    if SENTENCE_ENDINGS.contains(&part) {
        return after.is_some_and(|c| matches!(c, '.' | '?' | '!'));
    }
    // `가.` and `가)` number an item.
    PARTICLES.contains(&part) && !(part == "가" && matches!(after, Some('.' | ')')))
}

/// Whether a predicate cut before its last `다` can end in this syllable: `했`, `있`, `없`, `않`
/// by their final consonants, and `한`, `된`, `는`, `이`, `니`. Other syllables end nouns at least as
/// often, and then `다.` numbers the item after `나.`.
fn takes_da(syllable: char) -> bool {
    // The final consonants ㄶ, ㅄ and ㅆ, by their place in a precomposed syllable.
    let last = (syllable as u32).wrapping_sub(0xAC00) % 28;
    is_hangul_char(syllable) && matches!(last, 6 | 18 | 20)
        || matches!(syllable, '한' | '된' | '는' | '이' | '니')
}

fn leading_hangul(text: &str) -> &str {
    let end = text.find(|c| !is_hangul_char(c)).unwrap_or(text.len());
    &text[..end]
}

fn trailing_hangul(text: &str) -> &str {
    let start = text
        .char_indices()
        .rev()
        .take_while(|&(_, c)| is_hangul_char(c))
        .last()
        .map_or(text.len(), |(i, _)| i);
    &text[start..]
}

/// The fewest syllables a word seen elsewhere must share with the two halves joined: two are
/// shared by chance.
const SHARED_SYLLABLES: usize = 3;

/// The Korean words of a page that stand whole: in the middle of a run, where no line break
/// can have cut them.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct KoreanWords(Vec<String>);

impl KoreanWords {
    pub(crate) fn of(spans: &[TextSpan]) -> Self {
        let mut words = Vec::new();
        for span in spans {
            let mut pieces = span
                .text
                .split(|c| !is_hangul_char(c))
                .filter(|piece| !piece.is_empty())
                .skip(usize::from(span.text.starts_with(is_hangul_char)))
                .peekable();
            while let Some(piece) = pieces.next() {
                if pieces.peek().is_some() || !span.text.ends_with(is_hangul_char) {
                    words.push(piece.to_string());
                }
            }
        }
        words.sort_unstable();
        words.dedup();
        Self(words)
    }

    /// Whether the break under `prev`, a line with no room for more, falls inside a word by any
    /// of what words say: a particle or an ending, the end of a word, or the word whole elsewhere.
    pub(crate) fn one_word(&self, prev: &str, next: &str) -> bool {
        starts_with_a_word_part(prev, next)
            || prev.ends_with(is_hangul_char) && starts_with_a_word_end(next)
            || self.go_on(prev, next)
    }

    /// Whether the page shows the word that ends `prev` going on in `next`: a word of the page
    /// starts with the two halves, past the first, and the page does not have the halves as
    /// two words.
    fn go_on(&self, prev: &str, next: &str) -> bool {
        let (head, tail) = (trailing_hangul(prev), leading_hangul(next));
        if head.is_empty() || tail.is_empty() || (self.has(head) && self.has(tail)) {
            return false;
        }
        let joined = format!("{head}{tail}");
        // The words closest to `joined` in order share the most of its start.
        let at = self.0.partition_point(|word| *word < joined);
        let shared = self.0[at.saturating_sub(1)..self.0.len().min(at + 1)]
            .iter()
            .map(|word| {
                word.chars()
                    .zip(joined.chars())
                    .take_while(|(a, b)| a == b)
                    .count()
            })
            .max()
            .unwrap_or(0);
        shared >= SHARED_SYLLABLES && shared > head.chars().count()
    }

    fn has(&self, word: &str) -> bool {
        self.0.binary_search_by(|w| w.as_str().cmp(word)).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(lines: &[&str]) -> KoreanWords {
        let spans: Vec<TextSpan> = lines
            .iter()
            .map(|l| TextSpan::new(l.to_string(), 0.0, 0.0, 10.0, "F".to_string()))
            .collect();
        KoreanWords::of(&spans)
    }

    #[test]
    fn a_particle_or_an_ending_is_part_of_the_word_above() {
        for (prev, next) in [
            ("현재의 기준금리", "를 유지한다"),
            ("농도가 10%", "를 넘으면"),
            ("산업안전보건법(이하 «법»)", "의 규정"),
            ("목적으로 한", "다. 다음"),
            ("서비스를 제공하였", "다."),
            ("서류를 제출하셔야 합", "니다."),
        ] {
            assert!(starts_with_a_word_part(prev, next), "{prev} / {next}");
        }
    }

    #[test]
    fn a_word_an_item_or_a_sentence_of_its_own_is_not() {
        for (prev, next) in [
            ("다음과 같", "이 조는 따로 선다"),
            ("준비 사항", "가. 장갑을 낀다"),
            ("준비를 한다.", "은 사용하지 않는다"),
            ("준비가", "다 되었다"),
            ("나. 정관 변경", "다. 그 계열회사의 임원"),
            ("수를 줄일", "수 있다"),
        ] {
            assert!(!starts_with_a_word_part(prev, next), "{prev} / {next}");
        }
    }

    #[test]
    fn the_end_of_a_word_is_told_from_a_word() {
        for next in [
            "적으로 점검",
            "려 한다",
            "린다.",
            "도록 한다",
            "성을 확인",
            "혔다.",
        ] {
            assert!(starts_with_a_word_end(next), "{next}");
        }
        for next in [
            "수 있다",
            "등 여러",
            "라. 다음",
            "사) 항목",
            "린다 씨",
            "점검한다",
            "A형",
            "",
        ] {
            assert!(!starts_with_a_word_end(next), "{next}");
        }
    }

    #[test]
    fn a_word_the_page_writes_whole_elsewhere_goes_on() {
        let page = words(&["이 경우 금융위원회는 예비인가 여부를 정한다"]);
        assert!(page.go_on("신청은 금융", "위원회에 한다"));
        assert!(page.go_on("신청은 금융위", "원회에 한다"));
        assert!(!page.go_on("신청은 보험", "위원회에 한다"));
    }

    #[test]
    fn halves_the_page_has_as_two_words_stay_two() {
        let page = words(&["이 경우 금융위원회는 금융 위원회 를 둔다"]);
        assert!(!page.go_on("신청은 금융", "위원회 에 한다"));
    }

    /// The first and the last word of a run may be the halves of a broken one.
    #[test]
    fn a_word_at_the_edge_of_a_run_is_no_evidence() {
        let page = words(&["금융위원회는 여부를 금융위원회는"]);
        assert!(!page.go_on("신청은 금융", "위원회에 한다"));
    }
}
