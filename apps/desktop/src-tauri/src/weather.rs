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
            " github.com/srbunnie/QuotaDesk"
        ))
        .timeout(std::time::Duration::from_secs(12))
        .build()
        .map_err(|error| error.to_string())
}

/// Grid used when asking for the forecast: two decimals (about 1 km) is enough for weather and
/// keeps the exact spot the user typed from leaving the computer.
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

fn place_label(result: GeocodingResult) -> WeatherLocation {
    let mut city = result.name;
    if let Some(region) = result.admin1.filter(|value| !value.is_empty()) {
        city.push_str(", ");
        city.push_str(&region);
    }
    if let Some(country) = result.country.filter(|value| !value.is_empty()) {
        city.push_str(" · ");
        city.push_str(&country);
    }
    WeatherLocation {
        city,
        latitude: round_coordinate(result.latitude),
        longitude: round_coordinate(result.longitude),
    }
}

/// Searches places anywhere in the world by name; the user picks one, so homonyms are not guessed.
pub async fn search_places(query: &str, language: &str) -> Result<Vec<WeatherLocation>, String> {
    let query = query.trim();
    if query.chars().count() < 2
        || query.chars().count() > 100
        || query.chars().any(char::is_control)
    {
        return Err("Digite de 2 a 100 caracteres para buscar a cidade.".into());
    }
    let language = match language {
        "pt" | "en" | "es" | "fr" | "de" | "it" => language,
        _ => "pt",
    };
    let response: GeocodingResponse = client()?
        .get("https://geocoding-api.open-meteo.com/v1/search")
        .query(&[
            ("name", query),
            ("count", "10"),
            ("language", language),
            ("format", "json"),
        ])
        .send()
        .await
        .map_err(|_| {
            "Não foi possível buscar agora. Verifique a internet ou digite as coordenadas."
                .to_owned()
        })?
        .error_for_status()
        .map_err(|_| {
            "A busca de lugares está indisponível agora. Tente de novo ou digite as coordenadas."
                .to_owned()
        })?
        .json()
        .await
        .map_err(|_| "Resposta da busca inválida.".to_owned())?;
    let places: Vec<WeatherLocation> = response
        .results
        .unwrap_or_default()
        .into_iter()
        .filter(|result| valid_coordinates(result.latitude, result.longitude))
        .map(place_label)
        .collect();
    if places.is_empty() {
        return Err(
            "Nenhum lugar encontrado. Tente o nome em inglês ou digite as coordenadas.".into(),
        );
    }
    Ok(places)
}

const WEATHER_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(15 * 60);

struct CachedWeather {
    lat_e2: i64,
    lon_e2: i64,
    fetched_at: std::time::Instant,
    snapshot: WeatherSnapshot,
}

static WEATHER_CACHE: std::sync::OnceLock<std::sync::Mutex<Option<CachedWeather>>> =
    std::sync::OnceLock::new();

pub async fn fetch_weather_cached(
    city: &str,
    latitude: f64,
    longitude: f64,
) -> Result<WeatherSnapshot, String> {
    if !valid_coordinates(latitude, longitude) {
        return Err("Coordenadas de clima inválidas.".into());
    }
    let lat_r = round_coordinate(latitude);
    let lon_r = round_coordinate(longitude);
    let lat_e2 = (lat_r * 100.0).round() as i64;
    let lon_e2 = (lon_r * 100.0).round() as i64;
    let cache = WEATHER_CACHE.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(guard) = cache.lock()
        && let Some(entry) = guard.as_ref()
        && entry.lat_e2 == lat_e2
        && entry.lon_e2 == lon_e2
        && entry.fetched_at.elapsed() < WEATHER_CACHE_TTL
    {
        return Ok(entry.snapshot.clone());
    }
    let snapshot = fetch_weather(city, lat_r, lon_r).await?;
    if let Ok(mut guard) = cache.lock() {
        *guard = Some(CachedWeather {
            lat_e2,
            lon_e2,
            fetched_at: std::time::Instant::now(),
            snapshot: snapshot.clone(),
        });
    }
    Ok(snapshot)
}

/// Reads the current weather for a saved place. Open-Meteo is tried twice (it answers 503 when
/// overloaded); MET Norway is the fallback. Both are free, keyless and receive only the rounded
/// coordinates.
pub async fn fetch_weather(
    city: &str,
    latitude: f64,
    longitude: f64,
) -> Result<WeatherSnapshot, String> {
    if !valid_coordinates(latitude, longitude) {
        return Err("Coordenadas de clima inválidas.".into());
    }
    let (latitude, longitude) = (round_coordinate(latitude), round_coordinate(longitude));
    let client = client()?;
    for attempt in 0..2 {
        if attempt > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
        }
        if let Ok(snapshot) = fetch_open_meteo(&client, city, latitude, longitude).await {
            return Ok(snapshot);
        }
    }
    fetch_met_norway(&client, city, latitude, longitude)
        .await
        .map_err(|_| {
            "Os serviços de clima não responderam agora; nova tentativa em 30 minutos.".into()
        })
}

async fn fetch_open_meteo(
    client: &reqwest::Client,
    city: &str,
    latitude: f64,
    longitude: f64,
) -> Result<WeatherSnapshot, String> {
    let response: ForecastResponse = client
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
        .map_err(|error| error.without_url().to_string())?
        .error_for_status()
        .map_err(|error| error.without_url().to_string())?
        .json()
        .await
        .map_err(|error| error.without_url().to_string())?;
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
        source: "Open-Meteo".into(),
    })
}

#[derive(Deserialize)]
struct MetResponse {
    properties: MetProperties,
}

#[derive(Deserialize)]
struct MetProperties {
    timeseries: Vec<MetStep>,
}

#[derive(Deserialize)]
struct MetStep {
    time: String,
    data: MetData,
}

#[derive(Deserialize)]
struct MetData {
    instant: MetInstant,
    next_1_hours: Option<MetNext>,
    next_6_hours: Option<MetNext>,
}

#[derive(Deserialize)]
struct MetInstant {
    details: MetDetails,
}

#[derive(Deserialize)]
struct MetDetails {
    air_temperature: Option<f64>,
    cloud_area_fraction: Option<f64>,
}

#[derive(Deserialize)]
struct MetNext {
    summary: MetSummary,
}

#[derive(Deserialize)]
struct MetSummary {
    symbol_code: String,
}

async fn fetch_met_norway(
    client: &reqwest::Client,
    city: &str,
    latitude: f64,
    longitude: f64,
) -> Result<WeatherSnapshot, String> {
    let response: MetResponse = client
        .get("https://api.met.no/weatherapi/locationforecast/2.0/compact")
        .query(&[
            ("lat", latitude.to_string()),
            ("lon", longitude.to_string()),
        ])
        .send()
        .await
        .map_err(|error| error.without_url().to_string())?
        .error_for_status()
        .map_err(|error| error.without_url().to_string())?
        .json()
        .await
        .map_err(|error| error.without_url().to_string())?;
    let step = response
        .properties
        .timeseries
        .into_iter()
        .next()
        .ok_or_else(|| "Resposta sem clima atual.".to_owned())?;
    let symbol = step
        .data
        .next_1_hours
        .or(step.data.next_6_hours)
        .map(|next| next.summary.symbol_code)
        .unwrap_or_default();
    let details = step.data.instant.details;
    Ok(WeatherSnapshot {
        city: city.to_owned(),
        weather_code: wmo_code_from_met_symbol(&symbol),
        cloud_cover: details
            .cloud_area_fraction
            .map(|value| value.clamp(0.0, 100.0).round() as u8)
            .unwrap_or(0),
        temperature_c: details.air_temperature,
        // The compact forecast has no sun times; the sky then uses its local defaults.
        sunrise: None,
        sunset: None,
        observed_at: Some(step.time),
        source: "MET Norway".into(),
    })
}

/// Maps MET Norway symbols ("lightrainshowers_day", "fog"…) to the WMO codes the scene already draws.
fn wmo_code_from_met_symbol(symbol: &str) -> i32 {
    let base = symbol.split('_').next().unwrap_or_default();
    if base.contains("thunder") {
        95
    } else if base.contains("snow") || base.contains("sleet") {
        71
    } else if base.contains("rainshowers") {
        80
    } else if base.contains("rain") {
        63
    } else if base == "fog" {
        45
    } else if base == "cloudy" {
        3
    } else if base == "partlycloudy" {
        2
    } else if base == "fair" {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::{checked_location, round_coordinate, wmo_code_from_met_symbol};

    #[test]
    fn met_norway_symbols_map_to_the_scene_weather_codes() {
        assert_eq!(wmo_code_from_met_symbol("clearsky_day"), 0);
        assert_eq!(wmo_code_from_met_symbol("partlycloudy_night"), 2);
        assert_eq!(wmo_code_from_met_symbol("fog"), 45);
        assert_eq!(wmo_code_from_met_symbol("lightrainshowers_day"), 80);
        assert_eq!(wmo_code_from_met_symbol("heavyrain"), 63);
        assert_eq!(wmo_code_from_met_symbol("heavysnowandthunder"), 95);
        assert_eq!(wmo_code_from_met_symbol("sleet"), 71);
    }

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
