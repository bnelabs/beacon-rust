use super::{PatternReview, rounded};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::ops::RangeInclusive;

pub const RECIPE: &str = "funding-isolation-forest-1.0.0";
const TREES: usize = 128;
const SAMPLE: usize = 128;
const MAX_DEPTH: usize = SAMPLE.ilog2() as usize;
const SEED: u64 = 0x6409_a82d_7b3e_5c11;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Review {
    pub recipe: String,
    pub trees: usize,
    pub patterns_per_tree: usize,
    pub alert_levels: Vec<f64>,
    pub scores: Vec<Score>,
}

impl Default for Review {
    fn default() -> Self {
        Self {
            recipe: RECIPE.into(),
            trees: TREES,
            patterns_per_tree: SAMPLE,
            alert_levels: Vec::new(),
            scores: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Score {
    pub day: NaiveDate,
    pub fit: usize,
    pub score: f64,
    pub alert: bool,
    /// Original score minus the score with one signal at its fitting median for all three days.
    pub signal_effects: Vec<f64>,
}

#[derive(Default, Serialize)]
pub struct Counts {
    pub scored: usize,
    pub forest_alerts: usize,
    pub pattern_alerts: usize,
    pub single_session_alerts: usize,
    pub first_forest_alert: Option<NaiveDate>,
    pub first_pattern_alert: Option<NaiveDate>,
    pub first_single_session_alert: Option<NaiveDate>,
}

impl Review {
    pub fn on(&self, day: NaiveDate) -> Option<&Score> {
        self.scores
            .binary_search_by_key(&day, |score| score.day)
            .ok()
            .map(|index| &self.scores[index])
    }

    pub(super) fn count(
        &self,
        patterns: &PatternReview,
        dates: RangeInclusive<NaiveDate>,
    ) -> Counts {
        let mut counts = Counts::default();
        for (forest, pattern) in self.scores.iter().zip(&patterns.scores) {
            if !dates.contains(&forest.day) {
                continue;
            }
            counts.scored += 1;
            if forest.alert {
                counts.forest_alerts += 1;
                counts.first_forest_alert.get_or_insert(forest.day);
            }
            if pattern.alert {
                counts.pattern_alerts += 1;
                counts.first_pattern_alert.get_or_insert(forest.day);
            }
            if pattern.single_day_alert {
                counts.single_session_alerts += 1;
                counts.first_single_session_alert.get_or_insert(forest.day);
            }
        }
        counts
    }
}

enum Node {
    Leaf(usize),
    Split {
        coordinate: usize,
        cut: f64,
        left: usize,
        right: usize,
    },
}

pub(super) struct Forest {
    nodes: Vec<Node>,
    roots: [usize; TREES],
    correction: [f64; SAMPLE + 1],
}

impl Forest {
    pub(super) fn fit(patterns: &[Vec<f64>]) -> Self {
        let mut correction = [0.0; SAMPLE + 1];
        let mut harmonic = 0.0;
        for (size, entry) in correction.iter_mut().enumerate().skip(2) {
            harmonic += 1.0 / (size - 1) as f64;
            *entry = 2.0 * harmonic - 2.0 * (size - 1) as f64 / size as f64;
        }
        let mut forest = Self {
            nodes: Vec::with_capacity(TREES * (2 * SAMPLE - 1)),
            roots: [0; TREES],
            correction,
        };
        let mut rng = Seeded(SEED);
        let mut indices: Vec<_> = (0..patterns.len()).collect();
        for index in 0..TREES {
            // Partial Fisher–Yates shuffle. Each tree samples without replacement.
            for start in 0..SAMPLE {
                indices.swap(start, start + rng.index(patterns.len() - start));
            }
            forest.roots[index] = forest.grow(patterns, &mut indices[..SAMPLE], 0, &mut rng);
        }
        forest
    }

    fn grow(
        &mut self,
        patterns: &[Vec<f64>],
        indices: &mut [usize],
        depth: usize,
        rng: &mut Seeded,
    ) -> usize {
        let node = self.nodes.len();
        self.nodes.push(Node::Leaf(indices.len()));
        if indices.len() <= 1 || depth == MAX_DEPTH {
            return node;
        }
        let Some((coordinate, cut)) = choose_cut(patterns, indices, rng) else {
            return node;
        };
        let (mut start, mut end) = (0, indices.len());
        while start < end {
            if patterns[indices[start]][coordinate] <= cut {
                start += 1;
            } else {
                end -= 1;
                indices.swap(start, end);
            }
        }
        let (lower, upper) = indices.split_at_mut(start);
        let left = self.grow(patterns, lower, depth + 1, rng);
        let right = self.grow(patterns, upper, depth + 1, rng);
        self.nodes[node] = Node::Split {
            coordinate,
            cut,
            left,
            right,
        };
        node
    }

    pub(super) fn score(&self, pattern: &[f64]) -> f64 {
        let average = self
            .roots
            .iter()
            .map(|&root| self.path(root, pattern))
            .sum::<f64>()
            / TREES as f64;
        rounded((-average / self.correction[SAMPLE]).exp2())
    }

    pub(super) fn signal_effects(&self, pattern: &[f64], signals: usize, score: f64) -> Vec<f64> {
        let mut changed = pattern.to_vec();
        (0..signals)
            .map(|signal| {
                for value in changed.iter_mut().skip(signal).step_by(signals) {
                    *value = 0.0;
                }
                let effect = rounded(score - self.score(&changed));
                changed.copy_from_slice(pattern);
                effect
            })
            .collect()
    }

    fn path(&self, mut node: usize, pattern: &[f64]) -> f64 {
        let mut depth = 0;
        loop {
            match self.nodes[node] {
                Node::Leaf(size) => return f64::from(depth) + self.correction[size],
                Node::Split {
                    coordinate,
                    cut,
                    left,
                    right,
                } => {
                    node = if pattern[coordinate] <= cut {
                        left
                    } else {
                        right
                    };
                    depth += 1;
                }
            }
        }
    }
}

fn choose_cut(patterns: &[Vec<f64>], indices: &[usize], rng: &mut Seeded) -> Option<(usize, f64)> {
    // Funding patterns have at most 18 coordinates. Draw without replacement so
    // constant coordinates do not bias the choice among the remaining coordinates.
    let mut choices = (1_u32 << patterns[0].len()) - 1;
    while choices != 0 {
        let mut remaining = choices;
        for _ in 0..rng.index(choices.count_ones() as usize) {
            remaining &= remaining - 1;
        }
        let coordinate = remaining.trailing_zeros() as usize;
        choices &= !(1 << coordinate);

        let first = patterns[indices[0]][coordinate];
        let (mut min, mut max) = (first, first);
        for &index in &indices[1..] {
            let value = patterns[index][coordinate];
            min = min.min(value);
            max = max.max(value);
        }
        if max > min {
            let cut = min + (max - min) * rng.unit();
            // Always leave at least one training example on either side.
            return Some((coordinate, cut.min(max.next_down())));
        }
    }
    None
}

/// SplitMix64 with a fixed seed keeps training replayable across platforms.
struct Seeded(u64);

impl Seeded {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        value ^ (value >> 31)
    }

    fn index(&mut self, count: usize) -> usize {
        (self.next() % count as u64) as usize
    }

    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1_u64 << 53) as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tied_points_get_the_same_score_and_explanation() {
        let model = Forest::fit(&vec![vec![0.0; 5]; SAMPLE]);
        assert_eq!(model.score(&[0.0; 5]), 0.5);
        assert_eq!(model.signal_effects(&[0.0; 5], 5, 0.5), vec![0.0; 5]);
    }

    #[test]
    fn isolates_an_unusual_combination_even_when_each_signal_is_common() {
        let patterns = (0..2 * SAMPLE)
            .map(|index| {
                let cluster = if index < SAMPLE { -10.0 } else { 10.0 };
                let variation = (index % 8) as f64 / 4.0;
                vec![cluster + variation, cluster - variation, 0.0]
            })
            .collect::<Vec<_>>();
        let model = Forest::fit(&patterns);
        let ordinary = [-9.0, -11.0, 0.0];
        let unusual = [-9.0, 9.0, 0.0];
        let score = model.score(&unusual);
        assert!(score > model.score(&ordinary));
        assert_eq!(model.signal_effects(&unusual, 3, score)[2], 0.0);
        assert_eq!(Forest::fit(&patterns).score(&unusual), score);
    }
}
