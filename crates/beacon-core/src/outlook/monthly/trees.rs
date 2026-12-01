use super::super::median;

pub(super) const ROUNDS: usize = 24;
const SHRINK: f64 = 0.12;
const DEPTH: u8 = 2;
const LEAF: usize = 8;

pub(super) fn forecast(examples: &[(&[f64], f64)], signals: &[f64]) -> (f64, Vec<u32>) {
    let middle = median(examples.iter().map(|(_, value)| *value).collect());
    let rows: Vec<_> = (0..examples.len()).collect();
    let mut estimates = vec![middle; examples.len()];
    let mut next = middle;
    let mut splits = vec![0; signals.len()];
    for _ in 0..ROUNDS {
        let errors: Vec<_> = examples
            .iter()
            .zip(&estimates)
            .map(|((_, value), estimate)| value - estimate)
            .collect();
        let signs: Vec<_> = errors
            .iter()
            .map(|error| i32::from(*error > 0.0) - i32::from(*error < 0.0))
            .collect();
        let fitted = Tree::fit(examples, &errors, &signs, &rows, DEPTH, &mut splits);
        for (estimate, (features, _)) in estimates.iter_mut().zip(examples) {
            *estimate += SHRINK * fitted.predict(features);
        }
        next += SHRINK * fitted.predict(signals);
    }
    (next, splits)
}

enum Tree {
    Leaf(f64),
    Split {
        feature: usize,
        threshold: f64,
        left: Box<Tree>,
        right: Box<Tree>,
    },
}

impl Tree {
    fn fit(
        examples: &[(&[f64], f64)],
        residuals: &[f64],
        signs: &[i32],
        rows: &[usize],
        depth: u8,
        splits: &mut [u32],
    ) -> Self {
        if depth == 0 || rows.len() < 2 * LEAF {
            return Self::leaf(residuals, rows);
        }
        let Some((feature, threshold)) = split(examples, signs, rows, splits.len()) else {
            return Self::leaf(residuals, rows);
        };
        splits[feature] += 1;
        let (left, right): (Vec<_>, Vec<_>) = rows
            .iter()
            .copied()
            .partition(|&row| examples[row].0[feature] <= threshold);
        Self::Split {
            feature,
            threshold,
            left: Box::new(Self::fit(
                examples,
                residuals,
                signs,
                &left,
                depth - 1,
                splits,
            )),
            right: Box::new(Self::fit(
                examples,
                residuals,
                signs,
                &right,
                depth - 1,
                splits,
            )),
        }
    }

    fn leaf(residuals: &[f64], rows: &[usize]) -> Self {
        Self::Leaf(median(rows.iter().map(|&row| residuals[row]).collect()))
    }

    fn predict(&self, features: &[f64]) -> f64 {
        match self {
            Self::Leaf(value) => *value,
            Self::Split {
                feature,
                threshold,
                left,
                right,
            } => {
                if features[*feature] <= *threshold {
                    left.predict(features)
                } else {
                    right.predict(features)
                }
            }
        }
    }
}

fn split(
    examples: &[(&[f64], f64)],
    signs: &[i32],
    rows: &[usize],
    features: usize,
) -> Option<(usize, f64)> {
    let total: i32 = rows.iter().map(|&row| signs[row]).sum();
    let mut score = squared_mean(total, rows.len());
    let mut best = None;
    for feature in 0..features {
        let mut ordered = rows.to_vec();
        ordered.sort_unstable_by(|&left, &right| {
            examples[left].0[feature]
                .total_cmp(&examples[right].0[feature])
                .then(left.cmp(&right))
        });
        let mut left_sum = 0;
        for (index, pair) in ordered.windows(2).enumerate() {
            let left_count = index + 1;
            let right_count = ordered.len() - left_count;
            left_sum += signs[pair[0]];
            let threshold = examples[pair[0]].0[feature];
            if left_count < LEAF || right_count < LEAF || threshold == examples[pair[1]].0[feature]
            {
                continue;
            }
            let improvement =
                squared_mean(left_sum, left_count) + squared_mean(total - left_sum, right_count);
            if improvement > score + 1e-12 {
                score = improvement;
                best = Some((feature, threshold));
            }
        }
    }
    best
}

fn squared_mean(sum: i32, count: usize) -> f64 {
    f64::from(sum).powi(2) / count as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trees_learn_an_interaction_between_inputs() {
        let patterns = [[0.0, 0.0], [0.0, 1.0], [1.0, 0.0], [1.0, 1.0]];
        let mut examples = Vec::new();
        for pattern in &patterns {
            let outcome = if *pattern == [1.0, 1.0] { 10.0 } else { 0.0 };
            examples.extend((0..16).map(|_| (pattern.as_slice(), outcome)));
        }
        for pattern in &patterns[..3] {
            assert_eq!(forecast(&examples, pattern).0, 0.0);
        }
        let (value, splits) = forecast(&examples, &patterns[3]);
        assert!(value > 9.0 && value < 10.0);
        assert!(splits.iter().all(|&count| count == ROUNDS as u32));
    }
}
