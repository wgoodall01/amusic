//! How people search and sort: without caring about accents, capitals or punctuation.

/// Lowercase words, in plain letters and digits: "Dvořák: No. 9" is "dvorak no 9".
fn fold(text: &str) -> String {
    let plain = deunicode::deunicode(text).to_lowercase();
    let plain = plain.replace(['\'', '`'], "");
    let words = plain.split(|c: char| !c.is_ascii_alphanumeric());
    words
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Sorts text as people do, with No. 2 before No. 10.
pub fn sort_key(text: &str) -> String {
    let mut key = String::new();
    for word in fold(text).split(' ') {
        // Pads each number, even within a word: "bwv988"
        for part in word.split_inclusive(|c: char| !c.is_ascii_digit()) {
            let digits = part.trim_end_matches(|c: char| !c.is_ascii_digit());
            if !digits.is_empty() {
                key.push_str(&format!("{digits:0>8}"));
            }
            key.push_str(&part[digits.len()..]);
        }
        key.push(' ');
    }
    key
}

/// What someone is looking for. Each word has to begin some word of the text, and a number has to be
/// all of one, so that "symphony 1" doesn't find No. 10.
pub struct Query(Vec<String>);

impl Query {
    pub fn new(q: &str) -> Self {
        Self(fold(q).split_whitespace().map(String::from).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn all_in(&self, text: &str) -> bool {
        let text = fold(text);
        self.0.iter().all(|word| has(&text, word))
    }

    pub fn any_in(&self, text: &str) -> bool {
        let text = fold(text);
        self.0.iter().any(|word| has(&text, word))
    }
}

fn has(folded: &str, word: &str) -> bool {
    let number = word.bytes().all(|b| b.is_ascii_digit());
    folded.split(' ').any(|w| {
        if number {
            w == word
        } else {
            w.starts_with(word)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_what_people_type() {
        let finds = |q: &str, text: &str| Query::new(q).all_in(text);
        assert!(finds("dvorak", "Antonín Dvořák"));
        assert!(finds("DVOŘÁK ant", "Antonín Dvořák"));
        assert!(finds("don't", "Don’t Stop"));
        assert!(finds("k 387", "K. 387"));
        assert!(finds("", "anything"));
        assert!(finds("symphony 1", "Symphony No. 1"));
        assert!(!finds("symphony 1", "Symphony No. 10"));
        assert!(!finds("phony", "Symphony No. 1"));
        assert!(Query::new(" - ").is_empty());
    }

    #[test]
    fn sorts_as_people_do() {
        let mut names = [
            "Symphony No. 10",
            "“Sun”",
            "symphony no. 2",
            "Élégie",
            "Etude",
            "Dies",
        ];
        names.sort_by_key(|name| sort_key(name));
        let sorted = [
            "Dies",
            "Élégie",
            "Etude",
            "“Sun”",
            "symphony no. 2",
            "Symphony No. 10",
        ];
        assert_eq!(names, sorted);
    }
}
