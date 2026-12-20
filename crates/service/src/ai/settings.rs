use super::*;
use url::Url;

const CONFIG: Fault = (
    -32401,
    "请检查服务地址、模型名和额度。仅允许 HTTPS 或本机回环 HTTP，不接受账号、查询参数或片段",
);
const KEY: Fault = (-32402, "凭据不可用，请重新输入密钥并保存配置");

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Config {
    pub provider: String,
    pub endpoint: String,
    pub model: String,
    pub verified: bool,
    pub project_level: u8,
    pub model_level: u8,
    pub daily_limit: u32,
    pub max_tokens: u32,
}
impl Config {
    pub fn level(&self) -> u8 {
        let trust = if !self.verified {
            1
        } else if self.provider == "deepseek" {
            3
        } else {
            2
        };
        trust.min(self.project_level).min(self.model_level)
    }
    pub fn check(&self) -> Result<()> {
        let url = Url::parse(&self.endpoint).map_err(|_| CONFIG)?;
        let local = matches!(url.host_str(), Some("127.0.0.1" | "[::1]"));
        if url.as_str() != self.endpoint
            || url.host_str().is_none()
            || !(url.scheme() == "https" || local && url.scheme() == "http")
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || self.endpoint.len() > 350
            || context::sensitive(&self.model)
            || context::sensitive(url.path())
            || self.endpoint.contains('@')
            || !url
                .path()
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/-._".contains(&b))
            || self.model.is_empty()
            || self.model.len() > 100
            || !self
                .model
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b":/._-".contains(&b))
            || self.project_level > 3
            || self.model_level > 3
            || !(1..=1000).contains(&self.daily_limit)
            || !(256..=4096).contains(&self.max_tokens)
        {
            return Err(CONFIG);
        }
        match self.provider.as_str() {
            "deepseek" if self.endpoint == "https://api.deepseek.com/chat/completions" => Ok(()),
            "codex" if self.endpoint == "https://api.openai.com/v1/responses" => Ok(()),
            "ollama" if local && url.path() == "/api/chat" => Ok(()),
            "compatible" if url.path().ends_with("/chat/completions") => Ok(()),
            _ => Err(CONFIG),
        }
    }
}

pub struct Settings {
    pub config: Config,
    pub revision: String,
    credential: Vec<u8>,
}
impl Settings {
    pub fn read(db: &Connection, id: &str) -> Result<Self> {
        let row: Option<(String, String, Vec<u8>)> = db
            .query_row(
                "SELECT config,revision,credential FROM ai_settings WHERE project=?",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|_| STORAGE)?;
        if let Some((raw, revision, credential)) = row {
            let config: Config = serde_json::from_str(&raw).map_err(|_| CONFIG)?;
            config.check()?;
            Ok(Self {
                config,
                revision,
                credential,
            })
        } else {
            Ok(Self {
                config: Config {
                    provider: "ollama".into(),
                    endpoint: "http://127.0.0.1:11434/api/chat".into(),
                    model: "qwen2.5:7b".into(),
                    verified: false,
                    project_level: 0,
                    model_level: 1,
                    daily_limit: 10,
                    max_tokens: 1024,
                },
                revision: String::new(),
                credential: vec![],
            })
        }
    }
    pub fn public(&self) -> Value {
        json!({"config":self.config,"level":self.config.level(),"hasKey":!self.credential.is_empty(),"revision":self.revision})
    }
    pub fn key(&self, id: &str) -> Result<String> {
        if self.credential.is_empty() {
            return Ok(String::new());
        }
        String::from_utf8(crypt(
            &self.credential,
            &format!("{id}|{}", self.config.endpoint),
            false,
        )?)
        .map_err(|_| KEY)
    }
    pub fn save(db: &Connection, id: &str, args: &Value) -> Result<()> {
        let tx = transaction(db)?;
        let old = Self::read(&tx, id)?;
        if old.revision != field(args, "revision")? {
            return Err(STALE);
        }
        let config: Config = serde_json::from_value(args["config"].clone()).map_err(|_| CONFIG)?;
        config.check()?;
        if let Some(key) = args
            .get("key")
            .and_then(Value::as_str)
            .filter(|k| !k.is_empty())
        {
            if config.endpoint.contains(key) || config.model.contains(key) {
                return Err(KEY);
            }
        }
        let credential = match args.get("key") {
            Some(Value::String(key)) if key.is_empty() => vec![],
            Some(Value::String(key))
                if key.len() <= 2048 && key.bytes().all(|b| b.is_ascii_graphic()) =>
            {
                crypt(key.as_bytes(), &format!("{id}|{}", config.endpoint), true)?
            }
            None if old.config.endpoint == config.endpoint
                && old.config.provider == config.provider =>
            {
                old.credential
            }
            None => vec![],
            _ => return Err(KEY),
        };
        if config.level() > 0
            && matches!(config.provider.as_str(), "deepseek" | "codex")
            && credential.is_empty()
        {
            return Err(KEY);
        }
        tx.execute(
            "INSERT OR REPLACE INTO ai_settings VALUES(?,?,?,?)",
            params![
                id,
                Uuid::new_v4().to_string(),
                json!(config).to_string(),
                credential
            ],
        )
        .map_err(|_| STORAGE)?;
        tx.execute(
            "UPDATE ai_audit SET status='expired' WHERE project=? AND status='pending'",
            [id],
        )
        .map_err(|_| STORAGE)?;
        tx.commit().map_err(|_| STORAGE)
    }
}

#[cfg(windows)]
fn crypt(bytes: &[u8], context: &str, encrypt: bool) -> Result<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
    let blob = |b: &[u8]| CRYPT_INTEGER_BLOB {
        cbData: b.len() as u32,
        pbData: b.as_ptr().cast_mut(),
    };
    let input = blob(bytes);
    let entropy = blob(context.as_bytes());
    let mut output = CRYPT_INTEGER_BLOB::default();
    // DPAPI borrows the input and entropy synchronously and allocates the output with LocalAlloc.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &input,
                null(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 || output.pbData.is_null() {
            return Err(KEY);
        }
        let data = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(data)
    }
}
#[cfg(not(windows))]
fn crypt(_: &[u8], _: &str, _: bool) -> Result<Vec<u8>> {
    Err(KEY)
}
