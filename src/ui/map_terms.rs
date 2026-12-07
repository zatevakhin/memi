//! Label terms of the map read (design D3): the words of each row's summary, topics and entity
//! keys, shown unstemmed, kept when at least two returned rows have them.

use std::collections::HashMap;

use base64::{Engine as _, engine::general_purpose::STANDARD};

use crate::text::{extract_keywords, stem_keywords};

const MIN_CHARS: usize = 3;
const MAX_CHARS: usize = 32;
const MAX_TERMS_PER_ROW: usize = 16;
const SUMMARY_WEIGHT: u32 = 1;
const TOPIC_WEIGHT: u32 = 2;
const ENTITY_WEIGHT: u32 = 2;

/// The text a row's terms come from, copied by the store read.
#[derive(Default)]
pub(super) struct RowText {
    pub summary: String,
    pub topics: Vec<String>,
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

fn words(text: &str) -> Vec<(String, String)> {
    let (keywords, language) = extract_keywords(text);
    let keywords: Vec<_> = keywords
        .into_iter()
        .filter(|word| {
            let length = word.chars().count();
            (MIN_CHARS..=MAX_CHARS).contains(&length) && !word.chars().all(char::is_numeric)
        })
        .collect();
    stem_keywords(&keywords, &language)
        .into_iter()
        .zip(keywords)
        .collect()
}

fn entity_key(entity: &str) -> Option<String> {
    let key = entity.split_once(':').map_or(entity, |(_, key)| key);
    let key = key.to_lowercase();
    (!key.is_empty() && key.chars().count() <= MAX_CHARS).then_some(key)
}

/// Up to 16 distinct terms in the order topics, entities, summary words. A term's weight adds 2
/// for a topic, 2 for an entity and 1 for the summary that has it (one source counts once).
fn row_terms(row: &RowText) -> Vec<Found> {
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
        row.topics.iter().flat_map(|topic| words(topic)).collect(),
        TOPIC_WEIGHT,
    );
    add(
        row.entities
            .iter()
            .filter_map(|entity| entity_key(entity))
            .map(|key| (key.clone(), key))
            .collect(),
        ENTITY_WEIGHT,
    );
    add(words(&row.summary), SUMMARY_WEIGHT);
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

pub(super) fn build(rows: &[RowText]) -> Terms {
    let per_row: Vec<Vec<Found>> = rows.iter().map(row_terms).collect();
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
                y.cmp(x)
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

    fn text(summary: &str, topics: &[&str], entities: &[&str]) -> RowText {
        RowText {
            summary: summary.into(),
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
            text(&summary, &["scheduling"], &["host:node1"]),
            text(&summary, &["scheduling"], &["host:node1"]),
        ];
        let terms = build(&rows);
        let row = terms_of(&terms, 0);
        let mut distinct = row.clone();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(distinct.len(), 16);
        assert!(row.contains(&"scheduling") && row.contains(&"node1"));
    }

    #[test]
    fn weights_repeat_the_id() {
        let rows = [
            text("scheduler notes", &["scheduler"], &["repo:webapp"]),
            text("scheduler notes", &[], &[]),
        ];
        let terms = build(&rows);
        let count = |row, word| terms_of(&terms, row).iter().filter(|&&w| w == word).count();
        // The topic (2) and the summary (1) give `scheduler` weight 3.
        assert_eq!(count(0, "scheduler"), 3);
        assert_eq!(count(1, "scheduler"), 1);
    }

    #[test]
    fn entity_keys_are_lowercased_and_never_stemmed() {
        assert_eq!(entity_key("host:Node1").as_deref(), Some("node1"));
        assert_eq!(entity_key("legacy Name").as_deref(), Some("legacy name"));
        assert_eq!(entity_key(&format!("repo:{}", "k".repeat(33))), None);
        let rows = [
            text("", &[], &["repo:Webapps"]),
            text("", &[], &["repo:webapps"]),
        ];
        assert_eq!(build(&rows).terms, ["webapps"]);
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
                    summary: format!(
                        "the {} of the {} needs a review of {} deployments before concept{i}",
                        words[i % 8],
                        words[(i / 8) % 8],
                        words[(i / 64) % 8]
                    ),
                    topics: vec![words[i % 8].into(), words[(i / 3) % 8].into()],
                    entities: vec![format!("repo:webapp{}", i % 50), "host:node1".into()],
                })
                .collect();
            let started = Instant::now();
            let terms = build(&rows);
            eprintln!(
                "terms step for {count} rows: {:?}, {} terms, {} bytes",
                started.elapsed(),
                terms.terms.len(),
                terms.row_terms_u32le.len() + terms.row_term_starts_u32le.len()
            );
        }
    }
}
