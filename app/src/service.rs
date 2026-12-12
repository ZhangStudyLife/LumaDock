use crate::*;
use std::sync::{LazyLock, Mutex};
pub fn client() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(14)))
        .user_agent(format!("LumaDock/{VERSION}"))
        .build()
        .into()
}
pub fn cities(term: &str) -> Result<Event> {
    let data: Value = client()
        .get("https://geocoding-api.open-meteo.com/v1/search")
        .query("name", term)
        .query("language", "zh")
        .query("count", "8")
        .call()?
        .body_mut()
        .read_json()?;
    Ok(Event::Cities(data["results"].as_array().into_iter().flatten().map(|v|json!({
 "name":v["name"],"region":v["admin1"],"country":v["country"],"lat":v["latitude"],"lon":v["longitude"],"zone":v["timezone"]})).collect()))
}
type Forecast = HashMap<String, (Instant, Value)>;
static CACHE: LazyLock<Mutex<Forecast>> = LazyLock::new(Default::default);
pub fn forecast(city: Value, date: NaiveDate) -> Result<Event> {
    let tz = city["zone"]
        .as_str()
        .or_else(|| city["timezone"].as_str())
        .unwrap_or("UTC");
    let today = chrono::Utc::now()
        .with_timezone(&tz.parse::<chrono_tz::Tz>()?)
        .date_naive();
    let old = (today - date).num_days() > 7;
    let key = format!("{city}/{}", if old { date } else { today });
    let mut out = json!({"city":city,"date":date.to_string(),"today":today.to_string()});
    if let Some((_, daily)) = CACHE
        .lock()
        .unwrap()
        .get(&key)
        .filter(|(end, _)| *end > Instant::now())
    {
        out["daily"] = daily.clone();
        return Ok(Event::Weather(out));
    }
    let url = if old {
        "https://archive-api.open-meteo.com/v1/archive"
    } else {
        "https://api.open-meteo.com/v1/forecast"
    };
    let req = client()
        .get(url)
        .query(
            "latitude",
            city["lat"].as_f64().ok_or("城市纬度无效")?.to_string(),
        )
        .query(
            "longitude",
            city["lon"].as_f64().ok_or("城市经度无效")?.to_string(),
        )
        .query("timezone", tz);
    let mut fields =
        "weather_code,temperature_2m_min,temperature_2m_max,precipitation_sum".to_string();
    let req = if old {
        req.query("start_date", date.to_string())
            .query("end_date", date.to_string())
    } else {
        fields.push_str(",precipitation_probability_max");
        req.query("past_days", "7").query("forecast_days", "16")
    };
    let val: Value = req.query("daily", fields).call()?.body_mut().read_json()?;
    let mut cache = CACHE.lock().unwrap();
    cache.retain(|_, (end, _)| *end > Instant::now());
    if cache.len() >= 16 {
        cache.clear()
    }
    cache.insert(
        key,
        (
            Instant::now() + Duration::from_secs(if old { 86400 } else { 900 }),
            val["daily"].clone(),
        ),
    );
    out["daily"] = val["daily"].clone();
    Ok(Event::Weather(out))
}
pub fn reading(v: &Value, date: &str) -> String {
    let d = &v["daily"];
    let Some(i) = d["time"]
        .as_array()
        .and_then(|a| a.iter().position(|s| s == date))
    else {
        return "暂无天气数据".into();
    };
    let label = match d["weather_code"][i].as_u64() {
        Some(0) => "晴",
        Some(1..=3) => "多云",
        Some(45..=48) => "雾",
        Some(71..=77 | 85..=86) => "雪",
        Some(95..) => "雷雨",
        _ => "雨",
    };
    let rain = if d["precipitation_probability_max"][i].is_number() {
        format!("{}%", d["precipitation_probability_max"][i])
    } else {
        format!("{}mm", d["precipitation_sum"][i])
    };
    format!(
        "{label}   {} ~ {} °C   降水 {rain}",
        d["temperature_2m_min"][i], d["temperature_2m_max"][i]
    )
}
