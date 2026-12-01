//! Training-only sparse `AdaGrad` softmax over packed rows.
use ks_cast::To as _;
use std::collections::HashMap;

use crate::{ACTIONS, LOG_LOSS_PROBABILITY_FLOOR};

/// Rows of named features as indices into a vocabulary; features outside it are left out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Packed {
    pub offsets: Vec<u64>,
    pub indices: Vec<u32>,
    pub values: Vec<f64>,
    pub labels: Vec<u8>,
    pub importance: Vec<f64>,
}

impl Packed {
    pub fn build<'a>(rows: impl IntoIterator<Item = (&'a [(String, f64)], u8, f64)>, names: &[String]) -> Result<Packed, String> {
        let vocabulary: HashMap<&str, u32> = names.iter().enumerate().map(|(index, name)| (name.as_str(), index.to::<u32>())).collect();
        let mut result = Packed { offsets: vec![0], ..Packed::default() };
        for (features, label, importance) in rows {
            if usize::from(label) >= ACTIONS || !importance.is_finite() || importance <= 0.0 {
                return Err("invalid training target or importance".to_owned());
            }
            for (name, value) in features {
                if !value.is_finite() {
                    return Err("non-finite feature".to_owned());
                }
                if let Some(index) = vocabulary.get(name.as_str()) {
                    result.indices.push(*index);
                    result.values.push(*value);
                }
            }
            result.offsets.push(result.indices.len().to::<u64>());
            result.labels.push(label);
            result.importance.push(importance);
        }
        Ok(result)
    }

    #[must_use]
    pub fn rows(&self) -> usize {
        self.labels.len()
    }
}

fn probabilities(data: &Packed, row: usize, weights: &[f64], p: &mut [f64; ACTIONS]) {
    *p = [0.0; ACTIONS];
    let start = data.offsets[row].to::<usize>();
    let end = data.offsets[row + 1].to::<usize>();
    for (&index, &value) in data.indices[start..end].iter().zip(&data.values[start..end]) {
        let base = index.to::<usize>() * ACTIONS;
        let row_weights = &weights[base..base + ACTIONS];
        for (slot, &weight) in p.iter_mut().zip(row_weights) {
            *slot += weight * value;
        }
    }
    let mut maximum = p[0];
    for value in &p[1..] {
        if *value > maximum {
            maximum = *value;
        }
    }
    let mut total = 0.0;
    for value in p.iter_mut() {
        *value = (*value - maximum).exp();
        total += *value;
    }
    for value in p.iter_mut() {
        *value /= total;
    }
}

/// One pass over the rows in order: each row's gradient moves the weights before the next row is read.
pub fn epoch(data: &Packed, weights: &mut [f64], accumulators: &mut [f64], rate: f64) {
    let mut p = [0.0; ACTIONS];
    for row in 0..data.rows() {
        probabilities(data, row, weights, &mut p);
        let label = usize::from(data.labels[row]);
        let importance = data.importance[row];
        let mut row_grad = [0.0_f64; ACTIONS];
        for (k, (&probability, slot)) in p.iter().zip(&mut row_grad).enumerate() {
            let target = if k == label { 1.0 } else { 0.0 };
            *slot = importance * (probability - target);
        }
        let start = data.offsets[row].to::<usize>();
        let end = data.offsets[row + 1].to::<usize>();
        for (&index, &value) in data.indices[start..end].iter().zip(&data.values[start..end]) {
            let base = index.to::<usize>() * ACTIONS;
            let w_slice = &mut weights[base..base + ACTIONS];
            let a_slice = &mut accumulators[base..base + ACTIONS];
            for k in 0..ACTIONS {
                let gradient = row_grad[k] * value;
                a_slice[k] += gradient * gradient;
                w_slice[k] -= rate * gradient / a_slice[k].sqrt();
            }
        }
    }
}

const PARALLEL_PREDICT_MIN_ROWS: usize = 16_384;
const PARALLEL_PREDICT_MAX_THREADS: usize = 4;

#[must_use]
pub fn predict(data: &Packed, weights: &[f64]) -> Vec<f64> {
    let rows = data.rows();
    let mut output = vec![0.0; rows * ACTIONS];
    let threads = if rows >= PARALLEL_PREDICT_MIN_ROWS {
        std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get).min(PARALLEL_PREDICT_MAX_THREADS)
    } else {
        1
    };
    if threads <= 1 {
        for (row, dest) in output.as_chunks_mut::<ACTIONS>().0.iter_mut().enumerate() {
            probabilities(data, row, weights, dest);
        }
        return output;
    }
    let rows_per_chunk = rows.div_ceil(threads);
    std::thread::scope(|scope| {
        for (chunk_idx, slice) in output.chunks_mut(rows_per_chunk * ACTIONS).enumerate() {
            let start_row = chunk_idx * rows_per_chunk;
            scope.spawn(move || {
                for (offset, dest) in slice.as_chunks_mut::<ACTIONS>().0.iter_mut().enumerate() {
                    probabilities(data, start_row + offset, weights, dest);
                }
            });
        }
    });
    output
}

/// The importance-weighted log loss of `predictions` on `data`, summed over its rows.
#[must_use]
pub fn log_loss(predictions: &[f64], data: &Packed) -> f64 {
    ks_lang::py_sum(
        data.labels
            .iter()
            .enumerate()
            .map(|(row, label)| -data.importance[row] * predictions[row * ACTIONS + usize::from(*label)].max(LOG_LOSS_PROBABILITY_FLOOR).ln()),
    )
}

/// Stream frame-presence mass with constant summation state per feature: each frame contributes its sample weight once,
/// independently of feature magnitude or class importance.
#[derive(Default)]
pub struct FeatureMass {
    pub values: HashMap<String, f64>,
    errors: HashMap<String, f64>,
}

impl FeatureMass {
    pub fn add<'a>(&mut self, features: impl IntoIterator<Item = &'a str>, sample_weight: f64) -> Result<(), String> {
        if !sample_weight.is_finite() || sample_weight <= 0.0 {
            return Err("feature sample weight must be positive and finite".to_owned());
        }
        for name in features {
            if let Some(previous) = self.values.get_mut(name) {
                let error = self.errors.get_mut(name).expect("values and errors stay in sync");
                let increment = sample_weight - *error;
                let total = *previous + increment;
                if !total.is_finite() {
                    return Err("feature mass overflow".to_owned());
                }
                *error = (total - *previous) - increment;
                *previous = total;
            } else {
                let key = name.to_owned();
                self.errors.insert(key.clone(), 0.0);
                self.values.insert(key, sample_weight);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use super::*;

    #[test]
    fn parallel_predict_matches_scalar_probabilities_bit_for_bit() {
        let rows = PARALLEL_PREDICT_MIN_ROWS + 37;
        let weights = [0.25, -0.5, 0.75, 0.1, -0.3, 0.8, -0.2, 0.4];
        let mut data = Packed { offsets: Vec::with_capacity(rows + 1), indices: Vec::with_capacity(rows * 2), values: Vec::with_capacity(rows * 2), labels: Vec::with_capacity(rows), importance: Vec::with_capacity(rows) };
        data.offsets.push(0);
        for row in 0..rows {
            let v0 = ((row % 11).to::<f64>()) * 0.1;
            let v1 = ((row % 7).to::<f64>()) * -0.15;
            data.indices.extend_from_slice(&[0, 1]);
            data.values.extend_from_slice(&[v0, v1]);
            data.offsets.push(data.indices.len().to::<u64>());
            data.labels.push((row % ACTIONS).to::<u8>());
            data.importance.push(1.0);
        }
        let parallel = predict(&data, &weights);
        let mut expected = [0.0; ACTIONS];
        for (row, actual) in parallel.as_chunks::<ACTIONS>().0.iter().enumerate() {
            probabilities(&data, row, &weights, &mut expected);
            assert_eq!(actual, &expected, "row {row}");
        }
        assert!(log_loss(&parallel, &data).is_finite());
    }
}
