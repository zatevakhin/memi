//! Label terms of the map read (design D3): the words people wrote or read of each row, that is its
//! title and text values, its topics and the names of its entities, shown unstemmed, kept when at
//! least two returned rows have them. Field names, accepted values and keys are no such words.

use std::collections::{HashMap, HashSet};

use base64::{Engine as _, engine::general_purpose::STANDARD};

use crate::text::{extract_keywords, stem_keywords};

const MIN_CHARS: usize = 3;
const MAX_CHARS: usize = 32;
const MAX_TERMS_PER_ROW: usize = 16;
const TEXT_WEIGHT: u32 = 1;
const TOPIC_WEIGHT: u32 = 2;
const ENTITY_WEIGHT: u32 = 2;

/// The text a row's terms come from, copied by the store read.
#[derive(Default)]
pub(super) struct RowText {
    pub text: String,
    pub topics: Vec<String>,
    /// Names, as written.
    pub entities: Vec<String>,
}

pub(super) struct Terms {
    pub terms: Vec<String>,
    pub row_terms_u32le: String,
    pub row_term_starts_u32le: String,
}

/// One term of one row: its stem, written form and weight.
struct Found {
    stem: String,
    surface: String,
    weight: u32,
}

/// Identifiers, dates, versions and options say nothing about a region.
fn telling(word: &str) -> bool {
    (MIN_CHARS..=MAX_CHARS).contains(&word.chars().count())
        && word
            .split('-')
            .all(|part| !part.is_empty() && part.chars().all(char::is_alphabetic))
}

fn words(text: &str, keys: &HashSet<String>) -> Vec<(String, String)> {
    // An address is not read as words, nor is the piece of one before a cut.
    let text: Vec<_> = text
        .split_whitespace()
        .filter(|word| !word.contains("://") && !word.ends_with('…'))
        .collect();
    let (keywords, language) = extract_keywords(&text.join(" "));
    let keywords: Vec<_> = keywords
        .into_iter()
        // A plain word stays, though somebody made it the key of an entity.
        .filter(|word| telling(word) && !(word.contains('-') && keys.contains(word)))
        .collect();
    stem_keywords(&keywords, &language)
        .into_iter()
        .zip(keywords)
        .collect()
}

/// The whole name, never stemmed.
fn entity_name(name: &str, keys: &HashSet<String>) -> Option<(String, String)> {
    let name = name.trim();
    let folded = name.to_lowercase();
    let words = name.contains(char::is_whitespace) && name.chars().any(char::is_alphabetic);
    let length = name.chars().count();
    ((MIN_CHARS..=MAX_CHARS).contains(&length)
        && (words || telling(&folded) && !(folded.contains('-') && keys.contains(&folded))))
    .then(|| (folded, name.to_owned()))
}

/// Up to 16 distinct terms in the order topics, entities, words of the text. A term's weight adds 2
/// for a topic, 2 for an entity and 1 for the text that has it (one source counts once).
fn row_terms(row: &RowText, keys: &HashSet<String>) -> Vec<Found> {
    let mut found: Vec<Found> = Vec::new();
    let mut add = |source: Vec<(String, String)>, weight: u32| {
        let mut seen: Vec<String> = Vec::new();
        for (stem, surface) in source {
            if seen.contains(&stem) {
                continue;
            }
            seen.push(stem.clone());
            if let Some(term) = found.iter_mut().find(|term| term.stem == stem) {
                term.weight += weight;
            } else if found.len() < MAX_TERMS_PER_ROW {
                found.push(Found {
                    stem,
                    surface,
                    weight,
                });
            }
        }
    };
    add(
        row.topics
            .iter()
            .flat_map(|topic| words(topic, keys))
            .collect(),
        TOPIC_WEIGHT,
    );
    add(
        row.entities
            .iter()
            .filter_map(|name| entity_name(name, keys))
            .collect(),
        ENTITY_WEIGHT,
    );
    add(words(&row.text, keys), TEXT_WEIGHT);
    found
}

fn encode(values: &[u32]) -> String {
    STANDARD.encode(
        values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect::<Vec<_>>(),
    )
}

pub(super) fn build(rows: &[RowText], keys: &HashSet<String>) -> Terms {
    let per_row: Vec<Vec<Found>> = rows.iter().map(|row| row_terms(row, keys)).collect();
    let mut rows_with: HashMap<&str, usize> = HashMap::new();
    let mut forms: HashMap<&str, HashMap<&str, usize>> = HashMap::new();
    for term in per_row.iter().flatten() {
        *rows_with.entry(&term.stem).or_default() += 1;
        *forms
            .entry(&term.stem)
            .or_default()
            .entry(&term.surface)
            .or_default() += 1;
    }
    let mut stems: Vec<&str> = rows_with
        .iter()
        .filter(|&(_, &count)| count >= 2)
        .map(|(&stem, _)| stem)
        .collect();
    stems.sort_unstable();
    let ids: HashMap<&str, u32> = stems
        .iter()
        .enumerate()
        .map(|(id, &stem)| (stem, id as u32))
        .collect();
    let terms = stems
        .iter()
        .map(|stem| {
            let mut forms: Vec<_> = forms[stem].iter().collect();
            forms.sort_unstable_by(|(a, x), (b, y)| {
                // A name keeps its capitals: words of a text have lost theirs.
                let written = |form: &str| form.chars().any(char::is_uppercase);
                written(b)
                    .cmp(&written(a))
                    .then(y.cmp(x))
                    .then(a.chars().count().cmp(&b.chars().count()))
                    .then(a.cmp(b))
            });
            forms[0].0.to_string()
        })
        .collect();
    let mut row_terms = Vec::new();
    let mut starts = Vec::new();
    if !rows.is_empty() {
        starts.push(0);
        for row in &per_row {
            for term in row {
                if let Some(&id) = ids.get(term.stem.as_str()) {
                    row_terms.extend(std::iter::repeat_n(id, term.weight as usize));
                }
            }
            starts.push(row_terms.len() as u32);
        }
    }
    Terms {
        terms,
        row_terms_u32le: encode(&row_terms),
        row_term_starts_u32le: encode(&starts),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build(rows: &[RowText]) -> Terms {
        super::build(
            rows,
            &HashSet::from(["node-1".into(), "quiet-coach".into()]),
        )
    }

    fn text(text: &str, topics: &[&str], entities: &[&str]) -> RowText {
        RowText {
            text: text.into(),
            topics: topics.iter().map(|s| s.to_string()).collect(),
            entities: entities.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn decoded(encoded: &str) -> Vec<u32> {
        STANDARD
            .decode(encoded)
            .unwrap()
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&word| u32::from_le_bytes(word))
            .collect()
    }

    fn terms_of(terms: &Terms, row: usize) -> Vec<&str> {
        let starts = decoded(&terms.row_term_starts_u32le);
        let ids = decoded(&terms.row_terms_u32le);
        ids[starts[row] as usize..starts[row + 1] as usize]
            .iter()
            .map(|&id| terms.terms[id as usize].as_str())
            .collect()
    }

    #[test]
    fn surface_form_is_the_most_frequent_written_form() {
        let rows = [
            text("deployments scheduling", &[], &[]),
            text("deployments rollout", &[], &[]),
            text("deployment rollout", &[], &[]),
        ];
        let terms = build(&rows);
        assert!(terms.terms.contains(&"deployments".to_string()));
        assert!(!terms.terms.contains(&"deployment".to_string()));
        assert!(!terms.terms.contains(&"deploy".to_string()));
        // A tie goes to the shorter form.
        let rows = [text("deployments", &[], &[]), text("deployment", &[], &[])];
        assert_eq!(build(&rows).terms, ["deployment"]);
    }

    #[test]
    fn a_row_keeps_at_most_sixteen_terms_topics_first() {
        let summary = (0..30)
            .map(|n| format!("word{}", (b'a' + n) as char))
            .collect::<Vec<_>>()
            .join(" ");
        let rows = [
            text(&summary, &["scheduling"], &["Node One"]),
            text(&summary, &["scheduling"], &["Node One"]),
        ];
        let terms = build(&rows);
        let row = terms_of(&terms, 0);
        let mut distinct = row.clone();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(distinct.len(), 16);
        assert!(row.contains(&"scheduling") && row.contains(&"Node One"));
    }

    #[test]
    fn weights_repeat_the_id() {
        let rows = [
            text("scheduler notes", &["scheduler"], &["Web App"]),
            text("scheduler notes", &[], &[]),
        ];
        let terms = build(&rows);
        let count = |row, word| terms_of(&terms, row).iter().filter(|&&w| w == word).count();
        // The topic (2) and the summary (1) give `scheduler` weight 3.
        assert_eq!(count(0, "scheduler"), 3);
        assert_eq!(count(1, "scheduler"), 1);
    }

    #[test]
    fn names_stay_as_written_and_what_nobody_reads_is_left_out() {
        let rows = [
            text(
                "quiet-coach noted_by done 3b9f1 --draft rowing https://rowing.example/b clu…",
                &[],
                &["Webapps", "node-1"],
            ),
            text(
                "quiet-coach noted_by v2 3b9f1 --draft rowing https://rowing.example/a clu…",
                &[],
                &["Webapps", "node-1"],
            ),
            text("", &[], &["Quiet Coach"]),
            text("", &[], &["quiet coach"]),
        ];
        assert_eq!(build(&rows).terms, ["Quiet Coach", "rowing", "Webapps"]);
    }

    #[test]
    fn no_rows_and_one_row_have_no_terms() {
        let empty = build(&[]);
        assert!(empty.terms.is_empty());
        assert!(empty.row_terms_u32le.is_empty() && empty.row_term_starts_u32le.is_empty());
        let one = build(&[text("scheduling notes", &["scheduling"], &[])]);
        assert!(one.terms.is_empty());
        assert_eq!(decoded(&one.row_term_starts_u32le), [0, 0]);
    }
}

#[cfg(test)]
mod perf {
    use std::time::Instant;

    use super::*;

    /// Design D10: the terms step at 10 000 rows (and `MEMI_PERF_COUNT`), budget 1 s and 5 s.
    #[test]
    #[ignore = "times the terms step on 10,000 and more rows"]
    fn terms_step_on_10k_rows() {
        let words = [
            "scheduler",
            "billing",
            "cluster",
            "rollout",
            "invoice",
            "gateway",
            "storage",
            "network",
        ];
        let mut counts = vec![10_000];
        counts.extend(
            std::env::var("MEMI_PERF_COUNT")
                .ok()
                .and_then(|value| value.parse::<usize>().ok()),
        );
        for count in counts {
            let rows: Vec<_> = (0..count)
                .map(|i| RowText {
                    text: format!(
                        "the {} of the {} needs a review of {} deployments before concept{i}",
                        words[i % 8],
                        words[(i / 8) % 8],
                        words[(i / 64) % 8]
                    ),
                    topics: vec![words[i % 8].into(), words[(i / 3) % 8].into()],
                    entities: vec![format!("Web App {}", i % 50), "Node One".into()],
                })
                .collect();
            let started = Instant::now();
            let terms = build(&rows, &HashSet::new());
            eprintln!(
                "terms step for {count} rows: {:?}, {} terms, {} bytes",
                started.elapsed(),
                terms.terms.len(),
                terms.row_terms_u32le.len() + terms.row_term_starts_u32le.len()
            );
        }
    }
}
