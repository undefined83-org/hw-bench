/// The value `p` percent of a sorted list stay at or under.
pub fn percentile(sorted: &[f64], p: f64) -> f64 {
    let last = sorted.len().saturating_sub(1);
    sorted.get((p / 100.0 * last as f64).round() as usize).copied().unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::percentile;

    #[test]
    fn percentiles() {
        let v: Vec<f64> = (1..=101).map(f64::from).collect();
        assert_eq!([percentile(&v, 0.0), percentile(&v, 50.0), percentile(&v, 99.0), percentile(&v, 100.0)], [1.0, 51.0, 100.0, 101.0]);
        assert_eq!(percentile(&[], 50.0), 0.0);
        assert_eq!(percentile(&[7.0], 99.0), 7.0);
    }
}
