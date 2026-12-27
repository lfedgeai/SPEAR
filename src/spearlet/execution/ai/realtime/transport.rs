//! Resolve connection templates without coupling network setup to guest descriptors.
//! 解析连接模板，不将网络初始化与 guest 描述符耦合。

use crate::spearlet::execution::ai::streaming::{StreamingPrepareStep, StreamingWebsocketPlan};
use std::collections::HashMap;
use tokio_tungstenite::tungstenite::{client::IntoClientRequest, handshake::client::Request};

fn expand(text: &str, vars: &HashMap<String, String>, env: &HashMap<String, String>) -> String {
    let mut rest = text;
    let mut out = String::new();
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let Some(end) = rest[start + 2..].find('}') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let key = &rest[start + 2..start + 2 + end];
        let value = match key.strip_prefix("env:") {
            Some(name) => env.get(name).cloned().or_else(|| std::env::var(name).ok()),
            None => vars.get(key).cloned(),
        };
        out.push_str(value.as_deref().unwrap_or_default());
        rest = &rest[start + 3 + end..];
    }
    out.push_str(rest);
    out
}

fn expand_json(
    value: serde_json::Value,
    vars: &HashMap<String, String>,
    env: &HashMap<String, String>,
) -> serde_json::Value {
    match value {
        serde_json::Value::String(text) => expand(&text, vars, env).into(),
        serde_json::Value::Array(values) => values
            .into_iter()
            .map(|value| expand_json(value, vars, env))
            .collect(),
        serde_json::Value::Object(values) => serde_json::Value::Object(
            values
                .into_iter()
                .map(|(key, value)| (key, expand_json(value, vars, env)))
                .collect(),
        ),
        value => value,
    }
}

pub(super) async fn prepare_request(
    plan: &StreamingWebsocketPlan,
    url_override: Option<String>,
    secret_override: Option<String>,
    env: &HashMap<String, String>,
) -> Result<Request, String> {
    let mut vars = HashMap::new();
    if let Some(secret) = secret_override {
        vars.insert("client_secret".into(), secret);
    } else {
        for step in &plan.prepare {
            let StreamingPrepareStep::HttpJson(step) = step;
            let client = reqwest::Client::builder()
                .danger_accept_invalid_certs(
                    crate::spearlet::ai::tls_settings::insecure_skip_verify(),
                )
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|error| error.to_string())?;
            let mut request = client.request(
                step.method
                    .parse()
                    .map_err(|_| "invalid prepare HTTP method")?,
                expand(&step.url, &vars, env),
            );
            for (key, value) in &step.headers {
                request = request.header(key, expand(value, &vars, env));
            }
            let response = request
                .json(&expand_json(step.body.clone(), &vars, env))
                .send()
                .await
                .map_err(|_| "prepare HTTP request failed")?
                .error_for_status()
                .map_err(|_| "prepare HTTP request rejected")?;
            let value: serde_json::Value =
                response.json().await.map_err(|_| "invalid prepare JSON")?;
            let mut field = &value;
            for part in step.extract_json_path.split('.') {
                field = field.get(part).ok_or("prepare extract failed")?;
            }
            let text = field
                .as_str()
                .filter(|text| !text.is_empty())
                .map(ToOwned::to_owned)
                .ok_or("prepare extract must be a non-empty string")?;
            vars.insert(step.extract_to_var.clone(), text);
        }
    }
    let mut request = url_override
        .unwrap_or_else(|| plan.websocket.url.clone())
        .into_client_request()
        .map_err(|_| "invalid websocket URL")?;
    for (key, value) in &plan.websocket.headers {
        request.headers_mut().insert(
            key.parse::<tokio_tungstenite::tungstenite::http::HeaderName>()
                .map_err(|_| "invalid websocket header name")?,
            expand(value, &vars, env)
                .parse()
                .map_err(|_| "invalid websocket header value")?,
        );
    }
    Ok(request)
}
