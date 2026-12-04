mod memory;
use deckstream_adapters::windows::credentials::Credentials;
use deckstream_core::ports::SecretStore;
use std::io;

pub struct Secrets(Box<dyn SecretStore>);
const RESERVED: &str = "hook-token";
const MCP_TOKEN: &str = "mcp-token";
impl Secrets {
    pub fn new(virtual_mode: bool) -> Self {
        if virtual_mode {
            Self(Box::<memory::Memory>::default())
        } else {
            Self(Box::new(Credentials))
        }
    }
    pub fn hook_token(&self) -> io::Result<String> {
        self.reserved_token(RESERVED)
    }
    pub fn mcp_token(&self) -> io::Result<String> {
        self.reserved_token(MCP_TOKEN)
    }
    pub fn existing_mcp_token(&self) -> io::Result<Option<String>> {
        self.0.get(MCP_TOKEN)
    }
    fn reserved_token(&self, name: &str) -> io::Result<String> {
        if let Some(v) = self.0.get(name)? {
            return Ok(v);
        }
        let v = token()?;
        self.0.set(name, &v)?;
        Ok(v)
    }
    pub fn existing_hook_token(&self) -> io::Result<Option<String>> {
        self.0.get(RESERVED)
    }
    pub fn user_get(&self, n: &str) -> io::Result<Option<String>> {
        user_name(n)?;
        self.0.get(n)
    }
    pub fn user_set(&self, n: &str, v: &str) -> io::Result<()> {
        user_name(n)?;
        if v.is_empty() || v.len() > 2560 {
            return Err(io::Error::other("Hemligheten måste rymmas i 2560 byte"));
        }
        self.0.set(n, v)
    }
    pub fn remove(&self, n: &str) -> io::Result<()> {
        user_name(n)?;
        self.0.remove(n)
    }
    pub fn uninstall(&self, purge_user_secrets: bool) -> io::Result<()> {
        let mut steps = vec![
            (RESERVED.to_owned(), self.0.remove(RESERVED)),
            (MCP_TOKEN.to_owned(), self.0.remove(MCP_TOKEN)),
        ];
        if purge_user_secrets {
            match self.names() {
                Ok(names) => steps.extend(names.into_iter().map(|name| {
                    let result = self.remove(&name);
                    (name, result)
                })),
                Err(error) => steps.push(("Läs klienthemligheternas namn".into(), Err(error))),
            }
        }
        crate::cleanup_results(steps)
    }
    pub fn names(&self) -> io::Result<Vec<String>> {
        let mut out = self.0.names()?;
        out.retain(|k| !reserved(k));
        Ok(out)
    }
}
fn user_name(n: &str) -> io::Result<()> {
    if reserved(n)
        || n.is_empty()
        || n.len() > 128
        || !n
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    {
        return Err(io::Error::other("Ogiltigt eller reserverat hemlighetsnamn"));
    }
    Ok(())
}
fn reserved(name: &str) -> bool {
    name.eq_ignore_ascii_case(RESERVED) || name.eq_ignore_ascii_case(MCP_TOKEN)
}
pub fn token() -> io::Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| io::Error::other("Slumpgeneratorn misslyckades"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::Secrets;

    #[test]
    fn uninstall_preserves_user_secrets_until_purge_is_requested() {
        let store = Secrets::new(true);
        store.hook_token().unwrap();
        store.mcp_token().unwrap();
        store.user_set("demo", "syntetiskt").unwrap();
        store.uninstall(false).unwrap();
        assert!(store.existing_hook_token().unwrap().is_none());
        assert!(store.existing_mcp_token().unwrap().is_none());
        assert_eq!(store.names().unwrap(), ["demo"]);
        store.uninstall(true).unwrap();
        assert!(store.names().unwrap().is_empty());
        store.uninstall(true).unwrap();
    }
    #[test]
    fn virtual_secret_names_hide_hook_and_values_expire_on_restart() {
        let first = Secrets::new(true);
        assert!(first.existing_hook_token().unwrap().is_none());
        let hook = first.hook_token().unwrap();
        assert_eq!(
            first.existing_hook_token().unwrap().as_deref(),
            Some(hook.as_str())
        );
        first.user_set("demo", "provvärde").unwrap();
        assert_eq!(first.names().unwrap(), ["demo"]);
        assert_eq!(
            first.user_get("demo").unwrap().as_deref(),
            Some("provvärde")
        );
        assert!(first.user_get("HOOK-TOKEN").is_err());
        let next = Secrets::new(true);
        assert!(next.names().unwrap().is_empty());
        assert!(next.user_get("demo").unwrap().is_none());
        assert_ne!(hook, next.hook_token().unwrap());
    }
}
