use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WeatherLocation {
    pub city: String,
    pub latitude: f64,
    pub longitude: f64,
}

#[derive(Clone, Serialize)]
pub struct WeatherSnapshot {
    pub city: String,
    pub weather_code: i32,
    pub cloud_cover: u8,
    pub temperature_c: Option<f64>,
    pub sunrise: Option<String>,
    pub sunset: Option<String>,
    pub observed_at: Option<String>,
    pub source: String,
}

pub fn round_coordinate(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

pub fn valid_coordinates(latitude: f64, longitude: f64) -> bool {
    latitude.is_finite()
        && (-90.0..=90.0).contains(&latitude)
        && longitude.is_finite()
        && (-180.0..=180.0).contains(&longitude)
}

/// Validates a place chosen in the UI (a search result or typed coordinates) before saving it.
pub fn checked_location(
    city: &str,
    latitude: f64,
    longitude: f64,
) -> Result<WeatherLocation, String> {
    let city = city.trim();
    if city.is_empty() || city.chars().count() > 160 || city.chars().any(char::is_control) {
        return Err("Nome do local inválido.".into());
    }
    if !valid_coordinates(latitude, longitude) {
        return Err(
            "Coordenadas inválidas: latitude entre -90 e 90, longitude entre -180 e 180.".into(),
        );
    }
    Ok(WeatherLocation {
        city: city.to_owned(),
        latitude: round_coordinate(latitude),
        longitude: round_coordinate(longitude),
    })
}

#[cfg(test)]
mod tests {
    use super::{checked_location, round_coordinate};

    #[test]
    fn chosen_places_are_validated_and_rounded_to_about_one_kilometre() {
        let place =
            checked_location("Reykjavík · Islândia", 64.146_582, -21.942_635).expect("valid place");
        assert_eq!(place.latitude, 64.15);
        assert_eq!(place.longitude, -21.94);
        assert!(checked_location("Polo", 91.0, 0.0).is_err());
        assert!(checked_location("Linha da data", 0.0, -181.0).is_err());
        assert!(checked_location("", 0.0, 0.0).is_err());
        assert_eq!(round_coordinate(-33.868_82), -33.87);
    }
}
