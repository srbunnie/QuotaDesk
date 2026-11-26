use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize)]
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
}

#[derive(Deserialize)]
struct GeocodingResponse {
    results: Option<Vec<GeocodingResult>>,
}

#[derive(Deserialize)]
struct GeocodingResult {
    name: String,
    latitude: f64,
    longitude: f64,
    admin1: Option<String>,
    country: Option<String>,
}

#[derive(Deserialize)]
struct ForecastResponse {
    current: Option<CurrentWeather>,
    daily: Option<DailyWeather>,
}

#[derive(Deserialize)]
struct CurrentWeather {
    time: Option<String>,
    weather_code: Option<i32>,
    cloud_cover: Option<u8>,
    temperature_2m: Option<f64>,
}

#[derive(Deserialize)]
struct DailyWeather {
    sunrise: Option<Vec<String>>,
    sunset: Option<Vec<String>>,
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!(
            "QuotaDesk/",
            env!("CARGO_PKG_VERSION"),
            " (optional local weather)"
        ))
        .timeout(std::time::Duration::from_secs(12))
        .build()
        .map_err(|error| error.to_string())
}

pub async fn geocode_city(query: &str) -> Result<WeatherLocation, String> {
    let query = query.trim();
    if query.is_empty() || query.chars().count() > 100 || query.chars().any(char::is_control) {
        return Err("Informe uma cidade válida (até 100 caracteres).".into());
    }
    let response: GeocodingResponse = client()?
        .get("https://geocoding-api.open-meteo.com/v1/search")
        .query(&[
            ("name", query),
            ("count", "10"),
            ("language", "pt"),
            ("format", "json"),
        ])
        .send()
        .await
        .map_err(|error| format!("Não foi possível consultar a cidade: {error}"))?
        .error_for_status()
        .map_err(|error| format!("O serviço de cidades retornou erro: {error}"))?
        .json()
        .await
        .map_err(|error| format!("Resposta de cidade inválida: {error}"))?;
    let result = response
        .results
        .unwrap_or_default()
        .into_iter()
        .next()
        .ok_or_else(|| "Cidade não encontrada. Tente incluir o estado ou país.".to_owned())?;
    let mut city = result.name;
    if let Some(region) = result.admin1.filter(|value| !value.is_empty()) {
        city.push_str(", ");
        city.push_str(&region);
    }
    if let Some(country) = result.country.filter(|value| !value.is_empty()) {
        city.push_str(" · ");
        city.push_str(&country);
    }
    Ok(WeatherLocation {
        city,
        latitude: result.latitude,
        longitude: result.longitude,
    })
}

pub async fn fetch_weather(
    city: &str,
    latitude: f64,
    longitude: f64,
) -> Result<WeatherSnapshot, String> {
    if !latitude.is_finite()
        || !(-90.0..=90.0).contains(&latitude)
        || !longitude.is_finite()
        || !(-180.0..=180.0).contains(&longitude)
    {
        return Err("Coordenadas de clima inválidas.".into());
    }
    let response: ForecastResponse = client()?
        .get("https://api.open-meteo.com/v1/forecast")
        .query(&[
            ("latitude", latitude.to_string()),
            ("longitude", longitude.to_string()),
            (
                "current",
                "weather_code,cloud_cover,temperature_2m".to_owned(),
            ),
            ("daily", "sunrise,sunset".to_owned()),
            ("timezone", "auto".to_owned()),
            ("forecast_days", "1".to_owned()),
        ])
        .send()
        .await
        .map_err(|error| format!("Não foi possível atualizar o clima: {error}"))?
        .error_for_status()
        .map_err(|error| format!("O serviço de clima retornou erro: {error}"))?
        .json()
        .await
        .map_err(|error| format!("Resposta de clima inválida: {error}"))?;
    let current = response
        .current
        .ok_or_else(|| "Resposta sem clima atual.".to_owned())?;
    let daily = response.daily;
    Ok(WeatherSnapshot {
        city: city.to_owned(),
        weather_code: current.weather_code.unwrap_or(0),
        cloud_cover: current.cloud_cover.unwrap_or(0),
        temperature_c: current.temperature_2m,
        sunrise: daily
            .as_ref()
            .and_then(|value| value.sunrise.as_ref())
            .and_then(|values| values.first())
            .cloned(),
        sunset: daily
            .as_ref()
            .and_then(|value| value.sunset.as_ref())
            .and_then(|values| values.first())
            .cloned(),
        observed_at: current.time,
    })
}
