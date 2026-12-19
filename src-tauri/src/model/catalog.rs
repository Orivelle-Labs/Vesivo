//! Catalog requests are GET-only and never pass through the agent.
use super::*;
use crate::{
    model_login::{RESOURCE, bounded, http},
    protocol::ModelList,
};
use std::collections::HashSet;
fn invalid() -> NativeError {
    NativeError::new("protocol", "未获取到可用模型。")
}
fn credential() -> NativeError {
    NativeError::new("auth", "请检查服务地址和密钥。")
}

fn models(value: &Value, plan: bool, key: &str) -> NativeResult<Vec<Value>> {
    let rows = if plan {
        value["models"].as_array()
    } else {
        value["data"]
            .as_array()
            .or_else(|| value["models"].as_array())
            .or_else(|| value.as_array())
    }
    .ok_or_else(invalid)?;
    let mut seen = HashSet::new();
    let mut models = Vec::new();
    for row in rows {
        if plan && row["visibility"] != "list" {
            continue;
        }
        let Some(id) = (if plan {
            row["slug"].as_str()
        } else {
            row["id"].as_str().or_else(|| row.as_str())
        }) else {
            continue;
        };
        if !valid_model(id) || id == key || (key.len() >= 8 && id.contains(key)) || !seen.insert(id)
        {
            continue;
        }
        let name = row["display_name"]
            .as_str()
            .or_else(|| row["name"].as_str())
            .filter(|s| {
                !s.trim().is_empty()
                    && s.len() <= 256
                    && !s.chars().any(char::is_control)
                    && !s.contains(key)
            })
            .unwrap_or(id);
        models.push(json!({"id":id,"name":name}));
        if models.len() > 4096 {
            return Err(invalid());
        }
    }
    Ok(models)
}

impl ModelStore {
    pub(crate) async fn read_catalog_key(
        self: &Arc<Self>,
        fp: &str,
        endpoint: Option<Url>,
        background: bool,
    ) -> NativeResult<(String, Zeroizing<Vec<u8>>)> {
        let (store, fp) = (self.clone(), fp.to_owned());
        tokio::task::spawn_blocking(move || {
            let _lock = store.secret_gate.lock().unwrap_or_else(|e| e.into_inner());
            if store.fingerprint()?.as_deref() != Some(&fp) {
                return Err(changed());
            }
            let saved = store.saved()?.ok_or_else(changed)?;
            let protocol = store.active_protocol()?;
            let plan = endpoint.is_none();
            if plan != saved.account.starts_with("chatgpt-")
                || (plan && (protocol != "chatgpt" || saved.endpoint != RESOURCE))
                || (!plan
                    && (!matches!(
                        protocol.as_str(),
                        "openai-chat-completions" | "openai-responses" | "codex-cli"
                    ) || endpoint.as_ref() != Some(&service_base(&saved.endpoint)?)))
            {
                return Err(changed());
            }
            let key = Zeroizing::new(if background {
                store.vault.get_for_refresh(&saved.account)?
            } else {
                store.vault.get(&saved.account)?
            });
            Ok((saved.account, key))
        })
        .await
        .map_err(|_| credential())?
    }
    pub(crate) async fn list_models(self: &Arc<Self>, p: ModelList) -> NativeResult<Value> {
        let plan = p.endpoint.is_none();
        if p.background && (plan || p.model_fingerprint.is_none()) {
            return Err(credential());
        }
        let url = resource(p.endpoint.as_deref().unwrap_or(RESOURCE), "models")?;
        let key = match (&p.attempt_id, &p.model_fingerprint, p.api_key) {
            (Some(id), None, None) if plan => self.login.draft_token(id)?,
            (None, None, Some(key)) if !plan && valid_key(key.as_bytes()) => {
                Zeroizing::new(key.into_bytes())
            }
            (None, Some(fp), None) => {
                let _guard = if plan {
                    Some(self.refresh_gate.lock().await)
                } else {
                    None
                };
                let endpoint = p.endpoint.as_deref().map(service_base).transpose()?;
                let (account, bytes) = self.read_catalog_key(fp, endpoint, p.background).await?;
                if plan {
                    self.plan_token(fp, &account, &bytes).await?
                } else {
                    bytes
                }
            }
            _ => return Err(credential()),
        };
        if p.model_fingerprint.is_some() && self.fingerprint()? != p.model_fingerprint {
            return Err(changed());
        }
        let key = std::str::from_utf8(&key).map_err(|_| credential())?;
        let response = http()?
            .get(url)
            .bearer_auth(key)
            .send()
            .await
            .map_err(|_| NativeError::new("network", "模型列表获取失败，请检查网络或地址。"))?;
        let manual = || json!({"models":[],"manual":true});
        match response.status().as_u16() {
            200 => (),
            401 | 403 if plan => {
                return Err(NativeError::new(
                    "auth",
                    "请重新登录并允许使用 ChatGPT 套餐。",
                ));
            }
            401 | 403 => return Err(credential()),
            404 | 405 | 501 if !plan => return Ok(manual()),
            429 => return Err(NativeError::new("rate_limit", "请求过于频繁，请稍后刷新。")),
            _ => {
                return Err(NativeError::new(
                    "network",
                    "服务未返回模型列表，请检查地址。",
                ));
            }
        }
        let bytes = bounded(response, 4 * 1024 * 1024).await?;
        let value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        let rows = models(&value, plan, key)?;
        if rows.is_empty() {
            return if plan { Err(invalid()) } else { Ok(manual()) };
        }
        if p.model_fingerprint.is_some() && self.fingerprint()? != p.model_fingerprint {
            return Err(changed());
        }
        let mut result = json!({"models":rows,"manual":false});
        if plan {
            let ids = rows
                .iter()
                .filter_map(|m| m["id"].as_str().map(str::to_owned))
                .collect();
            result["catalogId"] =
                json!(self.login.proof(p.attempt_id, p.model_fingerprint, ids)?);
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinct_visible_models_exclude_data_echoes_and_allow_provider_ids() {
        let secret = "synthetic-private-key";
        let value = json!({"data":[{"id":secret},{"id":"bad key"},{"id":"provider/model:latest","name":secret},{"id":"provider/model:latest"},{"id":"example-1"}]});
        assert_eq!(
            models(&value, false, secret).unwrap(),
            vec![
                json!({"id":"provider/model:latest","name":"provider/model:latest"}),
                json!({"id":"example-1","name":"example-1"})
            ]
        );
        let payload = json!({"models":[{"visibility":"list","display_name":"Visible","slug":"visible"},{"visibility":"hidden","slug":"hidden"},{"slug":"internal"}]});
        assert_eq!(
            models(&payload, true, secret).unwrap(),
            vec![json!({"id":"visible","name":"Visible"})]
        );
        for suffix in ["", "/", "/chat/completions", "/responses", "/models"] {
            assert_eq!(
                resource(&format!("https://service.invalid/a/v1{suffix}"), "models")
                    .unwrap()
                    .as_str(),
                "https://service.invalid/a/v1/models"
            );
        }
    }
}
