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
    NativeError::new("auth", "请检查 API 地址和密钥。")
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

// Only the names of configured models go to disk. The list used to choose a
// different model is transient, and never counts as a valid login proof.
pub(crate) type Names = std::collections::BTreeMap<String, String>;

#[derive(Default)]
pub(super) struct NameCache {
    pub(super) saved: Option<(String, Arc<Names>)>,
    pub(super) draft: Option<((Url, [u8; 32]), Arc<Names>)>,
}

fn selected(
    model: &str,
    routes: &crate::protocol::ModelRoutes,
    catalog: &Names,
    previous: &Names,
) -> Names {
    std::iter::once(model)
        .chain(routes.iter())
        .filter_map(|id| {
            let name = catalog
                .get(id)
                .filter(|v| v.as_str() != id)
                .or_else(|| previous.get(id))?;
            Some((id.to_owned(), name.clone()))
        })
        .collect()
}

impl ModelStore {
    pub(super) fn display_names(&self) -> NativeResult<Names> {
        let db = self.db.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = db
            .prepare("SELECT model,name FROM model_display_names")
            .map_err(|_| storage())?;
        stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|_| storage())?
            .collect::<rusqlite::Result<Names>>()
            .map_err(|_| storage())
    }

    pub(super) fn write_names(tx: &rusqlite::Transaction<'_>, names: &Names) -> NativeResult<()> {
        tx.execute("DELETE FROM model_display_names", [])
            .map_err(|_| storage())?;
        for (id, name) in names {
            tx.execute(
                "INSERT INTO model_display_names VALUES(?,?)",
                params![id, name],
            )
            .map_err(|_| storage())?;
        }
        Ok(())
    }

    pub(super) fn selected_names(
        &self,
        p: &ModelSave,
        endpoint: &Url,
        account: &str,
        key: Option<&[u8]>,
        plan: Option<Names>,
    ) -> NativeResult<(Names, Arc<Names>)> {
        let previous = if key.is_none() {
            self.display_names()?
        } else {
            Names::new()
        };
        let cache = self.catalog_names.lock().unwrap_or_else(|e| e.into_inner());
        let catalog = if let Some(names) = plan {
            Some(Arc::new(names))
        } else if let Some(key) = key {
            let binding = (endpoint.clone(), Sha256::digest(key).into());
            cache
                .draft
                .as_ref()
                .filter(|(source, _)| *source == binding)
                .map(|(_, names)| Arc::clone(names))
        } else {
            cache
                .saved
                .as_ref()
                .filter(|(source, _)| source == account)
                .map(|(_, names)| Arc::clone(names))
        }
        .unwrap_or_default();
        Ok((selected(&p.model, &p.models, &catalog, &previous), catalog))
    }

    // Re-check under the same gate as saves so a late response from a
    // different account can never rename the current selection.
    pub(super) fn remember_saved_names(&self, fp: &str, catalog: Arc<Names>) -> NativeResult<()> {
        let _gate = self.secret_gate.lock().unwrap_or_else(|e| e.into_inner());
        if self.fingerprint()?.as_deref() != Some(fp) {
            return Err(changed());
        }
        let saved = self.saved()?.ok_or_else(changed)?;
        let previous = self.display_names()?;
        let names = selected(&saved.model, &self.routes()?, &catalog, &previous);
        if names != previous {
            let mut db = self.db.lock().unwrap_or_else(|e| e.into_inner());
            let tx = db.transaction().map_err(|_| storage())?;
            Self::write_names(&tx, &names)?;
            tx.commit().map_err(|_| storage())?;
        }
        self.catalog_names
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .saved = Some((saved.account, catalog));
        Ok(())
    }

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
            let mut saved = store.saved()?.ok_or_else(changed)?;
            let protocol = store.active_protocol()?;
            let plan = endpoint.is_none();
            // An inactive legacy connection may only be retested explicitly.
            if (background && protocol != "openai-responses")
                || plan != saved.account.starts_with("chatgpt-")
                || (plan && (protocol != "chatgpt" || saved.endpoint != RESOURCE))
                || (!plan
                    && (!matches!(
                        protocol.as_str(),
                        "openai-chat-completions" | "openai-responses"
                    ) || endpoint.as_ref() != Some(&service_base(&saved.endpoint)?)))
            {
                return Err(changed());
            }
            if !plan {
                store.ensure_local_api(&mut saved)?;
            }
            let vault = store.model_vault(&saved.account);
            let key = Zeroizing::new(if background {
                vault.get_for_refresh(&saved.account)?
            } else {
                vault.get(&saved.account)?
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
        let names: Names = rows
            .iter()
            .filter_map(|m| {
                Some((
                    m["id"].as_str()?.to_owned(),
                    m["name"].as_str()?.trim().to_owned(),
                ))
            })
            .collect();
        let mut result = json!({"models":rows,"manual":false});
        if let Some(fp) = p.model_fingerprint.clone() {
            let store = self.clone();
            let saved = Arc::new(names.clone());
            tokio::task::spawn_blocking(move || store.remember_saved_names(&fp, saved))
                .await
                .map_err(|_| storage())??;
        } else if let Some(endpoint) = p.endpoint.as_deref() {
            let binding = (
                service_base(endpoint)?,
                Sha256::digest(key.as_bytes()).into(),
            );
            self.catalog_names
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .draft = Some((binding, Arc::new(names.clone())));
        }
        if plan {
            result["catalogId"] =
                json!(self.login.proof(p.attempt_id, p.model_fingerprint, names)?);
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
