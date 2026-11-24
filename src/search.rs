use fuzzy_matcher::FuzzyMatcher;
use fuzzy_matcher::skim::SkimMatcherV2;

pub fn scores(query: &str, candidates: &[String]) -> Vec<Option<i64>> {
    let candidates = lowercased(candidates);
    let terms = terms(query);
    let literal_terms: Vec<bool> = terms
        .iter()
        .map(|term| candidates.iter().any(|candidate| candidate.contains(term)))
        .collect();
    let matcher = SkimMatcherV2::default();
    let rank_spread = candidates.len() as i64 + 1;

    candidates
        .iter()
        .enumerate()
        .map(|(position, candidate)| {
            let mut fuzzy_score = 0;
            for (term, literal) in terms.iter().zip(&literal_terms) {
                if *literal {
                    candidate.contains(term).then_some(())?;
                } else {
                    fuzzy_score += matcher.fuzzy_match(candidate, term)?;
                }
            }
            Some(fuzzy_score * rank_spread - position as i64)
        })
        .collect()
}

pub fn literal_matches(query: &str, candidates: &[String]) -> Vec<usize> {
    let terms = terms(query);
    lowercased(candidates)
        .iter()
        .enumerate()
        .filter(|(_, candidate)| terms.iter().all(|term| candidate.contains(term)))
        .map(|(position, _)| position)
        .collect()
}

fn terms(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

fn lowercased(candidates: &[String]) -> Vec<String> {
    candidates
        .iter()
        .map(|candidate| candidate.to_lowercase())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOSTS: [&str; 4] = [
        "web-01.dev.acme.internal",
        "api-01.dev.acme.internal",
        "api-01.prd.acme.internal",
        "garden",
    ];

    fn hosts() -> Vec<String> {
        HOSTS.iter().map(|host| host.to_string()).collect()
    }

    fn found(query: &str) -> Vec<&'static str> {
        let scores = scores(query, &hosts());
        let mut ranked: Vec<(i64, &str)> = scores
            .into_iter()
            .zip(HOSTS)
            .filter_map(|(score, host)| Some((score?, host)))
            .collect();
        ranked.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        ranked.into_iter().map(|(_, host)| host).collect()
    }

    #[test]
    fn every_word_has_to_match_in_any_order() {
        assert_eq!(found("dev api"), vec!["api-01.dev.acme.internal"]);
        assert_eq!(found("api dev"), vec!["api-01.dev.acme.internal"]);
    }

    #[test]
    fn a_word_found_literally_somewhere_filters_literally() {
        assert_eq!(
            found("prd"),
            vec!["api-01.prd.acme.internal"],
            "'prd' must not fuzzily match hosts that merely contain p, r and d"
        );
    }

    #[test]
    fn a_word_found_nowhere_falls_back_to_fuzzy_matching() {
        assert_eq!(found("gardn"), vec!["garden"]);
    }

    #[test]
    fn ignores_case() {
        assert_eq!(found("GARDEN"), vec!["garden"]);
    }

    #[test]
    fn keeps_the_original_order_among_equal_matches() {
        assert_eq!(
            found("dev"),
            vec!["web-01.dev.acme.internal", "api-01.dev.acme.internal"]
        );
        assert_eq!(found(""), HOSTS.to_vec());
    }

    #[test]
    fn literal_matches_need_every_word_in_the_candidate() {
        assert_eq!(literal_matches("dev api", &hosts()), vec![1]);
        assert_eq!(literal_matches("api", &hosts()), vec![1, 2]);
        assert!(literal_matches("gardn", &hosts()).is_empty());
    }
}
