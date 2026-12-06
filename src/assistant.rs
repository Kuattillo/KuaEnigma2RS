//! Asistente de IA opcional: habla con cualquier servidor compatible con OpenAI (llama.cpp, Ollama…).
//! Devuelve una frase y acciones ya validadas contra el catálogo real de canales.

use std::time::Duration;

use serde_json::{json, Value};

use crate::settings::Settings;

const MAX_QUESTION: usize = 500;
const MAX_RESULTS: usize = 6;
const MAX_ACTIONS: usize = 4;

fn system_prompt(catalog: &str) -> String {
    format!(
        "Eres el asistente de KuaEnigma2 RS, un visor web de los canales de un deco Enigma2 (Movistar+). \
Responde SIEMPRE con un único objeto JSON, sin texto alrededor:\n\
{{\"say\": \"respuesta breve en español\", \"actions\": [...], \"results\": [...]}}\n\
Acciones posibles (0 a 4):\n\
  {{\"do\": \"play\", \"id\": \"<id exacto del canal>\"}} — poner un canal.\n\
  {{\"do\": \"multi\", \"ids\": [\"<id>\", ...], \"rotate\": <segundos, opcional>}} — multivisión de hasta 4 canales.\n\
  {{\"do\": \"guide\"}} — abrir la guía del canal que se está viendo.\n\
results: [{{\"id\": \"<id>\", \"why\": \"por qué encaja\"}}] con hasta 6 canales que respondan a lo que pide.\n\
Usa solo ids de la lista. Si no hay nada que encaje, deja actions y results vacíos y dilo en say. \
No inventes programas ni canales.\n\nCanales disponibles:\n{catalog}"
    )
}

pub async fn ask(settings: &Settings, catalog: &str, question: &str, valid_ids: &[String]) -> Result<Value, String> {
    let question = question.trim();
    if question.is_empty() {
        return Err("escribe una pregunta o una orden".into());
    }
    let question: String = question.chars().take(MAX_QUESTION).collect();
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs_f64(settings.llm_timeout.max(5.0)))
        .no_proxy()
        .build()
        .map_err(|e| e.to_string())?;
    let payload = json!({
        "model": if settings.llm_model.is_empty() { "local" } else { &settings.llm_model },
        "temperature": settings.llm_temperature,
        "max_tokens": settings.llm_max_tokens,
        "messages": [
            { "role": "system", "content": system_prompt(catalog) },
            { "role": "user", "content": question },
        ],
    });
    let mut request = client
        .post(format!("{}/chat/completions", settings.llm_url.trim_end_matches('/')))
        .json(&payload);
    if !settings.llm_api_key.is_empty() {
        request = request.bearer_auth(&settings.llm_api_key);
    }
    let response = request.send().await.map_err(|e| {
        if e.is_timeout() {
            "el modelo no responde (tiempo agotado)".to_string()
        } else {
            format!("el modelo no responde en {}", settings.llm_url)
        }
    })?;
    if !response.status().is_success() {
        return Err(format!("el modelo devolvió HTTP {}", response.status()));
    }
    let body: Value = response.json().await.map_err(|e| format!("respuesta no válida del modelo ({e})"))?;
    let text = body["choices"][0]["message"]["content"]
        .as_str()
        .ok_or("el modelo no devolvió texto")?;
    let start = text.find('{').ok_or("el modelo no devolvió JSON")?;
    let end = text.rfind('}').ok_or("el modelo no devolvió JSON")?;
    if end <= start {
        return Err("el JSON del modelo no se entiende".into());
    }
    let reply: Value = serde_json::from_str(&text[start..=end]).map_err(|_| "el JSON del modelo no se entiende")?;
    let known = |id: &str| valid_ids.iter().any(|v| v == id);

    let mut actions = Vec::new();
    for action in reply["actions"].as_array().cloned().unwrap_or_default().into_iter().take(MAX_ACTIONS) {
        match action["do"].as_str().unwrap_or("") {
            "play" => {
                if let Some(id) = action["id"].as_str().filter(|id| known(id)) {
                    actions.push(json!({ "do": "play", "id": id }));
                }
            }
            "multi" => {
                let ids: Vec<&str> = action["ids"]
                    .as_array()
                    .map(|list| list.iter().filter_map(Value::as_str).filter(|id| known(id)).take(4).collect())
                    .unwrap_or_default();
                if !ids.is_empty() {
                    let mut item = json!({ "do": "multi", "ids": ids });
                    if let Some(rotate) = action["rotate"].as_i64().filter(|r| (3..=600).contains(r)) {
                        item["rotate"] = json!(rotate);
                    }
                    actions.push(item);
                }
            }
            "guide" => actions.push(json!({ "do": "guide" })),
            _ => {}
        }
    }
    let mut results = Vec::new();
    for item in reply["results"].as_array().cloned().unwrap_or_default().into_iter().take(MAX_RESULTS) {
        if let Some(id) = item["id"].as_str().filter(|id| known(id)) {
            results.push(json!({ "id": id, "why": item["why"].as_str().unwrap_or("").chars().take(200).collect::<String>() }));
        }
    }
    Ok(json!({
        "say": reply["say"].as_str().unwrap_or("").chars().take(1000).collect::<String>(),
        "actions": actions,
        "results": results,
    }))
}

pub async fn list_models(settings: &Settings) -> Result<Vec<String>, String> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .no_proxy()
        .build()
        .map_err(|e| e.to_string())?;
    let mut request = client.get(format!("{}/models", settings.llm_url.trim_end_matches('/')));
    if !settings.llm_api_key.is_empty() {
        request = request.bearer_auth(&settings.llm_api_key);
    }
    let response = request.send().await.map_err(|_| format!("no responde en {}", settings.llm_url))?;
    if !response.status().is_success() {
        return Err(format!("el servidor contestó HTTP {}", response.status()));
    }
    let body: Value = response.json().await.map_err(|_| "respuesta no válida del servidor")?;
    Ok(body["data"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|m| m["id"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default())
}
