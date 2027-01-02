pub fn to_celsius(fahrenheit: f64) -> f64 {
    (fahrenheit - 32.0) * 5.0 / 9.0
}

pub fn parse_reading(line: &str) -> Option<(String, f64)> {
    let (station, value) = line.split_once(';')?;
    let value = value.trim().parse::<f64>().ok()?;
    if station.is_empty() || !value.is_finite() {
        return None;
    }
    Some((station.trim().to_string(), value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_known_temperatures() {
        let cases = [(32.0, 0.0), (212.0, 100.0), (-40.0, -40.0)];
        for (input, expected) in cases {
            let actual = to_celsius(input);
            let error = (actual - expected).abs();
            assert!(error < 1e-9, "{input}: {actual} is not {expected}");
        }
    }
}
